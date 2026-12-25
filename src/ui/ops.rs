//! Ganti nama, salin, dan menjalankan program.

use super::more::{modal, Toast};
use super::*;

pub struct Rename { path: PathBuf, text: String, err: Option<String>, fresh: bool, kind: Kind }
#[derive(PartialEq, Clone, Copy)]
enum Kind { File, Folder, New }

/// Program yang boleh dijalankan setelah ditanya dulu.
pub fn starts(n: &str) -> bool {
    matches!(ext_of(n), "exe" | "msi" | "msix" | "appx" | "lnk" | "url" | "jar")
}

impl App {
    pub fn ask_rename(&mut self, i: usize) {
        let Some(e) = self.files.get(i) else { return };
        if e.lock.is_some() { self.more.toast = Toast::new("File terkunci tidak bisa diganti namanya".into(), vec![]); return; }
        self.more.rename = Some(Rename { path: e.path(), text: e.name.to_string(), err: None, fresh: true, kind: Kind::File });
    }

    /// Nama untuk folder baru di dalam `p`, atau nama baru untuk folder `p` sendiri.
    pub fn ask_folder_name(&mut self, p: PathBuf, new: bool) {
        if !new { if let Some(t) = crate::shift::fixed(&p, &self.sys) { self.more.toast = Toast::new(t.replace("dipindah", "diganti namanya"), vec![]); return; } }
        let text = if new { "Folder baru".into() } else { p.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        self.more.rename = Some(Rename { path: p, text, err: None, fresh: true, kind: if new { Kind::New } else { Kind::Folder } });
    }

    fn make_folder(&mut self, dir: &std::path::Path, n: &str) -> Result<(), String> {
        picker::valid(n)?;
        let to = dir.join(n);
        std::fs::create_dir(&to).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { "Sudah ada yang bernama itu di sini.".to_string() } else { crate::why::Cause::from_io(&e).text() })?;
        self.more.hollow.fresh.insert(to.clone());
        self.kids_again([to].into_iter());
        Ok(())
    }

    fn rename_folder(&mut self, p: &std::path::Path, n: &str) -> Result<(), String> {
        picker::valid(n)?;
        if self.rx.is_some() { return Err("Tunggu pekerjaan yang sedang berjalan selesai dulu.".into()); }
        let new = p.with_file_name(n);
        if new == p { return Ok(()); }
        if norm_path(&new) != norm_path(p) && std::fs::symlink_metadata(&new).is_ok() { return Err("Sudah ada yang bernama itu di sini.".into()); }
        let k = self.files.iter().filter(|e| e.lock.is_some() && e.folder.starts_with(p)).count();
        if k > 0 { return Err(format!("Ada {} file terkunci atau ditandai Dipakai di dalamnya, jadi foldernya tidak diganti.", num(k))); }
        std::fs::rename(p, &new).map_err(|e| platform::in_use(p).unwrap_or_else(|| crate::why::Cause::from_io(&e)).text())?;
        self.repath(&[(p.to_path_buf(), new.clone())]);
        self.log_lines(vec![format!("Ganti nama folder  {} jadi {n}", p.display())]);
        self.kids_again([new].into_iter());
        self.save_index();
        Ok(())
    }

    /// Tampilkan foldernya di Rapiin, pengganti "Lihat di Explorer".
    pub fn show_place(&mut self, ctx: &egui::Context, p: &std::path::Path) {
        let Some(d) = p.parent() else { return };
        self.tab = Tab::Files;
        self.tab_new(None);
        self.go_folder(ctx, vec![d.into()]);
        if let Some(e) = self.files.iter_mut().find(|e| *e.folder == *d && p.file_name().is_some_and(|n| *n == *e.name)) { e.sel = true; }
    }

    pub fn ops_modals(&mut self, ctx: &egui::Context) {
        if let Some(mut r) = self.more.rename.take() {
            let (mut go, mut no) = (false, false);
            let hide = modal("ganti-nama", ctx, 440.0, |ui| {
                ui.heading(match r.kind { Kind::New => "Folder baru", Kind::Folder => "Ganti nama folder", _ => "Ganti nama" });
                let mut t = egui::TextEdit::singleline(&mut r.text).id(egui::Id::new("nama-baru")).margin(egui::Margin::symmetric(12, 9)).desired_width(f32::INFINITY).show(ui);
                if std::mem::take(&mut r.fresh) {
                    // Hanya namanya yang tersorot, bukan .jpg-nya.
                    t.response.request_focus();
                    let n = r.text.rfind('.').filter(|i| *i > 0 && r.kind == Kind::File).map_or(r.text.chars().count(), |i| r.text[..i].chars().count());
                    t.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    t.state.store(ui.ctx(), t.response.id);
                }
                go = t.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let old = r.path.to_string_lossy().to_lowercase().replace('\\', "/");
                if r.kind == Kind::File && ext_of(&old) != ext_of(&r.text.to_lowercase()) { ui.label(RichText::new("Akhiran seperti .jpg ikut berubah, filenya bisa jadi tidak bisa dibuka.").color(locked())); }
                if let Some(e) = &r.err { ui.label(RichText::new(e).color(danger())); }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go |= ui.add(primary("Simpan", solid())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go {
                let n = r.text.trim().to_string();
                match match r.kind { Kind::File => self.rename(&r.path, &n), Kind::Folder => self.rename_folder(&r.path, &n), Kind::New => self.make_folder(&r.path, &n) } { Ok(()) => return, Err(e) => { r.err = Some(e); r.fresh = true; } }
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
        // Kategori, tanda Dipakai, dan label yang diatur sendiri ikut ke nama baru.
        let (a, b, c) = (norm_path(p), norm_path(&new), &mut self.cfg);
        if let Some(x) = c.overrides.remove(&a) { c.overrides.insert(b.clone(), x); }
        if let Some(x) = c.tagged.remove(&a) { c.tagged.insert(b.clone(), x); }
        if c.in_use_files.remove(&a) { c.in_use_files.insert(b); }
        self.save();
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
