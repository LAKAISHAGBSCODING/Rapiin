//! Cek isi sama di satu folder: file yang isinya identik ditandai per kelompok walaupun namanya beda.

use super::*;

/// Tempat pengecekan; pindah dari sini berarti tandanya selesai dipakai.
pub type Spot = (u64, Option<Arc<std::path::Path>>, Option<String>, Option<usize>, Option<String>);

pub struct Twin {
    at: Spot,
    groups: Vec<Vec<(String, u64, Option<SystemTime>)>>,
    /// alamat -> (nomor kelompok, yang disarankan disimpan)
    by: HashMap<String, (usize, bool)>,
    pub spare: u64,
}

const DYES: [Color32; 7] = [
    Color32::from_rgb(0, 113, 240), Color32::from_rgb(200, 90, 0), Color32::from_rgb(20, 135, 65), Color32::from_rgb(160, 60, 205),
    Color32::from_rgb(210, 40, 95), Color32::from_rgb(0, 125, 145), Color32::from_rgb(130, 100, 60),
];

/// Namanya seperti hasil salinan: "foto (1).jpg", "foto - Copy.jpg", "Salinan foto.jpg".
fn copyish(name: &str) -> bool {
    let n = name.to_lowercase();
    let stem = n.rfind('.').filter(|i| *i > 0).map_or(n.as_str(), |i| &n[..i]).trim_end();
    let numbered = stem.strip_suffix(')').and_then(|s| s.rsplit_once('(')).is_some_and(|(a, d)| !a.trim().is_empty() && !d.is_empty() && d.len() < 4 && d.chars().all(|c| c.is_ascii_digit()));
    numbered || stem.ends_with("copy") || stem.ends_with("salinan") || n.starts_with("copy of") || n.starts_with("salinan")
}

impl App {
    fn spot(&self) -> Spot { (self.tab_id(), self.inside.last().cloned(), self.cat.clone(), self.tip, self.label.clone()) }

    pub fn twin_start(&mut self, ctx: &egui::Context, list: &[usize]) {
        if self.rx.is_some() { return; }
        let items: Vec<_> = list.iter().map(|&i| &self.files[i]).filter(|e| !e.cloud && !e.in_app).map(|e| (e.path(), e.n(), e.size, e.mtime)).collect();
        self.more.twin = None;
        self.more.twin_for = Some(self.spot());
        self.busy = "Membandingkan isi file...".into();
        self.spawn(ctx, move |send, cancel| {
            let g = crate::dup::duplicates(&items, dup_memo(), cancel, |sure, a, b| send(Msg::Progress(format!("{} {a} dari {b}", if sure { "Memastikan yang sama..." } else { "Membandingkan isi file..." }))));
            send(Msg::Dups(g));
        });
    }

    pub fn twin_done(&mut self, at: Spot, g: Vec<Vec<String>>) {
        let place = at.1.as_ref().and_then(|p| p.file_name()).map_or("di sini".into(), |n| format!("di {}", n.to_string_lossy()));
        if g.is_empty() { self.more.toast = more::Toast::new(format!("Tidak ada file yang isinya sama {place}"), vec![]); return; }
        if at != self.spot() || self.tab != Tab::Files { self.more.toast = more::Toast::new(format!("{} kelompok file isinya sama {place}. Buka lagi dan cek ulang untuk melihatnya", num(g.len())), vec![]); return; }
        let want: std::collections::HashSet<&str> = g.iter().flatten().map(|s| s.as_str()).collect();
        let info: HashMap<String, (u64, Option<SystemTime>)> = self.files.iter().map(|e| (e.n(), (e.size, e.mtime))).filter(|x| want.contains(x.0.as_str())).collect();
        let groups = g.iter().map(|v| v.iter().filter_map(|n| info.get(n).map(|i| (n.clone(), i.0, i.1))).collect()).collect();
        self.more.twin = Some(Twin { at, groups, by: HashMap::new(), spare: 0 });
        (self.stale, self.data) = (true, true);
    }

