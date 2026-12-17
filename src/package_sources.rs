//! Package-manager adapters. Only fixed tools, scopes and validated package identifiers cross the helper boundary.
use crate::{
    commands::{self, success},
    demo,
    updates::safe_package,
};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Apt,
    FlatUser,
    FlatSystem,
    Snap,
    Dnf,
    Pacman,
}
use Source::*;
pub const SOURCES: [Source; 6] = [Apt, FlatUser, FlatSystem, Snap, Dnf, Pacman];
#[derive(Clone, Debug)]
pub struct Package {
    pub source: Source,
    pub id: String,
    pub name: String,
    pub old: String,
    pub new: String,
    pub size: Option<u64>,
    pub security: bool,
}
fn query(program: &str, args: &[&str]) -> Result<String, String> {
    let out = commands::inventory(program, args, 1024 * 1024)?;
    match (program, out.code) {
        ("/usr/bin/dnf", 100) => Ok(out.text),
        ("/usr/bin/pacman", 1) if out.error.trim().is_empty() && out.text.is_empty() => Ok(String::new()),
        _ => success(out),
    }
}
fn amount(raw: &str) -> Option<u64> {
    let raw = raw.trim_start_matches(['<', '>', ' ']);
    let i = raw.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(raw.len());
    let n = raw[..i].parse::<f64>().ok()?;
    let scale = match raw[i..].trim() {
        "B" | "" => 1,
        "kB" | "KB" => 1000,
        "MB" => 1000000,
        "GB" => 1000000000,
        "KiB" => 1024,
        "MiB" => 1048576,
        "GiB" => 1073741824,
        _ => return None,
    };
    Some((n * scale as f64) as u64)
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Apt => "APT",
            FlatUser => "Flatpak (user)",
            FlatSystem => "Flatpak (system)",
            Snap => "Snap",
            Dnf => "DNF",
            Pacman => "pacman",
        }
    }
    fn tool(self) -> &'static str {
        match self {
            Apt => "/usr/bin/apt",
            FlatUser | FlatSystem => "/usr/bin/flatpak",
            Snap => "/usr/bin/snap",
            Dnf => "/usr/bin/dnf",
            Pacman => "/usr/bin/pacman",
        }
    }
    pub fn installed(self) -> bool {
        !demo::enabled() && Path::new(self.tool()).is_file()
    }
    fn scope(self) -> &'static str {
        if self == FlatUser {
            "--user"
        } else {
            "--system"
        }
    }
    fn valid(self, id: &str) -> bool {
        if id.len() > 512 {
            return false;
        }
        match self {
            FlatUser | FlatSystem => {
                let parts: Vec<_> = id.split('/').collect();
                parts.len() == 4 && matches!(parts[0], "app" | "runtime") && parts[1..].iter().all(|s| safe_package(s) && *s != ".." && *s != ".")
            }
            Apt => safe_package(id) && id.as_bytes()[0].is_ascii_alphanumeric() && !id.ends_with('-'),
            Dnf => safe_package(id) && !id.ends_with(".rpm"),
            _ => safe_package(id),
        }
    }
    pub fn scan(self) -> Result<Vec<Package>, String> {
        if demo::enabled() {
            return Err("Demo mode".into());
        }
        let tool = self.tool();
        let mut rows = match self {
            Apt => parse(self, &query(tool, &["list", "--upgradable"])?)?,
            Snap => parse(self, &query(tool, &["refresh", "--list"])?)?,
            Dnf => parse(self, &query(tool, &["-q", "check-update"])?)?,
            Pacman => parse(self, &query(tool, &["-Qu"])?)?,
            FlatUser | FlatSystem => {
                let mut rows = Vec::new();
                for kind in ["app", "runtime"] {
                    let flag = format!("--{kind}");
                    let list = query(tool, &[self.scope(), "list", &flag, "--columns=ref,active,version"])?;
                    let installed: HashMap<_, _> = list
                        .lines()
                        .filter_map(|line| {
                            let mut f = line.split('\t');
                            let id = f.next()?;
                            let commit = f.next()?;
                            Some((id, (commit, f.next().unwrap_or(""))))
                        })
                        .collect();
                    if installed.is_empty() {
                        continue;
                    }
                    let changes = query(tool, &[self.scope(), "remote-ls", "--updates", &flag, "--columns=ref,commit,download-size,version,name"])?;
                    for line in changes.lines().filter(|l| !l.is_empty()) {
                        let mut f = line.split('\t');
                        let id = f.next().unwrap_or_default();
                        let Some(&(active, old)) = installed.get(id) else { continue };
                        let commit = f.next().ok_or("Missing Flatpak commit")?;
                        let size = f.next().and_then(amount);
                        let version = f.next().unwrap_or("");
                        let mut pkg = package(self, &format!("{kind}/{id}"), old, version)?;
                        if old == version || old.is_empty() || version.is_empty() {
                            pkg.old = active.into();
                            pkg.new = commit.into()
                        }
                        pkg.name = f.next().filter(|n| !n.is_empty()).unwrap_or(id).chars().take(128).collect();
                        pkg.size = size;
                        rows.push(pkg);
                    }
                }
                rows
            }
        };
        if rows.len() > 4096 {
            return Err("Too many pending updates".into());
        }
        if !rows.is_empty() {
            match self {
                Apt => apt_sizes(&mut rows),
                Snap | Dnf => {
                    let current = if self == Snap {
                        query(tool, &["list"])
                    } else {
                        query("/usr/bin/rpm", &["-qa", "--qf", "%{NAME}.%{ARCH} %{VERSION}-%{RELEASE}\\n"])
                    };
                    if let Ok(list) = current {
                        let map: HashMap<_, _> = list
                            .lines()
                            .filter_map(|l| {
                                let mut f = l.split_whitespace();
                                Some((f.next()?, f.next()?))
                            })
                            .collect();
                        for row in &mut rows {
                            if let Some(v) = map.get(row.id.as_str()) {
                                row.old = (*v).into()
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(rows)
    }
}
fn package(source: Source, id: &str, old: &str, new: &str) -> Result<Package, String> {
    if !source.valid(id) || old.len() > 512 || new.len() > 512 || new.is_empty() {
        return Err("Invalid package metadata".into());
    }
    Ok(Package { source, id: id.into(), name: id.into(), old: old.into(), new: new.into(), size: None, security: false })
}
fn parse(source: Source, list: &str) -> Result<Vec<Package>, String> {
    let mut rows = vec![];
    for l in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let f: Vec<_> = l.split_whitespace().collect();
        let row = match source {
            Apt if l.starts_with("Listing") => continue,
            Apt if f.len() >= 3 => {
                let (name, repos) = f[0].split_once('/').ok_or("Unknown APT output")?;
                let old = l.split_once("upgradable from: ").map(|(_, v)| v.trim_end_matches(']')).unwrap_or("—");
                let id = if f[2] != "all" && !name.contains(':') { format!("{}:{}", name, f[2]) } else { name.to_string() };
                let mut row = package(source, &id, old, f[1])?;
                row.name = name.into();
                row.security = repos.split(',').any(|r| r.ends_with("-security"));
                row
            }
            Snap if l.starts_with("Name ") || l.starts_with("All snaps up to date") => continue,
            Snap if f.len() >= 4 => {
                let mut row = package(source, f[0], "—", f[1])?;
                row.size = amount(f[3]);
                row
            }
            Dnf if l.starts_with("Obsoleting") || l.starts_with("replacing ") => continue,
            Dnf if f.len() >= 3 && f[0].contains('.') => package(source, f[0], "—", f[1])?,
            Pacman if f.len() >= 4 && f[2] == "->" => package(source, f[0], f[1], f[3])?,
            _ => return Err(format!("Unexpected {} output: {}", source.label(), l.chars().take(160).collect::<String>())),
        };
        rows.push(row);
    }
    Ok(rows)
}
fn apt_sizes(rows: &mut [Package]) {
    for batch in rows.chunks_mut(128) {
        let mut args = vec!["--no-all-versions", "show", "--"];
        args.extend(batch.iter().map(|r| r.id.as_str()));
        let Ok(info) = query("/usr/bin/apt-cache", &args) else { continue };
        for stanza in info.split("\n\n") {
            let field = |key: &str| stanza.lines().find_map(|s| s.strip_prefix(key));
            if let (Some(name), Some(version), Some(size)) = (field("Package: "), field("Version: "), field("Size: ")) {
                if let Some(row) = batch.iter_mut().find(|r| {
                    r.name == name
                        && r.new == version
                        && (!r.id.contains(':') || field("Architecture: ") == r.id.split_once(':').map(|(_, arch)| arch))
                }) {
                    row.size = size.parse().ok()
                }
            }
        }
    }
}
fn transaction(source: Source, ids: &[String]) -> Result<(&'static str, Vec<&str>), String> {
    if ids.is_empty() || ids.len() > 4096 || ids.iter().any(|id| !source.valid(id)) {
        return Err("Unsupported package update".into());
    }
    let (program, mut args) = match source {
        Apt => ("/usr/bin/apt-get", vec!["-o", "APT::Status-Fd=1", "install", "--only-upgrade", "--no-remove", "--yes", "--"]),
        FlatUser | FlatSystem => (source.tool(), vec![source.scope(), "update", "--noninteractive"]),
        Snap => (source.tool(), vec!["refresh"]),
        Dnf => (source.tool(), vec!["upgrade", "--assumeyes", "--"]),
        Pacman => return Ok((source.tool(), vec!["-Syu", "--noconfirm"])),
    };
    args.extend(ids.iter().map(String::as_str));
    Ok((program, args))
}
pub fn helper(label: &str, ids: &[String]) -> Result<String, String> {
    let source = SOURCES.into_iter().find(|s| *s != FlatUser && s.label() == label).ok_or("Unsupported package manager")?;
    let (program, args) = transaction(source, ids)?;
    if demo::enabled() {
        return Err("Demo mode".into());
    }
    // Relay output even when the GUI is in the background. A closed pipe must not abort a transaction.
    success(commands::stream(
        program,
        &args,
        Arc::new(|chunk| {
            let mut pipe = std::io::stdout().lock();
            let _ = pipe.write_all(chunk.as_bytes());
            let _ = pipe.flush();
        }),
    )?)
    .map(|_| String::new())
}
type Job = (Source, Vec<String>);

fn system_plan(jobs: &[Job]) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    for (source, ids) in jobs {
        transaction(*source, ids)?;
        if *source != FlatUser {
            args.push(source.label().to_owned());
            args.push(ids.len().to_string());
            args.extend_from_slice(ids);
        }
    }
    Ok(args)
}

// Validate the complete, immutable argument list before executing the first command.
// The GUI can only advance to the next group, never append packages after authentication.
fn parse_plan(mut args: &[String]) -> Result<Vec<(Source, &[String])>, String> {
    let invalid = "Invalid system update plan";
    let mut groups = Vec::new();
    while let [label, count, rest @ ..] = args {
        let source = SOURCES.into_iter().find(|s| *s != FlatUser && s.label() == label).ok_or(invalid)?;
        if groups.iter().any(|(s, _)| *s == source) {
            return Err(invalid.into());
        }
        let count = count.parse::<usize>().map_err(|_| invalid)?;
        let (ids, next) = rest.split_at_checked(count).ok_or(invalid)?;
        transaction(source, ids)?;
        groups.push((source, ids));
        args = next;
    }
    if !args.is_empty() || groups.is_empty() {
        return Err(invalid.into());
    }
    Ok(groups)
}

fn execute_plan(
    args: &[String],
    mut input: impl Read,
    mut output: impl Write,
    mut run: impl FnMut(Source, &[String]) -> Result<(), String>,
) -> Result<String, String> {
    for (source, ids) in parse_plan(args)? {
        let mut next = [0];
        if input.read_exact(&mut next).is_err() || next != [b'\n'] {
            return Err("Update queue closed".into());
        }
        // Only the helper writes to this pipe. Package output goes to stderr.
        let error = run(source, ids)
            .err()
            .map(|e| {
                let msg = e.trim();
                if msg.is_empty() {
                    "Package update failed".to_string()
                } else {
                    msg[..msg.floor_char_boundary(2048)].to_string()
                }
            })
            .unwrap_or_default();
        output
            .write_all(&(error.len() as u16).to_be_bytes())
            .and_then(|_| output.write_all(error.as_bytes()))
            .and_then(|_| output.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(String::new())
}

pub fn batch_helper(args: &[String]) -> Result<String, String> {
    if demo::enabled() {
        return Err("Demo mode".into());
    }
    execute_plan(args, std::io::stdin().lock(), std::io::stdout().lock(), |source, ids| {
        let (program, args) = transaction(source, ids)?;
        success(commands::stream(
            program,
            &args,
            Arc::new(|chunk| {
                let _ = std::io::stderr().lock().write_all(chunk.as_bytes());
            }),
        )?)
        .map(|_| ())
    })
}

fn read_result(mut pipe: impl Read) -> std::io::Result<Result<(), String>> {
    let mut size = [0; 2];
    pipe.read_exact(&mut size)?;
    let len = u16::from_be_bytes(size) as usize;
    if len == 0 {
        return Ok(Ok(()));
    }
    if len > 2048 {
        return Err(std::io::Error::other("Invalid update result"));
    }
    let mut msg = vec![0; len];
    pipe.read_exact(&mut msg)?;
    Ok(Err(String::from_utf8_lossy(&msg).into_owned()))
}

pub struct Batch {
    child: std::process::Child,
    stderr: Option<std::thread::JoinHandle<()>>,
}
impl Batch {
    pub fn open(jobs: &[Job], report: commands::Listener) -> Result<Option<Self>, String> {
        if demo::enabled() {
            return Err("Demo mode".into());
        }
        let args = system_plan(jobs)?;
        if args.is_empty() {
            return Ok(None);
        }
        let mut command = std::process::Command::new("/usr/bin/pkexec");
        command
            .arg("--disable-internal-agent")
            .arg(std::env::current_exe().map_err(|e| e.to_string())?)
            .args(["--privileged-action", "upgrade-batch"])
            .args(args);
        Self::spawn(command, report).map(Some)
    }
    fn spawn(mut command: std::process::Command, report: commands::Listener) -> Result<Self, String> {
        use std::{os::unix::process::CommandExt, process::Stdio};
        let mut child = command
            .process_group(0)
            .env("LC_ALL", "C")
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut pipe = child.stderr.take().unwrap();
        let stderr = std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                report(&String::from_utf8_lossy(&buf[..n]));
            }
        });
        Ok(Self { child, stderr: Some(stderr) })
    }

    // Outer errors terminate the queue. An inner error belongs to one package manager.
    pub fn advance(&mut self) -> Result<Result<(), String>, String> {
        let result =
            self.child.stdin.as_mut().ok_or("Update queue closed")?.write_all(b"\n").and_then(|_| read_result(self.child.stdout.as_mut().unwrap()));
        result.map_err(|e| match self.finish() {
            Some(126) => "Authentication cancelled.".into(),
            Some(127) => "Authentication was denied or no desktop authentication agent is running.".into(),
            _ => format!("Update helper: {e}"),
        })
    }
    fn finish(&mut self) -> Option<i32> {
        self.child.stdin.take();
        let status = self.child.wait();
        if let Some(thread) = self.stderr.take() {
            let _ = thread.join();
        }
        status.ok()?.code()
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        self.finish();
    }
}

pub fn install_user(ids: &[String], report: commands::Listener) -> Result<(), String> {
    if demo::enabled() {
        return Err("Demo mode".into());
    }
    let (program, args) = transaction(FlatUser, ids)?;
    success(commands::stream(program, &args, report)?).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit read-only smoke test against installed package managers"]
    fn live_inventory() {
        let mut failures = vec![];
        for s in SOURCES.into_iter().filter(|s| s.installed()) {
            match s.scan() {
                Ok(rows) => {
                    println!("{s:?}: {} updates, {} sizes", rows.len(), rows.iter().filter(|r| r.size.is_some()).count());
                    assert!(rows.iter().all(|p| s.valid(&p.id)));
                }
                Err(e) => failures.push((s, e)),
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
    #[test]
    fn package_formats() {
        let rows = parse(Apt, "Listing...\nlibssl3/stable-security,stable 3.2 amd64 [upgradable from: 3.1]\n").unwrap();
        assert!(rows[0].security);
        assert_eq!(rows[0].id, "libssl3:amd64");
        assert_eq!(rows[0].old, "3.1");
        assert_eq!(parse(Snap, "Name Version Rev Size Publisher Notes\neditor 2 123 15MB user -").unwrap()[0].size, Some(15_000_000));
        assert_eq!(parse(Dnf, "editor.x86_64 2:1.9-3 updates").unwrap()[0].id, "editor.x86_64");
        assert_eq!(parse(Pacman, "editor 1 -> 2").unwrap()[0].new, "2");
        assert!(parse(Apt, "garbage").is_err());
        assert_eq!(amount("1.5 MiB"), Some(1572864));
    }
    #[test]
    fn one_system_plan_excludes_user_flatpaks_and_preserves_results() {
        let user = (FlatUser, vec!["app/org.example.Editor/x86_64/stable".into()]);
        let jobs = [
            (Apt, vec!["curl:amd64".into(), "git".into()]),
            user.clone(),
            (Snap, vec!["editor".into()]),
            (FlatSystem, vec!["runtime/org.example.Sdk/x86_64/stable".into()]),
        ];
        let args = system_plan(&jobs).unwrap();
        assert_eq!(parse_plan(&args).unwrap(), vec![(Apt, jobs[0].1.as_slice()), (Snap, jobs[2].1.as_slice()), (FlatSystem, jobs[3].1.as_slice())]);
        assert!(Batch::open(&[user], Arc::new(|_| panic!())).unwrap().is_none());
        let mut output = vec![];
        execute_plan(&args, &b"\n\n\n"[..], &mut output, |source, _| if source == Snap { Err("offline".into()) } else { Ok(()) }).unwrap();
        let mut results = output.as_slice();
        assert_eq!(read_result(&mut results).unwrap(), Ok(()));
        assert_eq!(read_result(&mut results).unwrap(), Err("offline".into()));
        assert_eq!(read_result(&mut results).unwrap(), Ok(()));
        assert!(results.is_empty());
    }
    #[test]
    fn invalid_tail_rejects_all_groups_and_disconnect_stops_before_next() {
        for suffix in ["Snap 1 --help", "Snap 0", "Snap 2 editor", "APT 1 git", "other 1 test", "Snap", "Snap 9999999999999999999999999"] {
            let args = format!("APT 1 git {suffix}").split_whitespace().map(str::to_string).collect::<Vec<_>>();
            assert!(execute_plan(&args, &b"\n\n"[..], std::io::sink(), |_, _| panic!("ran invalid plan")).is_err());
        }
        let args = ["Flatpak (user)", "1", "app/org.example.App/x86_64/stable"].map(str::to_string);
        assert!(parse_plan(&args).is_err());
        let args = system_plan(&[(Apt, vec!["git".into()]), (Snap, vec!["editor".into()])]).unwrap();
        let mut seen = vec![];
        assert!(execute_plan(&args, &b"\n"[..], std::io::sink(), |s, _| {
            seen.push(s);
            Ok(())
        })
        .is_err());
        assert_eq!(seen, [Apt]);
    }
    #[test]
    fn one_child_serves_multiple_steps_and_cancellation_does_not_respawn() {
        // Fixed test fixture, no real authentication, package commands or interpolated arguments.
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", r#"read -r step && printf 'log' >&2 && printf '\000\000' && read -r step && printf '\000\003bad'"#]);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut session = Batch::spawn(command, Arc::new(move |line| tx.send(line.to_owned()).unwrap())).unwrap();
        assert_eq!(session.advance(), Ok(Ok(())));
        assert_eq!(session.advance(), Ok(Err("bad".to_string())));
        drop(session);
        assert_eq!(rx.into_iter().collect::<String>(), "log");
        let mut cancel = std::process::Command::new("/bin/sh");
        cancel.args(["-c", "exit 126"]);
        let mut session = Batch::spawn(cancel, Arc::new(|_| {})).unwrap();
        assert_eq!(session.advance(), Err("Authentication cancelled.".into()));
        assert!(session.advance().is_err());
    }
    #[test]
    fn narrow_package_actions() {
        for source in SOURCES {
            for id in ["--help", "./file", ";id", "bad id", "app/../../other/branch", ""] {
                assert!(transaction(source, &[id.into()]).is_err());
            }
        }
        assert!(helper("Flatpak (user)", &["app/org.example.Editor/x86_64/stable".into()]).is_err());
        assert!(transaction(Apt, &["remove-me-".into()]).is_err());
        let ids = ["example".to_string()];
        assert_eq!(transaction(Pacman, &ids).unwrap().1, ["-Syu", "--noconfirm"]);
        assert!(transaction(Apt, &ids).unwrap().1.contains(&"--no-remove"));
        assert!(transaction(FlatSystem, &["runtime/org.example.Sdk/x86_64/stable".into()]).unwrap().1.contains(&"--system"));
    }
}
