//! Tab di halaman File. Tiap tab menyimpan folder, kategori, pencarian, dan urutannya sendiri.

use super::*;

const MAX: usize = 12;
const SHOWS: [Show; 4] = [Show::All, Show::Free, Show::Locked, Show::Selected];

fn next_id() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

fn label(t: &SavedTab) -> (&'static str, String) {
    if let Some(n) = &t.phone { return (ic::DEVICE_MOBILE, n.clone()); }
    if !t.search.trim().is_empty() { return (ic::MAGNIFYING_GLASS, t.search.trim().to_string()); }
    if let Some(p) = t.inside.last() {
        let p = std::path::Path::new(p);
        return (ic::FOLDER, p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()));
    }
    if let Some(i) = t.tip { return (if i == SHOTS { ic::CAMERA } else { ic::SPARKLE }, TIPS[i].0.into()); }
    if let Some(l) = &t.label { return (ic::TAG, l.clone()); }
    if let Some(c) = &t.cat { return (ic::TAG, c.clone()); }
    (ic::FILES, "Semua file".into())
}

impl App {
    fn tab_now(&self) -> SavedTab {
        SavedTab {
            phone: None,
            inside: self.inside.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            cat: self.cat.clone(), search: self.search.clone(),
            view: self.cfg.view, sort: SORTS.iter().position(|s| (s.0, s.1) == self.sort).unwrap_or(self.cfg.sort as usize) as u8,
            by_folder: self.cfg.by_folder, flat: self.cfg.flat, min_mb: self.min_mb, min_age: self.min_age,
            tip: self.tip, label: self.label.clone(), show: SHOWS.iter().position(|s| *s == self.show).unwrap_or(0) as u8,
            id: self.cfg.tabs.get(self.cfg.tab_on).map_or(0, |t| t.id),
        }
    }

    /// Tab kosong yang belum dipasang.
    pub fn tab_blank(&self, phone: Option<String>) -> SavedTab {
        let now = self.tab_now();
        SavedTab { id: next_id(), phone, view: now.view, sort: now.sort, by_folder: now.by_folder, flat: now.flat, ..Default::default() }
    }

    pub fn tab_use(&mut self, k: usize) {
        // Sedang berdampingan: tab yang dipilih menggantikan panel yang dipakai, panel satunya tetap.
        if let Some(o) = self.mate() { return if o == k { self.flip() } else { self.stage(k, o) }; }
        self.cfg.tab_on = k;
        let t = self.cfg.tabs[k].clone();
        // Tab HP punya isinya sendiri; keadaan tab laptop tidak disentuh.
        if let Some(n) = &t.phone { self.tab = Tab::Phone; return self.phone_show(n); }
        if self.tab == Tab::Phone { self.tab = Tab::Files; }
        self.tab_fill(&t);
    }

    /// Muat keadaan tab laptop ini.
    pub fn tab_fill(&mut self, t: &SavedTab) {
        let t = t.clone();
        self.inside = t.inside.iter().map(|p| std::path::Path::new(p).into()).collect();
        self.label = t.label;
        (self.cat, self.search, self.tip, self.show) = (t.cat, t.search, t.tip, SHOWS[(t.show as usize).min(3)]);
        (self.cfg.view, self.cfg.sort, self.cfg.by_folder, self.cfg.flat) = (t.view, t.sort, t.by_folder, t.flat);
        if let Some(s) = SORTS.get(t.sort as usize) { self.sort = (s.0, s.1); }
        (self.min_mb, self.min_age) = (t.min_mb, t.min_age);
        // Kategori ikut berganti bersama tabnya, jadi folder yang terbuka tidak boleh direset.
        self.scope = (self.cat.clone(), self.tip);
        (self.entered, self.stale, self.more.last, self.more.hover) = (false, true, None, None);
    }

    /// Dipanggil sekali saat Rapiin dibuka.
    pub fn tabs_start(&mut self) {
        // Tab HP tidak dibawa ke pembukaan berikutnya, karena HP-nya belum tentu tercolok.
        self.cfg.tabs.retain(|t| t.phone.is_none());
        for t in &mut self.cfg.tabs { t.id = next_id(); }
        if self.cfg.tabs.is_empty() {
            self.cfg.tabs = vec![SavedTab { id: next_id(), ..self.tab_now() }];
        }
        let k = self.cfg.tab_on.min(self.cfg.tabs.len() - 1);
        self.tab_use(k);
    }

    /// Catat keadaan tab yang sedang terbuka.
    pub fn tab_keep(&mut self) {
        let (k, t) = (self.cfg.tab_on, self.tab_now());
        if self.on_phone_tab() { return; }
        if let Some(x) = self.cfg.tabs.get_mut(k) { if *x != t { *x = t; } }
    }

    pub fn on_phone_tab(&self) -> bool { self.cfg.tabs.get(self.cfg.tab_on).is_some_and(|t| t.phone.is_some()) }

