//! Ganti nama, salin, dan menjalankan program.

use super::more::{modal, Toast};
use super::*;
use crate::mover;

pub struct Rename { path: PathBuf, text: String, err: Option<String>, fresh: bool }

/// Program yang boleh dijalankan setelah ditanya dulu.
pub fn starts(n: &str) -> bool {
    matches!(ext_of(n), "exe" | "msi" | "msix" | "appx" | "lnk" | "url" | "jar")
}

impl App {
    pub fn ask_rename(&mut self, i: usize) {
        let Some(e) = self.files.get(i) else { return };
        if e.lock.is_some() { self.more.toast = Toast::new("File terkunci tidak bisa diganti namanya".into(), vec![]); return; }
        self.more.rename = Some(Rename { path: e.path(), text: e.name.to_string(), err: None, fresh: true });
    }

    /// Tampilkan foldernya di Rapiin, pengganti "Lihat di Explorer".
    pub fn show_place(&mut self, ctx: &egui::Context, p: &std::path::Path) {
        let Some(d) = p.parent() else { return };
        self.tab = Tab::Files;
        self.tab_new(None);
        self.go_folder(ctx, vec![d.into()]);
        if let Some(e) = self.files.iter_mut().find(|e| *e.folder == *d && p.file_name().is_some_and(|n| *n == *e.name)) { e.sel = true; }
    }

    pub fn start_copy(&mut self, ctx: &egui::Context, d: PathBuf) {
        let list: Vec<(PathBuf, u64)> = self.files.iter().filter(|e| e.sel).map(|e| (e.path(), e.size)).collect();
        if list.is_empty() || self.rx.is_some() { return; }
        let need: u64 = list.iter().map(|x| x.1).sum();
        if let Some((free, _)) = platform::space(&d) {
            if need + (200 << 20) > free { self.more.toast = Toast::new(format!("Ruang di tujuan tidak cukup, sisa {}", human(free)), vec![]); return; }
        }
        self.busy = "Menyalin...".into();
        self.deleting = true;
        (self.more.since, self.more.toast) = (Some(std::time::Instant::now()), None);
        for e in &mut self.files { e.sel = false; }
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let (all, mut ok, mut bad, mut new) = (list.len(), 0, None, vec![]);
            for (i, (p, _)) in list.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { bad = Some("Dihentikan".into()); break; }
                send(Msg::Progress(format!("Menyalin... {} dari {all}", i + 1)));
                match mover::copy_file(p, &d) {
                    Ok(to) => { ok += 1; if let Some(e) = one(&to, &cfg, &sys) { new.push(e); } }
                    Err(e) => bad = Some(e),
                }
            }
            let t = format!("{} file disalin", num(ok));
            send(Msg::Fresh(match bad { Some(b) => format!("{t}. {b}"), None => t }, Some(d), new));
        });
    }

    pub fn ops_modals(&mut self, ctx: &egui::Context) {
        if let Some(mut r) = self.more.rename.take() {
            let (mut go, mut no) = (false, false);
            let hide = modal("ganti-nama", ctx, 440.0, |ui| {
                ui.heading("Ganti nama");
                let mut t = egui::TextEdit::singleline(&mut r.text).id(egui::Id::new("nama-baru")).margin(egui::Margin::symmetric(12, 9)).desired_width(f32::INFINITY).show(ui);
                if std::mem::take(&mut r.fresh) {
                    // Hanya namanya yang tersorot, bukan .jpg-nya.
                    t.response.request_focus();
                    let n = r.text.rfind('.').filter(|i| *i > 0).map_or(r.text.chars().count(), |i| r.text[..i].chars().count());
                    t.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    t.state.store(ui.ctx(), t.response.id);
                }
                go = t.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let old = r.path.to_string_lossy().to_lowercase().replace('\\', "/");
                if ext_of(&old) != ext_of(&r.text.to_lowercase()) { ui.label(RichText::new("Akhiran seperti .jpg ikut berubah, filenya bisa jadi tidak bisa dibuka.").color(locked())); }
                if let Some(e) = &r.err { ui.label(RichText::new(e).color(danger())); }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go |= ui.add(primary("Simpan", solid())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go {
                match self.rename(&r.path, r.text.trim()) { Ok(()) => return, Err(e) => { r.err = Some(e); r.fresh = true; } }
            }
            if !(no || hide) { self.more.rename = Some(r); }
        }
        if let Some(p) = self.more.run.clone() {
            let (mut go, mut no) = (false, false);
            let hide = modal("jalankan", ctx, 420.0, |ui| {
                ui.heading("Jalankan program ini?");
                ui.add(egui::Label::new(bold(p.file_name().unwrap_or_default().to_string_lossy())).truncate());
                ui.add(egui::Label::new(RichText::new(p.parent().map_or(String::new(), |d| d.display().to_string())).size(12.5).color(muted())).truncate());
                ui.add(egui::Label::new(RichText::new("Jalankan hanya kalau kamu tahu asalnya. Program bisa mengubah isi laptopmu.").color(muted())).wrap());
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Jalankan", solid())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go { platform::open(&p); }
            if go || no || hide { self.more.run = None; }
        }
    }

    fn rename(&mut self, p: &std::path::Path, to: &str) -> Result<(), String> {
        picker::valid(to)?;
        let new = p.with_file_name(to);
        if new == p { return Ok(()); }
        // Ganti huruf besar-kecil saja boleh; selain itu tidak menimpa file lain.
        if norm_path(&new) != norm_path(p) && std::fs::symlink_metadata(&new).is_ok() { return Err("Sudah ada file dengan nama itu di sini.".into()); }
        crate::player::wait_free(p);
        std::fs::rename(p, &new).map_err(|e| platform::in_use(p).unwrap_or_else(|| crate::why::Cause::from_io(&e)).text())?;
        // Kategori yang diatur sendiri ikut ke nama baru.
        if let Some(c) = self.cfg.overrides.remove(&norm_path(p)) { self.cfg.overrides.insert(norm_path(&new), c); self.save(); }
        if let Some(e) = self.files.iter_mut().find(|e| p.file_name().is_some_and(|n| *n == *e.name) && p.parent() == Some(&*e.folder)) {
            e.name = to.into();
            classify(e, &self.cfg, &self.sys);
        }
        if self.more.preview.as_deref() == Some(p) { self.more.preview = Some(new.clone()); }
        (self.stale, self.data) = (true, true);
        self.log_lines(vec![format!("Ganti nama  {} jadi {to}", p.display())]);
        self.save_index();
        Ok(())
    }
}

/// Data satu file baru, dibaca lewat jalur pindai yang sama.
fn one(p: &std::path::Path, cfg: &Config, sys: &SysPaths) -> Option<Entry> {
    entry(p, cfg, sys)
}
