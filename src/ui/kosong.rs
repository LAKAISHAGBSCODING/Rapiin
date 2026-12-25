//! Folder yang tidak punya file untuk ditampilkan: kosong, cuma berisi folder kosong, atau isinya tersembunyi.

use super::more::{modal, Toast};
use super::*;
use std::path::Path;

/// Isi sebenarnya dari satu folder, termasuk yang tidak ditampilkan di daftar.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hold { files: usize, size: u64, dirs: usize, sample: String, shut: bool }

impl Hold {
    fn hollow(&self) -> bool { self.files == 0 && !self.shut }
    fn text(&self) -> String {
        if self.shut { return "Ada bagian yang tidak bisa dibaca".into(); }
        if self.files > 0 { return format!("Berisi {} file ({}) yang tidak ditampilkan, misalnya {}", num(self.files), human(self.size), self.sample); }
        if self.dirs > 0 { format!("Kosong, cuma berisi {} folder yang juga kosong", num(self.dirs)) } else { "Folder kosong".into() }
    }
}

/// Hitung isinya. Catatan tampilan milik Windows seperti desktop.ini tidak dianggap isi.
pub fn weigh(p: &Path) -> Hold {
    let mut h = Hold::default();
    for e in walkdir::WalkDir::new(p).min_depth(1).follow_links(false).into_iter().take(50_000) {
        let Ok(e) = e else { h.shut = true; continue };
        if e.file_type().is_dir() { h.dirs += 1; continue; }
        if matches!(e.file_name().to_string_lossy().to_lowercase().as_str(), "desktop.ini" | "thumbs.db" | ".ds_store") { continue; }
        if h.files == 0 { h.sample = e.path().strip_prefix(p).unwrap_or(e.path()).to_string_lossy().into_owned(); }
        h.files += 1;
        h.size += e.metadata().map_or(0, |m| m.len());
    }
    h
}

type Weighed = (PathBuf, Hold);

pub struct Hollow {
    map: HashMap<PathBuf, Option<Hold>>,
    link: (std::sync::mpsc::Sender<Weighed>, Receiver<Weighed>),
    /// Baru dibuat dari sini: selalu terlihat walau masih kosong
    pub fresh: std::collections::HashSet<PathBuf>,
    /// Menunggu jawaban sebelum dihapus
    pub ask: Option<Vec<Weighed>>,
    open: bool,
}

impl Hollow {
    pub fn new() -> Self { Hollow { map: HashMap::new(), link: channel(), fresh: Default::default(), ask: None, open: false } }
    /// Isi folder ini berubah, jadi anak-anaknya perlu dihitung ulang.
    pub fn renew(&mut self, parent: &Path) { self.map.retain(|k, _| k.parent() != Some(parent)); }
    fn weigh(&mut self, ctx: &egui::Context, v: &[PathBuf]) {
        while let Ok((p, h)) = self.link.1.try_recv() { self.map.insert(p, Some(h)); }
        let todo: Vec<PathBuf> = v.iter().filter(|p| !self.map.contains_key(*p)).cloned().collect();
        if todo.is_empty() { return; }
        for p in &todo { self.map.insert(p.clone(), None); }
        let (tx, c) = (self.link.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            platform::gentle();
            for p in todo { let h = weigh(&p); if tx.send((p, h)).is_err() { return; } }
            c.request_repaint();
        });
    }
}

