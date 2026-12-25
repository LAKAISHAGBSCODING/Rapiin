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
        for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() { if e.file_name().to_string_lossy().starts_with(".rapiin-hp-") { let _ = std::fs::remove_dir_all(e.path()); } }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            let (mut mark, mut drives) = (None, None);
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
                    for x in v { if let Some((a, b)) = crate::platform::phone_space(&x.key) { let _ = out.send(Tell::Space(x.name, a, b)); ctx.request_repaint(); } }
                }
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

/// Satu file yang sedang diambil dari HP untuk dilihat atau diputar.
pub struct Fetch { pub rx: Receiver<Result<Got, String>>, place: PathBuf }
pub struct Got { pub path: PathBuf, pub tray: Tray, pub pic: Option<ColorImage> }

impl Fetch {
    pub fn start(ctx: &Context, x: Thing, photo: bool) -> Result<Fetch, String> {
        let at = std::env::temp_dir();
        if let Some((free, _)) = crate::platform::space(&at) { if x.size + (500 << 20) > free { return Err("Ruang di laptop tidak cukup untuk membukanya.".into()); } }
        let tray = Tray::new(&at)?;
        let (place, ctx, (tx, rx)) = (tray.0.clone(), ctx.clone(), channel());
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            let r = crate::platform::phone_copy(&x, &tray.0).and_then(|_| tray.got().ok_or("HP tidak mengirim isinya".into())).map(|path| {
                let pic = if photo { crate::platform::thumbnail(&path, crate::platform::Look::Any, 1024).or_else(|| crate::thumbs::photo(&path, 1024)).map(|(w, h, b)| ColorImage::from_rgba_premultiplied([w, h], &b)) } else { None };
                Got { path, tray, pic }
            });
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        Ok(Fetch { rx, place })
    }
    /// Yang sudah sampai di laptop.
    pub fn arrived(&self) -> u64 { local(&self.place).1 }
}

/// Mengumpulkan semua file di HP, folder demi folder. rx tertutup berarti selesai.
pub struct Scan { pub rx: Receiver<Vec<Thing>>, stop: Arc<AtomicBool> }
impl Drop for Scan { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

impl Scan {
    pub fn start(ctx: &Context, phone: &Thing) -> Scan {
        let ((tx, rx), stop) = (channel(), Arc::new(AtomicBool::new(false)));
        let (ctx, root, s) = (ctx.clone(), phone.key.clone(), stop.clone());
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            crate::platform::gentle();
            let mut todo: Vec<(Key, String, usize)> = vec![];
            for x in crate::platform::phone_list(&root).unwrap_or_default().into_iter().filter(|x| x.dir) { todo.push((x.key, String::new(), 0)); }
            let mut n = 0;
            while let Some((k, at, deep)) = todo.pop() {
                if s.load(Ordering::Relaxed) || n > 100_000 { return; }
                let Ok(v) = crate::platform::phone_list(&k) else { continue };
                let (dirs, files): (Vec<_>, Vec<_>) = v.into_iter().partition(|x| x.dir);
                let mut dirs: Vec<(Key, String, usize)> = dirs.into_iter().map(|x| (x.key, format!("{at}/{}", x.name.to_lowercase()), deep + 1)).filter(|x| worth(&x.1) && x.2 < 10).collect();
                // Yang paling penting diambil terakhir dari tumpukan, jadi ditaruh paling akhir.
                dirs.sort_by_key(|x| std::cmp::Reverse(first(&x.1)));
                todo.extend(dirs);
                n += files.len();
                let files: Vec<Thing> = files.into_iter().filter(|x| !x.name.starts_with('.')).collect();
                if !files.is_empty() { if tx.send(files).is_err() { return; } ctx.request_repaint(); }
            }
        });
        Scan { rx, stop }
    }
}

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
    want: Vec<Key>,
    q: Arc<(Mutex<Vec<Key>>, Condvar)>,
    rx: Receiver<(Key, Option<ColorImage>)>,
}

impl Pics {
    pub fn new(ctx: &Context) -> Pics {
        let q: Arc<(Mutex<Vec<Key>>, Condvar)> = Default::default();
        let (tx, rx) = channel();
        let (g, ctx) = (q.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _com = crate::platform::Com::new();
            crate::platform::gentle();
            loop {
                let k = {
                    let mut v = g.0.lock().unwrap();
                    loop {
                        if let Some(k) = v.pop() { break k; }
                        let (h, t) = g.1.wait_timeout(v, Duration::from_millis(500)).unwrap();
                        v = h;
                        if t.timed_out() { drop(v); crate::platform::pump(); v = g.0.lock().unwrap(); }
                    }
                };
                let i = crate::platform::phone_thumb(&k, 224).map(|(w, h, b)| ColorImage::from_rgba_premultiplied([w, h], &b));
                if tx.send((k, i)).is_err() { return; }
                ctx.request_repaint();
            }
        });
        Pics { map: HashMap::new(), frame: 0, want: vec![], q, rx }
    }
    pub fn get(&mut self, k: &Key) -> Option<TextureHandle> {
        match self.map.get_mut(k) { Some(t) => { t.1 = self.frame; t.0.clone() } None => { self.want.push(k.clone()); None } }
    }
    /// Dipanggil setelah daftarnya digambar: antrean diganti dengan yang masih terlihat.
    pub fn end(&mut self, ctx: &Context, rest: bool) {
        for (k, i) in self.rx.try_iter().take(5) { let t = i.map(|i| ctx.load_texture("hp", i, TextureOptions::LINEAR)); self.map.insert(k, (t, self.frame)); }
        self.frame += 1;
        if self.map.len() > 260 {
            let mut v: Vec<u64> = self.map.values().map(|v| v.1).collect();
            v.sort_unstable();
            let old = v[v.len() / 4].min(self.frame.saturating_sub(3));
            self.map.retain(|_, v| v.1 > old);
        }
        let mut w = std::mem::take(&mut self.want);
        if rest { w.clear(); }
        w.reverse();
        w.retain(|k| !self.map.contains_key(k));
        let go = !w.is_empty();
        *self.q.0.lock().unwrap() = w;
        if go { self.q.1.notify_one(); }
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
