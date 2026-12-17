use super::*;
use package_sources::{Package, Source, SOURCES};
use std::{
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    sync::Mutex,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Status {
    Available,
    Queued,
    Active,
    Done,
    Failed,
    Unknown,
}
#[derive(Debug)]
struct Row {
    pkg: Package,
    status: Status,
    selected: bool,
}
impl Row {
    fn pending(&self) -> bool {
        matches!(self.status, Status::Available | Status::Failed)
    }
    fn new(pkg: Package) -> Self {
        Self { pkg, status: Status::Available, selected: false }
    }
}
enum Event {
    Loaded(Vec<String>),
    Found(Source, Result<Vec<Package>, String>),
    Start(Source),
    Failure(Source, String),
    Result(Source, Vec<(String, Status)>),
    End(bool, Option<Vec<String>>, Option<String>),
}
#[derive(Default)]
pub struct Updates {
    rows: Vec<Row>,
    sources: Vec<Source>,
    filter: Option<Source>,
    issues: Vec<String>,
    failures: Vec<String>,
    checked: String,
    rx: Option<mpsc::Receiver<Event>>,
    log: Arc<Mutex<String>>,
    history: Vec<String>,
    history_open: bool,
    pub installing: bool,
    reboot: bool,
    initialized: bool,
    active: Option<Source>,
    total: usize,
    finished: usize,
    failed: usize,
}
// APT reports distinct download and install percentages. Never combine them into a synthetic ETA.
fn apt_progress(log: &str) -> Option<(&str, f32, &str)> {
    let line = log.lines().rev().find(|line| line.starts_with("pmstatus:") || line.starts_with("dlstatus:"))?;
    let mut parts = line.splitn(4, ':');
    let phase = parts.next()?;
    let id = parts.next()?;
    let percent = parts.next()?.parse::<f32>().ok()?;
    if !(0.0..=100.0).contains(&percent) {
        return None;
    }
    Some((if phase == "dlstatus" { "" } else { id }, percent, parts.next()?))
}
fn versions(ui: &Ui, r: Rect, old: &str, new: &str, size: f32) {
    let c = r.center();
    let color = muted(ui.ctx());
    let mut left = r;
    left.max.x = c.x - 5.;
    let mut right = r;
    right.min.x = c.x + 5.;
    cell(ui, left, old, false, color, size);
    ui.painter().arrow(c - vec2(6., 0.), vec2(12., 0.), Stroke::new(1.2, color));
    cell(ui, right, new, false, fg(ui.ctx()), size);
}
fn timestamp() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as libc::time_t;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r initializes the caller-owned tm only on a non-null return.
    let t = unsafe {
        if libc::localtime_r(&now, tm.as_mut_ptr()).is_null() {
            return now.to_string();
        }
        tm.assume_init()
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}
fn history_path() -> PathBuf {
    config_dir().join("linux-task-manager/update-history.json")
}
fn load(path: &std::path::Path) -> Vec<String> {
    let mut data = vec![];
    if let Ok(file) = fs::File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        if file.metadata().is_ok_and(|m| m.is_file()) && file.take(2_000_000).read_to_end(&mut data).is_ok() {
            if let Ok(mut items) = serde_json::from_slice::<Vec<String>>(&data) {
                items.truncate(20);
                return items;
            }
        }
    }
    vec![]
}
fn save(path: &std::path::Path, items: &[String]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    let result = file.write_all(&serde_json::to_vec(items)?).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn tail(log: &mut String, chunk: &str) {
    log.extend(chunk.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')).map(|c| if c == '\r' { '\n' } else { c }));
    if log.len() > 32768 {
        let i = log.ceil_char_boundary(log.len() - 32768);
        log.drain(..i);
    }
}
fn reboot_required() -> bool {
    std::path::Path::new("/run/reboot-required").exists()
}
fn verify(ids: &[String], ok: bool, remaining: Result<Vec<Package>, String>) -> Vec<(String, Status)> {
    let pending = remaining.map(|rows| rows.into_iter().map(|p| p.id).collect::<HashSet<_>>());
    ids.iter()
        .map(|id| {
            let status = match &pending {
                Ok(set) if set.contains(id) => Status::Failed,
                Ok(_) if ok => Status::Done,
                _ => Status::Unknown,
            };
            (id.clone(), status)
        })
        .collect()
}
type Jobs = Vec<(Source, Vec<String>)>;
fn worker(mut jobs: Jobs, tx: mpsc::SyncSender<Event>, ctx: Context, log: Arc<Mutex<String>>) {
    if demo::enabled() {
        return;
    }
    let send = |event| {
        let sent = tx.send(event).is_ok();
        ctx.request_repaint();
        sent
    };
    let path = history_path();
    let mut history = load(&path);
    if jobs.is_empty() {
        if !send(Event::Loaded(history)) {
            return;
        }
        for s in SOURCES.into_iter().filter(|s| s.installed()) {
            if !send(Event::Found(s, s.scan())) {
                return;
            }
        }
        send(Event::End(reboot_required(), None, None));
        return;
    }
    let saved = log.clone();
    let paint = ctx.clone();
    let report: commands::Listener = Arc::new(move |chunk| {
        tail(&mut log.lock().unwrap(), chunk);
        paint.request_repaint_after(Duration::from_millis(120))
    });
    let mut summary = timestamp();
    // Finish the fixed system plan before running any unprivileged user updates.
    jobs.sort_by_key(|(source, _)| *source == Source::FlatUser);
    let mut batch = package_sources::Batch::open(&jobs, report.clone());
    let mut stopped = false;
    for (source, ids) in jobs {
        if !send(Event::Start(source)) {
            return;
        }
        report(&format!("\n[{}] {}\n", source.label(), ids.join(", ")));
        let outcome = if stopped {
            Err("Update queue stopped.".to_string())
        } else {
            match &mut batch {
                Err(e) => Err(e.clone()),
                Ok(session) if source == Source::FlatUser => {
                    drop(session.take());
                    Ok(package_sources::install_user(&ids, report.clone()))
                }
                Ok(Some(session)) => session.advance(),
                Ok(None) => Err("Update queue stopped.".to_string()),
            }
        };
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                if !stopped {
                    send(Event::Failure(source, tr(&error).to_string()));
                }
                stopped = true;
                report(&format!("{}\n", tr(&error)));
                summary.push_str(&format!(" · {} 0/{}", source.label(), ids.len()));
                send(Event::Result(source, ids.into_iter().map(|id| (id, Status::Failed)).collect()));
                continue;
            }
        };
        if let Err(e) = &result {
            send(Event::Failure(source, tr(e).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().chars().take(500).collect()));
            report(&format!("\n{}\n", tr(e)))
        }
        report(&format!("\n{}…\n", tr("Verifying packages")));
        let remaining = source.scan();
        if let Err(e) = &remaining {
            report(&format!("{}\n", tr(e)))
        }
        let statuses = verify(&ids, result.is_ok(), remaining);
        let done = statuses.iter().filter(|(_, s)| *s == Status::Done).count();
        summary.push_str(&format!(" · {} {done}/{}", source.label(), ids.len()));
        for (id, status) in &statuses {
            report(&format!(
                "{} · {}\n",
                id,
                tr(match status {
                    Status::Done => "Updated",
                    Status::Failed => "Still pending",
                    _ => "Unverified",
                })
            ))
        }
        send(Event::Result(source, statuses));
    }
    drop(batch);
    let log = saved.lock().unwrap().clone();
    history.insert(0, format!("{summary}\n{log}"));
    history.truncate(20);
    let error = save(&path, &history).err().map(|e| e.to_string());
    send(Event::End(reboot_required(), Some(history), error));
}
impl Updates {
    pub fn invalidate(&mut self) {
        if !self.installing {
            self.initialized = false
        }
    }
    pub fn progress_title(&self) -> String {
        format!("{} · {}  ({}/{})", tr("Updating"), self.active.map(|s| tr(s.label())).unwrap_or("…"), self.finished, self.total)
    }
    pub fn count(&self) -> usize {
        self.rows.iter().filter(|r| !matches!(r.status, Status::Done | Status::Unknown)).count()
    }
    fn launch(&mut self, ctx: &Context, jobs: Jobs) {
        if demo::enabled() || self.rx.is_some() {
            return;
        }
        self.installing = !jobs.is_empty();
        self.initialized = true;
        self.total = jobs.iter().map(|(_, ids)| ids.len()).sum();
        self.finished = 0;
        self.failed = 0;
        self.failures.clear();
        self.history_open = false;
        if !self.installing {
            self.rows.clear();
            self.sources.clear();
            self.issues.clear();
            self.filter = None;
            self.checked.clear()
        }
        self.log = Arc::default();
        let log = self.log.clone();
        let (tx, rx) = mpsc::sync_channel(10);
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || worker(jobs, tx, ctx, log));
    }
    pub fn poll(&mut self, ctx: &Context, visible: bool, low: bool) -> Option<bool> {
        if !self.initialized && self.rx.is_none() && (visible || !low) {
            if demo::enabled() {
                *self = Self::demo()
            } else {
                self.launch(ctx, vec![])
            }
        }
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Event::Loaded(items)) => self.history = items,
                Ok(Event::Found(source, result)) => {
                    self.sources.push(source);
                    match result {
                        Ok(pkgs) => self.rows.extend(pkgs.into_iter().map(Row::new)),
                        Err(e) => self.issues.push(format!("{} · {}", tr(source.label()), e.chars().take(500).collect::<String>())),
                    }
                }
                Ok(Event::Failure(source, reason)) => self.failures.push(format!("{} · {reason}", tr(source.label()))),
                Ok(Event::Start(source)) => {
                    self.active = Some(source);
                    for r in &mut self.rows {
                        if r.pkg.source == source && r.status == Status::Queued {
                            r.status = Status::Active
                        }
                    }
                }
                Ok(Event::Result(source, results)) => {
                    self.finished += results.len();
                    self.failed += results.iter().filter(|(_, s)| *s != Status::Done).count();
                    let map: HashMap<_, _> = results.into_iter().collect();
                    for r in &mut self.rows {
                        if r.pkg.source == source && r.status == Status::Active {
                            r.status = map[&r.pkg.id]
                        }
                    }
                    self.active = None;
                }
                Ok(Event::End(reboot, history, error)) => {
                    self.rx = None;
                    self.reboot = reboot;
                    self.checked = timestamp();
                    if let Some(h) = history {
                        self.history = h
                    }
                    if let Some(e) = error {
                        self.issues.push(format!("{}: {e}", tr("Cannot save update history")))
                    }
                    if std::mem::take(&mut self.installing) {
                        return Some(self.failed == 0);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.rx = None;
                    self.installing = false;
                    self.issues.push(tr("Update worker stopped. Check again.").into());
                    return Some(false);
                }
            }
        }
        None
    }
    fn plan(&mut self, retry: bool) -> Jobs {
        let selected = self.rows.iter().any(|r| r.selected);
        let mut jobs = vec![];
        for source in SOURCES {
            let mut ids = vec![];
            for row in &mut self.rows {
                if row.pkg.source == source && row.pending() && if retry { row.status == Status::Failed } else { !selected || row.selected } {
                    ids.push(row.pkg.id.clone());
                    row.status = Status::Queued;
                    row.selected = false
                }
            }
            if !ids.is_empty() {
                jobs.push((source, ids))
            }
        }
        jobs
    }
    pub fn toolbar(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
        text(ui.painter(), pos2(r.left() + 20., r.center().y), "Updates", 17., fg(ui.ctx()));
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1., line(ui.ctx())));
        let mut bar = ui.new_child(UiBuilder::new().max_rect(r.shrink(12.)).layout(Layout::right_to_left(Align::Center)));
        if bar.add_enabled(self.rx.is_none() && !demo::enabled(), Button::new(tr("Check again"))).clicked() {
            self.launch(ui.ctx(), vec![])
        }
        bar.toggle_value(&mut self.history_open, tr("Update history"));
    }
    pub fn show(&mut self, ui: &mut Ui, search: &str, blocked: bool) {
        ui.spacing_mut().item_spacing.y = 6.;
        Frame::NONE.inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if self.reboot {
                ui.colored_label(ACCENT, tr("Restart required to finish installing updates."));
            }
            if self.history_open {
                if self.history.is_empty() {
                    ui.label(tr("No update history yet."));
                }
                ScrollArea::vertical().id_salt("update-history").show(ui, |ui| {
                    for (i, item) in self.history.iter().enumerate() {
                        let (title, log) = item.split_once('\n').unwrap_or((item, ""));
                        ui.push_id(i, |ui| {
                            ui.collapsing(title, |ui| {
                                ui.monospace(log);
                            });
                        });
                    }
                });
                return;
            }
            let scanning = self.rx.is_some() && !self.installing;
            let selected = self.rows.iter().filter(|r| r.selected).count();
            let retry = self.rows.iter().filter(|r| r.status == Status::Failed).count();
            let count = self.count();
            let title = if scanning {
                tr("Checking for updates…").into()
            } else if self.installing {
                self.progress_title()
            } else if self.total > 0 {
                format!("{} {}/{}", tr("Updated"), self.finished - self.failed, self.total)
            } else if self.sources.is_empty() {
                tr("No supported package managers detected.").into()
            } else if count == 0 && self.issues.is_empty() {
                tr("No updates found in the available package sources.").into()
            } else {
                format!("{} ({count})", tr("Available updates"))
            };
            let mut action = None;
            Frame::NONE.fill(card(ui.ctx())).corner_radius(6).inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.heading(title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if count > 0 && !self.installing {
                            let (label, again) = if selected > 0 {
                                (format!("{} ({selected})", tr("Update selected")), false)
                            } else if retry > 0 {
                                (format!("{} ({retry})", tr("Retry")), true)
                            } else {
                                (tr("Update all").into(), false)
                            };
                            if ui
                                .add_enabled(
                                    !blocked && !scanning && !demo::enabled(),
                                    Button::new(RichText::new(label).strong().color(Color32::BLACK)).fill(ACCENT).min_size(vec2(150., 34.)),
                                )
                                .clicked()
                            {
                                action = Some(again)
                            }
                        } else if self.rx.is_some() {
                            ui.spinner();
                        }
                    });
                });
                if self.installing {
                    let log = self.log.lock().unwrap().clone();
                    let last = log.lines().rev().find(|s| !s.trim().is_empty()).unwrap_or("…");
                    if let Some((id, pct, detail)) =
                        apt_progress(&log).filter(|_| self.active == Some(Source::Apt) && last != format!("{}…", tr("Verifying packages")))
                    {
                        ui.add(ProgressBar::new(pct / 100.).fill(ACCENT).show_percentage());
                        ui.add(Label::new(format!("{id}  {detail}")).truncate());
                    } else {
                        ui.add(ProgressBar::new(self.finished as f32 / self.total as f32).fill(ACCENT).show_percentage());
                        ui.add(Label::new(last).truncate());
                    }
                } else {
                    let mut size = 0u64;
                    let mut known = 0;
                    let mut security = 0;
                    for r in self.rows.iter().filter(|r| r.pending()) {
                        if let Some(v) = r.pkg.size {
                            size = size.saturating_add(v);
                            known += 1
                        }
                        security += usize::from(r.pkg.security)
                    }
                    let info = if self.failed > 0 {
                        tr("Check the update log for failures or unverified results.").to_string()
                    } else if count == 0 && self.total > 0 {
                        tr("Restart open applications to use the new versions.").into()
                    } else {
                        let mut info = vec![];
                        if known > 0 {
                            info.push(format!("{}: {}{}", tr("Download"), bytes(size), if known < count { " + ?" } else { "" }))
                        }
                        if security > 0 {
                            info.push(format!("{}: {security}", tr("Security fixes")))
                        }
                        if !self.checked.is_empty() {
                            info.push(format!("{}: {}", tr("Checked"), self.checked))
                        }
                        info.join("    ·    ")
                    };
                    if !info.is_empty() {
                        ui.label(RichText::new(info).color(muted(ui.ctx())));
                    }
                }
            });
            if let Some(again) = action {
                let jobs = self.plan(again);
                self.launch(ui.ctx(), jobs)
            }
            if !self.issues.is_empty() {
                ui.colored_label(ACCENT, tr("Some results are unavailable."));
                for msg in &self.issues {
                    ui.add(Label::new(msg).truncate()).on_hover_text(msg);
                }
            }
            for reason in &self.failures {
                ui.add(Label::new(RichText::new(reason).color(ACCENT)).truncate()).on_hover_text(reason);
            }
            if self.total > 0 {
                ui.collapsing(tr("Update log"), |ui| {
                    ScrollArea::vertical().max_height(130.).stick_to_bottom(true).show(ui, |ui| {
                        let log = self.log.lock().unwrap().clone();
                        ui.monospace(log);
                    });
                });
            }
            if self.sources.contains(&Source::Pacman) {
                ui.colored_label(ACCENT, tr("Selecting pacman runs a full system upgrade, including newly available packages."));
            }
            if self.sources.contains(&Source::Apt) || self.sources.contains(&Source::Pacman) {
                ui.label(
                    RichText::new(tr("APT and pacman use local indexes. Refresh them in your software manager.")).size(13.).color(muted(ui.ctx())),
                );
            }
            if count > 0 && !self.installing {
                ui.label(
                    RichText::new(tr("Update all includes hidden rows. System changes may require authentication.")).size(13.).color(muted(ui.ctx())),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(self.filter.is_none(), format!("{} {}", tr("All"), self.rows.len())).clicked() {
                    self.filter = None
                }
                for &s in &self.sources {
                    let n = self.rows.iter().filter(|r| r.pkg.source == s).count();
                    if ui.selectable_label(self.filter == Some(s), format!("{} {n}", tr(s.label()))).clicked() {
                        self.filter = Some(s)
                    }
                }
            });
            self.table(ui, search);
        });
    }
    fn table(&mut self, ui: &mut Ui, search: &str) {
        let search = search.trim().to_lowercase();
        let visible: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                self.filter.is_none_or(|s| s == r.pkg.source)
                    && (search.is_empty() || r.pkg.name.to_lowercase().contains(&search) || r.pkg.id.to_lowercase().contains(&search))
            })
            .map(|(i, _)| i)
            .collect();
        let enabled = self.rx.is_none();
        let current = if self.active == Some(Source::Apt) {
            apt_progress(&self.log.lock().unwrap()).map(|(id, _, _)| id.to_owned()).filter(|id| !id.is_empty())
        } else {
            None
        };
        let w = ui.available_width().max(800.) - 14.;
        let widths = [w * 0.24, w * 0.18, w * 0.30, w * 0.105, w * 0.175];
        let cols = |r: Rect| {
            let mut x = r.left();
            widths.map(|width| {
                let c = Rect::from_min_size(pos2(x, r.top()), vec2(width, r.height()));
                x += width;
                c
            })
        };
        let mut change = None;
        ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(w);
            ui.spacing_mut().item_spacing.y = 0.;
            let (r, _) = ui.allocate_exact_size(vec2(w, 36.), Sense::hover());
            for (i, (rect, title)) in cols(r).into_iter().zip(["Application or package", "Source", "Installed", "Size", "Status"]).enumerate() {
                if i == 2 {
                    versions(ui, rect, title, "Available", 13.)
                } else {
                    cell(ui, rect, title, i == 3, muted(ui.ctx()), 13.);
                }
                ui.painter().vline(rect.right(), rect.y_range(), Stroke::new(1., line(ui.ctx())));
            }
            if visible.is_empty() && !self.rows.is_empty() {
                ui.label(tr("No matching packages."));
            }
            ScrollArea::vertical().id_salt("updates-list").show_rows(ui, 38., visible.len(), |ui, range| {
                for &idx in &visible[range] {
                    let row = &self.rows[idx];
                    let p = &row.pkg;
                    let (rect, response) = ui.allocate_exact_size(vec2(w, 38.), Sense::hover());
                    let active = row.status == Status::Active && current.as_ref().is_none_or(|id| id == &p.id || id == &p.name);
                    if active || row.selected || response.hovered() {
                        ui.painter().rect_filled(rect, 1., if active { ACCENT.linear_multiply(0.13) } else { card(ui.ctx()) });
                    }
                    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1., line(ui.ctx())));
                    let mut cells = cols(rect);
                    if row.pending() && enabled {
                        let mut value = row.selected;
                        let checkbox = Rect::from_center_size(rect.left_center() + vec2(16., 0.), vec2(20., 20.));
                        let mut check = ui.new_child(
                            UiBuilder::new()
                                .id_salt(("update-pick", idx))
                                .max_rect(checkbox)
                                .layout(Layout::centered_and_justified(Direction::LeftToRight)),
                        );
                        if check.add(Checkbox::without_text(&mut value)).changed() {
                            change = Some((idx, value))
                        }
                    } else {
                        ui.painter().circle_filled(rect.left_center() + vec2(15., 0.), 4., if row.status == Status::Done { GREEN } else { ACCENT });
                    }
                    let emblem = rect.left_center() + vec2(40., 0.);
                    match p.source {
                        Source::FlatUser | Source::FlatSystem | Source::Snap => {
                            icon(ui.painter(), emblem, 0, if p.source == Source::Snap { GREEN } else { BLUE })
                        }
                        _ => {
                            let pen = Stroke::new(1.35, if p.security { GREEN } else { CYAN });
                            let points = [(0., -8.), (7., -4.), (7., 4.), (0., 8.), (-7., 4.), (-7., -4.)].map(|(x, y)| emblem + vec2(x, y));
                            ui.painter().add(Shape::closed_line(points.to_vec(), pen));
                            for i in [1, 3, 5] {
                                ui.painter().line_segment([emblem, points[i]], pen);
                            }
                        }
                    }
                    cells[0].min.x += 44.;
                    let (status, color) = match row.status {
                        Status::Available if p.security => ("Security", GREEN),
                        Status::Available => ("Available", muted(ui.ctx())),
                        Status::Queued => ("Queued", muted(ui.ctx())),
                        Status::Active if active => ("Updating", ACCENT),
                        Status::Active => ("In transaction", muted(ui.ctx())),
                        Status::Done => ("Updated", GREEN),
                        Status::Failed => ("Still pending", ACCENT),
                        Status::Unknown => ("Unverified", ACCENT),
                    };
                    let version = format!("{}  ->  {}", p.old, p.new);
                    let size = p.size.map(bytes).unwrap_or_else(|| "—".into());
                    for (i, (c, t)) in cells.into_iter().zip([p.name.as_str(), p.source.label(), &version, &size, status]).enumerate() {
                        if i == 2 {
                            versions(ui, c, &p.old, &p.new, 14.)
                        } else {
                            cell(ui, c, t, i == 3, if i == 4 { color } else { fg(ui.ctx()) }, 14.)
                        }
                    }
                    response.on_hover_text(format!("{} · {}\n{}\n{}", p.id, tr(p.source.label()), version, tr(status)));
                }
            });
        });
        if let Some((idx, value)) = change {
            if self.rows[idx].pkg.source == Source::Pacman {
                for row in &mut self.rows {
                    if row.pkg.source == Source::Pacman && row.pending() {
                        row.selected = value
                    }
                }
            } else {
                self.rows[idx].selected = value
            }
        }
    }
    pub fn demo() -> Self {
        use Source::*;
        let rows = [
            (Apt, "openssl", "3.0.13", "3.0.14", 2),
            (Apt, "libssl3", "3.0.13", "3.0.14", 3),
            (Apt, "curl", "8.5.0", "8.6.0", 1),
            (Apt, "git", "2.43.0", "2.44.0", 8),
            (FlatUser, "Paper Notes", "1.4.1", "1.4.2", 63),
            (FlatUser, "Meadow Music", "2.4", "2.5", 84),
            (FlatUser, "Prism Studio", "31.0", "31.1", 107),
            (FlatUser, "Stream Player", "3.0.21", "3.0.22", 44),
            (Snap, "Orbit Browser", "145.0", "145.0.1", 91),
            (Snap, "Demo Chat", "1.2.74", "1.2.75", 72),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (source, name, old, new, mb))| {
            Row::new(Package {
                source,
                name: name.into(),
                id: name.into(),
                old: old.into(),
                new: new.into(),
                size: Some(mb * 1024 * 1024),
                security: i < 2,
            })
        })
        .collect();
        Self { initialized: true, rows, sources: vec![Apt, FlatUser, Snap], checked: "12:00".into(), ..Default::default() }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_stages_are_distinct() {
        let log = "dlstatus:1:50.00:Retrieving file 1\npmstatus:curl:12.5000:Unpacking curl";
        assert_eq!(apt_progress(log), Some(("curl", 12.5, "Unpacking curl")));
        assert_eq!(apt_progress("dlstatus:1:40:Retrieving"), Some(("", 40., "Retrieving")));
        assert!(apt_progress("pmstatus:curl:NaN:unpacking").is_none());
    }
    #[test]
    fn selection_retry_and_verification() {
        let mut page = Updates::demo();
        page.rows[0].selected = true;
        page.rows[8].selected = true;
        let jobs = page.plan(false);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].1, ["openssl"]);
        page.rows[0].status = Status::Failed;
        page.rows[8].status = Status::Done;
        assert_eq!(page.plan(true), vec![(Source::Apt, vec!["openssl".into()])]);
        let ids = vec!["openssl".into(), "other".into()];
        let results = verify(&ids, true, Ok(vec![page.rows[0].pkg.clone()]));
        assert_eq!(results[0].1, Status::Failed);
        assert_eq!(results[1].1, Status::Done);
        assert_eq!(verify(&ids, true, Err("offline".into()))[0].1, Status::Unknown);
        assert_eq!(verify(&ids, false, Ok(vec![]))[0].1, Status::Unknown);
    }
    #[test]
    fn background_results_survive_navigation() {
        let mut page = Updates::demo();
        page.installing = true;
        page.total = 1;
        page.rows[0].status = Status::Queued;
        let (tx, rx) = mpsc::sync_channel(4);
        page.rx = Some(rx);
        tx.send(Event::Start(Source::Apt)).unwrap();
        let ctx = Context::default();
        page.poll(&ctx, false, false);
        assert_eq!(page.rows[0].status, Status::Active);
        tx.send(Event::Result(Source::Apt, vec![("openssl".into(), Status::Done)])).unwrap();
        tx.send(Event::End(true, Some(vec!["log".into()]), None)).unwrap();
        assert_eq!(page.poll(&ctx, false, false), Some(true));
        assert!(page.reboot);
        assert_eq!(page.count(), 9);
        assert!(!page.installing);
        assert_eq!(page.history, ["log"]);
    }
    #[test]
    fn bounded_history_round_trip() {
        let mut log = String::new();
        tail(&mut log, &"ą".repeat(40000));
        tail(&mut log, "\rfinish");
        assert!(log.len() <= 32768 && log.ends_with("\nfinish"));
        let path = std::env::temp_dir().join(format!("ltm-{}-{}", std::process::id(), timestamp()));
        fs::create_dir(&path).unwrap();
        let file = path.join("history.json");
        save(&file, std::slice::from_ref(&log)).unwrap();
        assert_eq!(load(&file), [log]);
        fs::remove_file(file).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