    /// Membuka folder laptop selagi di tab HP: isinya ditaruh di tab laptop, tab HP tetap ada.
    pub fn tab_part(&mut self) {
        if self.tab != Tab::Files || !self.on_phone_tab() { return; }
        // Sedang berdampingan dengan tab laptop: keadaannya sudah di tangan, tinggal berpindah.
        if self.mate().is_some() { return self.flip(); }
        let now = self.tab_now();
        let k = match (0..self.cfg.tab_on).rev().chain(self.cfg.tab_on..self.cfg.tabs.len()).find(|&k| self.cfg.tabs[k].phone.is_none()) {
            Some(k) => k,
            None => { self.cfg.tabs.insert(0, SavedTab { id: next_id(), ..Default::default() }); 0 }
        };
        self.cfg.tabs[k] = SavedTab { id: self.cfg.tabs[k].id, ..now };
        self.cfg.tab_on = k;
    }

    /// Tab milik HP ini: dibuka kalau sudah ada, dibuat di sebelah tab sekarang kalau belum.
    pub fn tab_phone(&mut self, name: &str) {
        self.tab_part();
        self.tab_keep();
        let k = match self.cfg.tabs.iter().position(|t| t.phone.as_deref() == Some(name)) {
            Some(k) => k,
            None => { let k = (self.cfg.tab_on + 1).min(self.cfg.tabs.len()); self.cfg.tabs.insert(k, SavedTab { id: next_id(), phone: Some(name.into()), ..Default::default() }); k }
        };
        self.tab_use(k);
    }

    /// HP dicabut: tabnya ikut hilang.
    pub fn tab_unplug(&mut self, name: &str) {
        let Some(k) = self.cfg.tabs.iter().position(|t| t.phone.as_deref() == Some(name)) else { return };
        if self.cfg.tabs.len() == 1 { self.cfg.tabs.push(SavedTab { id: next_id(), ..Default::default() }); }
        let seen = self.tab;
        self.tab_close(k);
        if !matches!(seen, Tab::Phone) { self.tab = seen; }
    }

    pub fn tab_id(&self) -> u64 {
        self.cfg.tabs.get(self.cfg.tab_on).map_or(0, |t| t.id)
    }

    /// Tab baru di sebelah tab ini; `at` = langsung membuka folder itu.
    pub fn tab_new(&mut self, at: Option<PathBuf>) {
        if self.cfg.tabs.len() >= MAX {
            self.note = Some((format!("Sudah ada {MAX} tab. Tutup salah satu dulu."), true));
            return;
        }
        self.tab_keep();
        let now = self.tab_now();
        let mut t = SavedTab { id: next_id(), view: now.view, sort: now.sort, by_folder: now.by_folder, flat: now.flat, ..Default::default() };
        if let Some(p) = at {
            // Folder dari daftar yang sedang disaring: saringannya ikut, supaya isinya sama dengan yang diklik.
            t = SavedTab { id: t.id, search: String::new(), ..now };
            t.inside.push(p.to_string_lossy().into_owned());
        }
        let k = (self.cfg.tab_on + 1).min(self.cfg.tabs.len());
        self.cfg.tabs.insert(k, t);
        self.tab_use(k);
        self.save();
    }

    fn tab_close(&mut self, k: usize) {
        if self.cfg.tabs.len() < 2 { return; }
        self.tab_keep();
        // Salah satu panel ditutup: yang tersisa tampil penuh.
        if self.more.pair.is_some() { if k == self.cfg.tab_on { self.flip(); } if self.mate() == Some(k) || self.mate().is_none() { self.more.pair = None; let on = self.cfg.tab_on; self.tab_use(on); } }
        let gone = self.cfg.tabs.remove(k);
        if gone.phone.is_some() { self.phone_rest(); }
        let on = self.cfg.tab_on;
        if k == on { self.tab_use(k.min(self.cfg.tabs.len() - 1)); } else if k < on { self.cfg.tab_on -= 1; }
        self.save();
    }

    fn tab_go(&mut self, k: usize) {
        if k == self.cfg.tab_on { return; }
        self.tab_keep();
        self.tab_use(k);
        self.save();
    }

