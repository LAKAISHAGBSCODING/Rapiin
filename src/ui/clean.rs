//! Mode bersihkan: foto dan video tampil satu per satu, hapus atau simpan dengan satu tombol.

use super::*;
use crate::player::{self, Player};
use crate::why::Cause;
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq)]
enum Fate { Open, Kept, Gone, Stuck }

enum Order { Drop(usize, Job), Back(usize, PathBuf) }
enum Done { Dropped(usize, Result<(), String>), Restored(usize, Result<PathBuf, String>) }

pub struct Clean {
    list: Vec<(Entry, Fate)>,
    at: usize,
    /// Urutan yang dihapus, untuk diurungkan satu per satu
    trail: Vec<usize>,
    stuck: Vec<(PathBuf, u64, Result<(), String>)>,
    tx: Sender<Order>,
    rx: Receiver<Done>,
    waiting: usize,
    /// File berperingatan perlu ditekan dua kali
    sure: bool,
    /// Sudah tampil di layar, jadi boleh dihapus
    seen: bool,
    since: f64,
    closing: bool,
    msg: Option<String>,
}

impl Clean {
    fn step(&mut self, back: bool) {
        let n = self.list.len();
        // Yang sudah dihapus dilewati. Di ujung daftar muncul ringkasan (at == n).
        let to = if back { (0..self.at).rev().find(|&k| self.list[k].1 != Fate::Gone) } else { Some((self.at + 1..n).find(|&k| self.list[k].1 != Fate::Gone).unwrap_or(n)) };
        if let Some(k) = to { self.go(k); }
    }
    fn go(&mut self, k: usize) {
        (self.at, self.sure, self.seen, self.since) = (k, false, false, 0.0);
    }
    /// Masih ada yang sedang dihapus atau dikembalikan.
    pub fn busy(&self) -> bool {
        self.waiting > 0
    }
    fn gone(&self) -> (usize, u64) {
        self.list.iter().filter(|x| x.1 == Fate::Gone).fold((0, 0), |a, x| (a.0 + 1, a.1 + x.0.size))
    }
}

/// Bisa dilihat di mode ini: foto dan video yang isinya ada di laptop.
pub fn fits(e: &Entry) -> bool {
    !e.cloud && e.lock.is_none() && more::fills(ext_of(&e.name.to_lowercase()))
}

impl App {
    pub fn clean_start(&mut self, ctx: &egui::Context, ids: &[usize], at: Option<usize>) {
        let list: Vec<_> = ids.iter().filter_map(|&i| self.files.get(i)).filter(|e| fits(e)).map(|e| (e.clone(), Fate::Open)).collect();
        if list.is_empty() || self.more.clean.is_some() || self.deleting { return; }
        let first = at.and_then(|i| self.files.get(i)).and_then(|e| list.iter().position(|x| x.0.name == e.name && x.0.folder == e.folder)).unwrap_or(0);
        let (tx, todo) = channel::<Order>();
        let (send, rx) = channel();
        let (cfg, sys, c) = (self.cfg.clone(), self.sys.clone(), ctx.clone());
        // Dihapus di belakang supaya foto berikutnya langsung muncul.
        std::thread::spawn(move || {
            let _com = platform::Com::new();
            for o in todo {
                let r = match o {
                    Order::Drop(k, j) => {
                        player::wait_free(&j.path);
                        let mut r = verify(&j, &cfg, &sys).and_then(|_| platform::recycle(&j.path));
                        // Cuplikannya mungkin baru saja dibaca Windows; coba lagi sebentar.
                        for _ in 0..8 {
                            if r.is_ok() || !j.path.exists() { break; }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            r = verify(&j, &cfg, &sys).and_then(|_| platform::recycle(&j.path));
                        }
                        Done::Dropped(k, r)
                    }
                    Order::Back(k, p) => Done::Restored(k, bring_back(&p)),
                };
                let _ = send.send(r);
                c.request_repaint();
            }
        });
        (self.more.preview, self.more.player, self.more.toast) = (None, None, None);
        self.more.clean = Some(Clean { list, at: first, trail: vec![], stuck: vec![], tx, rx, waiting: 0, sure: false, seen: false, since: 0.0, closing: false, msg: None });
        self.more.screen = true;
        ctx.request_repaint();
    }