    /// File yang sudah dihapus, pindah, atau berubah isinya tidak lagi dianggap sama.
    pub fn twin_check(&mut self) {
        let Some(mut t) = self.more.twin.take() else { return };
        if t.at != self.spot() { self.stale = true; return; }
        if !self.data && !t.by.is_empty() { self.more.twin = Some(t); return; }
        let want: std::collections::HashSet<&str> = t.groups.iter().flatten().map(|x| x.0.as_str()).collect();
        let ix: HashMap<String, usize> = self.files.iter().enumerate().map(|(i, e)| (e.n(), i)).filter(|x| want.contains(x.0.as_str())).collect();
        for g in &mut t.groups { g.retain(|x| ix.get(&x.0).is_some_and(|&i| self.files[i].size == x.1 && self.files[i].mtime == x.2)); }
        t.groups.retain(|g| g.len() > 1);
        (t.by, t.spare) = (HashMap::new(), 0);
        for (k, g) in t.groups.iter().enumerate() {
            // Yang disimpan: yang terkunci, lalu yang namanya bukan hasil salinan, lalu yang paling lama.
            let best = g.iter().min_by_key(|x| { let e = &self.files[ix[&x.0]]; (e.lock.is_none(), e.warn.is_none(), copyish(&e.name), e.mtime, e.name.len(), &x.0) }).map(|x| x.0.clone());
            t.spare += g[0].1 * (g.len() as u64 - 1);
            for x in g { t.by.insert(x.0.clone(), (k, Some(&x.0) == best.as_ref())); }
        }
        self.more.twin = Some(t);
    }

    pub fn twin_of(&self, e: &Entry) -> Option<(usize, bool)> { self.more.twin.as_ref()?.by.get(&e.n()).copied() }

    /// Saring daftar jadi yang sama saja, tiap kelompok berdampingan dan yang disimpan di depan.
    pub fn twin_sift(&self, v: Vec<usize>) -> Vec<usize> {
        let mut v: Vec<_> = v.into_iter().filter_map(|i| self.twin_of(&self.files[i]).map(|t| (t.0, !t.1, i))).collect();
        v.sort_by_key(|x| (x.0, x.1));
        v.into_iter().map(|x| x.2).collect()
    }

    /// Semua anggota satu kelompok ikut terpilih: tidak ada salinan yang tersisa.
    pub fn twin_wiped(&self, picked: &std::collections::HashSet<String>) -> usize {
        self.more.twin.iter().flat_map(|t| &t.groups).filter(|g| g.iter().all(|x| picked.contains(&x.0))).count()
    }

    /// Tanda kelompok: warna dan nomor yang sama berarti isinya sama.
    pub fn twin_chip(&self, ui: &Ui, e: &Entry, right: Option<egui::Pos2>, left: Option<egui::Pos2>) {
        let Some((k, keep)) = self.twin_of(e) else { return };
        let c = DYES[k % DYES.len()];
        let g = ui.painter().layout_no_wrap(format!("{} {}", k + 1, if keep { "Simpan" } else { "Salinan" }), egui::FontId::proportional(12.0), Color32::WHITE);
        let s = g.size() + egui::vec2(14.0, 6.0);
        let r = match (right, left) { (Some(p), _) => egui::Rect::from_min_size(egui::pos2(p.x - s.x, p.y), s), (_, Some(p)) => egui::Rect::from_min_size(egui::pos2(p.x, p.y - s.y / 2.0), s), _ => return };
        ui.painter().rect_filled(r, 7.0, c);
        ui.painter().galley(r.min + egui::vec2(7.0, 3.0), g, Color32::WHITE);
    }

    /// Baris di atas daftar selama tandanya tampil. false kalau tidak sedang dipakai.
    pub fn twin_bar(&mut self, ui: &mut Ui) -> bool {
        let Some(t) = &self.more.twin else { return false };
        let (n, m, spare) = (t.groups.len(), t.by.len(), t.spare);
        let esc = self.confirm.is_none() && self.report.is_none() && !self.more.busy_window() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut out = esc;
        ui.label(bold(if n == 0 { "Sudah tidak ada yang sama".into() } else { format!("{} kelompok isinya sama", num(n)) })).on_hover_text("Nomor dan warna yang sama berarti isinya identik, walaupun namanya beda");
        if n > 0 { ui.label(RichText::new(format!("{} file, {} bisa dilegakan", num(m), human(spare))).size(13.0).color(muted())); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            out |= ui.button("Selesai").on_hover_text("Kembali ke daftar biasa (Esc)").clicked();
            if n > 0 && ui.add_enabled(self.rx.is_none(), primary("Pilih semua salinan", solid())).on_hover_text("Tiap kelompok disisakan satu. Yang terkunci dan yang berperingatan tidak ikut dipilih").clicked() {
                for e in &mut self.files { e.sel = false; }
                for i in self.view.clone() { let e = &self.files[i]; self.files[i].sel = e.lock.is_none() && e.warn.is_none() && self.twin_of(e).is_some_and(|t| !t.1); }
            }
        });
        if out { (self.more.twin, self.stale) = (None, true); }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nama_salinan() {
        for n in ["foto (1).jpg", "Laporan - Copy.docx", "Salinan bab 1.pdf", "Copy of x.txt", "tugas (12)"] { assert!(super::copyish(n), "{n}"); }
        for n in ["foto.jpg", "laporan (final).docx", "(1).jpg", "acara (2026).mp4", "hardcopy hasil.pdf"] { assert!(!super::copyish(n), "{n}"); }
    }
}
