//! Pencarian yang ikut membaca isi dokumen.

use super::*;
use crate::isi;

type Found = (usize, usize, Vec<(PathBuf, String)>);

#[derive(Default)]
pub struct Deep {
    key: String,
    since: f64,
    rx: Option<Receiver<Found>>,
    stop: Arc<AtomicBool>,
    asked: bool,
    now: (usize, usize),
    pub hits: HashMap<String, String>,
}

impl App {
    fn deep_key(&self) -> String {
        let q = self.search.trim().to_lowercase();
        if !self.cfg.deep || self.tab != Tab::Files || q.chars().count() < 3 || q.contains(['/', '\\']) { return String::new(); }
        format!("{q}\n{}", self.inside.last().map_or(String::new(), |p| p.to_string_lossy().into_owned()))
    }

    pub fn deep_tick(&mut self, ctx: &egui::Context) {
        let key = self.deep_key();
        let now = ctx.input(|i| i.time);
        let d = &mut self.more.deep;
        if key != d.key {
            d.stop.store(true, Ordering::Relaxed);
            self.stale |= !d.hits.is_empty();
            *d = Deep { key, since: now, ..Default::default() };
        }
        if d.key.is_empty() { return; }
        if !d.asked {
            // Tunggu sampai selesai mengetik.
            if now - d.since < 0.45 { ctx.request_repaint_after(std::time::Duration::from_millis(460)); return; }
            if self.files.is_empty() { return; }
            d.asked = true;
            let at = self.inside.last().cloned();
            let mut v: Vec<&Entry> = self.files.iter().filter(|e| !e.cloud && !e.in_app && !e.in_project && isi::fits(&e.name.to_lowercase(), e.size) && at.as_ref().is_none_or(|p| e.folder.starts_with(p))).collect();
            // Dokumen yang baru dipakai dibaca lebih dulu.
            v.sort_by_key(|e| std::cmp::Reverse(e.mtime));
            let v: Vec<_> = v.into_iter().map(|e| (e.path(), e.size, e.mtime)).collect();
            d.now = (0, v.len());
            let words: Vec<String> = d.key.split('\n').next().unwrap_or("").split_whitespace().map(String::from).collect();
            let (tx, rx) = channel();
            d.rx = Some(rx);
            let (stop, c) = (d.stop.clone(), ctx.clone());
            std::thread::spawn(move || isi::search(v, &words, &stop, |a, b, got| { let _ = tx.send((a, b, got)); c.request_repaint(); }));
        }
        while let Some(m) = d.rx.as_ref().map(|r| r.try_recv()) {
            match m {
                Ok((a, b, got)) => {
                    d.now = (a, b);
                    self.stale |= !got.is_empty();
                    d.hits.extend(got.into_iter().map(|(p, t)| (norm_path(&p), t)));
                }
                Err(e) => { if e == std::sync::mpsc::TryRecvError::Disconnected { d.rx = None; } break; }
            }
        }
    }

    /// Potongan kalimat tempat katanya ketemu.
    pub fn snip(&self, e: &Entry) -> Option<&str> {
        if self.more.deep.hits.is_empty() { return None; }
        self.more.deep.hits.get(&e.n()).map(|s| s.as_str())
    }

    pub fn deep_bar(&mut self, ui: &mut Ui) {
        let mut on = self.cfg.deep;
        if toggle(ui, &mut on, "Cari isi dokumen juga") {
            self.cfg.deep = on;
            if !on { isi::forget(); }
            self.save();
        }
        let d = &self.more.deep;
        if !self.cfg.deep || d.key.is_empty() { return; }
        let t = if d.rx.is_some() || !d.asked { if d.now.1 > 0 { format!("Membaca dokumen {} dari {}", num(d.now.0), num(d.now.1)) } else { String::new() } } else { format!("{} dokumen memuat kata itu", num(d.hits.len())) };
        ui.label(RichText::new(t).size(13.0).color(muted()));
    }
}
