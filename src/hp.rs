//! HP dan kamera yang dicolok lewat USB, plus pemantau flashdisk.
//! HP tidak punya huruf drive, jadi isinya dibaca lewat Windows Shell di satu thread khusus.
//! HP tidak punya Recycle Bin: yang dihapus hilang permanen, jadi yang dipindah ke laptop dicocokkan dulu sebelum dihapus dari HP.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// Penunjuk ke satu benda di HP, hanya berarti bagi Windows.
pub type Key = Arc<Vec<u8>>;

/// `home` = folder tempatnya
#[derive(Clone, Debug)]
pub struct Thing { pub key: Key, pub home: Key, pub name: String, pub dir: bool, pub size: u64, pub mtime: Option<SystemTime> }

pub enum Ask {
    List(u64, Key),
    /// Salin ke laptop; true = hapus dari HP setelah salinannya cocok
    Take(Vec<Thing>, PathBuf, bool, Arc<AtomicBool>),
    /// Hapus permanen
    Drop(Vec<Thing>, Arc<AtomicBool>),
    /// Kirim file laptop ke folder di HP
    Put(Vec<PathBuf>, Key, Arc<AtomicBool>),
    /// Salin atau pindahkan (true) antar folder di HP, lewat laptop
    Relay(Vec<Thing>, Key, bool, Arc<AtomicBool>),
    Name(Thing, String),
    Make(Key, String),
}

pub enum Tell {
    /// Daftar HP yang sedang tercolok
    Phones(Vec<Thing>),
    /// Drive bertambah atau berkurang
    Drives,
    List(u64, Result<Vec<Thing>, String>),
    /// Sudah, semua, nama yang sedang disalin
    Going(usize, usize, String),
    /// Kata kerjanya, yang berhasil, yang gagal beserta alasannya, dan folder tujuannya
    Done(&'static str, Vec<Key>, Vec<(String, String)>, Option<PathBuf>),
    /// Nama HP, sisa ruang, dan seluruhnya
    Space(String, u64, u64),
}

pub struct Link { pub tx: Sender<Ask>, pub rx: Receiver<Tell> }

impl Link {
    pub fn start(ctx: &Context) -> Link {
        let ((tx, ask), (out, rx)) = (channel(), channel());
        // Sisa file sementara kalau Rapiin sebelumnya berhenti mendadak.
        for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with(".rapiin-hp-") { let _ = std::fs::remove_dir_all(e.path()); }
            if n.starts_with("rapiin-mini-") { let _ = std::fs::remove_file(e.path()); }
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            let (mut mark, mut drives) = (None, None);
            // HP yang ruangnya belum terbaca, misalnya karena masih terkunci saat dicolok.
            let mut lack: Vec<(Thing, u32)> = vec![];
            loop {
                // Yang diperiksa rutin cuma daftar sambungan USB, jadi hampir tanpa beban.
                let (m, d) = (crate::platform::phone_mark(), crate::platform::drive_mark());
                if mark.as_ref() != Some(&m) {
                    // Windows butuh sebentar sebelum HP yang baru dicolok bisa dibuka.
                    if mark.is_some() { std::thread::sleep(Duration::from_millis(700)); }
                    mark = Some(m);
                    let v = crate::platform::phones();
                    if out.send(Tell::Phones(v.clone())).is_err() { return; }
                    ctx.request_repaint();
                    lack = v.into_iter().map(|x| (x, 0)).collect();
                }
                lack.retain_mut(|(x, n)| {
                    *n += 1;
                    if let Some((a, b)) = crate::platform::phone_space(&x.key) { let _ = out.send(Tell::Space(x.name.clone(), a, b)); ctx.request_repaint(); return false; }
                    *n < 30
                });
                if drives.replace(d).is_some_and(|x| x != d) { let _ = out.send(Tell::Drives); ctx.request_repaint(); }
                let t = match ask.recv_timeout(Duration::from_millis(2000)) {
                    Ok(Ask::List(n, k)) => Tell::List(n, crate::platform::phone_list(&k).map(sorted)),
                    Ok(Ask::Take(v, to, away, stop)) => {
                        let (ok, bad) = each(v, &stop, &out, &ctx, |x| take(x, &to, away));
                        Tell::Done(if away { "dipindahkan" } else { "disalin" }, ok, bad, Some(to))
                    }
                    Ok(Ask::Drop(v, stop)) => {
                        let all = v.clone();
                        let (mut ok, mut bad) = each(v, &stop, &out, &ctx, crate::platform::phone_drop);
                        // Sebagian HP bilang berhasil padahal filenya masih ada.
                        let mut homes: Vec<Key> = vec![];
                        for x in &all { if !homes.contains(&x.home) { homes.push(x.home.clone()); } }
                        for h in homes {
                            let Ok(left) = crate::platform::phone_list(&h) else { continue };
                            let left: std::collections::HashSet<(String, u64, bool)> = left.into_iter().map(|x| (x.name, x.size, x.dir)).collect();
                            for x in all.iter().filter(|x| x.home == h && left.contains(&(x.name.clone(), x.size, x.dir))) {
                                if let Some(i) = ok.iter().position(|k| *k == x.key) { ok.remove(i); bad.push((x.name.clone(), "HP menolak menghapusnya".into())); }
                            }
                        }
                        Tell::Done("dihapus dari HP", ok, bad, None)
                    }
                    Ok(Ask::Put(v, k, stop)) => {
                        let have: std::collections::HashSet<String> = crate::platform::phone_list(&k).unwrap_or_default().into_iter().map(|x| x.name.to_lowercase()).collect();
                        let v = v.into_iter().map(|p| Thing { key: Default::default(), home: Default::default(), name: p.to_string_lossy().into_owned(), dir: false, size: 0, mtime: None }).collect();
                        let (ok, bad) = each(v, &stop, &out, &ctx, |x| {
                            let p = Path::new(&x.name);
                            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                            if have.contains(&n) { return Err("Sudah ada yang bernama itu di HP".into()); }
                            crate::platform::phone_put(p, &k)
                        });
                        Tell::Done("dikirim ke HP", ok, bad.into_iter().map(|(n, e)| (Path::new(&n).file_name().map_or(n.clone(), |x| x.to_string_lossy().into_owned()), e)).collect(), None)
                    }
                    Ok(Ask::Relay(v, k, away, stop)) => {
                        let have: std::collections::HashSet<String> = crate::platform::phone_list(&k).unwrap_or_default().into_iter().map(|x| x.name.to_lowercase()).collect();
                        let (ok, bad) = each(v, &stop, &out, &ctx, |x| if have.contains(&x.name.to_lowercase()) { Err("Sudah ada yang bernama itu di sana".into()) } else { relay(x, &k, away) });
                        Tell::Done(if away { "dipindahkan di HP" } else { "disalin di HP" }, ok, bad, None)
                    }
                    Ok(Ask::Name(x, n)) => one("diganti namanya", &x.name, crate::platform::phone_name(&x, &n)),
                    Ok(Ask::Make(k, n)) => one("dibuat", &n, crate::platform::phone_make(&k, &n)),
                    Err(RecvTimeoutError::Timeout) => { crate::platform::pump(); continue }
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                if out.send(t).is_err() { return; }
                ctx.request_repaint();
            }
        });
        Link { tx, rx }
    }
}

