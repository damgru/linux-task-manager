use super::*;
use cpu::{Cpu, Kind, Sample};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    Limits,
    Thread(u32),
}

fn decimal(value: f32, precision: usize) -> String {
    let s = format!("{value:.precision$}");
    if i18n::polish() {
        s.replace('.', ",")
    } else {
        s
    }
}
fn ghz(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |m| format!("{} GHz", decimal(m / 1000., 2)))
}
fn degrees(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |n| format!("{n:.0} °C"))
}
fn yes(value: Option<bool>) -> &'static str {
    tr(match value {
        Some(true) => "Yes",
        Some(false) => "No",
        None => "Not reported",
    })
}
fn colors(ctx: &Context) -> [Color32; 3] {
    if ctx.style().visuals.dark_mode {
        [Color32::from_rgb(104, 196, 223), Color32::from_rgb(183, 160, 237), Color32::from_rgb(255, 157, 128)]
    } else {
        [Color32::from_rgb(13, 111, 144), Color32::from_rgb(102, 66, 170), Color32::from_rgb(166, 60, 30)]
    }
}
pub fn sidebar(data: &Snapshot) -> String {
    format!("{:.0}%  {} {}", data.cpu, ghz(data.telemetry.latest().mean), tr("avg."))
}
fn duration(cpu: &Cpu) -> f64 {
    cpu.samples.front().map_or(0., |s| cpu.latest().at - s.at)
}
fn axis(ui: &mut Ui, c: &Cpu) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let secs = duration(c);
    if secs > 0. {
        for i in 0..=6 {
            let label = if i == 6 {
                tr("now").into()
            } else {
                format!("−{} s", decimal((secs * (6 - i) as f64 / 6.) as f32, if secs < 10. { 1 } else { 0 }))
            };
            let anchor = match i {
                0 => Align2::LEFT_CENTER,
                6 => Align2::RIGHT_CENTER,
                _ => Align2::CENTER_CENTER,
            };
            ui.painter().text(r.left_center() + vec2(r.width() * i as f32 / 6., 0.), anchor, label, FontId::proportional(12.), muted(ui.ctx()));
        }
    }
}
fn heading(ui: &mut Ui, name: &str, right: &str) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    text(ui.painter(), r.left_center(), name, 15., fg(ui.ctx()));
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, right, FontId::proportional(13.), muted(ui.ctx()));
    r
}
fn summary(ui: &mut Ui, data: &Snapshot) {
    let c = &data.telemetry;
    let latest = c.latest();
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 94.), Sense::hover());
    let narrow = w < 790.;
    let notes = [
        format!(
            "{} · {}",
            c.physical.map(|n| format!("{} {n}", tr("Cores"))).unwrap_or_else(|| tr("CPU").into()),
            format_args!("{} {}", tr("Threads"), data.cores)
        ),
        format!("{} {}/{}", tr("Readings"), c.measured, data.cores),
        format!("{}  {}", tr(if c.turbo == Some(true) { "Max Turbo" } else { "Maximum" }), ghz(c.maximum)),
        format!("{}  {}", tr("Critical"), degrees(c.critical)),
    ];
    let values = [format!("{}%", decimal(data.cpu, 1)), ghz(latest.mean), ghz(c.fastest), degrees(latest.temp)];
    for (i, title) in ["Utilization", "Average clock", "Fastest core", "CPU temperature"].into_iter().enumerate() {
        let x = r.left() + w * [0., 0.22, 0.495, 0.76][i];
        if i > 0 {
            ui.painter().vline(x - 10., r.top() + 9. ..=r.bottom() - 10., Stroke::new(1., line(ui.ctx())));
        }
        let color = if i == 3 && c.heat == Some(true) { colors(ui.ctx())[2] } else { fg(ui.ctx()) };
        text(ui.painter(), pos2(x, r.top() + 19.), title, if narrow { 12. } else { 14. }, muted(ui.ctx()));
        text(ui.painter(), pos2(x, r.top() + 46.), &values[i], if narrow { 22. } else { 29. }, color);
        text(ui.painter(), pos2(x, r.top() + 73.), &notes[i], if narrow { 11. } else { 13. }, muted(ui.ctx()));
    }
}
fn limits(ui: &mut Ui, c: &Cpu) -> bool {
    let hot = c.heat == Some(true);
    let power = c.power == Some(true);
    if !hot && !power {
        return false;
    }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
    let col = colors(ui.ctx())[2];
    ui.painter().rect_filled(r, 4., col.gamma_multiply(if resp.hovered() { 0.18 } else { 0.10 }));
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3., r.height())), 2., col);
    let title = match (hot, power) {
        (true, true) => "Thermal and power limits",
        (true, _) => "Thermal throttling",
        _ => "Power limit",
    };
    let pos = r.left_center() + vec2(21., 0.);
    ui.painter().circle_stroke(pos, 9., Stroke::new(1.5, col));
    ui.painter().text(pos, Align2::CENTER_CENTER, "!", FontId::proportional(14.), col);
    let label = ui.painter().text(pos + vec2(18., 0.), Align2::LEFT_CENTER, tr(title), FontId::proportional(15.), col);
    let clip = Rect::from_min_max(pos2(label.right() + 12., r.top()), r.max - vec2(100., 0.));
    let reason = if hot && !power && clip.width() > 390. { "High temperature limited CPU performance." } else { "Detected during the last sample." };
    text(&ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())), clip.left_center(), reason, 13., fg(ui.ctx()));
    ui.painter().text(r.right_center() - vec2(14., 0.), Align2::RIGHT_CENTER, tr("Details"), FontId::proportional(14.), col);
    ui.add_space(6.);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
