//! Rapikan Downloads: file yang tercecer dipilah ke folder menurut jenisnya. Rencananya dilihat dulu.

use super::more::modal;
use super::*;

pub struct Tidy { home: PathBuf, groups: Vec<(String, Vec<(PathBuf, u64)>, bool)> }

const FRESH: std::time::Duration = std::time::Duration::from_secs(600);

impl App {
    /// Hanya file yang langsung ada di Downloads. Yang terkunci, masih diunduh, atau baru saja masuk tidak disentuh.
    fn tidy_plan(&self, age: std::time::Duration) -> Option<Tidy> {
        let home = platform::known("Downloads")?;
        let mut m: std::collections::BTreeMap<String, Vec<(PathBuf, u64)>> = Default::default();
        for e in self.files.iter().filter(|e| *e.folder == *home && e.lock.is_none() && !e.cloud) {
            let n = e.name.to_lowercase();
            if matches!(ext_of(&n), "tmp" | "crdownload" | "part" | "partial" | "download" | "opdownload" | "ini") { continue; }
            if e.mtime.and_then(|t| t.elapsed().ok()).is_none_or(|t| t < age) { continue; }
            m.entry(e.cat.to_string()).or_default().push((e.path(), e.size));
        }
        Some(Tidy { home, groups: m.into_iter().map(|(c, v)| { let on = c != NO_CATEGORY; (c, v, on) }).collect() })
    }

    pub fn tidy_open(&mut self) {
        match self.tidy_plan(FRESH) {
            Some(t) if !t.groups.is_empty() => self.more.tidy = Some(t),
            _ => self.more.toast = more::Toast::new("Downloads sudah rapi, tidak ada file yang tercecer".into(), vec![]),
        }
    }

    /// Setelah pindai pertama, kalau dinyalakan. Hanya yang sudah lebih dari sehari supaya download barumu tidak tiba-tiba pindah.
    pub fn tidy_auto(&mut self, ctx: &egui::Context) {
        if !self.cfg.auto_tidy || std::mem::replace(&mut self.more.tidied, true) { return; }
        if let Some(t) = self.tidy_plan(std::time::Duration::from_secs(86400)) { self.tidy_run(ctx, t); }
    }

    fn tidy_run(&mut self, ctx: &egui::Context, t: Tidy) {
        let steps: Vec<_> = t.groups.into_iter().filter(|g| g.2).flat_map(|(c, v, _)| { let d = t.home.join(&c); v.into_iter().map(move |f| (f.0, d.clone())) }).collect();
        self.shift(ctx, steps, true);
    }

    pub fn tidy_modal(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.more.tidy.take() else { return };
        let (mut go, mut no, mut auto) = (false, false, self.cfg.auto_tidy);
        let n: usize = t.groups.iter().filter(|g| g.2).map(|g| g.1.len()).sum();
        let hide = modal("rapikan", ctx, 520.0, |ui| {
            ui.heading("Rapikan Downloads");
            ui.add(egui::Label::new(RichText::new("File yang tercecer dipilah ke folder menurut jenisnya. Isi folder yang sudah ada tidak diubah, dan semuanya bisa diurungkan.").color(muted())).wrap());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 340.0).max(140.0)).auto_shrink([false, true]).show(ui, |ui| for (c, v, on) in &mut t.groups {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), egui::Sense::click());
                ui.painter().rect_filled(r, 12.0, if resp.hovered() { hover() } else { bg() });
                paint_tick(ui, egui::pos2(r.left() + 22.0, r.center().y), *on);
                badge(ui, egui::Rect::from_center_size(egui::pos2(r.left() + 58.0, r.center().y), egui::vec2(32.0, 32.0)), c, self.color(c));
                more::put(ui, ui.painter(), format!("{} file ke folder {c}", num(v.len())), 14.5, ink(), r.min + egui::vec2(86.0, 8.0), r.width() - 180.0);
                let names: Vec<_> = v.iter().take(3).map(|p| p.0.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
                more::put(ui, ui.painter(), names.join(", "), 12.5, muted(), r.min + egui::vec2(86.0, 28.0), r.width() - 100.0);
                ui.painter().text(egui::pos2(r.right() - 12.0, r.top() + 17.0), egui::Align2::RIGHT_CENTER, human(v.iter().map(|x| x.1).sum()), egui::FontId::proportional(13.0), muted());
                if resp.clicked() { *on ^= true; }
            });
            ui.add_space(6.0);
            toggle(ui, &mut auto, "Rapikan otomatis tiap Rapiin dibuka, untuk file yang sudah lebih dari sehari");
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = ui.add_enabled(n > 0 && self.rx.is_none(), primary(format!("Rapikan {} file", num(n)), solid())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if auto != self.cfg.auto_tidy { self.cfg.auto_tidy = auto; self.more.tidied = true; self.save(); }
        if go { return self.tidy_run(ctx, t); }
        if !(no || hide) { self.more.tidy = Some(t); }
    }
}
