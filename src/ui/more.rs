//! Pratinjau cepat, pindah file, file mirip, proyek kode, aplikasi terpasang, dan pengingat ruang.

use super::*;
use super::picker::{Picked, Picker};
use crate::player::{self, Player};
use crate::why::Cause;
use crate::{apps, index, projects, similar};

use super::viewer::{self, Viewer, TEXT};

/// Pemberitahuan kecil yang melayang di bawah dan hilang sendiri.
pub struct Toast {
    text: String,
    /// Yang baru dihapus, untuk diurungkan
    undo: Vec<Entry>,
    /// Folder hasilnya, untuk dibuka
    go: Option<PathBuf>,
    /// Yang baru dipindah (sekarang, asal), untuk dikembalikan
    back: Vec<(PathBuf, PathBuf)>,
    left: f32,
}

impl Toast {
    pub fn new(text: String, undo: Vec<Entry>) -> Option<Self> {
        Some(Toast { left: if undo.is_empty() { (text.chars().count() as f32 * 0.08).clamp(4.0, 12.0) } else { 8.0 }, text, undo, go: None, back: vec![] })
    }
    pub fn with(mut self, go: Option<PathBuf>) -> Self {
        if go.is_some() { self.left = 8.0; }
        self.go = go;
        self
    }
    pub fn back(mut self, v: Vec<(PathBuf, PathBuf)>) -> Self {
        if !v.is_empty() { self.left = 8.0; }
        self.back = v;
        self
    }
}

/// Kemajuan dari tulisan seperti "Menyalin... 3 dari 12".
fn share(t: &str) -> Option<f32> {
    let (a, b) = t.rsplit_once(" dari ")?;
    let n = |s: &str| s.replace('.', "").parse::<f32>().ok();
    let (a, b) = (n(a.rsplit(' ').next()?)?, n(b.trim())?);
    (b > 0.0).then(|| (a / b).clamp(0.0, 1.0))
}

/// Foto, video, dan lagu dibuka di dalam Rapiin.
pub fn shows(n: &str) -> bool {
    player::PHOTO.contains(&ext_of(n)) || player::plays(ext_of(n))
}

/// Ringkasan daftar yang mau dihapus
pub struct Summary {
    pub jobs: (usize, usize),
    pub total: u64,
    pub onedrive: usize,
    pub wiped: usize,
    /// Dipilih tapi tidak ada di daftar yang sedang tampil
    pub hidden: usize,
    pub warned: usize,
    pub lines: Vec<String>,
}

use std::sync::atomic::{AtomicU64, AtomicUsize};
static SINCE: AtomicU64 = AtomicU64::new(0);
static PAGE: AtomicUsize = AtomicUsize::new(0);

fn clock() -> u64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs().max(1))
}

/// Menandai kapan tampilan mulai dan selesai digambar.
pub struct Beat;
impl Beat {
    pub fn new(page: usize) -> Self {
        PAGE.store(page, Ordering::Relaxed);
        SINCE.store(clock(), Ordering::Relaxed);
        Beat
    }
}
impl Drop for Beat {
    fn drop(&mut self) { SINCE.store(0, Ordering::Relaxed); }
}

/// Kalau tampilan berhenti lebih dari 5 detik, catat halamannya di macet.txt (hanya di laptop ini).
pub fn watch() {
    std::thread::spawn(|| {
        let mut noted = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let t = SINCE.load(Ordering::Relaxed);
            if t == 0 || t == noted || clock().saturating_sub(t) < 5 { continue; }
            noted = t;
            let page = [Tab::Files, Tab::Tips, Tab::Bin, Tab::Projects, Tab::Apps, Tab::Health, Tab::Dups, Tab::Cats, Tab::Rules, Tab::History, Tab::Map, Tab::Phone, Tab::Home]
                .into_iter().find(|p| *p as usize == PAGE.load(Ordering::Relaxed)).map_or("?", title);
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cfg_dir().join("macet.txt")) {
                let _ = writeln!(f, "{}  versi {}  halaman {page}  tampilan berhenti lebih dari 5 detik", chrono::Local::now().format("%d/%m/%Y %H:%M:%S"), env!("CARGO_PKG_VERSION"));
            }
        }
    });
}

/// Kabar dari pemantau pencopot: kunci, nama, ukuran, dan daftar terbaru
type Gone = (String, String, u64, Vec<apps::AppInfo>);

