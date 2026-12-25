//! Peta ruang: kotak makin besar berarti makin banyak memakan tempat. Klik untuk masuk.

use super::*;
use std::path::Path;

struct Cell { name: String, path: Option<PathBuf>, size: u64, count: usize, dir: bool, color: Color32 }
pub struct Map { at: Vec<PathBuf>, key: (usize, u64, usize), cells: Vec<Cell>, total: u64 }

impl Map {
    pub fn new() -> Self { Map { at: vec![], key: (usize::MAX, 0, 0), cells: vec![], total: 0 } }
}

/// Bagi kotak menurut ukuran, dibuat sedekat mungkin ke bentuk persegi. `v` urut dari yang terbesar.
fn squares(v: &[f64], area: egui::Rect) -> Vec<egui::Rect> {
    let sum: f64 = v.iter().sum();
    if sum <= 0.0 { return vec![]; }
    let k = area.area() as f64 / sum;
    let (mut out, mut left, mut i) = (Vec::with_capacity(v.len()), area, 0);
    while i < v.len() {
        let side = left.width().min(left.height()).max(1.0) as f64;
        let worst = |s: f64, a: f64, b: f64| (side * side * a / (s * s)).max(s * s / (side * side * b));
        let (mut n, mut s) = (1, v[i] * k);
        while i + n < v.len() {
            let t = s + v[i + n] * k;
            if worst(t, v[i] * k, (v[i + n] * k).max(1e-9)) > worst(s, v[i] * k, (v[i + n - 1] * k).max(1e-9)) { break; }
            s = t;
            n += 1;
        }
        let thick = (s / side) as f32;
        let wide = left.width() >= left.height();
        let mut at = if wide { left.top() } else { left.left() };
        for x in &v[i..i + n] {
            let len = (x * k / s * side) as f32;
            out.push(if wide { egui::Rect::from_min_size(egui::pos2(left.left(), at), egui::vec2(thick, len)) } else { egui::Rect::from_min_size(egui::pos2(at, left.top()), egui::vec2(len, thick)) });
            at += len;
        }
        if wide { left.min.x += thick; } else { left.min.y += thick; }
        i += n;
    }
    out
}

impl App {
    fn map_build(&mut self) {
        let m = &mut self.more.map;
        let key = (self.files.len(), self.all.1, m.at.len());
        if m.key == key { return; }
        m.key = key;
        let at = m.at.last().cloned();
        let roots: Vec<PathBuf> = self.cfg.folders.iter().map(PathBuf::from).collect();
        // folder asal -> kotak tujuannya
        let mut from: HashMap<*const u8, Option<Result<usize, ()>>> = HashMap::new();
        let mut ix: HashMap<PathBuf, usize> = HashMap::new();
        let mut cells: Vec<(Cell, HashMap<*const u8, (Arc<str>, u64)>)> = vec![];
        let mut loose: Vec<usize> = vec![];
        for (i, e) in self.files.iter().enumerate() {
            let k = from.entry(Arc::as_ptr(&e.folder) as *const u8).or_insert_with(|| {
                let p: &Path = match &at {
                    Some(p) => if *e.folder == **p { return Some(Err(())) } else { folders::child(&e.folder, p)? },
                    None => roots.iter().filter(|r| e.folder.starts_with(r)).max_by_key(|r| r.as_os_str().len())?.as_path(),
                };
                Some(Ok(*ix.entry(p.into()).or_insert_with(|| {
                    let name = p.file_name().map_or_else(|| format!("Drive {}", p.display().to_string().trim_end_matches('\\')), |n| n.to_string_lossy().into_owned());
                    cells.push((Cell { name, path: Some(p.into()), size: 0, count: 0, dir: true, color: muted() }, HashMap::new()));
                    cells.len() - 1
                })))
            });
            match k {
                Some(Ok(k)) => { let c = &mut cells[*k]; c.0.size += e.size; c.0.count += 1; c.1.entry(Arc::as_ptr(&e.cat) as *const u8).or_insert_with(|| (e.cat.clone(), 0)).1 += e.size; }
                Some(Err(())) => loose.push(i),
                None => {}
            }
        }
        // Warna folder mengikuti jenis file yang paling banyak memakan tempat di dalamnya.
        let mut v: Vec<Cell> = cells.into_iter().map(|(mut c, by)| { if let Some(t) = by.values().max_by_key(|x| x.1) { c.color = self.color(&t.0); } c }).collect();
        v.extend(loose.iter().map(|&i| { let e = &self.files[i]; Cell { name: e.name.to_string(), path: Some(e.path()), size: e.size, count: 1, dir: false, color: self.color(&e.cat) } }));
        v.retain(|c| c.size > 0);
        v.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        let total: u64 = v.iter().map(|c| c.size).sum();
        // Yang terlalu kecil untuk terlihat digabung.
        let keep = v.iter().take(60).take_while(|c| c.size as f64 > total as f64 * 0.002).count().max(v.len().min(1));
        if v.len() > keep + 1 {
            let rest = v.split_off(keep);
            v.push(Cell { name: format!("{} lainnya", num(rest.len())), path: None, size: rest.iter().map(|c| c.size).sum(), count: rest.iter().map(|c| c.count).sum(), dir: false, color: Color32::from_rgb(142, 142, 147) });
            v.sort_by(|a, b| b.size.cmp(&a.size));
        }
        (self.more.map.cells, self.more.map.total) = (v, total);
    }

