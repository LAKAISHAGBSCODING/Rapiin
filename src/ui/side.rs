//! Menu kiri: folder yang disematkan, pohon folder, drive, dan satu tombol untuk semua alat.

use super::*;
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::Sender;

pub const AMBER: Color32 = Color32::from_rgb(255, 190, 60);
/// Alamat, dan punya subfolder atau tidak
pub type Dirs = Vec<(PathBuf, bool)>;

pub struct Side {
    /// Subfolder yang sudah dibaca; None = sedang dibaca
    kids: HashMap<PathBuf, Option<Dirs>>,
    open: HashSet<PathBuf>,
    /// Folder yang terakhir dibuka di daftar
    at: Option<PathBuf>,
    tx: Sender<(PathBuf, Dirs)>,
    rx: Receiver<(PathBuf, Dirs)>,
    drives: Vec<PathBuf>,
    drives_rx: Option<Receiver<Vec<PathBuf>>>,
    known: Vec<(PathBuf, &'static str, Color32)>,
    by_dir: Vec<(Arc<Path>, u64)>,
    sizes: HashMap<PathBuf, u64>,
    pub panel: bool,
    pub places: bool,
}

#[derive(Default)]
struct Picks { go: Option<Vec<PathBuf>>, fold: Option<PathBuf>, pin: Option<PathBuf>, shift: Option<(usize, i32)>, tab: Option<PathBuf>, twin: Option<Vec<PathBuf>>, act: Option<Act> }

const KNOWN: [(&str, &str, Color32); 6] = [
    ("Desktop", fi::DESKTOP, Color32::from_rgb(48, 176, 199)), ("Downloads", fi::DOWNLOAD_SIMPLE, Color32::from_rgb(52, 199, 89)), ("Documents", fi::FILE_TEXT, Color32::from_rgb(90, 140, 255)),
    ("Pictures", fi::IMAGE, Color32::from_rgb(50, 173, 230)), ("Videos", fi::VIDEO_CAMERA, Color32::from_rgb(175, 82, 222)), ("Music", fi::MUSIC_NOTES, Color32::from_rgb(255, 69, 110)),
];

/// Semua halaman selain File, dikelompokkan di panel Alat.
const TOOLS: [(&str, &[(Tab, &str, &str, Color32)]); 3] = [
    ("Bersih-bersih", &[
        (Tab::Tips, fi::SPARKLE, "Saran", Color32::from_rgb(255, 159, 10)), (Tab::Dups, fi::COPY, "Duplikat", Color32::from_rgb(0, 122, 255)),
        (Tab::Bin, fi::TRASH, "Recycle Bin", Color32::from_rgb(142, 142, 147)), (Tab::Projects, fi::CODE, "Proyek kode", Color32::from_rgb(88, 86, 214)),
    ]),
    ("Ruang dan laptop", &[(Tab::Map, fi::CHART_PIE_SLICE, "Peta ruang", Color32::from_rgb(255, 159, 10)), (Tab::Health, fi::LAPTOP, "Kesehatan", Color32::from_rgb(52, 199, 89)), (Tab::Apps, fi::APP_WINDOW, "Aplikasi", Color32::from_rgb(50, 173, 230))]),
    ("Atur", &[
        (Tab::Cats, fi::TAG, "Kategori", Color32::from_rgb(255, 69, 110)), (Tab::Rules, fi::SHIELD_CHECK, "Aturan", Color32::from_rgb(48, 176, 199)), (Tab::History, fi::CLOCK_COUNTER_CLOCKWISE, "Riwayat", Color32::from_rgb(162, 132, 94)),
    ]),
];

fn label(p: &Path) -> String {
    p.file_name().map_or_else(|| format!("Drive {}", p.display().to_string().trim_end_matches('\\')), |n| n.to_string_lossy().into_owned())
}

impl Side {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let known = KNOWN.iter().filter_map(|(k, i, c)| Some((platform::known(k)?, *i, *c))).collect();
        Side { kids: HashMap::new(), open: HashSet::new(), at: None, tx, rx, drives: vec![], drives_rx: None, known, by_dir: vec![], sizes: HashMap::new(), panel: false, places: false }
    }
    /// Dipanggil saat daftar file berubah.
    pub fn renew(&mut self, files: &[Entry]) {
        let mut m: HashMap<*const u8, (Arc<Path>, u64)> = HashMap::new();
        for e in files { m.entry(Arc::as_ptr(&e.folder) as *const u8).or_insert_with(|| (e.folder.clone(), 0)).1 += e.size; }
        self.by_dir = m.into_values().collect();
        self.sizes.clear();
    }
    fn size(&mut self, p: &Path) -> u64 {
        if let Some(s) = self.sizes.get(p) { return *s; }
        let s = self.by_dir.iter().filter(|d| d.0.starts_with(p)).map(|d| d.1).sum();
        self.sizes.insert(p.into(), s);
        s
    }
    /// Dibaca di belakang supaya drive yang lambat tidak menahan tampilan.
    fn load(&mut self, ctx: &egui::Context, p: &Path) {
        self.kids.entry(p.into()).or_insert(None);
        let (tx, c, p) = (self.tx.clone(), ctx.clone(), p.to_path_buf());
        std::thread::spawn(move || {
            let sub = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !platform::hidden(e)).map(|e| e.path()).collect::<Vec<_>>();
            let mut v: Dirs = sub(&p).into_iter().map(|d| { let more = !sub(&d).is_empty(); (d, more) }).collect();
            v.sort_by_cached_key(|x| label(&x.0).to_lowercase());
            let _ = tx.send((p, v));
            c.request_repaint();
        });
    }
    /// Subfolder dari folder yang sedang dibuka, dibaca ulang tiap kali foldernya dibuka.
    pub fn list(&mut self, ctx: &egui::Context, p: &Path) -> Option<Dirs> {
        if self.at.as_deref() != Some(p) { self.at = Some(p.into()); self.load(ctx, p); }
        self.kids.get(p).cloned().flatten()
    }
    /// Baca ulang kalau foldernya sedang dipakai di tampilan.
    pub fn again(&mut self, ctx: &egui::Context, p: &Path) { if self.kids.contains_key(p) { self.load(ctx, p); } }
    pub fn drives(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        self.drives_rx = Some(rx);
        let c = ctx.clone();
        std::thread::spawn(move || { let _ = tx.send(platform::all_drives()); c.request_repaint(); });
    }
}