    pub fn clean_poll(&mut self) {
        let Some(c) = &mut self.more.clean else { return };
        let mut lines = vec![];
        while let Ok(d) = c.rx.try_recv() {
            c.waiting -= 1;
            match d {
                Done::Dropped(k, Ok(())) => lines.push((c.list[k].0.path(), c.list[k].0.size, Ok(()))),
                Done::Dropped(k, Err(e)) => {
                    c.list[k].1 = Fate::Stuck;
                    c.trail.retain(|x| *x != k);
                    let p = c.list[k].0.path();
                    c.msg = Some(format!("{} belum bisa dihapus: {e}", c.list[k].0.name));
                    lines.push((p.clone(), c.list[k].0.size, Err(e.clone())));
                    c.stuck.push((p, c.list[k].0.size, Err(e)));
                }
                Done::Restored(k, Ok(p)) => {
                    if let Some(n) = p.file_name().and_then(|n| n.to_str()) { c.list[k].0.name = n.into(); }
                    c.list[k].1 = Fate::Open;
                    c.go(k);
                    c.msg = Some(format!("{} dikembalikan", c.list[k].0.name));
                }
                // Ternyata memang belum sempat terhapus.
                Done::Restored(k, Err(_)) if c.list[k].0.path().exists() => { c.list[k].1 = Fate::Open; c.go(k); }
                Done::Restored(k, Err(e)) => { c.trail.push(k); c.msg = Some(format!("Belum bisa dikembalikan: {e}")); }
            }
        }
        let end = c.closing && c.waiting == 0;
        if !lines.is_empty() { self.log(&lines); }
        if !end { return; }
        let c = self.more.clean.take().unwrap();
        let away: Vec<Entry> = c.trail.iter().map(|&k| c.list[k].0.clone()).collect();
        let gone: std::collections::HashSet<String> = away.iter().map(|e| e.n()).collect();
        self.deleting = false;
        (self.stale, self.data) = (true, true);
        if gone.is_empty() && c.stuck.is_empty() { return; }
        self.files.retain(|e| !gone.contains(&e.n()));
        (self.more.last, self.trash) = (None, None);
        self.drop_dups(&gone);
        self.read_disks();
        self.save_index();
        self.more.report_moved = false;
        self.finish(away.iter().map(|e| (e.path(), e.size, Ok(()))).chain(c.stuck).collect(), away.clone());
    }

