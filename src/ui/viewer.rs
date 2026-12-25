//! Penampil di dalam Rapiin: arsip, PDF, Word, Excel, PowerPoint, dan teks.

use super::more::{modal, put, Toast};
use super::*;
use crate::archive::{self, Item};
use crate::office::{self, Doc, Line, Sheet};
use crate::pdf;
use std::collections::HashSet;
use std::sync::mpsc::Sender;

enum Data { Pack(Vec<Item>), Lines(Vec<Line>), Sheets(Vec<Sheet>), Text(Vec<String>), Pages(Vec<(f32, f32)>) }
struct Row { name: String, at: Option<usize>, size: u64, count: usize }
type TextureHandle = egui::TextureHandle;
enum Peek { Wait, Pic(TextureHandle), Text(String), No(&'static str) }
enum Look { Pic(egui::ColorImage), Text(String), No(&'static str) }

pub struct Viewer {
    pub path: PathBuf,
    size: u64,
    data: Option<Result<Data, String>>,
    rx: Receiver<Result<Data, String>>,
    // arsip
    dir: String,
    rows: Vec<Row>,
    stale: bool,
    sel: HashSet<usize>,
    peek: Option<(usize, Peek)>,
    peek_rx: Option<Receiver<Look>>,
    // dokumen
    shown: usize,
    sheet: usize,
    zoom: f32,
    ask: Option<Sender<(usize, u32)>>,
    got: Option<Receiver<pdf::Got>>,
    pages: HashMap<usize, (u32, TextureHandle)>,
    asked: HashSet<(usize, u32)>,
}

pub const TEXT: &[&str] = &[
    "txt", "md", "log", "json", "csv", "yml", "yaml", "xml", "html", "htm", "css", "js", "ts", "py", "rs", "php", "java", "kt", "dart", "c", "cpp", "h", "cs", "go", "sql", "sh", "ini", "toml", "srt",
    "bat", "cmd", "ps1", "vbs", "reg", "jsx", "tsx", "vue", "rb", "lua", "env", "conf", "cfg", "tex", "gradle", "ipynb",
];

/// `n` = alamat ternormalisasi.
pub fn reads(n: &str) -> bool {
    let e = ext_of(n);
    archive::is(n) || e == "pdf" || office::KINDS.contains(&e) || TEXT.contains(&e)
}

fn letters(b: &[u8]) -> String {
    // Notepad lama menyimpan UTF-16.
    if b.starts_with(&[0xFF, 0xFE]) { return String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()); }
    String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).into_owned()
}

impl Viewer {
    pub fn new(ctx: &egui::Context, path: PathBuf, size: u64) -> Self {
        let (tx, rx) = channel();
        let n = norm_path(&path);
        let (mut ask, mut got) = (None, None);
        if ext_of(&n) == "pdf" {
            let (a, g) = pdf::open(ctx, path.clone());
            (ask, got) = (Some(a), Some(g));
        } else {
            let (p, c) = (path.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = if archive::is(&n) { archive::list(&p).map(Data::Pack) }
                    else if office::KINDS.contains(&ext_of(&n)) { office::read(&p).map(|d| match d { Doc::Lines(l) => Data::Lines(l), Doc::Sheets(s) => Data::Sheets(s) }) }
                    else {
                        use std::io::Read;
                        let mut b = vec![];
                        std::fs::File::open(&p).and_then(|f| f.take(8 << 20).read_to_end(&mut b)).map(|_| Data::Text(letters(&b).lines().map(|l| l.replace('\t', "    ").chars().take(2000).collect()).collect()))
                            .map_err(|e| crate::why::Cause::from_io(&e).text())
                    };
                let _ = tx.send(r);
                c.request_repaint();
            });
        }
        Viewer { path, size, data: None, rx, dir: String::new(), rows: vec![], stale: true, sel: HashSet::new(), peek: None, peek_rx: None, shown: 300, sheet: 0, zoom: 1.0, ask, got, pages: HashMap::new(), asked: HashSet::new() }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Ok(d) = self.rx.try_recv() { self.data = Some(d); }
        while let Some(Ok(g)) = self.got.as_ref().map(|g| g.try_recv()) {
            match g {
                pdf::Got::Pages(v) => self.data = Some(Ok(Data::Pages(v))),
                pdf::Got::Fail(e) => self.data = Some(Err(e)),
                pdf::Got::Page(i, w, img) => {
                    self.asked.remove(&(i, w));
                    if let Some(img) = img { self.pages.insert(i, (w, ctx.load_texture(format!("pdf{i}"), img, egui::TextureOptions::LINEAR))); }
                }
            }
        }
        if let Some(Ok(l)) = self.peek_rx.as_ref().map(|r| r.try_recv()) {
            self.peek_rx = None;
            if let Some((_, p)) = &mut self.peek {
                *p = match l { Look::Pic(i) => Peek::Pic(ctx.load_texture("isi-arsip", i, egui::TextureOptions::LINEAR)), Look::Text(t) => Peek::Text(t), Look::No(t) => Peek::No(t) };
            }
        }
    }

    /// Isi folder yang sedang dibuka di dalam arsip.
    fn fold(&mut self) {
        let Some(Ok(Data::Pack(v))) = &self.data else { return };
        if !std::mem::take(&mut self.stale) { return; }
        let pre = if self.dir.is_empty() { String::new() } else { format!("{}/", self.dir) };
        let (mut dirs, mut files) = (std::collections::BTreeMap::<String, (u64, usize)>::new(), vec![]);
        for (i, x) in v.iter().enumerate() {
            let Some(r) = x.name.strip_prefix(&pre).filter(|r| !r.is_empty()) else { continue };
            match r.split_once('/') {
                Some((d, _)) => { let e = dirs.entry(d.into()).or_default(); e.0 += x.size; e.1 += !x.dir as usize; }
                None if x.dir => { dirs.entry(r.into()).or_default(); }
                None => files.push(Row { name: r.into(), at: Some(i), size: x.size, count: 0 }),
            }
        }
        files.sort_by_cached_key(|f| f.name.to_lowercase());
        self.rows = dirs.into_iter().map(|(n, (size, count))| Row { name: n, at: None, size, count }).chain(files).collect();
    }

    fn peek_at(&mut self, ctx: &egui::Context, i: usize) {
        let Some(Ok(Data::Pack(v))) = &self.data else { return };
        let (item, p, c, (tx, rx)) = (v[i].clone(), self.path.clone(), ctx.clone(), channel());
        (self.peek, self.peek_rx) = (Some((i, Peek::Wait)), Some(rx));
        std::thread::spawn(move || {
            let n = item.name.to_lowercase();
            let e = ext_of(&n);
            let l = if item.locked { Look::No("File ini dikunci kata sandi.") }
                else if matches!(e, "png" | "jpg" | "jpeg") {
                    if item.size > 80 << 20 { Look::No("Fotonya terlalu besar untuk dilihat di sini. Ekstrak dulu.") }
                    else {
                        match archive::read(&p, i, &item, 80 << 20).ok().and_then(|b| image::load_from_memory(&b).ok()) {
                            Some(g) => { let g = if g.width().max(g.height()) > 1600 { g.thumbnail(1600, 1600) } else { g }.to_rgba8(); Look::Pic(egui::ColorImage::from_rgba_unmultiplied([g.width() as usize, g.height() as usize], &g)) }
                            None => Look::No("Fotonya tidak bisa dibaca."),
                        }
                    }
                } else if TEXT.contains(&e) {
                    archive::read(&p, i, &item, 60_000).map_or(Look::No("Isinya tidak bisa dibaca."), |b| Look::Text(letters(&b).replace('\t', "    ")))
                } else { Look::No("Ekstrak dulu untuk membuka jenis file ini.") };
            let _ = tx.send(l);
            c.request_repaint();
        });
    }
}

enum Want { None, Close, Outside, All, Some, To }

impl App {
    pub fn open_viewer(&mut self, ctx: &egui::Context, p: PathBuf, size: u64) {
        self.more.viewer = Some(Viewer::new(ctx, p, size));
    }