impl App {
    /// Buka folder di halaman File. `chain` = dari folder teratas sampai yang dituju.
    pub fn go_folder(&mut self, ctx: &egui::Context, chain: Vec<PathBuf>) {
        let Some(p) = chain.last().cloned() else { return };
        self.tab = Tab::Files;
        (self.cat, self.tip, self.show, self.min_mb, self.min_age) = (None, None, Show::All, 0.0, 0);
        self.label = None;
        self.search.clear();
        self.scope = (None, None);
        // Seperti pengelola file lain, pilihan tidak terbawa ke folder berikutnya.
        for e in &mut self.files { e.sel = false; }
        (self.cfg.by_folder, self.cfg.flat) = (true, false);
        self.inside = chain.iter().map(|p| p.as_path().into()).collect();
        (self.entered, self.stale) = (false, true);
        // Flashdisk atau folder yang belum pernah dipindai: masukkan lalu baca sekarang.
        let n = norm_path(&p);
        if !self.cfg.folders.iter().any(|f| inside(&n, &norm(f))) && system_dir(&n, &self.sys).is_none() {
            self.add_folder(p);
            self.start_scan(ctx);
        }
    }

    /// Beranda: semua tempat yang bisa dibuka, dalam satu halaman.
    pub fn home_page(&mut self, ui: &mut Ui) {
        if !self.more.barred { self.tab_bar(ui); }
        if self.tab != Tab::Home { return; }
        enum Go { All, Shots, Phone(crate::hp::Thing), Dir(PathBuf) }
        struct Spot { go: Go, icon: &'static str, color: Color32, name: String, info: String, room: Option<(u64, u64)> }
        const GREY: Color32 = Color32::from_rgb(142, 142, 147);
        let side = &mut self.more.side;
        let usb: Vec<PathBuf> = side.drives.iter().filter(|d| platform::removable(d)).cloned().collect();
        let disks = &self.disks;
        let disk = |d: &PathBuf| Spot { go: Go::Dir(d.clone()), icon: if platform::removable(d) { fi::USB } else { fi::HARD_DRIVE }, color: GREY, name: label(d), info: String::new(), room: disks.iter().find(|x| norm(&x.0) == norm_path(d)).map(|x| (x.1, x.2)) };
        let mut link: Vec<Spot> = self.more.phone.list.iter().map(|x| Spot { name: x.name.clone(), info: "HP tersambung".into(), room: self.more.phone.room(&x.name), go: Go::Phone(x.clone()), icon: fi::DEVICE_MOBILE, color: Color32::from_rgb(52, 199, 89) }).collect();
        link.extend(usb.iter().map(&disk));
        let shots = self.tips.get(SHOTS).copied().unwrap_or_default();
        let mut dirs = vec![
            Spot { go: Go::All, icon: fi::FILES, color: Color32::from_rgb(0, 122, 255), name: "Semua file".into(), info: format!("{} file, {}", num(self.all.0), human(self.all.1)), room: None },
            Spot { go: Go::Shots, icon: fi::CAMERA, color: Color32::from_rgb(255, 159, 10), name: "Screenshot".into(), info: format!("{} file, {}", num(shots.0), human(shots.1)), room: None },
        ];
        for p in self.cfg.pins.iter().map(PathBuf::from) {
            let (icon, color) = side.known.iter().find(|k| k.0 == p).map_or((fi::FOLDER, AMBER), |k| (k.1, k.2));
            let size = side.size(&p);
            dirs.push(Spot { name: label(&p), info: if size > 0 { human(size) } else { "Kosong".into() }, go: Go::Dir(p), icon, color, room: None });
        }
        let drives: Vec<Spot> = side.drives.iter().filter(|d| !platform::removable(d)).map(&disk).collect();
        let (mut hit, mut fresh, mut land) = (None, false, None);
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().id_salt("beranda").auto_shrink(false).show(ui, |ui| {
            for (title, list) in [("Terhubung", link), ("Folder", dirs), ("Drive", drives)] {
                if list.is_empty() { continue; }
                ui.add_space(8.0);
                ui.label(bold(title).size(15.0));
                ui.add_space(2.0);
                let full = ui.available_width() - 12.0;
                let cols = (full / 210.0).floor().max(1.0) as usize;
                let w = (full - 8.0 * (cols - 1) as f32) / cols as f32;
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                let mut list = list.into_iter().peekable();
                while list.peek().is_some() {
                    ui.horizontal(|ui| for x in list.by_ref().take(cols) {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 66.0), egui::Sense::click());
                        ui.painter().rect_filled(r, 14.0, card_bg());
                        if resp.hovered() { ui.painter().rect_stroke(r, 14.0, egui::Stroke::new(1.0_f32, duo([200, 200, 210], [90, 90, 96])), egui::StrokeKind::Inside); }
                        let b = egui::Rect::from_center_size(egui::pos2(r.left() + 32.0, r.center().y), egui::vec2(38.0, 38.0));
                        if x.icon == fi::FOLDER { seni::folder(ui, b, x.color); } else { seni::tile(ui, b, x.icon, x.color); }
                        more::put(ui, ui.painter(), &*x.name, 14.5, ink(), egui::pos2(r.left() + 62.0, r.top() + 13.0), w - 72.0);
                        let info = x.room.map_or(x.info, |(free, all)| if w < 250.0 { format!("sisa {}", human(free)) } else { format!("sisa {} dari {}", human(free), human(all)) });
                        more::put(ui, ui.painter(), info, 12.0, muted(), egui::pos2(r.left() + 62.0, r.top() + 34.0), w - 72.0);
                        if let Some((free, all)) = x.room.filter(|r| r.1 > 0) {
                            let l = egui::Rect::from_min_size(egui::pos2(r.left() + 62.0, r.bottom() - 11.0), egui::vec2(w - 76.0, 4.0));
                            ui.painter().rect_filled(l, 2.0, fill());
                            ui.painter().rect_filled(l.with_max_x(l.left() + l.width() * (1.0 - free as f32 / all as f32).clamp(0.0, 1.0)), 2.0, accent());
                        }
                        if let Go::Dir(p) = &x.go { if transfer::landing(ui, r) { land = Some(p.clone()); } }
                        let new = resp.middle_clicked();
                        let go = resp.clicked() || new;
                        resp.context_menu(|ui| if ui.button("Buka di tab baru").clicked() { fresh = true; ui.close_menu(); });
                        if go || (fresh && hit.is_none()) { hit = Some(x.go); fresh |= new; }
                    });
                }
                ui.spacing_mut().item_spacing.y = 4.0;
            }
        });
        if let Some(p) = land { self.land(&ctx, p); }
        let Some(go) = hit else { return };
        if fresh { self.tab_new(None); }
        match go {
            Go::Phone(x) => self.phone_open(x),
            Go::Dir(p) => self.go_folder(&ctx, vec![p]),
            Go::All | Go::Shots => {
                self.tab = Tab::Files;
                self.inside.clear();
                (self.cat, self.label, self.show, self.min_mb, self.min_age) = (None, None, Show::All, 0.0, 0);
                (self.tip, self.stale, self.cfg.by_folder) = (matches!(go, Go::Shots).then_some(SHOTS), true, false);
                self.search.clear();
            }
        }
        self.tab_part();
    }

    pub fn pin(&mut self, p: &Path) {
        let n = norm_path(p);
        match self.cfg.pins.iter().position(|x| norm(x) == n) {
            Some(i) => { self.cfg.pins.remove(i); }
            None => self.cfg.pins.push(p.to_string_lossy().into_owned()),
        }
        self.save();
    }

    pub fn sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if !self.cfg.pins_ready {
            self.cfg.pins_ready = true;
            for (p, _, _) in &self.more.side.known { if p.exists() { self.cfg.pins.push(p.to_string_lossy().into_owned()); } }
            self.save();
        }
        if self.more.side.drives.is_empty() && self.more.side.drives_rx.is_none() { self.more.side.drives(ctx); }
        while let Ok((p, v)) = self.more.side.rx.try_recv() { self.more.side.kids.insert(p, Some(v)); }
        if let Some(Ok(v)) = self.more.side.drives_rx.as_ref().map(|r| r.try_recv()) { self.more.side.drives = v; }

        let m = ui.max_rect();
        drag_area(ui, egui::Rect::from_min_max(m.min, egui::pos2(m.right(), m.top() + 50.0)), "seret");
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            window_buttons(ui, &mut self.more.wide);
            ui.label(bold("Rapiin").size(16.0));
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut o = Picks::default();
        // Bagian bawah menempel; sisanya bergulir.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(12.0);
            self.side_foot(ui, ctx);
            ui.add_space(8.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("menu-kiri").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let on = self.tab == Tab::Home;
                    let (r, resp) = row(ui, on, false);
                    icon(ui, r, 12.0, fi::HOUSE, Color32::from_rgb(255, 149, 0), on);
                    ui.painter().text(egui::pos2(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, "Beranda", egui::FontId::proportional(14.5), if on { Color32::WHITE } else { ink() });
                    if resp.clicked() { self.tab_home(); }
                    let home = self.tab == Tab::Files && self.inside.is_empty() && self.cat.is_none() && self.tip.is_none() && self.label.is_none();
                    let (r, resp) = row(ui, home, false);
                    icon(ui, r, 12.0, fi::FILES, Color32::from_rgb(0, 122, 255), home);
                    ui.painter().text(egui::pos2(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, "Semua file", egui::FontId::proportional(14.5), if home { Color32::WHITE } else { ink() });
                    if !home { tail(ui, r, human(self.all.1), false); }
                    if resp.clicked() {
                        self.tab = Tab::Files;
                        self.inside.clear();
                        (self.cat, self.tip, self.stale, self.cfg.by_folder) = (None, None, true, false);
                        self.label = None;
                        self.search.clear();
                    }
                    // Hanya ada selama HP atau flashdisk tercolok.
                    let usb: Vec<PathBuf> = self.more.side.drives.iter().filter(|d| platform::removable(d)).cloned().collect();
                    if !usb.is_empty() || !self.more.phone.list.is_empty() { self.side_title(ui, ctx, "Terhubung", false); }
                    for x in self.more.phone.list.clone() {
                        let on = self.tab == Tab::Phone && self.more.phone.on(&x.name);
                        let room = self.more.phone.room(&x.name);
                        let (r, resp) = row(ui, on, room.is_some());
                        icon(ui, egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 34.0)), 20.0, fi::DEVICE_MOBILE, Color32::from_rgb(52, 199, 89), on);
                        more::put(ui, ui.painter(), &*x.name, 14.5, if on { Color32::WHITE } else { ink() }, egui::pos2(r.left() + 48.0, r.top() + 8.0), r.width() - 60.0);
                        if let Some((free, all)) = room { space_bar(ui, r, r.left() + 48.0, free, all, on); }
                        if resp.middle_clicked() { self.tab_new(None); self.phone_open(x.clone()); }
                        resp.context_menu(|ui| if ui.button("Buka di tab baru").clicked() { self.tab_new(None); self.phone_open(x.clone()); ui.close_menu(); });
                        if resp.on_hover_text("Buka isi HP di tab ini").clicked() { self.phone_open(x); }
                    }
                    for d in usb { self.branch(ui, ctx, &[d], None, &mut o); }
                    self.side_title(ui, ctx, "Folder", true);
                    // Screenshot dari seluruh laptop, di folder mana pun tersimpannya.
                    let (count, size) = self.tips.get(SHOTS).copied().unwrap_or_default();
                    let on = self.tab == Tab::Files && self.tip == Some(SHOTS) && self.inside.is_empty();
                    let (r, resp) = row(ui, on, false);
                    icon(ui, r, 20.0, fi::CAMERA, Color32::from_rgb(255, 159, 10), on);
                    ui.painter().text(egui::pos2(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, "Screenshot", egui::FontId::proportional(14.5), if on { Color32::WHITE } else { ink() });
                    if count > 0 { tail(ui, r, human(size), on); }
                    if resp.on_hover_text(format!("{} screenshot dari seluruh lokasi yang dipindai", num(count))).clicked() {
                        self.tab = Tab::Files;
                        self.inside.clear();
                        (self.cat, self.show, self.min_mb, self.min_age) = (None, Show::All, 0.0, 0);
                        (self.tip, self.stale, self.cfg.by_folder) = (Some(SHOTS), true, false);
                        self.label = None;
                        self.search.clear();
                    }
                    for (k, p) in self.cfg.pins.clone().iter().enumerate() { self.branch(ui, ctx, &[PathBuf::from(p)], Some(k), &mut o); }
                    self.side_labels(ui);
                    if let Some(d) = std::env::var_os("OneDrive").map(PathBuf::from).filter(|d| d.is_absolute()) {
                        self.side_title(ui, ctx, "OneDrive", false);
                        self.branch(ui, ctx, &[d], None, &mut o);
                    }
                    self.side_title(ui, ctx, "Drive", false);
                    for d in self.more.side.drives.clone().into_iter().filter(|d| !platform::removable(d)) { self.branch(ui, ctx, &[d], None, &mut o); }
                    ui.add_space(10.0);
                });
            });
        });
        if let Some(p) = o.fold {
            let s = &mut self.more.side;
            if !s.open.remove(&p) { s.open.insert(p.clone()); s.load(ctx, &p); }
        }
        if let Some(p) = o.pin { self.pin(&p); }
        if let Some((k, d)) = o.shift {
            let to = k as i32 + d;
            if to >= 0 && (to as usize) < self.cfg.pins.len() { self.cfg.pins.swap(k, to as usize); self.save(); }
        }
        if let Some(p) = o.tab { self.tab_new(None); self.go_folder(ctx, vec![p]); }
        if let Some(c) = o.go { self.go_folder(ctx, c); }
        if let Some(a) = o.act { self.apply(ctx, a); }
        if let Some(c) = o.twin {
            self.go_folder(ctx, c);
            self.refresh();
            let v = self.view.clone();
            self.twin_start(ctx, &v);
        }
        if self.more.side.panel { self.tool_panel(ctx, m); }
        if self.more.side.places { self.places_modal(ctx); }
    }

    fn side_title(&mut self, ui: &mut Ui, ctx: &egui::Context, t: &str, add: bool) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.set_height(22.0);
            ui.add_space(10.0);
            ui.label(RichText::new(t).size(12.5).color(muted()));
            if add { ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                if ui.add(Button::new(RichText::new(ic::PLUS).size(15.0).color(accent())).frame(false)).on_hover_text("Sematkan folder").clicked() { self.ask_folder(ctx, 5, "Pilih folder yang mau disematkan"); }
            }); }
        });
    }

    /// Satu folder beserta anak-anaknya yang sedang dibuka.
    fn branch(&mut self, ui: &mut Ui, ctx: &egui::Context, chain: &[PathBuf], pin: Option<usize>, o: &mut Picks) {
        let p = &chain[chain.len() - 1];
        let deep = chain.len() - 1;
        let on = self.tab == Tab::Files && self.inside.last().is_some_and(|x| **x == **p) && self.inside.len() == chain.len();
        let disk = if deep == 0 && p.file_name().is_none() { self.disks.iter().find(|d| norm(&d.0) == norm_path(p)).cloned() } else { None };
        let (r, resp) = row(ui, on, disk.is_some());
        let y = r.top() + 17.0;
        let x = r.left() + 6.0 + deep.min(6) as f32 * 14.0;
        let open = self.more.side.open.contains(p);
        // Panah buka-tutup punya area sendiri.
        let has = deep == 0 || self.more.side.kids.get(p.parent().unwrap_or(p)).and_then(|k| k.as_ref()).and_then(|k| k.iter().find(|c| c.0 == *p)).is_none_or(|c| c.1);
        let tw = egui::Rect::from_center_size(egui::pos2(x + 7.0, y), egui::vec2(20.0, 30.0));
        let twist = ui.interact(tw, ui.id().with(("panah", chain)), if has { egui::Sense::click() } else { egui::Sense::hover() });
        let near = ui.rect_contains_pointer(r);
        if has && (near || open || deep > 0) {
            ui.painter().text(tw.center(), egui::Align2::CENTER_CENTER, if open { ic::CARET_DOWN } else { ic::CARET_RIGHT }, egui::FontId::proportional(11.0), if on { Color32::WHITE } else { muted() });
        }
        let known = self.more.side.known.iter().find(|k| k.0 == *p).map(|k| (k.1, k.2));
        let cloud = std::env::var_os("OneDrive").is_some_and(|d| Path::new(&d) == p);
        let (g, c) = known.unwrap_or(if p.file_name().is_none() { (if platform::removable(p) { fi::USB } else { fi::HARD_DRIVE }, Color32::from_rgb(142, 142, 147)) } else if cloud { (fi::CLOUD, Color32::from_rgb(10, 132, 255)) } else { (if open { fi::FOLDER_OPEN } else { fi::FOLDER }, AMBER) });
        icon(ui, egui::Rect::from_min_size(egui::pos2(r.left(), r.top()), egui::vec2(r.width(), 34.0)), x + 14.0 - r.left(), g, c, on);
        let left = x + 42.0;
        // Ukuran folder dihitung dari hasil pindai, hal yang tidak ditampilkan Explorer.
        let size = if disk.is_none() { self.more.side.size(p) } else { 0 };
        let pinned = pin.is_some();
        let info = if near && deep == 0 && pinned { 26.0 } else if size > 0 { tail(ui, r, human(size), on) } else { 4.0 };
        more::put(ui, ui.painter(), label(p), 14.5, if on { Color32::WHITE } else { ink() }, egui::pos2(left, y - 9.0), r.right() - left - info - 12.0);
        if let Some((_, free, total)) = &disk {
            space_bar(ui, r, left, *free, *total, on);
        }
        let mut off = false;
        if near && pinned {
            let b = egui::Rect::from_center_size(egui::pos2(r.right() - 16.0, y), egui::vec2(24.0, 24.0));
            let q = ui.interact(b, ui.id().with(("pin", chain)), egui::Sense::click()).on_hover_text("Lepas sematan");
            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, if q.hovered() { ic::PUSH_PIN_SLASH } else { ic::PUSH_PIN }, egui::FontId::proportional(14.0), if on { Color32::WHITE } else { muted() });
            off = q.clicked();
        }
        if off { o.pin = Some(p.clone()); }
        else if twist.clicked() || (resp.double_clicked() && has) { o.fold = Some(p.clone()); }
        else if resp.clicked() { o.go = Some(chain.to_vec()); }
        if resp.middle_clicked() { o.tab = Some(p.clone()); }
        if transfer::landing(ui, r) { o.act = Some(Act::Land(p.clone())); }
        let is_pin = self.cfg.pins.iter().any(|x| Path::new(x) == p);
        resp.context_menu(|ui| {
            if ui.button("Buka di tab baru").clicked() { o.tab = Some(p.clone()); ui.close_menu(); }
            if ui.button(if is_pin { "Lepas sematan" } else { "Sematkan di samping" }).clicked() { o.pin = Some(p.clone()); ui.close_menu(); }
            ui.separator();
            let idle = self.rx.is_none();
            if ui.add_enabled(idle, Button::new("Cek isi yang sama")).on_hover_text("Tandai file yang isinya sama persis walaupun namanya beda").clicked() { o.twin = Some(chain.to_vec()); ui.close_menu(); }
            if ui.button("Folder baru di dalamnya").clicked() { o.act = Some(Act::NewFolder(p.clone())); ui.close_menu(); }
            if ui.add_enabled(idle, Button::new("Tempel ke dalamnya")).clicked() { o.act = Some(Act::Paste(p.clone())); ui.close_menu(); }
            if ui.add_enabled(idle && p.file_name().is_some(), Button::new("Ganti nama")).clicked() { o.act = Some(Act::RenameDir(p.clone())); ui.close_menu(); }
            if pin.is_some() { ui.separator(); }
            if let Some(k) = pin {
                if ui.add_enabled(k > 0, Button::new("Geser ke atas")).clicked() { o.shift = Some((k, -1)); ui.close_menu(); }
                if ui.add_enabled(k + 1 < self.cfg.pins.len(), Button::new("Geser ke bawah")).clicked() { o.shift = Some((k, 1)); ui.close_menu(); }
            }
        });
        if !open { return; }
        match self.more.side.kids.get(p).cloned() {
            Some(Some(v)) => for (d, _) in v.iter().take(400) { let mut c = chain.to_vec(); c.push(d.clone()); self.branch(ui, ctx, &c, None, o); },
            _ => { let (r, _) = row(ui, false, false); ui.painter().text(egui::pos2(x + 42.0, r.center().y), egui::Align2::LEFT_CENTER, "Membaca...", egui::FontId::proportional(13.0), muted()); }
        }
    }

    fn side_foot(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 42.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let tool = TOOLS.iter().flat_map(|g| g.1).find(|t| t.0 == self.tab);
            let w = ui.available_width() - 46.0;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 42.0), egui::Sense::click());
            let on = self.more.side.panel || tool.is_some();
            ui.painter().rect_filled(r, 12.0, if on { solid() } else if resp.hovered() { hover() } else { fill() });
            let c = if on { Color32::WHITE } else { ink() };
            ui.painter().text(egui::pos2(r.left() + 22.0, r.center().y), egui::Align2::CENTER_CENTER, tool.map_or(fi::SQUARES_FOUR, |t| t.1), full(19.0), if on { Color32::WHITE } else { accent() });
            ui.painter().text(egui::pos2(r.left() + 42.0, r.center().y), egui::Align2::LEFT_CENTER, tool.map_or("Semua alat", |t| t.2), egui::FontId::new(14.5, egui::FontFamily::Name("bold".into())), c);
            ui.painter().text(egui::pos2(r.right() - 16.0, r.center().y), egui::Align2::CENTER_CENTER, if self.more.side.panel { ic::CARET_DOWN } else { ic::CARET_UP }, egui::FontId::proportional(13.0), c);
            if resp.clicked() { self.more.side.panel ^= true; }
            // Pindai ulang jadi tombol kecil.
            let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 42.0), egui::Sense::click());
            let busy = self.more.scanning && self.rx.is_some();
            let taken = self.rx.is_some();
            ui.painter().rect_filled(r, 12.0, if resp.hovered() && !busy { hover() } else { fill() });
            if busy && resp.hovered() { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::X, egui::FontId::proportional(16.0), accent()); }
            else if busy { ui.put(egui::Rect::from_center_size(r.center(), egui::vec2(18.0, 18.0)), egui::Spinner::new().size(17.0)); }
            else { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::ARROWS_CLOCKWISE, egui::FontId::proportional(18.0), accent()); }
            let tip = if busy { format!("{}\nKlik untuk menghentikan", self.busy) } else { format!("Pindai ulang (F5)\n{}", self.note.as_ref().map_or("", |n| n.0.as_str())) };
            if resp.on_hover_text(tip).clicked() {
                if busy { self.cancel.store(true, Ordering::Relaxed); } else if !taken { self.start_scan(ctx); self.more.side.drives(ctx); }
            }
        });
        // Hanya pesan yang perlu dibaca yang tampil di sini.
        if let Some((s, true)) = &self.note {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(s).size(12.0).color(danger())).wrap());
        }
    }

    fn tool_panel(&mut self, ctx: &egui::Context, m: egui::Rect) {
        let mut close = false;
        let r = egui::Area::new("panel-alat".into()).order(egui::Order::Foreground).anchor(egui::Align2::LEFT_BOTTOM, [m.left() + 0.0, -66.0]).show(ctx, |ui| {
            egui::Frame::popup(&ctx.style()).corner_radius(18).inner_margin(16).show(ui, |ui| {
                ui.set_width(372.0);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for (t, items) in TOOLS {
                    ui.label(RichText::new(t).size(12.5).color(muted()));
                    ui.horizontal(|ui| {
                        for (tab, g, n, c) in items { if tile(ui, g, n, *c, self.tab == *tab) { self.tab = *tab; close = true; } }
                        if t == "Ruang dan laptop" && tile(ui, fi::DOWNLOAD_SIMPLE, "Rapikan", Color32::from_rgb(52, 199, 89), false) { self.tidy_open(); close = true; }
                        if t == "Atur" && tile(ui, fi::HARD_DRIVE, "Lokasi pindai", Color32::from_rgb(142, 142, 147), false) { self.more.side.places = true; close = true; }
                    });
                }
                ui.add_space(4.0);
                let mut k = self.cfg.theme;
                if segmented(ui, &mut k, &[(0, "Terang"), (1, "Gelap"), (2, "Ikut Windows")], 122.0) { self.cfg.theme = k; self.save(); }
            });
        });
        let out = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p) && !(p.x < m.right() && p.y > m.bottom() - 62.0)));
        if close || out || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) { self.more.side.panel = false; }
    }

    /// Folder dan drive yang dibaca Rapiin.
    fn places_modal(&mut self, ctx: &egui::Context) {
        let (mut rm, mut close, mut add) = (None, false, false);
        let idle = self.rx.is_none();
        let hide = more::modal("lokasi", ctx, 460.0, |ui| {
            ui.heading("Lokasi yang dipindai");
            ui.add(egui::Label::new(RichText::new("Rapiin hanya menampilkan file dari lokasi ini. Mengeluarkannya dari daftar tidak menghapus file apa pun.").color(muted())).wrap());
            ui.add_space(4.0);
            for (i, f) in self.cfg.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (q, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                    seni::folder(ui, q, AMBER);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(idle, Button::new("Keluarkan")).clicked() { rm = Some(i); }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(f).truncate()); });
                    });
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(idle, Button::new("Seluruh laptop")).clicked() { self.add_drives(); }
                if ui.add_enabled(idle, Button::new("Tambah folder...")).clicked() { add = true; }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.add(primary("Selesai", solid())).clicked());
            });
        });
        if let Some(i) = rm { self.cfg.folders.remove(i); self.changed(); }
        if add { self.ask_folder(ctx, 0, "Pilih folder yang mau dipindai"); }
        if (close || hide) && self.more.picker.is_none() || add { self.more.side.places = false; }
    }
}

