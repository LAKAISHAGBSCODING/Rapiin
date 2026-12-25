#[path = "ui/more.rs"]
mod more;
#[path = "ui/ops.rs"]
mod ops;
#[path = "ui/side.rs"]
mod side;
#[path = "ui/viewer.rs"]
mod viewer;
#[path = "ui/clean.rs"]
mod clean;
#[path = "ui/tabs.rs"]
mod tabs;
#[path = "ui/picker.rs"]
mod picker;
#[path = "ui/transfer.rs"]
mod transfer;
#[path = "ui/label.rs"]
mod label;
#[path = "ui/map.rs"]
mod map;
#[path = "ui/tidy.rs"]
mod tidy;
#[path = "ui/twin.rs"]
mod twin;
mod dua;
#[path = "ui/cari.rs"]
mod cari;
#[path = "ui/hp.rs"]
mod hp;
#[path = "ui/kosong.rs"]
mod kosong;
#[path = "ui/gulir.rs"]
mod gulir;
#[path = "ui/seni.rs"]
mod seni;
pub use more::low_drives;

use crate::{folders, health::Monitor, junk, platform, rules::*, scan::*, thumbs::Thumbs, trash};
use egui_phosphor::{fill as fi, regular as ic};
use eframe::egui::{self, Align, Button, Color32, Layout, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::SystemTime;

static DARK: AtomicBool = AtomicBool::new(false);

/// Warna yang ikut tema: (terang, gelap).
fn duo(l: [u8; 3], d: [u8; 3]) -> Color32 {
    let c = if DARK.load(Ordering::Relaxed) { d } else { l };
    Color32::from_rgb(c[0], c[1], c[2])
}
fn ink() -> Color32 { duo([28, 28, 30], [242, 242, 247]) }
fn muted() -> Color32 { duo([109, 109, 116], [161, 161, 170]) }
/// Biru untuk teks dan ikon.
fn accent() -> Color32 { duo([0, 113, 240], [64, 156, 255]) }
/// Biru untuk latar tombol berteks putih.
fn solid() -> Color32 { duo([0, 113, 240], [10, 110, 230]) }
fn danger() -> Color32 { duo([228, 45, 36], [226, 62, 52]) }
fn locked() -> Color32 { duo([176, 94, 0], [255, 179, 64]) }
fn bg() -> Color32 { duo([242, 242, 247], [22, 22, 24]) }
fn card_bg() -> Color32 { duo([255, 255, 255], [38, 38, 41]) }
fn side() -> Color32 { duo([249, 249, 251], [30, 30, 33]) }
fn fill() -> Color32 { duo([233, 233, 239], [58, 58, 62]) }
fn hover() -> Color32 { duo([221, 221, 229], [72, 72, 77]) }
fn line() -> Color32 { duo([229, 229, 234], [56, 56, 60]) }
fn pick() -> Color32 { duo([221, 236, 255], [24, 54, 94]) }


enum Msg {
    Progress(String),
    Scanned(Vec<Entry>, ScanStats),
    Dups(Vec<Vec<String>>),
    Similar(Vec<Vec<String>>),
    Shifted(transfer::Shift),
    Swept(Vec<(PathBuf, u64, Result<(), String>)>),
    Deleted(Vec<(PathBuf, u64, Result<(), String>)>),
    Undone(Vec<(Entry, Result<PathBuf, String>)>),
    /// Pesan, folder hasil, dan file barunya
    Fresh(String, Option<PathBuf>, Vec<Entry>),
}

#[derive(PartialEq, Clone, Copy)]
enum Tab { Files, Tips, Bin, Projects, Apps, Health, Dups, Cats, Rules, History, Map, Phone, Home }
#[derive(PartialEq, Clone, Copy)]
enum Sort { Name, Cat, Size, Date, Status }
#[derive(PartialEq, Clone, Copy)]
enum Show { All, Free, Locked, Selected }

enum Act {
    /// Dengan aplikasi bawaan Windows
    External(PathBuf),
    Use(Vec<usize>, bool),
    UseFolder(String, bool),
    Cat(Vec<usize>, Option<String>),
    Open(PathBuf),
    Reveal(PathBuf),
    Preview(usize),
    Rename(usize),
    /// Pindahkan (2) atau salin (3) ke folder yang dipilih
    Take(Vec<PathBuf>, u8),
    /// Ctrl+C (false) atau Ctrl+X (true)
    Clip(Vec<PathBuf>, bool),
    Paste(PathBuf),
    /// Barang yang diseret dilepas di folder ini
    Land(PathBuf),
    NewFolder(PathBuf),
    RenameDir(PathBuf),
    DropDir(PathBuf),
    Zip(Vec<PathBuf>),
    Tag(Vec<usize>, String, bool),
    NewLabel,
    Drop(usize),
    Unpack(PathBuf),
}

/// Satu folder di mode Folder; `files` mengikuti urutan yang sedang dipakai.
struct Album {
    path: Arc<std::path::Path>,
    files: Vec<usize>,
    /// jumlah subfolder berisi file yang cocok
    subs: usize,
    size: u64,
    newest: Option<SystemTime>,
}

/// Yang terjadi selama kartu digambar; dijalankan setelah semuanya selesai.
struct Cards {
    th: Thumbs,
    picking: bool,
    tg: Vec<usize>,
    acts: Vec<Act>,
    hov: Option<usize>,
    enter: Option<Arc<std::path::Path>>,
    pick: Option<(usize, bool)>,
    open: Option<PathBuf>,
    fresh: Option<PathBuf>,
    clean: Option<usize>,
    twin: Option<usize>,
}

impl Album {
    fn name(&self) -> String {
        self.path.file_name().map_or_else(|| self.path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
    }
    fn parent(&self) -> String {
        self.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

pub struct App {
    more: more::More,
    albums: Vec<Album>,
    /// Folder yang sedang dibuka di mode Folder
    inside: Vec<Arc<std::path::Path>>,
    /// Baru saja masuk folder: lewati tingkat yang isinya cuma satu folder
    entered: bool,
    /// File yang langsung ada di folder yang sedang dibuka
    loose: Vec<usize>,
    scope: (Option<String>, Option<usize>),
    cfg: Config,
    cfg_ok: bool,
    sys: SysPaths,
    files: Vec<Entry>,
    view: Vec<usize>,
    /// Semua file dalam urutan yang dipilih. Disusun sekali, jadi mencari dan menyaring tidak perlu mengurutkan lagi.
    order: Vec<u32>,
    ordered: (Sort, bool),
    data: bool,
    sums: HashMap<String, (usize, u64)>,
    all: (usize, u64),
    free: u64,
    shown: u64,
    /// halaman yang sedang tampil dan kapan mulai ditampilkan
    /// Tab file yang tampil dan sudah berapa detik meluncur masuk
    page: (u64, f32),
    /// Urutan tab itu, untuk menentukan arah luncurnya
    place: usize,
    /// Arah (1 = dari kanan) dan jarak yang tersisa
    way: f32,
    /// Ada foto atau video di daftar yang tampil
    media: bool,
    slide: f32,
    theme: (u8, Option<egui::Theme>),
    dup_rows: Vec<Result<usize, (usize, u64)>>,
    first: bool,
    stale: bool,
    tab: Tab,
    sort: (Sort, bool),
    show: Show,
    cat: Option<String>,
    label: Option<String>,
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
    trash: Option<Vec<trash::Item>>,
    trash_rx: Option<Receiver<(Vec<trash::Item>, Option<(String, bool)>)>>,
    trash_ask: bool,
    /// ukuran tiap kelompok sampah, dan mana yang dicentang
    junk: Vec<junk::Sum>,
    junk_on: [bool; 4],
    junk_rx: Option<Receiver<(Vec<junk::Sum>, Option<junk::Sum>, Option<(u64, u64)>)>>,
    junk_ask: bool,
    bin: Option<(u64, u64)>,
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

/// 300003 -> 300.003
fn num(n: usize) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { o.push('.'); }
        o.push(c);
    }
    o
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

/// Sidik file yang pernah dibaca, supaya pengecekan berikutnya cepat. Hanya di laptop ini.
fn dup_memo() -> Option<PathBuf> {
    Some(platform::known("Local")?.join("Rapiin").join("sidik.bin"))
}

fn load_cfg() -> (Config, bool) {
    let p = cfg_dir().join("pengaturan.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => match serde_json::from_str::<Config>(&s) {
            Ok(mut c) => {
                // Warna bawaan versi lama diganti ke palet baru; warna pilihan sendiri dibiarkan.
                const OLD: [(&str, [u8; 3]); 8] = [
                    ("Dokumen", [47, 111, 208]), ("Foto", [214, 90, 49]), ("Video", [142, 68, 173]), ("Audio", [22, 138, 120]),
                    ("Desain", [200, 52, 110]), ("Kode", [72, 84, 104]), ("Installer", [180, 120, 10]), ("Arsip", [120, 94, 60]),
                ];
                let new = Config::default().categories;
                for x in &mut c.categories {
                    if OLD.contains(&(x.name.as_str(), x.color)) {
                        if let Some(d) = new.iter().find(|d| d.name == x.name) { x.color = d.color; }
                    }
                }
                // Versi lama mengunci terlalu banyak; sekarang yang bukan file sistem cuma diberi peringatan.
                if c.rules_v < RULES_V {
                    (c.lock_projects, c.lock_apps, c.lock_docs) = (false, false, false);
                    c.rules_v = RULES_V;
                }
                (c, true)
            }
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
                .with_min_inner_size([940.0, 640.0])
                .with_decorations(false)
                .with_icon(icon),
            ..Default::default()
        },
        Box::new(|cc| {
            style(&cc.egui_ctx);
            platform::round_corners(cc);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
}

fn style(ctx: &egui::Context) {
    // Hanya huruf yang dipakai; ikon dan huruf bawaan egui yang tidak terpakai tidak ikut dibawa.
    let mut fonts = egui::FontDefinitions::empty();
    fonts.font_data.insert("emoji".into(), Arc::new(egui::FontData { tweak: egui::FontTweak { scale: 0.81, ..Default::default() }, ..egui::FontData::from_static(include_bytes!("../assets/emoji.ttf")) }));
    for (k, b) in [("ui", &include_bytes!("../assets/medium.ttf")[..]), ("bold", &include_bytes!("../assets/bold.ttf")[..])] {
        fonts.font_data.insert(k.into(), Arc::new(egui::FontData::from_static(b)));
    }
    fonts.font_data.insert("panah".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/panah.ttf"))));
    let base = vec!["emoji".to_string(), "panah".to_string()];
    // Segoe UI sebagai cadangan untuk huruf di luar Latin pada nama file.
    let mut base2 = base.clone();
    if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), Arc::new(egui::FontData::from_owned(b)));
        base2.insert(0, "segoe".into());
    }
    fonts.font_data.insert("ph".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/ikon.ttf"))));
    fonts.font_data.insert("phf".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/ikon-isi.ttf"))));
    base2.insert(0, "ph".into());
    fonts.families.insert(egui::FontFamily::Name("fill".into()), vec!["phf".into()]);
    let with = |f: &str| { let mut v = vec![f.to_string()]; v.extend(base2.clone()); v };
    let (r, b) = (with("ui"), with("bold"));
    // Huruf selebar tetap untuk pratinjau teks, diambil dari Windows.
    let mut mono = r.clone();
    if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\consola.ttf") {
        fonts.font_data.insert("mono".into(), Arc::new(egui::FontData::from_owned(b)));
        mono.insert(0, "mono".into());
    }
    fonts.families.insert(egui::FontFamily::Monospace, mono);
    fonts.families.insert(egui::FontFamily::Proportional, r);
    fonts.families.insert(egui::FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
}

/// 0 = terang, 1 = gelap, 2 = ikut Windows
fn apply_theme(ctx: &egui::Context, mode: u8) {
    let dark = match mode { 1 => true, 2 => ctx.system_theme() == Some(egui::Theme::Dark), _ => false };
    DARK.store(dark, Ordering::Relaxed);
    let t = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(t);
    ctx.style_mut_of(t, |s| {
        use egui::{FontId, TextStyle::*};
        s.text_styles = [
            (Heading, FontId::new(21.0, egui::FontFamily::Name("bold".into()))), (Body, FontId::proportional(14.5)),
            (Button, FontId::proportional(14.5)), (Small, FontId::proportional(12.5)),
            (Monospace, FontId::monospace(13.0)),
        ].into();
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(13.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.animation_time = 0.13;
        s.spacing.icon_width = 19.0;
        s.spacing.icon_width_inner = 11.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        // Kursor berkedip membuat seluruh jendela digambar ulang dua kali sedetik.
        v.text_cursor.blink = false;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = 10.into();
            w.expansion = 0.0;
            w.bg_stroke = egui::Stroke::NONE;
            w.weak_bg_fill = fill();
            w.bg_fill = fill();
        }
        v.widgets.hovered.bg_fill = duo([246, 246, 250], [46, 46, 50]);
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, line());
        v.widgets.hovered.weak_bg_fill = hover();
        v.widgets.active.weak_bg_fill = duo([205, 205, 215], [84, 84, 90]);
        // Tombol mengecil sedikit saat ditekan.
        v.widgets.active.expansion = -1.5;
        v.window_corner_radius = 18.into();
        v.menu_corner_radius = 14.into();
        v.window_stroke = egui::Stroke::new(1.0_f32, line());
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(28) };
        v.window_shadow = v.popup_shadow;
        v.override_text_color = Some(ink());
        v.panel_fill = bg();
        v.window_fill = card_bg();
        v.extreme_bg_color = duo([236, 236, 241], [54, 54, 58]);
        v.selection.bg_fill = pick();
        v.selection.stroke.color = ink();
        s.spacing.menu_margin = egui::Margin::same(8);
        // Garis gulir tipis tanpa jalur, dan tidak membesar saat disentuh.
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 4.0, floating_width: 4.0, handle_min_length: 36.0, bar_inner_margin: 2.0, bar_outer_margin: 2.0,
            dormant_background_opacity: 0.0, active_background_opacity: 0.0, interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.0, active_handle_opacity: 0.28, interact_handle_opacity: 0.5,
            ..egui::style::ScrollStyle::floating()
        };
    });
}

fn primary(t: impl Into<String>, c: Color32) -> Button<'static> {
    Button::new(bold(t).color(Color32::WHITE)).fill(c)
}

fn tint(c: Color32, a: f32) -> Color32 {
    let b = card_bg();
    let f = |x: u8, y: u8| (y as f32 + (x as f32 - y as f32) * a) as u8;
    Color32::from_rgb(f(c.r(), b.r()), f(c.g(), b.g()), f(c.b(), b.b()))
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
    egui::Frame::new().fill(card_bg()).corner_radius(18).inner_margin(egui::Margin::symmetric(18, 14))
}

/// Tab geser: latar abu, pilihan aktif putih dengan bayangan tipis.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)], w: f32) -> bool {
    segmented_h(ui, cur, items, w, 36.0)
}

fn segmented_h<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)], w: f32, h: f32) -> bool {
    let (r, _) = ui.allocate_exact_size(egui::vec2(w * items.len() as f32 + 6.0, h), egui::Sense::hover());
    ui.painter().rect_filled(r, 11.0, fill());
    let id = ui.id().with(items[0].1);
    let at = items.iter().position(|x| x.0 == *cur).unwrap_or(0);
    let x = soft(ui, id.with("geser"), at as f32);
    let knob = egui::Rect::from_min_size(r.min + egui::vec2(3.0 + x * w, 3.0), egui::vec2(w, h - 6.0));
    let sh = egui::Shadow { offset: [0, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(26) };
    ui.painter().add(sh.as_shape(knob, 9.0));
    ui.painter().rect_filled(knob, 9.0, duo([255, 255, 255], [99, 99, 105]));
    let mut ch = false;
    for (i, (v, t)) in items.iter().enumerate() {
        let c = egui::Rect::from_min_size(r.min + egui::vec2(3.0 + i as f32 * w, 3.0), egui::vec2(w, h - 6.0));
        if ui.interact(c, id.with(i), egui::Sense::click()).clicked() && *cur != *v { *cur = *v; ch = true; }
        let f = if i == at { egui::FontFamily::Name("bold".into()) } else { egui::FontFamily::Proportional };
        ui.painter().text(c.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::new(14.0, f), ink());
    }
    ch
}

fn paint_tick(ui: &Ui, c: egui::Pos2, on: bool) {
    let p = ui.painter();
    if on {
        p.circle_filled(c, 11.0, solid());
        let s = egui::Stroke::new(2.0_f32, Color32::WHITE);
        p.line_segment([c + egui::vec2(-4.5, 0.5), c + egui::vec2(-1.2, 3.8)], s);
        p.line_segment([c + egui::vec2(-1.2, 3.8), c + egui::vec2(4.8, -3.6)], s);
    } else {
        p.circle(c, 10.5, card_bg(), egui::Stroke::new(1.5_f32, duo([178, 178, 188], [120, 120, 128])));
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
        let t = soft(ui, resp.id.with("geser"), *on as u8 as f32);
        ui.painter().rect_filled(r, 14.0, if *on { Color32::from_rgb(40, 167, 80) } else { duo([205, 205, 213], [84, 84, 90]) });
        ui.painter().circle_filled(egui::pos2(r.left() + 14.0 + t * 18.0, r.center().y), 12.0, Color32::WHITE);
        ui.add(egui::Label::new(text).wrap());
    });
    before != *on
}