pub struct More {
    pub rev: u64,
    pub scan_rev: u64,
    pub sum: Option<Summary>,
    pub picker: Option<Picker>,
    last_dir: Option<PathBuf>,
    pub player: Option<Player>,
    /// Video berikutnya langsung diputar, bukan cuma dilihat gambarnya
    auto: bool,
    /// Layar penuh: diminta, dan yang sudah dikirim ke Windows
    pub screen: bool,
    /// File yang dibuka di pratinjau setelah yang ini dihapus
    after: Option<PathBuf>,
    pub clean: Option<clean::Clean>,
    pub viewer: Option<Viewer>,
    pub unpack: Option<(PathBuf, Option<std::collections::HashSet<usize>>)>,
    pub rename: Option<ops::Rename>,
    pub run: Option<PathBuf>,
    pub side: side::Side,
    /// Diminta dari menu klik kanan: pindah (2) atau salin (3)
    pub take: Option<u8>,
    pub bag: Vec<PathBuf>,
    pub phone: hp::Phone,
    pub wheel: gulir::Wheel,
    /// Ada file yang dipilih, kapan terakhir diperiksa, dan sisa pemeriksaan setelah klik
    pub picking: bool,
    pub picked_at: f64,
    pub poked: u8,
    pub made: Vec<PathBuf>,
    pub ctx: egui::Context,
    pub live: Option<crate::live::Live>,
    pub live_off: bool,
    pub live_rx: Option<Receiver<Vec<crate::live::Change>>>,
    pub live_at: f64,
    pub live_full: f64,
    pub live_small: f64,
    /// Ctrl+V sedang ditahan, dan kapan terakhir menempel
    pub held: bool,
    pub pasted: f64,
    pub hollow: kosong::Hollow,
    pub label: Option<label::Edit>,
    pub map: map::Map,
    pub tidy: Option<tidy::Tidy>,
    pub tidied: bool,
    pub scanned: bool,
    pub twin: Option<twin::Twin>,
    /// Tab kedua yang tampil berdampingan
    pub pair: Option<dua::Pair>,
    /// Baris tab sudah digambar
    pub barred: bool,
    /// Sedang menggambar panel yang tidak dipakai
    pub quiet: bool,
    pub twin_for: Option<twin::Spot>,
    pub deep: cari::Deep,
    /// Yang baru diseret keluar; kalau jatuh lagi di sini, abaikan
    pub flung: Vec<PathBuf>,
    pub toast: Option<Toast>,
    /// Yang sedang berjalan adalah pindai; tandanya di tombol kiri
    pub scanning: bool,
    /// Kapan penghapusan dimulai; yang cepat tidak perlu tanda apa pun
    pub since: Option<std::time::Instant>,
    screen_on: bool,
    /// Seluruh jendela memenuhi layar (F11), dan yang sudah dikirim ke Windows
    pub wide: bool,
    full_on: bool,
    /// Terakhir mouse atau tombol dipakai; setelah itu tombolnya menghilang
    awake: f64,
    pub volume: f32,
    pub mute: bool,
    /// file di bawah kursor pada gambar terakhir, dan yang terakhir diklik
    pub hover: Option<usize>,
    /// Kapan pilihan pertama dibuat; bar bawah menunggu sebentar supaya klik kedua tidak kena bar.
    pub picked: Option<f64>,
    pub last: Option<usize>,
    pub preview: Option<PathBuf>,
    pub big: Thumbs,
    text: (PathBuf, String),
    pub similar: Option<Vec<Vec<String>>>,
    pub sim: bool,
    pub report_moved: bool,
    heavy: Option<Vec<projects::Heavy>>,
    heavy_rx: Option<Receiver<(Vec<projects::Heavy>, Option<(usize, usize, u64, bool)>)>>,
    heavy_ask: bool,
    heavy_fail: bool,
    apps: Option<Vec<apps::AppInfo>>,
    apps_rx: Option<Receiver<Vec<apps::AppInfo>>>,
    /// Daftarnya perlu dibaca ulang diam-diam saat halamannya dibuka lagi
    pub apps_old: bool,
    /// Aplikasi yang pencopotnya sedang terbuka
    app_wait: Vec<String>,
    app_gone: (std::sync::mpsc::Sender<Gone>, Receiver<Gone>),
    /// Ikon asli tiap aplikasi, datang satu per satu
    app_pic: HashMap<String, egui::TextureHandle>,
    app_pic_rx: Option<Receiver<(String, egui::ColorImage)>>,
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
            rev: 0, scan_rev: 0, sum: None, picker: None, last_dir: None, player: None, auto: false, screen: false, after: None, clean: None, viewer: None, unpack: None, rename: None, run: None, side: side::Side::new(), take: None, bag: vec![], phone: hp::Phone::new(ctx), wheel: gulir::Wheel::new(), picking: false, picked_at: -1.0, poked: 0, made: vec![], ctx: ctx.clone(), live: None, live_off: false, live_rx: None, live_at: 0.0, live_full: -90.0, live_small: 0.0, held: false, pasted: -1.0, hollow: kosong::Hollow::new(), label: None, map: map::Map::new(), tidy: None, tidied: false, scanned: false, twin: None, pair: None, barred: false, quiet: false, twin_for: None, deep: Default::default(), flung: vec![], toast: None, scanning: false, since: None, screen_on: false, wide: false, full_on: false, awake: 0.0, volume: 0.8, mute: false,
            hover: None, picked: None, last: None, preview: None, big: Thumbs::large(ctx), text: Default::default(), similar: None,
            sim: false, report_moved: false, heavy: None, heavy_rx: None, heavy_ask: false, heavy_fail: false, apps: None, apps_rx: None, apps_old: false, app_wait: vec![], app_gone: channel(), app_pic: HashMap::new(), app_pic_rx: None, apps_sort: 0,
            apps_q: String::new(), app_ask: None, index_rx: None, hide_low: false, startup: platform::at_startup(),
        }
    }
    pub fn busy_window(&self) -> bool {
        self.preview_open() || self.hollow.ask.is_some() || self.phone.busy_window() || self.label.is_some() || self.tidy.is_some() || self.heavy_ask || self.app_ask.is_some()
    }
    pub fn preview_open(&self) -> bool {
        self.preview.is_some() || self.picker.is_some() || self.viewer.is_some() || self.rename.is_some() || self.run.is_some()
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

pub fn modal(id: &str, ctx: &egui::Context, w: f32, add: impl FnOnce(&mut Ui)) -> bool {
    egui::Modal::new(egui::Id::new(id)).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
        ui.set_width(w);
        add(ui)
    }).should_close()
}

impl Player {
    /// Gambar videonya. false kalau belum ada gambar, jadi thumbnail yang tampil.
    pub fn paint(&mut self, ui: &Ui, r: egui::Rect, still: Option<egui::Vec2>) -> bool {
        let turn = self.look(ui.ctx(), |s| s.turn);
        let Some(t) = &self.tex else { return false };
        let s = t.size_vec2();
        // Video HP yang tegak: kalau gambarnya masih rebah padahal thumbnail-nya tegak, putar sesuai catatan di file.
        let tall = |v: egui::Vec2| if v.y > v.x * 1.05 { 1 } else if v.x > v.y * 1.05 { -1 } else { 0 };
        let lying = still.is_some_and(|v| tall(v) * tall(s) == -1);
        let deg = (self.spin + if !lying { 0 } else if turn % 180 == 90 { turn } else { 90 }) % 360;
        let side = deg % 180 == 90;
        let seen = if side { egui::vec2(s.y, s.x) } else { s };
        let k = ((r.width() - 8.0) / seen.x).min((r.height() - 8.0) / seen.y);
        let at = egui::Rect::from_center_size(r.center(), seen * k);
        let mut m = egui::Mesh::with_texture(t.id());
        // Sudut layar searah jarum jam, dipasangkan ke sudut gambar yang sudah diputar.
        let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for (i, p) in [at.left_top(), at.right_top(), at.right_bottom(), at.left_bottom()].into_iter().enumerate() {
            let (u, v) = uv[(i + 4 - deg as usize / 90) % 4];
            m.vertices.push(egui::epaint::Vertex { pos: p, uv: egui::pos2(u, v), color: Color32::WHITE });
        }
        m.indices = vec![0, 1, 2, 0, 2, 3];
        ui.painter().add(m);
        true
    }
}