pub fn row(ui: &mut Ui, on: bool, tall: bool) -> (egui::Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), if tall { 54.0 } else { 34.0 }), egui::Sense::click());
    if on { ui.painter().rect_filled(r, 10.0, solid()); } else if resp.hovered() { ui.painter().rect_filled(r, 10.0, fill()); }
    (r, resp)
}

fn icon(ui: &Ui, r: egui::Rect, x: f32, g: &str, c: Color32, _on: bool) {
    let b = egui::Rect::from_center_size(egui::pos2(r.left() + x + 10.0, r.center().y), egui::vec2(24.0, 24.0));
    if g == fi::FOLDER || g == fi::FOLDER_OPEN { seni::folder(ui, b.expand(1.0), c); } else { seni::tile(ui, b, g, c); }
}

/// Keterangan kecil di kanan; mengembalikan lebarnya.
pub fn tail(ui: &Ui, r: egui::Rect, t: String, on: bool) -> f32 {
    ui.painter().text(egui::pos2(r.right() - 10.0, r.top() + 17.0), egui::Align2::RIGHT_CENTER, t, egui::FontId::proportional(11.5), if on { Color32::from_white_alpha(210) } else { muted() }).width() + 6.0
}

fn tile(ui: &mut Ui, g: &str, t: &str, c: Color32, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(86.0, 78.0), egui::Sense::click());
    ui.painter().rect_filled(r, 14.0, if on { pick() } else if resp.hovered() { hover() } else { bg() });
    let b = egui::Rect::from_center_size(r.center_top() + egui::vec2(0.0, 30.0), egui::vec2(36.0, 36.0));
    seni::tile(ui, b, g, c);
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 14.0), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(12.5), ink());
    resp.clicked()
}

/// Garis pemakaian ruang dan sisanya, di bawah nama drive atau HP.
fn space_bar(ui: &Ui, r: egui::Rect, left: f32, free: u64, total: u64, on: bool) {
    let y = r.top() + 17.0;
    let used = (1.0 - free as f32 / total.max(1) as f32).clamp(0.0, 1.0);
    let b = egui::Rect::from_min_max(egui::pos2(left, y + 13.0), egui::pos2(r.right() - 12.0, y + 17.0));
    ui.painter().rect_filled(b, 2.0, if on { Color32::from_white_alpha(70) } else { duo([218, 218, 225], [66, 66, 71]) });
    ui.painter().rect_filled(egui::Rect::from_min_size(b.min, egui::vec2(b.width() * used, 4.0)), 2.0, if on { Color32::WHITE } else if used > 0.9 { danger() } else { accent() });
    ui.painter().text(b.left_bottom() + egui::vec2(0.0, 3.0), egui::Align2::LEFT_TOP, format!("sisa {} dari {}", human(free), human(total)), egui::FontId::proportional(11.5), if on { Color32::from_white_alpha(210) } else { muted() });
}
