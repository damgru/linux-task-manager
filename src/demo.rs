//! Public-safe fixtures. No procfs, desktop catalog, services or user files are read.
use crate::model::*;

pub fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--demo")
}

fn series(base: f32, amplitude: f32, offset: usize) -> Series {
    (0..HISTORY).map(|i| base + ((i + offset) as f32 * 0.63).sin().abs() * amplitude).collect()
}

pub fn snapshot() -> Snapshot {
    let gib = 1024 * 1024 * 1024;
    let rows = [
        (200, 0, "Orbit Browser", true, 612, 4.2),
        (201, 200, "Orbit renderer", false, 180, 1.3),
        (202, 200, "Orbit network", false, 42, 0.4),
        (300, 0, "Paper Notes", true, 84, 0.2),
        (400, 0, "Meadow Music", true, 126, 0.6),
        (500, 0, "Task Manager", true, 48, 0.3),
        (600, 0, "demo-session", false, 32, 0.1),
        (601, 600, "demo-compositor", false, 96, 1.1),
        (602, 600, "demo-audio", false, 18, 0.2),
        (603, 600, "demo-notifications", false, 12, 0.0),
        (700, 0, "demo-service-host", false, 24, 0.1),
        (701, 700, "demo-network", false, 16, 0.2),
        (702, 700, "demo-scheduler", false, 8, 0.0),
        (703, 700, "demo-device-manager", false, 14, 0.0),
        (800, 0, "demo-indexer", false, 38, 0.4),
        (801, 800, "demo-index-worker", false, 22, 0.2),
    ];
    let mut snapshot = Snapshot {
        processes: rows
            .into_iter()
            .map(|(pid, parent, name, app, mb, cpu)| Process {
                pid,
                parent,
                start: pid as u64,
                name: name.into(),
                command: format!("/opt/demo/{name}"),
                user: "demo".into(),
                uid: 1000,
                status: "Sleeping".into(),
                cpu,
                memory: mb * 1024 * 1024,
                read_rate: 8192.0,
                write_rate: 4096.0,
                io_available: true,
                ticks: 250,
                threads: 4,
                app,
                ..Default::default()
            })
            .collect(),
        cpu: 98.1,
        load: Some([0.84, 0.72, 0.65]),
        cpu_name: "Demo 14-Core Hybrid Processor".into(),
        cores: 20,
        telemetry: Default::default(),
        cpu_history: vec![Series::new(); 20],
        cpu_total: Series::new(),
        mem_history: series(32.0, 3.0, 0),
        mem_total: 16 * gib,
        mem_available: 11 * gib,
        mem_cached: 2 * gib,
        swap_total: 4 * gib,
        swap_free: 4 * gib,
        uptime: 45296,
        threads: 384,
        disks: vec![Disk {
            name: "nvme0n1".into(),
            model: "Demo NVMe SSD".into(),
            kind: "SSD (NVMe)".into(),
            size: 512 * gib,
            busy: 4.0,
            read_rate: 2_400_000.0,
            write_rate: 640_000.0,
            history: series(1.0, 8.0, 0),
        }],
        networks: vec![Network {
            name: "demo-ethernet".into(),
            received: 1_250_000.0,
            sent: 240_000.0,
            total_received: 256 * 1024 * 1024,
            total_sent: 48 * 1024 * 1024,
            rx_history: series(80_000.0, 1_200_000.0, 0),
            tx_history: series(10_000.0, 240_000.0, 8),
            mac: "02:00:00:00:00:01".into(),
            state: "up".into(),
            physical: true,
            wireless: false,
        }],
        gpus: vec![Gpu {
            name: "Demo Graphics 8 GB".into(),
            busy: Some(9.0),
            used: Some(gib),
            total: Some(8 * gib),
            temperature: Some(42.0),
            history: series(2.0, 12.0, 0),
            bus: "0000:01:00.0".into(),
            encoder: Some(3.0),
            decoder: Some(0.0),
            power: Some(24.0),
            driver: "Demo driver".into(),
            source: "Fictional demonstration data".into(),
            memory_history: series(10.0, 3.0, 0),
            encode_history: series(0.0, 4.0, 4),
            decode_history: series(0.0, 1.0, 0),
            ..Default::default()
        }],
        scan_ms: 0.0,
        error: None,
        sampled: 1,
    };
    demo_cpu(&mut snapshot);
    update_process_totals(&mut snapshot.processes);
    snapshot
}

