use crate::{health::Monitor, platform, rules::*, scan::*, thumbs::Thumbs};
use eframe::egui::{self, Align, Button, Color32, Layout, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::SystemTime;

const INK: Color32 = Color32::from_rgb(28, 28, 30);
const MUTED: Color32 = Color32::from_rgb(104, 104, 112);
const ACCENT: Color32 = Color32::from_rgb(10, 104, 235);
const DANGER: Color32 = Color32::from_rgb(215, 45, 38);
const LOCKED: Color32 = Color32::from_rgb(158, 88, 0);
const BG: Color32 = Color32::from_rgb(242, 242, 247);
const FILL: Color32 = Color32::from_rgb(229, 229, 235);
const LINE: Color32 = Color32::from_rgb(232, 232, 237);
const PICK: Color32 = Color32::from_rgb(224, 237, 255);

enum Msg {
    Progress(String),
    Scanned(Vec<Entry>, ScanStats),
    Dups(Vec<Vec<String>>),
    Deleted(Vec<(PathBuf, u64, Result<(), String>)>),
}

#[derive(PartialEq, Clone, Copy)]
enum Tab { Files, Tips, Health, Dups, Cats, Rules, History }
#[derive(PartialEq, Clone, Copy)]
enum Sort { Name, Cat, Size, Date, Status }
#[derive(PartialEq, Clone, Copy)]
enum Show { All, Free, Locked, Selected }

enum Act {
    Use(Vec<usize>, bool),
    UseFolder(String, bool),
    Cat(Vec<usize>, Option<String>),
    Open(PathBuf),
    Reveal(PathBuf),
}

pub struct App {
    cfg: Config,
    cfg_ok: bool,
    sys: SysPaths,
    files: Vec<Entry>,
    view: Vec<usize>,
    sums: HashMap<String, (usize, u64)>,
    all: (usize, u64),
    free: u64,
    dup_rows: Vec<Result<usize, (usize, u64)>>,
    first: bool,
    stale: bool,
    tab: Tab,
    sort: (Sort, bool),
    show: Show,
    cat: Option<String>,
    search: String,
    min_mb: f32,
    min_age: u32,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    busy: String,
    deleting: bool,
    note: Option<(String, bool)>,
    dups: Option<Vec<Vec<String>>>,
    confirm: Option<Vec<Job>>,
    report: Option<Vec<(PathBuf, u64, Result<(), String>)>>,
    history: Vec<String>,
    new_word: String,
    new_ext: String,
    cat_edit: Vec<(String, String, String)>,
    installed: bool,
    hide_install: bool,
    older: bool,
    thumbs: Thumbs,
    tip: Option<usize>,
    mon: Option<Monitor>,
    by_cpu: bool,
    tips: Vec<(usize, u64)>,
    disks: Vec<(String, u64, u64)>,
}

pub fn human(b: u64) -> String {
    let mut v = b as f64;
    for u in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if u == "B" { format!("{b} B") } else { format!("{v:.1} {u}").replace('.', ",") };
        }
        v /= 1024.0;
    }
    format!("{v:.2} TB").replace('.', ",")
}

/// Teks tebal (di egui, `strong` hanya mengubah warna).
fn bold(t: impl Into<String>) -> RichText {
    RichText::new(t).family(egui::FontFamily::Name("bold".into()))
}

fn date(t: Option<SystemTime>) -> String {
    t.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%d/%m/%Y").to_string()).unwrap_or_else(|| "-".into())
}

fn cfg_dir() -> PathBuf {
    platform::known("Roaming").unwrap_or_else(std::env::temp_dir).join("Rapiin")
}

fn load_cfg() -> (Config, bool) {
    let p = cfg_dir().join("pengaturan.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => match serde_json::from_str(&s) {
            Ok(c) => (c, true),
            Err(_) => {
                let _ = std::fs::rename(&p, p.with_extension("rusak.json"));
                (Config::default(), false)
            }
        },
        Err(e) => (Config::default(), e.kind() == std::io::ErrorKind::NotFound),
    }
}

pub fn run() -> eframe::Result {
    let icon = egui::IconData { rgba: include_bytes!("../assets/icon64.rgba").to_vec(), width: 64, height: 64 };
    eframe::run_native(
        "Rapiin",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1180.0, 740.0])
                .with_min_inner_size([900.0, 560.0])
                .with_icon(icon),
            ..Default::default()
        },
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (k, b) in [("ui", &include_bytes!("../assets/medium.ttf")[..]), ("bold", &include_bytes!("../assets/bold.ttf")[..])] {
        fonts.font_data.insert(k.into(), Arc::new(egui::FontData::from_static(b)));
    }
    let base = fonts.families[&egui::FontFamily::Proportional].clone();
    // Segoe UI sebagai cadangan untuk huruf di luar Latin pada nama file.
    let mut base2 = base.clone();
    if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), Arc::new(egui::FontData::from_owned(b)));
        base2.insert(0, "segoe".into());
    }
    let with = |f: &str| { let mut v = vec![f.to_string()]; v.extend(base2.clone()); v };
    let (r, b) = (with("ui"), with("bold"));
    fonts.families.insert(egui::FontFamily::Proportional, r);
    fonts.families.insert(egui::FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        use egui::{FontId, TextStyle::*};
        s.text_styles = [
            (Heading, FontId::new(20.0, egui::FontFamily::Name("bold".into()))), (Body, FontId::proportional(14.5)),
            (Button, FontId::proportional(14.5)), (Small, FontId::proportional(12.5)),
            (Monospace, FontId::monospace(13.0)),
        ].into();
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(13.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.icon_width = 19.0;
        s.spacing.icon_width_inner = 11.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = 10.into();
            w.expansion = 0.0;
            w.bg_stroke = egui::Stroke::NONE;
            w.weak_bg_fill = FILL;
            w.bg_fill = FILL;
        }
        v.widgets.hovered.bg_fill = Color32::from_rgb(246, 246, 250);
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, LINE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(218, 218, 226);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(205, 205, 215);
        v.window_corner_radius = 18.into();
        v.menu_corner_radius = 14.into();
        v.window_stroke = egui::Stroke::new(1.0_f32, LINE);
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(28) };
        v.window_shadow = v.popup_shadow;
        v.override_text_color = Some(INK);
        v.panel_fill = BG;
        v.window_fill = Color32::WHITE;
        v.extreme_bg_color = Color32::from_rgb(236, 236, 241);
        v.selection.bg_fill = PICK;
        v.selection.stroke.color = INK;
        s.spacing.menu_margin = egui::Margin::same(8);
    });
}

fn primary(t: impl Into<String>, c: Color32) -> Button<'static> {
    Button::new(bold(t).color(Color32::WHITE)).fill(c)
}

fn tint(c: Color32, a: f32) -> Color32 {
    let f = |x: u8| (255.0 - (255.0 - x as f32) * a) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Label kecil berlatar warna; teks panjang dipotong.
fn pill(ui: &mut Ui, text: &str, c: Color32) -> egui::Response {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), egui::FontId::proportional(13.0), c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width() - 18.0);
    let g = ui.fonts(|f| f.layout_job(job));
    let (r, resp) = ui.allocate_exact_size(g.size() + egui::vec2(18.0, 7.0), egui::Sense::hover());
    ui.painter().rect_filled(r, r.height() / 2.0, tint(c, 0.13));
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    resp
}

fn card() -> egui::Frame {
    egui::Frame::new().fill(Color32::WHITE).corner_radius(16).inner_margin(egui::Margin::symmetric(16, 12))
}

