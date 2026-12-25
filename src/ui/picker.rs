//! Pemilih folder milik Rapiin sendiri, pengganti jendela folder bawaan Windows.

use super::*;
use std::path::Path;

/// Isi satu folder: nama subfolder dan alasan kalau tidak bisa dibuka atau dipakai.
struct Inside {
    dirs: Vec<(String, bool)>,
    block: Option<String>,
    err: Option<String>,
}

pub struct Picker {
    pub what: u8,
    title: &'static str,
    dir: PathBuf,
    list: Option<Inside>,
    rx: Receiver<Inside>,
    places: Vec<(&'static str, &'static str, PathBuf)>,
    drives: Receiver<Vec<PathBuf>>,
    drive: Vec<PathBuf>,
    fresh: Option<String>,
    note: Option<String>,
    sys: SysPaths,
}

pub enum Picked { Wait, Cancel, Done(PathBuf) }

fn read(d: &Path, sys: &SysPaths, strict: bool) -> Inside {
    let bad = |p: &Path| strict && system_dir(&norm_path(p), sys).is_some();
    let (mut dirs, mut err) = (vec![], None);
    match std::fs::read_dir(d) {
        Ok(r) => for e in r.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) || platform::hidden(&e) { continue; }
            if let Ok(n) = e.file_name().into_string() { let b = bad(&e.path()); dirs.push((n, b)); }
        },
        Err(e) => err = Some(match e.kind() {
            std::io::ErrorKind::PermissionDenied => "Windows tidak mengizinkan folder ini dibuka.",
            std::io::ErrorKind::NotFound => "Folder ini sudah tidak ada, atau drive-nya dilepas.",
            _ => "Folder ini tidak bisa dibaca.",
        }.to_string()),
    }
    dirs.sort_by_cached_key(|x| x.0.to_lowercase());
    Inside { dirs, err, block: bad(d).then(|| "Ini folder sistem, jadi tidak bisa jadi tujuan.".into()) }
}

/// Nama folder yang diterima Windows.
pub fn valid(n: &str) -> Result<(), &'static str> {
    let up = n.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")) && up.ends_with(|c: char| c.is_ascii_digit()));
    if n.is_empty() { Err("Isi dulu nama foldernya.") }
    else if n.chars().any(|c| "\\/:*?\"<>|".contains(c) || c.is_control()) { Err("Nama tidak boleh memakai \\ / : * ? \" < > |") }
    else if n.ends_with('.') || device { Err("Nama itu tidak diterima Windows.") }
    else { Ok(()) }
}