pub fn services() -> Vec<Service> {
    ["audio", "desktop", "network", "notifications", "scheduler", "storage", "updates"]
        .into_iter()
        .map(|name| Service {
            name: format!("demo-{name}.service"),
            description: format!("Demo {name} service"),
            state: "running".into(),
            scope: "system".into(),
        })
        .collect()
}

pub fn startups() -> Vec<Startup> {
    ["Meadow Music", "Paper Notes", "Demo notifications"]
        .into_iter()
        .map(|name| Startup {
            name: name.into(),
            command: format!("/opt/demo/{name}"),
            enabled: true,
            file: String::new(),
            source: "Demo".into(),
            filename: format!("demo-{name}.desktop"),
        })
        .collect()
}

pub fn application_histories(cpu: f32, memory: u64, io: f32) -> [Series; 3] {
    [series(cpu * 0.55, cpu * 0.45, 0), series(memory as f32 * 0.9, memory as f32 * 0.1, 5), series(io * 0.4, io * 0.6, 11)]
}

fn demo_cpu(snapshot: &mut Snapshot) {
    use crate::cpu::{Kind, Thread};
    let c = &mut snapshot.telemetry;
    c.physical = Some(14);
    c.critical = Some(100.);
    c.turbo = Some(true);
    c.profile = "performance".into();
    c.heat = Some(true);
    c.total_ms = Some(685000);
    c.duration_ms = Some(491);
    for id in 0..20 {
        let fast = id < 12;
        c.threads.push(Thread {
            id,
            core: Some((0, if fast { id / 2 } else { id - 6 })),
            kind: if fast { Kind::Performance } else { Kind::Efficiency },
            group: Some(if fast { id as usize / 2 } else { id as usize - 12 }),
            mhz: None,
            base: Some(if fast { 2600. } else { 1900. }),
            max: Some(if !fast {
                4100.
            } else if (4..8).contains(&id) {
                5400.
            } else {
                5200.
            }),
        });
    }
    for i in 0..HISTORY {
        let x = i as f32;
        let ramp = ((x - 19.) / 10.).clamp(0., 1.);
        let hot = ((x - 29.) / 18.).clamp(0., 1.);
        let noise = if i + 1 == HISTORY { 0. } else { (x * 1.7).sin() * 0.5 + (x * 0.42).cos() };
        let load = (34. + ramp * 64.1 + noise * (6. - 4. * ramp)).min(100.);
        for (t, h) in c.threads.iter_mut().zip(&mut snapshot.cpu_history) {
            t.mhz = Some(if t.kind == Kind::Performance {
                2800. + 1400. * ramp - 1800. * hot + noise * 160.
            } else {
                1800. + 1200. * ramp - 1100. * hot + noise * 120.
            });
            h.push_back((load + (x * 0.73 + t.id as f32).sin() * (15. - 13. * ramp)).min(100.));
        }
        snapshot.cpu_total.push_back(load);
        c.record(x as f64, load, Some(62. + ramp * 24. + hot * 11. + noise * 1.6));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixtures_are_complete_and_monitor_never_starts_a_collector() {
        let monitor = Monitor::demo();
        let guard = monitor.latest.lock().unwrap();
        let data = guard.as_ref().unwrap();
        assert_eq!(data.cpu_history.len(), data.cores);
        assert_eq!(data.cpu_total.len(), HISTORY);
        assert_eq!(data.processes[0].total_memory, (612 + 180 + 42) * 1024 * 1024);
        assert!(data.processes.iter().all(|p| p.user == "demo" && p.command.starts_with("/opt/demo/")));
        assert!(data.processes.iter().filter(|p| p.parent != 0).all(|p| data.processes.iter().any(|parent| parent.pid == p.parent)));
        assert_eq!(data.networks[0].mac, "02:00:00:00:00:01");
        assert!(startups().iter().all(|s| s.file.is_empty()));
        assert!(services().iter().all(|s| s.name.starts_with("demo-")));
    }
}