    pub fn map_tab(&mut self, ui: &mut Ui) {
        // Cuma satu lokasi: langsung tampilkan isinya.
        if self.more.map.at.is_empty() && self.cfg.folders.len() == 1 { self.more.map.at.push(PathBuf::from(&self.cfg.folders[0])); self.more.map.key.0 = usize::MAX; }
        self.map_build();
        let base = (self.cfg.folders.len() == 1) as usize;
        let (mut up, mut into, mut open, mut look) = (None, None, None, None);
        let m = &self.more.map;
        ui.horizontal(|ui| {
            ui.set_height(28.0);
            ui.spacing_mut().item_spacing.x = 3.0;
            for (k, p) in std::iter::once(None).chain(m.at.iter().map(Some)).enumerate().skip(base) {
                let t = p.map_or("Semua lokasi".into(), |p| p.file_name().map_or_else(|| format!("Drive {}", p.display().to_string().trim_end_matches('\\')), |n| n.to_string_lossy().into_owned()));
                if k > base { ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(muted())); }
                if ui.add(Button::new(if k == m.at.len() { bold(t) } else { RichText::new(t).color(accent()) }).frame(false)).clicked() { up = Some(k); }
            }
            ui.add_space(8.0);
            ui.label(RichText::new(human(m.total)).color(muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(p) = m.at.last() { if ui.button("Buka foldernya").clicked() { open = Some(p.clone()); } }
                ui.label(RichText::new("Folder sistem tidak dihitung").size(12.5).color(muted()));
            });
        });
        ui.add_space(4.0);
        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        if m.cells.is_empty() { ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, if self.rx.is_some() { "Sedang membaca laptopmu" } else { "Tidak ada file di sini" }, egui::FontId::proportional(15.0), muted()); }
        let sizes: Vec<f64> = m.cells.iter().map(|c| c.size as f64).collect();
        for (k, (c, r)) in m.cells.iter().zip(squares(&sizes, area)).enumerate() {
            let r = r.shrink(1.5);
            if r.width() < 2.0 || r.height() < 2.0 { continue; }
            let resp = ui.interact(r, ui.id().with(("peta", k, m.at.len())), if c.path.is_some() { egui::Sense::click() } else { egui::Sense::hover() });
            // Digelapkan sedikit supaya tulisan putihnya selalu terbaca.
            let d = |x: u8| (x as f32 * if resp.hovered() { 0.86 } else { 0.74 }) as u8;
            ui.painter().rect_filled(r, 8.0_f32.min(r.width().min(r.height()) / 4.0), Color32::from_rgb(d(c.color.r()), d(c.color.g()), d(c.color.b())));
            if r.width() > 62.0 && r.height() > 26.0 {
                more::put(ui, ui.painter(), format!("{} {}", if c.dir { ic::FOLDER_SIMPLE } else { ic::FILE }, c.name), if r.height() > 90.0 && r.width() > 150.0 { 16.0 } else { 13.0 }, Color32::WHITE, r.min + egui::vec2(9.0, 6.0), r.width() - 16.0);
                if r.height() > 46.0 { more::put(ui, ui.painter(), human(c.size), 12.5, Color32::from_white_alpha(215), r.min + egui::vec2(9.0, if r.height() > 90.0 && r.width() > 150.0 { 28.0 } else { 24.0 }), r.width() - 16.0); }
            }
            if resp.clicked() { if c.dir { into = c.path.clone(); } else { look = c.path.clone(); } }
            resp.context_menu(|ui| if let Some(p) = &c.path {
                if ui.button(if c.dir { "Buka foldernya" } else { "Tampilkan foldernya" }).clicked() { open = if c.dir { Some(p.clone()) } else { p.parent().map(Path::to_path_buf) }; ui.close_menu(); }
            });
            let pct = c.size as f64 / m.total.max(1) as f64 * 100.0;
            resp.on_hover_ui_at_pointer(|ui| {
                ui.set_max_width(420.0);
                ui.label(bold(&c.name));
                ui.label(format!("{}, {:.0}% dari yang tampil{}", human(c.size), pct, if c.dir || c.path.is_none() { format!(", {} file", num(c.count)) } else { String::new() }));
                if c.dir { ui.label(RichText::new("Klik untuk masuk").color(muted())); }
            });
        }
        let ctx = ui.ctx().clone();
        if let Some(k) = up { self.more.map.at.truncate(k); self.more.map.key.0 = usize::MAX; }
        if let Some(p) = into { self.more.map.at.push(p); self.more.map.key.0 = usize::MAX; }
        if let Some(p) = open { self.go_folder(&ctx, vec![p]); }
        if let Some(p) = look { self.apply(&ctx, Act::Open(p)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kotak_pas() {
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(600.0, 400.0));
        let v = [600.0, 300.0, 120.0, 60.0, 60.0, 30.0, 20.0, 9.0, 1.0];
        let r = squares(&v, area);
        assert_eq!(r.len(), v.len());
        for (x, q) in v.iter().zip(&r) {
            assert!((q.area() as f64 - x / 1200.0 * 240000.0).abs() < 60.0);
            assert!(area.expand(0.5).contains_rect(*q));
        }
        assert!(squares(&[0.0], area).is_empty());
    }
}