fn one(verb: &'static str, name: &str, r: Result<(), String>) -> Tell {
    match r { Ok(()) => Tell::Done(verb, vec![Key::default()], vec![], None), Err(e) => Tell::Done(verb, vec![], vec![(name.into(), e)], None) }
}

fn each(v: Vec<Thing>, stop: &AtomicBool, out: &Sender<Tell>, ctx: &Context, f: impl Fn(&Thing) -> Result<(), String>) -> (Vec<Key>, Vec<(String, String)>) {
    let (all, mut ok, mut bad) = (v.len(), vec![], vec![]);
    for (i, x) in v.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) { bad.push((x.name, "Dihentikan".into())); continue; }
        let _ = out.send(Tell::Going(i, all, x.name.clone()));
        ctx.request_repaint();
        match f(&x) { Ok(()) => ok.push(x.key), Err(e) => bad.push((x.name, e)) }
    }
    (ok, bad)
}

/// Folder sementara milik Rapiin sendiri, dibuang setelah selesai.
pub struct Tray(PathBuf);
impl Tray {
    fn new(at: &Path) -> Result<Tray, String> {
        let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let p = at.join(format!(".rapiin-hp-{n}"));
        std::fs::create_dir_all(&p).map_err(|e| crate::why::Cause::from_io(&e).text())?;
        Ok(Tray(p))
    }
    fn got(&self) -> Option<PathBuf> { std::fs::read_dir(&self.0).ok()?.flatten().map(|e| e.path()).next() }
}
impl Drop for Tray { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// Jumlah file dan ukurannya di HP. None kalau ada yang tidak terbaca.
fn tally(x: &Thing) -> Option<(usize, u64)> {
    if !x.dir { return Some((1, x.size)); }
    let mut t = (0, 0);
    for y in crate::platform::phone_list(&x.key).ok()? { let a = tally(&y)?; t = (t.0 + a.0, t.1 + a.1); }
    Some(t)
}

fn local(p: &Path) -> (usize, u64) {
    walkdir::WalkDir::new(p).into_iter().flatten().filter(|e| e.file_type().is_file()).fold((0, 0), |a, e| (a.0 + 1, a.1 + e.metadata().map_or(0, |m| m.len())))
}

/// Disalin ke folder sementara dulu, dicocokkan, baru ditaruh di tujuan. Yang setengah jadi tidak pernah tertinggal.
fn take(x: &Thing, to: &Path, away: bool) -> Result<(), String> {
    let tray = Tray::new(to)?;
    crate::platform::phone_copy(x, &tray.0)?;
    let got = tray.got().ok_or("HP tidak mengirim isinya")?;
    let here = local(&got);
    // Banyak HP melaporkan file di atas 4 GB sebagai 4 GB pas, jadi angkanya tidak bisa dipegang.
    if !x.dir && x.size > 0 && x.size < u32::MAX as u64 && here.1 != x.size { return Err("Salinannya tidak utuh, jadi dibatalkan".into()); }
    let same = if away { tally(x) == Some(here) } else { true };
    let dest = if x.dir { crate::shift::free_folder(to, &x.name) } else { crate::mover::free_name(to, &x.name) };
    std::fs::rename(&got, &dest).map_err(|e| crate::why::Cause::from_io(&e).text())?;
    if !away { return Ok(()); }
    if !same { return Err("Sudah disalin, tapi yang di HP tidak dihapus karena isinya tidak cocok persis".into()); }
    crate::platform::phone_drop(x).map_err(|e| format!("Sudah disalin, tapi belum terhapus dari HP. {e}"))
}

/// Dari satu folder HP ke folder HP lain. Windows tidak bisa memindah langsung di dalam HP, jadi mampir dulu ke laptop.
fn relay(x: &Thing, to: &Key, away: bool) -> Result<(), String> {
    let at = std::env::temp_dir();
    if let Some((free, _)) = crate::platform::space(&at) { if x.size + (500 << 20) > free { return Err("Ruang di laptop tidak cukup untuk memindahkannya".into()); } }
    let tray = Tray::new(&at)?;
    crate::platform::phone_copy(x, &tray.0)?;
    let got = tray.got().ok_or("HP tidak mengirim isinya")?;
    let here = local(&got);
    if !x.dir && x.size > 0 && x.size < u32::MAX as u64 && here.1 != x.size { return Err("Salinannya tidak utuh, jadi dibatalkan".into()); }
    let same = !away || tally(x) == Some(here);
    crate::platform::phone_put(&got, to)?;
    if !away { return Ok(()); }
    // Yang asli baru dihapus setelah salinannya terbukti ada dan lengkap di tempat baru.
    let new = crate::platform::phone_list(to)?.into_iter().find(|y| y.name == x.name && y.dir == x.dir);
    if !same || new.and_then(|y| tally(&y)) != Some(here) { return Err("Sudah disalin, tapi yang lama tidak dihapus karena isinya tidak cocok persis".into()); }
    crate::platform::phone_drop(x).map_err(|e| format!("Sudah disalin, tapi yang lama belum terhapus. {e}"))
}

/// Satu file yang sedang diambil dari HP untuk dilihat atau diputar.
pub struct Fetch { pub rx: Receiver<Result<Got, String>>, place: PathBuf, stop: Arc<AtomicBool> }
impl Drop for Fetch { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }
pub struct Got { pub path: PathBuf, pub tray: Tray, pub pic: Option<ColorImage> }

impl Fetch {
    pub fn start(ctx: &Context, x: Thing, photo: bool) -> Result<Fetch, String> {
        let at = std::env::temp_dir();
        if let Some((free, _)) = crate::platform::space(&at) { if x.size + (500 << 20) > free { return Err("Ruang di laptop tidak cukup untuk membukanya.".into()); } }
        let tray = Tray::new(&at)?;
        let (place, ctx, (tx, rx), stop) = (tray.0.clone(), ctx.clone(), channel(), Arc::new(AtomicBool::new(false)));
        let halt = stop.clone();
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            let r = crate::platform::phone_fetch(&x, &tray.0, &halt).and_then(|_| tray.got().ok_or("HP tidak mengirim isinya".into())).map(|path| {
                let pic = if photo { crate::platform::thumbnail(&path, crate::platform::Look::Any, 1024).or_else(|| crate::thumbs::photo(&path, 1024)).map(|(w, h, b)| ColorImage::from_rgba_premultiplied([w, h], &b)) } else { None };
                Got { path, tray, pic }
            });
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        Ok(Fetch { rx, place, stop })
    }
    /// Yang sudah sampai di laptop.
    pub fn arrived(&self) -> u64 { local(&self.place).1 }
}

/// Gambar kecil sedang diminta: pembacaan isi HP mengalah dulu, karena HP hanya melayani satu permintaan dalam satu waktu.
static HUNGRY: AtomicBool = AtomicBool::new(false);
/// Jumlah isi folder yang sedang dibaca; 0 = belum tahu.
pub static TOTAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Kemajuan pembacaan HP.
#[derive(Clone)]
pub struct Way { pub now: String, read: usize, left: usize, got: usize, pub files: usize, part: f32, pub moved: std::time::Instant }
impl Way {
    /// 0 sampai 1. Jumlah foldernya baru ketahuan sambil jalan, jadi ini perkiraan; tidak pernah mundur.
    fn step(&mut self) {
        let all = TOTAL.load(Ordering::Relaxed);
        // Dihitung per isi, bukan per folder; folder yang belum dibuka dianggap berisi 30.
        let left = all.saturating_sub(self.got) + self.left * 30;
        let read = self.read + self.got;
        if read > 0 { self.part = self.part.max(read as f32 / (read + left) as f32).min(0.99); }
        self.moved = std::time::Instant::now();
    }
    /// `before` = jumlah file saat terakhir dibaca, kalau ada
    pub fn share(&self, before: usize) -> f32 { if before > 0 { (self.files as f32 / before as f32).min(0.99) } else { self.part } }
}

/// Mengumpulkan semua file di HP, folder demi folder. rx tertutup berarti selesai.
/// `whole` hanya true kalau dibaca sampai habis dan HP-nya masih menjawab, supaya HP yang tercabut di tengah jalan tidak dikira kosong.
/// Satu kiriman: tempatnya, file-filenya, dan jumlah seluruh isi folder itu kalau sudah selesai dibaca
type Parcel = (Arc<str>, Vec<Thing>, Option<u32>);
pub struct Scan { pub rx: Receiver<Parcel>, pub whole: Arc<AtomicBool>, pub born: std::time::Instant, pub way: Arc<Mutex<Way>>, stop: Arc<AtomicBool> }
impl Drop for Scan { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

impl Scan {
    /// Seluruh HP, atau satu folder saja kalau `part` berisi tempatnya.
    /// `known` = catatan terakhir; folder yang tidak berubah diambil dari situ.
    pub fn start(ctx: &Context, root: Key, part: Option<String>, known: Option<Book>) -> Scan {
        let ((tx, rx), stop, whole) = (channel::<Parcel>(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let way = Arc::new(Mutex::new(Way { now: String::new(), read: 0, left: 0, got: 0, files: 0, part: 0.0, moved: std::time::Instant::now() }));
        let (ctx, s, w, go) = (ctx.clone(), stop.clone(), whole.clone(), way.clone());
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            crate::platform::gentle();
            let mut todo: Vec<(Key, String, usize, Arc<str>)> = vec![];
            match part {
                Some(p) => { let (store, at) = p.split_once('/').map_or((p.clone(), String::new()), |(a, b)| (a.into(), format!("/{b}"))); let deep = at.matches('/').count(); todo.push((root.clone(), at, deep, store.into())); }
                None => for x in crate::platform::phone_list(&root).unwrap_or_default().into_iter().filter(|x| x.dir) { todo.push((x.key, String::new(), 0, x.name.to_lowercase().into())); }
            }
            let (mut n, mut bad, mut good) = (0, 0, 0);
            let mut old: HashMap<Arc<str>, (u32, Vec<Thing>)> = HashMap::new();
            if let Some(b) = known {
                for (p, c) in &b.raw { old.insert(p.clone(), (*c, vec![])); }
                for x in b.all { if let Some(e) = b.place.get(&x.key).and_then(|p| old.get_mut(p)) { e.1.push(x); } }
            }
            while let Some((k, at, deep, store)) = todo.pop() {
                for _ in 0..8 { if !HUNGRY.load(Ordering::Relaxed) || s.load(Ordering::Relaxed) { break; } std::thread::sleep(Duration::from_millis(50)); }
                if s.load(Ordering::Relaxed) || n > 200_000 { return; }
                let place: Arc<str> = format!("{store}{at}").into();
                let (mut dirs, mut files) = (vec![], vec![]);
                TOTAL.store(0, Ordering::Relaxed);
                { let mut g = go.lock().unwrap(); (g.now, g.got, g.left) = (at.rsplit('/').next().filter(|x| !x.is_empty()).unwrap_or(&store).to_string(), 0, todo.len()); g.step(); }
                // Tidak berubah sejak terakhir dibaca: pakai catatannya.
                if let Some((count, v)) = old.remove(&place) {
                    let names: HashMap<&str, u64> = v.iter().map(|x| (x.name.as_str(), x.size)).collect();
                    if let Some(d) = crate::platform::phone_same(&k, count as usize, &|a, b| names.get(a) == Some(&b)) {
                        for x in d { let p = format!("{at}/{}", x.name.to_lowercase()); if worth(&p) && deep < 9 { dirs.push((x.key, p, deep + 1, store.clone())); } }
                        dirs.sort_by_key(|x| std::cmp::Reverse(first(&x.1)));
                        todo.extend(dirs);
                        good += 1;
                        { let mut g = go.lock().unwrap(); (g.read, g.left, g.got) = (g.read + v.len(), todo.len(), 0); g.files += v.len(); g.step(); }
                        if tx.send((place, v, Some(count))).is_err() { return; }
                        ctx.request_repaint();
                        continue;
                    }
                }
                let mut raw = 0u32;
                // Folder besar dikirim sedikit demi sedikit supaya isinya langsung kelihatan.
                let r = crate::platform::phone_walk(&k, &mut |x| {
                    raw += 1;
                    { let mut g = go.lock().unwrap(); g.got += 1; g.files += (!x.dir && !x.name.starts_with('.')) as usize; if g.got % 25 == 0 { g.step(); } }
                    if x.dir { let p = format!("{at}/{}", x.name.to_lowercase()); if worth(&p) && deep < 9 { dirs.push((x.key, p, deep + 1, store.clone())); } }
                    else if !x.name.starts_with('.') {
                        n += 1;
                        files.push(x);
                        if files.len() >= 100 { if tx.send((place.clone(), std::mem::take(&mut files), None)).is_err() { return false; } ctx.request_repaint(); }
                    }
                    !s.load(Ordering::Relaxed)
                });
                if r.is_ok() { good += 1; } else { bad += 1; }
                // Yang paling penting diambil terakhir dari tumpukan, jadi ditaruh paling akhir.
                dirs.sort_by_key(|x| std::cmp::Reverse(first(&x.1)));
                todo.extend(dirs);
                { let mut g = go.lock().unwrap(); (g.read, g.left, g.got) = (g.read + g.got, todo.len(), 0); TOTAL.store(0, Ordering::Relaxed); g.step(); }
                if tx.send((place, files, r.is_ok().then_some(raw))).is_err() { return; }
                ctx.request_repaint();
            }
            w.store(good > bad && crate::platform::phone_list(&root).is_ok_and(|v| !v.is_empty()), Ordering::Release);
            drop(tx);
            ctx.request_repaint();
        });
        Scan { rx, whole, born: std::time::Instant::now(), way, stop }
    }
}

/// Tempat menyimpan catatan isi HP dan gambar kecilnya, supaya pembukaan berikutnya langsung tampil.
fn shelf() -> Option<PathBuf> { Some(crate::platform::known("Local")?.join("Rapiin").join("hp")) }
fn hex(b: &[u8]) -> String { blake3::hash(b).to_hex()[..32].to_string() }

/// Jumlah file dan ukurannya, per jenis menurut urutan KINDS.
pub type Sums = [(usize, u64); KINDS.len()];
pub const KINDS: [&str; 8] = ["Foto", "Video", "Screenshot", "Audio", "Dokumen", "Aplikasi", "Arsip", "Lainnya"];
pub fn slot(k: &str) -> usize { KINDS.iter().position(|x| *x == k).unwrap_or(KINDS.len() - 1) }

/// Catatan semua file di HP: tempatnya, dan isi tiap folder beserta folder di dalamnya.
#[derive(Default, Clone)]
pub struct Book { pub all: Vec<Thing>, place: HashMap<Key, Arc<str>>, sums: HashMap<String, Sums>,
    /// Jumlah seluruh isi tiap folder, termasuk yang tersembunyi
    raw: HashMap<Arc<str>, u32> }

impl Book {
    pub fn count(&mut self, at: Arc<str>, n: u32) { self.raw.insert(at, n); }
    pub fn add(&mut self, at: Arc<str>, v: Vec<Thing>) {
        if v.is_empty() { return; }
        let mut t = Sums::default();
        for x in &v { let a = &mut t[slot(kind(&x.name))]; a.0 += 1; a.1 += x.size; self.place.insert(x.key.clone(), at.clone()); }
        self.all.extend(v);
        let mut p: &str = &at;
        loop {
            let s = self.sums.entry(p.to_string()).or_default();
            for (a, b) in s.iter_mut().zip(&t) { a.0 += b.0; a.1 += b.1; }
            if p.is_empty() { return; }
            p = p.rfind('/').map_or("", |i| &p[..i]);
        }
    }
    /// Dari catatan pembukaan sebelumnya. Hanya untuk ditampilkan; sebelum dipakai dicocokkan dulu dengan isi HP sekarang.
    pub fn open(phone: &Key) -> Option<Book> {
        let raw = std::fs::read(shelf()?.join(hex(phone))).ok()?;
        let mut d = vec![];
        std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(&raw[..]), &mut d).ok()?;
        let mut r = Bits(&d);
        if r.num()? != 3 { return None; }
        let mut b = Book::default();
        for _ in 0..r.num()? { let p = std::str::from_utf8(r.bytes()?).ok()?.into(); b.raw.insert(p, r.num()? as u32); }
        while !r.0.is_empty() {
            let (place, home): (Arc<str>, Key) = (std::str::from_utf8(r.bytes()?).ok()?.into(), Arc::new(r.bytes()?.to_vec()));
            let mut v = vec![];
            for _ in 0..r.num()? {
                let (same, rest) = (r.num()? as usize, r.bytes()?);
                let mut key = home.get(..same)?.to_vec();
                key.extend_from_slice(rest);
                let name = std::str::from_utf8(r.bytes()?).ok()?.to_string();
                let (size, t) = (r.num()?, r.num()?);
                v.push(Thing { key: Arc::new(key), home: home.clone(), name, dir: false, size, mtime: (t > 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_millis(t)) });
            }
            b.add(place, v);
        }
        (!b.all.is_empty()).then_some(b)
    }
    pub fn save(&self, phone: &Key) {
        let (b, phone) = (self.clone(), phone.clone());
        std::thread::spawn(move || {
            crate::platform::gentle();
            let mut m: HashMap<(Arc<str>, Key), Vec<&Thing>> = HashMap::new();
            for x in &b.all { if let Some(p) = b.place.get(&x.key) { m.entry((p.clone(), x.home.clone())).or_default().push(x); } }
            let mut o = 3u64.to_le_bytes().to_vec();
            fn put(o: &mut Vec<u8>, b: &[u8]) { o.extend((b.len() as u64).to_le_bytes()); o.extend(b); }
            o.extend((b.raw.len() as u64).to_le_bytes());
            for (p, n) in &b.raw { put(&mut o, p.as_bytes()); o.extend((*n as u64).to_le_bytes()); }
            for ((p, home), v) in m {
                put(&mut o, p.as_bytes());
                put(&mut o, &home);
                o.extend((v.len() as u64).to_le_bytes());
                for x in v {
                    let same = x.key.iter().zip(home.iter()).take_while(|(a, b)| a == b).count();
                    o.extend((same as u64).to_le_bytes());
                    put(&mut o, &x.key[same..]);
                    put(&mut o, x.name.as_bytes());
                    o.extend(x.size.to_le_bytes());
                    o.extend(x.mtime.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64).to_le_bytes());
                }
            }
            let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
            let Some(d) = shelf() else { return };
            if std::io::Write::write_all(&mut z, &o).is_err() || std::fs::create_dir_all(&d).is_err() { return; }
            let (Ok(z), to) = (z.finish(), d.join(hex(&phone))) else { return };
            let tmp = to.with_extension("baru");
            if std::fs::write(&tmp, z).is_ok() { let _ = std::fs::rename(&tmp, &to); }
        });
    }
    /// Satu folder dibaca ulang: isinya yang lama diganti.
    pub fn swap(&mut self, at: &str, new: Book) {
        self.forget(&Default::default(), &[at.to_string()]);
        self.raw.extend(new.raw);
        let mut place = new.place;
        for x in new.all { if let Some(p) = place.remove(&x.key) { self.add(p, vec![x]); } }
    }
    pub fn sums(&self, at: &str) -> Option<&Sums> { self.sums.get(at) }
    /// Semua file sejenis di dalam sebuah folder, sampai ke folder terdalam.
    pub fn under(&self, at: &str, k: &str) -> Vec<Thing> {
        self.all.iter().filter(|x| kind(&x.name) == k && self.place.get(&x.key).is_some_and(|p| within(p, at))).cloned().collect()
    }
    /// Buang yang sudah tidak ada di HP, lalu hitung ulang.
    pub fn forget(&mut self, gone: &std::collections::HashSet<Key>, dirs: &[String]) {
        let old = std::mem::take(self);
        // Folder yang isinya berkurang jumlahnya tidak lagi cocok, jadi akan dibaca ulang.
        let hurt: std::collections::HashSet<Arc<str>> = gone.iter().filter_map(|k| old.place.get(k).cloned()).collect();
        self.raw = old.raw.into_iter().filter(|(p, _)| !hurt.contains(p) && !dirs.iter().any(|d| within(p, d) || d.rsplit_once('/').is_some_and(|x| x.0 == &**p))).collect();
        let mut m: HashMap<Arc<str>, Vec<Thing>> = HashMap::new();
        for x in old.all {
            let Some(p) = old.place.get(&x.key) else { continue };
            if !gone.contains(&x.key) && !dirs.iter().any(|d| within(p, d)) { m.entry(p.clone()).or_default().push(x); }
        }
        for (p, v) in m { self.add(p, v); }
    }
}

