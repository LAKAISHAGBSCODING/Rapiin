//! Thumbnail dimuat di latar belakang, hanya untuk file yang sedang tampil di layar.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use crate::platform::Look;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

/// Cadangan untuk JPG dan PNG kalau sistem tidak memberi thumbnail.
pub fn photo(p: &std::path::Path, px: u32) -> Option<(usize, usize, Vec<u8>)> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") || std::fs::metadata(p).ok()?.len() > 40 << 20 {
        return None;
    }
    let i = image::open(p).ok()?.thumbnail(px, px).to_rgba8();
    let (w, h) = (i.width() as usize, i.height() as usize);
    let mut buf = i.into_raw();
    for c in buf.chunks_exact_mut(4) {
        let a = c[3] as u16;
        for v in &mut c[..3] {
            *v = (*v as u16 * a / 255) as u8;
        }
    }
    Some((w, h, buf))
}

pub struct Want {
    pub key: String,
    pub path: PathBuf,
    /// Isi file ada di awan: pakai ikon saja supaya tidak mengunduh.
    pub icon_only: bool,
    pub px: u32,
}

#[derive(Default)]
struct Shared {
    queue: Vec<Want>,
    active: HashSet<String>,
}

pub struct Thumbs {
    pub hold: bool,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    rx: Receiver<(String, Option<ColorImage>)>,
    map: HashMap<String, (Option<TextureHandle>, u64)>,
    want: Vec<Want>,
    frame: u64,
    px: u32,
    keep: usize,
}

impl Thumbs {
    pub fn new(ctx: &Context) -> Self {
        let shared: Arc<(Mutex<Shared>, Condvar)> = Default::default();
        let (tx, rx) = channel();
        for _ in 0..2 {
            let (s, tx, ctx) = (shared.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _com = crate::platform::Com::new();
                crate::platform::gentle();
                loop {
                    let w = {
                        let mut g = s.0.lock().unwrap();
                        loop {
                            if let Some(w) = g.queue.pop() {
                                g.active.insert(w.key.clone());
                                break w;
                            }
                            let (h, t) = s.1.wait_timeout(g, std::time::Duration::from_millis(250)).unwrap();
                            g = h;
                            if t.timed_out() {
                                // Thread ini punya jendela tersembunyi milik Windows; kalau diam saja,
                                // aplikasi lain dan jendela Rapiin bisa ikut menunggu.
                                drop(g);
                                crate::platform::pump();
                                g = s.0.lock().unwrap();
                            }
                        }
                    };
                    let img = crate::platform::thumbnail(&w.path, if w.icon_only { Look::Icon } else { Look::Any }, w.px)
                        .or_else(|| if w.icon_only { None } else { photo(&w.path, w.px) })
                        .map(|(x, y, px)| ColorImage::from_rgba_premultiplied([x, y], &px));
                    let sent = tx.send((w.key.clone(), img)).is_ok();
                    s.0.lock().unwrap().active.remove(&w.key);
                    if !sent {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Thumbs { shared, rx, map: HashMap::new(), want: vec![], hold: false, frame: 0, px: 64, keep: 96 }
    }

    /// Pengganti sementara saat isinya sedang dipinjam.
    pub fn new_empty() -> Self {
        Thumbs { shared: Default::default(), rx: channel().1, map: HashMap::new(), want: vec![], hold: false, frame: 0, px: 64, keep: 96 }
    }

    /// Untuk pratinjau: sedikit gambar, tapi besar.
    pub fn large(ctx: &Context) -> Self {
        Thumbs { px: 1920, keep: 4, ..Self::new(ctx) }
    }

    pub fn loaded(&self, e: &crate::scan::Entry) -> bool {
        let end = e.path().display().to_string();
        self.map.keys().any(|k| k.ends_with(&end))
    }

    pub fn begin(&mut self, ctx: &Context) {
        self.frame += 1;
        // Dicicil: memasang banyak gambar sekaligus membuat satu gambar layar tertahan.
        for n in 0.. {
            if n == 5 { ctx.request_repaint(); break; }
            let Ok((k, img)) = self.rx.try_recv() else { break };
            let t = img.map(|i| ctx.load_texture(&k, i, TextureOptions::LINEAR));
            self.map.insert(k, (t, self.frame));
        }
        if self.map.len() > self.keep {
            // Buang seperempat yang paling lama tidak dilihat, supaya menggulir balik tidak memuat ulang semuanya.
            let mut v: Vec<u64> = self.map.values().map(|v| v.1).collect();
            v.sort_unstable();
            let old = v[v.len() / 4].min(self.frame.saturating_sub(2));
            self.map.retain(|_, v| v.1 > old);
        }
    }

    /// Ukuran gambar mengikuti ukuran di layar, dibulatkan ke kelipatan 64.
    pub fn set_px(&mut self, px: f32) {
        let px = ((px / 64.0).ceil() as u32 * 64).clamp(64, 384);
        // Dua panel dengan ukuran berbeda berbagi gambar yang lebih besar, supaya tidak saling membuang.
        if px != self.px && !(self.hold && px < self.px) {
            self.px = px;
            // Paling banyak sekitar 32 MB gambar yang disimpan.
            self.keep = ((32 << 20) / (px as usize * px as usize * 4)).clamp(96, 800);
            self.map.clear();
        }
    }

    pub fn get(&mut self, e: &crate::scan::Entry) -> Option<TextureHandle> {
        let path = e.path();
        let t = e.mtime.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs());
        let key = format!("{}|{t}|{}", self.px, path.display());
        if let Some(v) = self.map.get_mut(&key) {
            v.1 = self.frame;
            return v.0.clone();
        }
        self.want.push(Want { key, path, icon_only: e.cloud, px: self.px });
        None
    }

    /// Antrean diganti tiap frame, jadi yang sudah tergulir lewat tidak ikut dimuat.
    pub fn end(&mut self) {
        let mut w = std::mem::take(&mut self.want);
        w.reverse();
        let mut g = self.shared.0.lock().unwrap();
        w.retain(|x| !g.active.contains(&x.key));
        g.queue = w;
        if !g.queue.is_empty() {
            self.shared.1.notify_all();
        }
    }
}