/// Efek ditekan: kartunya bersemu biru tipis, tidak meredup dan tidak bergerak.
fn press(ui: &Ui, resp: &egui::Response) {
    let t = ui.ctx().animate_bool_with_time(resp.id.with("tekan"), resp.is_pointer_button_down_on(), 0.09);
    if t > 0.0 { ui.painter().rect_filled(resp.rect, 14.0, accent().gamma_multiply(0.14 * t)); }
}

/// Nilai yang mendekati tujuannya dengan lembut: cepat di awal, melambat di akhir. Lajunya sama di layar 60 maupun 144 Hz.
fn soft(ui: &Ui, id: egui::Id, to: f32) -> f32 {
    let was = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(to);
    let mut x = was + (to - was) * (1.0 - (-ui.input(|i| i.unstable_dt).min(0.02) * 24.0).exp());
    if (x - to).abs() < 0.004 { x = to; }
    if x != was { ui.data_mut(|d| d.insert_temp(id, x)); } else if was == to { ui.data_mut(|d| { d.get_temp_mut_or(id, to); }); }
    if x != to { ui.ctx().request_repaint(); }
    x
}

fn mark(ui: &Ui) -> egui::layers::ShapeIdx {
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx())
}

/// Huruf dan kotak dipaskan ke piksel. Dimatikan selama bergerak supaya geraknya mengalir, bukan melompat.
fn sharp(ctx: &egui::Context, on: bool) {
    ctx.tessellation_options_mut(|o| (o.round_text_to_pixels, o.round_rects_to_pixels, o.round_line_segments_to_pixels) = (on, on, on));
}

/// Geser ke samping semua yang digambar sejak `from`.
fn slide(ui: &Ui, from: egui::layers::ShapeIdx, x: f32) {
    if x == 0.0 { return; }
    let to = mark(ui);
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).transform_range(from, to, egui::emath::TSTransform::from_translation(egui::vec2(x, 0.0))));
}

/// Kotak warna membulat berisi lambang kategori.
fn badge(ui: &Ui, r: egui::Rect, cat: &str, c: Color32) {
    let known = ["Dokumen", "Foto", "Video", "Audio", "Desain", "Kode", "Installer", "Arsip", "Lainnya"].contains(&cat);
    if known { return seni::tile(ui, r, seni::glyph(cat), c); }
    seni::stamp(ui, r, seni::Art::Tile, c);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, cat.chars().take(1).flat_map(|c| c.to_uppercase()).collect::<String>(), egui::FontId::new(r.height() * 0.58, egui::FontFamily::Name("bold".into())), Color32::WHITE);
}

/// Tombol dropdown putih: ikon, pilihan sekarang, panah.
fn dropdown(ui: &mut Ui, icon: &str, text: &str, on: bool, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        let v = &mut ui.visuals_mut().widgets;
        let (base, hover) = if on { (pick(), tint(accent(), 0.2)) } else { (card_bg(), duo([250, 250, 252], [50, 50, 54])) };
        v.inactive.weak_bg_fill = base;
        v.hovered.weak_bg_fill = hover;
        v.open.weak_bg_fill = hover;
        v.active.weak_bg_fill = fill();
        let c = if on { accent() } else { ink() };
        ui.menu_button(RichText::new(if text.is_empty() { format!("{icon} {}", ic::CARET_DOWN) } else { format!("{icon}  {text}  {}", ic::CARET_DOWN) }).color(c), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(236.0);
            add(ui)
        });
    });
}

fn menu_title(ui: &mut Ui, t: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| { ui.add_space(10.0); ui.label(RichText::new(t).size(12.5).color(muted())); });
}

/// Baris menu dengan centang biru di kanan kalau aktif.
fn menu_item(ui: &mut Ui, icon: &str, t: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let p = ui.painter();
    if resp.hovered() { p.rect_filled(r, 9.0, bg()); }
    let mut x = r.left() + 10.0;
    if !icon.is_empty() {
        p.text(egui::pos2(x, r.center().y), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(17.0), ink());
        x += 28.0;
    }
    p.text(egui::pos2(x, r.center().y), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(14.5), ink());
    if on { p.text(egui::pos2(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, ic::CHECK, egui::FontId::proportional(16.0), accent()); }
    resp.clicked()
}

/// Bagian atas jendela: seret untuk memindah, klik dua kali untuk memenuhi layar.
fn drag_area(ui: &Ui, r: egui::Rect, id: &str) {
    if ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) { return; }
    let resp = ui.interact(r, ui.id().with(id), egui::Sense::click_and_drag());
    if resp.double_clicked() {
        let m = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!m));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Tombol jendela: tutup, kecilkan, penuhi layar. Lambangnya muncul saat kursor mendekat.
fn window_buttons(ui: &mut Ui, wide: &mut bool) {
    use egui::ViewportCommand as V;
    let max = *wide || ui.input(|i| i.viewport().maximized.unwrap_or(false));
    let focus = ui.input(|i| i.viewport().focused.unwrap_or(true));
    let (all, _) = ui.allocate_exact_size(egui::vec2(72.0, 26.0), egui::Sense::hover());
    let near = ui.rect_contains_pointer(all);
    for (i, (c, icon, tip, cmd)) in [
        (Color32::from_rgb(255, 95, 87), ic::X, "Tutup", V::Close),
        (Color32::from_rgb(254, 188, 46), ic::MINUS, "Kecilkan", V::Minimized(true)),
        (Color32::from_rgb(40, 200, 64), if max { ic::ARROWS_IN_SIMPLE } else { ic::ARROWS_OUT_SIMPLE }, if *wide { "Keluar dari layar penuh (F11)" } else if max { "Kembalikan ukuran" } else { "Penuhi layar (F11 untuk layar penuh)" }, V::Maximized(!max)),
    ].into_iter().enumerate() {
        let r = egui::Rect::from_min_size(all.min + egui::vec2(i as f32 * 24.0, 0.0), egui::vec2(24.0, 26.0));
        let resp = ui.interact(r, ui.id().with(tip), egui::Sense::click()).on_hover_text(tip);
        ui.painter().circle_filled(r.center(), 7.5, if focus || near { c } else { duo([209, 209, 214], [84, 84, 90]) });
        if near { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(10.0), Color32::from_black_alpha(170)); }
        if resp.clicked() { if i == 2 && *wide { *wide = false; } else { ui.ctx().send_viewport_cmd(cmd); } }
    }
}

/// Tepi jendela untuk mengubah ukuran, pengganti bingkai bawaan.
fn resize_edges(ctx: &egui::Context) {
    use egui::{viewport::ResizeDirection as D, CursorIcon as C};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) { return; }
    let r = ctx.screen_rect();
    let stroke = egui::Stroke::new(1.0_f32, if DARK.load(Ordering::Relaxed) { Color32::from_white_alpha(30) } else { Color32::from_black_alpha(36) });
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "tepi".into())).rect_stroke(r, 8.0, stroke, egui::StrokeKind::Inside);
    let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let (e, k) = (5.0, 12.0);
    let (w, a, n, s) = (p.x < r.left() + e, p.x > r.right() - e, p.y < r.top() + e, p.y > r.bottom() - e);
    if !(w || a || n || s) || ctx.input(|i| i.pointer.primary_down() && !i.pointer.primary_pressed()) { return; }
    let (w, a, n, s) = (w || p.x < r.left() + k, a || p.x > r.right() - k, n || p.y < r.top() + k, s || p.y > r.bottom() - k);
    let (d, c) = match (n, s, w, a) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNwSe), (true, _, _, true) => (D::NorthEast, C::ResizeNeSw),
        (_, true, true, _) => (D::SouthWest, C::ResizeNeSw), (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
        (true, ..) => (D::North, C::ResizeVertical), (_, true, ..) => (D::South, C::ResizeVertical),
        (_, _, true, _) => (D::West, C::ResizeHorizontal), _ => (D::East, C::ResizeHorizontal),
    };
    ctx.set_cursor_icon(c);
    if ctx.input(|i| i.pointer.primary_pressed()) { ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d)); }
}

fn title(t: Tab) -> &'static str {
    match t {
        Tab::Home => "Beranda", Tab::Files => "File", Tab::Tips => "Saran", Tab::Bin => "Recycle Bin", Tab::Projects => "Proyek kode", Tab::Apps => "Aplikasi", Tab::Health => "Laptop", Tab::Dups => "Duplikat", Tab::Map => "Peta ruang", Tab::Phone => "Isi HP",
        Tab::Cats => "Kategori", Tab::Rules => "Aturan", Tab::History => "Riwayat",
    }
}

const VIEWS: [(&str, &str); 4] = [
    (ic::LIST_BULLETS, "Detail"), (ic::GRID_NINE, "Thumbnail kecil"), (ic::GRID_FOUR, "Thumbnail sedang"), (ic::SQUARE, "Thumbnail besar"),
];

/// Program dan skrip tidak dijalankan dari sini, cukup ditunjukkan lokasinya.
/// Ukuran untuk ikon berisi (fi::...), yang punya font sendiri.
fn full(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("fill".into()))
}

/// Huruf kecil tanpa membuat teks baru untuk tiap file.
fn lower(s: &str, out: &mut String) {
    out.clear();
    if s.is_ascii() { out.push_str(s); out.make_ascii_lowercase(); } else { out.push_str(&s.to_lowercase()); }
}

fn runs_code(n: &str) -> bool {
    matches!(ext_of(n), "exe" | "msi" | "bat" | "cmd" | "ps1" | "vbs" | "js" | "jse" | "wsf" | "scr" | "com" | "hta" | "reg" | "lnk" | "jar" | "msix" | "appx" | "url" | "pif" | "py")
}

/// Saran bersih-bersih: judul, penjelasan, dan syaratnya. Hanya menyaring, tidak pernah memilih atau menghapus sendiri.
type Tip = (&'static str, &'static str, fn(&Entry, &str) -> bool);
const MB: u64 = 1 << 20;
fn older(e: &Entry, d: i64) -> bool { age_days(e.mtime).is_some_and(|x| x >= d) }
fn in_downloads(n: &str) -> bool { n.split('/').any(|p| p == "downloads" || p == "unduhan") }
/// Kumpulan di menu kiri, bukan saran bersih-bersih: tidak tampil di halaman Saran.
pub const SHOTS: usize = 5;

/// Tangkapan layar, dari nama foldernya atau nama filenya.
fn is_shot(n: &str) -> bool {
    let mut p = n.rsplit('/');
    let (name, dir) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
    matches!(ext_of(n), "png" | "jpg" | "jpeg" | "webp" | "heic" | "bmp")
        && (matches!(dir, "screenshots" | "screenshot" | "tangkapan layar" | "cuplikan layar") || ["screenshot", "screen shot", "tangkapan layar", "cuplikan layar"].iter().any(|k| name.starts_with(k)))
}

const TIPS: [Tip; 6] = [
    ("Installer lama", "File pemasang yang sudah lebih dari 30 hari. Biasanya tidak perlu lagi setelah aplikasinya terpasang.",
        |e, n| matches!(ext_of(n), "exe" | "msi" | "msix" | "appx" | "iso") && older(e, 30)),
    ("File besar yang lama tidak diubah", "Di atas 200 MB dan tidak diubah selama 6 bulan.", |e, _| e.size >= 200 * MB && older(e, 180)),
    ("Arsip lama di Unduhan", "ZIP, RAR, dan sejenisnya yang lebih dari 30 hari di folder Unduhan.",
        |e, n| matches!(ext_of(n), "zip" | "rar" | "7z" | "tar" | "gz") && in_downloads(n) && older(e, 30)),
    ("Unduhan yang terlupakan", "Semua isi folder Unduhan yang tidak diubah selama 3 bulan.", |e, n| in_downloads(n) && older(e, 90)),
    ("Unduhan gagal dan file sementara", "Sisa unduhan yang tidak selesai dan file sementara, lebih dari 7 hari.",
        |e, n| matches!(ext_of(n), "tmp" | "crdownload" | "part" | "partial" | "download") && older(e, 7)),
    ("Screenshot", "", |_, n| is_shot(n)),
];

