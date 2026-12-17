//! CPU topology and telemetry, sampled only on the collector thread.
use crate::model::HISTORY;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Performance,
    Efficiency,
    #[default]
    Unknown,
}
#[derive(Clone, Default)]
pub struct Thread {
    pub id: u32,
    pub core: Option<(u32, u32)>,
    pub kind: Kind,
    pub group: Option<usize>,
    pub mhz: Option<f32>,
    pub base: Option<f32>,
    pub max: Option<f32>,
}
#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub at: f64,
    pub load: f32,
    pub mean: Option<f32>,
    pub fast: Option<f32>,
    pub efficient: Option<f32>,
    pub temp: Option<f32>,
}
#[derive(Clone, Default)]
pub struct Cpu {
    pub threads: Vec<Thread>,
    pub physical: Option<usize>,
    pub fastest: Option<f32>,
    pub maximum: Option<f32>,
    pub measured: usize,
    pub samples: VecDeque<Sample>,
    pub critical: Option<f32>,
    pub turbo: Option<bool>,
    pub profile: String,
    pub heat: Option<bool>,
    pub power: Option<bool>,
    pub duration_ms: Option<u64>,
    pub total_ms: Option<u64>,
}
impl Cpu {
    pub fn latest(&self) -> Sample {
        self.samples.back().copied().unwrap_or_default()
    }
    pub fn record(&mut self, at: f64, load: f32, temp: Option<f32>) {
        let mean = |kind: Option<Kind>| {
            let mut count = 0;
            let mut sum = 0.;
            for mhz in self.threads.iter().filter(|t| kind.is_none_or(|k| k == t.kind)).filter_map(|t| t.mhz) {
                sum += mhz;
                count += 1;
            }
            (count > 0).then(|| sum / count as f32)
        };
        self.measured = self.threads.iter().filter(|t| t.mhz.is_some()).count();
        self.fastest = self.threads.iter().filter_map(|t| t.mhz).reduce(f32::max);
        self.maximum = self.threads.iter().filter_map(|t| t.max).reduce(f32::max);
        let sample = Sample { at, load, temp, mean: mean(None), fast: mean(Some(Kind::Performance)), efficient: mean(Some(Kind::Efficiency)) };
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }
}
fn read(path: impl AsRef<Path>) -> String {
    let mut buf = String::new();
    if let Ok(f) = fs::File::open(path) {
        let _ = f.take(4096).read_to_string(&mut buf);
    }
    buf.trim().into()
}
fn num(path: impl AsRef<Path>) -> Option<u64> {
    read(path).parse().ok()
}
fn frequency(path: impl AsRef<Path>) -> Option<f32> {
    num(path).filter(|v| *v > 0 && *v <= 100_000_000).map(|v| v as f32 / 1000.)
}
fn contains(list: &str, id: u32) -> bool {
    list.split(',').any(|range| {
        let (lo, hi) = range.split_once('-').unwrap_or((range, range));
        matches!((lo.parse::<u32>(),hi.parse::<u32>()),(Ok(a),Ok(b)) if (a..=b).contains(&id))
    })
}
fn temperature(path: &Path) -> Option<f32> {
    read(path).parse::<i32>().ok().filter(|v| (-40000..=200000).contains(v)).map(|v| v as f32 / 1000.)
}
fn sensors(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut result = vec![];
    for dir in fs::read_dir(root).into_iter().flatten().flatten().take(128) {
        let path = dir.path();
        let driver = read(path.join("name"));
        if !matches!(driver.as_str(), "coretemp" | "k10temp" | "zenpower") {
            continue;
        }
        for label in fs::read_dir(&path).into_iter().flatten().flatten().take(1024) {
            let file = label.file_name();
            let Some(stem) = file.to_str().and_then(|s| s.strip_suffix("_label")).filter(|s| s.starts_with("temp")) else { continue };
            let name = read(label.path());
            if name.starts_with("Package id ") || name == "Tctl" {
                result.push((path.join(format!("{stem}_input")), path.join(format!("{stem}_crit"))));
            }
        }
    }
    result
}
#[derive(Default)]
struct Counter {
    path: PathBuf,
    previous: Option<u64>,
}
impl Counter {
    fn new(path: PathBuf) -> Self {
        Self { path, previous: None }
    }
    fn delta(&mut self) -> Option<u64> {
        let before = self.previous;
        self.previous = num(&self.path);
        self.previous?.checked_sub(before?)
    }
}
fn changed(counters: &mut [Counter]) -> Option<bool> {
    let mut active = None;
    for c in counters {
        if let Some(n) = c.delta() {
            active = Some(active.unwrap_or(false) || n > 0)
        }
    }
    active
}
pub struct Probe {
    start: Instant,
    root: PathBuf,
    sensors: Vec<(PathBuf, PathBuf)>,
    thermal: Vec<Counter>,
    power: Vec<Counter>,
    time: Option<Counter>,
    frequencies: Vec<PathBuf>,
}
impl Probe {
    pub fn new() -> Self {
        Self { start: Instant::now(), root: "/sys".into(), sensors: vec![], thermal: vec![], power: vec![], time: None, frequencies: vec![] }
    }
    fn discover(&mut self, cpu: &mut Cpu, ids: &[u32]) {
        let sys = self.root.join("devices/system/cpu");
        let fast = read(self.root.join("devices/cpu_core/cpus"));
        let efficient = read(self.root.join("devices/cpu_atom/cpus"));
        self.sensors = sensors(&self.root.join("class/hwmon"));
        self.thermal.clear();
        self.power.clear();
        self.time = None;
        self.frequencies.clear();
        let mut packages = HashSet::new();
        let mut cores = HashSet::new();
        let mut pcores = HashMap::new();
        let mut ecores = HashMap::new();
        for &id in ids {
            let path = sys.join(format!("cpu{id}"));
            let freq = path.join("cpufreq");
            let topology = path.join("topology");
            let socket = read(topology.join("physical_package_id")).parse().ok();
            let core = socket.zip(read(topology.join("core_id")).parse().ok());
            if let Some(pair) = core {
                cores.insert(pair);
            }
            let kind = if contains(&efficient, id) {
                Kind::Efficiency
            } else if contains(&fast, id) {
                Kind::Performance
            } else {
                Kind::Unknown
            };
            let group = core.and_then(|key| {
                let map = match kind {
                    Kind::Performance => &mut pcores,
                    Kind::Efficiency => &mut ecores,
                    Kind::Unknown => return None,
                };
                let index = map.len();
                Some(*map.entry(key).or_insert(index))
            });
            cpu.threads.push(Thread {
                group,
                id,
                core,
                kind,
                mhz: None,
                base: frequency(freq.join("base_frequency")),
                max: frequency(freq.join("cpuinfo_max_freq")),
            });
            self.frequencies.push(freq.join("scaling_cur_freq"));
            // Package counters are mirrored on every logical CPU of the same socket.
            if packages.insert(socket) {
                let heat = path.join("thermal_throttle");
                let count = heat.join("package_throttle_count");
                if count.exists() {
                    self.thermal.push(Counter::new(count))
                }
                self.time = Some(Counter::new(heat.join("package_throttle_total_time_ms")));
            }
            for (name, counters) in [("powercap", &mut self.power), ("overtemp", &mut self.thermal)] {
                let file = freq.join("throttle_stats").join(name);
                if file.exists() {
                    counters.push(Counter::new(file))
                }
            }
        }
        if packages.len() != 1 {
            self.time = None
        }
        if !ids.is_empty() && cpu.threads.iter().all(|t| t.core.is_some()) {
            cpu.physical = Some(cores.len());
        }
    }
    pub fn sample(&mut self, cpu: &mut Cpu, load: f32) {
        for (thread, path) in cpu.threads.iter_mut().zip(&self.frequencies) {
            thread.mhz = frequency(path)
        }
        let sys = self.root.join("devices/system/cpu");
        cpu.turbo = match num(sys.join("intel_pstate/no_turbo")) {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => match num(sys.join("cpufreq/boost")) {
                Some(0) => Some(false),
                Some(1) => Some(true),
                _ => None,
            },
        };
        cpu.profile = read(self.root.join("firmware/acpi/platform_profile"));
        let hottest = self.sensors.iter().filter_map(|(path, crit)| Some((temperature(path)?, crit))).max_by(|a, b| a.0.total_cmp(&b.0));
        cpu.critical = hottest.and_then(|(_, crit)| temperature(crit));
        cpu.heat = changed(&mut self.thermal);
        cpu.power = changed(&mut self.power);
        cpu.duration_ms = self.time.as_mut().and_then(Counter::delta);
        cpu.total_ms = self.time.as_ref().and_then(|c| c.previous);
        if cpu.duration_ms.is_some_and(|v| v > 0) {
            cpu.heat = Some(true)
        }
        cpu.record(self.start.elapsed().as_secs_f64(), load, hottest.map(|(temp, _)| temp));
    }
    pub fn sync(&mut self, cpu: &mut Cpu, stat: &str) -> bool {
        let ids = stat
            .lines()
            .take_while(|line| line.starts_with("cpu"))
            .skip(1)
            .filter_map(|line| line.split_whitespace().next()?.strip_prefix("cpu")?.parse::<u32>().ok());
        if cpu.threads.iter().map(|t| t.id).eq(ids.clone()) {
            return false;
        }
        *cpu = Cpu::default();
        self.discover(cpu, &ids.collect::<Vec<_>>());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_clocks_and_history() {
        let mut cpu = Cpu::default();
        for (kind, mhz) in [(Kind::Performance, Some(2500.)), (Kind::Performance, None), (Kind::Efficiency, Some(1500.))] {
            cpu.threads.push(Thread { kind, mhz, ..Default::default() });
        }
        for i in 0..100 {
            cpu.record(i as f64, 50., None);
        }
        assert_eq!(cpu.samples.len(), HISTORY);
        assert_eq!(cpu.samples[0].at, 40.);
        assert_eq!(cpu.measured, 2);
        assert_eq!(cpu.latest().mean, Some(2000.));
        assert_eq!(cpu.latest().fast, Some(2500.));
        assert_eq!(cpu.latest().efficient, Some(1500.));
        assert_eq!(cpu.fastest, Some(2500.));
        cpu.threads.clear();
        cpu.record(101., 0., None);
        assert!(cpu.latest().mean.is_none() && cpu.fastest.is_none());
    }
    #[test]
    fn sparse_ids_shared_counters_and_resets() {
        let mut probe = Probe::new();
        probe.root = std::env::temp_dir().join(format!("ltm-cpu-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&probe.root).unwrap();
        let root = probe.root.clone();
        let put = |file: &str, v: &str| {
            let p = root.join(file);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, v).unwrap();
        };
        let cpu_file = |id: u32, s: &str, value: &str| put(&format!("devices/system/cpu/cpu{id}/{s}"), value);
        for id in [0, 2, 7] {
            cpu_file(id, "topology/core_id", if id == 7 { "4" } else { "0" });
            cpu_file(id, "topology/physical_package_id", "0");
            cpu_file(id, "cpufreq/scaling_cur_freq", if id == 7 { "1800000" } else { "2700000" });
            cpu_file(id, "cpufreq/cpuinfo_max_freq", if id == 7 { "4100000" } else { "5400000" });
        }
        put("devices/cpu_core/cpus", "0-2,5");
        put("devices/cpu_atom/cpus", "7");
        put("devices/system/cpu/intel_pstate/no_turbo", "0");
        put("class/hwmon/hwmon3/name", "coretemp");
        put("class/hwmon/hwmon3/temp1_label", "Package id 0");
        put("class/hwmon/hwmon3/temp1_input", "97000");
        put("class/hwmon/hwmon3/temp1_crit", "100000");
        let time = "thermal_throttle/package_throttle_total_time_ms";
        let count = "thermal_throttle/package_throttle_count";
        let power = "cpufreq/throttle_stats/powercap";
        cpu_file(0, time, "80");
        cpu_file(0, count, "20");
        cpu_file(7, power, "1");
        let mut c = Cpu::default();
        let stat = "cpu 123\ncpu0 12\ncpu2 14\ncpu7 99\nintr 3";
        assert!(probe.sync(&mut c, stat));
        probe.sample(&mut c, 97.);
        assert_eq!(c.physical, Some(2));
        assert_eq!(c.threads[2].id, 7);
        assert_eq!(c.threads[0].group, c.threads[1].group);
        assert_eq!(c.threads[2].kind, Kind::Efficiency);
        assert_eq!(c.latest().mean, Some(2400.));
        assert_eq!(c.maximum, Some(5400.));
        assert_eq!(c.latest().temp, Some(97.));
        assert_eq!(c.critical, Some(100.));
        assert_eq!(c.turbo, Some(true));
        assert!(c.heat.is_none() && c.power.is_none());
        assert!(!probe.sync(&mut c, stat));
        probe.sample(&mut c, 98.);
        assert_eq!(c.heat, Some(false));
        cpu_file(0, time, "90");
        cpu_file(0, count, "24");
        cpu_file(7, power, "2");
        probe.sample(&mut c, 98.);
        assert_eq!(c.duration_ms, Some(10));
        assert_eq!(c.heat, Some(true));
        assert_eq!(c.power, Some(true));
        cpu_file(0, count, "0");
        cpu_file(0, time, "0");
        probe.sample(&mut c, 90.);
        assert_eq!(c.heat, None);
        assert_eq!(c.duration_ms, None);
        assert!(probe.sync(&mut c, "cpu 123\ncpu0 12\ncpu1 14\ncpu7 99"));
        assert!(c.samples.is_empty());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "read-only check of live CPU telemetry"]
    fn live_cpu() {
        let mut probe = Probe::new();
        let mut c = Cpu::default();
        probe.sync(&mut c, &fs::read_to_string("/proc/stat").unwrap());
        for _ in 0..3 {
            let start = Instant::now();
            probe.sample(&mut c, 0.);
            println!("read {:?}, {} logical, {:?} cores, {} measured, mean {:?}, fastest {:?}, max {:?}, temp {:?}, heat {:?}, duration {:?}, power {:?}, turbo {:?}, profile {}",start.elapsed(),c.threads.len(),c.physical,c.measured,c.latest().mean,c.fastest,c.maximum,c.latest().temp,c.heat,c.duration_ms,c.power,c.turbo,c.profile);
            if c.measured > 0 {
                assert!(c.latest().mean.unwrap() <= c.fastest.unwrap() + 0.1);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        assert!(!c.threads.is_empty());
    }
}