fn chart(ui: &mut Ui, h: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 0., shell(ui.ctx()));
    let pen = Stroke::new(1., line(ui.ctx()));
    for i in 0..=18 {
        p.vline(rect.left() + rect.width() * i as f32 / 18., rect.y_range(), pen);
    }
    for i in 0..=4 {
        p.hline(rect.x_range(), rect.top() + rect.height() * i as f32 / 4., pen);
    }
    rect
}
fn x_at(c: &Cpu, r: Rect, s: &Sample) -> f32 {
    r.right() - r.width() * ((c.latest().at - s.at) / duration(c).max(0.001)) as f32
}
fn trace(ui: &Ui, c: &Cpu, r: Rect, max: f32, color: Color32, mut get: impl FnMut(&Sample) -> Option<f32>) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut prev = None;
    let mut mesh = Mesh::default();
    for s in &c.samples {
        let point = get(s).map(|v| pos2(x_at(c, r, s), r.bottom() - r.height() * (v / max).clamp(0., 1.)));
        if let (Some(a), Some(b)) = (prev, point) {
            let i = mesh.vertices.len() as u32;
            for pt in [a, b, pos2(a.x, r.bottom()), pos2(b.x, r.bottom())] {
                mesh.colored_vertex(pt, color.gamma_multiply(0.115));
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 1, i + 2, i + 3);
            p.line_segment([a, b], Stroke::new(1.65, color));
        }
        prev = point;
    }
    p.add(Shape::mesh(mesh));
    if let Some(pt) = prev {
        p.circle_filled(pt, 3., color);
    }
}
fn overview(ui: &mut Ui, c: &Cpu, height: f32) {
    let [blue, purple, orange] = colors(ui.ctx());
    let last = c.latest();
    let h = ((height - 112.) / 3.).max(66.);
    heading(ui, "CPU utilization", "100%");
    let load = chart(ui, h);
    trace(ui, c, load, 100., blue, |s| Some(s.load));
    let max = c.maximum.into_iter().chain(c.samples.iter().flat_map(|s| [s.mean, s.fast, s.efficient].into_iter().flatten())).reduce(f32::max);
    let label = heading(ui, "Average clock", &ghz(max));
    let clock = chart(ui, h);
    if let Some(max) = max {
        if last.fast.is_some() && last.efficient.is_some() {
            for (name, value, color, offset) in [("P-Core", last.fast, blue, -82.), ("E-Core", last.efficient, purple, 82.)] {
                ui.painter().text(
                    label.center() + vec2(offset + if label.width() < 660. { 26. } else { 0. }, 0.),
                    Align2::CENTER_CENTER,
                    format!("{name}  {}", ghz(value)),
                    FontId::proportional(13.),
                    color,
                );
            }
            trace(ui, c, clock, max, blue, |s| s.fast);
            trace(ui, c, clock, max, purple, |s| s.efficient);
        } else {
            trace(ui, c, clock, max, blue, |s| s.mean);
        }
    }
    let ceiling = c.samples.iter().filter_map(|s| s.temp).fold(c.critical.unwrap_or(100.).max(1.), f32::max);
    heading(ui, "CPU temperature", &degrees(c.critical.or(last.temp).map(|_| ceiling)));
    let heat = chart(ui, h);
    trace(ui, c, heat, ceiling, orange, |s| s.temp);
    if let Some(crit) = c.critical {
        let y = heat.bottom() - heat.height() * crit / ceiling;
        ui.painter().add(Shape::dashed_line(&[pos2(heat.left(), y), pos2(heat.right(), y)], Stroke::new(1., orange), 5., 4.));
    }
    for (r, missing) in [(heat, last.temp.is_none()), (clock, last.mean.is_none())] {
        if missing {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Not reported"), FontId::proportional(14.), muted(ui.ctx()));
        }
    }
    let area = load.union(heat);
    if let Some(pos) = ui.interact(area, ui.id().with("cpu-history"), Sense::hover()).hover_pos() {
        if let Some(s) = c.samples.iter().min_by(|a, b| (x_at(c, area, a) - pos.x).abs().total_cmp(&(x_at(c, area, b) - pos.x).abs())) {
            let x = x_at(c, area, s);
            for r in [load, clock, heat] {
                ui.painter().vline(x, r.y_range(), Stroke::new(1., muted(ui.ctx())));
            }
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), ui.id().with("cpu-values"), |ui| {
                ui.strong(if last.at == s.at { tr("now").into() } else { format!("−{} s", decimal((last.at - s.at) as f32, 1)) });
                ui.label(format!("{}  {}%", tr("Utilization"), decimal(s.load, 1)));
                ui.label(format!("{}  {}", tr("Average clock"), ghz(s.mean)));
                if s.fast.is_some() && s.efficient.is_some() {
                    ui.colored_label(blue, format!("P-Core  {}", ghz(s.fast)));
                    ui.colored_label(purple, format!("E-Core  {}", ghz(s.efficient)));
                }
                ui.colored_label(orange, format!("{}  {}", tr("Temperature"), degrees(s.temp)));
            });
        }
    }
    axis(ui, c);
}
fn logical(ui: &mut Ui, d: &Snapshot, height: f32, low: bool) -> Option<Detail> {
    let c = &d.telemetry;
    let [blue, purple, _] = colors(ui.ctx());
    let w = ui.available_width();
    let cols = if w >= 850. {
        4
    } else if w >= 660. {
        3
    } else {
        2
    };
    let cols = cols.min(c.threads.len().max(1));
    let rows = c.threads.len().div_ceil(cols).max(1);
    let h = if low { 32. } else { ((height - 54.) / rows as f32 - 6.).max(66.) };
    let row_height = h + 6.;
    ui.horizontal(|ui| {
        ui.set_height(30.);
        for (kind, name, color) in [(Kind::Performance, "P-Core", blue), (Kind::Efficiency, "E-Core", purple)] {
            let n = c.threads.iter().filter(|t| t.kind == kind).count();
            if n > 0 {
                let cores =
                    c.threads.iter().filter(|t| t.kind == kind).filter_map(|t| t.group).max().map(|n| format!("{} × ", n + 1)).unwrap_or_default();
                ui.label(RichText::new(format!("{cores}{name} · {} {n}", tr("Threads"))).size(13.).color(color));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(tr(if low || w < 650. { "Select a CPU" } else { "Click a CPU for details" })).size(12.).color(muted(ui.ctx())));
        });
    });
    let mut open = None;
    ScrollArea::vertical().id_salt("cpu-grid").max_height((height - 54.).max(140.)).auto_shrink([false, false]).show_rows(
        ui,
        row_height,
        rows,
        |ui, range| {
            let width = (ui.available_width() + 7.) / cols as f32;
            for row in range {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::hover());
                for col in 0..cols {
                    let i = row * cols + col;
                    let Some(t) = c.threads.get(i) else { continue };
                    let tile = Rect::from_min_size(r.min + vec2(width * col as f32, 0.), vec2(width - 7., h));
                    let resp = ui.interact(tile, ui.id().with(("logical", t.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    let (prefix, color) = match t.kind {
                        Kind::Performance => ("P", blue),
                        Kind::Efficiency => ("E", purple),
                        Kind::Unknown => ("", blue),
                    };
                    let p = ui.painter().with_clip_rect(tile.intersect(ui.clip_rect()));
                    p.rect_filled(tile, 2., color.gamma_multiply(if resp.hovered() { 0.19 } else { 0.06 }));
                    let center = tile.left_top() + vec2(7., 15.);
                    let size = if tile.width() < 195. {
                        11.
                    } else if tile.width() < 215. {
                        12.
                    } else {
                        13.
                    };
                    text(&p, center, format!("CPU {}  {prefix}{}", t.id, t.group.map(|n| n.to_string()).unwrap_or_default()), size, color);
                    p.text(pos2(tile.right() - 7., center.y), Align2::RIGHT_CENTER, ghz(t.mhz), FontId::proportional(size), fg(ui.ctx()));
                    if let Some(history) = d.cpu_history.get(i) {
                        if let Some(v) = history.back() {
                            p.text(
                                pos2(
                                    tile.right()
                                        - if size < 12. {
                                            69.
                                        } else if size < 13. {
                                            76.
                                        } else {
                                            83.
                                        },
                                    center.y,
                                ),
                                Align2::RIGHT_CENTER,
                                format!("{v:.0}%"),
                                FontId::proportional(size),
                                fg(ui.ctx()),
                            );
                        }
                        if !low {
                            let plot = Rect::from_min_max(tile.min + vec2(0., 29.), tile.max);
                            let mut values = history.iter();
                            trace(ui, c, plot, 100., color, |_| values.next().copied());
                        }
                    }
                    p.rect_stroke(tile, 2., Stroke::new(1., color.gamma_multiply(0.35)), StrokeKind::Inside);
                    if resp.clicked() {
                        open = Some(Detail::Thread(t.id))
                    }
                }
            }
        },
    );
    if !low {
        axis(ui, c);
    }
    open
}
fn bottom(ui: &mut Ui, d: &Snapshot) {
    let c = &d.telemetry;
    let t = d.uptime;
    ui.add_space(6.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
    let p = ui.painter();
    p.hline(r.x_range(), r.top(), Stroke::new(1., line(ui.ctx())));
    let w = r.width();
    let small = w < 800.;
    for (i, (k, v)) in [
        ("Processes", d.processes.len().to_string()),
        ("Threads", d.threads.to_string()),
        ("Up time", format!("{}:{:02}:{:02}:{:02}", t / 86400, t / 3600 % 24, t / 60 % 60, t % 60)),
    ]
    .into_iter()
    .enumerate()
    {
        let x = r.left() + w * [0., 0.117, 0.22][i];
        text(p, pos2(x, r.top() + 19.), k, 12., muted(ui.ctx()));
        text(p, pos2(x, r.top() + 42.), v, if small { 15. } else { 20. }, fg(ui.ctx()));
    }
    let profile = match c.profile.as_str() {
        "" => tr("Not reported"),
        "performance" => tr("Performance"),
        "balanced" => tr("Balanced"),
        "low-power" => tr("Power saving"),
        "balanced-performance" => tr("Balanced performance"),
        s => s,
    };
    let turbo = tr(match c.turbo {
        Some(true) => "Enabled",
        Some(false) => "Disabled",
        None => "Not reported",
    });
    for (i, (label, value)) in [
        ("Turbo Boost", turbo.to_string()),
        ("Power profile", profile.to_string()),
        ("Architecture", std::env::consts::ARCH.into()),
        ("Collector time", format!("{} ms", decimal(d.scan_ms, 1))),
    ]
    .into_iter()
    .enumerate()
    {
        let x = r.left() + w * if i < 2 { 0.40 } else { 0.73 };
        let y = r.top() + 20. + (i % 2) as f32 * 23.;
        let size = if w < 600. {
            10.
        } else if small {
            11.
        } else {
            13.
        };
        text(p, pos2(x, y), label, size, muted(ui.ctx()));
        let end = if i < 2 { r.left() + w * 0.695 } else { r.right() };
        let clip = Rect::from_min_max(pos2(x + if small { 73. } else { 94. }, y - 11.), pos2(end, y + 11.));
        p.with_clip_rect(clip.intersect(ui.clip_rect())).text(pos2(end, y), Align2::RIGHT_CENTER, value, FontId::proportional(size), fg(ui.ctx()));
    }
}
fn details(ctx: &Context, d: &Snapshot, detail: Detail) -> bool {
    let c = &d.telemetry;
    let response = Modal::new(Id::new("cpu-detail")).show(ctx, |ui| {
        ui.set_width(475.);
        ui.spacing_mut().item_spacing.y = 9.;
        let mut facts = vec![];
        match detail {
            Detail::Thread(id) => {
                ui.heading(format!("CPU {id}"));
                if let Some((i, t)) = c.threads.iter().enumerate().find(|(_, t)| t.id == id) {
                    let kind = match t.kind {
                        Kind::Performance => "P-Core",
                        Kind::Efficiency => "E-Core",
                        _ => "Unknown",
                    };
                    if let Some((socket, core)) = t.core {
                        let siblings = c.threads.iter().filter(|s| s.core == t.core).map(|s| format!("CPU {}", s.id)).collect::<Vec<_>>().join(", ");
                        ui.label(format!("{} {socket} · {} {core} · {siblings}", tr("Socket"), tr("Core")));
                    }
                    facts.extend([
                        ("Core type", tr(kind).into()),
                        ("Utilization", d.cpu_history.get(i).and_then(|h| h.back()).map_or_else(|| "—".into(), |v| format!("{}%", decimal(*v, 1)))),
                        ("Current clock", ghz(t.mhz)),
                        ("Base clock", ghz(t.base)),
                        ("Maximum", ghz(t.max)),
                    ]);
                } else {
                    ui.label(tr("Not reported"));
                }
            }
            Detail::Limits => {
                ui.heading(tr("CPU diagnostics"));
                ui.label(tr("Limits reflect the last sampling interval. Turbo is a maximum for one core, not a sustained speed for all cores."));
                let elapsed = c.samples.iter().rev().nth(1).map(|s| c.latest().at - s.at);
                facts.extend([
                    ("CPU temperature", degrees(c.latest().temp)),
                    ("Critical", degrees(c.critical)),
                    ("Thermal throttling", yes(c.heat).into()),
                    ("Power limit", yes(c.power).into()),
                    ("Sampling interval", elapsed.map_or_else(|| "—".into(), |e| format!("{} s", decimal(e as f32, 2)))),
                    ("Throttled during interval", c.duration_ms.map_or_else(|| "—".into(), |n| format!("{n} ms"))),
                    (
                        "Throttled since boot",
                        c.total_ms.map_or_else(|| "—".into(), |v| format!("{} h {} min {} s", v / 3600000, v / 60000 % 60, v / 1000 % 60)),
                    ),
                ]);
            }
        }
        ui.separator();
        for (k, v) in facts {
            ui.horizontal(|ui| {
                ui.label(tr(k));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.strong(v);
                });
            });
        }
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.button(tr("Close")).clicked()).inner
    });
    response.inner || response.should_close()
}
impl TaskManager {
    pub(super) fn cpu_page(&mut self, ui: &mut Ui, d: &Snapshot) {
        let c = &d.telemetry;
        self.perf_heading(ui, "CPU", &d.cpu_name);
        let old = self.settings.logical;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let mut x = r.left();
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1., line(ui.ctx())));
        for (logical, label) in [(false, tr("Overview").to_string()), (true, format!("{} ({})", tr("Logical processors"), d.cores))] {
            let active = self.settings.logical == logical;
            let rect = ui.painter().text(
                pos2(x, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.),
                if active { fg(ui.ctx()) } else { muted(ui.ctx()) },
            );
            let hit = Rect::from_min_max(pos2(x, r.top()), pos2(rect.right(), r.bottom()));
            if active {
                ui.painter().hline(hit.x_range(), r.bottom() - 1., Stroke::new(3., ACCENT));
            }
            if ui.interact(hit, ui.id().with(("cpu-tab", logical)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.settings.logical = logical
            }
            x = rect.right() + 26.;
        }
        if old != self.settings.logical && self.screenshot.is_none() && !demo::enabled() {
            if let Err(e) = self.settings.save() {
                self.notify(format!("{}: {e}", tr("Could not save preferences")), true)
            }
        }
        let btn = Rect::from_min_max(r.right_top() - vec2(112., 0.), r.max);
        let resp = ui.interact(btn, ui.id().with("diagnostics"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().text(
            btn.right_center(),
            Align2::RIGHT_CENTER,
            tr("Diagnostics"),
            FontId::proportional(14.),
            if resp.hovered() { ACCENT } else { muted(ui.ctx()) },
        );
        if resp.clicked() {
            self.cpu_detail = Some(Detail::Limits)
        }
        if r.width() > 750. {
            ui.painter().text(
                btn.left_center() - vec2(20., 0.),
                Align2::RIGHT_CENTER,
                format!("{} {} · {} s", c.samples.len(), tr("samples"), decimal(duration(c) as f32, 1)),
                FontId::proportional(13.),
                muted(ui.ctx()),
            );
        }
        let h = ui.available_height();
        ScrollArea::vertical().id_salt("cpu-body").auto_shrink([false, false]).show(ui, |ui| {
            let start = ui.cursor().top();
            summary(ui, d);
            if limits(ui, c) {
                self.cpu_detail = Some(Detail::Limits)
            }
            let height = (h - (ui.cursor().top() - start) - 74.).max(268.);
            if self.settings.logical {
                if let Some(open) = logical(ui, d, height, self.settings.low_memory) {
                    self.cpu_detail = Some(open)
                }
            } else if self.settings.low_memory {
                ui.label(tr("CPU graphs are disabled in low memory mode."));
            } else {
                overview(ui, c, height)
            }
            bottom(ui, d);
        });
        if let Some(detail) = self.cpu_detail {
            if details(ui.ctx(), d, detail) {
                self.cpu_detail = None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_accounts_for_irregular_sampling() {
        let mut c = Cpu::default();
        for t in [10., 11., 15.] {
            c.record(t, 0., None);
        }
        let r = Rect::from_min_size(pos2(24., 0.), vec2(100., 50.));
        assert_eq!(x_at(&c, r, &c.samples[0]), 24.);
        assert_eq!(x_at(&c, r, &c.samples[1]), 44.);
        assert_eq!(x_at(&c, r, &c.samples[2]), 124.);
    }
}