/// Tab geser: latar abu, pilihan aktif putih dengan bayangan tipis.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)], w: f32) -> bool {
    let (r, _) = ui.allocate_exact_size(egui::vec2(w * items.len() as f32 + 6.0, 36.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 11.0, FILL);
    let id = ui.id().with(items[0].1);
    let at = items.iter().position(|x| x.0 == *cur).unwrap_or(0);
    let x = ui.ctx().animate_value_with_time(id, at as f32, 0.16);
    let knob = egui::Rect::from_min_size(r.min + egui::vec2(3.0 + x * w, 3.0), egui::vec2(w, 30.0));
    let sh = egui::Shadow { offset: [0, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(26) };
    ui.painter().add(sh.as_shape(knob, 9.0));
    ui.painter().rect_filled(knob, 9.0, Color32::WHITE);
    let mut ch = false;
    for (i, (v, t)) in items.iter().enumerate() {
        let c = egui::Rect::from_min_size(r.min + egui::vec2(3.0 + i as f32 * w, 3.0), egui::vec2(w, 30.0));
        if ui.interact(c, id.with(i), egui::Sense::click()).clicked() && *cur != *v { *cur = *v; ch = true; }
        let f = if i == at { egui::FontFamily::Name("bold".into()) } else { egui::FontFamily::Proportional };
        ui.painter().text(c.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::new(14.0, f), INK);
    }
    ch
}

fn paint_tick(ui: &Ui, c: egui::Pos2, on: bool) {
    let p = ui.painter();
    if on {
        p.circle_filled(c, 11.0, ACCENT);
        let s = egui::Stroke::new(2.0_f32, Color32::WHITE);
        p.line_segment([c + egui::vec2(-4.5, 0.5), c + egui::vec2(-1.2, 3.8)], s);
        p.line_segment([c + egui::vec2(-1.2, 3.8), c + egui::vec2(4.8, -3.6)], s);
    } else {
        p.circle(c, 10.5, Color32::WHITE, egui::Stroke::new(1.5_f32, Color32::from_rgb(178, 178, 188)));
    }
}

fn tick(ui: &mut Ui, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
    paint_tick(ui, r.center(), on);
    resp
}

fn toggle(ui: &mut Ui, on: &mut bool, text: &str) -> bool {
    let before = *on;
    ui.horizontal(|ui| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(46.0, 28.0), egui::Sense::click());
        if resp.clicked() { *on = !*on; }
        let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.15);
        ui.painter().rect_filled(r, 14.0, if *on { Color32::from_rgb(40, 167, 80) } else { Color32::from_rgb(205, 205, 213) });
        ui.painter().circle_filled(egui::pos2(r.left() + 14.0 + t * 18.0, r.center().y), 12.0, Color32::WHITE);
        ui.add(egui::Label::new(text).wrap());
    });
    before != *on
}

/// Kotak warna membulat berisi lambang kategori.
fn badge(ui: &Ui, r: egui::Rect, cat: &str, c: Color32) {
    let g = match cat {
        "Dokumen" => "📄", "Foto" => "📷", "Video" => "🎬", "Audio" => "🎵", "Desain" => "🎨", "Kode" => "💻",
        "Installer" => "⬇", "Arsip" => "📦", "Lainnya" => "📎", "Semua" => "🗄", x => x,
    };
    let g: String = g.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
    ui.painter().rect_filled(r, r.height() * 0.26, c);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, g, egui::FontId::proportional(r.height() * 0.52), Color32::WHITE);
}

/// Program dan skrip tidak dijalankan dari sini, cukup ditunjukkan lokasinya.
fn runs_code(n: &str) -> bool {
    matches!(ext_of(n), "exe" | "msi" | "bat" | "cmd" | "ps1" | "vbs" | "js" | "jse" | "wsf" | "scr" | "com" | "hta" | "reg" | "lnk" | "jar" | "msix" | "appx" | "url" | "pif" | "py")
}

/// Saran bersih-bersih: judul, penjelasan, dan syaratnya. Hanya menyaring, tidak pernah memilih atau menghapus sendiri.
type Tip = (&'static str, &'static str, fn(&Entry) -> bool);
const MB: u64 = 1 << 20;
fn older(e: &Entry, d: i64) -> bool { age_days(e.mtime).is_some_and(|x| x >= d) }
fn in_downloads(e: &Entry) -> bool { e.n.split('/').any(|p| p == "downloads" || p == "unduhan") }
const TIPS: [Tip; 5] = [
    ("Installer lama", "File pemasang yang sudah lebih dari 30 hari. Biasanya tidak perlu lagi setelah aplikasinya terpasang.",
        |e| matches!(ext_of(&e.n), "exe" | "msi" | "msix" | "appx" | "iso") && older(e, 30)),
    ("File besar yang lama tidak diubah", "Di atas 200 MB dan tidak diubah selama 6 bulan.", |e| e.size >= 200 * MB && older(e, 180)),
    ("Arsip lama di Unduhan", "ZIP, RAR, dan sejenisnya yang lebih dari 30 hari di folder Unduhan.",
        |e| matches!(ext_of(&e.n), "zip" | "rar" | "7z" | "tar" | "gz") && in_downloads(e) && older(e, 30)),
    ("Unduhan yang terlupakan", "Semua isi folder Unduhan yang tidak diubah selama 3 bulan.", |e| in_downloads(e) && older(e, 90)),
    ("Unduhan gagal dan file sementara", "Sisa unduhan yang tidak selesai dan file sementara, lebih dari 7 hari.",
        |e| matches!(ext_of(&e.n), "tmp" | "crdownload" | "part" | "partial" | "download") && older(e, 7)),
];

