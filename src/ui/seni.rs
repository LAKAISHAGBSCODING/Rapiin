//! Ikon yang digambar sendiri: ubin bergradasi seperti iOS, folder, dan lembar dokumen.
//! Tiap gambar dibuat sekali per ukuran layar, jadi tajam dan tidak membebani.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art { Tile, Back, Front, Sheet }

type Rgba = [f32; 4];

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { let t = t.clamp(0.0, 1.0); [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t) }
fn light(c: [f32; 3], t: f32) -> [f32; 3] { mix(c, [1.0; 3], t) }
fn dark(c: [f32; 3], t: f32) -> [f32; 3] { mix(c, [0.0; 3], t) }
fn over(b: Rgba, c: [f32; 3], a: f32) -> Rgba { [c[0] * a + b[0] * (1.0 - a), c[1] * a + b[1] * (1.0 - a), c[2] * a + b[2] * (1.0 - a), a + b[3] * (1.0 - a)] }

/// Jarak ke tepi kotak membulat; negatif berarti di dalam.
fn round(x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), k: f32) -> f32 {
    let (qx, qy) = ((x - (l + r) / 2.0).abs() - (r - l) / 2.0 + k, (y - (t + b) / 2.0).abs() - (b - t) / 2.0 + k);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - k
}

