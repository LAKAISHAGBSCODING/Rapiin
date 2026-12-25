//! Label warna: tandai file, lalu buka semuanya dari menu kiri.

use super::more::modal;
use super::*;

pub struct Edit { old: Option<usize>, text: String, color: [u8; 3], err: Option<&'static str> }

const DYES: [[u8; 3]; 8] = [[255, 69, 58], [255, 159, 10], [255, 204, 0], [52, 199, 89], [48, 176, 199], [10, 132, 255], [175, 82, 222], [142, 142, 147]];

pub fn rgb(c: [u8; 3]) -> Color32 { Color32::from_rgb(c[0], c[1], c[2]) }

impl App {
    /// Warna label yang terpasang di file ini.
    pub fn marks(&self, e: &Entry) -> Vec<Color32> {
        if self.cfg.tagged.is_empty() { return vec![]; }
        self.cfg.tagged.get(&e.n()).into_iter().flatten().filter_map(|t| self.cfg.labels.iter().find(|l| l.0 == *t)).map(|l| rgb(l.1)).collect()
    }

    pub(super) fn label_menu(&self, ui: &mut Ui, v: &[usize], acts: &mut Vec<Act>) {
        for (n, c) in &self.cfg.labels {
            let on = !v.is_empty() && v.iter().all(|&i| self.cfg.tagged.get(&self.files[i].n()).is_some_and(|t| t.contains(n)));
            let r = ui.button(format!("      {n}{}", if on { format!("  {}", ic::CHECK) } else { String::new() }));
            ui.painter().circle_filled(r.rect.left_center() + egui::vec2(16.0, 0.0), 6.0, rgb(*c));
            if r.clicked() { acts.push(Act::Tag(v.to_vec(), n.clone(), !on)); ui.close_menu(); }
        }
        ui.separator();
        if ui.button("Label baru...").clicked() { acts.push(Act::NewLabel); ui.close_menu(); }
    }

    pub fn tag(&mut self, v: &[usize], name: &str, on: bool) {
        for &i in v {
            let n = self.files[i].n();
            let t = self.cfg.tagged.entry(n.clone()).or_default();
            t.retain(|x| x != name);
            if on { t.push(name.into()); }
            if t.is_empty() { self.cfg.tagged.remove(&n); }
        }
        self.stale |= self.label.is_some();
        self.save();
    }

    pub fn new_label(&mut self) {
        let used = self.cfg.labels.len();
        self.more.label = Some(Edit { old: None, text: String::new(), color: DYES[used % DYES.len()], err: None });
    }

    /// Bagian Label di menu kiri.
    pub fn side_labels(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.set_height(22.0);
            ui.add_space(10.0);
            ui.label(RichText::new("Label").size(12.5).color(muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                if ui.add(Button::new(RichText::new(ic::PLUS).size(15.0).color(accent())).frame(false)).on_hover_text("Label baru").clicked() { self.new_label(); }
            });
        });
        for (k, (n, c)) in self.cfg.labels.clone().into_iter().enumerate() {
            let on = self.tab == Tab::Files && self.label.as_ref() == Some(&n);
            let (r, resp) = side::row(ui, on, false);
            if on { ui.painter().circle_filled(egui::pos2(r.left() + 30.0, r.center().y), 8.5, Color32::WHITE); }
            ui.painter().circle_filled(egui::pos2(r.left() + 30.0, r.center().y), 6.5, rgb(c));
            ui.painter().text(egui::pos2(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, &n, egui::FontId::proportional(14.5), if on { Color32::WHITE } else { ink() });
            let count = self.cfg.tagged.values().filter(|t| t.contains(&n)).count();
            if count > 0 { side::tail(ui, r, num(count), on); }
            if transfer::landing(ui, r) {
                // Diseret ke label: ditandai, tidak dipindah.
                if let Some(h) = egui::DragAndDrop::take_payload::<transfer::Haul>(ui.ctx()) {
                    let v: Vec<usize> = (0..self.files.len()).filter(|&i| h.0.iter().any(|p| self.files[i].folder.starts_with(p) || self.files[i].path() == *p)).collect();
                    self.tag(&v, &n, true);
                    self.more.toast = more::Toast::new(format!("{} file diberi label {n}", num(v.len())), vec![]);
                }
            }
            if resp.clicked() {
                self.tab = Tab::Files;
                self.inside.clear();
                (self.cat, self.tip, self.show, self.min_mb, self.min_age) = (None, None, Show::All, 0.0, 0);
                (self.label, self.stale, self.cfg.by_folder) = (Some(n.clone()), true, false);
                self.search.clear();
            }
            resp.context_menu(|ui| {
                if ui.button("Ubah nama atau warna").clicked() { self.more.label = Some(Edit { old: Some(k), text: n.clone(), color: c, err: None }); ui.close_menu(); }
                if ui.button(RichText::new("Hapus label").color(danger())).on_hover_text("Filenya tidak ikut terhapus").clicked() {
                    self.cfg.labels.remove(k);
                    for t in self.cfg.tagged.values_mut() { t.retain(|x| *x != n); }
                    self.cfg.tagged.retain(|_, t| !t.is_empty());
                    if self.label.as_ref() == Some(&n) { (self.label, self.stale) = (None, true); }
                    self.save();
                    ui.close_menu();
                }
            });
        }
    }

    pub fn label_modal(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.more.label.take() else { return };
        let (mut go, mut no) = (false, false);
        let hide = modal("label", ctx, 380.0, |ui| {
            ui.heading(if e.old.is_some() { "Ubah label" } else { "Label baru" });
            let t = ui.add(egui::TextEdit::singleline(&mut e.text).id(egui::Id::new("nama-label")).hint_text("Misalnya Kuliah").char_limit(24).margin(egui::Margin::symmetric(12, 9)).desired_width(f32::INFINITY));
            if !t.has_focus() && !t.lost_focus() { t.request_focus(); }
            go = t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.horizontal(|ui| for d in DYES {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::click());
                ui.painter().circle_filled(r.center(), 12.0, rgb(d));
                if d == e.color { ui.painter().circle_stroke(r.center(), 15.5, egui::Stroke::new(2.0_f32, rgb(d))); }
                if resp.clicked() { e.color = d; }
            });
            if let Some(t) = e.err { ui.label(RichText::new(t).color(danger())); }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go |= ui.add(primary("Simpan", solid())).clicked();
                no = ui.button("Batal").clicked();
            });
        });
        if go {
            let n = e.text.trim().to_string();
            if n.is_empty() { e.err = Some("Isi dulu namanya."); }
            else if self.cfg.labels.iter().enumerate().any(|(k, l)| Some(k) != e.old && l.0.to_lowercase() == n.to_lowercase()) { e.err = Some("Label itu sudah ada."); }
            else {
                match e.old {
                    Some(k) => {
                        let was = std::mem::replace(&mut self.cfg.labels[k], (n.clone(), e.color)).0;
                        for t in self.cfg.tagged.values_mut().flatten() { if *t == was { *t = n.clone(); } }
                        if self.label.as_ref() == Some(&was) { self.label = Some(n); }
                    }
                    None => self.cfg.labels.push((n, e.color)),
                }
                self.save();
                return;
            }
        }
        if !(no || hide) { self.more.label = Some(e); }
    }
}