struct Bits<'a>(&'a [u8]);
impl<'a> Bits<'a> {
    fn num(&mut self) -> Option<u64> { let (a, b) = self.0.split_first_chunk::<8>()?; self.0 = b; Some(u64::from_le_bytes(*a)) }
    fn bytes(&mut self) -> Option<&'a [u8]> { let n = self.num()? as usize; if n > self.0.len() { return None; } let (a, b) = self.0.split_at(n); self.0 = b; Some(a) }
}

fn within(p: &str, at: &str) -> bool { p == at || (p.starts_with(at) && p.as_bytes().get(at.len()) == Some(&b'/')) }

/// Folder yang layak dibaca. Data aplikasi tertutup bagi komputer, kecuali media seperti kiriman WhatsApp.
fn worth(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or("");
    !name.starts_with('.') && !(p.starts_with("/android/") && !p.starts_with("/android/media"))
}

fn first(p: &str) -> usize {
    ["/dcim", "/pictures", "/movies", "/download"].iter().position(|x| p.starts_with(x)).unwrap_or(if p.starts_with("/android") { 9 } else { 5 })
}

/// Jenis file menurut akhirannya.
pub fn kind(name: &str) -> &'static str {
    let n = name.to_lowercase();
    match crate::rules::ext_of(&n) {
        "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "gif" | "bmp" | "dng" => if ["screenshot", "screen shot", "tangkapan layar", "cuplikan layar"].iter().any(|k| n.starts_with(k)) { "Screenshot" } else { "Foto" },
        "mp4" | "mkv" | "mov" | "3gp" | "webm" | "avi" | "m4v" | "ts" => "Video",
        "mp3" | "m4a" | "aac" | "ogg" | "opus" | "wav" | "flac" | "amr" => "Audio",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv" | "rtf" | "epub" => "Dokumen",
        "zip" | "rar" | "7z" | "tar" | "gz" => "Arsip",
        "apk" | "xapk" | "apks" => "Aplikasi",
        _ => "Lainnya",
    }
}