/// Tanda di atas gambar: tombol putar besar, sedang menyiapkan, atau alasan gagal. Mengembalikan (posisi, durasi, sedang diputar, gagal).
fn notice(ui: &Ui, more: &mut More, stage: egui::Rect, hovered: bool) -> (f64, f64, bool, bool) {
    let (pos, dur, on, ready, sound_only, err) = match &mut more.player {
        Some(p) => { let has = p.tex.is_some(); p.look(ui.ctx(), |s| (s.pos, s.dur, s.playing, s.ready, s.ready && !s.video && !has, s.err.clone())) }
        None => (0.0, 0.0, false, true, false, None),
    };
    let p = ui.painter();
    if let Some(e) = &err {
        let b = egui::Rect::from_center_size(stage.center_bottom() - egui::vec2(0.0, 34.0), egui::vec2((stage.width() - 32.0).min(620.0), 44.0));
        p.rect_filled(b, 12.0, card_bg());
        p.text(b.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(13.5), ink());
    } else if !on && (more.player.is_none() || hovered || ready) {
        p.circle_filled(stage.center(), 34.0, Color32::from_black_alpha(130));
        p.text(stage.center() + egui::vec2(2.0, 0.0), egui::Align2::CENTER_CENTER, fi::PLAY, full(30.0), Color32::WHITE);
    } else if !ready {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        p.text(stage.center_bottom() - egui::vec2(0.0, 20.0), egui::Align2::CENTER_CENTER, if more.player.as_ref().is_some_and(|p| p.slow()) { "Masih menyiapkan. Kalau kelamaan, coba Buka di aplikasi lain." } else { "Menyiapkan..." }, egui::FontId::proportional(13.0), muted());
    } else if sound_only && more.preview.as_ref().is_some_and(|p| player::VIDEO.contains(&ext_of(&norm_path(p)))) {
        p.text(stage.center_bottom() - egui::vec2(0.0, 20.0), egui::Align2::CENTER_CENTER, "Cuma suaranya yang bisa diputar. Windows belum punya pembaca untuk gambar video ini.", egui::FontId::proportional(13.0), locked());
    }
    (pos, dur, on, err.is_some())
}

/// Tombol putar, garis waktu, dan suara. true kalau tombol putarnya ditekan.
pub fn controls(ui: &mut Ui, more: &mut More, stage: egui::Rect, hovered: bool) -> bool {
    let (pos, dur, on, bad) = notice(ui, more, stage, hovered);
    let mut hit = false;
    ui.horizontal(|ui| {
        ui.set_height(38.0);
        hit = ui.add_enabled(!bad, Button::new(RichText::new(if on { fi::PAUSE } else { fi::PLAY }).font(full(18.0))).min_size(egui::vec2(44.0, 34.0))).on_hover_text("Putar atau jeda (Spasi)").clicked();
        ui.add_sized([46.0, 20.0], egui::Label::new(RichText::new(player::time(pos)).color(muted())));
        let w = (ui.available_width() - 46.0 - 150.0).max(60.0);
        if let Some(t) = track(ui, w, if dur > 0.0 { (pos / dur) as f32 } else { 0.0 }) {
            if let Some(p) = &more.player { if dur > 0.0 { p.seek(t as f64 * dur); } }
        }
        ui.add_sized([46.0, 20.0], egui::Label::new(RichText::new(if dur > 0.0 { player::time(dur) } else { "-".into() }).color(muted())));
        sound(ui, more);
    });
    hit
}

fn sound(ui: &mut Ui, more: &mut More) {
        let quiet = more.mute || more.volume == 0.0;
        let mut set = false;
        if ui.add(Button::new(RichText::new(if quiet { ic::SPEAKER_X } else { ic::SPEAKER_HIGH }).size(17.0)).frame(false)).on_hover_text("Bisukan").clicked() { more.mute ^= true; set = true; }
        if let Some(v) = track(ui, 84.0, if more.mute { 0.0 } else { more.volume }) { (more.volume, more.mute, set) = (v, false, true); }
        if set { if let Some(p) = &more.player { p.volume(if more.mute { 0.0 } else { more.volume }); } }
}

/// Bisa dibuka layar penuh: foto dan video.
pub fn fills(ext: &str) -> bool {
    player::PHOTO.contains(&ext) || player::VIDEO.contains(&ext)
}

/// Tombol ikon putih di atas video.
fn glass(ui: &mut Ui, icon: &str, font: egui::FontId, on: bool, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), if on { egui::Sense::click() } else { egui::Sense::hover() });
    if on && resp.hovered() { ui.painter().circle_filled(r.center(), 19.0, Color32::from_white_alpha(36)); }
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon, font, if on { Color32::WHITE } else { Color32::from_white_alpha(80) });
    resp.on_hover_text(tip).clicked() && on
}

/// Garis geser tipis dengan bulatan. Mengembalikan posisi baru, 0 sampai 1.
fn track(ui: &mut Ui, w: f32, v: f32) -> Option<f32> {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 28.0), egui::Sense::click_and_drag());
    let l = r.shrink2(egui::vec2(8.0, 12.0));
    let x = l.left() + l.width() * v.clamp(0.0, 1.0);
    ui.painter().rect_filled(l, 2.0, fill());
    ui.painter().rect_filled(l.with_max_x(x), 2.0, accent());
    ui.painter().circle(egui::pos2(x, l.center().y), if resp.hovered() || resp.dragged() { 8.0 } else { 6.5 }, Color32::WHITE, egui::Stroke::new(1.0_f32, line()));
    let at = resp.interact_pointer_pos()?;
    ((resp.dragged() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)) || resp.clicked() || resp.drag_started()).then(|| ((at.x - l.left()) / l.width()).clamp(0.0, 1.0))
}