    pub fn clean_view(&mut self, ctx: &egui::Context) {
        let Some(mut own) = self.more.clean.take() else { return };
        let (m, c) = (&mut self.more, &mut own);
        let (n, at) = (c.list.len(), c.at);
        let now = ctx.input(|i| i.time);
        let item = c.list.get(at).map(|x| x.0.clone());
        let video = item.as_ref().is_some_and(|e| player::plays(ext_of(&e.name.to_lowercase())));
        let path = item.as_ref().map(|e| e.path());
        if m.player.as_ref().is_some_and(|p| Some(&p.path) != path.as_ref()) { m.player = None; }
        if let (true, None, Some(p)) = (video, &m.player, &path) {
            m.player = Some(Player::new(ctx, p, if m.mute { 0.0 } else { m.volume }));
        }
        let (mut del, mut keep, mut back, mut undo, mut end, mut play) = (false, false, false, false, false, false);
        // Tombol yang ditahan tidak dihitung berulang, supaya tidak menghapus beruntun tanpa sengaja.
        ctx.input(|i| for e in &i.events {
            use egui::Key as K;
            if let egui::Event::Key { key, pressed: true, repeat: false, .. } = e {
                match key {
                    K::D | K::Delete => del = true,
                    K::S | K::ArrowRight => keep = true,
                    K::ArrowLeft => back = true,
                    K::Z | K::Backspace => undo = true,
                    K::Space => play = true,
                    K::Escape => end = true,
                    _ => {}
                }
            }
        });
        m.big.begin(ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin::symmetric(28, 18))).show(ctx, |ui| {
            let (count, size) = c.gone();
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(bold(item.as_ref().map_or("Selesai".into(), |e| e.name.chars().take(70).collect::<String>())).size(17.0)));
                    if let Some(e) = &item { ui.label(RichText::new(format!("{}, {}", human(e.size), date(e.mtime))).size(13.0).color(muted())); }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new("Selesai  Esc").min_size(egui::vec2(0.0, 34.0))).clicked() { end = true; }
                    ui.add_space(10.0);
                    ui.label(RichText::new(if count > 0 { format!("{} dari {}  ·  {} dihapus, {}", num((at + 1).min(n)), num(n), num(count), human(size)) } else { format!("{} dari {}", num((at + 1).min(n)), num(n)) }).color(muted()));
                });
            });
            // Garis kemajuan tipis
            let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
            ui.painter().rect_filled(l, 2.0, fill());
            ui.painter().rect_filled(l.with_max_x(l.left() + l.width() * at as f32 / n as f32), 2.0, accent());
            ui.add_space(8.0);
            let bar = if video { 106.0 } else { 62.0 };
            let (r, stage) = ui.allocate_exact_size(ui.available_size() - egui::vec2(0.0, bar), if video { egui::Sense::click() } else { egui::Sense::hover() });
            let Some(e) = &item else {
                let kept = c.list.iter().filter(|x| x.1 == Fate::Kept).count();
                let p = ui.painter();
                p.text(r.center() - egui::vec2(0.0, 34.0), egui::Align2::CENTER_CENTER, "Semua sudah dilihat", egui::FontId::new(26.0, egui::FontFamily::Name("bold".into())), ink());
                p.text(r.center() + egui::vec2(0.0, 4.0), egui::Align2::CENTER_CENTER, format!("{} dihapus ({}), {} disimpan", num(count), human(size), num(kept)), egui::FontId::proportional(16.0), muted());
                if count > 0 { p.text(r.center() + egui::vec2(0.0, 30.0), egui::Align2::CENTER_CENTER, "Yang dihapus masih ada di Recycle Bin.", egui::FontId::proportional(14.0), muted()); }
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - 330.0) / 2.0).max(0.0));
                    if ui.add_enabled(!c.trail.is_empty(), Button::new("Urungkan  Z").min_size(egui::vec2(150.0, 44.0))).clicked() { undo = true; }
                    if ui.add(primary("Selesai", solid()).min_size(egui::vec2(150.0, 44.0))).clicked() { end = true; }
                });
                return;
            };
            let still = m.big.get(e);
            let shown = m.player.as_mut().is_some_and(|p| {
                p.fit((r.width().max(r.height()) * ui.ctx().pixels_per_point()) as u32);
                p.paint(ui, r, still.as_ref().map(|t| t.size_vec2()))
            });
            if let (false, Some(t)) = (shown, &still) {
                let s = t.size_vec2();
                egui::Image::new(t).corner_radius(10).paint_at(ui, egui::Rect::from_center_size(r.center(), s * (r.width() / s.x).min(r.height() / s.y).min(2.0)));
            } else if !shown {
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, if m.big.loaded(e) { "Gambarnya tidak bisa ditampilkan" } else { "Memuat..." }, egui::FontId::proportional(14.0), muted());
            }
            if (shown || still.is_some() || m.big.loaded(e)) && !c.seen { (c.seen, c.since) = (true, now); }
            // Siapkan yang berikutnya supaya langsung muncul.
            if let Some(x) = c.list[at + 1..].iter().find(|x| x.1 != Fate::Gone) { let _ = m.big.get(&x.0); }
            let note = c.msg.clone().or_else(|| e.warn.as_ref().map(|w| format!("{w}. Tekan D dua kali untuk menghapus.")));
            if let Some(t) = note.filter(|_| !c.sure) .or_else(|| c.sure.then(|| "Yakin? Tekan D sekali lagi untuk menghapus.".to_string())) {
                let g = ui.painter().layout_no_wrap(t.chars().take(130).collect(), egui::FontId::proportional(14.0), Color32::WHITE);
                let b = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 26.0), g.size() + egui::vec2(28.0, 16.0));
                ui.painter().rect_filled(b, 12.0, Color32::from_black_alpha(190));
                ui.painter().galley(b.min + egui::vec2(14.0, 8.0), g, Color32::WHITE);
            }
            if video {
                let hit = more::controls(ui, m, r, stage.hovered());
                if hit || stage.clicked() { play = true; }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let big = egui::vec2(150.0, 46.0);
                ui.add_space(((ui.available_width() - 4.0 * 150.0 - 3.0 * ui.spacing().item_spacing.x) / 2.0).max(0.0));
                if ui.add_enabled(at > 0, Button::new(format!("{}  Sebelumnya", ic::CARET_LEFT)).min_size(big)).on_hover_text("Panah kiri").clicked() { back = true; }
                if ui.add_enabled(!c.trail.is_empty(), Button::new("Urungkan  Z").min_size(big)).clicked() { undo = true; }
                if ui.add(primary("Hapus  D", danger()).min_size(big)).on_hover_text("D atau Delete").clicked() { del = true; }
                if ui.add(primary("Simpan  S", solid()).min_size(big)).on_hover_text("S atau panah kanan").clicked() { keep = true; }
            });
        });
        m.big.end();
        if play { if let Some(p) = &mut m.player { p.toggle(ctx, if m.mute { 0.0 } else { m.volume }); } }
        if del || keep || back || undo { c.msg = None; }
        if undo {
            if let Some(k) = c.trail.pop() {
                c.waiting += 1;
                let _ = c.tx.send(Order::Back(k, c.list[k].0.path()));
            }
        } else if back { c.step(true); }
        else if let (Some(e), true) = (&item, del) {
            // Hanya yang sudah benar-benar terlihat yang bisa dihapus.
            if c.seen && now - c.since > 0.08 {
                if e.warn.is_some() && !c.sure { c.sure = true; }
                else {
                    m.player = None;
                    c.list[at].1 = Fate::Gone;
                    c.trail.push(at);
                    c.waiting += 1;
                    let _ = c.tx.send(Order::Drop(at, Job { warn: e.warn.clone(), path: e.path(), size: e.size, mtime: e.mtime }));
                    c.step(false);
                }
            }
        } else if keep && item.is_some() {
            if c.list[at].1 == Fate::Open { c.list[at].1 = Fate::Kept; }
            c.step(false);
        }
        if end {
            c.closing = true;
            (m.player, m.screen) = (None, false);
            m.since = Some(std::time::Instant::now());
            self.deleting = true;
            self.busy = "Menyelesaikan...".into();
        }
        if del || keep || back || undo || end { ctx.request_repaint(); }
        self.more.clean = Some(own);
    }
}

/// Ambil kembali file yang baru dihapus dari Recycle Bin.
fn bring_back(p: &std::path::Path) -> Result<PathBuf, String> {
    let mut drives = platform::drives();
    if let Some(d) = p.ancestors().last() { if !drives.iter().any(|x| x == d) { drives.push(d.into()); } }
    let n = norm_path(p);
    let i = trash::list(&drives).into_iter().find(|i| !i.is_dir && norm_path(&i.orig) == n).ok_or("sudah tidak ada di Recycle Bin")?;
    let r = trash::restore(&i).map_err(|e| Cause::from_io(&e).text())?;
    platform::bin_changed();
    Ok(r)
}
