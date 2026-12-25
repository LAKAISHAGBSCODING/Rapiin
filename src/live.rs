//! Mengikuti perubahan di laptop: file baru, dihapus, atau diganti namanya langsung masuk daftar.

use eframe::egui::Context;
use notify::{RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::rules::{norm_path, system_dir, Config, SysPaths};
use crate::scan::{entry, scan, Entry};

#[derive(Default)]
struct Pile { paths: HashSet<PathBuf>, lost: bool }

pub struct Live {
    _w: notify::RecommendedWatcher,
    pile: Arc<Mutex<Pile>>,
    pub roots: Vec<String>,
}

/// Lebih dari ini lebih murah dipindai ulang.
const MANY: usize = 4000;

pub enum Change {
    /// Alamat dan datanya sekarang; None berarti sudah tidak ada.
    File(PathBuf, Option<Entry>),
    /// Isi satu folder diganti seluruhnya
    Dir(PathBuf, Vec<Entry>),
}

/// Tempat yang memang tidak ditampilkan, dan yang ramai terus oleh Windows sendiri.
fn dull(p: &Path, sys: &SysPaths) -> bool {
    let n = norm_path(p);
    system_dir(&n, sys).is_some() || n.split('/').any(|c| c == "node_modules" || c == "$recycle.bin" || (c.len() > 1 && c.starts_with('.') && c != ".."))
}

impl Live {
    pub fn start(ctx: &Context, roots: &[String], sys: &SysPaths) -> Option<Live> {
        let pile: Arc<Mutex<Pile>> = Default::default();
        let (q, c, s) = (pile.clone(), ctx.clone(), sys.clone());
        let mut w = notify::recommended_watcher(move |r: notify::Result<notify::Event>| {
            let mut g = q.lock().unwrap();
            let was = g.paths.is_empty() && !g.lost;
            match r {
                Ok(e) => {
                    if e.need_rescan() { g.lost = true; }
                    if e.kind.is_access() { return; }
                    for p in e.paths { if g.paths.len() <= MANY && !dull(&p, &s) { g.paths.insert(p); } }
                    if g.paths.len() > MANY { g.lost = true; g.paths.clear(); }
                }
                Err(_) => g.lost = true,
            }
            let now = !g.paths.is_empty() || g.lost;
            drop(g);
            // Cukup sekali membangunkan tampilan; sisanya menunggu giliran yang sama.
            if was && now { c.request_repaint_after(std::time::Duration::from_millis(1300)); }
        }).ok()?;
        for r in roots { let _ = w.watch(Path::new(r), RecursiveMode::Recursive); }
        Some(Live { _w: w, pile, roots: roots.to_vec() })
    }
    pub fn waiting(&self) -> bool {
        let g = self.pile.lock().unwrap();
        !g.paths.is_empty() || g.lost
    }
    /// Ambil yang menumpuk. Err = terlalu banyak, pindai ulang saja.
    pub fn take(&self) -> Result<Vec<PathBuf>, ()> {
        let mut g = self.pile.lock().unwrap();
        let p = std::mem::take(&mut *g);
        if p.lost { Err(()) } else { Ok(p.paths.into_iter().collect()) }
    }
}

/// Lihat keadaan sebenarnya di disk untuk tiap alamat yang berubah.
pub fn resolve(paths: Vec<PathBuf>, cfg: &Config, sys: &SysPaths) -> Vec<Change> {
    let dirs: HashSet<PathBuf> = paths.iter().filter(|p| p.is_dir()).cloned().collect();
    let mut out = vec![];
    for p in paths {
        // Sudah tercakup oleh folder induknya yang juga berubah.
        if dirs.contains(&p) { continue; }
        let e = entry(&p, cfg, sys).filter(|e| !(e.system_attr && (e.name.eq_ignore_ascii_case("desktop.ini") || e.name.eq_ignore_ascii_case("thumbs.db"))));
        out.push(Change::File(p, e));
    }
    for d in &dirs {
        if d.ancestors().skip(1).any(|a| dirs.contains(a)) { continue; }
        out.push(Change::Dir(d.clone(), scan(&[d.to_string_lossy().into_owned()], cfg, sys, &AtomicBool::new(false), |_, _| {}).0));
    }
    let _ = Ordering::Relaxed;
    out
}