/// Teks satu baris yang dipotong kalau kepanjangan.
pub fn put(ui: &Ui, p: &egui::Painter, t: impl Into<String>, size: f32, c: Color32, at: egui::Pos2, max: f32) {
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
                classify_all(&mut self.files, &self.cfg, &self.sys);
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
            let (tx, rx) = channel();
            let have: std::collections::HashSet<String> = self.more.app_pic.keys().cloned().collect();
            let (list, ctx, px) = (v.clone(), self.more.ctx.clone(), (40.0 * self.more.ctx.pixels_per_point()).ceil() as u32);
            std::thread::spawn(move || {
                let _com = platform::Com::new();
                platform::gentle();
                let links = platform::shortcuts();
                for a in list.into_iter().filter(|a| !have.contains(&a.name)) {
                    let Some((w, h, b)) = platform::app_icon(&a, &links, px) else { continue };
                    if tx.send((a.name, egui::ColorImage::from_rgba_premultiplied([w, h], &b))).is_err() { return; }
                    ctx.request_repaint();
                }
            });
            (self.more.apps, self.more.apps_rx, self.more.app_pic_rx) = (Some(v), None, Some(rx));
        }
        while let Ok((key, name, size, list)) = self.more.app_gone.1.try_recv() {
            self.more.app_wait.retain(|k| *k != key);
            if list.iter().any(|a| a.key == key) { continue; }
            // Nomor urut di daftar lama tidak berlaku lagi.
            (self.more.apps, self.more.app_ask) = (Some(list), None);
            self.log_line(format!("Dicopot  {name}"));
            self.more.toast = Toast::new(if size > 0 { format!("{name} sudah dicopot, sekitar {} lega", human(size)) } else { format!("{name} sudah dicopot") }, vec![]);
            self.read_disks();
        }
        while let Some(Ok((n, i))) = self.more.app_pic_rx.as_ref().map(|r| r.try_recv()) {
            let t = self.more.ctx.load_texture(&n, i, egui::TextureOptions::LINEAR);
            self.more.app_pic.insert(n, t);
        }
    }

    // ---------- pratinjau ----------

    pub fn preview_keys(&mut self, ctx: &egui::Context) {
        let hover = self.more.hover.take();
        if let Some(h) = hover { self.more.last = Some(h); }
        let blocked = ctx.wants_keyboard_input() || self.confirm.is_some() || self.report.is_some() || self.more.picker.is_some() || self.more.viewer.is_some() || self.more.rename.is_some() || self.more.run.is_some();
        if blocked || !matches!(self.tab, Tab::Files | Tab::Dups) { return; }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            if self.more.preview.as_ref().is_some_and(|p| player::plays(ext_of(&norm_path(p)))) { return self.toggle_play(ctx); }
            self.more.auto = false;
            // Dokumen dan arsip langsung dibuka isinya.
            if let (None, Some(e)) = (&self.more.preview, self.more.last.and_then(|i| self.files.get(i))) {
                if !e.cloud && viewer::reads(&e.n()) { let (p, s) = (e.path(), e.size); return self.open_viewer(ctx, p, s); }
            }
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

    /// Lihat dulu tanpa langsung memutar.
    pub fn look_at(&mut self, i: usize) {
        self.more.auto = false;
        self.open_preview(i);
    }

    /// Buka di dalam Rapiin. false kalau jenisnya memang butuh aplikasi lain, misalnya dokumen.
    pub fn open_here(&mut self, ctx: &egui::Context, p: &std::path::Path) -> bool {
        let n = norm_path(p);
        if viewer::reads(&n) {
            let Some((size, false)) = self.files.iter().find(|e| p.file_name().is_some_and(|n| *n == *e.name) && p.parent() == Some(&*e.folder)).map(|e| (e.size, e.cloud)) else { return false };
            self.more.preview = None;
            self.open_viewer(ctx, p.into(), size);
            return true;
        }
        if !shows(&n) { return false; }
        let Some(i) = self.files.iter().position(|e| !e.cloud && p.file_name().is_some_and(|n| *n == *e.name) && p.parent() == Some(&*e.folder)) else { return false };
        self.more.auto = true;
        self.open_preview(i);
        true
    }

    /// Samakan jendela dengan mode layar penuh. true kalau layar penuh sedang dipakai.
    pub fn screen_mode(&mut self, ctx: &egui::Context) -> bool {
        let m = &mut self.more;
        m.screen &= m.clean.is_some() || m.preview.as_ref().is_some_and(|p| fills(ext_of(&norm_path(p))));
        // F11: foto dan video membesar sendiri; di halaman lain seluruh jendelanya.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            let media = m.clean.is_some() || m.preview.as_ref().is_some_and(|p| fills(ext_of(&norm_path(p))));
            if m.screen { m.screen = false; } else if media && !m.wide { m.screen = true; } else { m.wide ^= true; }
        }
        let full = m.screen || m.wide;
        if full != m.full_on {
            m.full_on = full;
            crate::platform::corners(!full);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(full));
        }
        if m.screen != m.screen_on {
            m.screen_on = m.screen;
            m.awake = ctx.input(|i| i.time);
        }
        m.screen_on
    }

    /// Gambar atau video menutup seluruh layar. Judul dan tombolnya menghilang kalau mouse diam.
    fn screen_view(&mut self, ctx: &egui::Context, i: usize, media: bool, order: &[usize], pos: usize) {
        // Lompati file yang tidak bisa layar penuh, misalnya dokumen di antara foto.
        let ok = |k: &usize| self.files.get(order[*k]).is_some_and(|e| !e.cloud && fills(ext_of(&e.n())));
        let (prev, next) = ((0..pos).rev().take(400).find(ok), (pos + 1..order.len()).take(400).find(ok));
        let (e, more) = (&self.files[i], &mut self.more);
        let (mut go, mut leave, mut play, mut jump) = (None, false, false, 0.0);
        let (now, moved) = ctx.input(|k| (k.time, k.pointer.delta() != egui::Vec2::ZERO || k.pointer.any_down() || k.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))));
        if moved { more.awake = now; }
        // Tombolnya selalu putih di atas gelap, apa pun temanya.
        let dark = DARK.swap(true, Ordering::Relaxed);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx, |ui| {
            let r = ui.max_rect();
            let stage = ui.interact(r, egui::Id::new("layar-penuh"), egui::Sense::click());
            let still = more.big.get(e);
            let shown = more.player.as_mut().is_some_and(|p| {
                p.fit((r.width().max(r.height()) * ui.ctx().pixels_per_point()) as u32);
                p.paint(ui, r.expand(4.0), still.as_ref().map(|t| t.size_vec2()))
            });
            if let (false, Some(t)) = (shown, &still) {
                let s = t.size_vec2();
                egui::Image::new(t).paint_at(ui, egui::Rect::from_center_size(r.center(), s * (r.width() / s.x).min(r.height() / s.y)));
            } else if !shown && !more.big.loaded(e) {
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Memuat...", egui::FontId::proportional(14.0), Color32::from_white_alpha(170));
            }
            let (at, dur, on, bad) = if media { notice(ui, more, r, false) } else { (0.0, 0.0, true, false) };
            if stage.clicked() && media { play = true; }
            if stage.double_clicked() { leave = true; }

            let w = if media { (r.width() - 48.0).min(960.0) } else { 178.0 };
            let pill = egui::Rect::from_center_size(egui::pos2(r.center().x, r.bottom() - 54.0), egui::vec2(w, 56.0));
            let near = ui.rect_contains_pointer(pill);
            let awake = near || !on || bad || now - more.awake < 2.5;
            let a = ctx.animate_bool_with_time(egui::Id::new("tombol-layar"), awake, 0.2);
            if awake && on && !near { ctx.request_repaint_after(std::time::Duration::from_secs_f64((2.55 - (now - more.awake)).max(0.05))); }
            if !awake { ctx.set_cursor_icon(egui::CursorIcon::None); }
            if a < 0.05 { return; }
            ui.set_opacity(a);
            let p = ui.painter();
            let name = egui::Rect::from_min_size(r.min + egui::vec2(24.0, 20.0), egui::vec2((r.width() - 48.0).min(520.0), 36.0));
            p.rect_filled(name, 12.0, Color32::from_black_alpha(150));
            put(ui, p, e.name.to_string(), 14.5, Color32::WHITE, name.left_center() + egui::vec2(14.0, -9.0), name.width() - 28.0);
            p.rect_filled(pill, 20.0, Color32::from_black_alpha(175));
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(pill.shrink2(egui::vec2(12.0, 9.0))).layout(Layout::left_to_right(Align::Center)));
            u.spacing_mut().item_spacing.x = 6.0;
            let icon = egui::FontId::proportional(18.0);
            if glass(&mut u, ic::CARET_LEFT, icon.clone(), prev.is_some(), "Sebelumnya") { go = prev; }
            if media && glass(&mut u, if on { fi::PAUSE } else { fi::PLAY }, full(20.0), !bad, "Putar atau jeda (Spasi)") { play = true; }
            if glass(&mut u, ic::CARET_RIGHT, icon.clone(), next.is_some(), "Berikutnya") { go = next; }
            if media {
                let c = Color32::from_white_alpha(210);
                u.add_sized([46.0, 20.0], egui::Label::new(RichText::new(player::time(at)).color(c)));
                let w = (u.available_width() - 270.0).max(60.0);
                if let Some(t) = track(&mut u, w, if dur > 0.0 { (at / dur) as f32 } else { 0.0 }) {
                    if let Some(p) = &more.player { if dur > 0.0 { p.seek(t as f64 * dur); } }
                }
                u.add_sized([46.0, 20.0], egui::Label::new(RichText::new(if dur > 0.0 { player::time(dur) } else { "-".into() }).color(c)));
                sound(&mut u, more);
                if glass(&mut u, ic::ARROW_CLOCKWISE, icon.clone(), shown, "Putar gambar 90 derajat") { if let Some(p) = &mut more.player { p.spin += 90; } }
            }
            if glass(&mut u, ic::ARROWS_IN, icon, true, "Keluar dari layar penuh (Esc)") { leave = true; }
        });
        DARK.store(dark, Ordering::Relaxed);
        more.big.end();
        ctx.input(|k| {
            let (l, r) = (k.key_pressed(egui::Key::ArrowLeft), k.key_pressed(egui::Key::ArrowRight));
            // Saat memutar video, panah untuk maju mundur 5 detik.
            if more.player.is_some() { jump = (r as i32 - l as i32) as f64 * 5.0; }
            else if l { go = prev; } else if r { go = next; }
            if k.key_pressed(egui::Key::Escape) || k.key_pressed(egui::Key::F) { leave = true; }
        });
        if jump != 0.0 {
            if let Some(p) = &mut more.player { let at = p.look(ctx, |s| s.pos); p.seek(at + jump); }
        }
        if leave { more.screen = false; ctx.request_repaint(); }
        if play { self.toggle_play(ctx); }
        if let Some(k) = go { self.open_preview(order[k]); }
    }

    fn toggle_play(&mut self, ctx: &egui::Context) {
        let v = if self.more.mute { 0.0 } else { self.more.volume };
        match &mut self.more.player {
            Some(p) => p.toggle(ctx, v),
            None => self.more.auto = true,
        }
    }

    pub fn preview_modal(&mut self, ctx: &egui::Context) {
        // Video dari HP memakai pemutar yang sama.
        if self.more.phone.watching() { return; }
        let Some(path) = self.more.preview.clone() else { (self.more.player, self.more.auto) = (None, false); return };
        let same = |i: &usize| self.files.get(*i).is_some_and(|e| path.file_name().is_some_and(|n| *n == *e.name) && path.parent() == Some(&*e.folder));
        let order: Vec<usize> = if self.tab == Tab::Dups {
            self.dup_rows.iter().filter_map(|r| r.as_ref().ok().copied()).collect()
        } else if self.albums.is_empty() || self.loose.iter().any(same) {
            if self.albums.is_empty() { self.view.clone() } else { self.loose.clone() }
        } else {
            // Pratinjau dari kartu folder: panah kiri/kanan berkeliling di folder itu saja.
            self.albums.iter().find(|a| a.files.iter().any(same)).map(|a| a.files.clone()).unwrap_or_default()
        };
        let (order, pos) = match order.iter().position(|i| same(i)) {
            Some(p) => (order, p),
            None => match (0..self.files.len()).find(same) { Some(i) => (vec![i], 0), None => { self.more.preview = None; return } },
        };
        let i = order[pos];
        let ext = ext_of(&norm_path(&path)).to_string();
        let screen = ctx.screen_rect().size();
        let media = player::plays(&ext) && !self.files[i].cloud;
        let bar = if media { 44.0 } else { 0.0 };
        let size = egui::vec2((screen.x * 0.8).min(1100.0), screen.y * 0.66);
        if self.more.player.as_ref().is_some_and(|p| p.path != path) { self.more.player = None; }
        if media && self.more.auto && self.more.player.is_none() {
            self.more.player = Some(Player::new(ctx, &path, if self.more.mute { 0.0 } else { self.more.volume }));
        }
        self.more.big.begin(ctx);
        if TEXT.contains(&ext.as_str()) && !self.files[i].cloud && self.more.text.0 != path {
            use std::io::Read;
            let mut b = vec![];
            if let Ok(f) = std::fs::File::open(&path) { let _ = f.take(40_000).read_to_end(&mut b); }
            self.more.text = (path.clone(), String::from_utf8_lossy(&b).replace('\t', "    "));
        }
        if self.more.screen_on { return self.screen_view(ctx, i, media, &order, pos); }
        let e = &self.files[i];
        let asking = self.confirm.is_some();
        let media_ok = clean::fits(&self.files[i]);
        let mut clean = false;
        let (mut step, mut close, mut open, mut toggle_sel, mut del, mut acts) = (0i32, false, false, false, false, vec![]);
        let more = &mut self.more;
        let color = self.cfg.categories.iter().find(|c| c.name == *e.cat).map_or(Color32::from_rgb(142, 142, 147), |c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
        let hide = modal("pratinjau", ctx, size.x, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(bold(e.name.chars().take(90).collect::<String>()).size(17.0)).truncate());
            });
            let (r, stage) = ui.allocate_exact_size(size - egui::vec2(0.0, 40.0 + bar), if media || fills(&ext) { egui::Sense::click() } else { egui::Sense::hover() });
            if stage.double_clicked() && fills(&ext) { more.screen = true; }
            ui.painter().rect_filled(r, 12.0, bg());
            let still = more.big.get(e);
            let shown = more.player.as_mut().is_some_and(|p| {
                p.fit((r.width().max(r.height()) * ui.ctx().pixels_per_point()) as u32);
                p.paint(ui, r, still.as_ref().map(|t| t.size_vec2()))
            });
            if more.text.0 == path && TEXT.contains(&ext.as_str()) {
                let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(12.0)));
                egui::ScrollArea::both().auto_shrink(false).show(&mut u, |ui| {
                    ui.add(egui::Label::new(RichText::new(&more.text.1).monospace()).extend());
                });
            } else if shown {
            } else if let Some(t) = still {
                let s = t.size_vec2();
                let k = ((r.width() - 16.0) / s.x).min((r.height() - 16.0) / s.y).min(2.0);
                egui::Image::new(&t).corner_radius(8).paint_at(ui, egui::Rect::from_center_size(r.center(), s * k));
            } else {
                { let n = e.name.to_lowercase(); seni::sheet(ui, egui::Rect::from_center_size(r.center(), egui::vec2(104.0, 104.0)), ext_of(&n), &e.cat, color); }
                if !more.big.loaded(e) { ui.painter().text(r.center() + egui::vec2(0.0, 74.0), egui::Align2::CENTER_CENTER, "Memuat...", egui::FontId::proportional(13.0), muted()); }
            }
            if media {
                let was = more.player.is_some();
                let hit = controls(ui, more, r, stage.hovered());
                if hit || stage.clicked() { if was { let v = if more.mute { 0.0 } else { more.volume }; if let Some(p) = &mut more.player { p.toggle(ui.ctx(), v); } } else { more.auto = true; } }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{}, {}, diubah {}. {} dari {}", human(e.size), e.cat, date(e.mtime), num(pos + 1), num(order.len()))).color(muted()));
            ui.add(egui::Label::new(RichText::new(e.dir()).size(12.5).color(muted())).truncate());
            if let Some(l) = &e.lock { ui.label(RichText::new(format!("{} {}", ic::LOCK_SIMPLE, l.reason())).color(locked())); }
            else if let Some(w) = &e.warn { ui.label(RichText::new(format!("{} {w}", ic::WARNING)).color(locked())); }
            ui.horizontal(|ui| {
                if ui.add_enabled(pos > 0, Button::new(ic::CARET_LEFT)).on_hover_text("Sebelumnya (panah kiri)").clicked() { step = -1; }
                if ui.add_enabled(pos + 1 < order.len(), Button::new(ic::CARET_RIGHT)).on_hover_text("Berikutnya (panah kanan)").clicked() { step = 1; }
                if ui.button(if ops::starts(&e.n()) { "Jalankan..." } else if shows(&e.n()) { "Buka di aplikasi lain" } else { "Buka file" }).clicked() { open = true; }
                if fills(&ext) && ui.button(ic::ARROWS_OUT).on_hover_text("Layar penuh (F, atau klik dua kali)").clicked() { more.screen = true; }
                if more.player.as_ref().is_some_and(|p| p.tex.is_some()) && ui.button(ic::ARROW_CLOCKWISE).on_hover_text("Putar gambar 90 derajat").clicked() {
                    if let Some(p) = &mut more.player { p.spin += 90; }
                }
                if media_ok && ui.button(format!("{} Bersihkan", ic::BROOM)).on_hover_text("Lihat satu per satu foto dan video di folder ini, hapus atau simpan dengan satu tombol").clicked() { clean = true; }
                if ui.button(if e.sel { "Batal pilih" } else { "Pilih" }).on_hover_text("Tombol P").clicked() { toggle_sel = true; }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Tutup", solid())).clicked() { close = true; }
                    if ui.add_enabled(e.lock.is_none() && self.rx.is_none(), Button::new(RichText::new("Hapus...").color(danger()))).clicked() { del = true; }
                });
            });
            ui.input(|k| {
                if asking { return; }
                if k.key_pressed(egui::Key::ArrowLeft) && pos > 0 { step = -1; }
                if k.key_pressed(egui::Key::ArrowRight) && pos + 1 < order.len() { step = 1; }
                if k.key_pressed(egui::Key::P) { toggle_sel = true; }
                if k.key_pressed(egui::Key::F) && fills(&ext) { more.screen = true; }
            });
        });
        more.big.end();
        // Selagi konfirmasi terbuka di atasnya, pratinjau diam di tempat.
        if asking { return; }
        if clean {
            let ids: Vec<usize> = order.iter().copied().filter(|&k| self.files[k].folder == e.folder).collect();
            return self.clean_start(ctx, &ids, Some(i));
        }
        if open {
            if let Some(p) = &self.more.player { p.play(false); }
            acts.push(if ops::starts(&e.n()) || viewer::reads(&e.n()) { Act::Open(path.clone()) } else { Act::External(path.clone()) });
        }
        if del {
            self.confirm = Some(vec![Job { warn: e.warn.clone(), path: path.clone(), size: e.size, mtime: e.mtime }]);
            if let Some(p) = &self.more.player { p.play(false); }
            // Setelah dihapus lanjut ke foto atau video di sebelahnya, kalau ada.
            let kin = |k: &usize| self.files.get(order[*k]).filter(|x| !x.cloud && fills(ext_of(&x.n()))).map(|x| x.path());
            self.more.after = if !fills(&ext) { None } else { (pos + 1..order.len()).take(400).find_map(|k| kin(&k)).or_else(|| (0..pos).rev().take(400).find_map(|k| kin(&k))) };
            return;
        }
        if toggle_sel { self.files[i].sel ^= true; }
        if step != 0 { self.open_preview(order[(pos as i32 + step) as usize]); }
        if close || (hide && !self.more.screen) { (self.more.preview, self.more.player, self.more.auto) = (None, None, false); }
        for a in acts { self.apply(ctx, a); }
    }

    // ---------- hapus ----------

    /// Sudah disetujui: tutup videonya supaya filenya lepas, lalu lanjut ke file sebelahnya.
    pub fn leave_preview(&mut self, jobs: &[Job]) {
        if self.more.preview.as_ref().is_some_and(|p| jobs.iter().any(|j| j.path == *p)) {
            (self.more.player, self.more.auto) = (None, false);
            self.more.preview = self.more.after.take();
        }
    }

    /// Selesai menghapus atau memindah. Kalau semuanya beres cukup pemberitahuan kecil; jendela hanya untuk yang gagal.
    pub fn finish(&mut self, r: Vec<(PathBuf, u64, Result<(), String>)>, undo: Vec<Entry>) {
        let ok = r.iter().filter(|x| x.2.is_ok()).count();
        if ok < r.len() { self.report = Some(r); return; }
        let what = if r.len() == 1 { r[0].0.file_name().unwrap_or_default().to_string_lossy().chars().take(40).collect() } else { format!("{} file", num(ok)) };
        self.more.toast = Toast::new(format!("{what} {}", if self.more.report_moved { "sudah dipindahkan" } else { "masuk Recycle Bin" }), undo);
    }

    fn undo(&mut self, ctx: &egui::Context, list: Vec<Entry>) {
        self.busy = "Mengembalikan...".into();
        self.deleting = true;
        self.more.since = Some(std::time::Instant::now());
        self.spawn(ctx, move |send, _| {
            let mut drives = crate::platform::drives();
            for e in &list {
                if let Some(d) = e.folder.ancestors().last() { if !drives.iter().any(|x| x == d) { drives.push(d.into()); } }
            }
            // Yang paling baru dihapus ada di depan, jadi itu yang diambil kalau alamatnya sama.
            let mut bin: HashMap<String, crate::trash::Item> = HashMap::new();
            for i in crate::trash::list(&drives) { if !i.is_dir { bin.entry(norm_path(&i.orig)).or_insert(i); } }
            let out = list.into_iter().map(|e| {
                let r = match bin.get(&e.n()) { Some(i) => crate::trash::restore(i).map_err(|e| Cause::from_io(&e).text()), None => Err("Sudah tidak ada di Recycle Bin.".into()) };
                (e, r)
            }).collect();
            crate::platform::bin_changed();
            send(Msg::Undone(out));
        });
    }

    pub fn undone(&mut self, r: Vec<(Entry, Result<PathBuf, String>)>) {
        let (mut ok, mut why, mut lines) = (0, None, vec![]);
        for (mut e, r) in r {
            match r {
                Ok(p) => {
                    lines.push(format!("Dikembalikan  {}  {}", human(e.size), p.display()));
                    if let Some(n) = p.file_name().and_then(|n| n.to_str()) { e.name = n.into(); }
                    e.sel = false;
                    self.files.push(e);
                    ok += 1;
                }
                Err(t) => why = Some(t),
            }
        }
        self.log_lines(lines);
        self.read_disks();
        self.trash = None;
        self.deleting = false;
        self.save_index();
        let what = if ok > 0 { format!("{} file dikembalikan ke tempat asalnya", num(ok)) } else { "Belum bisa dikembalikan".into() };
        self.more.toast = Toast::new(match why { Some(w) => format!("{what}. {w}"), None => what }, vec![]);
    }

    /// Digambar melayang, jadi daftar di belakangnya tidak bergeser.
    pub fn toast(&mut self, ctx: &egui::Context, lift: f32) {
        let busy = self.deleting || (self.rx.is_some() && !self.more.scanning);
        let slow = busy && self.more.since.is_none_or(|t| t.elapsed().as_millis() > 500);
        if busy && !slow { ctx.request_repaint_after(std::time::Duration::from_millis(120)); }
        // Menu klik kanan tidak boleh tertutup pemberitahuan.
        if (self.more.toast.is_none() || ctx.is_context_menu_open()) && !slow { return; }
        let (mut undo, mut close, mut go) = (false, false, false);
        let free = self.rx.is_none();
        let r = egui::Area::new("pemberitahuan".into()).order(egui::Order::Tooltip).anchor(egui::Align2::CENTER_BOTTOM, [118.0, -18.0 - lift]).show(ctx, |ui| {
            let sh = egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(60) };
            egui::Frame::new().fill(duo([44, 44, 48], [62, 62, 68])).corner_radius(14).shadow(sh).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| ui.horizontal(|ui| {
                if slow {
                    match share(&self.busy) {
                        Some(f) => {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(110.0, 6.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 3.0, Color32::from_white_alpha(50));
                            ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * f), 3.0, Color32::WHITE);
                            ui.add_space(4.0);
                        }
                        None => { ui.add(egui::Spinner::new().size(16.0).color(Color32::WHITE)); }
                    }
                    ui.label(RichText::new(&self.busy).color(Color32::WHITE));
                    if ui.add(Button::new(bold("Hentikan").color(Color32::from_rgb(120, 180, 255))).frame(false)).clicked() { self.cancel.store(true, Ordering::Relaxed); }
                } else if let Some(t) = &self.more.toast {
                    ui.label(RichText::new(&t.text).color(Color32::WHITE));
                    if !t.undo.is_empty() || !t.back.is_empty() {
                        ui.add_space(6.0);
                        undo = ui.add_enabled(free, Button::new(bold("Urungkan").color(Color32::from_rgb(120, 180, 255))).frame(false)).clicked();
                    }
                    if t.go.is_some() {
                        ui.add_space(6.0);
                        go = ui.add(Button::new(bold("Buka foldernya").color(Color32::from_rgb(120, 180, 255))).frame(false)).clicked();
                    }
                    close = ui.add(Button::new(RichText::new(ic::X).size(12.0).color(Color32::from_white_alpha(160))).frame(false)).clicked();
                }
            }));
        });
        if slow { return; }
        let Some(t) = &mut self.more.toast else { return };
        if !r.response.contains_pointer() { t.left -= ctx.input(|i| i.unstable_dt).min(0.25); }
        if undo {
            let (list, back) = (std::mem::take(&mut t.undo), std::mem::take(&mut t.back));
            self.more.toast = None;
            if back.is_empty() { self.undo(ctx, list); } else { self.shift_undo(ctx, back); }
        } else if go {
            let d = t.go.take();
            self.more.toast = None;
            // Tab HP atau Beranda tidak diganti, foldernya dibuka di tab baru.
            if let Some(d) = d { if self.special() { self.tab_new(None); } self.go_folder(ctx, vec![d]); }
        } else if close || t.left <= 0.0 { self.more.toast = None; ctx.request_repaint(); } else { ctx.request_repaint_after(std::time::Duration::from_millis(200)); }
    }

    // ---------- pindah ----------

    pub fn ask_folder(&mut self, ctx: &egui::Context, what: u8, title: &'static str) {
        self.more.picker = Some(Picker::new(ctx, what, title, self.more.last_dir.clone(), &self.sys));
    }

    fn picker_modal(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.more.picker else { return };
        let (what, r) = (p.what, p.show(ctx));
        if matches!(r, Picked::Wait) { return; }
        self.more.picker = None;
        let Picked::Done(p) = r else { return };
        self.more.last_dir = Some(p.clone());
        match what {
            0 => self.add_folder(p),
            1 => { self.cfg.in_use_folders.insert(norm_path(&p)); self.changed(); }
            4 => if let Some((z, only)) = self.more.unpack.take() { self.unpack(ctx, z, only, Some(p)); },
            5 => if !self.cfg.pins.iter().any(|x| norm(x) == norm_path(&p)) { self.pin(&p); },
            6 => { let (v, away) = std::mem::take(&mut self.more.phone.bag); let src = self.more.phone.from.clone(); self.phone_take(v, p, away, src) },
            _ => { let v = std::mem::take(&mut self.more.bag); self.shift(ctx, v.into_iter().map(|f| (f, p.clone())).collect(), what == 2); }
        }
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
        if (self.more.apps.is_none() || std::mem::take(&mut self.more.apps_old)) && self.more.apps_rx.is_none() {
            let (tx, rx) = channel();
            self.more.apps_rx = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || { let _ = tx.send(platform::apps()); ctx.request_repaint(); });
        }
        let more = &mut self.more;
        ui.horizontal(|ui| {
            segmented(ui, &mut more.apps_sort, &[(0, "Terbesar"), (1, "Lama tak dibuka"), (2, "Nama")], 122.0);
            ui.add(egui::TextEdit::singleline(&mut more.apps_q).hint_text(RichText::new("Cari aplikasi").color(muted())).desired_width((ui.available_width() - 335.0).clamp(80.0, 220.0)).margin(egui::vec2(10.0, 7.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Muat ulang").clicked() { more.apps = None; }
                if ui.button("Pengaturan Windows").on_hover_text("Untuk aplikasi dari Microsoft Store").clicked() { std::thread::spawn(|| platform::run("ms-settings:appsfeatures", "")); }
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
            let b = egui::Rect::from_center_size(r.left_center() + egui::vec2(24.0, 0.0), egui::vec2(38.0, 38.0));
            match more.app_pic.get(&a.name) {
                Some(t) => egui::Image::new(t).paint_at(ui, b),
                None => {
                    // Tanpa ikon: huruf depannya, dengan warna tetap per nama.
                    let hue = a.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize;
                    let c = [[0, 122, 255], [175, 82, 222], [52, 160, 89], [235, 120, 0], [88, 86, 214], [220, 50, 90], [30, 140, 165]][hue % 7];
                    seni::stamp(ui, b, seni::Art::Tile, Color32::from_rgb(c[0], c[1], c[2]));
                    ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, a.name.chars().next().unwrap_or('?').to_uppercase().to_string(), egui::FontId::new(18.0, egui::FontFamily::Name("bold".into())), Color32::WHITE);
                }
            }
            let w = r.width() - 380.0;
            put(ui, &p, a.name.as_str(), 14.5, ink(), r.min + egui::vec2(54.0, 9.0), w);
            let pal = apps::shares(v, i).map(|k| format!("{}. Ukurannya dihitung bareng {}", a.publisher, v[k].name));
            put(ui, &p, pal.unwrap_or_else(|| a.publisher.clone()), 12.5, muted(), r.min + egui::vec2(54.0, 29.0), w);
            put(ui, &p, if a.size > 0 { human(a.size) } else { "-".into() }, 14.0, ink(), egui::pos2(r.right() - 320.0, r.top() + 18.0), 90.0);
            let wait = more.app_wait.contains(&a.key);
            put(ui, &p, if wait { "menunggu pencopot".into() } else { format!("dibuka {}", ago(a.last)) }, 13.0, if wait { accent() } else { muted() }, egui::pos2(r.right() - 230.0, r.top() + 19.0), 140.0);
            let br = egui::Rect::from_center_size(egui::pos2(r.right() - 40.0, r.center().y), egui::vec2(72.0, 32.0));
            if ui.put(br, Button::new(RichText::new("Copot").color(danger()))).clicked() { ask = Some(i); }
        });
        if ask.is_some() { more.app_ask = ask; }
    }

    fn app_modal(&mut self, ctx: &egui::Context) {
        let Some(a) = self.more.app_ask.and_then(|i| self.more.apps.as_ref()?.get(i)).cloned() else { self.more.app_ask = None; return };
        let (mut go, mut no) = (false, false);
        let pal = self.more.apps.as_ref().and_then(|v| Some(v[apps::shares(v, self.more.app_ask?)?].name.clone()));
        if apps::orphan(&a) {
            // Pencopotnya sudah hilang tapi foldernya masih ada.
            let hide = modal("copot-sisa", ctx, 440.0, |ui| {
                ui.add(egui::Label::new(bold(format!("Pencopot {} sudah tidak ada", a.name)).size(20.0)).wrap());
                ui.add(egui::Label::new("Kemungkinan aplikasinya sudah dicopot dan tinggal foldernya. Buka foldernya, lihat isinya, lalu hapus kalau memang tidak dipakai lagi.").wrap());
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Buka foldernya", solid())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go { self.go_folder(ctx, vec![PathBuf::from(&a.folder)]); }
            if go || no || hide { self.more.app_ask = None; }
            return;
        }
        let hide = modal("copot", ctx, 440.0, |ui| {
            ui.add(egui::Label::new(bold(format!("Copot {}?", a.name)).size(20.0)).wrap());
            ui.add(egui::Label::new("Rapiin membuka pencopot resmi dari aplikasinya. Ikuti langkah di jendela yang muncul. Setelah selesai, aplikasinya hilang sendiri dari daftar ini.").wrap());
            if a.name.starts_with("Microsoft Edge") { ui.add(egui::Label::new(RichText::new("Sebaiknya jangan. Beberapa bagian Windows dan aplikasi lain bergantung pada Edge.").color(locked())).wrap()); }
            if let Some(p) = &pal { ui.add(egui::Label::new(RichText::new(format!("Ukurannya persis sama dengan {p}, jadi kemungkinan filenya dipakai bareng dan ruang yang lega cuma sedikit.")).color(muted())).wrap()); }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add(primary("Buka pencopot", danger())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go {
            match apps::split_command(&a.uninstall) {
                Some((e, x)) => {
                    // Windows bisa menunggu izin admin; jangan sampai Rapiin ikut menunggu.
                    std::thread::spawn(move || { let _com = platform::Com::new(); platform::run(&e, &x) });
                    self.log_line(format!("Pencopot dibuka  {}", a.name));
                    if !self.more.app_wait.contains(&a.key) {
                        self.more.app_wait.push(a.key.clone());
                        let (tx, c, a) = (self.more.app_gone.0.clone(), ctx.clone(), apps::AppInfo { size: if pal.is_some() { 0 } else { a.size }, ..a.clone() });
                        // Dipantau sampai catatannya hilang, paling lama 15 menit.
                        std::thread::spawn(move || for k in 0..450 {
                            std::thread::sleep(std::time::Duration::from_secs(2));
                            let list = platform::apps();
                            if k == 449 || !list.iter().any(|x| x.key == a.key) { let _ = tx.send((a.key, a.name, a.size, list)); c.request_repaint(); return; }
                        });
                    }
                }
                None => self.note = Some((format!("Pencopot {} tidak bisa dibuka. Coba lewat Pengaturan Windows.", a.name), true)),
            }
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
        self.viewer_modal(ctx);
        self.ops_modals(ctx);
        if let Some(w) = self.more.take.take() { self.ask_folder(ctx, w, if w == 3 { "Salin ke folder" } else { "Pindahkan ke folder" }); }
        self.picker_modal(ctx);
        self.label_modal(ctx);
        self.tidy_modal(ctx);
        self.sweep_modal(ctx);
        self.phone_modals(ctx);
        self.heavy_modal(ctx);
        self.heavy_fail_modal(ctx);
        self.app_modal(ctx);
    }
}