const SORTS: [(Sort, bool, &str); 6] = [
    (Sort::Size, false, "Terbesar"), (Sort::Size, true, "Terkecil"),
    (Sort::Date, false, "Terbaru"), (Sort::Date, true, "Terlama"),
    (Sort::Name, true, "Nama A-Z"), (Sort::Name, false, "Nama Z-A"),
];

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let _ = platform::Com::new();
        let (cfg, cfg_ok) = load_cfg();
        let history = std::fs::read_to_string(cfg_dir().join("riwayat.txt"))
            .map(|s| s.lines().rev().take(2000).map(String::from).collect())
            .unwrap_or_default();
        let mut a = App {
            more: more::More::new(ctx), albums: vec![], inside: vec![], entered: false, loose: vec![], scope: (None, None),
            cfg, cfg_ok, sys: SysPaths::detect(), files: vec![], view: vec![], order: vec![], ordered: (Sort::Size, false), data: true, sums: HashMap::new(), all: (0, 0), free: 0, shown: 0, page: (0, 1.0), place: 0, way: 1.0, media: false, slide: 0.0, theme: (255, None), dup_rows: vec![], first: true, stale: true, tab: Tab::Files,
            sort: (Sort::Size, false), show: Show::All, cat: None, label: None, search: String::new(), min_mb: 0.0, min_age: 0,
            rx: None, cancel: Default::default(), busy: String::new(), deleting: false, note: None, dups: None,
            confirm: None, report: None, history, new_word: String::new(), new_ext: String::new(), cat_edit: vec![],
            installed: platform::installed_here(), hide_install: false, older: platform::older_installed(), thumbs: Thumbs::new(ctx), tip: None, trash: None, trash_rx: None, trash_ask: false, junk: vec![], junk_on: [true; 4], junk_rx: None, junk_ask: false, bin: None, mon: None, by_cpu: false, tips: vec![], disks: vec![],
        };
        if let Some(s) = SORTS.get(a.cfg.sort as usize) { a.sort = (s.0, s.1); }
        a.reset_cat_edit();
        a.tabs_start();
        a
    }

    fn reset_cat_edit(&mut self) {
        self.cat_edit =
            self.cfg.categories.iter().map(|c| (c.name.clone(), c.exts.join(" "), c.words.join(", "))).collect();
    }

    /// Simpan pengaturan lalu hitung ulang kunci dan kategori semua file.
    fn changed(&mut self) {
        self.more.rev += 1;
        classify_all(&mut self.files, &self.cfg, &self.sys);
        self.stale = true;
        self.data = true;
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
        (self.more.scanning, self.more.since) = (self.busy.starts_with("Memindai"), Some(std::time::Instant::now()));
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
        self.more.scan_rev = self.more.rev;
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
            self.files.iter().filter(|e| !e.cloud && !e.in_app && !e.in_project && e.size >= 4096).map(|e| (e.path(), e.n(), e.size, e.mtime)).collect();
        self.spawn(ctx, move |send, cancel| {
            let g = crate::dup::duplicates(&items, dup_memo(), cancel, |sure, a, b| send(Msg::Progress(format!("{} {a} dari {b}", if sure { "Memastikan yang sama..." } else { "Membandingkan isi file..." }))));
            send(Msg::Dups(g));
        });
    }

    fn start_delete(&mut self, ctx: &egui::Context, jobs: Vec<Job>) {
        self.busy = "Memindahkan ke Recycle Bin...".into();
        self.deleting = true;
        self.more.since = Some(std::time::Instant::now());
        self.more.toast = None;
        self.leave_preview(&jobs);
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let _com = platform::Com::new();
            let mut out = vec![];
            let all = jobs.len();
            let mut seen = HashMap::new();
            for (i, j) in jobs.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    out.push((j.path, j.size, Err("Dibatalkan".into())));
                    continue;
                }
                send(Msg::Progress(format!("Memindahkan ke Recycle Bin... {} dari {all}", i + 1)));
                let r = verify_with(&j, &cfg, &sys, &mut seen).and_then(|_| { crate::player::wait_free(&j.path); platform::recycle(&j.path) });
                out.push((j.path, j.size, r));
            }
            send(Msg::Deleted(out));
        });
    }

    fn poll(&mut self) {
        self.more.scanning &= self.rx.is_some();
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
                    let mut v = v;
                    let sel: std::collections::HashSet<PathBuf> = self.files.iter().filter(|e| e.sel).map(|e| e.path()).collect();
                    if !sel.is_empty() { for e in &mut v { e.sel = sel.contains(&e.path()); } }
                    // Pindai yang dihentikan tidak menimpa daftar lengkap yang tersimpan.
                    if stopped && self.files.len() > v.len() { v = std::mem::take(&mut self.files); }
                    self.files = v;
                    (self.dups, self.more.similar, self.more.last) = (None, None, None);
                    // aturan bisa berubah selama pindai berjalan
                    if self.more.scan_rev != self.more.rev { classify_all(&mut self.files, &self.cfg, &self.sys); }
                    if !stopped { self.save_index(); self.more.scanned = true; }
                }
                Msg::Similar(g) => {
                    if !self.cancel.load(Ordering::Relaxed) { self.more.similar = Some(g); }
                }
                Msg::Shifted(s) => self.shifted(s),
                Msg::Swept(r) => self.swept(r),
                Msg::Undone(r) => self.undone(r),
                Msg::Fresh(t, d, v) => self.fresh(t, d, v),
                Msg::Dups(g) => {
                    let at = self.more.twin_for.take();
                    if !self.cancel.load(Ordering::Relaxed) { match at { Some(at) => self.twin_done(at, g), None => self.dups = Some(g) } }
                }
                Msg::Deleted(r) => {
                    let gone: std::collections::HashSet<_> =
                        r.iter().filter(|x| x.2.is_ok()).map(|x| norm_path(&x.0)).collect();
                    let (away, stay) = std::mem::take(&mut self.files).into_iter().partition(|e| gone.contains(&e.n()));
                    self.files = stay;
                    self.more.last = None;
                    self.drop_dups(&gone);
                    self.log(&r);
                    self.read_disks();
                    self.more.report_moved = false;
                    self.finish(r, away);
                    self.trash = None;
                    self.deleting = false;
                    self.save_index();
                }
            }
            self.rx = None;
            self.stale = true;
            self.data = true;
        }
        if dead && self.rx.is_some() {
            self.rx = None;
            self.deleting = false;
            self.more.twin_for = None;
            self.note = Some(("Proses berhenti karena kesalahan. Coba pindai ulang.".into(), true));
        }
    }

    fn drop_dups(&mut self, gone: &std::collections::HashSet<String>) {
        for d in [&mut self.dups, &mut self.more.similar].into_iter().flatten() {
            for g in d.iter_mut() { g.retain(|n| !gone.contains(n)); }
            d.retain(|g| g.len() > 1);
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
        self.history.splice(0..0, lines.into_iter().rev());
        self.history.truncate(2000);
    }

    /// Urutkan semua file sekali untuk pilihan urutan yang sekarang.
    fn arrange(&mut self) {
        if self.order.len() == self.files.len() && self.ordered == self.sort { return; }
        self.ordered = self.sort;
        let f = &self.files;
        let (k, asc) = self.sort;
        let mut o: Vec<u32> = (0..f.len() as u32).collect();
        // Nama huruf kecil dihitung sekali per file, dan hanya kalau dipakai.
        let names: Vec<Box<str>> = if k == Sort::Name { f.iter().map(|e| e.name.to_lowercase().into()).collect() } else { vec![] };
        o.sort_unstable_by(|&x, &y| {
            let (x, y) = (x as usize, y as usize);
            let (a, b) = (&f[x], &f[y]);
            let o = match k {
                Sort::Name => names[x].cmp(&names[y]),
                Sort::Cat => a.cat.cmp(&b.cat),
                Sort::Size => a.size.cmp(&b.size),
                Sort::Date => a.mtime.cmp(&b.mtime),
                Sort::Status => a.lock.is_some().cmp(&b.lock.is_some()),
            };
            (if asc { o } else { o.reverse() }).then_with(|| if Arc::ptr_eq(&a.folder, &b.folder) { std::cmp::Ordering::Equal } else { a.folder.as_os_str().cmp(b.folder.as_os_str()) })
                .then_with(|| a.name.cmp(&b.name)).then(x.cmp(&y))
        });
        self.order = o;
    }

    fn refresh(&mut self) {
        if !self.stale { return; }
        self.stale = false;
        self.twin_check();
        if self.data { self.order.clear(); self.more.side.renew(&self.files); if let Some(p) = self.more.pair.as_mut().and_then(|p| p.pane.as_mut()) { p.stale = true; p.order.clear(); } }
        if std::mem::take(&mut self.data) {
        self.sums.clear();
        (self.all, self.free) = ((0, 0), 0);
        for e in &self.files {
            if !self.sums.contains_key(&*e.cat) { self.sums.insert(e.cat.to_string(), (0, 0)); }
            let s = self.sums.get_mut(&*e.cat).unwrap();
            s.0 += 1; s.1 += e.size; self.all.0 += 1; self.all.1 += e.size;
            if e.lock.is_none() { self.free += e.size; }
        }
        self.tips = vec![(0, 0); TIPS.len()];
        for e in &self.files {
            let (n, free) = (e.n(), e.lock.is_none() && e.warn.is_none());
            for (k, (a, t)) in self.tips.iter_mut().zip(&TIPS).enumerate() {
                if (free || k == SHOTS) && (t.2)(e, &n) { a.0 += 1; a.1 += e.size; }
            }
        }
        self.dup_rows.clear();
        if let Some(d) = if self.more.sim { &self.more.similar } else { &self.dups } {
            let want: std::collections::HashSet<&str> = d.iter().flatten().map(|s| s.as_str()).collect();
            let ix: HashMap<String, usize> = self.files.iter().enumerate().map(|(i, e)| (e.n(), i)).filter(|x| want.contains(x.0.as_str())).collect();
            for g in d {
                let v: Vec<usize> = g.iter().filter_map(|n| ix.get(n.as_str()).copied()).collect();
                if v.len() > 1 { self.dup_rows.push(Err((v.len(), self.files[v[0]].size))); self.dup_rows.extend(v.into_iter().map(Ok)); }
            }
        }
        }
        // Tiap kata boleh ada di nama atau foldernya, urutannya bebas.
        let q = self.search.trim().to_lowercase().replace('\\', "/");
        let words: Vec<&str> = q.split_whitespace().collect();
        let min = (self.min_mb as f64 * 1048576.0) as u64;
        let (cat, show, age) = (self.cat.clone(), self.show, self.min_age as i64);
        let tip = self.tip;
        // Ganti kategori atau saran berarti kembali ke daftar folder.
        let scope = (self.cat.clone(), self.tip);
        if scope != self.scope || !self.cfg.by_folder { self.inside.clear(); self.scope = scope; }
        let inside = self.inside.last().cloned();
        let flat = self.cfg.flat;
        self.arrange();
        let (k, asc) = self.sort;
        // Banyak file berbagi folder yang sama, jadi hasil perbandingannya diingat per folder.
        let key = |e: &Entry| Arc::as_ptr(&e.folder) as *const u8;
        let mut within: HashMap<*const u8, bool> = HashMap::new();
        let mut hits: HashMap<*const u8, u64> = HashMap::new();
        // Kata yang memuat garis miring, atau terlalu banyak kata, dicari di alamat lengkapnya.
        let long = words.len() > 60 || words.iter().any(|w| w.contains('/'));
        let every = (1u64 << words.len().min(60)) - 1;
        let mut low = String::new();
        let (mut late, mut read) = (vec![], vec![]);
        let twin = self.more.twin.is_some();
        let label = self.label.clone();
        let f = &self.files;
        let mut v: Vec<usize> = Vec::new();
        for &i in &self.order {
            let e = &f[i as usize];
            let ok = cat.as_ref().is_none_or(|c| **c == *e.cat)
                && e.size >= min
                && match show { Show::All => true, Show::Free => e.lock.is_none(), Show::Locked => e.lock.is_some(), Show::Selected => e.sel }
                && (age == 0 || age_days(e.mtime).is_some_and(|d| d >= age))
                && inside.as_ref().is_none_or(|p| *within.entry(key(e)).or_insert_with(|| if flat { **p == *e.folder } else { e.folder.starts_with(p) }))
                && tip.is_none_or(|t| (t == SHOTS || e.lock.is_none() && e.warn.is_none()) && (TIPS[t].2)(e, &e.n()));
            if !ok || label.as_ref().is_some_and(|l| !self.cfg.tagged.get(&e.n()).is_some_and(|t| t.contains(l))) { continue; }
            if words.is_empty() { v.push(i as usize); continue; }
            if long { let n = e.n(); if words.iter().all(|w| n.contains(w)) { v.push(i as usize); } continue; }
            lower(&e.name, &mut low);
            let mine = words.iter().enumerate().filter(|(_, w)| low.contains(**w)).fold(0u64, |a, (b, _)| a | 1 << b);
            if mine == every { v.push(i as usize); continue; }
            let dir = *hits.entry(key(e)).or_insert_with(|| {
                let n = norm_path(&e.folder);
                words.iter().enumerate().filter(|(_, w)| n.contains(**w)).fold(0, |a, (b, _)| a | 1 << b)
            });
            // Yang cocok karena nama foldernya ditaruh setelah yang namanya sendiri cocok.
            if mine | dir == every { late.push(i as usize); }
            else if self.snip(e).is_some() { read.push(i as usize); }
        }
        v.append(&mut late);
        v.append(&mut read);
        let mut twin_rows = vec![];
        if twin { (v, twin_rows) = self.twin_sift(v); }
        self.media = v.iter().any(|&i| clean::fits(&self.files[i]));
        self.albums.clear();
        self.loose.clear();
        if self.cfg.by_folder && !twin && q.is_empty() && !(flat && inside.is_some()) {
            let roots: Vec<String> = self.cfg.folders.iter().map(|f| norm(f)).collect();
            // folder asal -> album; None berarti filenya langsung di folder yang dibuka
            let mut from: HashMap<*const u8, Option<usize>> = HashMap::new();
            let mut ix: HashMap<&std::path::Path, usize> = HashMap::new();
            for &i in &v {
                let e = &f[i];
                let k = *from.entry(key(e)).or_insert_with(|| {
                    let p = if flat { Some(&*e.folder) } else {
                        match &inside { Some(p) => folders::child(&e.folder, p), None => folders::top(&e.folder, &self.sys.home, &roots) }
                    }?;
                    let k = *ix.entry(p).or_insert_with(|| {
                        self.albums.push(Album { path: p.into(), files: vec![], subs: 0, size: 0, newest: None });
                        self.albums.len() - 1
                    });
                    if p != &*e.folder { self.albums[k].subs += 1; }
                    Some(k)
                });
                let Some(k) = k else { self.loose.push(i); continue };
                let a = &mut self.albums[k];
                a.files.push(i);
                a.size += e.size;
                a.newest = a.newest.max(e.mtime);
            }
            if std::mem::take(&mut self.entered) && !flat && self.loose.is_empty() && self.albums.len() == 1 {
                // Isinya cuma satu folder: langsung masuk ke sana.
                *self.inside.last_mut().unwrap() = self.albums[0].path.clone();
                (self.entered, self.stale) = (true, true);
                return self.refresh();
            }
            self.albums.sort_by(|a, b| {
                let o = match k {
                    Sort::Name => a.name().to_lowercase().cmp(&b.name().to_lowercase()),
                    Sort::Date => a.newest.cmp(&b.newest),
                    _ => a.size.cmp(&b.size),
                };
                (if asc { o } else { o.reverse() }).then_with(|| a.path.cmp(&b.path))
            });
        }
        self.shown = v.iter().map(|&i| f[i].size).sum();
        self.view = v;
        if let Some(t) = &mut self.more.twin { t.rows = twin_rows; }
        self.entered = false;
    }

    fn color(&self, cat: &str) -> Color32 {
        self.cfg.categories.iter().find(|c| c.name == cat)
            .map(|c| Color32::from_rgb(c.color[0], c.color[1], c.color[2])).unwrap_or(Color32::from_rgb(142, 142, 147))
    }

    fn apply(&mut self, ctx: &egui::Context, a: Act) {
        match a {
            Act::Open(p) => {
                let n = norm_path(&p);
                if self.open_here(ctx, &p) { return; }
                if ops::starts(&n) { self.more.run = Some(p); }
                else if runs_code(&n) { self.more.toast = more::Toast::new("Jenis file ini sengaja tidak dijalankan dari Rapiin".into(), vec![]); }
                else { platform::open(&p); }
                return;
            }
            Act::External(p) => return if runs_code(&norm_path(&p)) { self.show_place(ctx, &p) } else { platform::open(&p) },
            Act::Reveal(p) => return self.show_place(ctx, &p),
            Act::Rename(i) => return self.ask_rename(i),
            Act::Unpack(p) => return self.unpack(ctx, p, None, None),
            Act::Take(v, w) => { (self.more.bag, self.more.take) = (v, Some(w)); return; }
            Act::Clip(v, cut) => return self.clip(v, cut),
            Act::Paste(d) => return self.paste(ctx, Some(d)),
            Act::Land(d) => return self.land(ctx, d),
            Act::NewFolder(d) => return self.ask_folder_name(d, true),
            Act::RenameDir(d) => return self.ask_folder_name(d, false),
            Act::DropDir(d) => return self.drop_dir(ctx, &d),
            Act::Zip(v) => return self.start_zip(ctx, v),
            Act::Tag(v, n, on) => return self.tag(&v, &n, on),
            Act::NewLabel => return self.new_label(),
            Act::Drop(i) => {
                let e = &self.files[i];
                self.confirm = Some(vec![Job { warn: e.warn.clone(), path: e.path(), size: e.size, mtime: e.mtime }]);
                return;
            }
            Act::Preview(i) => return self.look_at(i),
            Act::Use(v, on) => {
                for &i in &v {
                    let n = self.files[i].n();
                    if on { self.cfg.in_use_files.insert(n); } else { self.cfg.in_use_files.remove(&n); }
                }
                return self.changed_only(&v);
            }
            Act::UseFolder(d, on) => {
                let n = norm(&d);
                if on { self.cfg.in_use_folders.insert(n); } else { self.cfg.in_use_folders.remove(&n); }
            }
            Act::Cat(v, c) => {
                for &i in &v {
                    let n = self.files[i].n();
                    match &c { Some(c) => self.cfg.overrides.insert(n, c.clone()), None => self.cfg.overrides.remove(&n) };
                }
                return self.changed_only(&v);
            }
        }
        self.changed();
    }

    /// Pengaturan berubah hanya untuk file ini, jadi yang lain tidak perlu dihitung ulang.
    fn changed_only(&mut self, v: &[usize]) {
        for &i in v { classify(&mut self.files[i], &self.cfg, &self.sys); }
        self.more.rev += 1;
        (self.stale, self.data) = (true, true);
        self.save();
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
        if ui.button("Pratinjau (Spasi)").clicked() { acts.push(Act::Preview(i)); ui.close_menu(); }
        if ui.button(if ops::starts(&e.n()) { "Jalankan..." } else { "Buka" }).clicked() { acts.push(Act::Open(e.path())); ui.close_menu(); }
        if crate::archive::is(&e.n()) && ui.add_enabled(self.rx.is_none(), Button::new("Ekstrak di sini")).clicked() { acts.push(Act::Unpack(e.path())); ui.close_menu(); }
        if !runs_code(&e.n()) && ui.button("Buka di aplikasi lain").clicked() { acts.push(Act::External(e.path())); ui.close_menu(); }
        if ui.button("Tampilkan foldernya").clicked() { acts.push(Act::Reveal(e.path())); ui.close_menu(); }
        ui.separator();
        let free = e.lock.is_none() && self.rx.is_none();
        if ui.add_enabled(e.lock.is_none(), Button::new("Ganti nama (F2)")).clicked() { acts.push(Act::Rename(i)); ui.close_menu(); }
        if ui.add(Button::new("Salin").shortcut_text("Ctrl+C")).clicked() { acts.push(Act::Clip(self.these(i), false)); ui.close_menu(); }
        if ui.add_enabled(free, Button::new("Potong").shortcut_text("Ctrl+X")).clicked() { acts.push(Act::Clip(self.these(i), true)); ui.close_menu(); }
        if ui.add_enabled(self.rx.is_none(), Button::new("Salin ke...")).clicked() { acts.push(Act::Take(self.these(i), 3)); ui.close_menu(); }
        if ui.add_enabled(free, Button::new("Pindahkan ke...")).clicked() { acts.push(Act::Take(self.these(i), 2)); ui.close_menu(); }
        if ui.add_enabled(self.rx.is_none(), Button::new("Jadikan ZIP")).clicked() { acts.push(Act::Zip(self.these(i))); ui.close_menu(); }
        if ui.add_enabled(free, Button::new(RichText::new("Hapus...").color(danger()))).clicked() { acts.push(Act::Drop(i)); ui.close_menu(); }
        ui.separator();
        let on = self.cfg.in_use_files.contains(&e.n());
        if ui.button(if on { "Lepas tanda Dipakai" } else { "Tandai Dipakai" }).clicked() {
            acts.push(Act::Use(vec![i], !on));
            ui.close_menu();
        }
        let on = self.cfg.in_use_folders.contains(&norm(&e.dir()));
        if ui.button(if on { "Lepas folder ini dari Dipakai" } else { "Tandai seluruh folder ini Dipakai" }).clicked() {
            acts.push(Act::UseFolder(e.dir(), !on));
            ui.close_menu();
        }
        let v: Vec<usize> = if e.sel { (0..self.files.len()).filter(|&i| self.files[i].sel).collect() } else { vec![i] };
        ui.menu_button("Label", |ui| self.label_menu(ui, &v, acts));
        ui.menu_button("Ubah kategori", |ui| self.cat_menu(ui, &[i], acts));
    }

    fn status(&self, ui: &mut Ui, e: &Entry) {
        match &e.lock {
            Some(l) => {
                ui.add(egui::Label::new(RichText::new(format!("{} {}", ic::LOCK_SIMPLE, l.reason())).color(locked())).truncate())
                    .on_hover_text(match l {
                        Lock::System(_) => "Aturan bawaan, tidak bisa dimatikan",
                        Lock::User(_) => "Bisa diubah di tab Aturan atau lewat klik kanan",
                    });
            }
            None if e.warn.is_some() => {
                ui.add(egui::Label::new(RichText::new(format!("{} {}", ic::WARNING, e.warn.as_deref().unwrap_or(""))).color(muted())).truncate()).on_hover_text("Bisa dihapus, tapi cek dulu");
            }
            None => {
                ui.label(RichText::new(if e.cloud { "Bisa dihapus, isi di OneDrive" } else { "Bisa dihapus" }).color(muted()));
            }
        }
    }

    /// Total isi dan pembagiannya per kategori; bagian batang bisa diklik.
    fn summary(&mut self, ui: &mut Ui) {
        let all = self.all.1;
        if all == 0 { return; }
        let mut v: Vec<(String, u64)> = self.sums.iter().map(|(k, s)| (k.clone(), s.1)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.0), egui::Sense::hover());
        let gap = 2.0;
        let w = r.width() - gap * (v.len() as f32 - 1.0);
        // Kategori kecil tetap diberi lebar minimum supaya terlihat.
        let raw: Vec<f32> = v.iter().map(|x| (x.1 as f32 / all as f32 * w).max(5.0)).collect();
        let k = w / raw.iter().sum::<f32>();
        let mut x = r.left();
        let last = v.len() - 1;
        for (i, ((name, s), rw)) in v.iter().zip(raw).enumerate() {
            let id = ui.id().with(("seg", name.as_str()));
            let wide = rw * k;
            let seg = egui::Rect::from_min_size(egui::pos2(x, r.top()), egui::vec2(wide, r.height())).intersect(r);
            x += wide + gap;
            let resp = ui.interact(seg, id, egui::Sense::click()).on_hover_text(format!("{name}: {}", human(*s)));
            let c = self.color(name);
            let level = if resp.hovered() { 1.0 } else {
                match &self.cat { None => 0.86, Some(c) if c == name => 1.0, _ => 0.42 }
            };
            let (a, b) = (if i == 0 { 7 } else { 2 }, if i == last { 7 } else { 2 });
            ui.painter().rect_filled(seg, egui::CornerRadius { nw: a, sw: a, ne: b, se: b }, tint(c, level));
            if resp.clicked() {
                self.cat = if self.cat.as_ref() == Some(name) { None } else { Some(name.clone()) };
                self.stale = true;
            }
        }
    }

    fn files_tab(&mut self, ui: &mut Ui) {
        if !self.more.barred { self.tab_bar(ui); }
        let id = self.tab_id();
        ui.push_id(id, |ui| self.files_page(ui));
    }

    /// Hitung luncuran saat pindah tab file; perpindahan lain langsung tampil. Dipanggil sekali per gambar,
    /// tepat sebelum daftarnya digambar, supaya sudah di posisi awalnya sejak gambar pertama.
    fn glide(&mut self, ctx: &egui::Context) {
        const LONG: f32 = 0.2;
        let (id, at) = (self.tab_id(), self.cfg.tab_on);
        if self.more.barred { (self.page, self.place, self.slide) = ((id, LONG), at, 0.0); return; }
        if id != self.page.0 {
            // Tab di kanan datang dari kanan. Pertama kali dibuka tidak perlu meluncur.
            self.way = if at < self.place { -1.0 } else { 1.0 };
            self.page = (id, if self.page.0 == 0 { LONG } else { 0.0 });
        } else {
            // Dihitung per gambar, jadi daftar yang berat disiapkan tidak membuat awalnya terlompat.
            self.page.1 = (self.page.1 + ctx.input(|i| i.unstable_dt).min(0.02)).min(LONG);
        }
        self.place = at;
        let left = 1.0 - self.page.1 / LONG;
        // Tipis saja, cukup untuk terasa mengalir.
        self.slide = 7.0 * self.way * left.powi(3);
        if left > 0.0 {
            sharp(ctx, false);
            ctx.request_repaint();
        }
    }

    /// Mundur sampai folder yang masih ada isinya.
    fn go_up(&mut self) {
        self.inside.pop();
        while self.inside.last().is_some_and(|p| !p.exists()) { self.inside.pop(); }
        self.stale = true;
    }

    fn files_page(&mut self, ui: &mut Ui) {
        // Panel sempit: tombolnya cukup lambang.
        let slim = ui.available_width() < 660.0;
        let brief = |t: &str| if slim { String::new() } else { t.to_string() };
        ui.horizontal(|ui| {
            let mut ch = false;
            let mut save = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = (self.show != Show::All) as usize + (self.min_mb > 0.0) as usize + (self.min_age > 0) as usize;
                let label = if n > 0 { format!("Filter ({n})") } else { "Filter".into() };
                dropdown(ui, ic::FUNNEL_SIMPLE, &brief(&label), n > 0, |ui| {
                    menu_title(ui, "Status");
                    for (s, t) in [(Show::All, "Semua"), (Show::Free, "Bisa dihapus"), (Show::Locked, "Terkunci"), (Show::Selected, "Terpilih")] {
                        if menu_item(ui, "", t, self.show == s) { self.show = s; ch = true; }
                    }
                    menu_title(ui, "Ukuran");
                    for (m, t) in [(0.0, "Semua"), (10.0, "Di atas 10 MB"), (100.0, "Di atas 100 MB"), (1024.0, "Di atas 1 GB")] {
                        if menu_item(ui, "", t, self.min_mb == m) { self.min_mb = m; ch = true; }
                    }
                    menu_title(ui, "Terakhir diubah");
                    for (d, t) in [(0, "Kapan saja"), (30, "Lebih dari 1 bulan lalu"), (180, "Lebih dari 6 bulan lalu"), (365, "Lebih dari 1 tahun lalu")] {
                        if menu_item(ui, "", t, self.min_age == d) { self.min_age = d; ch = true; }
                    }
                });
                let cur = SORTS.iter().find(|x| (x.0, x.1) == self.sort).map_or("Urutan kolom", |x| x.2);
                dropdown(ui, ic::ARROWS_DOWN_UP, &brief(cur), false, |ui| for (k, (a, b, t)) in SORTS.iter().enumerate() {
                    if menu_item(ui, "", t, self.sort == (*a, *b)) {
                        self.sort = (*a, *b);
                        self.cfg.sort = k as u8;
                        (ch, save) = (true, true);
                        ui.close_menu();
                    }
                });
                let v = VIEWS[(self.cfg.view as usize).min(3)];
                dropdown(ui, v.0, &brief(&v.1.strip_prefix("Thumbnail ").map_or(v.1.to_string(), |x| x[..1].to_uppercase() + &x[1..])), false, |ui| {
                    for (k, (i, t)) in VIEWS.iter().enumerate() {
                    if menu_item(ui, i, t, self.cfg.view as usize == k) { self.cfg.view = k as u8; save = true; ui.close_menu(); }
                    }
                    menu_title(ui, "Isi daftar");
                    for (k, (i, t)) in [(ic::FILES, "Semua file"), (ic::FOLDER, "Folder utama"), (ic::FOLDERS, "Folder langsung")].into_iter().enumerate() {
                        let on = match (self.cfg.by_folder, self.cfg.flat) { (false, _) => 0, (_, false) => 1, _ => 2 } == k;
                        if menu_item(ui, i, t, on) { (self.cfg.by_folder, self.cfg.flat, save, ch) = (k > 0, k == 2, true, true); ui.close_menu(); }
                    }
                    if menu_item(ui, "", "Tampilkan tombolnya", self.cfg.mode_bar) { self.cfg.mode_bar ^= true; save = true; ui.close_menu(); }
                });
                let mut cats: Vec<(String, u64)> = self.sums.iter().map(|(k, s)| (k.clone(), s.1)).collect();
                cats.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let label = self.cat.clone().unwrap_or_else(|| "Semua kategori".into());
                dropdown(ui, ic::TAG, &brief(&label), self.cat.is_some(), |ui| {
                    if menu_item(ui, ic::SQUARES_FOUR, "Semua kategori", self.cat.is_none()) { self.cat = None; ch = true; ui.close_menu(); }
                    for (name, size) in &cats {
                        let on = self.cat.as_ref() == Some(name);
                        let top = ui.cursor().min;
                        let hit = menu_item(ui, " ", name, on);
                        let y = top.y + 18.0;
                        ui.painter().circle_filled(egui::pos2(top.x + 18.0, y), 5.0, self.color(name));
                        ui.painter().text(egui::pos2(ui.min_rect().right() - if on { 34.0 } else { 10.0 }, y), egui::Align2::RIGHT_CENTER, human(*size), egui::FontId::proportional(13.0), muted());
                        if hit { self.cat = Some(name.clone()); ch = true; ui.close_menu(); }
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 10.0, duo([228, 228, 234], [48, 48, 52]));
                    ui.painter().text(r.left_center() + egui::vec2(18.0, 0.0), egui::Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, egui::FontId::proportional(16.0), muted());
                    let inner = egui::Rect::from_min_max(r.min + egui::vec2(32.0, 7.0), r.max - egui::vec2(if self.search.is_empty() { 8.0 } else { 32.0 }, 5.0));
let hint = match self.inside.last() { Some(p) => format!("Cari di {}", p.file_name().unwrap_or_default().to_string_lossy()), None => "Cari file atau folder".into() };
                    let id = egui::Id::new(("cari", self.tab_id()));
                    let t = ui.put(inner, egui::TextEdit::singleline(&mut self.search).id(id).frame(false).margin(egui::Margin::ZERO).hint_text(RichText::new(hint).color(muted()))).on_hover_text("Ctrl+F");
                    ch |= t.changed();
                    if !self.search.is_empty() {
                        let b = egui::Rect::from_center_size(egui::pos2(r.right() - 18.0, r.center().y), egui::vec2(24.0, 24.0));
                        let x = ui.interact(b, ui.id().with("hapus-cari"), egui::Sense::click()).on_hover_text("Kosongkan pencarian (Esc)");
                        ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, fi::X_CIRCLE, full(17.0), if x.hovered() { ink() } else { muted() });
                        if x.clicked() || (t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape))) { self.search.clear(); ch = true; }
                    }
                });
            });
            self.stale |= ch;
            if save { self.save(); }
        });
        self.summary(ui);
        self.refresh();
        if self.files.is_empty() {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                ui.heading(if self.rx.is_some() { "Sedang membaca laptopmu" } else { "Belum ada file untuk ditampilkan" });
                if self.rx.is_some() { ui.label(RichText::new(format!("{} Daftar muncul setelah selesai.", self.busy)).color(muted())); return; }
                ui.label(RichText::new("Tekan Pindai ulang di kiri bawah. Memindai tidak mengubah apa pun.").color(muted()));
            });
            return;
        }
        let ctx = ui.ctx().clone();
        // Klik kanan di tempat kosong.
        if let Some(d) = self.here() {
            let mut acts = vec![];
            ui.interact(ui.available_rect_before_wrap(), ui.id().with("kosong"), egui::Sense::click()).context_menu(|ui| {
                if ui.add(Button::new("Folder baru").shortcut_text("Ctrl+Shift+N")).clicked() { acts.push(Act::NewFolder(d.clone())); ui.close_menu(); }
                if ui.add_enabled(self.rx.is_none(), Button::new("Tempel").shortcut_text("Ctrl+V")).clicked() { acts.push(Act::Paste(d.clone())); ui.close_menu(); }
                if ui.add_enabled(self.rx.is_none() && !self.view.is_empty(), Button::new("Cek isi yang sama")).clicked() { let v = self.twin_scope(); self.twin_start(&ctx, &v); ui.close_menu(); }
                if ui.add_enabled(self.rx.is_none(), Button::new("Pindai ulang").shortcut_text("F5")).clicked() { self.start_scan(&ctx); ui.close_menu(); }
            });
            for a in acts { self.apply(&ctx, a); }
        }
        if self.view.is_empty() && self.more.twin.is_none() {
            if !self.search.trim().is_empty() { ui.horizontal(|ui| self.deep_bar(ui)); }
            if let Some(p) = self.inside.last().filter(|_| self.search.trim().is_empty()).cloned() {
                ui.horizontal(|ui| {
                    if ui.add(Button::new(RichText::new(format!("{} Kembali", ic::CARET_LEFT)).color(accent())).frame(false)).on_hover_text("Kembali (Esc)").clicked() { self.go_up(); }
                    ui.label(bold(p.file_name().unwrap_or_default().to_string_lossy()));
                });
            }
            self.empties(ui);
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                let filtered = self.cat.is_some() || self.tip.is_some() || self.label.is_some() || self.show != Show::All || self.min_mb > 0.0 || self.min_age > 0 || !self.inside.is_empty();
                if self.search.trim().is_empty() {
                    if let Some(p) = self.inside.last() {
                        ui.heading("Tidak ada file di sini");
                        ui.label(RichText::new(p.to_string_lossy()).color(muted()));
                        ui.label(RichText::new("Seret file ke sini, tempel dengan Ctrl+V, atau klik kanan untuk membuat folder.").color(muted()));
                        let back = self.confirm.is_none() && !self.more.preview_open() && ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if back { self.go_up(); }
                        return;
                    }
                    ui.label(match &self.label { Some(l) => format!("Belum ada file berlabel {l}. Klik kanan file, lalu pilih Label."), None => "Tidak ada file yang cocok dengan filter ini.".into() });
                    return;
                }
                ui.label(format!("Tidak ada yang cocok dengan \"{}\"{}.", self.search.trim(), if filtered { " di sini" } else { "" }));
                if filtered && ui.add(Button::new(RichText::new("Cari di semua file").color(accent())).frame(false)).clicked() {
                    (self.cat, self.tip, self.show, self.min_mb, self.min_age) = (None, None, Show::All, 0.0, 0);
                    self.label = None;
                    self.inside.clear();
                    self.stale = true;
                }
            });
            return;
        }
        let row = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 30.0));
        drag_area(ui, row, "seret2");
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
            if self.twin_bar(ui) { return; }
            let mut mode = match (self.cfg.by_folder, self.cfg.flat) { (false, _) => 0u8, (_, false) => 1, _ => 2 };
            let finding = !self.search.trim().is_empty();
            if finding {
                ui.label(bold(match self.inside.last() { Some(p) => format!("Hasil di {}", p.file_name().unwrap_or_default().to_string_lossy()), None => "Hasil pencarian".into() }));
                if !self.inside.is_empty() && ui.add(Button::new(RichText::new("Cari di semua folder").color(accent())).frame(false)).clicked() { self.inside.clear(); self.stale = true; }
            } else if self.cfg.mode_bar && segmented_h(ui, &mut mode, &[(0, "Semua"), (1, "Folder utama"), (2, "Folder langsung")], 124.0, 30.0) {
                (self.cfg.by_folder, self.cfg.flat) = (mode > 0, mode == 2);
                self.inside.clear();
                self.stale = true;
                self.save();
            }
            if let (false, Some(p)) = (finding, self.inside.last().cloned()) {
                let name = |p: &std::path::Path| p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()).chars().take(24).collect::<String>();
                let up = if self.inside.len() > 1 { name(&self.inside[self.inside.len() - 2]) } else { "Semua folder".into() };
                let back = ui.add(Button::new(RichText::new(format!("{} {up}", ic::CARET_LEFT)).color(accent())).frame(false)).on_hover_text("Kembali (Esc)");
                let key = !self.more.quiet && ui.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.button_pressed(egui::PointerButton::Extra1));
                if back.clicked() || (key && self.confirm.is_none() && !self.more.preview_open()) { self.inside.pop(); self.stale = true; }
                ui.add(egui::Label::new(bold(name(&p)))).on_hover_text(p.to_string_lossy());
            }
            if let Some(t) = self.tip {
                if ui.add(Button::new(RichText::new(format!("{}  {}", TIPS[t].0, ic::X)).size(13.0).color(accent())).fill(pick()).min_size(egui::vec2(0.0, 24.0))).on_hover_text("Tampilkan semua lagi").clicked() {
                    self.tip = None;
                    self.stale = true;
                }
            }
            let text = if slim { format!("{} file, {}", num(self.view.len()), human(self.shown)) } else if !self.albums.is_empty() {
                format!("{} folder, {} file, {}", num(self.albums.len()), num(self.view.len()), human(self.shown))
            } else if self.view.len() == self.files.len() {
                format!("{} file, {}. {} bisa dihapus.", num(self.files.len()), human(self.all.1), human(self.free))
            } else {
                format!("{} file, {}", num(self.view.len()), human(self.shown))
            };
            if let Some(l) = self.label.clone() {
                if ui.add(Button::new(RichText::new(format!("{l}  {}", ic::X)).size(13.0).color(accent())).fill(pick()).min_size(egui::vec2(0.0, 24.0))).on_hover_text("Tampilkan semua lagi").clicked() { (self.label, self.stale) = (None, true); }
            }
            ui.label(RichText::new(text).size(13.0).color(muted())).on_hover_text("Klik untuk memilih, klik dua kali untuk membuka, klik kanan untuk pilihan lain");
            if finding { self.deep_bar(ui); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.media && !finding && self.rx.is_none() && ui.add(Button::new(RichText::new(format!("{} {}", ic::BROOM, brief("Bersihkan"))).color(accent())).frame(false)).on_hover_text("Lihat foto dan video di sini satu per satu, hapus atau simpan dengan satu tombol").clicked() {
                    let ids = self.view.clone();
                    self.clean_start(&ui.ctx().clone(), &ids, None);
                }
                if self.view.len() > 1 && !finding && self.view.len() < self.files.len() && self.rx.is_none() && ui.add(Button::new(RichText::new(format!("{} {}", ic::COPY, brief("Cek yang sama"))).color(accent())).frame(false)).on_hover_text("Cari file di sini yang isinya sama persis, walaupun namanya beda. Kalau ada beberapa file yang dipilih, cuma itu yang dibandingkan").clicked() {
                    let ids = self.twin_scope();
                    self.twin_start(&ctx, &ids);
                }
                let on = self.view.iter().all(|&i| self.files[i].sel);
                if ui.add(Button::new(if slim { RichText::new(ic::CHECKS).size(17.0) } else { RichText::new(if on { "Batal pilih semua" } else { "Pilih semua" }) }.color(accent())).frame(false)).on_hover_text(if on { "Batal pilih semua" } else { "Pilih semua (Ctrl+A)" }).clicked() {
                    for &i in &self.view { self.files[i].sel = !on; }
                }
            });
        });
        // Pilihan di baris atas bisa baru saja berganti; susun ulang dulu supaya daftar lama tidak ikut tampil.
        self.refresh();
        if self.more.twin.is_none() { self.empties(ui); } else { self.twin_kinds(ui); self.refresh(); }
        self.glide(ui.ctx());
        let from = mark(ui);
        if self.view.is_empty() {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                let code = self.more.twin.as_ref().is_some_and(|t| t.only_code());
                ui.heading(if code { "Tidak ada yang perlu dibersihkan" } else { "Sudah bersih" });
                ui.label(RichText::new(if code { "Yang isinya sama cuma ada di dalam proyek kode, dan biasanya memang dibutuhkan proyeknya." } else { "Tiap file di sini tinggal satu." }).color(muted()));
            });
            return;
        }
        if self.more.twin.is_some() { self.twin_view(ui); } else if !self.albums.is_empty() { self.albums_view(ui); } else if self.cfg.view > 0 { self.grid(ui); } else { self.table(ui); }
        slide(ui, from, self.slide);
    }

    fn table(&mut self, ui: &mut Ui) {
        let mut hov = None;
        let mut acts = vec![];
        let mut toggles = vec![];
        let mut sort = None;
        let all_on = self.view.iter().all(|&i| self.files[i].sel);
        let mut all = all_on;
        self.thumbs.set_px(38.0 * ui.ctx().pixels_per_point());
        let mut th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        let app = &*self;
        let slim = ui.available_width() < 660.0;
        card().inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        let t = TableBuilder::new(ui).striped(false).drag_to_scroll(false).sense(egui::Sense::click_and_drag()).cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(30.0)).column(Column::exact(42.0)).column(Column::remainder().at_least(if slim { 120.0 } else { 220.0 }).clip(true));
        // Di panel sempit cukup nama dan ukurannya.
        let t = if slim { t.column(Column::exact(76.0)) } else {
            t.column(Column::initial(95.0).clip(true)).column(Column::initial(80.0)).column(Column::initial(92.0)).column(Column::initial(215.0).clip(true))
        };
        t.column(Column::exact(38.0)).header(30.0, |mut h| {
                h.col(|ui| { if tick(ui, all).on_hover_text("Pilih semua yang tampil").clicked() { all = !all; } });
                h.col(|_| {});
                for (t, k) in [("Nama", Sort::Name), ("Kategori", Sort::Cat), ("Ukuran", Sort::Size), ("Diubah", Sort::Date), ("Status", Sort::Status)] {
                    if slim && !matches!(k, Sort::Name | Sort::Size) { continue; }
                    h.col(|ui| {
                        let on = app.sort.0 == k;
                        let t = if on { format!("{t} {}", if app.sort.1 { ic::CARET_UP } else { ic::CARET_DOWN }) } else { t.to_string() };
                        if ui.add(Button::new(RichText::new(t).size(13.0).color(muted())).frame(false)).clicked() {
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
                    ui.painter().with_clip_rect(ui.ctx().screen_rect()).line_segment([m.left_bottom() + egui::vec2(76.0, 0.0), egui::pos2(ui.clip_rect().right().max(m.right()), m.bottom())], egui::Stroke::new(1.0_f32, line()));
                    if tick(ui, e.sel).clicked() { toggles.push(i); }
                });
                r.col(|ui| {
                    let (q, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
                    app.picture(ui, q, e, &mut th);
                });
                r.col(|ui| { ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(&*e.name).truncate()).on_hover_text(&*e.name);
                    match app.snip(e) {
                        Some(t) => { ui.add(egui::Label::new(RichText::new(t).small().color(accent())).truncate()).on_hover_text(e.dir()); }
                        None => { ui.add(egui::Label::new(RichText::new(e.dir()).small().color(muted())).truncate()).on_hover_text(e.dir()); }
                    }
                }); });
                if !slim { r.col(|ui| {
                    for c in app.marks(e) { let (q, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover()); ui.painter().circle_filled(q.center(), 4.5, c); }
                    ui.add(egui::Label::new(RichText::new(&*e.cat).color(muted())).truncate());
                }); }
                r.col(|ui| { ui.label(human(e.size)); });
                if !slim {
                    r.col(|ui| { ui.label(RichText::new(date(e.mtime)).color(muted())); });
                    r.col(|ui| app.status(ui, e));
                }
                r.col(|ui| { ui.menu_button(ic::DOTS_THREE, |ui| app.row_menu(ui, i, &mut acts)); });
                let resp = r.response();
                app.haul(&resp, || app.these(i));
                if resp.hovered() { hov = Some(i); }
                if resp.double_clicked() { toggles.push(i); acts.push(Act::Open(e.path())); }
                else if resp.clicked() { toggles.push(i); }
                resp.context_menu(|ui| app.row_menu(ui, i, &mut acts));
            }));
        });
        self.thumbs = th;
        if hov.is_some() { self.more.hover = hov; }
        for i in toggles { self.files[i].sel ^= true; self.stale |= self.show == Show::Selected; }
        if all != all_on {
            for &i in &self.view { self.files[i].sel = all; }
            self.stale |= self.show == Show::Selected;
        }
        if let Some(s) = sort { self.sort = s; self.stale = true; }
        { let ctx = ui.ctx().clone(); for a in acts { self.apply(&ctx, a); } }
    }

    /// Gambar isi file, atau lambang kategorinya kalau tidak ada.
    fn picture(&self, ui: &Ui, r: egui::Rect, e: &Entry, th: &mut Thumbs) {
        match th.get(e) {
            Some(t) => {
                let s = t.size_vec2();
                let k = (r.width() / s.x).min(r.height() / s.y);
                egui::Image::new(&t).corner_radius((r.height() * 0.12).min(10.0) as u8)
                    .paint_at(ui, egui::Rect::from_center_size(r.center(), s * k));
            }
            None => {
                let k = r.height().min(r.width()).min(76.0);
                let n = e.name.to_lowercase();
                seni::sheet(ui, egui::Rect::from_center_size(r.center(), egui::vec2(k, k)), ext_of(&n), &e.cat, self.color(&e.cat));
            }
        }
    }

    /// Folder, lalu file yang langsung ada di folder yang sedang dibuka, dalam satu gulungan.
    fn albums_view(&mut self, ui: &mut Ui) {
        let list = self.cfg.view == 0;
        let gap = if list { 4.0 } else { 8.0 };
        let full = ui.available_width() - 12.0;
        let base = [full, 130.0, 180.0, 256.0][(self.cfg.view as usize).min(3)];
        let cols = ((full + gap) / (base + gap)).floor().max(1.0) as usize;
        let w = (full - gap * (cols as f32 - 1.0)) / cols as f32;
        let pic = if list { 44.0 } else { w * 0.72 };
        let h = if list { 60.0 } else { pic + 66.0 };
        let mut o = self.begin_cards(if list { 44.0 } else if self.loose.is_empty() { w / 2.0 } else { w } * ui.ctx().pixels_per_point());
        let app = &*self;
        let first = app.albums.len().div_ceil(cols);
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        egui::ScrollArea::vertical().id_salt(("albums", app.inside.len())).auto_shrink(false).show_rows(ui, h, first + app.loose.len().div_ceil(cols), |ui, rows| for row in rows {
            ui.horizontal(|ui| if row < first {
                for k in (row * cols..app.albums.len()).take(cols) { app.album_card(ui, k, (w, h, pic), list, &mut o); }
            } else {
                for &i in app.loose.iter().skip((row - first) * cols).take(cols) {
                    if list { app.file_line(ui, i, w, h, &mut o); } else { app.file_card(ui, i, (w, h, pic), &mut o); }
                }
            });
        });
        self.end_cards(ui.ctx(), o);
    }

    fn begin_cards(&mut self, px: f32) -> Cards {
        self.thumbs.set_px(px);
        let th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        Cards { th, picking: self.more.picking, tg: vec![], acts: vec![], hov: None, enter: None, pick: None, open: None, fresh: None, clean: None, twin: None }
    }

    fn end_cards(&mut self, ctx: &egui::Context, o: Cards) {
        self.thumbs = o.th;
        if o.hov.is_some() { self.more.hover = o.hov; }
        for i in o.tg { self.files[i].sel ^= true; self.stale |= self.show == Show::Selected; }
        if let Some((k, on)) = o.pick { for i in self.albums[k].files.clone() { self.files[i].sel = on; } self.stale |= self.show == Show::Selected; }
        if let Some(p) = o.open { self.pin(&p); }
        if let Some(p) = o.enter { self.inside.push(p); (self.entered, self.stale) = (true, true); }
        if let Some(k) = o.clean {
            let ids = self.albums[k].files.clone();
            self.clean_start(ctx, &ids, None);
        }
        if let Some(k) = o.twin {
            // Buka dulu foldernya, jadi hasilnya tampil di tempat yang dicek.
            let ids = self.albums[k].files.clone();
            self.inside.push(self.albums[k].path.clone());
            (self.entered, self.stale) = (false, true);
            self.twin_start(ctx, &ids);
        }
        if let Some(p) = o.fresh { self.tab_new(Some(p)); }
        for a in o.acts { self.apply(ctx, a); }
    }

    fn album_card(&self, ui: &mut Ui, k: usize, (w, h, pic): (f32, f32, f32), list: bool, o: &mut Cards) {
        let a = &self.albums[k];
        let all = a.files.iter().all(|&i| self.files[i].sel);
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(r, 14.0, if all { self::pick() } else { card_bg() });
        if all || resp.hovered() {
            p.rect_stroke(r, 14.0, egui::Stroke::new(if all { 2.0_f32 } else { 1.0 }, if all { accent() } else { duo([200, 200, 210], [90, 90, 96]) }), egui::StrokeKind::Inside);
        }
        let area = if list { egui::Rect::from_min_size(r.min + egui::vec2(44.0, 8.0), egui::vec2(44.0, 44.0)) }
            else { egui::Rect::from_min_size(r.min + egui::vec2(8.0, 8.0), egui::vec2(w - 16.0, pic - 8.0)) };
        // Cuplikan sampai empat file; di daftar cukup satu.
        let n = if list { 1 } else { a.files.len().min(4) };
        let (cx, cy) = match n { 1 => (1, 1), 2 => (2, 1), _ => (2, 2) };
        let cell = egui::vec2((area.width() - 4.0 * (cx - 1) as f32) / cx as f32, (area.height() - 4.0 * (cy - 1) as f32) / cy as f32);
        if list {
            // Folder dengan cuplikan isinya mengintip di atasnya.
            let q = area.expand(1.0);
            seni::stamp(ui, q, seni::Art::Back, side::AMBER);
            if let Some(t) = self.files.get(a.files[0]).filter(|e| clean::fits(e)).and_then(|e| o.th.get(e)) {
                let s = t.size_vec2();
                let b = egui::Rect::from_min_max(q.min + egui::vec2(7.0, 2.0), q.max - egui::vec2(7.0, 12.0));
                let k = (b.width() / s.x).max(b.height() / s.y);
                let cut = egui::vec2(b.width() / (s.x * k), b.height() / (s.y * k)) / 2.0;
                egui::Image::new(&t).corner_radius(3).uv(egui::Rect::from_min_max(egui::pos2(0.5 - cut.x, 0.5 - cut.y), egui::pos2(0.5 + cut.x, 0.5 + cut.y))).paint_at(ui, b);
            }
            seni::stamp(ui, q, seni::Art::Front, side::AMBER);
        } else { for (j, &i) in a.files.iter().take(n).enumerate() {
            let q = egui::Rect::from_min_size(area.min + egui::vec2((j % cx) as f32 * (cell.x + 4.0), (j / cx) as f32 * (cell.y + 4.0)), cell);
            p.rect_filled(q, 6.0, bg());
            self.picture(ui, q, &self.files[i], &mut o.th);
        } }
        let text = |t: String, size: f32, c: Color32, bold: bool, x: f32, y: f32, max: f32| {
            let f = if bold { egui::FontFamily::Name("bold".into()) } else { egui::FontFamily::Proportional };
            let mut l = egui::text::LayoutJob::simple_singleline(t, egui::FontId::new(size, f), c);
            l.wrap = egui::text::TextWrapping::truncate_at_width(max);
            let g = ui.fonts(|f| f.layout_job(l));
            p.galley(egui::pos2(r.left() + x, r.top() + y), g, c);
        };
        // Saat disaring per kategori, sebut jenisnya supaya jelas isinya apa.
        let kind = self.cat.as_deref().filter(|c| *c != NO_CATEGORY).map_or("file".to_string(), |c| c.to_lowercase());
        let info = format!("{} {kind}, {}", num(a.files.len()), human(a.size));
        let subs = if a.subs > 0 { format!("{} folder di dalamnya", num(a.subs)) } else { a.parent() };
        if list && w < 560.0 {
            text(a.name(), 14.5, ink(), true, 100.0, 11.0, w - 112.0);
            text(info, 12.5, muted(), false, 100.0, 32.0, w - 112.0);
        } else if list {
            text(a.name(), 14.5, ink(), true, 100.0, 11.0, w - 370.0);
            text(if a.subs > 0 { format!("{}, {subs}", a.parent()) } else { subs }, 12.5, muted(), false, 100.0, 32.0, w - 370.0);
            text(info, 14.0, ink(), false, w - 250.0, 21.0, 145.0);
            text(date(a.newest), 14.0, muted(), false, w - 95.0, 21.0, 90.0);
        } else {
            seni::folder(ui, egui::Rect::from_min_size(r.min + egui::vec2(9.0, pic + 6.0), egui::vec2(18.0, 18.0)), side::AMBER);
            text(a.name(), 13.5, ink(), true, 31.0, pic + 6.0, w - 41.0);
            text(info, 12.0, muted(), false, 10.0, pic + 25.0, w - 20.0);
            text(subs, 12.0, muted(), false, 10.0, pic + 42.0, w - 20.0);
        }
        let c = if list { egui::pos2(r.left() + 22.0, r.center().y) } else { r.min + egui::vec2(20.0, 20.0) };
        let mut on_tick = false;
        if list || o.picking || ui.rect_contains_pointer(r) {
            let t = ui.interact(egui::Rect::from_center_size(c, egui::vec2(30.0, 30.0)), ui.id().with(("tick", k)), egui::Sense::click()).on_hover_text("Pilih semua isi folder ini");
            paint_tick(ui, c, all);
            if t.clicked() { o.pick = Some((k, !all)); }
            on_tick = t.hovered();
        }
        press(ui, &resp);
        self.haul(&resp, || self.album_units(k));
        if transfer::landing(ui, r) { o.acts.push(Act::Land(a.path.to_path_buf())); }
        if resp.middle_clicked() { o.fresh = Some(a.path.to_path_buf()); }
        if resp.clicked() && !on_tick { o.enter = Some(a.path.clone()); }
        resp.context_menu(|ui| {
            let short = |n: &str| if n.chars().count() > 34 { n.chars().take(32).collect::<String>() + "..." } else { n.to_string() };
            if let [i] = a.files[..] {
                // Cuma satu file di dalamnya: bisa dibuka tanpa masuk folder dulu.
                let e = &self.files[i];
                let t = if runs_code(&e.n()) { "Lihat" } else { "Buka" };
                if ui.button(format!("{t} {}", short(&e.name))).clicked() { o.acts.push(Act::Open(e.path())); ui.close_menu(); }
            }
            if ui.button("Pratinjau isinya").clicked() { o.acts.push(Act::Preview(a.files[0])); ui.close_menu(); }
            if ui.button("Masuk ke folder").clicked() { o.enter = Some(a.path.clone()); ui.close_menu(); }
            if ui.button("Bersihkan foto dan video").clicked() { o.clean = Some(k); ui.close_menu(); }
            if ui.add_enabled(self.rx.is_none(), Button::new("Cek isi yang sama")).on_hover_text("Tandai file yang isinya sama persis walaupun namanya beda").clicked() { o.twin = Some(k); ui.close_menu(); }
            ui.separator();
            if ui.add(Button::new("Salin").shortcut_text("Ctrl+C")).clicked() { o.acts.push(Act::Clip(self.album_units(k), false)); ui.close_menu(); }
            if ui.add(Button::new("Potong").shortcut_text("Ctrl+X")).clicked() { o.acts.push(Act::Clip(self.album_units(k), true)); ui.close_menu(); }
            if ui.add_enabled(self.rx.is_none(), Button::new("Tempel ke dalamnya")).clicked() { o.acts.push(Act::Paste(a.path.to_path_buf())); ui.close_menu(); }
            if ui.add_enabled(self.rx.is_none(), Button::new("Ganti nama")).clicked() { o.acts.push(Act::RenameDir(a.path.to_path_buf())); ui.close_menu(); }
            if ui.add_enabled(self.rx.is_none(), Button::new("Jadikan ZIP")).clicked() { o.acts.push(Act::Zip(self.album_units(k))); ui.close_menu(); }
            ui.menu_button("Label untuk isinya", |ui| self.label_menu(ui, &a.files, &mut o.acts));
            ui.separator();
            if ui.button("Buka di tab baru").clicked() { o.fresh = Some(a.path.to_path_buf()); ui.close_menu(); }
            let kept = self.cfg.pins.iter().any(|x| norm(x) == norm_path(&a.path));
            if ui.button(if kept { "Lepas sematan" } else { "Sematkan di samping" }).clicked() { o.open = Some(a.path.to_path_buf()); ui.close_menu(); }
            if ui.button(if all { "Batal pilih isinya" } else { "Pilih semua isinya" }).clicked() { o.pick = Some((k, !all)); ui.close_menu(); }
            let d = a.path.to_string_lossy().into_owned();
            let used = self.cfg.in_use_folders.contains(&norm(&d));
            if ui.button(if used { "Lepas folder ini dari Dipakai" } else { "Tandai seluruh folder ini Dipakai" }).clicked() { o.acts.push(Act::UseFolder(d, !used)); ui.close_menu(); }
        });
        if !on_tick { resp.on_hover_text(a.path.to_string_lossy()); }
    }

    /// Satu file sebagai baris, untuk tampilan Detail di dalam folder.
    fn file_line(&self, ui: &mut Ui, i: usize, w: f32, h: f32, o: &mut Cards) {
        let e = &self.files[i];
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(r, 14.0, if e.sel { pick() } else { card_bg() });
        if resp.hovered() {
            o.hov = Some(i);
            p.rect_stroke(r, 14.0, egui::Stroke::new(1.0_f32, duo([200, 200, 210], [90, 90, 96])), egui::StrokeKind::Inside);
        }
        paint_tick(ui, egui::pos2(r.left() + 22.0, r.center().y), e.sel);
        self.picture(ui, egui::Rect::from_min_size(r.min + egui::vec2(44.0, 8.0), egui::vec2(44.0, 44.0)), e, &mut o.th);
        let text = |t: String, size: f32, c: Color32, x: f32, y: f32, max: f32| {
            let mut l = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
            l.wrap = egui::text::TextWrapping::truncate_at_width(max);
            let g = ui.fonts(|f| f.layout_job(l));
            p.galley(egui::pos2(r.left() + x, r.top() + y), g, c);
        };
        let slim = w < 560.0;
        let room = if slim { w - 130.0 } else { w - 370.0 };
        text(e.name.to_string(), 14.5, ink(), 100.0, 11.0, room);
        let (note, c) = match (&e.lock, &e.warn) {
            (Some(l), _) => (format!("{} {}", ic::LOCK_SIMPLE, l.reason()), locked()),
            (_, Some(m)) => (format!("{} {m}", ic::WARNING), muted()),
            _ => (e.cat.to_string(), muted()),
        };
        let mut x = if slim { w - 16.0 } else { w - 262.0 };
        for m in self.marks(e) { p.circle_filled(egui::pos2(r.left() + x, r.center().y), 5.0, m); x -= 13.0; }
        text(if slim { format!("{}, {note}", human(e.size)) } else { note }, 12.5, c, 100.0, 32.0, room);
        if !slim {
            text(human(e.size), 14.0, ink(), w - 250.0, 21.0, 145.0);
            text(date(e.mtime), 14.0, muted(), w - 95.0, 21.0, 90.0);
        }
        press(ui, &resp);
        self.haul(&resp, || self.these(i));
        if resp.double_clicked() { o.tg.push(i); o.acts.push(Act::Open(e.path())); } else if resp.clicked() { o.tg.push(i); }
        resp.context_menu(|ui| self.row_menu(ui, i, &mut o.acts));
    }

    fn file_card(&self, ui: &mut Ui, i: usize, (w, h, pic): (f32, f32, f32), o: &mut Cards) {
        let e = &self.files[i];
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(r, 14.0, if e.sel { pick() } else { card_bg() });
        if resp.hovered() { o.hov = Some(i); }
        if resp.hovered() || e.sel {
            p.rect_stroke(r, 14.0, egui::Stroke::new(if e.sel { 2.0_f32 } else { 1.0 }, if e.sel { accent() } else { duo([200, 200, 210], [90, 90, 96]) }), egui::StrokeKind::Inside);
        }
        self.picture(ui, egui::Rect::from_min_size(r.min + egui::vec2(8.0, 8.0), egui::vec2(w - 16.0, pic - 8.0)), e, &mut o.th);
        let line = |t: String, size: f32, c: Color32, y: f32| {
            let mut j = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
            j.wrap = egui::text::TextWrapping::truncate_at_width(w - 20.0);
            let g = ui.fonts(|f| f.layout_job(j));
            p.galley(egui::pos2(r.left() + 10.0, r.top() + pic + y), g, c);
        };
        line(e.name.to_string(), 13.5, ink(), 6.0);
        line(format!("{}, {}", human(e.size), e.cat), 12.0, muted(), 25.0);
        for (k, m) in self.marks(e).into_iter().enumerate() { p.circle(egui::pos2(r.right() - 16.0 - k as f32 * 13.0, r.top() + pic - 8.0), 5.5, m, egui::Stroke::new(1.5_f32, card_bg())); }
        if let Some(t) = self.snip(e) { line(t.to_string(), 12.0, accent(), 42.0); } else { match &e.lock {
            Some(l) => line(format!("{} {}", ic::LOCK_SIMPLE, l.reason()), 12.0, locked(), 42.0),
            None => match &e.warn {
                Some(w) => line(format!("{} {w}", ic::WARNING), 12.0, muted(), 42.0),
                None => line(date(e.mtime), 12.0, muted(), 42.0),
            },
        } }
        if o.picking || resp.hovered() { paint_tick(ui, r.min + egui::vec2(20.0, 20.0), e.sel); }
        press(ui, &resp);
        self.haul(&resp, || self.these(i));
        if resp.double_clicked() { o.tg.push(i); o.acts.push(Act::Open(e.path())); } else if resp.clicked() { o.tg.push(i); }
        resp.context_menu(|ui| self.row_menu(ui, i, &mut o.acts));
        resp.on_hover_ui(|ui| { ui.set_max_width(420.0); ui.label(bold(&*e.name)); ui.label(e.dir()); });
    }

    fn grid(&mut self, ui: &mut Ui) {
        let base = [118.0, 172.0, 256.0][(self.cfg.view as usize - 1).min(2)];
        let gap = 8.0;
        let full = ui.available_width() - 12.0;
        let cols = ((full + gap) / (base + gap)).floor().max(1.0) as usize;
        let w = (full - gap * (cols as f32 - 1.0)) / cols as f32;
        let pic = w * 0.68;
        let h = pic + 66.0;
        let mut o = self.begin_cards(w * ui.ctx().pixels_per_point());
        let app = &*self;
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, app.view.len().div_ceil(cols), |ui, rows| for row in rows {
            ui.horizontal(|ui| for &i in app.view.iter().skip(row * cols).take(cols) { app.file_card(ui, i, (w, h, pic), &mut o); });
        });
        self.end_cards(ui.ctx(), o);
    }

    fn health_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let m = self.mon.get_or_insert_with(|| Monitor::start(ctx));
        m.poll();
        let Some(s) = m.now.clone() else {
            ui.vertical_centered(|ui| { ui.add_space(90.0); ui.spinner(); ui.label("Membaca kondisi laptop..."); });
            return;
        };
        let green = duo([24, 128, 56], [72, 207, 104]);
        let level = |v: f32, warn: f32, bad: f32| if v >= bad { danger() } else if v >= warn { locked() } else { green };
        let (cpu_h, ram_h) = (&m.cpu_hist, &m.ram_hist);
        let ram = s.ram_used as f32 / s.ram_total.max(1) as f32 * 100.0;
        let mut by_cpu = self.by_cpu;
        let disks = &self.disks;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let graph = |ui: &mut Ui, h: &[f32], c: Color32| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 8.0, bg());
                let x = |i: usize| r.right() - (h.len() - 1 - i) as f32 * r.width() / 59.0;
                let y = |v: f32| r.bottom() - 3.0 - v.clamp(0.0, 100.0) / 100.0 * (r.height() - 6.0);
                let pts: Vec<_> = h.iter().enumerate().map(|(i, v)| egui::pos2(x(i), y(*v))).collect();
                ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, c)));
            };
            let tile = |ui: &mut Ui, title: &str, big: String, c: Color32, sub: String, h: Option<&[f32]>| {
                card().show(ui, |ui| {
                    ui.set_min_size(egui::vec2(ui.available_width(), 148.0));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).color(muted()));
                        ui.label(bold(big).size(27.0).color(c));
                        ui.add(egui::Label::new(RichText::new(sub).size(13.0).color(muted())).truncate());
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
                        let c = if b.health.is_some_and(|h| h < 60.0) || (b.percent < 15.0 && !b.charging) { danger() } else { green };
                        tile(&mut u[2], if b.charging { "Baterai, terhubung listrik" } else { "Baterai" }, format!("{:.0}%", b.percent), c, sub, None);
                    }
                    None => tile(&mut u[2], "Baterai", "-".into(), muted(), "Tidak terbaca".into(), None),
                }
            });
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(bold("Penyimpanan"));
                match &s.drives {
                    Some(v) if !v.is_empty() => for d in v {
                        ui.horizontal(|ui| {
                            let (t, c) = match d.ok { Some(true) => ("Sehat", green), Some(false) => ("Bermasalah, segera cadangkan datamu", danger()), None => ("Status tidak diketahui", muted()) };
                            pill(ui, t, c);
                            ui.label(format!("{} {}", d.kind, d.name));
                        });
                    },
                    _ => { ui.label(RichText::new("Status SSD belum atau tidak bisa dibaca dari Windows.").color(muted())); }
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
                    for t in ["Aplikasi", "RAM", "CPU", "Proses"] { ui.label(RichText::new(t).size(13.0).color(muted())); }
                    ui.end_row();
                    for a in v.iter().take(10) {
                        ui.label(&a.0); ui.label(human(a.2)); ui.label(format!("{:.1}%", a.1).replace('.', ",")); ui.label(a.3.to_string());
                        ui.end_row();
                    }
                });
            });
            ui.label(RichText::new(format!("Laptop menyala {} jam {} menit sejak terakhir dinyalakan ulang.", s.uptime / 3600, s.uptime / 60 % 60)).size(13.0).color(muted()));
        });
        self.by_cpu = by_cpu;
    }

    /// Hitung ukuran sampah; kalau `clean`, hapus dulu kelompok yang dicentang.
    fn start_junk(&mut self, ctx: &egui::Context, what: u8) {
        let (tx, rx) = channel();
        self.junk_rx = Some(rx);
        let (on, ctx) = (self.junk_on, ctx.clone());
        std::thread::spawn(move || {
            let _com = platform::Com::new();
            let g = platform::known("Local").map(|l| junk::groups(&l)).unwrap_or_default();
            let mut done = None;
            if what == 1 {
                let run = junk::running();
                let mut t = junk::Sum::default();
                for (x, _) in g.iter().zip(on).filter(|x| x.1) {
                    let s = junk::clean(x, &run);
                    t.files += s.files;
                    t.bytes += s.bytes;
                    t.skipped += s.skipped;
                }
                done = Some(t);
            } else if what == 2 {
                platform::empty_bin();
            }
            let _ = tx.send((g.iter().map(junk::measure).collect(), done, platform::bin_size()));
            ctx.request_repaint();
        });
    }

    fn poll_junk(&mut self) {
        let Some(m) = self.junk_rx.as_ref().map(|r| r.try_recv()) else { return };
        match m {
            Ok((v, done, bin)) => {
                (self.junk, self.bin, self.junk_rx) = (v, bin, None);
                if let Some(t) = done {
                    let left = if t.skipped > 0 { format!(" {} masih dipakai, dilewati.", num(t.skipped)) } else { String::new() };
                    self.note = Some((format!("{} dibersihkan dari {} file.{left}", human(t.bytes), num(t.files)), false));
                    self.log_line(format!("Dibersihkan permanen  {}  {} file sampah", human(t.bytes), num(t.files)));
                }
                self.read_disks();
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.junk_rx = None;
                self.junk = vec![junk::Sum::default(); 4];
                self.note = Some(("Pembersihan berhenti karena kesalahan.".into(), true));
            }
            _ => {}
        }
    }

    fn log_line(&mut self, t: String) {
        self.log_lines(vec![t]);
    }

    /// Banyak baris ditulis sekali jalan; berkasnya tidak dibuka-tutup per baris.
    fn log_lines(&mut self, v: Vec<String>) {
        use std::io::Write;
        let now = chrono::Local::now().format("%d/%m/%Y %H:%M");
        let v: Vec<String> = v.into_iter().map(|t| format!("{now}  {t}")).collect();
        let _ = std::fs::create_dir_all(cfg_dir());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cfg_dir().join("riwayat.txt")) { let _ = writeln!(f, "{}", v.join("\n")); }
        self.history.splice(0..0, v.into_iter().rev());
        self.history.truncate(2000);
    }

    fn junk_section(&mut self, ui: &mut Ui) {
        if self.junk.is_empty() && self.junk_rx.is_none() { self.start_junk(&ui.ctx().clone(), 0); }
        let busy = self.junk_rx.is_some();
        let total: u64 = self.junk.iter().zip(self.junk_on).filter(|x| x.1).map(|x| x.0.bytes).sum();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold("Aman dihapus").size(17.0));
                ui.label(RichText::new("Dibuat ulang sendiri oleh Windows atau aplikasinya.").size(13.0).color(muted()));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy { ui.spinner(); ui.label(RichText::new("Menghitung...").color(muted())); }
                else if ui.add_enabled(total > 0, primary(format!("Bersihkan {}", human(total)), if total > 0 { solid() } else { fill() })).clicked() { self.junk_ask = true; }
            });
        });
        let info = junk::groups(std::path::Path::new(""));
        egui::Frame::new().fill(bg()).corner_radius(14).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            for (i, g) in info.iter().enumerate() {
                let s = self.junk.get(i).copied().unwrap_or_default();
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| {
                    if tick(ui, self.junk_on[i]).clicked() && !busy { self.junk_on[i] ^= true; }
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width() - 100.0, 40.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(g.title);
                        ui.add(egui::Label::new(RichText::new(g.about).size(12.5).color(muted())).truncate()).on_hover_text(g.about);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| { ui.label(bold(if self.junk.is_empty() { "...".into() } else { human(s.bytes) })); });
                });
            }
            if let Some((n, b)) = self.bin {
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
                    ui.label(bold(human(b)));
                    if ui.add_enabled(n > 0 && !busy, Button::new("Kosongkan")).clicked() { self.start_junk(&ui.ctx().clone(), 2); }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space(3.0);
                        ui.label("Recycle Bin");
                        ui.add(egui::Label::new(RichText::new(format!("{} item. Setelah dikosongkan tidak bisa dikembalikan.", num(n as usize))).size(12.5).color(muted())).truncate());
                    });
                });
            }
        });
        ui.add_space(10.0);
        ui.label(bold("Perlu kamu cek dulu").size(17.0));
    }

    /// 0 = baca, 1 = kembalikan yang dipilih, 2 = hapus permanen yang dipilih, 3 = kosongkan
    fn start_trash(&mut self, ctx: &egui::Context, what: u8) {
        let (tx, rx) = channel();
        self.trash_rx = Some(rx);
        let sel: Vec<_> = self.trash.iter().flatten().filter(|i| i.sel).cloned().collect();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _com = platform::Com::new();
            let (mut ok, mut bad, mut why) = (0, 0, String::new());
            for i in &sel {
                let r = match what { 1 => trash::restore(i).map(|_| ()), 2 => trash::erase(i), _ => break };
                match r {
                    Ok(()) => ok += 1,
                    Err(e) => {
                        bad += 1;
                        if why.is_empty() { why = platform::in_use(&i.data).unwrap_or_else(|| crate::why::Cause::from_io(&e)).text(); }
                    }
                }
            }
            if what == 3 { platform::empty_bin(); }
            if ok > 0 { platform::bin_changed(); }
            let left = if bad > 0 { format!(", {bad} belum bisa. {why}") } else { String::new() };
            let note = match what {
                1 => Some((format!("{ok} item dikembalikan ke tempat asalnya{left}"), bad > 0)),
                2 => Some((format!("{ok} item dihapus permanen dari Recycle Bin{left}"), bad > 0)),
                _ => None,
            };
            let _ = tx.send((trash::list(&platform::drives()), note));
            ctx.request_repaint();
        });
    }

    fn bin_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.trash.is_none() && self.trash_rx.is_none() { self.start_trash(&ctx, 0); }
        let busy = self.trash_rx.is_some();
        let Some(v) = &mut self.trash else {
            ui.vertical_centered(|ui| { ui.add_space(90.0); ui.spinner(); });
            return;
        };
        let total: u64 = v.iter().map(|i| i.size).sum();
        let (n, size) = v.iter().filter(|i| i.sel).fold((0, 0), |a, i| (a.0 + 1, a.1 + i.size));
        let mut act = None;
        ui.horizontal(|ui| {
            let mut all = n > 0 && n == v.len();
            if !v.is_empty() && tick(ui, all).on_hover_text("Pilih semua").clicked() { all = !all; v.iter_mut().for_each(|i| i.sel = all); }
            ui.label(RichText::new(if n > 0 { format!("{} dipilih, {}", num(n), human(size)) } else { format!("{} item, {}", num(v.len()), human(total)) }).color(muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy { ui.spinner(); return; }
                if n > 0 {
                    if ui.add(primary("Kembalikan", solid())).clicked() { act = Some(1); }
                    if ui.button(RichText::new("Hapus permanen").color(danger())).clicked() { self.trash_ask = true; }
                } else if ui.add_enabled(!v.is_empty(), Button::new(RichText::new("Kosongkan semua").color(danger()))).clicked() { act = Some(3); }
            });
        });
        if v.is_empty() {
            ui.vertical_centered(|ui| { ui.add_space(80.0); ui.label(bold("Recycle Bin kosong").size(18.0)); });
        }
        let cfg = &self.cfg;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 54.0, v.len(), |ui, rows| for i in &mut v[rows] {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.0), egui::Sense::click());
            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            if i.sel { p.rect_filled(r, 10.0, pick()); } else if resp.hovered() { p.rect_filled(r, 10.0, bg()); }
            p.line_segment([egui::pos2(r.left() + 82.0, r.bottom()), r.right_bottom()], egui::Stroke::new(1.0_f32, line()));
            paint_tick(ui, r.left_center() + egui::vec2(16.0, 0.0), i.sel);
            let b = egui::Rect::from_center_size(r.left_center() + egui::vec2(56.0, 0.0), egui::vec2(34.0, 34.0));
            if i.is_dir {
                seni::folder(ui, b.expand(2.0), side::AMBER);
            } else {
                let cat = category_of(&norm(&i.orig.to_string_lossy()), cfg);
                let c = cfg.categories.iter().find(|c| c.name == cat).map_or(Color32::from_rgb(142, 142, 147), |c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
                badge(ui, b, &cat, c);
            }
            let text = |t: String, size: f32, c: Color32, x: f32, y: f32, max: f32| {
                let mut l = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
                l.wrap = egui::text::TextWrapping::truncate_at_width(max);
                let g = ui.fonts(|f| f.layout_job(l));
                p.galley(egui::pos2(x, r.top() + y), g, c);
            };
            let w = r.width() - 310.0;
            text(i.name(), 14.5, ink(), r.left() + 84.0, 9.0, w);
            text(i.folder(), 12.5, muted(), r.left() + 84.0, 29.0, w);
            text(human(i.size), 14.0, ink(), r.right() - 210.0, 18.0, 90.0);
            text(date(i.deleted), 14.0, muted(), r.right() - 100.0, 18.0, 95.0);
            if resp.clicked() { i.sel = !i.sel; }
            resp.on_hover_text(format!("Asal: {}", i.orig.display()));
        });
        if let Some(a) = act { self.start_trash(&ctx, a); }
    }

    fn tips_tab(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("tips").auto_shrink(false).show(ui, |ui| {
            self.junk_section(ui);
            self.tips_list(ui);
        });
    }

    fn tips_list(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Kandidat yang sering bisa dibuang. Tidak ada yang dipilih otomatis, dan file terkunci tidak masuk hitungan.").color(muted()));
        ui.add_space(6.0);
        let mut go = None;
        ui.vertical(|ui| for (i, t) in TIPS.iter().enumerate().take(SHOTS) {
            let (n, size) = self.tips.get(i).copied().unwrap_or_default();
            egui::Frame::new().fill(bg()).corner_radius(14).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 70.0), Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(n > 0, primary("Lihat", if n > 0 { solid() } else { fill() })).clicked() { go = Some(i); }
                    ui.label(bold(if n > 0 { human(size) } else { "Bersih".into() }).size(17.0));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.label(bold(t.0));
                        ui.add(egui::Label::new(RichText::new(t.1).color(muted()).size(13.0)).wrap());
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
        let mut sim = self.more.sim;
        ui.horizontal(|ui| {
            if segmented(ui, &mut sim, &[(false, "Sama persis"), (true, "Mirip")], 100.0) { self.more.sim = sim; self.stale = true; self.data = true; }
            if ui.add_enabled(idle && !self.files.is_empty(), primary(if sim { "Cari yang mirip" } else { "Cari duplikat" }, solid())).clicked() {
                if sim { self.start_similar(ctx) } else { self.start_dups(ctx) }
            }
            let has = !self.dup_rows.is_empty();
            let (t, tip) = if sim { ("Pilih yang lebih kecil", "Yang disisakan: file terbesar di tiap kelompok, biasanya kualitasnya paling bagus") }
                else { ("Pilih salinannya, sisakan satu", "Yang disisakan: file yang terkunci, atau yang paling lama") };
            if ui.add_enabled(idle && has, Button::new(t)).on_hover_text(tip).clicked() {
                let mut groups: Vec<Vec<usize>> = vec![];
                for r in &self.dup_rows { match r { Err(_) => groups.push(vec![]), Ok(i) => groups.last_mut().unwrap().push(*i) } }
                for mut v in groups {
                    if !sim { v.sort_by_key(|&i| (self.files[i].lock.is_none(), self.files[i].mtime, self.files[i].name.len())); }
                    else { v.sort_by_key(|&i| (self.files[i].lock.is_none(), std::cmp::Reverse(self.files[i].size))); }
                    for (k, &i) in v.iter().enumerate() { self.files[i].sel = k > 0 && self.files[i].lock.is_none(); }
                }
                self.stale = true;
            }
        });
        let found = if sim { &self.more.similar } else { &self.dups };
        let Some(d) = found else {
            ui.add(egui::Label::new(RichText::new(if self.files.is_empty() { "Pindai folder dulu di halaman File." }
                else if sim { "Mencari foto dan video yang tampak sama walaupun ukuran atau namanya beda, misalnya hasil kirim WhatsApp atau ekspor ulang." }
                else { "Mencari file yang isinya sama persis, walaupun namanya beda. File di bawah 4 KB dilewati karena hampir tidak memakan tempat." }).color(muted())).wrap());
            return;
        };
        if d.is_empty() { ui.label(if sim { "Tidak ada foto atau video yang mirip." } else { "Tidak ada file yang isinya sama." }); return; }
        if sim { ui.label(RichText::new("Mirip belum tentu sama. Lihat dulu dengan spasi sebelum menghapus.").color(locked())); }
        self.thumbs.set_px(44.0 * ui.ctx().pixels_per_point());
        let mut th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        let mut hov = None;
        let rows = &self.dup_rows;
        let mut tg = vec![];
        let mut acts = vec![];
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 46.0, rows.len(), |ui, range| {
            for r in &rows[range] {
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| match r {
                    Err((n, s)) => { ui.label(bold(if sim { format!("{n} file mirip") } else { format!("{n} file sama, masing-masing {}", human(*s)) })); }
                    Ok(i) => {
                        let e = &self.files[*i];
                        if tick(ui, e.sel).clicked() { tg.push(*i); }
                        let (q, _) = ui.allocate_exact_size(egui::vec2(56.0, 42.0), egui::Sense::hover());
                        self.picture(ui, q, e, &mut th);
                        let w = (ui.available_width() - 330.0).max(150.0);
                        let l = ui.allocate_ui_with_layout(egui::vec2(w, 24.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(w);
                            ui.add(egui::Label::new(e.path().to_string_lossy()).truncate().sense(egui::Sense::click()))
                        }).inner;
                        if l.hovered() || ui.rect_contains_pointer(q) { hov = Some(*i); }
                        if l.double_clicked() { acts.push(Act::Open(e.path())); }
                        l.context_menu(|ui| self.row_menu(ui, *i, &mut acts));
                        ui.label(human(e.size));
                        ui.label(RichText::new(date(e.mtime)).color(muted()));
                        self.status(ui, e);
                    }
                });
            }
        });
        self.thumbs = th;
        if hov.is_some() { self.more.hover = hov; }
        for i in tg { self.files[i].sel ^= true; self.stale = true; }
        { let ctx = ui.ctx().clone(); for a in acts { self.apply(&ctx, a); } }
    }

    fn cats_tab(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Kata di nama file diperiksa lebih dulu, baru jenis filenya. Kalau cocok dengan lebih dari satu, yang paling atas menang.").color(muted()));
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
                    let r2 = ui.add_sized([270.0, 30.0], egui::TextEdit::singleline(&mut e.1).margin(m).hint_text(RichText::new("contoh: pdf docx").color(muted())));
                    let r3 = ui.add_sized([190.0, 30.0], egui::TextEdit::singleline(&mut e.2).margin(m).hint_text(RichText::new("contoh: tugas, laporan").color(muted())));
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
ui.label("Hanya yang kalau hilang mengganggu laptop: folder Windows, Program Files, AppData, folder pengaturan yang diawali titik, driver, dan file sistem. Bagian ini tidak bisa dimatikan.");
            ui.label("File yang kamu pilih selalu masuk Recycle Bin; kalau tidak bisa, file itu tidak dihapus. Hanya cache dan file sementara di Saran yang dihapus permanen.");
            ui.add_space(10.0);

            dirty |= self.low_rules(ui);
            ui.label(bold("File dan folder yang kamu pakai").size(16.0));
            let mut rm = None;
            for (dir, n) in self.cfg.in_use_folders.iter().map(|x| (true, x)).chain(self.cfg.in_use_files.iter().map(|x| (false, x))) {
                ui.horizontal(|ui| {
                    if ui.button("Lepas").clicked() { rm = Some((dir, n.clone())); }
                    ui.label(format!("{} {n}", if dir { "Folder" } else { "File" }));
                });
            }
            if self.cfg.in_use_files.is_empty() && self.cfg.in_use_folders.is_empty() {
                ui.label(RichText::new("Belum ada. Klik kanan file di tab File, atau tambah folder di sini.").color(muted()));
            }
            if let Some((d, n)) = rm {
                if d { self.cfg.in_use_folders.remove(&n) } else { self.cfg.in_use_files.remove(&n) };
                dirty = true;
            }
            if ui.button("+ Kunci folder...").clicked() {
                self.ask_folder(&ui.ctx().clone(), 1, "Pilih folder yang mau dikunci");
            }
            ui.add_space(10.0);

            ui.label(bold("Dokumen penting: nama file mengandung").size(16.0));
            dirty |= chips(ui, &mut self.cfg.keep_words, "");
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_word).hint_text(RichText::new("contoh: kontrak").color(muted())).desired_width(180.0).margin(egui::vec2(8.0, 5.0)));
                if ui.button("Tambah kata").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    for w in parse_words(&std::mem::take(&mut self.new_word)) { if !self.cfg.keep_words.contains(&w) { self.cfg.keep_words.push(w); dirty = true; } }
                }
            });
            ui.add_space(10.0);

            ui.label(bold("Dokumen penting: jenis file").size(16.0));
            dirty |= chips(ui, &mut self.cfg.keep_exts, ".");
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_ext).hint_text(RichText::new("contoh: psd").color(muted())).desired_width(180.0).margin(egui::vec2(8.0, 5.0)));
                if ui.button("Tambah jenis").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    for w in parse_exts(&std::mem::take(&mut self.new_ext)) { if !self.cfg.keep_exts.contains(&w) { self.cfg.keep_exts.push(w); dirty = true; } }
                }
            });
            ui.add_space(10.0);

            ui.label(bold("Kunci penuh").size(16.0));
            ui.label(RichText::new("Kalau mati, file ini tetap bisa dihapus dan hanya diberi peringatan.").color(muted()));
            dirty |= toggle(ui, &mut self.cfg.lock_docs, "Dokumen penting");
            dirty |= toggle(ui, &mut self.cfg.lock_apps, "Bagian dari aplikasi");
            dirty |= toggle(ui, &mut self.cfg.lock_projects, "Bagian dari proyek kode");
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
            if ui.button("Buka Recycle Bin").clicked() { self.tab = Tab::Bin; }
            ui.label(RichText::new("Untuk mengembalikan file: klik kanan di Recycle Bin, lalu pilih Restore.").color(muted()));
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
            if sel.is_empty() {
                return;
            }
            let lock = sel.len() - free.len();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!free.is_empty(), primary(format!("Hapus {} file ({})...", num(free.len()), human(size)), danger())).clicked() {
                    self.confirm = Some(free.iter().map(|&i| { let e = &self.files[i]; Job { warn: e.warn.clone(), path: e.path(), size: e.size, mtime: e.mtime } }).collect());
                }
                if ui.add_enabled(!free.is_empty(), Button::new("Pindahkan...")).clicked() {
                    self.more.bag = self.units();
                    self.ask_folder(&ui.ctx().clone(), 2, "Pindahkan ke folder");
                }
                if ui.button("Salin...").clicked() { self.more.bag = self.units(); self.ask_folder(&ui.ctx().clone(), 3, "Salin ke folder"); }
                ui.menu_button("Lainnya", |ui| {
                    if let [i] = sel[..] { if ui.button("Ganti nama (F2)").clicked() { acts.push(Act::Rename(i)); ui.close_menu(); } }
                    if ui.button("Tandai Dipakai").clicked() { acts.push(Act::Use(sel.clone(), true)); ui.close_menu(); }
                    if ui.button("Jadikan ZIP").clicked() { acts.push(Act::Zip(self.units())); ui.close_menu(); }
                    ui.menu_button("Label", |ui| self.label_menu(ui, &sel, &mut acts));
                    ui.menu_button("Ubah kategori", |ui| self.cat_menu(ui, &sel, &mut acts));
                });
                if ui.button("Batal pilih").clicked() { for e in &mut self.files { e.sel = false; } self.stale = true; }
                // Keterangannya memakai sisa tempat, jadi tidak pernah tertimpa tombol.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(bold(format!("{} file dipilih", num(sel.len())))).truncate());
                    let shown = if self.tab == Tab::Files { self.view.iter().filter(|&&i| self.files[i].sel).count() } else { sel.len() };
                    let mut note = vec![];
                    if shown < sel.len() { note.push(format!("{} tidak tampil", num(sel.len() - shown))); }
                    if lock > 0 { note.push(format!("{} terkunci", num(lock))); }
                    if !note.is_empty() { ui.add(egui::Label::new(RichText::new(note.join(", ")).color(locked())).truncate()); }
                });
            });
        });
        { let ctx = ui.ctx().clone(); for a in acts { self.apply(&ctx, a); } }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(jobs) = &self.confirm {
            // Ringkasannya dihitung sekali per daftar, bukan di setiap gambar layar.
            if self.more.sum.as_ref().is_none_or(|s| s.jobs != (jobs.len(), jobs.as_ptr() as usize)) {
                let picked: std::collections::HashSet<String> = jobs.iter().map(|j| norm_path(&j.path)).collect();
                self.more.sum = Some(more::Summary {
                    jobs: (jobs.len(), jobs.as_ptr() as usize),
                    total: jobs.iter().map(|j| j.size).sum(),
                    onedrive: picked.iter().filter(|n| n.split('/').any(|p| p.starts_with("onedrive"))).count(),
                    wiped: self.dups.iter().chain(&self.more.similar).flatten().filter(|g| g.iter().all(|n| picked.contains(n))).count() + self.twin_wiped(&picked),
                    warned: jobs.iter().filter(|j| j.warn.is_some()).count(),
                    lines: more::warnings(jobs),
                    hidden: if self.tab == Tab::Files && jobs.len() > 1 { let v: std::collections::HashSet<String> = self.view.iter().map(|&i| self.files[i].n()).collect(); picked.iter().filter(|p| !v.contains(*p)).count() } else { 0 },
                });
            }
            let sum = self.more.sum.as_ref().unwrap();
            let (total, od, wiped, warned, hidden) = (sum.total, sum.onedrive, sum.wiped, sum.warned, sum.hidden);
            let (mut go, mut no, mut skip, mut seen) = (false, false, false, false);
            egui::Modal::new("confirm".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                let one = jobs.len() == 1;
                ui.set_width(if one { 420.0 } else { 560.0 });
                if one {
                    ui.heading("Hapus file ini?");
                    ui.add(egui::Label::new(bold(jobs[0].path.file_name().unwrap_or_default().to_string_lossy())).truncate()).on_hover_text(jobs[0].path.to_string_lossy());
                } else { ui.heading(format!("Hapus {} file?", num(jobs.len()))); }
                ui.add(egui::Label::new(RichText::new(format!("{}. Masuk Recycle Bin dulu, jadi masih bisa dikembalikan.", human(total))).color(muted())).wrap());
                if od > 0 { ui.label(RichText::new(format!("{od} file ada di OneDrive, jadi ikut terhapus di perangkatmu yang lain.")).color(danger())); }
                if hidden > 0 { ui.add(egui::Label::new(bold(format!("{} file di antaranya tidak tampil di daftar yang sedang kamu lihat.", num(hidden))).color(danger())).wrap()); }
                for w in &sum.lines { ui.label(RichText::new(w).color(locked())); }
                if wiped > 0 { ui.label(RichText::new(format!("{wiped} kelompok duplikat terpilih semua, tidak ada salinan yang tersisa.")).color(danger())); }
                if !one {
                ui.separator();
                egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show_rows(ui, 24.0, jobs.len(), |ui, r| {
                    for j in &jobs[r] { ui.horizontal(|ui| {
                        ui.add_sized([80.0, 20.0], egui::Label::new(human(j.size)));
                        ui.add(egui::Label::new(j.path.to_string_lossy()).truncate()).on_hover_text(j.path.to_string_lossy());
                    }); }
                });
                ui.separator();
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Hapus", danger())).clicked();
                    if warned > 0 && warned < jobs.len() { skip = ui.button("Lewati yang berperingatan").clicked(); }
                    if hidden > 0 && hidden < jobs.len() { seen = ui.button("Yang tampil saja").clicked(); }
                    no = ui.button("Batal").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if seen { let v: std::collections::HashSet<String> = self.view.iter().map(|&i| self.files[i].n()).collect(); if let Some(j) = &mut self.confirm { j.retain(|x| v.contains(&norm_path(&x.path))); } }
            else if skip { if let Some(j) = &mut self.confirm { j.retain(|x| x.warn.is_none()); } }
            else if go { let j = self.confirm.take().unwrap(); self.start_delete(ctx, j); } else if no { self.confirm = None; }
        }
        if self.trash_ask {
            let (mut go, mut no) = (false, false);
            let (n, size) = self.trash.iter().flatten().filter(|i| i.sel).fold((0, 0), |a, i| (a.0 + 1, a.1 + i.size));
            egui::Modal::new("trash".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.heading(format!("Hapus {} item selamanya?", num(n)));
                ui.add(egui::Label::new(format!("{} akan lega. Setelah ini tidak bisa dikembalikan.", human(size))).wrap());
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Hapus permanen", danger())).clicked();
                    no = ui.button("Batal").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if go { self.start_trash(ctx, 2); }
            if go || no { self.trash_ask = false; }
        }
        if self.junk_ask {
            let (mut go, mut no) = (false, false);
            let total: u64 = self.junk.iter().zip(self.junk_on).filter(|x| x.1).map(|x| x.0.bytes).sum();
            egui::Modal::new("junk".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.heading(format!("Bersihkan {}?", human(total)));
                ui.add(egui::Label::new("Khusus cache dan file sementara, penghapusannya permanen dan tidak lewat Recycle Bin, supaya ruangnya langsung lega. Browser yang sedang terbuka dan file yang sedang dipakai dilewati.").wrap());
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Bersihkan", danger())).clicked();
                    no = ui.button("Batal").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
            if go { self.start_junk(ctx, 1); }
            if go || no { self.junk_ask = false; }
        }
        if let Some(r) = &self.report {
            let ok: Vec<_> = r.iter().filter(|x| x.2.is_ok()).collect();
            let bad: Vec<_> = r.iter().filter_map(|x| x.2.as_ref().err().map(|e| (&x.0, e))).collect();
            let mut close = false;
            egui::Modal::new("report".into()).frame(egui::Frame::popup(&ctx.style()).corner_radius(14).inner_margin(22)).show(ctx, |ui| {
                ui.set_width(560.0);
                if ok.is_empty() { ui.heading(if self.more.report_moved { "Belum ada yang berubah" } else { "Belum ada yang terhapus" }); } else {
                    ui.heading(format!("{} {}", num(ok.len()), if self.more.report_moved { "item dipindahkan" } else { "file masuk Recycle Bin" }));
                    if !self.more.report_moved { ui.label(human(ok.iter().map(|x| x.1).sum())); }
                }
                if !bad.is_empty() {
                    ui.label(RichText::new(format!("{} dilewati dan masih ada di tempatnya:", bad.len())).color(locked()));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| for (p, e) in bad.iter().take(300) {
                        ui.add(egui::Label::new(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())).wrap());
                    });
                }
                ui.horizontal(|ui| {
                    close = ui.add(primary("Oke", solid())).clicked();
                    if !self.more.report_moved && ui.button("Buka Recycle Bin").clicked() { self.tab = Tab::Bin; }
                });
            });
            if close { self.report = None; }
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) { self.more.wheel.feed(ctx, raw); }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.tab_keep();
        // Pengaturan yang tadi tidak terbaca jangan ditimpa diam-diam.
        if self.cfg_ok { self.save(); }
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let _beat = more::Beat::new(self.tab as usize);
        sharp(ctx, true);
        // Esc menutup menu klik kanan dulu, bukan langsung mundur dari foldernya.
        if ctx.is_context_menu_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::menu::BarState::default().store(ctx, egui::Id::new("__egui::context_menu"));
        }
        let now = (self.cfg.theme, ctx.system_theme());
        if now != self.theme { self.theme = now; apply_theme(ctx, now.0); }
        self.tab_part();
        self.poll();
        self.poll_junk();
        self.poll_more();
        self.clean_poll();
        self.preview_keys(ctx);
        self.tab_keys(ctx);
        self.live_tick(ctx);
        self.deep_tick(ctx);
        self.phone_poll(ctx);
        if std::mem::take(&mut self.more.scanned) { self.tidy_auto(ctx); }
        if !self.more.busy_window() && !ctx.wants_keyboard_input() && self.confirm.is_none() && self.report.is_none() && !self.deleting && self.tab == Tab::Files {
            let (f2, f5, del) = ctx.input(|i| (i.key_pressed(egui::Key::F2), i.key_pressed(egui::Key::F5), i.key_pressed(egui::Key::Delete)));
            let mut pick: Vec<usize> = if f2 || del { (0..self.files.len()).filter(|&i| self.files[i].sel).collect() } else { vec![] };
            // Tidak ada yang dipilih: pakai file yang sedang ditunjuk.
            if pick.is_empty() && (f2 || del) { pick.extend(self.more.last.filter(|&i| i < self.files.len())); }
            self.clip_keys(ctx);
            if f2 { if let [i] = pick[..] { self.ask_rename(i); } }
            if f5 { self.start_scan(ctx); }
            if del && self.rx.is_none() {
                let v: Vec<Job> = pick.iter().map(|&i| &self.files[i]).filter(|e| e.lock.is_none()).map(|e| Job { warn: e.warn.clone(), path: e.path(), size: e.size, mtime: e.mtime }).collect();
                if !v.is_empty() { self.confirm = Some(v); }
            }
        }
        if self.tab != Tab::Bin && self.trash_rx.is_none() { self.trash = None; }
        match self.trash_rx.as_ref().map(|r| r.try_recv()) {
            Some(Ok((v, note))) => {
                (self.trash, self.trash_rx) = (Some(v), None);
                if let Some((t, bad)) = note {
                    self.log_line(t.clone());
                    self.note = Some((t, bad));
                    self.bin = None;
                    self.junk.clear();
                }
                self.read_disks();
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                (self.trash, self.trash_rx) = (Some(vec![]), None);
                self.note = Some(("Recycle Bin tidak bisa dibaca.".into(), true));
            }
            _ => {}
        }
        // Pemantau hanya hidup selama tabnya dibuka.
        if self.tab != Tab::Health { self.mon = None; }
        if self.tab != Tab::Apps { self.more.apps_old = true; }
        if std::mem::take(&mut self.first) {
            if self.cfg.folders.is_empty() { self.add_drives(); }
            self.load_index(ctx);
            platform::refresh_icons();
            more::watch();
            self.start_scan(ctx);
        }
        let changed = self.stale || self.data;
        self.refresh();
        // Jangan tutup di tengah penghapusan, supaya riwayatnya tetap tercatat.
        if self.more.phone.working() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.more.phone.halt();
            self.more.toast = more::Toast::new("Menyelesaikan file yang sedang dikirim dari HP, tutup lagi sebentar".into(), vec![]);
        }
        if (self.deleting || self.more.clean.as_ref().is_some_and(|c| c.busy())) && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.cancel.store(true, Ordering::Relaxed);
        }
        // Saat layar penuh hanya videonya yang digambar, jadi lebih ringan juga.
        if self.screen_mode(ctx) { return if self.more.clean.is_some() { self.clean_view(ctx) } else { self.preview_modal(ctx) }; }
        let frame = egui::Frame::new().fill(bg());
        self.thumbs.begin(ctx);
        egui::SidePanel::left("side").exact_width(256.0).resizable(false).show_separator_line(true)
            .frame(frame.fill(side()).inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| self.sidebar(ui, ctx));
        egui::TopBottomPanel::top("tabs").show_separator_line(false).frame(frame.inner_margin(egui::Margin { left: 16, right: 16, top: if matches!(self.tab, Tab::Files | Tab::Phone | Tab::Home) && self.installed { 2 } else { 12 }, bottom: 0 })).show(ctx, |ui| {
            let m = ui.max_rect();
            drag_area(ui, egui::Rect::from_min_max(egui::pos2(m.left(), m.top() - 14.0), egui::pos2(m.right(), m.top() + 40.0)), "seret");
            if !self.installed && !self.hide_install {
                egui::Frame::new().fill(tint(accent(), 0.1)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| ui.horizontal(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(if self.older { "Versi yang terpasang bisa diperbarui dengan yang ini." } else { "Rapiin belum terpasang di laptop ini." });
                    if ui.add(primary(if self.older { "Perbarui" } else { "Pasang" }, solid())).on_hover_text("Menyalin Rapiin ke folder aplikasi akunmu dan membuat pintasan di Desktop dan Start Menu").clicked() {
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
            self.low_banner(ui);
            if !self.cfg_ok {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Pengaturan lama tidak terbaca, jadi tanda Dipakai buatanmu hilang. Atur ulang sebelum menghapus file.").color(danger()));
                    if ui.button("Mengerti").clicked() { self.cfg_ok = true; }
                });
            }
            if !matches!(self.tab, Tab::Files | Tab::Phone | Tab::Home) { ui.label(bold(title(self.tab)).size(28.0)); }
        });
        // Memeriksa ratusan ribu file di tiap gambar membuat guliran berat. Pilihan hanya berubah setelah klik, tombol, atau daftar baru.
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released() || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))) { self.more.poked = 4; }
        if self.more.poked > 0 || changed || now - self.more.picked_at > 0.4 {
            self.more.poked = self.more.poked.saturating_sub(1);
            (self.more.picking, self.more.picked_at) = (self.files.iter().any(|e| e.sel), now);
        }
        let any = matches!(self.tab, Tab::Files | Tab::Dups) && self.more.picking;
        if !any { self.more.picked = None; }
        let ripe = any && now - *self.more.picked.get_or_insert(now) > 0.35;
        if any && !ripe { ctx.request_repaint_after(std::time::Duration::from_millis(360)); }
        // Selagi bekerja bar ini disembunyikan; tandanya cukup satu, yaitu kotak melayang atau tombol pindai di kiri.
        let show = ripe && self.rx.is_none() && !self.deleting;
        if show {
            egui::TopBottomPanel::bottom("bottom").show_separator_line(false).frame(frame.fill(card_bg()).inner_margin(egui::Margin::symmetric(16, 10))).show(ctx, |ui| {
                self.bottom(ui);
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg()).inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 10 })).show(ctx, |ui| {
            // Selama menghapus, daftar dan aturan dibekukan.
            if self.deleting {
                let was = ui.opacity();
                ui.disable();
                // Hapus yang cepat jangan membuat halamannya berkedip redup.
                if self.more.since.is_some_and(|t| t.elapsed().as_millis() < 500) { ui.set_opacity(was); }
            }
            match self.tab {
                Tab::Files | Tab::Phone | Tab::Home if self.more.pair.is_some() => self.pair_page(ui),
                Tab::Files => self.files_tab(ui),
                Tab::Phone => self.phone_page(ui),
                Tab::Home => self.home_page(ui),
                Tab::Health => self.health_tab(ui),
                t => { card().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    match t {
                        Tab::Tips => self.tips_tab(ui),
                        Tab::Bin => self.bin_tab(ui),
                        Tab::Projects => self.projects_tab(ui),
                        Tab::Apps => self.apps_tab(ui),
                        Tab::Dups => self.dups_tab(ui, ctx),
                        Tab::Cats => self.cats_tab(ui),
                        Tab::Map => self.map_tab(ui),
                        Tab::Rules => self.rules_tab(ui),
                        _ => self.history_tab(ui),
                    }
                }); }
            }
        });
        self.thumbs.end();
        self.drag_tick(ctx);
        self.more_dialogs(ctx);
        self.dialogs(ctx);
        self.toast(ctx, if show || (self.tab == Tab::Phone && self.more.phone.choosing()) { 56.0 } else { 0.0 });
        resize_edges(ctx);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tangkapan_layar() {
        for n in ["c:/users/a/pictures/screenshots/x.png", "c:/a/screenshot 2026-12-25 120100.png", "c:/a/onedrive/tangkapan layar/1.jpg", "c:/a/screenshot_20261225.jpg"] { assert!(super::is_shot(n), "{n}"); }
        for n in ["c:/a/foto.png", "c:/screenshots/lama/foto.png", "c:/a/screenshots/catatan.txt", "c:/a/my screenshot.png"] { assert!(!super::is_shot(n), "{n}"); }
    }
}
