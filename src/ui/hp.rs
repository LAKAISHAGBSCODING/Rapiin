//! Tab HP: galeri dari seluruh isi HP, atau folder per folder. Bisa dilihat, diputar, disalin, dipindah, diganti nama, dan dihapus.

use super::more::{controls, modal, Toast};
use super::*;
use crate::hp::{kind, slot, Book, KINDS, Sums, Ask, Fetch, Key, Link, Pics, Scan, Tell, Thing, Tray};
use crate::player::{self, Player};
use std::collections::HashSet;

const ORDER: [&str; 4] = ["Terbaru", "Terlama", "Terbesar", "Nama A-Z"];

/// Yang tampil di galeri: gambar dan video.
fn seen(k: &str) -> bool { matches!(k, "Foto" | "Video" | "Screenshot") }

fn dye(k: &str) -> Color32 {
    let c = match k { "Foto" => [255, 149, 0], "Video" => [175, 82, 222], "Screenshot" => [255, 159, 10], "Audio" => [255, 69, 110], "Dokumen" => [0, 122, 255], "Aplikasi" => [52, 199, 89], "Arsip" => [162, 132, 94], _ => [142, 142, 147] };
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Satu file HP yang sedang dibuka.
struct Look { x: Thing, kind: &'static str, job: Option<Fetch>, got: Option<(PathBuf, Tray)>, pic: Option<egui::TextureHandle>, err: Option<String>, since: std::time::Instant }

/// Yang dilihat satu tab HP. Tiap tab punya sendiri; yang sedang tidak dipakai disimpan di Phone::views.
#[derive(Default)]
struct View { at: Vec<Thing>, folder: bool, items: Option<Result<Vec<Thing>, String>>, ask: u64, skip: bool, hops: Vec<usize>, top: bool, sel: HashSet<Key>, kind: Option<&'static str>, order: usize, shown: Vec<usize>, tally: Vec<(&'static str, usize, u64)>, stale: bool, seen: u64, dirty: bool }

/// Catatan isi satu HP, dipakai bersama oleh semua tabnya.
#[derive(Default)]
struct Store { book: Book, next: Option<Book>, part: Option<String>, old: bool, scan: Option<Scan>, fresh: f64, root: Option<Thing> }

/// Asal barang: nama HP dan foldernya.
#[derive(Default, Clone)]
pub struct Src { phone: String, at: String }

/// Pekerjaan yang sedang berjalan: folder HP yang berubah, dan alamat folder yang ikut diproses.
#[derive(Default)]
struct Job { src: Src, dirs: Vec<(Key, String)>, to: Option<(Key, String)> }

pub struct Phone {
    /// Tab yang sedang dimuat, tab HP lainnya, HP yang sedang dimuat, dan HP lainnya
    seat: u64,
    views: HashMap<u64, View>,
    which: String,
    stores: HashMap<String, Store>,
    root: Option<Thing>,
    /// Naik tiap kali catatan isi HP berubah, supaya tab lain tahu harus menyusun ulang
    ver: u64,
    seen: u64,
    dirty: bool,
    tick: u64,
    /// Isi HP pernah tidak terbaca, misalnya masih terkunci; dicoba lagi begitu foldernya bisa dibuka
    again: bool,
    job: Job,
    /// Asal isi `bag` dan `clip`
    pub from: Src,
    pub clip_from: Src,
    link: Link,
    pics: Pics,
    pub list: Vec<Thing>,
    space: HashMap<String, (u64, u64)>,
    /// HP lalu folder-folder yang sedang dibuka
    at: Vec<Thing>,
    /// Folder per folder, bukan galeri
    folder: bool,
    items: Option<Result<Vec<Thing>, String>>,
    ask: u64,
    book: Book,
    /// Pembacaan ulang yang belum selesai; catatan lama tetap dipakai sampai yang baru lengkap
    next: Option<Book>,
    /// Yang sedang dibaca ulang cuma folder ini
    part: Option<String>,
    /// Catatannya dari pembukaan sebelumnya, belum dicocokkan
    old: bool,
    scan: Option<Scan>,
    /// Lewati folder yang isinya cuma satu folder, selama sedang menyaring
    skip: bool,
    /// Kedalaman tempat-tempat yang dilewati, supaya Kembali tidak mengulang folder yang dilompati
    hops: Vec<usize>,
    fresh: f64,
    top: bool,
    sel: HashSet<Key>,
    kind: Option<&'static str>,
    order: usize,
    /// Urutan yang tampil; disusun ulang hanya kalau isinya atau pilihannya berganti
    shown: Vec<usize>,
    tally: Vec<(&'static str, usize, u64)>,
    stale: bool,
    /// Menunggu folder tujuan dipilih; true = hapus dari HP setelah disalin
    pub bag: (Vec<Thing>, bool),
    /// Disalin (false) atau dipotong (true) dengan Ctrl+C / Ctrl+X
    pub clip: (Vec<Thing>, bool),
    going: Option<(usize, usize, String, &'static str)>,
    stop: Arc<AtomicBool>,
    /// Menunggu kepastian sebelum dihapus permanen
    erase: Option<Vec<Thing>>,
    /// Ganti nama benda ini, atau folder baru kalau None
    name: Option<(Option<Thing>, String, Option<&'static str>)>,
    look: Option<Look>,
    /// Dokumen yang sedang dibaca; filenya sementara di laptop
    guest: Option<Tray>,
}

impl Phone {
    pub fn new(ctx: &egui::Context) -> Self {
        Phone { seat: 0, views: HashMap::new(), which: String::new(), stores: HashMap::new(), root: None, ver: 1, seen: 0, dirty: false, tick: 0, again: false, job: Job::default(), from: Src::default(), clip_from: Src::default(), link: Link::start(ctx), pics: Pics::new(ctx), list: vec![], space: HashMap::new(), at: vec![], folder: false, items: None, ask: 0, book: Book::default(), next: None, part: None, old: false, scan: None, skip: false, hops: vec![], fresh: 0.0, top: true, sel: HashSet::new(), kind: None, order: 0, shown: vec![], tally: vec![], stale: true, bag: (vec![], false), clip: (vec![], false), going: None, stop: Default::default(), erase: None, name: None, look: None, guest: None }
    }
    fn load(&mut self) {
        self.tick += 1;
        (self.ask, self.dirty, self.again) = (self.tick, false, true);
        (self.items, self.sel, self.stale) = (None, HashSet::new(), true);
        if let Some(x) = self.at.last() { let _ = self.link.tx.send(Ask::List(self.ask, x.key.clone())); }
    }
    /// Baca seluruh isi HP. `full` = jangan pakai catatan lama, dipakai tombol baca ulang.
    fn gather(&mut self, ctx: &egui::Context) { self.gather_all(ctx, false) }
    fn gather_all(&mut self, ctx: &egui::Context, full: bool) {
        let Some(x) = &self.root else { return };
        self.scan = Some(Scan::start(ctx, x.key.clone(), None, (!full && !self.book.all.is_empty()).then(|| self.book.clone())));
        self.part = None;
        self.next = (!self.book.all.is_empty()).then(Book::default);
        self.fresh = 0.0;
        self.touch();
    }
    /// Cuma folder ini yang berubah, jadi cuma itu yang dibaca ulang.
    fn gather_part(&mut self, ctx: &egui::Context, (k, at): (Key, String)) {
        if self.scan.is_some() || at.is_empty() { return self.gather(ctx); }
        self.scan = Some(Scan::start(ctx, k, Some(at.clone()), None));
        (self.part, self.next) = (Some(at), Some(Book::default()));
    }
    /// Mulai membaca HP ini kalau belum. Dipanggil begitu dicolok, jadi saat tabnya dibuka isinya sudah siap.
    fn ready(&mut self, ctx: &egui::Context, x: Thing) {
        if self.root.is_none() {
            let old = Book::open(&x.key);
            (self.root, self.old, self.next) = (Some(x), old.is_some(), None);
            self.book = old.unwrap_or_default();
        } else if self.scan.is_some() || !self.book.all.is_empty() { return; }
        // Tadi mungkin masih terkunci, jadi dicoba lagi.
        self.gather(ctx);
    }
    fn touch(&mut self) { self.ver += 1; self.stale = true; }
    fn view_swap(&mut self, v: &mut View) {
        use std::mem::swap;
        swap(&mut self.at, &mut v.at); swap(&mut self.folder, &mut v.folder); swap(&mut self.items, &mut v.items); swap(&mut self.ask, &mut v.ask);
        swap(&mut self.skip, &mut v.skip); swap(&mut self.hops, &mut v.hops); swap(&mut self.top, &mut v.top); swap(&mut self.sel, &mut v.sel);
        swap(&mut self.kind, &mut v.kind); swap(&mut self.order, &mut v.order); swap(&mut self.shown, &mut v.shown); swap(&mut self.tally, &mut v.tally);
        swap(&mut self.stale, &mut v.stale); swap(&mut self.seen, &mut v.seen); swap(&mut self.dirty, &mut v.dirty);
    }
    fn store_to(&mut self, name: &str) {
        if self.which == name { return; }
        let mut s = self.stores.remove(name).unwrap_or_default();
        use std::mem::swap;
        swap(&mut self.book, &mut s.book); swap(&mut self.next, &mut s.next); swap(&mut self.part, &mut s.part); swap(&mut self.old, &mut s.old);
        swap(&mut self.scan, &mut s.scan); swap(&mut self.fresh, &mut s.fresh); swap(&mut self.root, &mut s.root);
        let was = std::mem::replace(&mut self.which, name.into());
        if !was.is_empty() { self.stores.insert(was, s); }
    }
    /// Muat keadaan tab ini, tanpa membaca apa pun dari HP.
    fn seat_to(&mut self, id: u64, name: &str) {
        if self.seat != id {
            let mut v = self.views.remove(&id).unwrap_or(View { top: true, stale: true, ..Default::default() });
            self.view_swap(&mut v);
            let was = std::mem::replace(&mut self.seat, id);
            if was != 0 { self.views.insert(was, v); }
        }
        self.store_to(name);
        if self.seen != self.ver { self.stale = true; }
    }
    /// Isi folder di HP ini berubah: semua tab yang membukanya dibaca ulang saat tampil.
    fn reload(&mut self, name: &str) {
        for v in self.views.values_mut() { if v.at.first().is_some_and(|x| x.name == name) { v.dirty = true; } }
        if self.on(name) { self.load(); }
    }
    /// Nama folder yang sedang dibuka tab ini, untuk judul tabnya.
    pub fn place(&self, id: u64) -> Option<&str> {
        let (folder, at) = if self.seat == id { (self.folder, &self.at) } else { let v = self.views.get(&id)?; (v.folder, &v.at) };
        at.last().filter(|_| folder && at.len() > 2).map(|x| x.name.as_str())
    }
    pub fn src(&self) -> Src { Src { phone: self.which.clone(), at: self.spot() } }
    /// Isi folder yang diminta sudah datang.
    fn listed(&mut self, r: Result<Vec<Thing>, String>) {
        // Penyimpanannya cuma satu: langsung masuk.
        if let (1, Ok([one])) = (self.at.len(), r.as_deref()) { if one.dir { let one = one.clone(); self.at.push(one); return self.load(); } }
        (self.items, self.stale) = (Some(r), true);
        // Sedang menyaring dan isinya cuma satu folder: langsung masuk, tidak perlu diklik satu-satu.
        if self.skip && self.scan.is_none() {
            self.arrange();
            let one = match (&self.items, &self.shown[..]) { (Some(Ok(v)), [i]) if v[*i].dir => Some(v[*i].clone()), _ => None };
            if let Some(x) = one { self.at.push(x); return self.load(); }
        }
        self.skip = false;
    }
    fn source(&self) -> &[Thing] { if self.folder { match &self.items { Some(Ok(v)) => v, _ => &[] } } else { &self.book.all } }
    fn back(&mut self) {
        while self.hops.last().is_some_and(|h| *h >= self.at.len()) { self.hops.pop(); }
        let k = self.hops.pop().unwrap_or(self.at.len() - 1).max(2);
        self.skip = false;
        self.at.truncate(k);
        self.load();
    }
    /// Tempat folder yang sedang dibuka, seperti dicatat di Book.
    fn spot(&self) -> String { self.at.iter().skip(1).map(|x| x.name.to_lowercase()).collect::<Vec<_>>().join("/") }
    /// Jumlah file dan ukuran pilihan ini, termasuk isi foldernya. Kalau sedang menyaring, hanya jenis itu.
    fn weigh(&self, v: &[Thing]) -> (usize, u64) {
        let at = self.spot();
        v.iter().fold((0, 0), |a, x| { let b = if x.dir { self.book.sums(&joined(&at, &x.name)).map_or((0, 0), |s| total(s, self.kind)) } else { (1, x.size) }; (a.0 + b.0, a.1 + b.1) })
    }
    /// Jumlah yang dipilih, foldernya, file di dalamnya, dan ukurannya.
    fn gist(&self) -> (usize, usize, usize, u64) {
        let (v, at) = (self.source(), self.spot());
        self.shown.iter().map(|&i| &v[i]).filter(|x| self.sel.contains(&x.key)).fold((0, 0, 0, 0), |a, x| {
            let b = if x.dir { self.book.sums(&joined(&at, &x.name)).map_or((0, 0), |s| total(s, self.kind)) } else { (1, x.size) };
            (a.0 + 1, a.1 + x.dir as usize, a.2 + b.0, a.3 + b.1)
        })
    }
    /// Sedang menyaring: yang dikerjakan hanya jenis itu, bukan seluruh foldernya. None kalau isi HP belum selesai dibaca.
    fn spread(&self, v: Vec<Thing>) -> Option<Vec<Thing>> {
        let Some(k) = self.kind.filter(|_| self.folder && v.iter().any(|x| x.dir)) else { return Some(v) };
        if self.scan.is_some() || self.old { return None; }
        let at = self.spot();
        Some(v.into_iter().flat_map(|x| if x.dir { self.book.under(&joined(&at, &x.name), k) } else { vec![x] }).collect())
    }
    pub fn on(&self, name: &str) -> bool { self.at.first().is_some_and(|x| x.name == name) }
    pub fn room(&self, name: &str) -> Option<(u64, u64)> { self.space.get(name).copied() }
    pub fn working(&self) -> bool { self.going.is_some() }
    pub fn choosing(&self) -> bool { !self.sel.is_empty() }
    pub fn halt(&self) { self.stop.store(true, Ordering::Relaxed); }
    pub fn busy_window(&self) -> bool { self.erase.is_some() || self.name.is_some() || self.look.is_some() }
    pub fn watching(&self) -> bool { self.look.is_some() }
    fn picked(&self) -> Vec<Thing> {
        let v = self.source();
        self.shown.iter().map(|&i| &v[i]).filter(|x| self.sel.contains(&x.key)).cloned().collect()
    }
    /// Pekerjaan yang mengubah HP atau laptop, satu per satu.
    fn begin(&mut self, n: usize, first: String, verb: &'static str, job: Job) -> Arc<AtomicBool> {
        self.job = job;
        self.stop = Default::default();
        self.going = Some((0, n, first, verb));
        self.sel.clear();
        self.stop.clone()
    }
    fn arrange(&mut self) {
        if !std::mem::take(&mut self.stale) { return; }
        self.seen = self.ver;
        let (v, at) = (self.source(), self.spot());
        let mut m = Sums::default();
        let kinds: Vec<&'static str> = v.iter().map(|x| if x.dir { "" } else { kind(&x.name) }).collect();
        for (x, k) in v.iter().zip(&kinds) { if !x.dir { let t = &mut m[slot(k)]; t.0 += 1; t.1 += x.size; } }
        // Di mode folder, hitungannya termasuk isi folder di dalamnya.
        if self.folder { if let Some(s) = self.book.sums(&at) { for (a, b) in m.iter_mut().zip(s) { if b.0 > a.0 { *a = *b; } } } }
        let pick = self.kind.filter(|k| self.folder || m[slot(k)].0 > 0);
        let inside: Vec<(usize, u64)> = v.iter().map(|x| if x.dir { self.book.sums(&joined(&at, &x.name)).map_or((0, 0), |s| total(s, pick)) } else { (1, x.size) }).collect();
        let mut shown: Vec<usize> = (0..v.len()).filter(|&i| match pick { Some(k) => if v[i].dir { inside[i].0 > 0 } else { kinds[i] == k }, None => self.folder || seen(kinds[i]) }).collect();
        let o = self.order;
        shown.sort_by(|&i, &j| {
            let (a, b) = (&v[i], &v[j]);
            let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
            b.dir.cmp(&a.dir).then_with(|| match o { 2 => inside[j].1.cmp(&inside[i].1), _ if a.dir => name(), 0 => b.mtime.cmp(&a.mtime), 1 => a.mtime.cmp(&b.mtime), _ => name() }.then_with(name))
        });
        self.tally = KINDS.iter().zip(&m).filter(|(k, t)| t.0 > 0 || pick == Some(**k)).map(|(k, t)| (*k, t.0, t.1)).collect();
        (self.kind, self.shown) = (pick, shown);
    }
}

fn dirs_of(v: &[Thing], at: &str) -> Vec<(Key, String)> { v.iter().filter(|x| x.dir).map(|x| (x.key.clone(), joined(at, &x.name))).collect() }
fn joined(at: &str, name: &str) -> String { let n = name.to_lowercase(); if at.is_empty() { n } else { format!("{at}/{n}") } }
fn total(s: &Sums, k: Option<&str>) -> (usize, u64) { match k { Some(k) => s[slot(k)], None => s.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)) } }

impl App {
    /// Dari menu kiri: buka tab HP ini.
    pub fn phone_open(&mut self, x: Thing) { self.tab_phone(&x.name); }

    /// Tab HP yang sekarang dipakai: muat keadaannya. Isinya hanya dibaca kalau belum pernah.
    pub fn phone_sit(&mut self) {
        let id = self.tab_id();
        let Some(name) = self.cfg.tabs.get(self.cfg.tab_on).and_then(|t| t.phone.clone()) else { return };
        let ctx = self.more.ctx.clone();
        let p = &mut self.more.phone;
        p.seat_to(id, &name);
        if p.on(&name) { if p.dirty { p.load(); } return; }
        let Some(x) = p.list.iter().find(|x| x.name == name).cloned() else { p.at.clear(); return };
        p.hops.clear();
        p.sel.clear();
        (p.at, p.folder, p.kind) = (vec![x.clone()], false, None);
        p.ready(&ctx, x);
        p.load();
    }

    /// Tab HP ditutup atau dipakai untuk yang lain. Catatan isi HP-nya tetap disimpan.
    pub fn phone_leave(&mut self, id: u64) {
        let p = &mut self.more.phone;
        if p.seat != id { p.views.remove(&id); return; }
        p.view_swap(&mut View::default());
        p.seat = 0;
        (p.erase, p.name) = (None, None);
        self.phone_close_look();
    }

    /// HP dicabut.
    fn phone_gone(&mut self, name: &str) {
        let p = &mut self.more.phone;
        p.views.retain(|_, v| !v.at.first().is_some_and(|x| x.name == name));
        p.stores.remove(name);
        let on = p.on(name);
        if p.which == name { p.store_to(""); p.stores.remove(name); }
        if on { let id = self.more.phone.seat; self.phone_leave(id); }
    }

    fn phone_close_look(&mut self) {
        let Some(l) = self.more.phone.look.take() else { return };
        self.more.player = None;
        // File sementaranya dibuang setelah pemutar benar-benar melepasnya.
        if let Some((path, tray)) = l.got { std::thread::spawn(move || { player::wait_free(&path); drop(tray); }); }
    }

    /// Terima hasil bacaan isi HP yang sedang dimuat.
    fn phone_drain(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut note = None;
        let p = &mut self.more.phone;
        if let Some(s) = &p.scan {
            let done;
            let was = p.book.all.len();
            loop { match s.rx.try_recv() { Ok((at, v, n)) => { let b = p.next.as_mut().unwrap_or(&mut p.book); if let Some(n) = n { b.count(at.clone(), n); } b.add(at, v) } Err(e) => { done = e == std::sync::mpsc::TryRecvError::Disconnected; break; } } }
            if done {
                let (whole, spent) = p.scan.take().map_or((false, 0.0), |s| (s.whole.load(Ordering::Acquire), s.born.elapsed().as_secs_f32()));
                let all = p.part.is_none();
                // HP tercabut di tengah jalan: catatan lama lebih baik daripada yang separuh.
                match (p.next.take(), p.part.take()) { (Some(b), Some(at)) if whole => p.book.swap(&at, b), (Some(b), None) if whole => (p.book, p.old) = (b, false), _ => {} }
                if whole && !p.old { if let Some(x) = &p.root {
                    p.book.save(&x.key);
                    if all { note = Some(format!("HP  {}: {} file dibaca dalam {spent:.1} detik ({})", x.name, num(p.book.all.len()), platform::phone_way(&x.key))); }
                } }
            }
            // Selagi dibaca, susunannya disegarkan sesekali saja dan tidak saat kamu sedang menggulir atau memilih.
            let calm = p.top && p.sel.is_empty() && p.look.is_none();
            if done || (p.book.all.len() > was && ((p.shown.is_empty() && !p.folder) || (calm && now - p.fresh > 1.0))) { p.fresh = now; p.touch(); }
            else if p.book.all.len() > was { ctx.request_repaint_after(std::time::Duration::from_millis(1500)); }
        }
        if let Some(t) = note { self.log_line(t); }
    }

    pub fn phone_poll(&mut self, ctx: &egui::Context) {
        if self.more.viewer.is_none() { self.more.phone.guest = None; }
        let now = ctx.input(|i| i.time);
        self.phone_drain(ctx);
        let p = &mut self.more.phone;
        if p.again && p.scan.is_none() && p.at.len() > 1 && matches!(&p.items, Some(Ok(v)) if !v.is_empty()) { p.again = false; if p.book.all.is_empty() { p.gather(ctx); } }
        while let Ok(t) = self.more.phone.link.rx.try_recv() {
            let p = &mut self.more.phone;
            match t {
                Tell::Phones(v) => {
                    let new = v.iter().find(|x| !p.list.iter().any(|y| y.name == x.name)).map(|x| x.name.clone());
                    let gone: Vec<String> = p.list.iter().filter(|x| !v.iter().any(|y| y.name == x.name)).map(|x| x.name.clone()).collect();
                    p.list = v;
                    for n in gone {
                        self.more.phone.clip = (vec![], false);
                        self.phone_gone(&n);
                        self.tab_unplug(&n);
                        self.more.toast = Toast::new(format!("{n} sudah dicabut"), vec![]);
                    }
                    // Langsung dibaca di belakang layar, tidak menunggu tabnya dibuka.
                    let p = &mut self.more.phone;
                    for x in p.list.clone() {
                        let was = p.which.clone();
                        p.store_to(&x.name);
                        p.ready(ctx, x);
                        if !was.is_empty() && p.seat != 0 { p.store_to(&was); }
                    }
                    if let (Some(n), false) = (new, now < 8.0) { self.more.toast = Toast::new(format!("{n} tersambung, buka dari menu kiri"), vec![]); }
                }
                Tell::Space(n, a, b) => { p.space.insert(n, (a, b)); }
                Tell::Drives => { self.more.side.drives(ctx); self.read_disks(); }
                Tell::List(n, r) => {
                    if n == p.ask { p.listed(r); continue; }
                    // Milik tab HP lain: dimuat sebentar, lalu dikembalikan.
                    let Some((id, name)) = p.views.iter().find(|v| v.1.ask == n).and_then(|(id, v)| Some((*id, v.at.first()?.name.clone()))) else { continue };
                    let (was, which) = (p.seat, p.which.clone());
                    p.seat_to(id, &name);
                    p.listed(r);
                    if was == 0 { let mut v = View::default(); p.view_swap(&mut v); p.views.insert(id, v); p.seat = 0; p.store_to(&which); } else { p.seat_to(was, &which); }
                },
                Tell::Going(a, b, n) => if let Some(g) = &mut p.going { (g.0, g.1) = (a, b); g.2 = std::path::Path::new(&n).file_name().map_or(n.clone(), |x| x.to_string_lossy().into_owned()); },
                Tell::Done(verb, ok, bad, to) => {
                    p.going = None;
                    let n = ok.len();
                    let mut t = if n == 0 { "Belum berhasil".into() } else { match &to { Some(d) => format!("{} item {verb} ke {}", num(n), transfer::short(d)), None => format!("{} item {verb}", num(n)) } };
                    if let Some((n, e)) = bad.first() { t += &if bad.len() > 1 { format!(". {} gagal, misalnya {n}: {e}", num(bad.len())) } else { format!(". {n}: {e}") }; }
                    self.log_lines(std::iter::once(format!("HP  {t}")).chain(bad.iter().map(|(n, e)| format!("HP  {n}: {e}"))).collect());
                    let p = &mut self.more.phone;
                    p.sel.clear();
                    if n > 0 && verb != "disalin" {
                        let job = std::mem::take(&mut p.job);
                        let which = p.which.clone();
                        p.store_to(&job.src.phone);
                        if matches!(verb, "dihapus dari HP" | "dipindahkan" | "dipindahkan di HP") {
                            let gone: HashSet<Key> = ok.into_iter().collect();
                            let dirs: Vec<String> = job.dirs.into_iter().filter(|d| gone.contains(&d.0)).map(|d| d.1).collect();
                            p.book.forget(&gone, &dirs);
                            if let Some(b) = &mut p.next { b.forget(&gone, &dirs); }
                        }
                        if matches!(verb, "diganti namanya" | "dibuat") { p.kind = None; }
                        p.touch();
                        let name = p.which.clone();
                        p.store_to(&which);
                        p.reload(&name);
                        // Ada isi baru: folder itu saja yang dibaca lagi.
                        if let Some((phone, to)) = job.to.map(|(k, at)| at.split_once('\n').map_or((name.clone(), (k.clone(), at.clone())), |(a, b)| (a.to_string(), (k.clone(), b.to_string())))) {
                            p.store_to(&phone);
                            p.gather_part(ctx, to);
                            p.store_to(&which);
                            if phone != name { p.reload(&phone); }
                        }
                    }
                    self.read_disks();
                    let here = self.here();
                    self.more.toast = Toast::new(t, vec![]).map(|t| t.with(to.filter(|d| n > 0 && here.as_ref() != Some(d))));
                }
            }
        }
    }

    /// Salin ke laptop, atau pindahkan kalau `away`.
    pub fn phone_take(&mut self, v: Vec<Thing>, to: PathBuf, away: bool, src: Src) {
        if v.is_empty() { return; }
        if self.more.phone.going.is_some() { self.more.toast = Toast::new("Tunggu pekerjaan HP yang sedang berjalan selesai dulu".into(), vec![]); return; }
        let need = self.more.phone.weigh(&v).1;
        if let Some((free, _)) = platform::space(&to) { if need + (200 << 20) > free { self.more.toast = Toast::new(format!("Ruang di laptop tidak cukup. Butuh {}, sisa {}", human(need), human(free)), vec![]); return; } }
        let p = &mut self.more.phone;
        let job = Job { dirs: dirs_of(&v, &src.at), src, to: None };
        let stop = p.begin(v.len(), v[0].name.clone(), if away { "Memindahkan" } else { "Menyalin" }, job);
        let _ = p.link.tx.send(Ask::Take(v, to, away, stop));
    }

    /// Tempel file laptop ke folder HP yang sedang dibuka.
    fn phone_paste(&mut self) {
        let say = |t: &str| Toast::new(t.into(), vec![]);
        let Some((v, _)) = platform::clip_get() else {
            // Yang disalin di tab HP.
            let (v, cut) = self.more.phone.clip.clone();
            if v.is_empty() { self.more.toast = say("Belum ada file yang disalin"); return; }
            if cut { self.more.phone.clip = (vec![], false); }
            let src = self.more.phone.clip_from.clone();
            return self.phone_relay(v, None, cut, src);
        };
        self.phone_put(v, None);
    }

    /// Dari folder HP ke folder HP lain: ke `to`, atau ke folder yang sedang dibuka.
    pub fn phone_relay(&mut self, v: Vec<Thing>, to: Option<Thing>, away: bool, src: Src) {
        let say = |t: &str| Toast::new(t.into(), vec![]);
        let p = &mut self.more.phone;
        if v.is_empty() { return; }
        if to.is_none() && (!p.folder || p.at.len() < 2) { self.more.toast = say("Di tab HP pilih Folder, buka folder tujuannya, lalu coba lagi"); return; }
        if p.going.is_some() { self.more.toast = say("Tunggu pekerjaan HP yang sedang berjalan selesai dulu"); return; }
        let (k, at) = match &to { Some(x) => (x.key.clone(), joined(&p.spot(), &x.name)), None => (p.at[p.at.len() - 1].key.clone(), p.spot()) };
        // Dilepas di tempatnya sendiri, atau folder ke dalam dirinya sendiri.
        if v.iter().all(|x| x.home == k) { return; }
        let dirs = dirs_of(&v, &src.at);
        if src.phone == p.which && dirs.iter().any(|d| at == d.1 || at.starts_with(&format!("{}/", d.1))) { self.more.toast = say("Folder tidak bisa ditaruh di dalam dirinya sendiri"); return; }
        let job = Job { src, dirs, to: Some((k.clone(), format!("{}\n{at}", p.which))) };
        let stop = p.begin(v.len(), v[0].name.clone(), if away { "Memindahkan di HP" } else { "Menyalin di HP" }, job);
        let _ = p.link.tx.send(Ask::Relay(v, k, away, stop));
    }

    /// Kirim file laptop ke folder HP ini, atau ke folder yang sedang dibuka.
    pub fn phone_put(&mut self, v: Vec<PathBuf>, to: Option<Key>) {
        let say = |t: &str| Toast::new(t.into(), vec![]);
        let p = &mut self.more.phone;
        if v.is_empty() { return; }
        if to.is_none() && (!p.folder || p.at.len() < 2) { self.more.toast = say("Di tab HP pilih Folder, buka folder tujuannya, lalu coba lagi"); return; }
        if p.going.is_some() { self.more.toast = say("Tunggu pekerjaan HP yang sedang berjalan selesai dulu"); return; }
        let k = to.unwrap_or_else(|| p.at[p.at.len() - 1].key.clone());
        let stop = p.begin(v.len(), v[0].file_name().unwrap_or_default().to_string_lossy().into_owned(), "Mengirim ke HP", Job { src: p.src(), dirs: vec![], to: Some((p.at[p.at.len() - 1].key.clone(), p.spot())) });
        let _ = p.link.tx.send(Ask::Put(v, k, stop));
    }

    /// Buka satu file: foto dilihat, video dan lagu diputar, dokumen dibaca.
    fn phone_look(&mut self, ctx: &egui::Context, x: Thing) {
        self.phone_close_look();
        let k = kind(&x.name);
        let low = x.name.to_lowercase();
        let photo = matches!(k, "Foto" | "Screenshot");
        if !photo && !player::plays(ext_of(&low)) && (crate::archive::is(&low) || !viewer::reads(&low)) {
            self.more.toast = Toast::new("Salin dulu ke laptop untuk membukanya".into(), vec![]);
            return;
        }
        let (job, err) = match Fetch::start(ctx, x.clone(), photo) { Ok(j) => (Some(j), None), Err(e) => (None, Some(e)) };
        self.more.phone.look = Some(Look { x, kind: k, job, got: None, pic: None, err, since: std::time::Instant::now() });
    }

    /// Barang seretan dilepas di tab HP: di folder `to`, atau di folder yang sedang dibuka.
    pub fn phone_drop(&mut self, ctx: &egui::Context, to: Option<Thing>) {
        use egui::DragAndDrop as D;
        if let Some(c) = D::payload::<transfer::Carry>(ctx) { D::clear_payload(ctx); self.phone_relay(c.0.clone(), to, false, c.2.clone()); }
        else if let Some(h) = D::take_payload::<transfer::Haul>(ctx) { self.phone_put(h.0.clone(), to.map(|x| x.key)); }
    }

    fn phone_keys(&mut self, ctx: &egui::Context) {
        if self.more.quiet || self.more.busy_window() || self.report.is_some() || ctx.wants_keyboard_input() || ctx.is_context_menu_open() { return; }
        use egui::{Event, Key as K, Modifiers};
        let (copy, cut, up, all, del, esc) = ctx.input_mut(|i| (
            i.events.iter().any(|e| matches!(e, Event::Copy)), i.events.iter().any(|e| matches!(e, Event::Cut)),
            i.events.iter().any(|e| matches!(e, Event::Paste(_)) || matches!(e, Event::Key { key: K::V, pressed: false, modifiers, .. } if modifiers.command)),
            i.consume_key(Modifiers::COMMAND, K::A), i.consume_key(Modifiers::NONE, K::Delete), i.consume_key(Modifiers::NONE, K::Escape),
        ));
        if self.paste_hit(ctx, up) { self.phone_paste(); }
        let p = &mut self.more.phone;
        if all { let v: HashSet<Key> = { let s = p.source(); p.shown.iter().map(|&i| s[i].key.clone()).collect() }; p.sel = v; }
        if copy || cut { let v = p.picked(); self.phone_clip(v, cut); }
        let p = &mut self.more.phone;
        if del && p.going.is_none() { let v = p.picked(); if !v.is_empty() { if let Some(v) = self.phone_spread(v) { self.more.phone.erase = Some(v); } } }
        let p = &mut self.more.phone;
        if esc { if !p.sel.is_empty() { p.sel.clear(); } else if p.folder && p.at.len() > 2 { p.back(); } }
    }

    /// Folder yang dipilih saat menyaring diganti dengan file sejenis di dalamnya.
    fn phone_spread(&mut self, v: Vec<Thing>) -> Option<Vec<Thing>> {
        let v = self.more.phone.spread(v);
        if v.is_none() { self.more.toast = Toast::new("Isi HP masih dibaca, tunggu sebentar lalu coba lagi".into(), vec![]); }
        v.filter(|v| !v.is_empty())
    }

    fn phone_clip(&mut self, v: Vec<Thing>, cut: bool) {
        let Some(v) = self.phone_spread(v) else { return };
        if v.is_empty() { return; }
        platform::clip_clear();
        self.more.toast = Toast::new(format!("{} item dari HP {}. Buka folder tujuan, lalu Ctrl+V", num(v.len()), if cut { "siap dipindah" } else { "disalin" }), vec![]);
        self.more.phone.clip_from = self.more.phone.src();
        self.more.phone.clip = (v, cut);
    }

    pub fn phone_page(&mut self, ui: &mut Ui) {
        if !self.more.barred { self.tab_bar(ui); }
        if self.tab != Tab::Phone { return; }
        // Panel sempit saat berdampingan: keterangan yang kurang perlu disembunyikan.
        let slim = ui.available_width() < 660.0;
        let ctx = ui.ctx().clone();
        self.phone_drain(&ctx);
        if self.more.phone.at.is_empty() { ui.add_space(90.0); ui.vertical_centered(|ui| ui.heading("HP tidak tersambung")); return; }
        // Nomor urut di "shown" harus selalu cocok dengan daftarnya, kalau tidak file yang salah bisa kepilih.
        self.more.phone.arrange();
        self.phone_keys(&ctx);
        let (mut up, mut into, mut again, mut take, mut erase, mut name, mut look, mut clip) = (None, None, false, None, None, None, None, None);
        let (mut paste, mut drag, mut drop) = (false, None, None);
        let p = &mut self.more.phone;
        p.arrange();
        let free = p.going.is_none();
        ui.horizontal(|ui| {
            ui.set_height(34.0);
            let mut f = p.folder;
            if segmented(ui, &mut f, &[(false, "Galeri"), (true, "Folder")], 78.0) {
                (p.folder, p.kind, p.stale) = (f, None, true);
                p.sel.clear();
                p.arrange();
            }
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                again = ui.add(Button::new(RichText::new(ic::ARROWS_CLOCKWISE).size(16.0).color(accent())).frame(false)).on_hover_text("Baca ulang").clicked();
                if !p.shown.is_empty() {
                    dropdown(ui, ic::ARROWS_DOWN_UP, if slim { "" } else { ORDER[p.order] }, false, |ui| for (k, t) in ORDER.iter().enumerate() { if menu_item(ui, "", t, p.order == k) { (p.order, p.stale) = (k, true); ui.close_menu(); } });
                    if !p.folder || p.at.len() > 1 {
                        let all = p.sel.len() >= p.shown.len();
                        if ui.add(Button::new(if slim { RichText::new(ic::CHECKS).size(17.0) } else { RichText::new(if all { "Batal pilih semua" } else { "Pilih semua" }) }.color(accent())).frame(false)).on_hover_text("Ctrl+A").clicked() { let v: HashSet<Key> = if all { HashSet::new() } else { let s = p.source(); p.shown.iter().map(|&i| s[i].key.clone()).collect() }; p.sel = v; }
                    }
                }
                if p.folder && p.at.len() > 1 && ui.add_enabled(free, Button::new(if slim { RichText::new(ic::FOLDER_PLUS).size(17.0) } else { RichText::new("Folder baru") }.color(accent())).frame(false)).on_hover_text("Folder baru").clicked() { name = Some(None); }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if p.folder {
                        let n = p.at.len();
                        // Jalur yang panjang: bagian depannya disembunyikan.
                        let from = n.saturating_sub(if slim { 1 } else { 3 }).max(1.min(n - 1));
                        if slim && n > 2 && ui.add(Button::new(RichText::new(ic::CARET_LEFT).size(16.0).color(accent())).frame(false)).on_hover_text("Kembali (Esc)").clicked() { up = Some(0); }
                        for (k, x) in p.at.iter().enumerate().skip(from) {
                            if k > from { ui.label(RichText::new(ic::CARET_RIGHT).size(11.0).color(muted())); }
                            let mut t: String = x.name.chars().take(if slim { 14 } else { 20 }).collect();
                            if k == from && k > 1 && !slim { t = format!("... {t}"); }
                            if ui.add(Button::new(if k + 1 == n { bold(t) } else { RichText::new(t).color(accent()) }).frame(false)).clicked() && k + 1 < n { up = Some(k + 1); }
                        }
                    } else {
                        let s = p.source();
                        let size: u64 = p.shown.iter().map(|&i| s[i].size).sum();
                        let t = format!("{} file, {}", num(p.shown.len()), human(size));
                        ui.add(egui::Label::new(RichText::new(t).size(13.0).color(muted())).truncate());
                    }
                });
            });
        });
        if !p.tally.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let all: usize = p.tally.iter().filter(|x| p.folder || seen(x.0)).map(|x| x.1).sum();
                for (k, n, size) in std::iter::once((None, all, 0)).chain(p.tally.clone().into_iter().map(|x| (Some(x.0), x.1, x.2))) {
                    let on = p.kind == k;
                    let r = ui.add(Button::new(RichText::new(format!("{} {}", k.unwrap_or("Semua"), num(n))).size(13.0).color(if on { Color32::WHITE } else { ink() })).fill(if on { solid() } else { fill() }).min_size(egui::vec2(0.0, 28.0)));
                    let r = if size > 0 { r.on_hover_text(human(size)) } else { r };
                    if r.clicked() { (p.kind, p.stale) = (k, true); p.sel.clear(); }
                }
            });
        }
        // Kemajuan membaca HP. Pengecekan ulang yang memakai catatan lama cukup diam-diam, kecuali kalau lama.
        if let Some(s) = p.scan.as_ref().filter(|s| p.part.is_none() && (p.next.is_none() || s.born.elapsed().as_secs() >= 3)) {
            let w = s.way.lock().unwrap().clone();
            let part = w.share(if p.next.is_some() { p.book.all.len() } else { 0 });
            let still = w.moved.elapsed().as_secs();
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(if slim { 90.0 } else { 160.0 }, 6.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 3.0, fill());
                ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * part.max(0.02)), 3.0, accent());
                ui.label(bold(format!("{}%", (part * 100.0) as u32)).size(13.0));
                let t = format!("{}, {} file. Sekarang di {}{}", if p.next.is_some() { "Mengecek yang baru" } else { "Membaca HP" }, num(w.files), w.now, if still >= 4 { format!(", menunggu jawaban HP {still} detik") } else { String::new() });
                ui.add(egui::Label::new(RichText::new(t).size(13.0).color(muted())).truncate());
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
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
        // Baru saja berganti saringan: susun dulu supaya daftar lama tidak ikut tergambar.
        p.arrange();
        let picking = !p.sel.is_empty();
        let bar = if picking { 50.0 } else { 0.0 };
        let area = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), ui.available_height() - bar));
        if p.folder && p.at.len() > 1 {
            ui.interact(area, ui.id().with("hp-kosong"), egui::Sense::click()).context_menu(|ui| {
                if ui.add_enabled(free, Button::new("Folder baru")).clicked() { name = Some(None); ui.close_menu(); }
                if ui.add_enabled(free, Button::new("Tempel dari laptop").shortcut_text("Ctrl+V")).clicked() { paste = true; ui.close_menu(); }
            });
        }
        let say = |ui: &mut Ui, a: &str, b: &str| { ui.add_space(80.0); ui.vertical_centered(|ui| { ui.heading(a); ui.add(egui::Label::new(RichText::new(b).color(muted())).wrap()); }); };
        const LOCKED: (&str, &str) = ("HP-nya belum mengizinkan", "Buka kunci HP, geser notifikasi USB, lalu pilih Transfer file. Setelah itu klik tombol baca ulang di kanan atas.");
        let root = p.folder && p.at.len() == 1;
        let shut = matches!(&p.items, Some(Ok(v)) if v.is_empty()) && p.at.len() == 1;
        if p.shown.is_empty() {
            if p.folder { match &p.items {
                None => say(ui, "Membaca isi HP...", "HP lebih lambat dibaca daripada laptop, folder besar bisa agak lama."),
                Some(Err(e)) => say(ui, "Isi HP tidak bisa dibaca", e),
                _ if shut => say(ui, LOCKED.0, LOCKED.1),
                _ if p.kind.is_some() => {
                    let k = p.kind.unwrap_or("").to_lowercase();
                    if p.scan.is_some() { say(ui, &format!("Mencari folder yang ada {k}-nya..."), "Muncul sedikit demi sedikit selagi HP dibaca.") } else { say(ui, &format!("Tidak ada {k} di sini"), "Pilih Semua di atas untuk melihat isi lainnya.") }
                }
                _ => say(ui, "Folder ini kosong", "Salin file di tab laptop, lalu Ctrl+V di sini untuk mengirimnya ke HP."),
            } }
            else if shut { say(ui, LOCKED.0, LOCKED.1) }
            else if p.scan.is_some() { say(ui, "Mengumpulkan foto dan video...", "Isinya muncul sedikit demi sedikit.") }
            else { say(ui, "Belum ada foto atau video", "Kalau seharusnya ada, buka kunci HP lalu klik tombol baca ulang di kanan atas.") }
        } else {
            let grid = !p.folder && p.kind.is_none_or(seen);
            let (cols, w) = if grid { let c = ((area.width() - 4.0) / if slim { 120.0 } else { 156.0 }).floor().max(2.0); (c as usize, (area.width() - 12.0 - 6.0 * (c - 1.0)) / c) } else { (1, area.width() - 10.0) };
            let (h, gap) = if grid { (w, 6.0) } else { (52.0, 0.0) };
            let (mut tg, mut end) = (None, 0.0);
            let spot = p.spot();
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                let out = egui::ScrollArea::vertical().id_salt(("hp", p.folder, p.kind, if p.folder { p.ask } else { 0 })).max_height(area.height()).auto_shrink(false).drag_to_scroll(false).show_rows(ui, h, p.shown.len().div_ceil(cols), |ui, rows| for row in rows {
                    ui.horizontal(|ui| for at in (row * cols..p.shown.len()).take(cols) {
                        let i = p.shown[at];
                        let x = if p.folder { match &p.items { Some(Ok(v)) => &v[i], _ => return } } else { &p.book.all[i] };
                        let on = p.sel.contains(&x.key);
                        let k = if x.dir { "" } else { kind(&x.name) };
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), if root { egui::Sense::click() } else { egui::Sense::click_and_drag() });
                        if resp.drag_started_by(egui::PointerButton::Primary) { drag = Some(if p.sel.contains(&x.key) { p.picked() } else { vec![x.clone()] }); }
                        if x.dir && !root && !egui::DragAndDrop::payload::<transfer::Carry>(ui.ctx()).is_some_and(|c| c.0.iter().any(|y| y.key == x.key)) && transfer::landing(ui, r) { drop = Some(x.clone()); }
                        let low = x.name.to_lowercase();
                        let pic = if seen(k) { p.pics.get(x) } else { None };
                        let hot = ui.rect_contains_pointer(r);
                        let mut tick = None;
                        if grid {
                            ui.painter().rect_filled(r, 10.0, card_bg());
                            match &pic {
                                Some(t) => {
                                    // Dipotong jadi persegi, seperti galeri di HP.
                                    let s = t.size_vec2();
                                    let m = s.x.min(s.y) / 2.0;
                                    let uv = egui::Rect::from_min_max(egui::pos2(0.5 - m / s.x, 0.5 - m / s.y), egui::pos2(0.5 + m / s.x, 0.5 + m / s.y));
                                    egui::Image::new(t).uv(uv).corner_radius(10).paint_at(ui, r);
                                }
                                None => seni::sheet(ui, egui::Rect::from_center_size(r.center(), egui::vec2(60.0, 60.0)), ext_of(&low), k, dye(k)),
                            }
                            let shift = if on || picking || hot { 36.0 } else { 10.0 };
                            if pic.is_none() { more::put(ui, ui.painter(), &*x.name, 12.5, muted(), egui::pos2(r.left() + shift, r.top() + 11.0), r.width() - 10.0 - shift); }
                            if k == "Video" {
                                ui.painter().circle_filled(r.center(), 19.0, Color32::from_black_alpha(120));
                                ui.painter().text(r.center() + egui::vec2(1.0, 0.0), egui::Align2::CENTER_CENTER, fi::PLAY, full(17.0), Color32::WHITE);
                            }
                            if (k == "Video" || p.order == 2) && x.size > 0 {
                                let g = ui.painter().layout_no_wrap(human(x.size), egui::FontId::proportional(12.0), Color32::WHITE);
                                let b = egui::Rect::from_min_size(r.right_bottom() - g.size() - egui::vec2(18.0, 12.0), g.size() + egui::vec2(12.0, 6.0));
                                ui.painter().rect_filled(b, 7.0, Color32::from_black_alpha(150));
                                ui.painter().galley(b.min + egui::vec2(6.0, 3.0), g, Color32::WHITE);
                            }
                            if on { ui.painter().rect_stroke(r, 10.0, egui::Stroke::new(3.0_f32, accent()), egui::StrokeKind::Inside); }
                            if on || picking || hot { paint_tick(ui, r.min + egui::vec2(19.0, 19.0), on); }
                        } else {
                            let back = r.shrink2(egui::vec2(0.0, 1.0));
                            if on { ui.painter().rect_filled(back, 10.0, pick()); } else if hot { ui.painter().rect_filled(back, 10.0, card_bg()); }
                            let c = egui::pos2(r.left() + 20.0, r.center().y);
                            if !root { tick = Some(ui.interact(egui::Rect::from_center_size(c, egui::vec2(38.0, 48.0)), ui.id().with(("hp", i)), egui::Sense::click())); paint_tick(ui, c, on); }
                            let b = egui::Rect::from_center_size(egui::pos2(r.left() + 62.0, r.center().y), egui::vec2(40.0, 40.0));
                            if root { seni::tile(ui, b.shrink(3.0), fi::HARD_DRIVE, Color32::from_rgb(142, 142, 147)); }
                            else if x.dir { seni::folder(ui, b, side::AMBER); }
                            else if let Some(t) = &pic { let s = t.size_vec2(); egui::Image::new(t).corner_radius(5).paint_at(ui, egui::Rect::from_center_size(b.center(), s * (b.width() / s.x).min(b.height() / s.y))); }
                            else { seni::sheet(ui, b, ext_of(&low), k, dye(k)); }
                            more::put(ui, ui.painter(), &*x.name, 14.5, ink(), egui::pos2(r.left() + 94.0, r.center().y - 9.0), r.width() - if slim { 190.0 } else { 340.0 });
                            // Isi folder ini, atau hanya jenis yang sedang dipilih.
                            if let Some((n, size)) = p.book.sums(&joined(&spot, &x.name)).filter(|_| x.dir).map(|s| total(s, p.kind)).filter(|t| t.0 > 0) {
                                if !slim { ui.painter().text(egui::pos2(r.right() - 130.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{} {}", num(n), p.kind.filter(|k| *k != "Lainnya").unwrap_or("file").to_lowercase()), egui::FontId::proportional(13.0), muted()); }
                                ui.painter().text(egui::pos2(r.right() - 34.0, r.center().y), egui::Align2::RIGHT_CENTER, human(size), egui::FontId::proportional(14.0), ink());
                            }
                            if x.size > 0 { ui.painter().text(egui::pos2(r.right() - if slim { 10.0 } else { 130.0 }, r.center().y), egui::Align2::RIGHT_CENTER, human(x.size), egui::FontId::proportional(14.0), ink()); }
                            ui.painter().text(egui::pos2(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, if x.dir { ic::CARET_RIGHT.to_string() } else if slim { String::new() } else { date(x.mtime) }, egui::FontId::proportional(13.0), muted());
                        }
                        if tick.is_some_and(|t| t.clicked()) { tg = Some(x.key.clone()); }
                        else if resp.double_clicked() && !x.dir { tg = Some(x.key.clone()); look = Some(x.clone()); }
                        else if resp.clicked() { if x.dir { into = Some(x.clone()); } else { tg = Some(x.key.clone()); } }
                        if !root { resp.context_menu(|ui| {
                            let these = || if on { p.picked() } else { vec![x.clone()] };
                            if !x.dir && ui.button(if matches!(k, "Video" | "Audio") { "Putar" } else { "Buka" }).clicked() { look = Some(x.clone()); ui.close_menu(); }
                            if ui.add(Button::new("Salin").shortcut_text("Ctrl+C")).clicked() { clip = Some((these(), false)); ui.close_menu(); }
                            if ui.add(Button::new("Potong").shortcut_text("Ctrl+X")).clicked() { clip = Some((these(), true)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Salin ke laptop...")).clicked() { take = Some((these(), false)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Pindahkan ke laptop...")).clicked() { take = Some((these(), true)); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new("Ganti nama")).clicked() { name = Some(Some(x.clone())); ui.close_menu(); }
                            if ui.add_enabled(free, Button::new(RichText::new("Hapus dari HP...").color(danger()))).clicked() { erase = Some(these()); ui.close_menu(); }
                        }); }
                        if grid { resp.on_hover_text(format!("{}\n{}, {}", x.name, human(x.size), date(x.mtime))); }
                    });
                });
                end = out.state.offset.y;
                // Beberapa baris di bawah layar disiapkan duluan, supaya menggulir tidak menunggu.
                if grid {
                    let from = ((end + area.height()) / (h + gap)) as usize * cols;
                    for &i in p.shown.iter().skip(from + cols).take(cols * 3) { if let Some(x) = p.book.all.get(i) { if seen(kind(&x.name)) { p.pics.get(x); } } }
                }
            });
            p.top = end < 10.0;
            p.pics.end(&ctx, !free);
            if let Some(k) = tg { if !p.sel.remove(&k) { p.sel.insert(k); } }
        }
        let p = &mut self.more.phone;
        if picking && !p.sel.is_empty() {
            let (count, dirs, n, size) = p.gist();
            let what = if dirs == 0 { format!("{} dipilih", num(count)) } else if let Some(k) = p.kind { format!("{} {} dipilih", num(n), k.to_lowercase()) } else { format!("{} dipilih{}", num(count), if n > 0 { format!(", {} file", num(n)) } else { String::new() }) };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(free, primary(if slim { "Hapus..." } else { "Hapus dari HP..." }, danger())).clicked() { erase = Some(p.picked()); }
                if ui.add_enabled(free, primary(if slim { "Pindahkan" } else { "Pindahkan ke laptop" }, solid())).on_hover_text("Disalin dan dicocokkan dulu, baru dihapus dari HP").clicked() { take = Some((p.picked(), true)); }
                if ui.add_enabled(free, Button::new(if slim { "Salin" } else { "Salin ke laptop" })).clicked() { take = Some((p.picked(), false)); }
                if ui.button(if slim { ic::X } else { "Batal pilih" }).on_hover_text("Batal pilih (Esc)").clicked() { p.sel.clear(); }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(bold(format!("{what}{}", if size > 0 { format!(", {}", human(size)) } else { String::new() }))).truncate()); });
            });
        }
        if let Some(v) = erase { if let Some(v) = self.phone_spread(v) { self.more.phone.erase = Some(v); } }
        let p = &mut self.more.phone;
        if let Some(n) = name { let t = n.as_ref().map_or("Folder baru".into(), |x| x.name.clone()); p.name = Some((n, t, None)); }
        if up == Some(0) { p.back(); }
        else if let Some(k) = up { p.skip = false; p.at.truncate(k); p.load(); }
        else if let Some(x) = into { p.skip = p.kind.is_some(); p.hops.push(p.at.len()); p.at.push(x); p.load(); }
        else if again { p.load(); p.gather_all(&ctx, true); }
        if let Some((v, away)) = take.and_then(|(v, a)| Some((self.phone_spread(v)?, a))) { self.more.phone.from = self.more.phone.src(); self.more.phone.bag = (v, away); self.ask_folder(&ctx, 6, if away { "Pindahkan dari HP ke folder" } else { "Salin dari HP ke folder" }); }
        if let Some((v, cut)) = clip { self.phone_clip(v, cut); }
        if let Some(x) = look { self.phone_look(&ctx, x); }
        if paste { self.phone_paste(); }
        // Diseret ke tab laptop yang berdampingan, atau ke folder di menu kiri.
        if let Some(v) = drag.and_then(|v| self.phone_spread(v)) { egui::DragAndDrop::set_payload(&ctx, transfer::Carry(v, self.tab_id(), self.more.phone.src())); }
        if let Some(x) = drop { self.phone_drop(&ctx, Some(x)); }
    }

    /// Foto, video, atau lagu dari HP, dengan panah untuk pindah ke yang berikutnya.
    fn phone_look_modal(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.more.phone.look else { return };
        let mut doc = None;
        if let Some(r) = l.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            l.job = None;
            match r {
                Ok(g) => {
                    l.pic = g.pic.map(|i| ctx.load_texture("hp-lihat", i, egui::TextureOptions::LINEAR));
                    let low = l.x.name.to_lowercase();
                    let photo = matches!(l.kind, "Foto" | "Screenshot");
                    if photo && l.pic.is_none() { l.err = Some("Fotonya tidak bisa ditampilkan. Salin dulu ke laptop.".into()); }
                    if photo || player::plays(ext_of(&low)) {
                        if !photo { let v = if self.more.mute { 0.0 } else { self.more.volume }; self.more.player = Some(Player::new(ctx, &g.path, v)); }
                        l.got = Some((g.path, g.tray));
                    } else { doc = Some((g.path, g.tray)); }
                }
                Err(e) => l.err = Some(e),
            }
        }
        if let Some((path, tray)) = doc {
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            (self.more.phone.look, self.more.phone.guest) = (None, Some(tray));
            return self.open_viewer(ctx, path, size);
        }
        let more = &mut self.more;
        more.phone.arrange();
        let Some(l) = &more.phone.look else { return };
        let (x, media, waiting, err, since) = (l.x.clone(), matches!(l.kind, "Video" | "Audio"), l.job.is_some(), l.err.clone(), l.since);
        let got = l.job.as_ref().map_or(0, |j| j.arrived());
        let (pos, count) = { let s = more.phone.source(); (more.phone.shown.iter().position(|&i| s[i].key == x.key), more.phone.shown.len()) };
        let still = l.pic.clone().or_else(|| more.phone.pics.get(&x));
        if waiting { ctx.request_repaint_after(std::time::Duration::from_millis(250)); }
        let screen = ctx.screen_rect().size();
        let size = egui::vec2((screen.x * 0.8).min(1100.0), screen.y * 0.7);
        let (mut step, mut close, mut take, mut erase) = (0i32, false, None, false);
        let hide = modal("lihat-hp", ctx, size.x, |ui| {
            ui.add(egui::Label::new(bold(&*x.name).size(17.0)).truncate());
            let (r, stage) = ui.allocate_exact_size(size - egui::vec2(0.0, if media { 84.0 } else { 40.0 }), egui::Sense::click());
            ui.painter().rect_filled(r, 12.0, bg());
            let shown = more.player.as_mut().is_some_and(|p| { p.fit((r.width().max(r.height()) * ui.ctx().pixels_per_point()) as u32); p.paint(ui, r, still.as_ref().map(|t| t.size_vec2())) });
            if !shown { match &still {
                Some(t) => { let z = t.size_vec2(); egui::Image::new(t).corner_radius(8).paint_at(ui, egui::Rect::from_center_size(r.center(), z * ((r.width() - 16.0) / z.x).min((r.height() - 16.0) / z.y).min(3.0))); }
                None => seni::sheet(ui, egui::Rect::from_center_size(r.center(), egui::vec2(104.0, 104.0)), ext_of(&x.name.to_lowercase()), kind(&x.name), dye(kind(&x.name))),
            } }
            if let Some(e) = &err {
                let b = egui::Rect::from_center_size(r.center_bottom() - egui::vec2(0.0, 34.0), egui::vec2((r.width() - 32.0).min(620.0), 44.0));
                ui.painter().rect_filled(b, 12.0, card_bg());
                ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(13.5), ink());
            } else if waiting && since.elapsed().as_millis() > 400 {
                // Satu tanda saja: seberapa banyak yang sudah sampai dari HP.
                let b = egui::Rect::from_center_size(r.center_bottom() - egui::vec2(0.0, 34.0), egui::vec2(300.0, 44.0));
                ui.painter().rect_filled(b, 12.0, card_bg());
                let t = if x.size > 0 { format!("Mengambil dari HP... {} dari {}", human(got), human(x.size)) } else { "Mengambil dari HP...".into() };
                ui.painter().text(b.center() - egui::vec2(0.0, 6.0), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(13.0), ink());
                let l = egui::Rect::from_min_max(egui::pos2(b.left() + 16.0, b.bottom() - 12.0), egui::pos2(b.right() - 16.0, b.bottom() - 8.0));
                ui.painter().rect_filled(l, 2.0, fill());
                ui.painter().rect_filled(l.with_max_x(l.left() + l.width() * (got as f32 / x.size.max(1) as f32).min(1.0)), 2.0, accent());
            }
            if media {
                if more.player.is_some() {
                    let hit = controls(ui, more, r, stage.hovered());
                    if hit || stage.clicked() { let v = if more.mute { 0.0 } else { more.volume }; if let Some(p) = &mut more.player { p.toggle(ui.ctx(), v); } }
                } else { ui.allocate_space(egui::vec2(10.0, 38.0)); }
            }
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.add(primary("Tutup", solid())).clicked();
                if ui.add_enabled(more.phone.going.is_none(), Button::new(RichText::new("Hapus dari HP...").color(danger()))).clicked() { erase = true; }
                if ui.add_enabled(more.phone.going.is_none(), Button::new("Pindahkan ke laptop")).clicked() { take = Some(true); }
                if ui.add_enabled(more.phone.going.is_none(), Button::new("Salin ke laptop")).clicked() { take = Some(false); }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if ui.add_enabled(pos.is_some_and(|p| p > 0), Button::new(ic::CARET_LEFT)).clicked() { step = -1; }
                    if ui.add_enabled(pos.is_some_and(|p| p + 1 < count), Button::new(ic::CARET_RIGHT)).clicked() { step = 1; }
                    ui.add(egui::Label::new(RichText::new(format!("{}, {}{}", human(x.size), date(x.mtime), pos.map_or(String::new(), |p| format!(". {} dari {}", num(p + 1), num(count))))).size(13.0).color(muted())).truncate());
                });
            });
            ui.input_mut(|i| {
                use egui::{Key as K, Modifiers as M};
                if i.consume_key(M::NONE, K::ArrowLeft) { step = -1; }
                if i.consume_key(M::NONE, K::ArrowRight) { step = 1; }
                if i.consume_key(M::NONE, K::Delete) { erase = true; }
            });
            if media && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) { let v = if more.mute { 0.0 } else { more.volume }; if let Some(p) = &mut more.player { p.toggle(ui.ctx(), v); } }
        });
        if step != 0 {
            // Lompati yang tidak bisa dibuka di sini, misalnya folder.
            let s = self.more.phone.source();
            let v: Vec<&Thing> = self.more.phone.shown.iter().map(|&i| &s[i]).collect();
            let next = pos.and_then(|p| if step < 0 { v[..p].iter().rev().find(|x| !x.dir && (seen(kind(&x.name)) || kind(&x.name) == "Audio")).copied() } else { v[p + 1..].iter().find(|x| !x.dir && (seen(kind(&x.name)) || kind(&x.name) == "Audio")).copied() }).cloned();
            if let Some(x) = next { self.phone_look(ctx, x); }
        } else if erase { self.phone_close_look(); if let Some(v) = self.phone_spread(vec![x]) { self.more.phone.erase = Some(v); } }
        else if let Some(away) = take { self.phone_close_look(); if let Some(v) = self.phone_spread(vec![x]) { self.more.phone.from = self.more.phone.src(); self.more.phone.bag = (v, away); self.ask_folder(ctx, 6, if away { "Pindahkan dari HP ke folder" } else { "Salin dari HP ke folder" }); } }
        else if close || hide { self.phone_close_look(); }
    }

    pub fn phone_modals(&mut self, ctx: &egui::Context) {
        let p = &mut self.more.phone;
        if let Some(v) = &p.erase {
            let (mut go, mut no) = (false, false);
            let dirs = v.iter().filter(|x| x.dir).count();
            let (n, size) = p.weigh(v);
            let only = p.kind.filter(|_| p.folder && dirs == 0);
            let hide = modal("hapus-hp", ctx, 440.0, |ui| {
                ui.add(egui::Label::new(bold(if let [x] = &v[..] { format!("Hapus {} dari HP?", transfer::short(std::path::Path::new(&x.name))) } else { format!("Hapus {} item dari HP?", num(v.len())) }).size(20.0)).wrap());
                ui.add(egui::Label::new(bold("Langsung hilang permanen. HP tidak punya Recycle Bin, jadi tidak bisa dikembalikan.").color(danger())).wrap());
                let mut t = if size > 0 { format!("{} akan lega. ", human(size)) } else { String::new() };
                if dirs > 0 { t += &format!("Termasuk {} folder beserta semua isinya{}. ", num(dirs), if n > 0 { format!(", {} file", num(n)) } else { String::new() }); }
                if let Some(k) = only { t += &format!("Hanya {} yang dihapus, file lain di foldernya tetap ada. ", k.to_lowercase()); }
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
                let job = Job { dirs: dirs_of(&v, &p.spot()), src: p.src(), to: None };
                let stop = p.begin(v.len(), v[0].name.clone(), "Menghapus", job);
                let _ = p.link.tx.send(Ask::Drop(v, stop));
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
                let same = matches!(&p.items, Some(Ok(v)) if p.folder && v.iter().any(|y| y.name.to_lowercase() == n.to_lowercase() && x.as_ref().is_none_or(|x| x.key != y.key)));
                if err.is_none() && same { err = Some("Sudah ada yang bernama itu di sini."); }
                if err.is_none() {
                    p.job = Job { src: p.src(), dirs: vec![], to: p.at.last().map(|d| (d.key.clone(), p.spot())) };
                    match (&x, p.at.last()) { (Some(x), _) => { if x.name != n { let _ = p.link.tx.send(Ask::Name(x.clone(), n)); } } (None, Some(d)) => { let _ = p.link.tx.send(Ask::Make(d.key.clone(), n)); } _ => {} }
                    return;
                }
            }
            if !(no || hide) { p.name = Some((x, t, err)); }
        }
        self.phone_look_modal(ctx);
    }
}