    pub fn tab_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        if !matches!(self.tab, Tab::Files | Tab::Phone) || self.deleting || self.confirm.is_some() || self.report.is_some() || self.more.busy_window() { return; }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Backslash)) { self.pair_toggle(); }
        let n = self.cfg.tabs.len();
        let (new, close, back, next, find) = ctx.input_mut(|i| (
            i.consume_key(Modifiers::COMMAND, Key::T), i.consume_key(Modifiers::COMMAND, Key::W),
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab), i.consume_key(Modifiers::COMMAND, Key::Tab),
            i.consume_key(Modifiers::COMMAND, Key::F),
        ));
        if new { self.tab_new(None); }
        if close { self.tab_close(self.cfg.tab_on); }
        if back { self.tab_go((self.cfg.tab_on + n - 1) % n); } else if next { self.tab_go((self.cfg.tab_on + 1) % n); }
        if find && self.tab == Tab::Files { ctx.memory_mut(|m| m.request_focus(egui::Id::new(("cari", self.tab_id())))); }
    }

    pub fn tab_bar(&mut self, ui: &mut Ui) {
        self.tab_keep();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
        drag_area(ui, bar, "seret-tab");
        let n = self.cfg.tabs.len();
        let w = ((bar.width() - 84.0) / n as f32).min(190.0);
        let mate = self.mate();
        let mut side = None;
        let (mut go, mut close, mut only, mut copy, mut new) = (None, None, None, None, false);
        for (k, t) in self.cfg.tabs.iter().enumerate() {
            let on = k == self.cfg.tab_on;
            let r = egui::Rect::from_min_size(bar.min + egui::vec2(k as f32 * w, 0.0), egui::vec2(w - 4.0, 32.0));
            let id = egui::Id::new(("tab", t.id));
            let resp = ui.interact(r, id, egui::Sense::click());
            let over = resp.hovered() || ui.rect_contains_pointer(r);
            let p = ui.painter();
            if on || mate == Some(k) { p.rect_filled(r, 10.0, card_bg()); } else if over { p.rect_filled(r, 10.0, fill()); }
            let (icon, name) = label(t);
            let c = if on { ink() } else { muted() };
            p.text(egui::pos2(r.left() + 18.0, r.center().y), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(15.0), if on { accent() } else { c });
            let x = n > 1 && (on || over) && w > 70.0;
            if w > 60.0 { more::put(ui, p, name.clone(), 14.0, c, egui::pos2(r.left() + 34.0, r.center().y - 9.0), r.width() - 42.0 - if x { 20.0 } else { 0.0 }); }
            if x {
                let b = egui::Rect::from_center_size(egui::pos2(r.right() - 16.0, r.center().y), egui::vec2(20.0, 20.0));
                let xr = ui.interact(b, id.with("x"), egui::Sense::click()).on_hover_text("Tutup tab (Ctrl+W)");
                if xr.hovered() { ui.painter().circle_filled(b.center(), 10.0, hover()); }
                ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, ic::X, egui::FontId::proportional(11.0), muted());
                if xr.clicked() { close = Some(k); }
            }
            if resp.clicked() { go = Some(k); }
            if resp.middle_clicked() { close = Some(k); }
            resp.on_hover_text(t.inside.last().cloned().unwrap_or(name)).context_menu(|ui| {
                if !on && mate != Some(k) && ui.button("Tampilkan berdampingan").clicked() { side = Some(k); ui.close_menu(); }
                if t.phone.is_none() && ui.button("Duplikat tab").clicked() { copy = Some(k); ui.close_menu(); }
                if ui.add_enabled(n > 1, Button::new("Tutup tab")).clicked() { close = Some(k); ui.close_menu(); }
                if ui.add_enabled(n > 1, Button::new("Tutup tab lainnya")).clicked() { only = Some(k); ui.close_menu(); }
            });
        }
        let b = egui::Rect::from_min_size(bar.min + egui::vec2(n as f32 * w, 0.0), egui::vec2(32.0, 32.0));
        let plus = ui.interact(b, egui::Id::new("tab-baru"), egui::Sense::click()).on_hover_text("Tab baru (Ctrl+T)");
        if plus.hovered() { ui.painter().rect_filled(b, 10.0, fill()); }
        ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, ic::PLUS, egui::FontId::proportional(16.0), accent());
        new |= plus.clicked();
        // Dua tab sekaligus.
        let b = egui::Rect::from_min_size(egui::pos2(bar.right() - 34.0, bar.top()), egui::vec2(32.0, 32.0));
        let two = ui.interact(b, egui::Id::new("dua-panel"), egui::Sense::click()).on_hover_text(if mate.is_some() { "Kembali ke satu tab (Ctrl+\\)" } else { "Tampilkan dua tab berdampingan (Ctrl+\\)" });
        if two.hovered() || mate.is_some() { ui.painter().rect_filled(b, 10.0, if mate.is_some() { pick() } else { fill() }); }
        ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, ic::COLUMNS, egui::FontId::proportional(18.0), accent());
        if two.clicked() { return self.pair_toggle(); }
        if let Some(o) = side { self.tab_keep(); let k = self.cfg.tab_on; self.stage(k, o); return; }

        if let Some(k) = copy {
            self.tab_go(k);
            if n < MAX {
                self.cfg.tabs.insert(k + 1, SavedTab { id: next_id(), ..self.cfg.tabs[k].clone() });
                self.tab_go(k + 1);
            }
        } else if let Some(k) = only {
            self.more.pair = None;
            self.tab_go(k);
            let t = self.cfg.tabs[k].clone();
            (self.cfg.tabs, self.cfg.tab_on) = (vec![t], 0);
            self.phone_rest();
            self.save();
        } else if let Some(k) = close { self.tab_close(k) } else if new { self.tab_new(None) } else if let Some(k) = go { self.tab_go(k) }
    }
}
