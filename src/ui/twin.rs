//! Cek isi sama di satu folder: file yang isinya identik ditandai per kelompok walaupun namanya beda.

use super::*;

/// Tempat pengecekan; pindah dari sini berarti tandanya selesai dipakai.
pub type Spot = (u64, Option<Arc<std::path::Path>>, Option<String>, Option<usize>, Option<String>);

/// Baris yang digambar: Err = judul kelompok (contoh filenya, jumlah anggotanya), Ok = satu file
type Rows = Vec<Result<usize, (usize, usize)>>;

pub struct Twin {
    at: Spot,
    groups: Vec<Vec<(String, u64, Option<SystemTime>)>>,
    /// alamat -> (nomor kelompok, yang disarankan disimpan)
    by: HashMap<String, (usize, bool)>,
    spare: u64,
    /// Kategori yang ditampilkan saja; None = semua
    kind: Option<String>,
    /// Kelompok yang seluruhnya di dalam proyek kode ikut ditampilkan
    code: bool,
    hid: usize,
    /// Jumlah kelompok tiap kategori
    tally: Vec<(String, usize)>,
    shown: usize,
    pub rows: Rows,
}

impl Twin {
    /// Yang sama cuma ada di proyek kode, dan sedang disembunyikan.
    pub fn only_code(&self) -> bool { self.shown == 0 && self.hid > 0 && !self.code }
}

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
        self.more.twin = Some(Twin { at, groups, by: HashMap::new(), spare: 0, kind: None, code: false, hid: 0, tally: vec![], shown: 0, rows: vec![] });
        // Centang lama jangan terbawa: di sini yang dicentang berarti salinan yang mau dibuang.
        for e in &mut self.files { e.sel = false; }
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
        (t.by, t.spare, t.hid, t.shown) = (HashMap::new(), 0, 0, 0);
        let mut tally: HashMap<String, usize> = HashMap::new();
        for (k, g) in t.groups.iter().enumerate() {
            // Proyek kode wajar punya file kembar; membuangnya malah merusak proyeknya.
            if g.iter().all(|x| self.files[ix[&x.0]].in_project) { t.hid += 1; if !t.code { continue; } }
            // Yang disimpan: yang terkunci, lalu yang namanya bukan hasil salinan, lalu yang paling lama.
            let best = g.iter().min_by_key(|x| { let e = &self.files[ix[&x.0]]; (e.lock.is_none(), e.warn.is_none(), copyish(&e.name), e.mtime, e.name.len(), &x.0) }).map(|x| x.0.clone());
            let cat = best.as_ref().map_or(String::new(), |b| self.files[ix[b]].cat.to_string());
            *tally.entry(cat.clone()).or_default() += 1;
            if t.kind.as_ref().is_some_and(|k| *k != cat) { continue; }
            t.shown += 1;
            t.spare += g[0].1 * (g.len() as u64 - 1);
            for x in g { t.by.insert(x.0.clone(), (k, Some(&x.0) == best.as_ref())); }
        }
        t.tally = tally.into_iter().collect();
        t.tally.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // Jenis yang dipilih sudah habis dibersihkan: kembali ke semua.
        if t.shown == 0 && t.kind.is_some() && !t.tally.is_empty() { t.kind = None; self.more.twin = Some(t); self.data = true; return self.twin_check(); }
        self.more.twin = Some(t);
    }

    /// Kalau ada beberapa file yang sedang dipilih, cukup bandingkan yang dipilih itu.
    pub fn twin_scope(&self) -> Vec<usize> {
        let v: Vec<usize> = self.view.iter().copied().filter(|&i| self.files[i].sel).collect();
        if v.len() > 1 { v } else { self.view.clone() }
    }

    pub fn twin_of(&self, e: &Entry) -> Option<(usize, bool)> { self.more.twin.as_ref()?.by.get(&e.n()).copied() }

    /// Saring daftar jadi yang sama saja, tiap kelompok berdampingan dan yang disimpan di depan.
    pub fn twin_sift(&self, v: Vec<usize>) -> (Vec<usize>, Rows) {
        let mut v: Vec<_> = v.into_iter().filter_map(|i| self.twin_of(&self.files[i]).map(|t| (t.0, !t.1, i))).collect();
        v.sort_by_key(|x| (x.0, x.1));
        let Some(t) = &self.more.twin else { return (vec![], vec![]) };
        let mut rows = vec![];
        for (k, x) in v.iter().enumerate() {
            if k == 0 || v[k - 1].0 != x.0 { rows.push(Err((x.2, t.groups[x.0].len()))); }
            rows.push(Ok(x.2));
        }
        (v.into_iter().map(|x| x.2).collect(), rows)
    }

    /// Semua anggota satu kelompok ikut terpilih: tidak ada salinan yang tersisa.
    pub fn twin_wiped(&self, picked: &std::collections::HashSet<String>) -> usize {
        self.more.twin.iter().flat_map(|t| &t.groups).filter(|g| g.iter().all(|x| picked.contains(&x.0))).count()
    }

    /// Boleh ikut dipilih otomatis: salinan yang tidak terkunci dan tidak berperingatan.
    fn twin_spare(&self, i: usize) -> bool {
        let e = &self.files[i];
        e.lock.is_none() && e.warn.is_none() && self.twin_of(e).is_some_and(|t| !t.1)
    }

    pub fn twin_pick(&mut self) {
        for e in &mut self.files { e.sel = false; }
        let (mut n, mut left) = (0, 0);
        for i in self.view.clone() {
            if self.twin_of(&self.files[i]).is_none_or(|t| t.1) { continue; }
            if self.twin_spare(i) { self.files[i].sel = true; n += 1; } else { left += 1; }
        }
        if left > 0 { self.more.toast = more::Toast::new(format!("{} salinan dipilih. {} dilewati karena terkunci atau berperingatan, centang sendiri kalau yakin", num(n), num(left)), vec![]); }
    }

    /// Baris di atas daftar selama tandanya tampil. false kalau tidak sedang dipakai.
    pub fn twin_bar(&mut self, ui: &mut Ui) -> bool {
        let Some(t) = &self.more.twin else { return false };
        let (n, spare) = (t.shown, t.spare);
        let mut out = self.confirm.is_none() && self.report.is_none() && !self.more.busy_window() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        ui.label(bold(if n == 0 { "Yang isinya sama".into() } else { format!("{} kelompok isinya sama", num(n)) }));
        if n > 0 { ui.label(RichText::new(format!("{} bisa dilegakan", human(spare))).size(13.0).color(muted())); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            out |= ui.button("Selesai").on_hover_text("Kembali ke daftar biasa (Esc)").clicked();
            if n > 0 && ui.add_enabled(self.rx.is_none(), primary("Pilih semua salinan", solid())).on_hover_text("Tiap kelompok disisakan satu").clicked() { self.twin_pick(); }
        });
        if out {
            for e in &mut self.files { e.sel = false; }
            (self.more.twin, self.stale) = (None, true);
        }
        true
    }

    /// Pilihan jenis file: semua, video saja, foto saja, dan seterusnya.
    pub fn twin_kinds(&mut self, ui: &mut Ui) {
        let Some(t) = &self.more.twin else { return };
        let (mut to, mut code) = (None, t.code);
        if t.tally.len() > 1 || t.hid > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let all: usize = t.tally.iter().map(|x| x.1).sum();
                if t.tally.len() > 1 { for (k, n) in std::iter::once((None, all)).chain(t.tally.iter().map(|x| (Some(&x.0), x.1))) {
                    let on = t.kind.as_ref() == k;
                    let text = RichText::new(format!("{} {}", k.map_or("Semua", |k| k.as_str()), num(n))).size(13.0).color(if on { Color32::WHITE } else { ink() });
                    if ui.add(Button::new(text).fill(if on { solid() } else { fill() }).min_size(egui::vec2(0.0, 28.0))).clicked() { to = Some(k.cloned()); }
                } }
                if t.hid > 0 && ui.add(Button::new(RichText::new(if code { "Sembunyikan yang di proyek kode".into() } else { format!("{} lagi di dalam proyek kode", num(t.hid)) }).size(13.0).color(muted())).frame(false)).on_hover_text("File kembar di proyek kode biasanya memang dibutuhkan proyeknya, jadi disembunyikan").clicked() { code ^= true; }
            });
        }
        if to.is_none() && code == t.code { return; }
        let t = self.more.twin.as_mut().unwrap();
        if let Some(k) = to { t.kind = k; }
        t.code = code;
        t.by.clear();
        // Yang tidak tampil lagi jangan diam-diam tetap tercentang.
        for e in &mut self.files { e.sel = false; }
        self.stale = true;
    }

    /// Daftar sederhana: satu judul per kelompok, lalu letak tiap filenya.
    pub fn twin_view(&mut self, ui: &mut Ui) {
        self.thumbs.set_px(44.0 * ui.ctx().pixels_per_point());
        let mut th = std::mem::replace(&mut self.thumbs, Thumbs::new_empty());
        let (mut tg, mut acts, mut hov, mut pick) = (vec![], vec![], None, None);
        let app = &*self;
        let rows = &app.more.twin.as_ref().unwrap().rows;
        let base = app.inside.last().cloned();
        card().inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().id_salt("sama").auto_shrink(false).show_rows(ui, 42.0, rows.len(), |ui, range| for at in range {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 8.0, 42.0), egui::Sense::click_and_drag());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                let y = r.center().y - 9.0;
                match rows[at] {
                    Err((i, n)) => {
                        let e = &app.files[i];
                        if at > 0 { p.line_segment([r.left_top(), r.right_top()], egui::Stroke::new(1.0_f32, line())); }
                        app.picture(ui, egui::Rect::from_center_size(egui::pos2(r.left() + 22.0, r.center().y), egui::vec2(36.0, 34.0)), e, &mut th);
                        let mine: Vec<usize> = rows[at + 1..].iter().map_while(|x| x.as_ref().ok().copied()).collect();
                        let on = mine.iter().filter(|&&i| app.files[i].sel).count();
                        more::put(ui, &p, &*e.name, 14.5, ink(), egui::pos2(r.left() + 52.0, y), r.width() * 0.5 - 60.0);
                        more::put(ui, &p, format!("{} file sama, masing-masing {}", num(n), human(e.size)), 13.0, muted(), egui::pos2(r.left() + r.width() * 0.5, y + 1.0), r.width() * 0.5 - 150.0);
                        let copies: Vec<usize> = mine.iter().copied().filter(|&i| app.twin_spare(i)).collect();
                        if on == mine.len() && on > 1 { p.text(egui::pos2(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, "Tidak ada yang tersisa", egui::FontId::proportional(13.0), danger()); }
                        else if !copies.is_empty() {
                            let full = copies.iter().all(|&i| app.files[i].sel);
                            let b = egui::Rect::from_min_max(egui::pos2(r.right() - 130.0, r.top() + 6.0), egui::pos2(r.right() - 2.0, r.bottom() - 6.0));
                            if ui.put(b, Button::new(RichText::new(if full { "Batal".into() } else { format!("Pilih {} salinan", num(copies.len())) }).size(13.0).color(accent())).frame(false)).clicked() { pick = Some((mine, copies, !full)); }
                        }
                        if resp.hovered() { hov = Some(i); }
                        if resp.double_clicked() { acts.push(Act::Open(e.path())); }
                        resp.on_hover_text(&*e.name);
                    }
                    Ok(i) => {
                        let e = &app.files[i];
                        let keep = app.twin_of(e).is_some_and(|t| t.1);
                        if e.sel { p.rect_filled(r.shrink2(egui::vec2(0.0, 1.0)), 10.0, self::pick()); } else if resp.hovered() { p.rect_filled(r.shrink2(egui::vec2(0.0, 1.0)), 10.0, bg()); }
                        paint_tick(ui, egui::pos2(r.left() + 64.0, r.center().y), e.sel);
                        more::put(ui, &p, &*e.name, 14.0, ink(), egui::pos2(r.left() + 88.0, y), r.width() * 0.34 - 40.0);
                        // Cukup letaknya di dalam folder yang sedang dicek.
                        let d = base.as_ref().and_then(|b| e.folder.strip_prefix(b).ok()).map(|d| d.to_string_lossy().into_owned()).filter(|d| !d.is_empty()).unwrap_or_else(|| if base.is_some() { "di folder ini".into() } else { e.dir() });
                        let x = r.left() + 60.0 + r.width() * 0.34;
                        more::put(ui, &p, d, 13.0, muted(), egui::pos2(x, y + 1.0), r.right() - x - 120.0);
                        let (t, c) = if keep { ("Disimpan".to_string(), duo([30, 130, 70], [90, 200, 130])) } else if e.lock.is_some() { (format!("{} Terkunci", ic::LOCK_SIMPLE), locked()) } else if e.warn.is_some() { (format!("{} Hati-hati", ic::WARNING), locked()) } else { (date(e.mtime), muted()) };
                        p.text(egui::pos2(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, t, egui::FontId::proportional(13.0), c);
                        app.haul(&resp, || app.these(i));
                        if resp.hovered() { hov = Some(i); }
                        if resp.double_clicked() { tg.push(i); acts.push(Act::Open(e.path())); } else if resp.clicked() { tg.push(i); }
                        resp.context_menu(|ui| app.row_menu(ui, i, &mut acts));
                        let why = match (&e.lock, &e.warn) { (Some(l), _) => format!("\n{}", l.reason()), (_, Some(w)) => format!("\n{w}"), _ => String::new() };
                        resp.on_hover_text(format!("{}{why}", e.path().display()));
                    }
                }
            });
        });
        self.thumbs = th;
        if hov.is_some() { self.more.hover = hov; }
        for i in tg { self.files[i].sel ^= true; }
        if let Some((mine, copies, on)) = pick { for i in mine { self.files[i].sel = false; } if on { for i in copies { self.files[i].sel = true; } } }
        { let ctx = ui.ctx().clone(); for a in acts { self.apply(&ctx, a); } }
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
