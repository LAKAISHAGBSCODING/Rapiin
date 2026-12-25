//! Dua tab berdampingan. Daftar filenya tetap satu; yang dua cuma cara melihatnya, jadi tidak menambah beban.
//! Tab yang sedang dipakai memakai keadaan utama App, tab satunya disimpan di Pane dan ditukar sebentar saat digambar.

use super::*;
use egui::DragAndDrop;

/// Keadaan satu tab laptop yang sedang tidak dipakai.
#[derive(Default)]
pub struct Pane {
    pub inside: Vec<Arc<std::path::Path>>,
    entered: bool,
    loose: Vec<usize>,
    albums: Vec<Album>,
    scope: (Option<String>, Option<usize>),
    view: Vec<usize>,
    shown: u64,
    media: bool,
    label: Option<String>,
    cat: Option<String>,
    search: String,
    min: (f32, u32),
    tip: Option<usize>,
    show: Option<Show>,
    sort: Option<(Sort, bool)>,
    look: (u8, u8, bool, bool),
    pub order: Vec<u32>,
    ordered: Option<(Sort, bool)>,
    pub stale: bool,
    twin: Option<twin::Twin>,
    /// Jumlah file saat terakhir disusun, pengaman kalau daftarnya berubah
    count: usize,
}

/// Tab yang menemani tab sekarang. `pane` hanya ada kalau dua-duanya tab laptop.
pub struct Pair { pub id: u64, pub pane: Option<Box<Pane>> }

impl App {
    /// Tukar keadaan tab yang dipakai dengan yang disimpan.
    pub fn pane_swap(&mut self, p: &mut Pane) {
        use std::mem::swap;
        swap(&mut self.inside, &mut p.inside);
        swap(&mut self.entered, &mut p.entered);
        swap(&mut self.loose, &mut p.loose);
        swap(&mut self.albums, &mut p.albums);
        swap(&mut self.scope, &mut p.scope);
        swap(&mut self.view, &mut p.view);
        swap(&mut self.shown, &mut p.shown);
        swap(&mut self.media, &mut p.media);
        swap(&mut self.label, &mut p.label);
        swap(&mut self.cat, &mut p.cat);
        swap(&mut self.search, &mut p.search);
        swap(&mut self.min_mb, &mut p.min.0);
        swap(&mut self.min_age, &mut p.min.1);
        swap(&mut self.tip, &mut p.tip);
        swap(&mut self.order, &mut p.order);
        swap(&mut self.stale, &mut p.stale);
        swap(&mut self.more.twin, &mut p.twin);
        let c = &mut self.cfg;
        let look = std::mem::replace(&mut p.look, (c.view, c.sort, c.by_folder, c.flat));
        (c.view, c.sort, c.by_folder, c.flat) = look;
        self.show = p.show.replace(self.show).unwrap_or(Show::All);
        self.sort = p.sort.replace(self.sort).unwrap_or(self.sort);
        self.ordered = p.ordered.replace(self.ordered).unwrap_or(self.ordered);
        let n = std::mem::replace(&mut p.count, self.files.len());
        if self.data || n != self.files.len() { self.stale = true; self.order.clear(); }
    }

    fn spot_of(&self, id: u64) -> Option<usize> { self.cfg.tabs.iter().position(|t| t.id == id) }

    /// Tab yang menemani, kalau sedang berdampingan.
    pub fn mate(&self) -> Option<usize> { self.more.pair.as_ref().and_then(|p| self.spot_of(p.id)) }

    /// Pindahkan pemakaian ke tab satunya, tanpa memuat ulang apa pun.
    pub fn flip(&mut self) {
        let Some(k) = self.mate() else { self.more.pair = None; return };
        self.tab_keep();
        let me = self.tab_id();
        let mut d = self.more.pair.take().unwrap();
        if let Some(p) = &mut d.pane { self.pane_swap(p); }
        d.id = me;
        (self.more.pair, self.cfg.tab_on) = (Some(d), k);
        self.tab = if self.on_phone_tab() { Tab::Phone } else { Tab::Files };
    }

    /// Tampilkan tab k sebagai yang dipakai, ditemani tab o.
    pub fn stage(&mut self, k: usize, o: usize) {
        let (a, b) = (self.cfg.tabs[k].clone(), self.cfg.tabs[o].clone());
        self.more.pair = None;
        // Isi HP cuma dibuka satu dalam satu waktu.
        if k == o || (a.phone.is_some() && b.phone.is_some()) { return self.tab_use(k); }
        self.cfg.tab_on = k;
        let mut pane = None;
        match (&a.phone, &b.phone) {
            (Some(n), _) => { self.tab_fill(&b); self.tab = Tab::Phone; self.phone_show(n); }
            (_, Some(n)) => { self.tab_fill(&a); self.tab = Tab::Files; self.phone_show(n); }
            _ => {
                self.tab_fill(&b);
                let mut p = Box::new(Pane::default());
                self.pane_swap(&mut p);
                self.tab_fill(&a);
                self.tab = Tab::Files;
                pane = Some(p);
            }
        }
        self.more.pair = Some(Pair { id: b.id, pane });
    }