/// Gambar kecil untuk baris yang sedang terlihat, dimuat di thread lain supaya daftarnya tidak menunggu.
pub struct Pics {
    map: HashMap<Key, (Option<TextureHandle>, u64)>,
    frame: u64,
    want: Vec<Want>,
    q: Arc<(Mutex<Vec<Want>>, Condvar)>,
    rx: Receiver<(Key, Option<ColorImage>)>,
}
/// Filenya, dan nama simpanan gambarnya di laptop
type Want = (Thing, Option<String>);

/// Simpanan gambar kecil dibatasi, yang paling lama dibuang duluan.
fn trim(d: &Path) {
    let mut v: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?, m.len(), e.path())) }).collect();
    let mut all: u64 = v.iter().map(|x| x.1).sum();
    if all < 80 << 20 { return; }
    v.sort();
    for (_, n, p) in v { if all < 60 << 20 { return; } if std::fs::remove_file(p).is_ok() { all -= n; } }
}

/// Sisi terpanjang gambar kecil. Sengaja kecil supaya cepat dan hemat memori.
const SMALL: u32 = 192;

impl Pics {
    pub fn new(ctx: &Context) -> Pics {
        let q: Arc<(Mutex<Vec<Want>>, Condvar)> = Default::default();
        let (tx, rx) = channel::<(Key, Option<ColorImage>)>();
        let shelf = shelf().map(|d| d.join("kecil")).filter(|d| std::fs::create_dir_all(d).is_ok());
        if let Some(d) = shelf.clone() { std::thread::spawn(move || trim(&d)); }
        // HP melayani satu permintaan dalam satu waktu, tapi mengolah gambarnya bisa bersamaan.
        for _ in 0..3 {
            let (g, tx, ctx, shelf) = (q.clone(), tx.clone(), ctx.clone(), shelf.clone());
            std::thread::spawn(move || {
                let _com = crate::platform::Com::new();
                crate::platform::gentle();
                // Kalau sudah belasan kali gagal untuk video, berhenti bertanya.
                let mut dry = 0;
                loop {
                    let (x, id) = {
                        let mut v = g.0.lock().unwrap();
                        loop {
                            if let Some(k) = v.pop() { break k; }
                            HUNGRY.store(false, Ordering::Relaxed);
                            let (h, t) = g.1.wait_timeout(v, Duration::from_millis(500)).unwrap();
                            v = h;
                            if t.timed_out() { drop(v); crate::platform::pump(); v = g.0.lock().unwrap(); }
                        }
                    };
                    let file = shelf.as_ref().zip(id).map(|(d, id)| d.join(id));
                    let film = kind(&x.name) == "Video";
                    let mut i = file.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg).ok()).map(|i| { let i = i.to_rgba8(); ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i) });
                    if i.is_none() && !(film && dry >= 12) {
                        HUNGRY.store(true, Ordering::Relaxed);
                        let got = crate::platform::phone_thumb(&x, SMALL);
                        if film { dry = if got.is_some() { 0 } else { dry + 1 }; }
                        i = got.map(|(w, h, b)| {
                            // Yang tembus pandang tidak disimpan, karena JPEG tidak bisa.
                            if let Some(p) = file.filter(|_| b.chunks_exact(4).all(|c| c[3] == 255)) {
                                let rgb: Vec<u8> = b.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
                                let mut o = vec![];
                                if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut o, 75).encode(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8).is_ok() { let _ = std::fs::write(p, o); }
                            }
                            ColorImage::from_rgba_premultiplied([w, h], &b)
                        });
                    }
                    if tx.send((x.key, i)).is_err() { return; }
                    ctx.request_repaint();
                }
            });
        }
        Pics { map: HashMap::new(), frame: 0, want: vec![], q, rx }
    }
    pub fn get(&mut self, x: &Thing) -> Option<TextureHandle> {
        match self.map.get_mut(&x.key) {
            Some(t) => { t.1 = self.frame; t.0.clone() }
            None => {
                let t = x.mtime.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis());
                self.want.push((x.clone(), t.filter(|_| x.size > 0).map(|t| hex(format!("{}|{}|{t}", x.name, x.size).as_bytes()))));
                None
            }
        }
    }
    /// Dipanggil setelah daftarnya digambar: antrean diganti dengan yang masih terlihat.
    pub fn end(&mut self, ctx: &Context, rest: bool) {
        for (k, i) in self.rx.try_iter().take(12) { let t = i.map(|i| ctx.load_texture("hp", i, TextureOptions::LINEAR)); self.map.insert(k, (t, self.frame)); }
        self.frame += 1;
        if self.map.len() > 320 {
            let mut v: Vec<u64> = self.map.values().map(|v| v.1).collect();
            v.sort_unstable();
            let old = v[v.len() / 4].min(self.frame.saturating_sub(3));
            self.map.retain(|_, v| v.1 > old);
        }
        let mut w = std::mem::take(&mut self.want);
        if rest { w.clear(); }
        w.reverse();
        w.retain(|k| !self.map.contains_key(&k.0.key));
        let go = !w.is_empty();
        *self.q.0.lock().unwrap() = w;
        if go { self.q.1.notify_all(); }
    }
}