    pub fn viewer_modal(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.more.viewer.take() else { return };
        v.poll(ctx);
        v.fold();
        let screen = ctx.screen_rect().size();
        let (w, h) = ((screen.x - 90.0).min(1180.0), screen.y - 190.0);
        let mut want = Want::None;
        let free = self.rx.is_none();
        let name = v.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let hide = modal("penampil", ctx, w, |ui| {
            ui.style_mut().interaction.selectable_labels = true;
            ui.horizontal(|ui| {
                ui.set_height(34.0);
                let cat = category_of(&norm_path(&v.path), &self.cfg);
                let (r, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                { let n = norm_path(&v.path); seni::sheet(ui, r, ext_of(&n), &cat, self.color(&cat)); }
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Tutup", solid())).clicked() { want = Want::Close; }
                    if ui.button("Buka di aplikasi lain").on_hover_text("Untuk mengedit atau mencetak").clicked() { want = Want::Outside; }
                    if matches!(v.data, Some(Ok(Data::Pages(_)))) {
                        if ui.button(ic::PLUS).on_hover_text("Perbesar").clicked() { v.zoom = (v.zoom * 1.2).min(3.0); }
                        ui.label(RichText::new(format!("{:.0}%", v.zoom * 100.0)).color(muted()));
                        if ui.button(ic::MINUS).on_hover_text("Perkecil").clicked() { v.zoom = (v.zoom / 1.2).max(0.4); }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(bold(&name).size(17.0)).truncate().selectable(false)); });
                });
            });
            ui.add_space(4.0);
            let mut to_dir = None;
            let mut look = None;
            match &v.data {
                Some(Ok(Data::Pack(items))) => {
                    let files = items.iter().filter(|x| !x.dir).count();
                    ui.horizontal(|ui| {
                        ui.set_height(24.0);
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if ui.add(Button::new(if v.dir.is_empty() { bold("Isi arsip") } else { RichText::new("Isi arsip").color(accent()) }).frame(false)).clicked() { to_dir = Some(String::new()); }
                        let parts: Vec<&str> = v.dir.split('/').filter(|x| !x.is_empty()).collect();
                        for (k, p) in parts.iter().enumerate() {
                            ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(muted()));
                            if ui.add(Button::new(if k + 1 == parts.len() { bold(*p) } else { RichText::new(*p).color(accent()) }).frame(false)).clicked() { to_dir = Some(parts[..=k].join("/")); }
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("{} file, {}", num(files), human(items.iter().map(|x| x.size).sum()))).size(13.0).color(muted()));
                    });
                    let (all, _) = ui.allocate_exact_size(egui::vec2(w, h - 74.0), egui::Sense::hover());
                    let (l, r) = if v.peek.is_some() { all.split_left_right_at_x(all.left() + w * 0.5) } else { (all, egui::Rect::NOTHING) };
                    let l = if v.peek.is_some() { l.with_max_x(l.right() - 10.0) } else { l };
                    ui.painter().rect_filled(l, 12.0, bg());
                    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(l.shrink(8.0)));
                    u.spacing_mut().item_spacing.y = 1.0;
                    if v.rows.is_empty() { u.painter().text(l.center(), egui::Align2::CENTER_CENTER, "Arsipnya kosong", egui::FontId::proportional(14.0), muted()); }
                    let ticks = archive::is_zip(&v.path);
                    let sel = &mut v.sel;
                    egui::ScrollArea::vertical().id_salt(("arsip", &v.dir)).auto_shrink(false).show_rows(&mut u, 40.0, v.rows.len(), |ui, rg| for x in &v.rows[rg] {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
                        let open = x.at.is_some() && v.peek.as_ref().is_some_and(|p| Some(p.0) == x.at);
                        if open { ui.painter().rect_filled(r, 9.0, pick()); } else if resp.hovered() { ui.painter().rect_filled(r, 9.0, hover()); }
                        let mut left = r.left() + 8.0;
                        if ticks {
                            let t = egui::Rect::from_center_size(egui::pos2(left + 11.0, r.center().y), egui::vec2(24.0, 24.0));
                            let pre = if v.dir.is_empty() { x.name.clone() } else { format!("{}/{}", v.dir, x.name) } + "/";
                            let mine: Vec<usize> = match x.at { Some(i) => vec![i], None => if resp.hovered() || !sel.is_empty() { items.iter().enumerate().filter(|(_, y)| !y.dir && y.name.starts_with(&pre)).map(|y| y.0).collect() } else { vec![] } };
                            let on = !mine.is_empty() && mine.iter().all(|i| sel.contains(i));
                            paint_tick(ui, t.center(), on);
                            if ui.interact(t, ui.id().with(("t", &x.name)), egui::Sense::click()).clicked() { for i in mine { if on { sel.remove(&i); } else { sel.insert(i); } } }
                            left += 32.0;
                        }
                        let b = egui::Rect::from_min_size(egui::pos2(left, r.center().y - 14.0), egui::vec2(28.0, 28.0));
                        if x.at.is_none() { seni::folder(ui, b, side::AMBER); }
                        else { let n = x.name.to_lowercase(); let c = category_of(&n, &self.cfg); seni::sheet(ui, b, ext_of(&n), &c, self.color(&c)); }
                        let info = if x.at.is_none() { format!("{} file, {}", num(x.count), human(x.size)) } else { human(x.size) };
                        ui.painter().text(egui::pos2(r.right() - 12.0, r.center().y), egui::Align2::RIGHT_CENTER, info, egui::FontId::proportional(13.0), muted());
                        put(ui, ui.painter(), &x.name, 14.5, ink(), egui::pos2(left + 38.0, r.center().y - 9.0), r.right() - left - 190.0);
                        if resp.clicked() { match x.at { Some(i) => look = Some(i), None => to_dir = Some(if v.dir.is_empty() { x.name.clone() } else { format!("{}/{}", v.dir, x.name) }) } }
                    });
                    if let Some((i, p)) = &v.peek {
                        ui.painter().rect_filled(r, 12.0, bg());
                        let base = items[*i].name.rsplit('/').next().unwrap_or("");
                        put(ui, ui.painter(), base, 14.0, ink(), r.left_top() + egui::vec2(14.0, 10.0), r.width() - 28.0);
                        let a = egui::Rect::from_min_max(r.min + egui::vec2(12.0, 36.0), r.max - egui::vec2(12.0, 12.0));
                        match p {
                            Peek::Pic(t) => { let s = t.size_vec2(); egui::Image::new(t).corner_radius(8).paint_at(ui, egui::Rect::from_center_size(a.center(), s * (a.width() / s.x).min(a.height() / s.y).min(2.0))); }
                            Peek::Text(t) => { let mut u = ui.new_child(egui::UiBuilder::new().max_rect(a)); egui::ScrollArea::both().auto_shrink(false).show(&mut u, |ui| ui.add(egui::Label::new(RichText::new(t).monospace()).extend())); }
                            Peek::Wait => { ui.painter().text(a.center(), egui::Align2::CENTER_CENTER, "Memuat...", egui::FontId::proportional(14.0), muted()); }
                            Peek::No(t) => { ui.painter().text(a.center(), egui::Align2::CENTER_CENTER, *t, egui::FontId::proportional(14.0), muted()); }
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(free && files > 0, primary("Ekstrak semua", solid())).on_hover_text("Ke folder baru di sebelah arsipnya").clicked() { want = Want::All; }
                        if !v.sel.is_empty() && ui.add_enabled(free, Button::new(format!("Ekstrak {} terpilih", num(v.sel.len())))).clicked() { want = Want::Some; }
                        if ui.add_enabled(free && files > 0, Button::new("Ekstrak ke folder lain...")).clicked() { want = Want::To; }
                        if !free { ui.label(RichText::new("Tunggu pekerjaan yang sedang berjalan selesai.").color(muted())); }
                    });
                }
                Some(Ok(d)) => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
                    ui.painter().rect_filled(r, 12.0, bg());
                    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)));
                    match d {
                        Data::Lines(l) => lines(&mut u, l, &mut v.shown),
                        Data::Text(t) => {
                            let hgt = u.text_style_height(&egui::TextStyle::Monospace);
                            u.spacing_mut().item_spacing.y = 2.0;
                            egui::ScrollArea::both().auto_shrink(false).show_rows(&mut u, hgt, t.len(), |ui, rg| for k in rg {
                                ui.horizontal(|ui| { ui.add(egui::Label::new(RichText::new(format!("{:>4}", k + 1)).monospace().color(muted())).selectable(false)); ui.add(egui::Label::new(RichText::new(&t[k]).monospace()).extend()); });
                            });
                        }
                        Data::Sheets(s) => sheets(&mut u, s, &mut v.sheet),
                        Data::Pages(p) => {
                            if u.input(|i| i.modifiers.command) { let z = u.input(|i| i.zoom_delta()); if z != 1.0 { v.zoom = (v.zoom * z).clamp(0.4, 3.0); } }
                            let page = (u.available_width() - 24.0).min(860.0) * v.zoom;
                            let gap = 14.0;
                            let tops: Vec<f32> = p.iter().scan(0.0, |y, s| { let t = *y; *y += page * s.1 / s.0 + gap; Some(t) }).collect();
                            let tall = tops.last().map_or(0.0, |t| t + page * p[p.len() - 1].1 / p[p.len() - 1].0);
                            let px = ((page * u.ctx().pixels_per_point() / 64.0).ceil() as u32 * 64).clamp(256, 2400);
                            let mut near = 0..0;
                            egui::ScrollArea::both().auto_shrink(false).show_viewport(&mut u, |ui, view| {
                                let wide = page.max(ui.available_width());
                                let (area, _) = ui.allocate_exact_size(egui::vec2(wide, tall), egui::Sense::hover());
                                let a = tops.partition_point(|t| *t < view.top()).saturating_sub(1);
                                let b = tops.partition_point(|t| *t < view.bottom()).max(a + 1).min(p.len());
                                for i in a..b {
                                    let q = egui::Rect::from_min_size(area.min + egui::vec2((wide - page) / 2.0, tops[i]), egui::vec2(page, page * p[i].1 / p[i].0));
                                    ui.painter().rect_filled(q, 3.0, Color32::WHITE);
                                    match v.pages.get(&i) {
                                        Some((_, t)) => { egui::Image::new(t).paint_at(ui, q); }
                                        None => { ui.painter().text(q.center_top() + egui::vec2(0.0, 60.0), egui::Align2::CENTER_CENTER, "Memuat halaman...", egui::FontId::proportional(14.0), Color32::from_gray(140)); }
                                    }
                                    ui.painter().text(q.right_bottom() - egui::vec2(10.0, 8.0), egui::Align2::RIGHT_BOTTOM, format!("{} / {}", i + 1, p.len()), egui::FontId::proportional(11.0), Color32::from_gray(140));
                                }
                                near = a..b;
                            });
                            // Hanya halaman di sekitar layar yang disimpan, supaya PDF ratusan halaman tetap ringan.
                            for i in near.start..(near.end + 1).min(p.len()) {
                                if v.pages.get(&i).is_none_or(|x| x.0 != px) && v.asked.len() < 4 && v.asked.insert((i, px)) { if let Some(a) = &v.ask { let _ = a.send((i, px)); } }
                            }
                            v.pages.retain(|i, _| *i + 3 >= near.start && *i <= near.end + 3);
                        }
                        Data::Pack(_) => {}
                    }
                }
                other => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
                    ui.painter().rect_filled(r, 12.0, bg());
                    let t = if let Some(Err(e)) = other { e.as_str() } else { "Membuka..." };
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(15.0), muted());
                }
            }
            if let Some(d) = to_dir { (v.dir, v.stale) = (d, true); }
            if let Some(i) = look { v.peek_at(ui.ctx(), i); }
        });
        let path = v.path.clone();
        let _ = v.size;
        match want {
            Want::Close => return,
            Want::Outside => platform::open(&path),
            Want::All => return self.unpack(ctx, path, None, None),
            Want::Some => return self.unpack(ctx, path, Some(v.sel), None),
            Want::To => {
                self.more.unpack = Some((path, (!v.sel.is_empty()).then(|| v.sel.clone())));
                self.ask_folder(ctx, 4, "Ekstrak ke folder");
            }
            Want::None if hide && self.more.picker.is_none() => return,
            Want::None => {}
        }
        self.more.viewer = Some(v);
    }

    /// Ekstrak di belakang, lalu hasilnya langsung masuk daftar file.
    pub fn unpack(&mut self, ctx: &egui::Context, p: PathBuf, only: Option<HashSet<usize>>, parent: Option<PathBuf>) {
        if self.rx.is_some() { return; }
        self.busy = "Mengekstrak...".into();
        self.deleting = true;
        (self.more.since, self.more.toast, self.more.viewer) = (Some(std::time::Instant::now()), None, None);
        let (cfg, sys) = (self.cfg.clone(), self.sys.clone());
        self.spawn(ctx, move |send, cancel| {
            let dest = archive::free_dir(parent.as_deref().or(p.parent()).unwrap_or(&p), &p);
            let r = archive::extract(&p, only.as_ref(), &dest, cancel, |a, b| send(Msg::Progress(format!("Mengekstrak... {a} dari {b}"))));
            let new = if dest.exists() { scan(&[dest.to_string_lossy().into_owned()], &cfg, &sys, &AtomicBool::new(false), |_, _| {}).0 } else { vec![] };
            send(Msg::Fresh(match &r { Ok(n) => format!("{} file diekstrak", num(*n)), Err(e) => e.clone() }, dest.exists().then_some(dest), new));
        });
    }

    /// File baru hasil ekstrak atau salin.
    pub fn fresh(&mut self, text: String, dir: Option<PathBuf>, new: Vec<Entry>) {
        let roots: Vec<String> = self.cfg.folders.iter().map(|f| norm(f)).collect();
        let seen = dir.as_ref().is_some_and(|d| roots.iter().any(|r| inside(&norm_path(d), r)));
        self.log_lines(vec![format!("{text}  {}", dir.as_ref().map_or(String::new(), |d| d.display().to_string()))]);
        if seen { self.absorb(new); }
        self.read_disks();
        self.deleting = false;
        self.save_index();
        let here = self.here();
        self.more.toast = Toast::new(text, vec![]).map(|t| t.with(dir.filter(|d| seen && here.as_ref() != Some(d))));
    }
}