fn draw(kind: Art, c: Color32, n: usize) -> egui::ColorImage {
    let s = n as f32;
    let c = [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
    let mut px = Vec::with_capacity(n * n);
    for j in 0..n { for i in 0..n {
        let (x, y) = ((i as f32 + 0.5) / s, (j as f32 + 0.5) / s);
        let on = |d: f32| (0.5 - d * s).clamp(0.0, 1.0);
        let none = [0.0; 4];
        let v = match kind {
            Art::Tile => {
                let d = round(x, y, (0.0, 0.0, 1.0, 1.0), 0.27);
                let mut v = over(none, mix(light(c, 0.24), dark(c, 0.06), y), on(d));
                // Kilau tipis di tepi atas.
                v = over(v, [1.0; 3], on(d) * (1.0 + d * s / 1.6).clamp(0.0, 1.0) * (0.5 - y).max(0.0) * 0.55);
                v
            }
            Art::Back => {
                let body = round(x, y, (0.04, 0.22, 0.96, 0.87), 0.09);
                let tab = round(x, y, (0.04, 0.12, 0.47, 0.6), 0.08);
                over(none, mix(dark(c, 0.10), dark(c, 0.20), y), on(body.min(tab)))
            }
            Art::Front => {
                let r = (0.04, 0.33, 0.96, 0.89);
                let d = round(x, y, r, 0.09);
                let mut v = over(none, mix(light(c, 0.34), c, (y - r.1) / (r.3 - r.1)), on(d));
                v = over(v, [1.0; 3], on(d) * (1.0 + d * s / 1.4).clamp(0.0, 1.0) * (0.55 - y).max(0.0) * 1.4);
                v
            }
            Art::Sheet => {
                let (r, f) = ((0.13, 0.03, 0.87, 0.97), 0.24);
                let cut = ((x - (r.2 - f)) - (y - r.1)) / std::f32::consts::SQRT_2;
                let d = round(x, y, r, 0.10).max(cut);
                let mut v = over(none, mix(light(c, 0.20), dark(c, 0.05), y), on(d));
                // Sudut kertas yang terlipat.
                let fold = round(x, y, (r.2 - f, r.1 - f, r.2 + f, r.1 + f), 0.06).max(r.2 - f - x).max(cut);
                v = over(v, light(c, 0.62), on(fold));
                v
            }
        };
        px.push(Color32::from_rgba_premultiplied((v[0] * 255.0) as u8, (v[1] * 255.0) as u8, (v[2] * 255.0) as u8, (v[3] * 255.0) as u8));
    } }
    egui::ColorImage { size: [n, n], pixels: px }
}

pub fn stamp(ui: &Ui, r: egui::Rect, kind: Art, c: Color32) {
    let k = ui.ctx().pixels_per_point();
    let n = (r.width().min(r.height()) * k).round().clamp(8.0, 512.0) as usize;
    let id = egui::Id::new(("seni", kind, c, n));
    let t = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let t = ui.ctx().load_texture("seni", draw(kind, c, n), egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    // Tepat di garis piksel supaya tidak buram.
    let at = egui::pos2(((r.center().x * k - n as f32 / 2.0).round()) / k, ((r.center().y * k - n as f32 / 2.0).round()) / k);
    ui.painter().image(t.id(), egui::Rect::from_min_size(at, egui::Vec2::splat(n as f32 / k)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

/// Ubin membulat dengan lambang putih di tengahnya.
pub fn tile(ui: &Ui, r: egui::Rect, g: &str, c: Color32) {
    stamp(ui, r, Art::Tile, c);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, g, full(r.height() * 0.62), Color32::WHITE);
}

pub fn folder(ui: &Ui, r: egui::Rect, c: Color32) {
    stamp(ui, r, Art::Back, c);
    stamp(ui, r, Art::Front, c);
}

/// Warna yang sudah dikenal orang untuk jenis file tertentu.
fn ink_of(ext: &str) -> Option<Color32> {
    let c = match ext {
        "pdf" => [226, 58, 50], "doc" | "docx" | "rtf" | "odt" => [43, 104, 214], "xls" | "xlsx" | "csv" | "ods" => [28, 140, 78], "ppt" | "pptx" | "odp" => [222, 92, 40],
        "txt" | "md" | "log" => [120, 124, 134], "psd" => [32, 96, 190], "ai" | "eps" => [224, 130, 10], "html" | "htm" => [224, 88, 40], "css" => [40, 110, 210], "js" | "json" => [196, 150, 10], "py" => [56, 116, 172],
        _ => return None,
    };
    Some(Color32::from_rgb(c[0], c[1], c[2]))
}

/// Lembar dokumen dengan nama jenisnya, untuk file yang tidak punya gambar.
pub fn sheet(ui: &Ui, r: egui::Rect, ext: &str, cat: &str, c: Color32) {
    stamp(ui, r, Art::Sheet, ink_of(ext).unwrap_or(c));
    let h = r.height();
    let named = !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric());
    let big = h >= 52.0;
    if !named || big {
        let y = if named { 0.46 } else { 0.56 };
        ui.painter().text(egui::pos2(r.center().x, r.top() + h * y), egui::Align2::CENTER_CENTER, glyph(cat), full(h * if named { 0.34 } else { 0.44 }), Color32::WHITE);
    }
    if named {
        let size = h * if big { 0.17 } else { 0.29 } * (3.4 / ext.len().max(3) as f32).min(1.0);
        ui.painter().text(egui::pos2(r.center().x, r.top() + h * if big { 0.78 } else { 0.63 }), egui::Align2::CENTER_CENTER, ext.to_uppercase(), egui::FontId::new(size, egui::FontFamily::Name("bold".into())), Color32::WHITE);
    }
}

pub fn glyph(cat: &str) -> &'static str {
    match cat {
        "Dokumen" => fi::FILE_TEXT, "Foto" => fi::IMAGE, "Video" => fi::VIDEO_CAMERA, "Audio" => fi::MUSIC_NOTES,
        "Desain" => fi::PALETTE, "Kode" => fi::CODE, "Installer" => fi::DOWNLOAD_SIMPLE, "Arsip" => fi::ARCHIVE,
        _ => fi::FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bentuk() {
        for k in [Art::Tile, Art::Back, Art::Front, Art::Sheet] {
            let i = draw(k, Color32::from_rgb(255, 190, 60), 64);
            assert_eq!(i.pixels[0].a(), 0, "sudutnya tembus");
            assert_eq!(i.pixels[40 * 64 + 32].a(), 255, "tengahnya penuh");
        }
        // Lipatan kertas: pojok kanan atas terpotong, kiri atas tidak.
        let s = draw(Art::Sheet, Color32::BLUE, 100);
        assert_eq!(s.pixels[6 * 100 + 84].a(), 0);
        assert_eq!(s.pixels[9 * 100 + 20].a(), 255);
    }
}
