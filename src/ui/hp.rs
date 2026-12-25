//! Halaman isi HP: jelajahi, saring, lalu salin, pindahkan ke laptop, ganti nama, atau hapus.

use super::more::{modal, Toast};
use super::*;
use crate::hp::{Ask, Link, Pics, Tell, Thing};
use std::collections::HashSet;

const ORDER: [&str; 4] = ["Terbaru", "Terlama", "Terbesar", "Nama A-Z"];

pub struct Phone {
    link: Link,
    pics: Pics,
    pub list: Vec<Thing>,
    /// HP lalu folder-folder yang sedang dibuka
    at: Vec<Thing>,
    items: Option<Result<Vec<Thing>, String>>,
    cats: Vec<String>,
    ask: u64,
    sel: HashSet<usize>,
    kind: Option<String>,
    order: usize,
    /// Urutan yang tampil; disusun ulang hanya kalau isinya atau pilihannya berganti
    shown: Vec<usize>,
    stale: bool,
    /// Menunggu folder tujuan dipilih; true = hapus dari HP setelah disalin
    bag: (Vec<Thing>, bool),
    going: Option<(usize, usize, String, &'static str)>,
    stop: Arc<AtomicBool>,
    /// Menunggu kepastian sebelum dihapus permanen
    erase: Option<Vec<Thing>>,
    /// Ganti nama benda ini, atau folder baru kalau None
    name: Option<(Option<Thing>, String, Option<&'static str>)>,
    /// Foto yang sedang dilihat; None di dalamnya = masih diambil dari HP
    look: Option<(String, Option<Result<egui::TextureHandle, ()>>)>,
}

impl Phone {
    pub fn new(ctx: &egui::Context) -> Self {
        Phone { link: Link::start(ctx), pics: Pics::new(ctx), list: vec![], at: vec![], items: None, cats: vec![], ask: 0, sel: HashSet::new(), kind: None, order: 0, shown: vec![], stale: true, bag: (vec![], false), going: None, stop: Default::default(), erase: None, name: None, look: None }
    }
    fn load(&mut self) {
        self.ask += 1;
        (self.items, self.sel, self.kind, self.stale) = (None, HashSet::new(), None, true);
        if let Some(x) = self.at.last() { let _ = self.link.tx.send(Ask::List(self.ask, x.key.clone())); }
    }
    pub fn on(&self, name: &str) -> bool { self.at.first().is_some_and(|x| x.name == name) }
    pub fn working(&self) -> bool { self.going.is_some() }
    pub fn halt(&self) { self.stop.store(true, Ordering::Relaxed); }
    pub fn busy_window(&self) -> bool { self.erase.is_some() || self.name.is_some() || self.look.is_some() }
    fn picked(&self) -> Vec<Thing> {
        let Some(Ok(v)) = &self.items else { return vec![] };
        self.shown.iter().filter(|i| self.sel.contains(i)).map(|&i| v[i].clone()).collect()
    }
    fn arrange(&mut self) {
        if !std::mem::take(&mut self.stale) { return; }
        let Some(Ok(v)) = &self.items else { self.shown.clear(); return };
        self.shown = (0..v.len()).filter(|&i| self.kind.as_ref().is_none_or(|k| !v[i].dir && self.cats[i] == *k)).collect();
        let o = self.order;
        self.shown.sort_by(|&a, &b| {
            let (a, b) = (&v[a], &v[b]);
            let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
            b.dir.cmp(&a.dir).then_with(|| if a.dir { name() } else { match o { 0 => b.mtime.cmp(&a.mtime), 1 => a.mtime.cmp(&b.mtime), 2 => b.size.cmp(&a.size), _ => name() }.then_with(name) })
        });
    }
}

impl App {
    pub fn phone_open(&mut self, x: Thing) {
        self.tab = Tab::Phone;
        self.more.phone.at = vec![x];
        self.more.phone.load();
    }

    pub fn phone_poll(&mut self, ctx: &egui::Context) {
        while let Ok(t) = self.more.phone.link.rx.try_recv() {
            let p = &mut self.more.phone;
            match t {
                Tell::Phones(v) => {
                    let new = v.iter().find(|x| !p.list.iter().any(|y| y.name == x.name)).map(|x| x.name.clone());
                    // HP dicabut selagi dibuka.
                    if let Some(a) = p.at.first().map(|x| x.name.clone()) {
                        if !v.iter().any(|x| x.name == a) {
                            p.at.clear();
                            (p.items, p.erase, p.name, p.look) = (None, None, None, None);
                            p.sel.clear();
                            if self.tab == Tab::Phone { self.tab = Tab::Files; self.more.toast = Toast::new(format!("{a} sudah dicabut"), vec![]); }
                        }
                    }
                    p.list = v;
                    if let (Some(n), false) = (new, ctx.input(|i| i.time) < 8.0) { self.more.toast = Toast::new(format!("{n} tersambung, buka dari menu kiri"), vec![]); }
                }
                Tell::Drives => { self.more.side.drives(ctx); self.read_disks(); }
                Tell::List(n, r) => if n == p.ask {
                    p.cats = r.iter().flatten().map(|x| category_of(&x.name.to_lowercase(), &self.cfg)).collect();
                    (p.items, p.stale) = (Some(r), true);
                },
                Tell::Going(a, b, n) => if let Some(g) = &mut p.going { (g.0, g.1, g.2) = (a, b, n); },
                Tell::Look(n, i) => if p.look.as_ref().is_some_and(|l| l.0 == n) {
                    let t = i.map(|(w, h, b)| ctx.load_texture("hp-lihat", egui::ColorImage::from_rgba_premultiplied([w, h], &b), egui::TextureOptions::LINEAR)).ok_or(());
                    p.look = Some((n, Some(t)));
                },
                Tell::Done(verb, ok, bad, to) => {
                    p.going = None;
                    let mut t = if ok == 0 { "Belum berhasil".into() } else { match &to { Some(d) => format!("{} item {verb} ke {}", num(ok), transfer::short(d)), None => format!("{} item {verb}", num(ok)) } };
                    if let Some((n, e)) = bad.first() { t += &if bad.len() > 1 { format!(". {} gagal, misalnya {n}: {e}", num(bad.len())) } else { format!(". {n}: {e}") }; }
                    self.log_lines(std::iter::once(format!("HP  {t}")).chain(bad.iter().map(|(n, e)| format!("HP  {n}: {e}"))).collect());
                    // Isi HP berubah, kecuali kalau cuma disalin.
                    if verb != "disalin" { self.more.phone.load(); } else { self.more.phone.sel.clear(); }
                    self.read_disks();
                    self.more.toast = Toast::new(t, vec![]).map(|t| t.with(to.filter(|_| ok > 0)));
                }
            }
        }
    }

    /// Folder tujuannya sudah dipilih.
    pub fn phone_take(&mut self, to: PathBuf) {
        let (v, away) = std::mem::take(&mut self.more.phone.bag);
        if v.is_empty() { return; }
        let need: u64 = v.iter().map(|x| x.size).sum();
        if let Some((free, _)) = platform::space(&to) { if need + (200 << 20) > free { self.more.toast = Toast::new(format!("Ruang di laptop tidak cukup. Butuh {}, sisa {}", human(need), human(free)), vec![]); return; } }
        let p = &mut self.more.phone;
        p.stop = Default::default();
        p.going = Some((0, v.len(), v[0].name.clone(), if away { "Memindahkan" } else { "Menyalin" }));
        let _ = p.link.tx.send(Ask::Take(v, to, away, p.stop.clone()));
    }

    pub fn phone_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.more.phone.at.is_empty() { self.tab = Tab::Files; return; }
        let (mut up, mut into, mut again, mut take, mut erase, mut name) = (None, None, false, None, None, None);
        let blocked = self.more.busy_window() || self.report.is_some() || ctx.is_context_menu_open();
        if self.more.phone.at.len() > 1 && !blocked && ui.input(|i| i.key_pressed(egui::Key::Escape)) { up = Some(self.more.phone.at.len() - 1); }
        let p = &mut self.more.phone;
        p.arrange();
        let free = p.going.is_none();
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let n = p.at.len();
            for (k, x) in p.at.iter().enumerate() {
                if k > 0 { ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(muted())); }
                let t: String = x.name.chars().take(22).collect();
                if ui.add(Button::new(if k + 1 == n { bold(t) } else { RichText::new(t).color(accent()) }).frame(false)).clicked() && k + 1 < n { up = Some(k + 1); }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                again = ui.add(Button::new(RichText::new(ic::ARROWS_CLOCKWISE).size(16.0).color(accent())).frame(false)).on_hover_text("Baca ulang").clicked();
                if let Some(Ok(v)) = &p.items {
                    if n > 1 && ui.add_enabled(free, Button::new(RichText::new("Folder baru").color(accent())).frame(false)).clicked() { name = Some(None); }
                    if !v.is_empty() {
                        let all = !p.shown.is_empty() && p.shown.iter().all(|i| p.sel.contains(i));
                        if n > 1 && ui.add(Button::new(RichText::new(if all { "Batal pilih semua" } else { "Pilih semua" }).color(accent())).frame(false)).clicked() { p.sel = if all { HashSet::new() } else { p.shown.iter().copied().collect() }; }
                        dropdown(ui, ic::ARROWS_DOWN_UP, ORDER[p.order], false, |ui| for (k, t) in ORDER.iter().enumerate() { if menu_item(ui, "", t, p.order == k) { (p.order, p.stale) = (k, true); ui.close_menu(); } });
                    }
                }
            });
        });
        // Saring per jenis, misalnya video saja.
        if let Some(Ok(v)) = &p.items {
            let mut m: Vec<(String, usize)> = vec![];
            for (x, c) in v.iter().zip(&p.cats) { if !x.dir { match m.iter_mut().find(|y| y.0 == *c) { Some(y) => y.1 += 1, None => m.push((c.clone(), 1)) } } }
            if m.len() > 1 {
                m.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for (k, n) in std::iter::once((None, v.len())).chain(m.into_iter().map(|x| (Some(x.0), x.1))) {
                        let on = p.kind == k;
                        if ui.add(Button::new(RichText::new(format!("{} {}", k.as_deref().unwrap_or("Semua"), num(n))).size(13.0).color(if on { Color32::WHITE } else { ink() })).fill(if on { solid() } else { fill() }).min_size(egui::vec2(0.0, 28.0))).clicked() { (p.kind, p.stale) = (k, true); p.sel.clear(); }
                    }
                });
            }
        }
        if let Some((a, b, n, verb)) = &p.going {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(140.0, 6.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 3.0, fill());
                ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * *a as f32 / (*b).max(1) as f32), 3.0, accent());
                if ui.add(Button::new(RichText::new("Hentikan").size(13.0).color(accent())).frame(false)).clicked() { p.stop.store(true, Ordering::Relaxed); }
                ui.add(egui::Label::new(RichText::new(format!("{verb} {} dari {}: {n}", num((a + 1).min(*b)), num(*b))).size(13.0).color(muted())).truncate());
            });
        }
        let say = |ui: &mut Ui, a: &str, b: &str| { ui.add_space(80.0); ui.vertical_centered(|ui| { ui.heading(a); ui.add(egui::Label::new(RichText::new(b).color(muted())).wrap()); }); };
        match &p.items {
            None => say(ui, "Membaca isi HP...", "HP lebih lambat dibaca daripada laptop, folder besar bisa agak lama."),
            Some(Err(e)) => say(ui, "Isi HP tidak bisa dibaca", e),
            Some(Ok(v)) if v.is_empty() && p.at.len() == 1 => say(ui, "HP-nya belum mengizinkan", "Buka kunci HP, geser notifikasi USB, lalu pilih Transfer file. Setelah itu klik tombol baca ulang di kanan atas."),
            Some(Ok(v)) if v.is_empty() => say(ui, "Folder ini kosong", ""),
            Some(Ok(v)) => {
                let (mut tg, mut look) = (None, None);
                // Penyimpanan paling atas milik HP-nya sendiri, tidak bisa dipilih.
                let root = p.at.len() == 1;
                let h = ui.available_height() - if p.sel.is_empty() { 0.0 } else { 48.0 };
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    egui::ScrollArea::vertical().id_salt(("hp", p.ask)).max_height(h).auto_shrink(false).show_rows(ui, 52.0, p.shown.len(), |ui, rows| for at in rows {
                        let i = p.shown[at];
                        let x = &v[i];
                        let on = p.sel.contains(&i);
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 8.0, 52.0), egui::Sense::click());
                        let back = r.shrink2(egui::vec2(0.0, 1.0));
                        if on { ui.painter().rect_filled(back, 10.0, pick()); } else if resp.hovered() { ui.painter().rect_filled(back, 10.0, bg()); }
                        let c = egui::pos2(r.left() + 20.0, r.center().y);
                        let tick = (!root).then(|| ui.interact(egui::Rect::from_center_size(c, egui::vec2(38.0, 48.0)), ui.id().with(("hp", i)), egui::Sense::click()));
                        if !root { paint_tick(ui, c, on); }
                        let b = egui::Rect::from_center_size(egui::pos2(r.left() + 62.0, r.center().y), egui::vec2(40.0, 40.0));
                        let low = x.name.to_lowercase();
                        let cat = p.cats[i].as_str();
                        let pic = if x.dir || !matches!(cat, "Foto" | "Video") { None } else { p.pics.get(&x.key) };
                        if root { seni::tile(ui, b.shrink(3.0), fi::HARD_DRIVE, Color32::from_rgb(142, 142, 147)); }
                        else if x.dir { seni::folder(ui, b, side::AMBER); }
                        else if let Some(t) = &pic {
                            let s = t.size_vec2();
                            egui::Image::new(t).corner_radius(5).paint_at(ui, egui::Rect::from_center_size(b.center(), s * (b.width() / s.x).min(b.height() / s.y)));
                        } else {
                            let col = self.cfg.categories.iter().find(|c| c.name == cat).map_or(Color32::from_rgb(142, 142, 147), |c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
                            seni::sheet(ui, b, ext_of(&low), cat, col);
                        }
                        more::put(ui, ui.painter(), &*x.name, 14.5, ink(), egui::pos2(r.left() + 94.0, r.center().y - 9.0), r.width() - 340.0);
                        if x.size > 0 { ui.painter().text(egui::pos2(r.right() - 130.0, r.center().y), egui::Align2::RIGHT_CENTER, human(x.size), egui::FontId::proportional(14.0), ink()); }
                        ui.painter().text(egui::pos2(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, if x.dir { ic::CARET_RIGHT.to_string() } else { date(x.mtime) }, egui::FontId::proportional(13.0), muted());
                        if tick.is_some_and(|t| t.clicked()) { tg = Some(i); }
                        else if resp.double_clicked() && !x.dir { tg = Some(i); look = Some((x.clone(), cat == "Foto")); }
                        else if resp.clicked() { if x.dir { into = Some(x.clone()); } else { tg = Some(i); } }
                        if !root { resp.context_menu(|ui| {
                            let these = || if on { p.shown.iter().filter(|i| p.sel.contains(i)).map(|&i| v[i].clone()).collect() } else { vec![x.clone()] };
                            if cat == "Foto" && !x.dir && ui.button("Lihat").clicked() { look = Some((x.clone(), true)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Salin ke laptop...")).clicked() { take = Some((these(), false)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Pindahkan ke laptop...")).clicked() { take = Some((these(), true)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Ganti nama")).clicked() { name = Some(Some(x.clone())); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new(RichText::new("Hapus dari HP...").color(danger()))).clicked() { erase = Some(these()); ui.close_menu(); }
                        }); }
                    });
                });
                p.pics.end(&ctx, !free);
                if let Some(i) = tg { if !p.sel.remove(&i) { p.sel.insert(i); } }
                if let Some((x, photo)) = look {
                    if photo { p.look = Some((x.name.clone(), None)); let _ = p.link.tx.send(Ask::Look(x)); }
                    else { self.more.toast = Toast::new("Salin dulu ke laptop untuk membukanya".into(), vec![]); }
                }
            }
        }
        let p = &mut self.more.phone;
        if !p.sel.is_empty() {
            let v = p.picked();
            let (size, dirs): (u64, usize) = (v.iter().map(|x| x.size).sum(), v.iter().filter(|x| x.dir).count());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(free, primary("Hapus dari HP...", danger())).clicked() { erase = Some(v.clone()); }
                if ui.add_enabled(free, primary("Pindahkan ke laptop", solid())).on_hover_text("Disalin dan dicocokkan dulu, baru dihapus dari HP").clicked() { take = Some((v.clone(), true)); }
                if ui.add_enabled(free, Button::new("Salin ke laptop")).clicked() { take = Some((v.clone(), false)); }
                if ui.button("Batal pilih").clicked() { p.sel.clear(); }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(bold(format!("{} dipilih{}", num(v.len()), if dirs == 0 && size > 0 { format!(", {}", human(size)) } else { String::new() }))).truncate()); });
            });
        }
        if let Some(v) = erase { p.erase = Some(v); }
        if let Some(n) = name { let t = n.as_ref().map_or("Folder baru".into(), |x| x.name.clone()); p.name = Some((n, t, None)); }
        if let Some(k) = up { p.at.truncate(k); p.load(); }
        else if let Some(x) = into { p.at.push(x); p.load(); }
        else if again { p.load(); }
        if let Some((v, away)) = take { p.bag = (v, away); self.ask_folder(&ctx, 6, if away { "Pindahkan dari HP ke folder" } else { "Salin dari HP ke folder" }); }
    }

    pub fn phone_modals(&mut self, ctx: &egui::Context) {
        let p = &mut self.more.phone;
        if let Some(v) = &p.erase {
            let (mut go, mut no) = (false, false);
            let dirs = v.iter().filter(|x| x.dir).count();
            let size: u64 = v.iter().map(|x| x.size).sum();
            let hide = modal("hapus-hp", ctx, 440.0, |ui| {
                ui.add(egui::Label::new(bold(if let [x] = &v[..] { format!("Hapus {} dari HP?", transfer::short(std::path::Path::new(&x.name))) } else { format!("Hapus {} item dari HP?", num(v.len())) }).size(20.0)).wrap());
                ui.add(egui::Label::new(bold("Langsung hilang permanen. HP tidak punya Recycle Bin, jadi tidak bisa dikembalikan.").color(danger())).wrap());
                let mut t = if size > 0 { format!("{} akan lega. ", human(size)) } else { String::new() };
                if dirs > 0 { t += &format!("Termasuk {} folder beserta semua isinya. ", num(dirs)); }
                t += "Kalau masih mungkin dibutuhkan, pakai Pindahkan ke laptop.";
                ui.add(egui::Label::new(RichText::new(t).color(muted())).wrap());
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go = ui.add(primary("Hapus permanen", danger())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go {
                let v = p.erase.take().unwrap();
                if let Some(home) = p.at.last().map(|x| x.key.clone()) {
                    p.stop = Default::default();
                    p.going = Some((0, v.len(), v[0].name.clone(), "Menghapus"));
                    let _ = p.link.tx.send(Ask::Drop(v, home, p.stop.clone()));
                }
            } else if no || hide { p.erase = None; }
        }
        if let Some((x, mut t, mut err)) = p.name.take() {
            let (mut go, mut no) = (false, false);
            let hide = modal("nama-hp", ctx, 420.0, |ui| {
                ui.heading(if x.is_some() { "Ganti nama di HP" } else { "Folder baru di HP" });
                let mut o = egui::TextEdit::singleline(&mut t).id(egui::Id::new("nama-di-hp")).margin(egui::Margin::symmetric(12, 9)).desired_width(f32::INFINITY).show(ui);
                if !o.response.has_focus() && !o.response.lost_focus() {
                    // Langsung tersorot, tanpa akhiran seperti .jpg.
                    o.response.request_focus();
                    let n = t.rfind('.').filter(|i| *i > 0 && x.as_ref().is_some_and(|x| !x.dir)).map_or(t.chars().count(), |i| t[..i].chars().count());
                    o.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    o.state.store(ui.ctx(), o.response.id);
                }
                let e = o.response;
                go = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(m) = err { ui.label(RichText::new(m).color(danger())); }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go |= ui.add(primary("Simpan", solid())).clicked();
                    no = ui.button("Batal").clicked();
                });
            });
            if go {
                let n = t.trim().to_string();
                err = picker::valid(&n).err();
                let same = matches!(&p.items, Some(Ok(v)) if v.iter().any(|y| y.name.to_lowercase() == n.to_lowercase() && x.as_ref().is_none_or(|x| x.key != y.key)));
                if err.is_none() && same { err = Some("Sudah ada yang bernama itu di sini."); }
                if err.is_none() {
                    match (&x, p.at.last()) { (Some(x), _) => { if x.name != n { let _ = p.link.tx.send(Ask::Name(x.clone(), n)); } } (None, Some(d)) => { let _ = p.link.tx.send(Ask::Make(d.key.clone(), n)); } _ => {} }
                    return;
                }
            }
            if !(no || hide) { p.name = Some((x, t, err)); }
        }
        if let Some((n, t)) = &p.look {
            let s = ctx.screen_rect().size() - egui::vec2(120.0, 170.0);
            let mut no = false;
            let hide = modal("lihat-hp", ctx, s.x.min(900.0), |ui| {
                let w = ui.available_width();
                ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| { no = ui.button("Tutup").clicked(); ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(bold(n)).truncate()); }); }));
                let (r, _) = ui.allocate_exact_size(egui::vec2(w, s.y), egui::Sense::hover());
                match t {
                    Some(Ok(t)) => { let z = t.size_vec2(); egui::Image::new(t).corner_radius(8).paint_at(ui, egui::Rect::from_center_size(r.center(), z * (r.width() / z.x).min(r.height() / z.y).min(2.0))); }
                    x => { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, if x.is_none() { "Mengambil dari HP..." } else { "Fotonya tidak bisa ditampilkan. Salin dulu ke laptop." }, egui::FontId::proportional(14.0), muted()); }
                }
            });
            if no || hide { p.look = None; }
        }
    }
}