fn lines(ui: &mut Ui, l: &[Line], shown: &mut usize) {
    let n = (*shown).min(l.len());
    let out = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let side = ((ui.available_width() - 760.0) / 2.0).max(6.0);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(side as i8, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (k, x) in l[..n].iter().enumerate() {
                match x {
                    Line::Title(t) => { ui.add_space(8.0); ui.add(egui::Label::new(bold(t).size(22.0)).wrap()); ui.add_space(4.0); }
                    Line::Head(t) => { ui.add_space(12.0); ui.add(egui::Label::new(bold(t).size(17.0)).wrap()); }
                    Line::Text(t) => { if t.is_empty() { ui.add_space(6.0); } else { ui.add(egui::Label::new(RichText::new(t).size(15.0)).wrap()); } }
                    Line::Item(t) => { ui.horizontal_top(|ui| { ui.label("•"); ui.add(egui::Label::new(RichText::new(t).size(15.0)).wrap()); }); }
                    Line::Row(r) => {
                        let w = (ui.available_width() / r.len().max(1) as f32 - 8.0).max(40.0);
                        ui.push_id(k, |ui| ui.horizontal_top(|ui| for c in r { ui.allocate_ui(egui::vec2(w, 0.0), |ui| { ui.set_width(w); ui.add(egui::Label::new(RichText::new(c).size(14.0)).wrap()); }); }));
                        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() - 2.0, egui::Stroke::new(1.0_f32, line()));
                    }
                }
            }
        });
    });
    // Dokumen panjang ditambah sedikit demi sedikit saat digulir.
    if n < l.len() && out.state.offset.y + out.inner_rect.height() * 2.0 > out.content_size.y { *shown += 300; ui.ctx().request_repaint(); }
}