const SORTS: [(Sort, bool, &str); 6] = [
    (Sort::Size, false, "Terbesar ke terkecil"), (Sort::Size, true, "Terkecil ke terbesar"),
    (Sort::Date, false, "Terbaru dulu"), (Sort::Date, true, "Terlama dulu"),
    (Sort::Name, true, "Nama A ke Z"), (Sort::Name, false, "Nama Z ke A"),
];

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let _ = platform::Com::new();
        let (cfg, cfg_ok) = load_cfg();
        let history = std::fs::read_to_string(cfg_dir().join("riwayat.txt"))
            .map(|s| s.lines().rev().take(2000).map(String::from).collect())
            .unwrap_or_default();
        let mut a = App {
            cfg, cfg_ok, sys: SysPaths::detect(), files: vec![], view: vec![], sums: HashMap::new(), all: (0, 0), free: 0, dup_rows: vec![], first: true, stale: true, tab: Tab::Files,
            sort: (Sort::Size, false), show: Show::All, cat: None, search: String::new(), min_mb: 0.0, min_age: 0,
            rx: None, cancel: Default::default(), busy: String::new(), deleting: false, note: None, dups: None,
            confirm: None, report: None, history, new_word: String::new(), new_ext: String::new(), cat_edit: vec![],
            installed: platform::installed_here(), hide_install: false, older: platform::older_installed(), thumbs: Thumbs::new(ctx), tip: None, mon: None, by_cpu: false, tips: vec![], disks: vec![],
        };
        if let Some(s) = SORTS.get(a.cfg.sort as usize) { a.sort = (s.0, s.1); }
        a.reset_cat_edit();
        a
    }

    fn reset_cat_edit(&mut self) {
        self.cat_edit =
            self.cfg.categories.iter().map(|c| (c.name.clone(), c.exts.join(" "), c.words.join(", "))).collect();
    }

    /// Simpan pengaturan lalu hitung ulang kunci dan kategori semua file.
    fn changed(&mut self) {
        for e in &mut self.files {
            classify(e, &self.cfg, &self.sys);
        }
        self.stale = true;
        self.save();
    }

    fn save(&mut self) {
        let d = cfg_dir();
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(&d)?;
            let t = d.join("pengaturan.tmp");
            std::fs::write(&t, serde_json::to_vec_pretty(&self.cfg)?)?;
            std::fs::rename(t, d.join("pengaturan.json"))
        };
        if let Err(e) = save() {
            self.note = Some((format!("Pengaturan gagal disimpan: {e}"), true));
        }
    }

    fn spawn(&mut self, ctx: &egui::Context, f: impl FnOnce(&dyn Fn(Msg), &AtomicBool) + Send + 'static) {
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.cancel = Default::default();
        let (c, ctx) = (self.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            f(&|m| { let _ = tx.send(m); ctx.request_repaint(); }, &c);
        });
    }

    fn read_disks(&mut self) {
        self.disks = platform::drives().iter()
            .filter_map(|d| platform::space(d).map(|(f, t)| (d.to_string_lossy().trim_end_matches('\\').to_string(), f, t))).collect();
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() || self.cfg.folders.is_empty() {
            return;
        }
        self.read_disks();
        self.busy = "Memindai...".into();
        self.note = None;
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let (v, st) = scan(&cfg.folders, &cfg, &sys, cancel, |n, b| {
                send(Msg::Progress(format!("Memindai... {n} file, {}", human(b))))
            });
            send(Msg::Scanned(v, st));
        });
    }

    fn start_dups(&mut self, ctx: &egui::Context) {
        self.busy = "Membandingkan isi file...".into();
        let items: Vec<_> =
            self.files.iter().filter(|e| !e.cloud && !e.in_app && !e.in_project).map(|e| (e.path.clone(), e.n.clone(), e.size)).collect();
        self.spawn(ctx, move |send, cancel| {
            let g = duplicates(&items, cancel, |a, b| {
                if a % 20 == 0 {
                    send(Msg::Progress(format!("Membandingkan isi file... {a} dari {b}")));
                }
            });
            send(Msg::Dups(g));
        });
    }

    fn start_delete(&mut self, ctx: &egui::Context, jobs: Vec<Job>) {
        self.busy = "Memindahkan ke Recycle Bin...".into();
        self.deleting = true;
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let _com = platform::Com::new();
            let mut out = vec![];
            let all = jobs.len();
            for (i, j) in jobs.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    out.push((j.path, j.size, Err("Dibatalkan".into())));
                    continue;
                }
                send(Msg::Progress(format!("Memindahkan ke Recycle Bin... {} dari {all}", i + 1)));
                let r = verify(&j, &cfg, &sys).and_then(|_| platform::recycle(&j.path));
                out.push((j.path, j.size, r));
            }
            send(Msg::Deleted(out));
        });
    }

    fn poll(&mut self) {
        let mut msgs = vec![];
        let mut dead = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(e) => { dead = e == std::sync::mpsc::TryRecvError::Disconnected; break }
                }
            }
        }
        for m in msgs {
            match m {
                Msg::Progress(s) => { self.busy = s; continue }
                Msg::Scanned(v, st) => {
                    let stopped = self.cancel.load(Ordering::Relaxed);
                    let total: u64 = v.iter().map(|e| e.size).sum();
                    let mut s = format!("{} {} file, {}.", if stopped { "Dihentikan di" } else { "Selesai:" }, v.len(), human(total));
                    if st.skipped_dirs > 0 { s += &format!(" {} folder sistem/pengaturan dilewati.", st.skipped_dirs); }
                    if st.errors > 0 { s += &format!(" {} tidak bisa dibaca.", st.errors); }
                    self.note = Some((s, false));
                    self.files = v;
                    self.thumbs.clear();
                    self.dups = None;
                    // aturan bisa berubah selama pindai berjalan
                    for e in &mut self.files { classify(e, &self.cfg, &self.sys); }
                }
                Msg::Dups(g) => {
                    if !self.cancel.load(Ordering::Relaxed) { self.dups = Some(g); }
                }
                Msg::Deleted(r) => {
                    let gone: std::collections::HashSet<_> =
                        r.iter().filter(|x| x.2.is_ok()).map(|x| norm_path(&x.0)).collect();
                    self.files.retain(|e| !gone.contains(&e.n));
                    if let Some(d) = &mut self.dups {
                        for g in d.iter_mut() { g.retain(|n| !gone.contains(n)); }
                        d.retain(|g| g.len() > 1);
                    }
                    self.log(&r);
                    self.read_disks();
                    self.report = Some(r);
                    self.deleting = false;
                }
            }
            self.rx = None;
            self.stale = true;
        }
        if dead && self.rx.is_some() {
            self.rx = None;
            self.deleting = false;
            self.note = Some(("Proses berhenti karena kesalahan. Coba pindai ulang.".into(), true));
        }
    }

    fn log(&mut self, r: &[(PathBuf, u64, Result<(), String>)]) {
        use std::io::Write;
        let now = chrono::Local::now().format("%d/%m/%Y %H:%M");
        let lines: Vec<String> = r.iter().map(|(p, s, x)| match x {
            Ok(_) => format!("{now}  Recycle Bin  {}  {}", human(*s), p.display()),
            Err(e) => format!("{now}  Dilewati ({e})  {}", p.display()),
        }).collect();
        let _ = std::fs::create_dir_all(cfg_dir());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cfg_dir().join("riwayat.txt")) {
            let _ = writeln!(f, "{}", lines.join("\n"));
        }
        for l in lines { self.history.insert(0, l); }
    }

    fn refresh(&mut self) {
        if !self.stale { return; }
        self.stale = false;
        self.sums.clear();
        (self.all, self.free) = ((0, 0), 0);
        for e in &self.files {
            if !self.sums.contains_key(&e.cat) { self.sums.insert(e.cat.clone(), (0, 0)); }
            let s = self.sums.get_mut(&e.cat).unwrap();
            s.0 += 1; s.1 += e.size; self.all.0 += 1; self.all.1 += e.size;
            if e.lock.is_none() { self.free += e.size; }
        }
        self.tips = TIPS.iter().map(|t| {
            self.files.iter().filter(|e| e.lock.is_none() && (t.2)(e)).fold((0, 0), |a, e| (a.0 + 1, a.1 + e.size))
        }).collect();
        self.dup_rows.clear();
        if let Some(d) = &self.dups {
            let ix: HashMap<&str, usize> = self.files.iter().enumerate().map(|(i, e)| (e.n.as_str(), i)).collect();
            for g in d {
                let v: Vec<usize> = g.iter().filter_map(|n| ix.get(n.as_str()).copied()).collect();
                if v.len() > 1 { self.dup_rows.push(Err((v.len(), self.files[v[0]].size))); self.dup_rows.extend(v.into_iter().map(Ok)); }
            }
        }
        let q = self.search.trim().to_lowercase();
        let min = (self.min_mb as f64 * 1048576.0) as u64;
        let (cat, show, age) = (self.cat.clone(), self.show, self.min_age as i64);
        let tip = self.tip;
        let f = &self.files;
        let mut v: Vec<usize> = (0..f.len()).filter(|&i| {
            let e = &f[i];
            cat.as_ref().is_none_or(|c| c == &e.cat)
                && e.size >= min
                && tip.is_none_or(|t| e.lock.is_none() && (TIPS[t].2)(e))
                && (age == 0 || age_days(e.mtime).is_some_and(|d| d >= age))
                && (q.is_empty() || e.n.contains(&q))
                && match show { Show::All => true, Show::Free => e.lock.is_none(), Show::Locked => e.lock.is_some(), Show::Selected => e.sel }
        }).collect();
        let (k, asc) = self.sort;
        let base = |e: &Entry| -> String { e.n.rsplit('/').next().unwrap_or("").to_string() };
        v.sort_by(|&a, &b| {
            let (a, b) = (&f[a], &f[b]);
            let o = match k {
                Sort::Name => base(a).cmp(&base(b)),
                Sort::Cat => a.cat.cmp(&b.cat),
                Sort::Size => a.size.cmp(&b.size),
                Sort::Date => a.mtime.cmp(&b.mtime),
                Sort::Status => a.lock.is_some().cmp(&b.lock.is_some()),
            };
            (if asc { o } else { o.reverse() }).then_with(|| a.n.cmp(&b.n))
        });
        self.view = v;
    }

    fn color(&self, cat: &str) -> Color32 {
        self.cfg.categories.iter().find(|c| c.name == cat)
            .map(|c| Color32::from_rgb(c.color[0], c.color[1], c.color[2])).unwrap_or(Color32::from_rgb(110, 110, 120))
    }

    fn apply(&mut self, a: Act) {
        match a {
            Act::Open(p) => return if runs_code(&norm_path(&p)) { platform::reveal(&p) } else { platform::open(&p) },
            Act::Reveal(p) => return platform::reveal(&p),
            Act::Use(v, on) => for i in v {
                let n = self.files[i].n.clone();
                if on { self.cfg.in_use_files.insert(n); } else { self.cfg.in_use_files.remove(&n); }
            },
            Act::UseFolder(d, on) => {
                let n = norm(&d);
                if on { self.cfg.in_use_folders.insert(n); } else { self.cfg.in_use_folders.remove(&n); }
            }
            Act::Cat(v, c) => for i in v {
                let n = self.files[i].n.clone();
                match &c { Some(c) => self.cfg.overrides.insert(n, c.clone()), None => self.cfg.overrides.remove(&n) };
            },
        }
        self.changed();
    }

    /// Seluruh laptop: semua drive tetap menggantikan folder yang sudah ada di dalamnya.
    fn add_drives(&mut self) {
        self.cfg.folders = platform::drives().iter().map(|d| d.to_string_lossy().into_owned()).collect();
        self.changed();
    }

    fn add_folder(&mut self, p: PathBuf) {
        let s = p.to_string_lossy().into_owned();
        if system_dir(&norm(&s), &self.sys).is_some() {
            self.note = Some(("Itu folder sistem, tidak bisa dipindai.".into(), true));
        } else if !self.cfg.folders.iter().any(|f| norm(f) == norm(&s)) {
            self.cfg.folders.push(s);
            self.changed();
        }
    }

    fn cat_menu(&self, ui: &mut Ui, v: &[usize], acts: &mut Vec<Act>) {
        for c in self.cfg.categories.iter().map(|c| c.name.as_str()).chain([NO_CATEGORY]) {
            if ui.button(c).clicked() {
                acts.push(Act::Cat(v.to_vec(), Some(c.to_string())));
                ui.close_menu();
            }
        }
        ui.separator();
        if ui.button("Kembalikan ke otomatis").clicked() {
            acts.push(Act::Cat(v.to_vec(), None));
            ui.close_menu();
        }
    }

    fn row_menu(&self, ui: &mut Ui, i: usize, acts: &mut Vec<Act>) {
        let e = &self.files[i];
        if !runs_code(&e.n) && ui.button("Buka file").clicked() { acts.push(Act::Open(e.path.clone())); ui.close_menu(); }
        if ui.button("Lihat di Explorer").clicked() { acts.push(Act::Reveal(e.path.clone())); ui.close_menu(); }
        ui.separator();
        let on = self.cfg.in_use_files.contains(&e.n);
        if ui.button(if on { "Lepas tanda Dipakai" } else { "Tandai Dipakai" }).clicked() {
            acts.push(Act::Use(vec![i], !on));
            ui.close_menu();
        }
        let on = self.cfg.in_use_folders.contains(&norm(&e.dir()));
        if ui.button(if on { "Lepas folder ini dari Dipakai" } else { "Tandai seluruh folder ini Dipakai" }).clicked() {
            acts.push(Act::UseFolder(e.dir(), !on));
            ui.close_menu();
        }
        ui.menu_button("Ubah kategori", |ui| self.cat_menu(ui, &[i], acts));
    }

    fn status(&self, ui: &mut Ui, e: &Entry) {
        match &e.lock {
            Some(l) => {
                pill(ui, &format!("🔒 {}", l.reason()), LOCKED)
                    .on_hover_text(match l {
                        Lock::System(_) => "Aturan bawaan, tidak bisa dimatikan",
                        Lock::User(_) => "Bisa diubah di tab Aturan atau lewat klik kanan",
                    });
            }
            None => {
                ui.label(RichText::new(if e.cloud { "Bisa dihapus, isi di OneDrive" } else { "Bisa dihapus" }).color(MUTED));
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(12.0);
        ui.label(bold("Rapiin").size(26.0));
        ui.add_space(6.0);
        for (d, free, total) in &self.disks {
            ui.label(RichText::new(format!("{d} sisa {}", human(*free))).size(13.0));
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 7.0), egui::Sense::hover());
            let used = 1.0 - *free as f32 / (*total).max(1) as f32;
            ui.painter().rect_filled(r, 3.5, FILL);
            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(r.width() * used, 7.0)), 3.5, if used > 0.9 { DANGER } else { ACCENT });
            let _ = resp.on_hover_text(format!("Kapasitas {}", human(*total)));
        }
        ui.add_space(6.0);
        ui.label(bold("Folder yang dipindai"));
        let idle = self.rx.is_none();
        let mut rm = None;
        for (i, f) in self.cfg.folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(idle, Button::new("×").frame(false)).on_hover_text("Keluarkan dari daftar (file tidak dihapus)").clicked() { rm = Some(i); }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let last = f.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(f);
                        let short = if last.ends_with(':') { format!("Drive {last}") } else { last.to_string() };
                        ui.add(egui::Label::new(short).truncate()).on_hover_text(f);
                    });
                });
            });
        }
        if let Some(i) = rm { self.cfg.folders.remove(i); self.changed(); }
        if self.cfg.folders.is_empty() { ui.label(RichText::new("Belum ada folder").color(MUTED)); }
        ui.menu_button("+ Tambah folder", |ui| {
            if ui.button("Seluruh laptop").clicked() { self.add_drives(); ui.close_menu(); }
            ui.separator();
            for (id, k) in [("Unduhan", "Downloads"), ("Dokumen", "Documents"), ("Desktop", "Desktop"), ("Gambar", "Pictures"), ("Video", "Videos")] {
                if ui.button(id).clicked() {
                    if let Some(p) = platform::known(k) { self.add_folder(p); }
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("Pilih folder lain...").clicked() {
                ui.close_menu();
                if let Some(p) = rfd::FileDialog::new().pick_folder() { self.add_folder(p); }
            }
        });
        ui.add_space(2.0);
        let w = ui.available_width();
        let ready = idle && !self.cfg.folders.is_empty();
        if ui.add_enabled_ui(ready, |ui| ui.add_sized([w, 38.0], primary("Pindai", ACCENT))).inner.clicked() {
            self.start_scan(ctx);
        }
        ui.add_space(10.0);
        ui.label(bold("Kategori"));
        let mut pick = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().show(ui, |ui| {
            let row = |ui: &mut Ui, name: &str, col: Color32, s: (usize, u64), on: bool| {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::click());
                let p = ui.painter();
                if on || resp.hovered() { p.rect_filled(r, 12.0, if on { PICK } else { BG }); }
                badge(ui, egui::Rect::from_center_size(r.left_center() + egui::vec2(24.0, 0.0), egui::vec2(30.0, 30.0)), name, col);
                p.text(r.left_center() + egui::vec2(50.0, -8.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(14.5), INK);
                p.text(r.left_center() + egui::vec2(50.0, 9.0), egui::Align2::LEFT_CENTER, format!("{} file, {}", s.0, human(s.1)), egui::FontId::proportional(12.5), MUTED);
                resp.clicked()
            };
            if row(ui, "Semua", INK, self.all, self.cat.is_none()) { pick = Some(None); }
            for c in self.cfg.categories.iter().map(|c| c.name.as_str()).chain([NO_CATEGORY]) {
                let s = self.sums.get(c).copied().unwrap_or_default();
                if s.0 > 0 && row(ui, c, self.color(c), s, self.cat.as_deref() == Some(c)) { pick = Some(Some(c.to_string())); }
            }
        });
        if let Some(p) = pick { self.cat = p; self.tab = Tab::Files; self.stale = true; }
    }

    /// Total isi dan pembagiannya per kategori; bagian batang bisa diklik.
    fn summary(&mut self, ui: &mut Ui) {
        let (all, free) = (self.all.1, self.free);
        if all == 0 { return; }
        let mut v: Vec<(String, u64)> = self.sums.iter().map(|(k, s)| (k.clone(), s.1)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        card().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(bold(human(all)).size(27.0));
            ui.label(RichText::new(format!("di {} file, {} di antaranya tidak terkunci", self.files.len(), human(free))).color(MUTED));
        });
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), egui::Sense::hover());
        let gap = 2.0;
        let w = r.width() - gap * (v.len() as f32 - 1.0);
        // Kategori kecil tetap diberi lebar minimum supaya terlihat.
        let raw: Vec<f32> = v.iter().map(|x| (x.1 as f32 / all as f32 * w).max(8.0)).collect();
        let k = w / raw.iter().sum::<f32>();
        let mut x = r.left();
        for ((name, s), rw) in v.iter().zip(raw) {
            let seg = egui::Rect::from_min_size(egui::pos2(x, r.top()), egui::vec2(rw * k, r.height()));
            x += rw * k + gap;
            let resp = ui.interact(seg, ui.id().with(("seg", name)), egui::Sense::click())
                .on_hover_text(format!("{name}: {}", human(*s)));
            let dim = self.cat.as_ref().is_some_and(|c| c != name);
            let c = self.color(name);
            ui.painter().rect_filled(seg, 4.0, if dim { tint(c, 0.3) } else if resp.hovered() { tint(c, 0.85) } else { c });
            if resp.clicked() {
                self.cat = if self.cat.as_ref() == Some(name) { None } else { Some(name.clone()) };
                self.stale = true;
            }
        }
        });
        ui.add_space(4.0);
    }

    fn files_tab(&mut self, ui: &mut Ui) {
        self.summary(ui);
        ui.horizontal_wrapped(|ui| {
            let mut ch = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(RichText::new("Cari nama atau folder").color(MUTED)).background_color(Color32::WHITE).desired_width(210.0).margin(egui::vec2(8.0, 6.0))).changed();
            egui::ComboBox::from_id_salt("show").width(120.0).selected_text(match self.show {
                Show::All => "Semua status", Show::Free => "Bisa dihapus", Show::Locked => "Terkunci", Show::Selected => "Terpilih",
            }).show_ui(ui, |ui| {
                for (s, t) in [(Show::All, "Semua status"), (Show::Free, "Bisa dihapus"), (Show::Locked, "Terkunci"), (Show::Selected, "Terpilih")] {
                    ch |= ui.selectable_value(&mut self.show, s, t).changed();
                }
            });
            ui.label("Minimal");
            ch |= ui.add(egui::DragValue::new(&mut self.min_mb).range(0.0..=100000.0).speed(1.0).max_decimals(0).suffix(" MB")).on_hover_text("Klik untuk mengetik, atau geser").changed();
            ui.label("Tidak diubah selama");
            ch |= ui.add(egui::DragValue::new(&mut self.min_age).range(0..=5000).speed(1.0).suffix(" hari")).on_hover_text("Klik untuk mengetik, atau geser").changed();
            self.stale |= ch;
        });
        ui.horizontal(|ui| {
            let mut mode = self.cfg.view.min(1);
            let mut save = segmented(ui, &mut mode, &[(0, "Detail"), (1, "Thumbnail")], 100.0);
            if save { self.cfg.view = if mode == 0 { 0 } else { 2 }; }
            if self.cfg.view > 0 { save |= segmented(ui, &mut self.cfg.view, &[(1, "Kecil"), (2, "Sedang"), (3, "Besar")], 74.0); }
            let cur = SORTS.iter().find(|x| (x.0, x.1) == self.sort).map_or("Urutan kolom", |x| x.2);
            egui::ComboBox::from_id_salt("sort").width(185.0).selected_text(cur).show_ui(ui, |ui| {
                for (k, (a, b, t)) in SORTS.iter().enumerate() {
                    if ui.selectable_label(self.sort == (*a, *b), *t).clicked() {
                        self.sort = (*a, *b);
                        self.cfg.sort = k as u8;
                        self.stale = true;
                        save = true;
                    }
                }
            });
            if self.cfg.view > 0 && !self.view.is_empty() {
                let on = self.view.iter().all(|&i| self.files[i].sel);
                if ui.button(if on { "Batal pilih semua" } else { "Pilih semua" }).clicked() {
                    for &i in &self.view { self.files[i].sel = !on; }
                }
            }
            if save { self.save(); }
        });
        if let Some(t) = self.tip {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Saran: {}", TIPS[t].0)).color(ACCENT));
                if ui.button("Tampilkan semua lagi").clicked() { self.tip = None; self.stale = true; }
            });
        }
        self.refresh();
        if self.files.is_empty() {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                ui.heading(if self.rx.is_some() { "Sedang membaca laptopmu" } else { "Belum ada file untuk ditampilkan" });
                if self.rx.is_some() { ui.label(RichText::new(format!("{} Daftar muncul setelah selesai.", self.busy)).color(MUTED)); return; }
                ui.label(RichText::new("Tekan Pindai di kiri. Memindai tidak mengubah apa pun.").color(MUTED));
            });
            return;
        }
        if self.view.is_empty() {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| ui.label("Tidak ada file yang cocok dengan saringan ini."));
            return;
        }
        if self.cfg.view > 0 { return self.grid(ui); }
        let mut acts = vec![];
        let mut toggles = vec![];
        let mut sort = None;
        let all_on = self.view.iter().all(|&i| self.files[i].sel);
        let mut all = all_on;
        let mut th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        let app = &*self;
        card().inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        TableBuilder::new(ui).striped(false).sense(egui::Sense::click()).cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(30.0)).column(Column::exact(42.0)).column(Column::remainder().at_least(220.0).clip(true))
            .column(Column::initial(95.0).clip(true)).column(Column::initial(80.0)).column(Column::initial(92.0))
            .column(Column::initial(215.0).clip(true)).column(Column::exact(38.0))
            .header(30.0, |mut h| {
                h.col(|ui| { if tick(ui, all).on_hover_text("Pilih semua yang tampil").clicked() { all = !all; } });
                h.col(|_| {});
                for (t, k) in [("Nama", Sort::Name), ("Kategori", Sort::Cat), ("Ukuran", Sort::Size), ("Diubah", Sort::Date), ("Status", Sort::Status)] {
                    h.col(|ui| {
                        let on = app.sort.0 == k;
                        let t = if on { format!("{t} {}", if app.sort.1 { "⏶" } else { "⏷" }) } else { t.to_string() };
                        if ui.add(Button::new(bold(t)).frame(false)).clicked() {
                            sort = Some((k, if on { !app.sort.1 } else { !matches!(k, Sort::Size) }));
                        }
                    });
                }
                h.col(|_| {});
            })
            .body(|b| b.rows(54.0, app.view.len(), |mut r| {
                let i = app.view[r.index()];
                let e = &app.files[i];
                r.set_selected(e.sel);
                r.col(|ui| {
                    let m = ui.max_rect();
                    ui.painter().with_clip_rect(ui.ctx().screen_rect()).line_segment([m.left_bottom() + egui::vec2(76.0, 0.0), egui::pos2(ui.clip_rect().right().max(m.right()), m.bottom())], egui::Stroke::new(1.0_f32, LINE));
                    if tick(ui, e.sel).clicked() { toggles.push(i); }
                });
                r.col(|ui| {
                    let (q, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
                    app.picture(ui, q, e, &mut th);
                });
                r.col(|ui| { ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(&e.name).truncate()).on_hover_text(&e.name);
                    ui.add(egui::Label::new(RichText::new(e.dir()).small().color(MUTED)).truncate()).on_hover_text(e.dir());
                }); });
                r.col(|ui| { pill(ui, &e.cat, app.color(&e.cat)); });
                r.col(|ui| { ui.label(human(e.size)); });
                r.col(|ui| { ui.label(date(e.mtime)); });
                r.col(|ui| app.status(ui, e));
                r.col(|ui| { ui.menu_button("...", |ui| app.row_menu(ui, i, &mut acts)); });
                let resp = r.response();
                if resp.double_clicked() { toggles.push(i); acts.push(Act::Open(e.path.clone())); }
                else if resp.clicked() { toggles.push(i); }
                resp.context_menu(|ui| app.row_menu(ui, i, &mut acts));
            }));
        });
        self.thumbs = th;
        for i in toggles { self.files[i].sel ^= true; self.stale |= self.show == Show::Selected; }
        if all != all_on {
            for &i in &self.view { self.files[i].sel = all; }
            self.stale |= self.show == Show::Selected;
        }
        if let Some(s) = sort { self.sort = s; self.stale = true; }
        for a in acts { self.apply(a); }
    }

    /// Gambar isi file, atau lambang kategorinya kalau tidak ada.
    fn picture(&self, ui: &Ui, r: egui::Rect, e: &Entry, th: &mut Thumbs) {
        match th.get(&e.n, &e.path, e.cloud) {
            Some(t) => {
                let s = t.size_vec2();
                let k = (r.width() / s.x).min(r.height() / s.y);
                egui::Image::new(&t).corner_radius((r.height() * 0.12).min(10.0) as u8)
                    .paint_at(ui, egui::Rect::from_center_size(r.center(), s * k));
            }
            None => {
                let k = r.height().min(r.width()).min(64.0) * 0.86;
                badge(ui, egui::Rect::from_center_size(r.center(), egui::vec2(k, k)), &e.cat, self.color(&e.cat));
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui) {
        let base = [118.0, 172.0, 256.0][(self.cfg.view as usize - 1).min(2)];
        let gap = 10.0;
        let full = ui.available_width() - 12.0;
        let cols = ((full + gap) / (base + gap)).floor().max(1.0) as usize;
        let w = (full - gap * (cols as f32 - 1.0)) / cols as f32;
        let pic = w * 0.74;
        let h = pic + 66.0;
        let (mut tg, mut acts) = (vec![], vec![]);
        let mut th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        let app = &*self;
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, app.view.len().div_ceil(cols), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| for &i in app.view.iter().skip(row * cols).take(cols) {
                    let e = &app.files[i];
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
                    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                    p.rect_filled(r, 14.0, if e.sel { PICK } else { Color32::WHITE });
                    if resp.hovered() || e.sel {
                        p.rect_stroke(r, 14.0, egui::Stroke::new(if e.sel { 2.0_f32 } else { 1.0 }, if e.sel { ACCENT } else { Color32::from_rgb(200, 200, 210) }), egui::StrokeKind::Inside);
                    }
                    app.picture(ui, egui::Rect::from_min_size(r.min + egui::vec2(8.0, 8.0), egui::vec2(w - 16.0, pic - 8.0)), e, &mut th);
                    let line = |t: String, size: f32, c: Color32, y: f32| {
                        let mut j = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
                        j.wrap = egui::text::TextWrapping::truncate_at_width(w - 20.0);
                        let g = ui.fonts(|f| f.layout_job(j));
                        p.galley(egui::pos2(r.left() + 10.0, r.top() + pic + y), g, c);
                    };
                    line(e.name.clone(), 13.5, INK, 6.0);
                    line(format!("{}, {}", human(e.size), e.cat), 12.0, MUTED, 25.0);
                    match &e.lock {
                        Some(l) => line(format!("🔒 {}", l.reason()), 12.0, LOCKED, 42.0),
                        None => line(date(e.mtime), 12.0, MUTED, 42.0),
                    }
                    paint_tick(ui, r.min + egui::vec2(20.0, 20.0), e.sel);
                    if resp.double_clicked() { tg.push(i); acts.push(Act::Open(e.path.clone())); } else if resp.clicked() { tg.push(i); }
                    resp.context_menu(|ui| app.row_menu(ui, i, &mut acts));
                    resp.on_hover_ui(|ui| { ui.set_max_width(420.0); ui.label(bold(&e.name)); ui.label(e.dir()); });
                });
            }
        });
        self.thumbs = th;
        for i in tg { self.files[i].sel ^= true; self.stale |= self.show == Show::Selected; }
        for a in acts { self.apply(a); }
    }

    fn health_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let m = self.mon.get_or_insert_with(|| Monitor::start(ctx));
        m.poll();
        let Some(s) = m.now.clone() else {
            ui.vertical_centered(|ui| { ui.add_space(90.0); ui.spinner(); ui.label("Membaca kondisi laptop..."); });
            return;
        };
        let green = Color32::from_rgb(24, 128, 56);
        let level = |v: f32, warn: f32, bad: f32| if v >= bad { DANGER } else if v >= warn { LOCKED } else { green };
        let (cpu_h, ram_h) = (&m.cpu_hist, &m.ram_hist);
        let ram = s.ram_used as f32 / s.ram_total.max(1) as f32 * 100.0;
        let mut by_cpu = self.by_cpu;
        let disks = &self.disks;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let graph = |ui: &mut Ui, h: &[f32], c: Color32| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 8.0, BG);
                let x = |i: usize| r.right() - (h.len() - 1 - i) as f32 * r.width() / 59.0;
                let y = |v: f32| r.bottom() - 3.0 - v.clamp(0.0, 100.0) / 100.0 * (r.height() - 6.0);
                let pts: Vec<_> = h.iter().enumerate().map(|(i, v)| egui::pos2(x(i), y(*v))).collect();
                ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, c)));
            };
            let tile = |ui: &mut Ui, title: &str, big: String, c: Color32, sub: String, h: Option<&[f32]>| {
                card().show(ui, |ui| {
                    ui.set_min_size(egui::vec2(ui.available_width(), 148.0));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).color(MUTED));
                        ui.label(bold(big).size(27.0).color(c));
                        ui.add(egui::Label::new(RichText::new(sub).size(13.0).color(MUTED)).truncate());
                        if let Some(h) = h { graph(ui, h, c); }
                    });
                });
            };
            ui.columns(3, |u| {
                tile(&mut u[0], "CPU", format!("{:.0}%", s.cpu), level(s.cpu, 70.0, 90.0), format!("{}, {} inti logis", s.cpu_name, s.cores), Some(cpu_h));
                tile(&mut u[1], "RAM", format!("{ram:.0}%"), level(ram, 75.0, 90.0), format!("{} dari {}", human(s.ram_used), human(s.ram_total)), Some(ram_h));
                match &s.battery {
                    Some(b) => {
                        let sub = match b.health {
                            Some(h) => format!("Kesehatan {h:.0}%{}", b.cycles.map(|c| format!(", {c} siklus")).unwrap_or_default()),
                            None => "Kesehatan tidak dilaporkan baterai".into(),
                        };
                        let c = if b.health.is_some_and(|h| h < 60.0) || (b.percent < 15.0 && !b.charging) { DANGER } else { green };
                        tile(&mut u[2], if b.charging { "Baterai, terhubung listrik" } else { "Baterai" }, format!("{:.0}%", b.percent), c, sub, None);
                    }
                    None => tile(&mut u[2], "Baterai", "-".into(), MUTED, "Tidak terbaca".into(), None),
                }
            });
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(bold("Penyimpanan"));
                match &s.drives {
                    Some(v) if !v.is_empty() => for d in v {
                        ui.horizontal(|ui| {
                            let (t, c) = match d.ok { Some(true) => ("Sehat", green), Some(false) => ("Bermasalah, segera cadangkan datamu", DANGER), None => ("Status tidak diketahui", MUTED) };
                            pill(ui, t, c);
                            ui.label(format!("{} {}", d.kind, d.name));
                        });
                    },
                    _ => { ui.label(RichText::new("Status SSD belum atau tidak bisa dibaca dari Windows.").color(MUTED)); }
                }
                for (d, free, total) in disks {
                    let used = 100.0 - *free as f32 / (*total).max(1) as f32 * 100.0;
                    ui.label(RichText::new(format!("{d} terisi {used:.0}%, sisa {}", human(*free))).color(level(used, 85.0, 95.0)));
                }
            });
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold("Aplikasi yang paling banyak memakai"));
                    segmented(ui, &mut by_cpu, &[(false, "RAM"), (true, "CPU")], 70.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Buka Task Manager").clicked() { platform::task_manager(); });
                });
                let mut v = s.apps.clone();
                v.sort_by(|a, b| if by_cpu { b.1.total_cmp(&a.1) } else { b.2.cmp(&a.2) });
                egui::Grid::new("apps").num_columns(4).spacing([30.0, 8.0]).show(ui, |ui| {
                    for t in ["Aplikasi", "RAM", "CPU", "Proses"] { ui.label(RichText::new(t).size(13.0).color(MUTED)); }
                    ui.end_row();
                    for a in v.iter().take(10) {
                        ui.label(&a.0); ui.label(human(a.2)); ui.label(format!("{:.1}%", a.1).replace('.', ",")); ui.label(a.3.to_string());
                        ui.end_row();
                    }
                });
            });
            ui.label(RichText::new(format!("Laptop menyala {} jam {} menit sejak terakhir dinyalakan ulang.", s.uptime / 3600, s.uptime / 60 % 60)).size(13.0).color(MUTED));
        });
        self.by_cpu = by_cpu;
    }

    fn tips_tab(&mut self, ui: &mut Ui) {
        ui.label(bold("Saran bersih-bersih").size(18.0));
        ui.label(RichText::new("Kandidat yang sering bisa dibuang. Tidak ada yang dipilih otomatis, dan file terkunci tidak masuk hitungan.").color(MUTED));
        ui.add_space(6.0);
        let mut go = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| for (i, t) in TIPS.iter().enumerate() {
            let (n, size) = self.tips.get(i).copied().unwrap_or_default();
            egui::Frame::new().fill(BG).corner_radius(14).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 70.0), Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(n > 0, primary("Lihat", if n > 0 { ACCENT } else { MUTED })).clicked() { go = Some(i); }
                    ui.label(bold(if n > 0 { human(size) } else { "Bersih".into() }).size(17.0));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(bold(t.0));
                        ui.add(egui::Label::new(RichText::new(t.1).color(MUTED).size(13.0)).wrap());
                        ui.label(RichText::new(format!("{n} file")).size(13.0));
                    });
                });
            });
        });
        if let Some(i) = go {
            self.tip = Some(i);
            (self.cat, self.show, self.min_mb, self.min_age) = (None, Show::All, 0.0, 0);
            self.search.clear();
            self.tab = Tab::Files;
            self.stale = true;
        }
    }

    fn dups_tab(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let idle = self.rx.is_none();
        ui.horizontal(|ui| {
            if ui.add_enabled(idle && !self.files.is_empty(), primary("Cari duplikat", ACCENT)).clicked() { self.start_dups(ctx); }
            let has = self.dups.as_ref().is_some_and(|d| !d.is_empty());
            if ui.add_enabled(idle && has, Button::new("Pilih salinannya, sisakan satu")).on_hover_text("Yang disisakan: file yang terkunci, atau yang paling lama").clicked() {
                let ix: HashMap<String, usize> = self.files.iter().enumerate().map(|(i, e)| (e.n.clone(), i)).collect();
                for g in self.dups.iter().flatten() {
                    let mut v: Vec<usize> = g.iter().filter_map(|n| ix.get(n).copied()).collect();
                    v.sort_by_key(|&i| (self.files[i].lock.is_none(), self.files[i].mtime, self.files[i].n.len()));
                    for (k, &i) in v.iter().enumerate() { self.files[i].sel = k > 0 && self.files[i].lock.is_none(); }
                }
                self.stale = true;
            }
        });
        let Some(d) = &self.dups else {
            ui.label(RichText::new(if self.files.is_empty() { "Pindai folder dulu di tab File." } else { "Mencari file yang isinya sama persis, walaupun namanya beda." }).color(MUTED));
            return;
        };
        if d.is_empty() { ui.label("Tidak ada file yang isinya sama."); return; }
        let rows = &self.dup_rows;
        let mut tg = vec![];
        let mut acts = vec![];
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 32.0, rows.len(), |ui, range| {
            for r in &rows[range] {
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 32.0), Layout::left_to_right(Align::Center), |ui| match r {
                    Err((n, s)) => { ui.label(bold(format!("{n} file sama, masing-masing {}", human(*s)))); }
                    Ok(i) => {
                        let e = &self.files[*i];
                        if tick(ui, e.sel).clicked() { tg.push(*i); }
                        let w = (ui.available_width() - 290.0).max(150.0);
                        let l = ui.allocate_ui_with_layout(egui::vec2(w, 24.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(w);
                            ui.add(egui::Label::new(e.path.to_string_lossy()).truncate().sense(egui::Sense::click()))
                        }).inner;
                        if l.double_clicked() { acts.push(Act::Open(e.path.clone())); }
                        l.context_menu(|ui| self.row_menu(ui, *i, &mut acts));
                        ui.label(date(e.mtime));
                        self.status(ui, e);
                    }
                });
            }
        });
        for i in tg { self.files[i].sel ^= true; self.stale = true; }
        for a in acts { self.apply(a); }
    }

    fn cats_tab(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Kata di nama file diperiksa lebih dulu, baru jenis filenya. Kalau cocok dengan lebih dari satu, yang paling atas menang.").color(MUTED));
        let (mut rm, mut up, mut dirty) = (None, None, false);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Grid::new("cats").num_columns(5).spacing([10.0, 9.0]).show(ui, |ui| {
                for t in ["", "Nama", "Jenis file (ekstensi)", "Kata di nama file, pisahkan koma", ""] { ui.label(bold(t)); }
                ui.end_row();
                for i in 0..self.cat_edit.len() {
                    dirty |= ui.color_edit_button_srgb(&mut self.cfg.categories[i].color).changed();
                    let e = &mut self.cat_edit[i];
                    let m = egui::vec2(8.0, 5.0);
                    let r1 = ui.add_sized([120.0, 30.0], egui::TextEdit::singleline(&mut e.0).margin(m));
                    let r2 = ui.add_sized([270.0, 30.0], egui::TextEdit::singleline(&mut e.1).margin(m).hint_text(RichText::new("contoh: pdf docx").color(MUTED)));
                    let r3 = ui.add_sized([190.0, 30.0], egui::TextEdit::singleline(&mut e.2).margin(m).hint_text(RichText::new("contoh: tugas, laporan").color(MUTED)));
                    if r1.lost_focus() || r2.lost_focus() || r3.lost_focus() {
                        let name = e.0.trim().to_string();
                        let taken = name.is_empty() || name == NO_CATEGORY || self.cfg.categories.iter().enumerate().any(|(k, c)| k != i && c.name == name);
                        if taken {
                            e.0 = self.cfg.categories[i].name.clone();
                        } else {
                            let old = std::mem::replace(&mut self.cfg.categories[i].name, name.clone());
                            if self.cat.as_ref() == Some(&old) { self.cat = Some(name.clone()); }
                            for v in self.cfg.overrides.values_mut().filter(|v| **v == old) { *v = name.clone(); }
                        }
                        self.cfg.categories[i].exts = parse_exts(&e.1);
                        self.cfg.categories[i].words = parse_words(&e.2);
                        dirty = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(i > 0, Button::new("Naik")).clicked() { up = Some(i); }
                        if ui.button("Buang").on_hover_text("Membuang kategorinya saja, file tetap ada").clicked() { rm = Some(i); }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            if ui.button("+ Kategori baru").clicked() {
                let mut k = 1;
                let name = loop {
                    let n = format!("Kategori {k}");
                    if !self.cfg.categories.iter().any(|c| c.name == n) { break n; }
                    k += 1;
                };
                // Di atas, supaya kategori buatan sendiri menang dari bawaan.
                self.cfg.categories.insert(0, Category { name, color: [22, 110, 92], exts: vec![], words: vec![] });
                self.reset_cat_edit();
                dirty = true;
            }
        });
        if let Some(i) = up { self.cfg.categories.swap(i, i - 1); self.reset_cat_edit(); dirty = true; }
        if let Some(i) = rm {
            let c = self.cfg.categories.remove(i);
            self.cfg.overrides.retain(|_, v| *v != c.name);
            if self.cat.as_ref() == Some(&c.name) { self.cat = None; }
            self.reset_cat_edit();
            dirty = true;
        }
        if dirty { self.changed(); }
    }

    fn rules_tab(&mut self, ui: &mut Ui) {
        fn chips(ui: &mut Ui, v: &mut Vec<String>, pre: &str) -> bool {
            let mut rm = None;
            ui.horizontal_wrapped(|ui| for (i, w) in v.iter().enumerate() {
                if ui.button(format!("{pre}{w}  ×")).on_hover_text("Klik untuk melepas").clicked() { rm = Some(i); }
            });
            rm.map(|i| v.remove(i)).is_some()
        }
        let mut dirty = false;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.label(bold("Selalu terkunci").size(16.0));
            ui.label("Folder Windows, Program Files, AppData, folder pengaturan yang diawali titik, file langsung di akar drive, file sistem, dan komponen program (.dll, .sys). Bagian ini tidak bisa dimatikan.");
            ui.label("Semua yang dihapus masuk Recycle Bin. Kalau suatu file tidak bisa masuk Recycle Bin, file itu tidak dihapus.");
            ui.add_space(10.0);

            ui.label(bold("File dan folder yang kamu pakai").size(16.0));
            let mut rm = None;
            for (dir, n) in self.cfg.in_use_folders.iter().map(|x| (true, x)).chain(self.cfg.in_use_files.iter().map(|x| (false, x))) {
                ui.horizontal(|ui| {
                    if ui.button("Lepas").clicked() { rm = Some((dir, n.clone())); }
                    ui.label(format!("{} {n}", if dir { "Folder" } else { "File" }));
                });
            }
            if self.cfg.in_use_files.is_empty() && self.cfg.in_use_folders.is_empty() {
                ui.label(RichText::new("Belum ada. Klik kanan file di tab File, atau tambah folder di sini.").color(MUTED));
            }
            if let Some((d, n)) = rm {
                if d { self.cfg.in_use_folders.remove(&n) } else { self.cfg.in_use_files.remove(&n) };
                dirty = true;
            }
            if ui.button("+ Kunci folder...").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() { self.cfg.in_use_folders.insert(norm_path(&p)); dirty = true; }
            }
            ui.add_space(10.0);

            ui.label(bold("Kunci kalau nama file mengandung").size(16.0));
            dirty |= chips(ui, &mut self.cfg.keep_words, "");
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_word).hint_text(RichText::new("contoh: kontrak").color(MUTED)).desired_width(180.0).margin(egui::vec2(8.0, 5.0)));
                if ui.button("Tambah kata").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    for w in parse_words(&std::mem::take(&mut self.new_word)) { if !self.cfg.keep_words.contains(&w) { self.cfg.keep_words.push(w); dirty = true; } }
                }
            });
            ui.add_space(10.0);

            ui.label(bold("Kunci jenis file").size(16.0));
            dirty |= chips(ui, &mut self.cfg.keep_exts, ".");
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_ext).hint_text(RichText::new("contoh: psd").color(MUTED)).desired_width(180.0).margin(egui::vec2(8.0, 5.0)));
                if ui.button("Tambah jenis").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    for w in parse_exts(&std::mem::take(&mut self.new_ext)) { if !self.cfg.keep_exts.contains(&w) { self.cfg.keep_exts.push(w); dirty = true; } }
                }
            });
            ui.add_space(10.0);

            ui.label(bold("Kunci otomatis").size(16.0));
            dirty |= toggle(ui, &mut self.cfg.lock_projects, "File di dalam proyek kode (ada .git, package.json, composer.json, pubspec.yaml, dan sejenisnya)");
            dirty |= toggle(ui, &mut self.cfg.lock_apps, "File milik aplikasi terpasang, dan isi drive sistem di luar folder akunmu");
            ui.horizontal(|ui| {
                ui.label("Kunci file yang diubah dalam");
                dirty |= ui.add(egui::DragValue::new(&mut self.cfg.lock_recent_days).range(0..=365).suffix(" hari")).changed();
                ui.label("terakhir (0 = tidak dipakai)");
            });
            if self.installed {
                ui.add_space(16.0);
                if ui.button("Copot Rapiin").on_hover_text("Menghapus pintasan dan membuka lokasi programnya. Tutup Rapiin, lalu hapus Rapiin.exe di sana.").clicked() { platform::uninstall(); }
            }
        });
        if dirty { self.changed(); }
    }

    fn history_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Buka Recycle Bin").clicked() { platform::open_recycle_bin(); }
            ui.label(RichText::new("Untuk mengembalikan file: klik kanan di Recycle Bin, lalu pilih Restore.").color(MUTED));
        });
        if self.history.is_empty() { ui.label("Belum ada yang dihapus."); return; }
        egui::ScrollArea::both().auto_shrink(false).show_rows(ui, 22.0, self.history.len(), |ui, r| {
            for l in &self.history[r] { ui.add(egui::Label::new(l).extend()); }
        });
    }

    fn bottom(&mut self, ui: &mut Ui) {
        let sel: Vec<usize> = (0..self.files.len()).filter(|&i| self.files[i].sel).collect();
        let free: Vec<usize> = sel.iter().copied().filter(|&i| self.files[i].lock.is_none()).collect();
        let size: u64 = free.iter().map(|&i| self.files[i].size).sum();
        let mut acts = vec![];
        ui.horizontal(|ui| {
            if self.rx.is_some() {
                ui.spinner();
                ui.label(&self.busy);
                if ui.button("Hentikan").clicked() { self.cancel.store(true, Ordering::Relaxed); }
                return;
            }
            if sel.is_empty() {
                if let Some((s, bad)) = &self.note { ui.label(RichText::new(s).color(if *bad { DANGER } else { MUTED })); }
                else { ui.label(RichText::new("Centang file untuk memilih. Klik kanan untuk pilihan lain.").color(MUTED)); }
                return;
            }
            let lock = sel.len() - free.len();
            ui.label(bold(format!("{} file dipilih", sel.len())));
            if lock > 0 { ui.label(RichText::new(format!("{lock} terkunci, tidak ikut dihapus")).color(LOCKED)); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!free.is_empty(), primary(format!("Hapus {} file ({})...", free.len(), human(size)), DANGER)).clicked() {
                    self.confirm = Some(free.iter().map(|&i| { let e = &self.files[i]; Job { path: e.path.clone(), size: e.size, mtime: e.mtime } }).collect());
                }
                if ui.button("Tandai Dipakai").clicked() { acts.push(Act::Use(sel.clone(), true)); }
                ui.menu_button("Ubah kategori", |ui| self.cat_menu(ui, &sel, &mut acts));
                if ui.button("Batal pilih").clicked() { for e in &mut self.files { e.sel = false; } self.stale = true; }
            });
        });
        for a in acts { self.apply(a); }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(jobs) = &self.confirm {
            let total: u64 = jobs.iter().map(|j| j.size).sum();
            let od = jobs.iter().filter(|j| norm_path(&j.path).split('/').any(|p| p.starts_with("onedrive"))).count();
            let picked: std::collections::HashSet<String> = jobs.iter().map(|j| norm_path(&j.path)).collect();
            let wiped = self.dups.iter().flatten().filter(|g| g.iter().all(|n| picked.contains(n))).count();
            let (mut go, mut no) = (false, false);
            egui::Modal::new("confirm".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                ui.set_width(620.0);
                ui.heading(format!("Pindahkan {} file ke Recycle Bin?", jobs.len()));
                ui.label(format!("Total {}. Ruang disk baru lega setelah Recycle Bin dikosongkan.", human(total)));
                if od > 0 { ui.label(RichText::new(format!("{od} file ada di OneDrive, jadi ikut terhapus di perangkatmu yang lain.")).color(DANGER)); }
                if wiped > 0 { ui.label(RichText::new(format!("{wiped} kelompok duplikat terpilih semua, tidak ada salinan yang tersisa.")).color(DANGER)); }
                ui.separator();
                egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show_rows(ui, 24.0, jobs.len(), |ui, r| {
                    for j in &jobs[r] { ui.horizontal(|ui| {
                        ui.add_sized([80.0, 20.0], egui::Label::new(human(j.size)));
                        ui.add(egui::Label::new(j.path.to_string_lossy()).truncate()).on_hover_text(j.path.to_string_lossy());
                    }); }
                });
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Pindahkan ke Recycle Bin", DANGER)).clicked();
                    no = ui.button("Batal").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if go { let j = self.confirm.take().unwrap(); self.start_delete(ctx, j); } else if no { self.confirm = None; }
        }
        if let Some(r) = &self.report {
            let ok: Vec<_> = r.iter().filter(|x| x.2.is_ok()).collect();
            let bad: Vec<_> = r.iter().filter_map(|x| x.2.as_ref().err().map(|e| (&x.0, e))).collect();
            let mut close = false;
            egui::Modal::new("report".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                ui.set_width(560.0);
                ui.heading(format!("{} file masuk Recycle Bin", ok.len()));
                ui.label(human(ok.iter().map(|x| x.1).sum()));
                if !bad.is_empty() {
                    ui.label(RichText::new(format!("{} file dilewati dan masih ada di tempatnya:", bad.len())).color(LOCKED));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| for (p, e) in bad.iter().take(300) {
                        ui.add(egui::Label::new(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())).wrap());
                    });
                }
                ui.horizontal(|ui| {
                    close = ui.add(primary("Oke", ACCENT)).clicked();
                    if ui.button("Buka Recycle Bin").clicked() { platform::open_recycle_bin(); }
                });
            });
            if close { self.report = None; }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        // Pemantau hanya hidup selama tabnya dibuka.
        if self.tab != Tab::Health { self.mon = None; }
        if std::mem::take(&mut self.first) {
            if self.cfg.folders.is_empty() { self.add_drives(); }
            self.start_scan(ctx);
        }
        self.refresh();
        // Jangan tutup di tengah penghapusan, supaya riwayatnya tetap tercatat.
        if self.deleting && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.cancel.store(true, Ordering::Relaxed);
        }
        let frame = egui::Frame::new().fill(BG);
        self.thumbs.begin(ctx);
        egui::SidePanel::left("side").exact_width(240.0).resizable(false).show_separator_line(false)
            .frame(frame.fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(14, 4)))
            .show(ctx, |ui| self.sidebar(ui, ctx));
        egui::TopBottomPanel::top("tabs").show_separator_line(false).frame(frame.inner_margin(egui::Margin::symmetric(16, 10))).show(ctx, |ui| {
            if !self.installed && !self.hide_install {
                egui::Frame::new().fill(tint(ACCENT, 0.1)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| ui.horizontal(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(if self.older { "Versi yang terpasang bisa diperbarui dengan yang ini." } else { "Rapiin belum terpasang di laptop ini." });
                    if ui.add(primary(if self.older { "Perbarui" } else { "Pasang" }, ACCENT)).on_hover_text("Menyalin Rapiin ke folder aplikasi akunmu dan membuat pintasan di Desktop dan Start Menu").clicked() {
                        match platform::install() {
                            Ok(p) => {
                                self.note = Some(("Terpasang. Buka Rapiin dari Desktop atau Start Menu.".into(), false));
                                self.hide_install = true;
                                if std::process::Command::new(p).spawn().is_ok() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                            }
                            Err(e) => self.note = Some((e, true)),
                        }
                    }
                    if ui.button("Nanti saja").clicked() { self.hide_install = true; }
                }));
                ui.add_space(4.0);
            }
            if !self.cfg_ok {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Pengaturan lama tidak terbaca, jadi tanda Dipakai buatanmu hilang. Atur ulang sebelum menghapus file.").color(DANGER));
                    if ui.button("Mengerti").clicked() { self.cfg_ok = true; }
                });
            }
            segmented(ui, &mut self.tab, &[(Tab::Files, "File"), (Tab::Tips, "Saran"), (Tab::Health, "Laptop"), (Tab::Dups, "Duplikat"), (Tab::Cats, "Kategori"), (Tab::Rules, "Aturan"), (Tab::History, "Riwayat")], 88.0);
        });
        egui::TopBottomPanel::bottom("bottom").show_separator_line(false).frame(frame.fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(16, 10))).show(ctx, |ui| self.bottom(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(16, 12))).show(ctx, |ui| {
            // Selama menghapus, daftar dan aturan dibekukan.
            if self.deleting { ui.disable(); }
            match self.tab {
                Tab::Files => self.files_tab(ui),
                Tab::Health => self.health_tab(ui),
                t => { card().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    match t {
                        Tab::Tips => self.tips_tab(ui),
                        Tab::Dups => self.dups_tab(ui, ctx),
                        Tab::Cats => self.cats_tab(ui),
                        Tab::Rules => self.rules_tab(ui),
                        _ => self.history_tab(ui),
                    }
                }); }
            }
        });
        self.thumbs.end();
        self.dialogs(ctx);
    }
}