    /// Tombol dua panel: HP kalau ada, kalau tidak tab sebelahnya, kalau tidak ada juga dibuatkan.
    pub fn pair_toggle(&mut self) {
        if self.more.pair.take().is_some() { let k = self.cfg.tab_on; return self.tab_use(k); }
        self.tab_keep();
        let (k, n) = (self.cfg.tab_on, self.cfg.tabs.len());
        let phone = self.on_phone_tab();
        let near = |want: &dyn Fn(&SavedTab) -> bool| (k + 1..n).chain((0..k).rev()).find(|&i| want(&self.cfg.tabs[i]));
        let o = if phone { near(&|t| t.phone.is_none()) } else { near(&|t| t.phone.is_some()) };
        let (k, o) = match o {
            Some(o) => (k, o),
            None if phone => { let t = self.tab_blank(None); self.cfg.tabs.insert(k, t); (k + 1, k) }
            None => match self.more.phone.list.first().map(|x| x.name.clone()) {
                Some(name) => { let t = self.tab_blank(Some(name)); self.cfg.tabs.insert(k + 1, t); (k, k + 1) }
                None => match near(&|_| true) { Some(o) => (k, o), None => { let t = self.tab_blank(None); self.cfg.tabs.insert(k + 1, t); (k, k + 1) } },
            },
        };
        self.stage(k, o);
        self.save();
    }

    /// Dua tab di satu halaman. false kalau ternyata tinggal satu.
    pub fn pair_page(&mut self, ui: &mut Ui) {
        self.tab_part();
        self.tab_bar(ui);
        let ctx = ui.ctx().clone();
        self.more.barred = true;
        if self.mate().is_none() { self.more.pair = None; self.one(ui); self.more.barred = false; return; }
        let all = ui.available_rect_before_wrap();
        const GAP: f32 = 17.0;
        let w = (all.width() - GAP) / 2.0;
        let half = |right: bool| egui::Rect::from_min_size(all.min + egui::vec2(if right { w + GAP } else { 0.0 }, 0.0), egui::vec2(w, all.height()));
        ui.painter().vline(all.center().x, all.y_range(), egui::Stroke::new(1.0_f32, line()));
        let side = |a: &App| a.mate().is_some_and(|m| m < a.cfg.tab_on);
        // Yang diklik jadi yang dipakai, sebelum kliknya diproses.
        if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(half(!side(self))) { self.flip(); }
        self.thumbs.hold = true;
        // Selalu kiri dulu baru kanan. Kalau urutannya ikut berganti, klik pertama di panel satunya tidak terbaca.
        for right in [false, true] {
            if self.mate().is_none() || !matches!(self.tab, Tab::Files | Tab::Phone) { break; }
            if side(self) == right { self.half(ui, half(right)); continue; }
            // Tombol keyboard hanya untuk tab yang dipakai.
            let keys = ctx.input_mut(|i| std::mem::take(&mut i.events));
            self.more.quiet = true;
            self.flip();
            let now = self.tab_id();
            self.half(ui, half(right));
            if self.tab_id() == now && self.mate().is_some() && matches!(self.tab, Tab::Files | Tab::Phone) { self.flip(); }
            self.more.quiet = false;
            ctx.input_mut(|i| i.events = keys);
        }
        self.thumbs.hold = false;
        self.more.barred = false;
    }

    fn one(&mut self, ui: &mut Ui) { if self.tab == Tab::Phone { self.phone_page(ui) } else { self.files_tab(ui) } }

    fn half(&mut self, ui: &mut Ui, r: egui::Rect) {
        let id = self.tab_id();
        let ctx = ui.ctx().clone();
        ui.scope_builder(egui::UiBuilder::new().max_rect(r).id_salt(("panel", id)), |ui| {
            ui.set_clip_rect(r.expand(3.0).intersect(ui.clip_rect()));
            self.one(ui);
        });
        // Dilepas di mana saja di panel ini, selain di folder yang sudah menerimanya.
        let Some(from) = transfer::carried(&ctx) else { return };
        if from == id || !ui.rect_contains_pointer(r) { return; }
        ui.painter().rect_stroke(r.expand(2.0), 12.0, egui::Stroke::new(2.0_f32, accent()), egui::StrokeKind::Inside);
        if !ui.input(|i| i.pointer.any_released()) { return; }
        if self.tab == Tab::Phone {
            if let Some(h) = DragAndDrop::take_payload::<transfer::Haul>(&ctx) { self.phone_put(h.0.clone(), None); }
        } else if let Some(d) = self.here() { self.land(&ctx, d); } else {
            DragAndDrop::clear_payload(&ctx);
            self.more.toast = more::Toast::new("Buka folder tujuannya dulu di panel ini, baru lepaskan filenya".into(), vec![]);
        }
    }
}