fn letter(mut i: usize) -> String {
    let mut s = vec![];
    loop { s.push(b'A' + (i % 26) as u8); if i < 26 { break; } i = i / 26 - 1; }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn sheets(ui: &mut Ui, s: &[Sheet], at: &mut usize) {
    let x = &s[(*at).min(s.len() - 1)];
    let cols = x.rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let foot = if s.len() > 1 || x.more { 40.0 } else { 0.0 };
    let r = ui.available_rect_before_wrap();
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.with_max_y(r.bottom() - foot)));
    if cols == 0 { u.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Lembar ini kosong", egui::FontId::proportional(14.0), muted()); }
    else {
        // Lebar kolom dari isi 60 baris pertama.
        let wide: Vec<f32> = (0..cols).map(|c| x.rows.iter().take(60).filter_map(|r| r.get(c)).map(|t| t.chars().count()).max().unwrap_or(0) as f32 * 7.6 + 22.0).map(|w| w.clamp(56.0, 280.0)).collect();
        u.push_id(*at, |ui| egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            let mut t = TableBuilder::new(ui).striped(true).cell_layout(Layout::left_to_right(Align::Center)).column(Column::exact(44.0));
            for w in &wide { t = t.column(Column::initial(*w).at_least(30.0).resizable(true).clip(true)); }
            t.header(24.0, |mut h| { h.col(|_| {}); for c in 0..cols { h.col(|ui| { ui.label(RichText::new(letter(c)).size(12.5).color(muted())); }); } })
                .body(|b| b.rows(24.0, x.rows.len(), |mut row| {
                    let k = row.index();
                    row.col(|ui| { ui.label(RichText::new(num(k + 1)).size(12.0).color(muted())); });
                    for c in 0..cols { row.col(|ui| if let Some(t) = x.rows[k].get(c).filter(|t| !t.is_empty()) {
                        let t = t.replace('\n', " ");
                        ui.add(egui::Label::new(if k == 0 { bold(&t) } else { RichText::new(&t) }).truncate());
                    }); }
                }));
        }));
    }
    if foot > 0.0 {
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.with_min_y(r.bottom() - 32.0)).layout(Layout::left_to_right(Align::Center)));
        egui::ScrollArea::horizontal().show(&mut u, |ui| ui.horizontal(|ui| {
            for (k, y) in s.iter().enumerate() { if ui.add(Button::new(RichText::new(&y.name).color(if k == *at { Color32::WHITE } else { ink() })).fill(if k == *at { solid() } else { fill() })).clicked() { *at = k; } }
            if x.more { ui.label(RichText::new("Hanya 5.000 baris pertama yang tampil.").size(13.0).color(muted())); }
        }));
    }
}