/// Folder dulu menurut nama, lalu file dari yang terbaru.
fn sorted(mut v: Vec<Thing>) -> Vec<Thing> {
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| if a.dir { a.name.to_lowercase().cmp(&b.name.to_lowercase()) } else { b.mtime.cmp(&a.mtime).then_with(|| a.name.cmp(&b.name)) }));
    v
}

/// Alamat milik HP atau kamera, bukan drive, folder akun, atau komputer lain.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn portable(parsing: &str) -> bool {
    let p = parsing.to_lowercase();
    p.starts_with("::{20d04fe0-3aea-1069-a2d8-08002b30309d}") && p.contains("\\\\?\\")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn book_survives_saving() {
        let home: Key = Arc::new(b"C/hp/dcim".to_vec());
        let phone: Key = Arc::new(format!("tes-{}", std::process::id()).into_bytes());
        let t = |n: &str| Thing { key: Arc::new(format!("C/hp/dcim/{n}").into_bytes()), home: home.clone(), name: n.into(), dir: false, size: 7, mtime: Some(SystemTime::UNIX_EPOCH + Duration::from_millis(1234)) };
        let mut b = Book::default();
        b.add("hp/dcim".into(), vec![t("a.mp4"), t("b.jpg")]);
        b.count("hp/dcim".into(), 5);
        b.save(&phone);
        let mut got = None;
        for _ in 0..100 { got = Book::open(&phone); if got.is_some() { break; } std::thread::sleep(Duration::from_millis(20)); }
        let g = got.unwrap();
        assert_eq!(g.sums("hp"), b.sums("hp"));
        assert_eq!(g.raw.get("hp/dcim"), Some(&5));
        let mut n: Vec<_> = g.all.iter().map(|x| (x.key.clone(), x.name.clone(), x.mtime)).collect();
        n.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(n[0], (t("a.mp4").key, "a.mp4".into(), t("a.mp4").mtime));
        let _ = std::fs::remove_file(shelf().unwrap().join(hex(&phone)));
    }

    #[test]
    fn book_counts_nested_folders() {
        let t = |n: &str| Thing { key: Arc::new(n.as_bytes().to_vec()), home: Default::default(), name: n.rsplit('/').next().unwrap().into(), dir: false, size: 10, mtime: None };
        let mut b = Book::default();
        b.add("hp/dcim/camera".into(), vec![t("a.mp4"), t("b.jpg")]);
        b.add("hp/dcim2".into(), vec![t("c.mp4")]);
        b.add("hp/dcim".into(), vec![t("d.mp4")]);
        let v = slot("Video");
        assert_eq!((b.sums("hp").unwrap()[v], b.sums("hp/dcim").unwrap()[v], b.sums("").unwrap()[v].0), ((3, 30), (2, 20), 3));
        // Foto tidak ikut, dan folder yang namanya mirip juga tidak.
        let mut n: Vec<String> = b.under("hp/dcim", "Video").into_iter().map(|x| x.name).collect();
        n.sort();
        assert_eq!(n, ["a.mp4", "d.mp4"]);
        b.forget(&[t("d.mp4").key].into_iter().collect(), &["hp/dcim/camera".into()]);
        assert!(b.sums("hp/dcim").is_none());
        assert_eq!(b.all.len(), 1);
    }

    #[test]
    fn pindah_dicocokkan_dulu() {
        use std::fs;
        let d = std::env::temp_dir().join(format!("rapiin_hp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("hp/DCIM/a")).unwrap();
        fs::create_dir_all(d.join("laptop")).unwrap();
        fs::write(d.join("hp/x.jpg"), "gambar").unwrap();
        fs::write(d.join("hp/DCIM/a/1.jpg"), "satu").unwrap();
        fs::write(d.join("laptop/x.jpg"), "lama").unwrap();
        let root = Thing { key: Arc::new(d.join("hp").to_string_lossy().as_bytes().to_vec()), home: Default::default(), name: "hp".into(), dir: true, size: 0, mtime: None };
        let find = |n: &str| crate::platform::phone_list(&root.key).unwrap().into_iter().find(|x| x.name == n).unwrap();
        let to = d.join("laptop");
        // Salin saja: yang di HP tetap ada, dan file lama di laptop tidak tertimpa.
        take(&find("x.jpg"), &to, false).unwrap();
        assert!(d.join("hp/x.jpg").exists() && fs::read_to_string(to.join("x.jpg")).unwrap() == "lama" && fs::read_to_string(to.join("x (1).jpg")).unwrap() == "gambar");
        // Ukurannya tidak cocok dengan catatan HP: batal, tidak ada yang dihapus atau tertinggal.
        let mut odd = find("x.jpg");
        odd.size = 99;
        assert!(take(&odd, &to, true).is_err() && d.join("hp/x.jpg").exists() && !to.join("x (2).jpg").exists());
        // Ukuran tidak tercatat: disalin, tapi yang di HP dipertahankan.
        odd.size = 0;
        assert!(take(&odd, &to, true).is_err() && d.join("hp/x.jpg").exists() && to.join("x (2).jpg").exists());
        take(&find("x.jpg"), &to, true).unwrap();
        take(&find("DCIM"), &to, true).unwrap();
        assert!(!d.join("hp/x.jpg").exists() && !d.join("hp/DCIM").exists() && to.join("DCIM/a/1.jpg").exists());
        assert!(fs::read_dir(&to).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".rapiin")));
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn urut_dan_kenal() {
        let t = |n: &str, dir: bool, s: u64| Thing { key: Default::default(), home: Default::default(), name: n.into(), dir, size: 0, mtime: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(s)) };
        let v = sorted(vec![t("lama.jpg", false, 1), t("Zebra", true, 0), t("baru.jpg", false, 9), t("dcim", true, 0)]);
        assert_eq!(v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["dcim", "Zebra", "baru.jpg", "lama.jpg"]);
        assert!(portable(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_04e8&pid_6860#r58#{6ac27878-a6fa-4155-ba85-f98f491d4f33}"));
        assert!(worth("/dcim/camera") && worth("/android") && worth("/android/media/com.whatsapp") && !worth("/android/data") && !worth("/dcim/.thumbnails"));
        assert_eq!([kind("a.MP4"), kind("Screenshot_2026.jpg"), kind("IMG.HEIC"), kind("x.apk"), kind("tanpa")], ["Video", "Screenshot", "Foto", "Aplikasi", "Lainnya"]);
        for x in [r"C:\", r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{088E3905-0323-4B02-9826-5D99428E115F}", r"\\server\share"] { assert!(!portable(x), "{x}"); }
    }
}
