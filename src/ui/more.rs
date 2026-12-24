//! Pratinjau cepat, pindah file, file mirip, proyek kode, aplikasi terpasang, dan pengingat ruang.

use super::*;
use crate::why::Cause;
use crate::{apps, index, mover, projects, similar};

const TEXT: &[&str] = &[
    "txt", "md", "log", "json", "csv", "yml", "yaml", "xml", "html", "css", "js", "ts", "py", "rs", "php", "java", "kt",
    "dart", "c", "cpp", "h", "cs", "go", "sql", "sh", "ini", "toml", "srt",
];

pub struct More {
    /// file di bawah kursor pada gambar terakhir, dan yang terakhir diklik
    pub hover: Option<usize>,
    pub last: Option<usize>,
    preview: Option<PathBuf>,
    big: Thumbs,
    text: (PathBuf, String),
    dest: Option<PathBuf>,
    pub similar: Option<Vec<Vec<String>>>,
    pub sim: bool,
    pub report_moved: bool,
    heavy: Option<Vec<projects::Heavy>>,
    heavy_rx: Option<Receiver<(Vec<projects::Heavy>, Option<(usize, usize, u64, bool)>)>>,
    heavy_ask: bool,
    heavy_fail: bool,
    apps: Option<Vec<apps::AppInfo>>,
    apps_rx: Option<Receiver<Vec<apps::AppInfo>>>,
    apps_sort: u8,
    apps_q: String,
    app_ask: Option<usize>,
    index_rx: Option<Receiver<Vec<Entry>>>,
    hide_low: bool,
    pub startup: bool,
}

impl More {
    pub fn new(ctx: &egui::Context) -> Self {
        More {
            hover: None, last: None, preview: None, big: Thumbs::large(ctx), text: Default::default(), dest: None, similar: None,
            sim: false, report_moved: false, heavy: None, heavy_rx: None, heavy_ask: false, heavy_fail: false, apps: None, apps_rx: None, apps_sort: 0,
            apps_q: String::new(), app_ask: None, index_rx: None, hide_low: false, startup: platform::at_startup(),
        }
    }
    pub fn preview_open(&self) -> bool {
        self.preview.is_some()
    }
}

fn index_file() -> PathBuf {
    platform::known("Local").unwrap_or_else(std::env::temp_dir).join("Rapiin").join("indeks.bin")
}

/// Kalimat untuk tiap drive yang sisa ruangnya di bawah batas.
pub fn low_drives() -> Vec<String> {
    low_list(load_cfg().0.low_pct)
}

fn low_list(pct: u32) -> Vec<String> {
    platform::drives().iter().filter_map(|d| {
        let (f, t) = platform::space(d)?;
        (t > 0 && (f as f64) < t as f64 * pct as f64 / 100.0)
            .then(|| format!("Drive {} tinggal {} dari {}.", d.to_string_lossy().trim_end_matches('\\'), human(f), human(t)))
    }).collect()
}

fn modal(id: &str, ctx: &egui::Context, w: f32, add: impl FnOnce(&mut Ui)) -> bool {
    egui::Modal::new(egui::Id::new(id)).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
        ui.set_width(w);
        add(ui)
    }).should_close()
}

/// Teks satu baris yang dipotong kalau kepanjangan.
fn put(ui: &Ui, p: &egui::Painter, t: impl Into<String>, size: f32, c: Color32, at: egui::Pos2, max: f32) {
    let mut l = egui::text::LayoutJob::simple_singleline(t.into(), egui::FontId::proportional(size), c);
    l.wrap = egui::text::TextWrapping::truncate_at_width(max.max(20.0));
    let g = ui.fonts(|f| f.layout_job(l));
    p.galley(at, g, c);
}

fn ago(t: Option<SystemTime>) -> String {
    match age_days(t) {
        None => "tidak tercatat".into(),
        Some(0) => "hari ini".into(),
        Some(d) if d < 60 => format!("{d} hari lalu"),
        Some(d) if d < 730 => format!("{} bulan lalu", d / 30),
        Some(d) => format!("{} tahun lalu", d / 365),
    }
}

/// Ringkasan peringatan untuk sekumpulan file.
pub fn warnings(jobs: &[Job]) -> Vec<String> {
    let mut m: std::collections::BTreeMap<&str, usize> = Default::default();
    for w in jobs.iter().filter_map(|j| j.warn.as_deref()) {
        let k = if w.starts_with("Mungkin") { "mungkin dokumen penting" }
            else if w.contains("aplikasi") { "bagian dari aplikasi, aplikasinya bisa rusak" }
            else { "bagian dari proyek kode, proyeknya bisa rusak" };
        *m.entry(k).or_default() += 1;
    }
    m.iter().map(|(k, n)| format!("{} {} file {k}.", ic::WARNING, num(*n))).collect()
}

