//! Thumbnail dimuat di latar belakang, hanya untuk file yang sedang tampil di layar.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

/// Cadangan untuk JPG dan PNG kalau sistem tidak memberi thumbnail.
fn photo(p: &std::path::Path) -> Option<(usize, usize, Vec<u8>)> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") || std::fs::metadata(p).ok()?.len() > 40 << 20 {
        return None;
    }
    let i = image::open(p).ok()?.thumbnail(256, 256).to_rgba8();
    let (w, h) = (i.width() as usize, i.height() as usize);
    let mut px = i.into_raw();
    for c in px.chunks_exact_mut(4) {
        let a = c[3] as u16;
        for v in &mut c[..3] {
            *v = (*v as u16 * a / 255) as u8;
        }
    }
    Some((w, h, px))
}

pub struct Want {
    pub key: String,
    pub path: PathBuf,
    /// Isi file ada di awan: pakai ikon saja supaya tidak mengunduh.
    pub icon_only: bool,
}

#[derive(Default)]
struct Shared {
    queue: Vec<Want>,
    active: HashSet<String>,
}

pub struct Thumbs {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    rx: Receiver<(String, Option<ColorImage>)>,
    map: HashMap<String, (Option<TextureHandle>, u64)>,
    want: Vec<Want>,
    frame: u64,
}

impl Thumbs {
    pub fn new(ctx: &Context) -> Self {
        let shared: Arc<(Mutex<Shared>, Condvar)> = Default::default();
        let (tx, rx) = channel();
        for _ in 0..2 {
            let (s, tx, ctx) = (shared.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _com = crate::platform::Com::new();
                loop {
                    let w = {
                        let mut g = s.0.lock().unwrap();
                        loop {
                            if let Some(w) = g.queue.pop() {
                                g.active.insert(w.key.clone());
                                break w;
                            }
                            g = s.1.wait(g).unwrap();
                        }
                    };
                    let img = crate::platform::thumbnail(&w.path, w.icon_only)
                        .or_else(|| if w.icon_only { None } else { photo(&w.path) })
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
        Thumbs { shared, rx, map: HashMap::new(), want: vec![], frame: 0 }
    }

    /// Pengganti sementara saat isinya sedang dipinjam.
    pub fn new_empty() -> Self {
        Thumbs { shared: Default::default(), rx: channel().1, map: HashMap::new(), want: vec![], frame: 0 }
    }

    pub fn begin(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok((k, img)) = self.rx.try_recv() {
            let t = img.map(|i| ctx.load_texture(&k, i, TextureOptions::LINEAR));
            self.map.insert(k, (t, self.frame));
        }
        if self.map.len() > 500 {
            let f = self.frame;
            self.map.retain(|_, v| v.1 + 2 > f);
        }
    }

    pub fn get(&mut self, key: &str, path: &std::path::Path, icon_only: bool) -> Option<TextureHandle> {
        if let Some(v) = self.map.get_mut(key) {
            v.1 = self.frame;
            return v.0.clone();
        }
        self.want.push(Want { key: key.into(), path: path.into(), icon_only });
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

    pub fn clear(&mut self) {
        self.map.clear();
    }
}