impl App {
    pub fn empties(&mut self, ui: &mut Ui) {
        if self.sifted() { return; }
        let Some(p) = self.here() else { return };
        let ctx = ui.ctx().clone();
        let Some(kids) = self.more.side.list(&ctx, &p) else { return };
        let have: std::collections::HashSet<&Path> = self.albums.iter().map(|a| &*a.path).collect();
        let v: Vec<PathBuf> = kids.into_iter().map(|k| k.0).filter(|k| !have.contains(&**k) && system_dir(&norm_path(k), &self.sys).is_none()).collect();
        if v.is_empty() { return; }
        let m = &mut self.more.hollow;
        m.weigh(&ctx, &v);
        let hollow: Vec<Weighed> = v.iter().filter_map(|p| Some((p.clone(), m.map.get(p)?.clone()?))).filter(|x| x.1.hollow()).collect();
        let mut acts = vec![];
        // Sedikit saja: langsung tampil. Banyak: cukup satu baris yang bisa dibuka.
        let few = v.len() <= 3;
        if !few {
            ui.horizontal(|ui| {
                let text = format!("{}  {} folder tanpa file", if m.open { ic::CARET_DOWN } else { ic::CARET_RIGHT }, num(v.len()));
                let r = ui.add(Button::new(RichText::new(text).size(13.0).color(muted())).frame(false)).on_hover_text("Folder yang kosong, atau isinya tidak ditampilkan di daftar");
                // Sedang menyeret sesuatu ke sini: buka supaya bisa dipilih.
                if r.clicked() || (!m.open && egui::DragAndDrop::has_any_payload(&ctx) && ui.rect_contains_pointer(r.rect)) { m.open ^= true; }
                if hollow.len() > 1 && ui.add(Button::new(RichText::new(format!("Hapus {} yang kosong", num(hollow.len()))).size(13.0).color(accent())).frame(false)).clicked() { m.ask = Some(hollow.clone()); }
            });
        }
        let shown: Vec<(PathBuf, Option<Hold>)> = v.iter().filter(|p| few || m.open || m.fresh.contains(*p)).take(300).map(|p| (p.clone(), m.map.get(p).cloned().flatten())).collect();
        if !shown.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for (d, h) in &shown {
                    let g = ui.painter().layout_no_wrap(transfer::short(d), egui::FontId::proportional(14.0), ink());
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 46.0, 32.0), egui::Sense::click());
                    ui.painter().rect_filled(r, 10.0, if resp.hovered() { hover() } else { card_bg() });
                    seni::folder(ui, egui::Rect::from_center_size(egui::pos2(r.left() + 19.0, r.center().y), egui::vec2(22.0, 22.0)), side::AMBER);
                    ui.painter().galley(egui::pos2(r.left() + 35.0, r.center().y - g.size().y / 2.0), g, ink());
                    if transfer::landing(ui, r) { acts.push(Act::Land(d.clone())); }
                    if resp.clicked() { self.inside.push(d.as_path().into()); self.stale = true; }
                    resp.on_hover_text(h.as_ref().map_or("Membaca isinya...".into(), |h| h.text())).context_menu(|ui| {
                        if ui.button("Ganti nama").clicked() { acts.push(Act::RenameDir(d.clone())); ui.close_menu(); }
                        if ui.button("Sematkan di samping").clicked() { self.pin(d); ui.close_menu(); }
                        if ui.add_enabled(self.rx.is_none(), Button::new(RichText::new("Hapus").color(danger()))).clicked() { acts.push(Act::DropDir(d.clone())); ui.close_menu(); }
                    });
                }
            });
        }
        ui.add_space(2.0);
        for a in acts { self.apply(&ctx, a); }
    }

    /// Yang benar-benar kosong langsung dibuang; yang ada isinya ditanya dulu.
    pub fn drop_dir(&mut self, ctx: &egui::Context, p: &Path) {
        if let Err(t) = self.may_sweep(p) { self.more.toast = Toast::new(t, vec![]); return; }
        let h = weigh(p);
        let one = vec![(p.to_path_buf(), h)];
        if one[0].1.hollow() { self.sweep(ctx, one); } else { self.more.hollow.ask = Some(one); }
    }

    fn may_sweep(&self, p: &Path) -> Result<(), String> {
        if let Some(t) = crate::shift::fixed(p, &self.sys) { return Err(t.replace("dipindah", "dihapus")); }
        let n = norm_path(p);
        if self.cfg.in_use_folders.iter().any(|f| inside(&n, f) || inside(f, &n)) || self.cfg.in_use_files.iter().any(|f| inside(f, &n)) { return Err("Folder ini atau isinya kamu tandai Dipakai. Lepas dulu tandanya.".into()); }
        Ok(())
    }

    fn sweep(&mut self, ctx: &egui::Context, v: Vec<Weighed>) {
        if self.rx.is_some() { self.more.toast = Toast::new("Tunggu pekerjaan yang sedang berjalan selesai dulu".into(), vec![]); return; }
        let v: Vec<(PathBuf, Hold, Result<(), String>)> = v.into_iter().map(|(p, h)| { let ok = self.may_sweep(&p); (p, h, ok) }).collect();
        self.busy = "Memindahkan ke Recycle Bin...".into();
        self.deleting = true;
        self.more.toast = None;
        self.spawn(ctx, move |send, cancel| {
            let _com = platform::Com::new();
            let (all, mut out) = (v.len(), vec![]);
            for (i, (p, h, ok)) in v.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { out.push((p, 0, Err("Dihentikan".into()))); continue; }
                send(Msg::Progress(format!("Memindahkan ke Recycle Bin... {} dari {all}", i + 1)));
                // Dihitung lagi tepat sebelumnya: kalau isinya bertambah sejak kamu lihat, jangan dibuang.
                let now = weigh(&p);
                let r = ok.and_then(|_| if now.files > h.files || (now.shut && !h.shut) { Err("Isinya bertambah sejak tadi, cek lagi dulu".into()) } else { platform::recycle(&p) });
                out.push((p, now.size, r));
            }
            send(Msg::Swept(out));
        });
    }

    pub fn swept(&mut self, r: Vec<(PathBuf, u64, Result<(), String>)>) {
        self.deleting = false;
        self.log(&r);
        self.kids_again(r.iter().map(|x| x.0.clone()));
        self.trash = None;
        let ok = r.iter().filter(|x| x.2.is_ok()).count();
        let mut t = match (ok, &r[..]) { (0, _) => "Belum ada yang terhapus".into(), (1, [one]) => format!("Folder {} masuk Recycle Bin", transfer::short(&one.0)), _ => format!("{} folder masuk Recycle Bin", num(ok)) };
        if let Some((p, e)) = r.iter().find_map(|x| Some((&x.0, x.2.as_ref().err()?))) { t += &format!(". {}: {e}", transfer::short(p)); }
        self.more.toast = Toast::new(t, vec![]);
    }

    pub fn sweep_modal(&mut self, ctx: &egui::Context) {
        let Some(v) = &self.more.hollow.ask else { return };
        let (mut go, mut no) = (false, false);
        let hide = modal("hapus-folder", ctx, 460.0, |ui| {
            if let [(p, h)] = &v[..] {
                ui.add(egui::Label::new(bold(format!("Hapus folder {}?", transfer::short(p))).size(20.0)).wrap());
                ui.add(egui::Label::new(RichText::new(format!("{}.", h.text())).color(if h.hollow() { muted() } else { locked() })).wrap());
            } else {
                ui.heading(format!("Hapus {} folder kosong?", num(v.len())));
                egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| for (p, h) in v {
                    ui.add(egui::Label::new(p.file_name().unwrap_or_default().to_string_lossy()).truncate()).on_hover_text(h.text());
                });
            }
            ui.add(egui::Label::new(RichText::new("Masuk Recycle Bin dulu, jadi masih bisa dikembalikan.").color(muted())).wrap());
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add_enabled(self.rx.is_none(), primary("Hapus", danger())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go { let v = self.more.hollow.ask.take().unwrap(); self.sweep(ctx, v); } else if no || hide { self.more.hollow.ask = None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn kosong_atau_tersembunyi() {
        let d = std::env::temp_dir().join(format!("rapiin_ks_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/b/c")).unwrap();
        fs::create_dir_all(d.join("isi/.git")).unwrap();
        fs::write(d.join("a/b/desktop.ini"), "x").unwrap();
        fs::write(d.join("isi/.git/config"), "1234").unwrap();
        let (a, b) = (weigh(&d.join("a")), weigh(&d.join("isi")));
        assert!(a.hollow() && a.dirs == 2, "{a:?}");
        assert!(!b.hollow() && b.files == 1 && b.size == 4 && b.sample.contains("config"), "{b:?}");
        assert!(weigh(&d.join("a/b/c")) == Hold::default());
        assert!(!weigh(&d.join("tidak-ada")).hollow());
        fs::remove_dir_all(&d).unwrap();
    }
}