impl App {
    // ---------- simpanan hasil pindai ----------

    pub fn load_index(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        self.more.index_rx = Some(rx);
        let (cfg, sys, ctx) = (self.cfg.clone(), self.sys.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(v) = std::fs::read(index_file()).ok().and_then(|b| index::decode(&b, &cfg, &sys)) {
                let _ = tx.send(v);
                ctx.request_repaint();
            }
        });
    }

    pub fn save_index(&self) {
        let b = index::encode(&self.files, &self.cfg.folders);
        std::thread::spawn(move || {
            let f = index_file();
            let t = f.with_extension("tmp");
            let _ = f.parent().map(std::fs::create_dir_all);
            if std::fs::write(&t, b).is_ok() { let _ = std::fs::rename(t, f); }
        });
    }

    pub fn poll_more(&mut self) {
        if let Some(Ok(v)) = self.more.index_rx.as_ref().map(|r| r.try_recv()) {
            self.more.index_rx = None;
            if self.files.is_empty() {
                self.files = v;
                for e in &mut self.files { classify(e, &self.cfg, &self.sys); }
                self.stale = true;
                self.data = true;
            }
        }
        if let Some(Ok((v, done))) = self.more.heavy_rx.as_ref().map(|r| r.try_recv()) {
            (self.more.heavy, self.more.heavy_rx) = (Some(v), None);
            if let Some((ok, bad, size, gone)) = done {
                self.more.heavy_fail = bad > 0;
                let left = if bad > 0 { format!(" {bad} belum bisa dihapus.") } else { String::new() };
                let t = format!("{ok} folder proyek ({}) {}.{left}", human(size), if gone { "dihapus permanen" } else { "masuk Recycle Bin" });
                self.log_line(t.clone());
                self.note = Some((t, bad > 0));
                self.bin = None;
                self.read_disks();
            }
        }
        if let Some(Ok(v)) = self.more.apps_rx.as_ref().map(|r| r.try_recv()) {
            (self.more.apps, self.more.apps_rx) = (Some(v), None);
        }
    }

    // ---------- pratinjau ----------

    pub fn preview_keys(&mut self, ctx: &egui::Context) {
        let hover = self.more.hover.take();
        if let Some(h) = hover { self.more.last = Some(h); }
        let blocked = ctx.wants_keyboard_input() || self.confirm.is_some() || self.report.is_some() || self.more.dest.is_some();
        if blocked || !matches!(self.tab, Tab::Files | Tab::Dups) { return; }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.more.preview = match (&self.more.preview, self.more.last.and_then(|i| self.files.get(i))) {
                (None, Some(e)) => Some(e.path()),
                _ => None,
            };
        }
    }

    pub fn open_preview(&mut self, i: usize) {
        self.more.last = Some(i);
        self.more.preview = self.files.get(i).map(|e| e.path());
    }

    pub fn preview_modal(&mut self, ctx: &egui::Context) {
        let Some(path) = self.more.preview.clone() else { return };
        let order: Vec<usize> = if self.tab == Tab::Dups { self.dup_rows.iter().filter_map(|r| r.as_ref().ok().copied()).collect() } else if !self.albums.is_empty() { self.loose.clone() } else { self.view.clone() };
        let same = |i: &usize| self.files.get(*i).is_some_and(|e| path.file_name().is_some_and(|n| *n == *e.name) && path.parent() == Some(&*e.folder));
        let Some(pos) = order.iter().position(|i| same(i)) else { self.more.preview = None; return };
        let i = order[pos];
        let ext = ext_of(&norm_path(&path)).to_string();
        let screen = ctx.screen_rect().size();
        let size = egui::vec2((screen.x * 0.8).min(1100.0), screen.y * 0.66);
        self.more.big.begin(ctx);
        if TEXT.contains(&ext.as_str()) && !self.files[i].cloud && self.more.text.0 != path {
            use std::io::Read;
            let mut b = vec![];
            if let Ok(f) = std::fs::File::open(&path) { let _ = f.take(40_000).read_to_end(&mut b); }
            self.more.text = (path.clone(), String::from_utf8_lossy(&b).replace('\t', "    "));
        }
        let e = &self.files[i];
        let (mut step, mut close, mut open, mut toggle_sel, mut del, mut acts) = (0i32, false, false, false, false, vec![]);
        let more = &mut self.more;
        let color = self.cfg.categories.iter().find(|c| c.name == *e.cat).map_or(Color32::from_rgb(142, 142, 147), |c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
        let hide = modal("pratinjau", ctx, size.x, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(bold(e.name.chars().take(90).collect::<String>()).size(17.0)).truncate());
            });
            let (r, _) = ui.allocate_exact_size(size - egui::vec2(0.0, 40.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 12.0, bg());
            if more.text.0 == path && TEXT.contains(&ext.as_str()) {
                let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(12.0)));
                egui::ScrollArea::both().auto_shrink(false).show(&mut u, |ui| {
                    ui.add(egui::Label::new(RichText::new(&more.text.1).monospace()).extend());
                });
            } else if let Some(t) = more.big.get(e) {
                let s = t.size_vec2();
                let k = ((r.width() - 16.0) / s.x).min((r.height() - 16.0) / s.y).min(2.0);
                egui::Image::new(&t).corner_radius(8).paint_at(ui, egui::Rect::from_center_size(r.center(), s * k));
            } else {
                badge(ui, egui::Rect::from_center_size(r.center(), egui::vec2(96.0, 96.0)), &e.cat, color);
                if !more.big.loaded(e) { ui.painter().text(r.center() + egui::vec2(0.0, 74.0), egui::Align2::CENTER_CENTER, "Memuat...", egui::FontId::proportional(13.0), muted()); }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}, {}, diubah {}. {} dari {}", human(e.size), e.cat, date(e.mtime), num(pos + 1), num(order.len()))).color(muted()));
            ui.add(egui::Label::new(RichText::new(e.dir()).size(12.5).color(muted())).truncate());
            if let Some(l) = &e.lock { ui.label(RichText::new(format!("{} {}", ic::LOCK_SIMPLE, l.reason())).color(locked())); }
            else if let Some(w) = &e.warn { ui.label(RichText::new(format!("{} {w}", ic::WARNING)).color(locked())); }
            ui.horizontal(|ui| {
                if ui.add_enabled(pos > 0, Button::new(ic::CARET_LEFT)).on_hover_text("Sebelumnya (panah kiri)").clicked() { step = -1; }
                if ui.add_enabled(pos + 1 < order.len(), Button::new(ic::CARET_RIGHT)).on_hover_text("Berikutnya (panah kanan)").clicked() { step = 1; }
                if ui.button(if runs_code(&e.n()) { "Lihat di Explorer" } else { "Buka file" }).clicked() { open = true; }
                if ui.button(if e.sel { "Batal pilih" } else { "Pilih" }).on_hover_text("Tombol P").clicked() { toggle_sel = true; }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Tutup", solid())).clicked() { close = true; }
                    if ui.add_enabled(e.lock.is_none() && self.rx.is_none(), Button::new(RichText::new("Hapus...").color(danger()))).clicked() { del = true; }
                });
            });
            ui.input(|k| {
                if k.key_pressed(egui::Key::ArrowLeft) && pos > 0 { step = -1; }
                if k.key_pressed(egui::Key::ArrowRight) && pos + 1 < order.len() { step = 1; }
                if k.key_pressed(egui::Key::P) { toggle_sel = true; }
            });
        });
        more.big.end();
        if open { acts.push(Act::Open(path.clone())); }
        if del { self.confirm = Some(vec![Job { warn: e.warn.clone(), path: path.clone(), size: e.size, mtime: e.mtime }]); }
        if toggle_sel { self.files[i].sel ^= true; }
        if step != 0 { self.open_preview(order[(pos as i32 + step) as usize]); }
        if close || hide || del { self.more.preview = None; }
        for a in acts { self.apply(a); }
    }

    // ---------- pindah ----------

    pub fn pick_dest(&mut self) {
        let Some(d) = rfd::FileDialog::new().set_title("Pindahkan ke folder").pick_folder() else { return };
        self.set_dest(d);
    }

    fn set_dest(&mut self, d: PathBuf) {
        let n = std::fs::canonicalize(&d).map_or_else(|_| norm_path(&d), |r| norm_path(&r));
        if system_dir(&n, &self.sys).is_some() || system_dir(&norm_path(&d), &self.sys).is_some() {
            self.note = Some(("Folder sistem tidak bisa jadi tujuan.".into(), true));
        } else {
            self.more.dest = Some(d);
        }
    }

    fn move_modal(&mut self, ctx: &egui::Context) {
        let Some(d) = self.more.dest.clone() else { return };
        let jobs: Vec<Job> = self.files.iter().filter(|e| e.sel && e.lock.is_none())
            .map(|e| Job { warn: e.warn.clone(), path: e.path(), size: e.size, mtime: e.mtime }).collect();
        let far: u64 = jobs.iter().filter(|j| !mover::same_drive(&j.path, &d)).map(|j| j.size).sum();
        let root: PathBuf = d.components().take(2).collect();
        let free = platform::space(&root).map(|s| s.0);
        let full = far > 0 && free.is_some_and(|f| f < far + (200 << 20));
        let (mut go, mut no) = (false, false);
        let hide = modal("pindah", ctx, 480.0, |ui| {
            ui.heading(format!("Pindahkan {} file?", num(jobs.len())));
            ui.add(egui::Label::new(format!("{} ke {}", human(jobs.iter().map(|j| j.size).sum()), d.display())).wrap());
            for w in warnings(&jobs) { ui.label(RichText::new(w).color(locked())); }
            if full { ui.label(RichText::new(format!("Ruang di tujuan tidak cukup, sisa {}.", human(free.unwrap_or(0)))).color(danger())); }
            else if far > 0 { ui.add(egui::Label::new(RichText::new("Tujuannya drive lain: tiap file disalin, dicocokkan isinya, baru yang lama dihapus.").color(muted())).wrap()); }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add_enabled(!jobs.is_empty() && !full, primary("Pindahkan", solid())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go || no || hide { self.more.dest = None; }
        if !go { return; }
        self.busy = "Memindahkan...".into();
        self.deleting = true;
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let all = jobs.len();
            let mut out = vec![];
            for (i, j) in jobs.into_iter().enumerate() {
                send(Msg::Progress(format!("Memindahkan... {} dari {all}", i + 1)));
                let r = if cancel.load(Ordering::Relaxed) { Err("Dibatalkan".into()) }
                    else { verify(&j, &cfg, &sys).and_then(|_| mover::move_file(&j.path, &d)) };
                out.push((j.path, j.size, r));
            }
            send(Msg::Moved(out));
        });
    }

    pub fn moved(&mut self, r: Vec<(PathBuf, u64, Result<PathBuf, String>)>) {
        let to: HashMap<PathBuf, PathBuf> = r.iter().filter_map(|x| Some((x.0.clone(), x.2.as_ref().ok()?.clone()))).collect();
        let roots: Vec<String> = self.cfg.folders.iter().map(|f| norm(f)).collect();
        let mut kinds = HashMap::new();
        let (cfg, sys) = (&self.cfg, &self.sys);
        self.files.retain_mut(|e| {
            if !e.sel { return true; }
            let Some(p) = to.get(&e.path()) else { return true };
            let n = norm_path(p);
            let (Some(dir), Some(name)) = (p.parent(), p.file_name().and_then(|n| n.to_str())) else { return false };
            if !roots.iter().any(|r| inside(&n, r)) { return false; }
            (e.folder, e.name, e.sel) = (dir.into(), name.into(), false);
            (e.in_project, e.in_app) = folder_kind(dir, sys, &mut kinds);
            e.mtime = std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
            classify(e, cfg, sys);
            true
        });
        (self.dups, self.more.similar) = (None, None);
        for x in &r {
            match &x.2 {
                Ok(p) => self.log_line(format!("Dipindahkan  {}  {} ke {}", human(x.1), x.0.display(), p.display())),
                Err(e) => self.log_line(format!("Tidak dipindahkan ({e})  {}", x.0.display())),
            }
        }
        self.read_disks();
        self.more.report_moved = true;
        self.report = Some(r.into_iter().map(|x| (x.0, x.1, x.2.map(|_| ()))).collect());
        self.deleting = false;
        self.save_index();
    }

    // ---------- mirip ----------

    pub fn start_similar(&mut self, ctx: &egui::Context) {
        self.busy = "Membandingkan foto dan video...".into();
        const PHOTO: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "bmp", "gif", "tif", "tiff"];
        const VIDEO: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "3gp"];
        let v: Vec<(PathBuf, String, u64, bool)> = self.files.iter()
            .filter(|e| !e.cloud && !e.in_app && !e.in_project && e.lock.is_none() && e.size > 20_000)
            .filter_map(|e| {
                let x = e.name.to_lowercase();
                let x = ext_of(&x);
                (PHOTO.contains(&x) || VIDEO.contains(&x)).then(|| (e.path(), e.n(), e.size, VIDEO.contains(&x)))
            }).collect();
        self.spawn(ctx, move |send, cancel| {
            use std::sync::{atomic::AtomicUsize, Mutex};
            let (next, out) = (AtomicUsize::new(0), Mutex::new(vec![]));
            // Tiga pekerja; hanya pekerja ini yang melapor lewat hitungan bersama.
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| {
                        let _com = platform::Com::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= v.len() || cancel.load(Ordering::Relaxed) { return; }
                            let (p, key, size, video) = &v[i];
                            let ms = if *video { match platform::media_ms(p) { Some(t) if t > 0 => t, _ => continue } } else { 0 };
                            let Some((w, h, px)) = platform::thumbnail(p, platform::Look::Only, 96).or_else(|| crate::thumbs::photo(p, 96)) else { continue };
                            if let Some(hash) = similar::fingerprint(w, h, &px) {
                                out.lock().unwrap().push(similar::Print { key: key.clone(), size: *size, hash, color: similar::colors(w, h, &px), ratio: w as f32 / h as f32, ms });
                            }
                        }
                    });
                }
                while next.load(Ordering::Relaxed) < v.len() && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    send(Msg::Progress(format!("Membandingkan foto dan video... {} dari {}", num(next.load(Ordering::Relaxed).min(v.len())), num(v.len()))));
                }
            });
            send(Msg::Similar(similar::group(out.into_inner().unwrap())));
        });
    }

    // ---------- proyek kode ----------

    /// 0 = cari, 1 = yang dipilih ke Recycle Bin, 2 = yang tadi gagal dihapus permanen
    fn start_heavy(&mut self, ctx: &egui::Context, what: u8) {
        let (tx, rx) = channel();
        self.more.heavy_rx = Some(rx);
        self.more.heavy_fail = false;
        let (roots, sys, ctx) = (self.cfg.folders.clone(), self.sys.clone(), ctx.clone());
        let mut v = if what > 0 { self.more.heavy.clone().unwrap_or_default() } else { vec![] };
        std::thread::spawn(move || {
            let _com = platform::Com::new();
            if what == 0 {
                let _ = tx.send((projects::find(&roots, &sys, &AtomicBool::new(false)), None));
                ctx.request_repaint();
                return;
            }
            let (mut ok, mut bad, mut size) = (0, 0, 0);
            v.retain_mut(|h| {
                if !h.sel || (what == 2 && !h.why.as_ref().is_some_and(|c| c.erasable())) { return true; }
                let r = if !projects::still_safe(&h.path, &sys) { Err(Cause::Denied) }
                    else if what == 1 { platform::recycle_why(&h.path) }
                    else if let Some(c) = platform::in_use(&h.path) { Err(c) }
                    else { std::fs::remove_dir_all(&h.path).map_err(|e| Cause::from_io(&e)) };
                match r {
                    Ok(()) => { ok += 1; size += h.size; false }
                    Err(c) => { bad += 1; h.why = Some(c); true }
                }
            });
            let _ = tx.send((v, Some((ok, bad, size, what == 2))));
            ctx.request_repaint();
        });
    }

    fn heavy_fail_modal(&mut self, ctx: &egui::Context) {
        if !self.more.heavy_fail || self.more.heavy_rx.is_some() { return; }
        let v: Vec<_> = self.more.heavy.iter().flatten().filter(|h| h.sel && h.why.is_some()).collect();
        if v.is_empty() { self.more.heavy_fail = false; return; }
        let erasable = v.iter().filter(|h| h.why.as_ref().is_some_and(|c| c.erasable())).count();
        let (mut again, mut erase, mut close) = (false, false, false);
        let hide = modal(&format!("gagal{}", v.len()), ctx, 540.0, |ui| {
            ui.heading(format!("{} folder belum bisa dihapus", v.len()));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| for h in &v {
                let c = h.why.as_ref().unwrap();
                ui.label(bold(format!("{}  ({})", h.project, h.what)));
                ui.add(egui::Label::new(RichText::new(c.text()).color(locked())).wrap());
                let hint = if c.erasable() { "Isinya bisa dibuat ulang, jadi jalan keluarnya dihapus permanen." } else { c.hint() };
                ui.add(egui::Label::new(RichText::new(hint).color(muted())).wrap());
                if h.apks > 0 { ui.label(RichText::new(format!("{} Ada {} APK/AAB di dalamnya, salin dulu kalau masih dibutuhkan.", ic::WARNING, h.apks)).color(locked())); }
                ui.add_space(6.0);
            });
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
                if erasable > 0 { erase = ui.add(primary(if erasable == v.len() { "Hapus permanen".to_string() } else { format!("Hapus permanen {erasable} folder") }, danger())).on_hover_text("Tidak lewat Recycle Bin, jadi tidak bisa dikembalikan dari sana").clicked(); }
                again = ui.button("Coba lagi").clicked();
                close = ui.button("Tutup").clicked();
            });
        });
        if close || hide { self.more.heavy_fail = false; }
        if again { self.start_heavy(ctx, 1); }
        if erase { self.start_heavy(ctx, 2); }
    }

    pub fn projects_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.more.heavy.is_none() && self.more.heavy_rx.is_none() { self.start_heavy(&ctx, 0); }
        let busy = self.more.heavy_rx.is_some();
        ui.add(egui::Label::new(RichText::new("Paket unduhan dan hasil build yang bisa dibuat ulang dengan satu perintah. Kode buatanmu tidak termasuk.").color(muted())).wrap());
        let Some(v) = &mut self.more.heavy else {
            ui.vertical_centered(|ui| { ui.add_space(80.0); ui.spinner(); ui.label("Mencari proyek kode..."); });
            return;
        };
        let (n, size) = v.iter().filter(|h| h.sel).fold((0, 0), |a, h| (a.0 + 1, a.1 + h.size));
        let mut again = false;
        ui.horizontal(|ui| {
            let all = !v.is_empty() && n == v.len();
            if !v.is_empty() && tick(ui, all).on_hover_text("Pilih semua").clicked() { v.iter_mut().for_each(|h| h.sel = !all); }
            let total: u64 = v.iter().map(|h| h.size).sum();
            ui.label(RichText::new(if n > 0 { format!("{n} dipilih, {}", human(size)) } else { format!("{} folder, {}", v.len(), human(total)) }).color(muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy { ui.spinner(); ui.label(RichText::new("Sedang bekerja...").color(muted())); return; }
                if ui.add_enabled(n > 0, primary("Pindahkan ke Recycle Bin", if n > 0 { danger() } else { fill() })).clicked() { self.more.heavy_ask = true; }
                again = ui.button("Cari ulang").clicked();
            });
        });
        if v.is_empty() && !busy {
            ui.vertical_centered(|ui| { ui.add_space(70.0); ui.label(bold("Tidak ada yang perlu dibersihkan").size(18.0)); });
        }
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 54.0, v.len(), |ui, rows| for h in &mut v[rows] {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.0), egui::Sense::click());
            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            if h.sel { p.rect_filled(r, 10.0, pick()); } else if resp.hovered() { p.rect_filled(r, 10.0, bg()); }
            p.line_segment([egui::pos2(r.left() + 40.0, r.bottom()), r.right_bottom()], egui::Stroke::new(1.0_f32, line()));
            paint_tick(ui, r.left_center() + egui::vec2(16.0, 0.0), h.sel);
            let w = r.width() - 310.0;
            put(ui, &p, format!("{}  ({})", h.project, h.what), 14.5, ink(), r.min + egui::vec2(42.0, 9.0), w);
            if let Some(c) = &h.why { put(ui, &p, format!("{} {}", ic::WARNING, c.text()), 12.5, locked(), r.min + egui::vec2(42.0, 29.0), w); }
            else if h.apks > 0 { put(ui, &p, format!("{} Ada {} APK/AAB di dalamnya. {}", ic::WARNING, h.apks, h.path.display()), 12.5, locked(), r.min + egui::vec2(42.0, 29.0), w); }
            else { put(ui, &p, h.path.to_string_lossy(), 12.5, muted(), r.min + egui::vec2(42.0, 29.0), w); }
            put(ui, &p, human(h.size), 14.0, ink(), egui::pos2(r.right() - 250.0, r.top() + 18.0), 90.0);
            put(ui, &p, format!("disentuh {}", ago(h.touched)), 13.0, muted(), egui::pos2(r.right() - 160.0, r.top() + 19.0), 155.0);
            if resp.clicked() && !busy { h.sel = !h.sel; }
            resp.on_hover_text(format!("{}\n{} file. Cara mengembalikan: {}", h.path.display(), num(h.files), h.fix));
        });
        if again { self.more.heavy = None; }
    }

    fn heavy_modal(&mut self, ctx: &egui::Context) {
        if !self.more.heavy_ask { return; }
        let sel: Vec<_> = self.more.heavy.iter().flatten().filter(|h| h.sel).collect();
        let mut fixes: Vec<(&str, &str)> = sel.iter().map(|h| (h.what, h.fix)).collect();
        fixes.sort();
        fixes.dedup();
        let (mut go, mut no) = (false, false);
        let hide = modal("proyek", ctx, 500.0, |ui| {
            ui.heading(format!("Pindahkan {} folder ke Recycle Bin?", sel.len()));
            ui.label(format!("Total {}. Tutup dulu editor dan server yang memakai proyek ini.", human(sel.iter().map(|h| h.size).sum())));
            let apks: usize = sel.iter().map(|h| h.apks).sum();
            if apks > 0 { ui.add(egui::Label::new(RichText::new(format!("{} Ada {apks} file APK/AAB yang ikut terhapus. Salin dulu kalau masih dibutuhkan.", ic::WARNING)).color(locked())).wrap()); }
            if sel.iter().any(|h| h.what == "Lingkungan Python") { ui.add(egui::Label::new(RichText::new(format!("{} Pastikan requirements.txt sudah lengkap.", ic::WARNING)).color(locked())).wrap()); }
            ui.label(RichText::new("Saat proyeknya mau dipakai lagi, jalankan:").color(muted()));
            for (a, b) in &fixes { ui.horizontal(|ui| { ui.label(RichText::new(*a).color(muted())); ui.label(RichText::new(*b).monospace()); }); }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add(primary("Pindahkan ke Recycle Bin", danger())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go { self.start_heavy(ctx, 1); }
        if go || no || hide { self.more.heavy_ask = false; }
    }

    // ---------- aplikasi ----------

    pub fn apps_tab(&mut self, ui: &mut Ui) {
        if self.more.apps.is_none() && self.more.apps_rx.is_none() {
            let (tx, rx) = channel();
            self.more.apps_rx = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || { let _ = tx.send(platform::apps()); ctx.request_repaint(); });
        }
        let more = &mut self.more;
        ui.horizontal(|ui| {
            segmented(ui, &mut more.apps_sort, &[(0, "Terbesar"), (1, "Lama tak dibuka"), (2, "Nama")], 122.0);
            ui.add(egui::TextEdit::singleline(&mut more.apps_q).hint_text(RichText::new("Cari aplikasi").color(muted())).desired_width(170.0).margin(egui::vec2(10.0, 7.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Muat ulang").clicked() { more.apps = None; }
                if ui.button("Pengaturan Windows").on_hover_text("Untuk aplikasi dari Microsoft Store").clicked() { platform::run("ms-settings:appsfeatures", ""); }
            });
        });
        let Some(v) = &more.apps else {
            ui.vertical_centered(|ui| { ui.add_space(80.0); ui.spinner(); });
            return;
        };
        let q = more.apps_q.trim().to_lowercase();
        let mut ix: Vec<usize> = (0..v.len()).filter(|&i| q.is_empty() || v[i].name.to_lowercase().contains(&q) || v[i].publisher.to_lowercase().contains(&q)).collect();
        ix.sort_by(|&a, &b| {
            let (a, b) = (&v[a], &v[b]);
            match more.apps_sort {
                0 => b.size.cmp(&a.size),
                1 => (a.last.is_none(), a.last).cmp(&(b.last.is_none(), b.last)),
                _ => std::cmp::Ordering::Equal,
            }.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        ui.label(RichText::new(format!("{} aplikasi. Ukuran dan waktu terakhir dibuka diambil dari catatan Windows, jadi bisa tidak lengkap.", ix.len())).size(12.5).color(muted()));
        let mut ask = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 54.0, ix.len(), |ui, rows| for &i in &ix[rows] {
            let a = &v[i];
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.0), egui::Sense::hover());
            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            p.line_segment([egui::pos2(r.left() + 52.0, r.bottom()), r.right_bottom()], egui::Stroke::new(1.0_f32, line()));
            // Warna tetap per nama supaya mudah dikenali.
            let hue = a.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize;
            let c = [[0, 122, 255], [175, 82, 222], [52, 160, 89], [235, 120, 0], [88, 86, 214], [220, 50, 90], [30, 140, 165]][hue % 7];
            let b = egui::Rect::from_center_size(r.left_center() + egui::vec2(24.0, 0.0), egui::vec2(36.0, 36.0));
            ui.painter().rect_filled(b, 9.0, Color32::from_rgb(c[0], c[1], c[2]));
            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, a.name.chars().next().unwrap_or('?').to_uppercase().to_string(), egui::FontId::new(18.0, egui::FontFamily::Name("bold".into())), Color32::WHITE);
            let w = r.width() - 380.0;
            put(ui, &p, a.name.as_str(), 14.5, ink(), r.min + egui::vec2(54.0, 9.0), w);
            put(ui, &p, a.publisher.as_str(), 12.5, muted(), r.min + egui::vec2(54.0, 29.0), w);
            put(ui, &p, if a.size > 0 { human(a.size) } else { "-".into() }, 14.0, ink(), egui::pos2(r.right() - 320.0, r.top() + 18.0), 90.0);
            put(ui, &p, format!("dibuka {}", ago(a.last)), 13.0, muted(), egui::pos2(r.right() - 230.0, r.top() + 19.0), 140.0);
            let br = egui::Rect::from_center_size(egui::pos2(r.right() - 40.0, r.center().y), egui::vec2(72.0, 32.0));
            if ui.put(br, Button::new(RichText::new("Copot").color(danger()))).clicked() { ask = Some(i); }
        });
        if ask.is_some() { more.app_ask = ask; }
    }

    fn app_modal(&mut self, ctx: &egui::Context) {
        let Some(a) = self.more.app_ask.and_then(|i| self.more.apps.as_ref()?.get(i)).cloned() else { self.more.app_ask = None; return };
        let (mut go, mut no) = (false, false);
        let hide = modal("copot", ctx, 440.0, |ui| {
            ui.add(egui::Label::new(bold(format!("Copot {}?", a.name)).size(20.0)).wrap());
            ui.add(egui::Label::new("Rapiin membuka pencopot resmi dari aplikasinya. Ikuti langkah di jendela yang muncul, lalu klik Muat ulang.").wrap());
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add(primary("Buka pencopot", danger())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go {
            let ok = apps::split_command(&a.uninstall).is_some_and(|(e, x)| platform::run(&e, &x));
            if ok { self.log_line(format!("Pencopot dibuka  {}", a.name)); }
            else { self.note = Some((format!("Pencopot {} tidak bisa dibuka. Coba lewat Pengaturan Windows.", a.name), true)); }
        }
        if go || no || hide { self.more.app_ask = None; }
    }

    // ---------- pengingat ruang ----------

    pub fn low_banner(&mut self, ui: &mut Ui) {
        if self.more.hide_low { return; }
        let low: Vec<String> = self.disks.iter().filter(|d| d.2 > 0 && (d.1 as f64) < d.2 as f64 * self.cfg.low_pct as f64 / 100.0)
            .map(|d| format!("Drive {} tinggal {}.", d.0, human(d.1))).collect();
        if low.is_empty() { return; }
        egui::Frame::new().fill(tint(danger(), 0.14)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(format!("{} {}", ic::WARNING, low.join(" ")));
            if ui.add(primary("Lihat saran", danger())).clicked() { self.tab = Tab::Tips; self.more.hide_low = true; }
            if ui.button("Nanti").clicked() { self.more.hide_low = true; }
        }));
        ui.add_space(4.0);
    }

    pub fn low_rules(&mut self, ui: &mut Ui) -> bool {
        ui.label(bold("Pengingat ruang disk").size(16.0));
        let mut ch = false;
        ui.horizontal(|ui| {
            ui.label("Ingatkan kalau sisa ruang di bawah");
            ch = ui.add(egui::DragValue::new(&mut self.cfg.low_pct).range(1..=50).suffix("%")).changed();
        });
        ui.add_enabled_ui(self.installed, |ui| {
            let mut on = self.more.startup;
            let t = if self.installed { "Cek juga setiap laptop dinyalakan (sebentar saja, lalu selesai)" } else { "Cek juga setiap laptop dinyalakan. Pasang Rapiin dulu untuk memakainya" };
            if toggle(ui, &mut on, t) {
                platform::set_startup(on);
                self.more.startup = platform::at_startup();
            }
        });
        ui.add_space(10.0);
        ch
    }

    pub fn more_dialogs(&mut self, ctx: &egui::Context) {
        self.preview_modal(ctx);
        self.move_modal(ctx);
        self.heavy_modal(ctx);
        self.heavy_fail_modal(ctx);
        self.app_modal(ctx);
    }

    /// Hanya untuk pengujian otomatis di luar Windows, yang tidak punya dialog folder.
    #[cfg(not(windows))]
    pub fn test_dest(&mut self) -> bool {
        let Ok(d) = std::env::var("RAPIIN_DEST") else { return false };
        self.set_dest(d.into());
        true
    }
}
