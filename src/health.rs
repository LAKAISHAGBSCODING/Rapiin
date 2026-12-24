//! Pemantau CPU, RAM, SSD, dan baterai. Hanya bekerja selama tab Laptop dibuka.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Battery {
    pub percent: f32,
    pub charging: bool,
    /// Kapasitas penuh sekarang dibanding saat baru, 0-100.
    pub health: Option<f32>,
    pub cycles: Option<u32>,
}

#[derive(Clone)]
pub struct Drive {
    pub name: String,
    pub kind: &'static str,
    /// Penilaian Windows: Some(true) sehat, Some(false) bermasalah.
    pub ok: Option<bool>,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub cpu_name: String,
    pub cores: usize,
    pub cpu: f32,
    pub ram_used: u64,
    pub ram_total: u64,
    pub uptime: u64,
    pub battery: Option<Battery>,
    /// None = belum atau tidak bisa dibaca
    pub drives: Option<Vec<Drive>>,
    /// nama, persen CPU, byte RAM, jumlah proses
    pub apps: Vec<(String, f32, u64, usize)>,
}

pub struct Monitor {
    rx: Receiver<Snapshot>,
    stop: Arc<AtomicBool>,
    pub now: Option<Snapshot>,
    pub cpu_hist: Vec<f32>,
    pub ram_hist: Vec<f32>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn battery(m: &starship_battery::Manager) -> Option<Battery> {
    use starship_battery::units::ratio::percent;
    let b = m.batteries().ok()?.flatten().next()?;
    let h = b.state_of_health().get::<percent>();
    Some(Battery {
        percent: b.state_of_charge().get::<percent>(),
        charging: matches!(b.state(), starship_battery::State::Charging | starship_battery::State::Full),
        health: (h > 1.0).then_some(h.min(100.0)),
        cycles: b.cycle_count().filter(|c| *c > 0),
    })
}

impl Monitor {
    pub fn start(ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = channel();
        let stop: Arc<AtomicBool> = Default::default();
        let s = stop.clone();
        std::thread::spawn(move || {
            use sysinfo::*;
            let mut sys = System::new();
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            let cpu_name = crate::platform::cpu_name();
            let mut last = crate::platform::cpu_times();
            let mgr = starship_battery::Manager::new().ok();
            let mut bat = None;
            let mut drives = None;
            let what = ProcessRefreshKind::nothing().with_cpu().with_memory();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
            let mut n = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(if n == 0 { 400 } else { 1500 }));
                if s.load(Ordering::Relaxed) {
                    return;
                }
                let t = crate::platform::cpu_times();
                let (idle, all) = (t.0.saturating_sub(last.0), t.1.saturating_sub(last.1));
                last = t;
                let cpu = if all > 0 { (100.0 - idle as f32 / all as f32 * 100.0).clamp(0.0, 100.0) } else { 0.0 };
                sys.refresh_memory();
                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
                if n % 20 == 0 {
                    bat = mgr.as_ref().and_then(battery);
                }
                if n == 1 {
                    drives = crate::platform::drive_health();
                }
                n += 1;
                let mut m: HashMap<String, (f32, u64, usize)> = HashMap::new();
                for p in sys.processes().values().filter(|p| p.thread_kind().is_none() && p.pid().as_u32() != 0) {
                    let name = p.name().to_string_lossy();
                    let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                    let e = m.entry(name).or_default();
                    e.0 += p.cpu_usage() / cores as f32;
                    e.1 += p.memory();
                    e.2 += 1;
                }
                let snap = Snapshot {
                    cpu_name: cpu_name.clone(),
                    cores,
                    cpu,
                    ram_used: sys.used_memory(),
                    ram_total: sys.total_memory(),
                    uptime: System::uptime(),
                    battery: bat.clone(),
                    drives: drives.clone(),
                    apps: m.into_iter().map(|(k, v)| (k, v.0, v.1, v.2)).collect(),
                };
                if tx.send(snap).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Monitor { rx, stop, now: None, cpu_hist: vec![], ram_hist: vec![] }
    }

    pub fn poll(&mut self) {
        while let Ok(s) = self.rx.try_recv() {
            for (h, v) in [
                (&mut self.cpu_hist, s.cpu),
                (&mut self.ram_hist, s.ram_used as f32 / s.ram_total.max(1) as f32 * 100.0),
            ] {
                h.push(v);
                if h.len() > 60 {
                    h.remove(0);
                }
            }
            self.now = Some(s);
        }
    }
}