impl Picker {
    pub fn new(ctx: &egui::Context, what: u8, title: &'static str, last: Option<PathBuf>, sys: &SysPaths) -> Self {
        let places: Vec<_> = [("Desktop", ic::DESKTOP, "Desktop"), ("Dokumen", ic::FILE_TEXT, "Documents"), ("Unduhan", ic::DOWNLOAD_SIMPLE, "Downloads"),
            ("Foto", ic::IMAGE, "Pictures"), ("Video", ic::VIDEO_CAMERA, "Videos")]
            .into_iter().filter_map(|(n, i, k)| Some((n, i, platform::known(k)?))).collect();
        let (tx, drives) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || { let _ = tx.send(platform::all_drives()); c.request_repaint(); });
        let start = last.or_else(|| places.get(1).map(|p| p.2.clone())).unwrap_or_default();
        let mut p = Picker { what, title, dir: start, list: None, rx: channel().1, places, drives, drive: vec![], fresh: None, note: None, sys: sys.clone() };
        p.go(ctx, p.dir.clone());
        p
    }

    /// Dibaca di belakang: flashdisk atau drive yang sedang tidur bisa lama menjawab.
    fn go(&mut self, ctx: &egui::Context, d: PathBuf) {
        let (tx, rx) = channel();
        (self.dir, self.list, self.rx, self.fresh, self.note) = (d.clone(), None, rx, None, None);
        let (c, sys, strict) = (ctx.clone(), self.sys.clone(), matches!(self.what, 2..=4 | 6));
        std::thread::spawn(move || { let _ = tx.send(read(&d, &sys, strict)); c.request_repaint(); });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Picked {
        if let Ok(v) = self.rx.try_recv() { self.list = Some(v); }
        if let Ok(v) = self.drives.try_recv() { self.drive = v; }
        let screen = ctx.screen_rect().size();
        let (w, h) = ((screen.x - 80.0).min(720.0), (screen.y - 260.0).clamp(180.0, 400.0));
        let (mut to, mut out, mut make) = (None, Picked::Wait, false);
        let hide = more::modal("pilih-folder", ctx, w, |ui| {
            ui.heading(self.title);
            // Jalur folder: tiap bagiannya bisa diklik untuk mundur.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut up: Vec<&Path> = self.dir.ancestors().filter(|a| !a.as_os_str().is_empty()).collect();
                up.reverse();
                let n = up.len();
                for (i, a) in up.into_iter().enumerate() {
                    if i > 0 { ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(muted())); }
                    let t = a.file_name().map_or_else(|| a.display().to_string(), |x| x.to_string_lossy().into_owned());
                    let t = if i + 1 == n { bold(t) } else { RichText::new(t).color(accent()) };
                    if ui.add(Button::new(t).frame(false)).clicked() && i + 1 < n { to = Some(a.to_path_buf()); }
                }
            });
            ui.add_space(4.0);
            let (area, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
            let (left, right) = area.split_left_right_at_x(area.left() + 172.0);
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(left.with_max_x(left.right() - 12.0)));
            egui::ScrollArea::vertical().id_salt("tempat").auto_shrink(false).show(&mut u, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (n, i, p) in &self.places { if place(ui, i, n, *p == self.dir) { to = Some(p.clone()); } }
                ui.add_space(6.0);
                for d in &self.drive { if place(ui, ic::HARD_DRIVE, &format!("Drive {}", d.display().to_string().trim_end_matches('\\')), *d == self.dir) { to = Some(d.clone()); } }
            });
            ui.painter().rect_filled(right, 12.0, bg());
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(right.shrink(8.0)));
            let say = |ui: &Ui, t: &str| { ui.painter().text(right.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(14.0), muted()); };
            match &self.list {
                None => say(&u, "Membaca folder..."),
                Some(Inside { err: Some(e), .. }) => say(&u, e),
                Some(l) if l.dirs.is_empty() => say(&u, "Tidak ada folder lain di dalamnya."),
                Some(l) => {
                    u.spacing_mut().item_spacing.y = 1.0;
                    egui::ScrollArea::vertical().id_salt(&self.dir).auto_shrink(false).show_rows(&mut u, 36.0, l.dirs.len(), |ui, r| {
                        for (n, sys) in &l.dirs[r] { if folder(ui, n, *sys) { to = Some(self.dir.join(n)); } }
                    });
                }
            }
            ui.add_space(6.0);
            if let Some(n) = &mut self.fresh {
                ui.horizontal(|ui| {
                    let t = ui.add(egui::TextEdit::singleline(n).hint_text("Nama folder baru").margin(egui::Margin::symmetric(10, 7)).desired_width(260.0));
                    if !t.has_focus() && !t.lost_focus() { t.request_focus(); }
                    make = ui.button("Buat").clicked() || (t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                });
            }
            let block = self.list.as_ref().and_then(|l| l.block.as_ref());
            if let Some(t) = self.note.as_ref().or(block) { ui.label(RichText::new(t).color(locked())); }
            let ok = block.is_none() && self.list.as_ref().is_some_and(|l| l.err.is_none());
            ui.horizontal(|ui| {
                if ui.add_enabled(ok && self.fresh.is_none(), Button::new(format!("{} Folder baru", ic::FOLDER_PLUS))).clicked() { self.fresh = Some(String::new()); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let t = match self.what { 2 => "Pindahkan ke sini", 3 => "Salin ke sini", 6 => "Taruh di sini", 4 => "Ekstrak ke sini", 5 => "Sematkan folder ini", _ => "Pilih folder ini" };
                    if ui.add_enabled(ok, primary(t, solid())).clicked() { out = Picked::Done(self.dir.clone()); }
                    if ui.button("Batal").clicked() { out = Picked::Cancel; }
                });
            });
        });
        if make {
            let n = self.fresh.clone().unwrap_or_default().trim().to_string();
            let p = self.dir.join(&n);
            match valid(&n).map_err(String::from).and_then(|_| std::fs::create_dir(&p).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => "Sudah ada yang bernama itu di sini.".into(),
                std::io::ErrorKind::PermissionDenied => "Windows tidak mengizinkan membuat folder di sini.".into(),
                _ => "Foldernya tidak bisa dibuat di sini.".to_string(),
            })) {
                Ok(()) => to = Some(p),
                Err(e) => self.note = Some(e),
            }
        }
        if let Some(d) = to { self.go(ctx, d); }
        if hide && matches!(out, Picked::Wait) { out = Picked::Cancel; }
        out
    }
}

fn place(ui: &mut Ui, icon: &str, t: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let p = ui.painter();
    if on { p.rect_filled(r, 9.0, pick()); } else if resp.hovered() { p.rect_filled(r, 9.0, bg()); }
    p.text(egui::pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(17.0), accent());
    p.text(egui::pos2(r.left() + 36.0, r.center().y), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(14.0), ink());
    resp.clicked()
}

fn folder(ui: &mut Ui, n: &str, sys: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let p = ui.painter();
    if resp.hovered() && !sys { p.rect_filled(r, 9.0, hover()); }
    let c = if sys { muted() } else { ink() };
    if sys { p.text(egui::pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, ic::LOCK_SIMPLE, egui::FontId::proportional(18.0), muted()); }
    else { seni::folder(ui, egui::Rect::from_center_size(egui::pos2(r.left() + 19.0, r.center().y), egui::vec2(24.0, 24.0)), side::AMBER); }
    p.text(egui::pos2(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, if sys { "" } else { ic::CARET_RIGHT }, egui::FontId::proportional(12.0), muted());
    more::put(ui, p, n, 14.0, c, egui::pos2(r.left() + 38.0, r.center().y - 9.0), r.width() - 66.0);
    if sys { resp.on_hover_text("Folder sistem, tidak bisa jadi tujuan"); return false; }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nama_folder() {
        for n in ["Foto 2026", "Tugas (baru)", "comic", "COMPUTER"] { assert!(valid(n).is_ok(), "{n}"); }
        for n in ["", "a/b", "a:b", "akhir.", "CON", "nul.txt", "COM1"] { assert!(valid(n).is_err(), "{n}"); }
    }
}
