//! Membaca dan mengekstrak arsip. ZIP dibaca sendiri; RAR, 7Z, dan TAR lewat tar.exe bawaan Windows (tanpa jendela).

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub size: u64,
    pub dir: bool,
    pub locked: bool,
}

/// `n` = nama file huruf kecil.
pub fn is(n: &str) -> bool {
    [".zip", ".rar", ".7z", ".tar", ".tgz", ".tar.gz", ".tar.bz2", ".tar.xz"].iter().any(|e| n.ends_with(e))
}

pub fn is_zip(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// Nama di dalam arsip bisa dibuat jahat, misalnya `..\..\Startup\x.exe`. Hasilnya selalu di dalam folder tujuan.
pub fn safe(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." { continue; }
        if part == ".." { return None; }
        let t: String = part.chars().map(|c| if "<>:\"|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
        let t = t.trim_end_matches(['.', ' ']);
        if t.is_empty() { return None; }
        let stem = t.split('.').next().unwrap_or("").trim().to_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
        out.push(if device { format!("_{t}") } else { t.to_string() });
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn open(p: &Path) -> Result<zip::ZipArchive<std::io::BufReader<std::fs::File>>, String> {
    let f = std::fs::File::open(p).map_err(|e| crate::why::Cause::from_io(&e).text())?;
    zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| "Arsipnya rusak atau tidak lengkap.".into())
}

fn why(e: zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::UnsupportedArchive(t) if t.contains("assword") => "Arsip ini dikunci kata sandi.".into(),
        zip::result::ZipError::UnsupportedArchive(_) => "Cara kompresi arsip ini belum didukung.".into(),
        _ => "Isinya rusak, tidak bisa dibaca.".into(),
    }
}

fn tar() -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
        let mut c = std::process::Command::new(format!("{root}\\System32\\tar.exe"));
        c.creation_flags(0x0800_0000); // tanpa jendela hitam
        c.stdin(std::process::Stdio::null());
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("bsdtar");
        c.stdin(std::process::Stdio::null());
        c
    }
}

const NO_TAR: &str = "Jenis arsip ini belum bisa dibaca di Windows laptop ini, atau arsipnya dikunci kata sandi.";

/// Satu baris `tar -tvf`: izin, tautan, pemilik, grup, ukuran, bulan, tanggal, jam, nama.
fn parse(line: &str) -> Option<Item> {
    let mut rest = line.trim_end_matches(['\r', '\n']);
    let mut f = vec![];
    for _ in 0..8 {
        rest = rest.trim_start();
        let k = rest.find(' ')?;
        f.push(&rest[..k]);
        rest = &rest[k..];
    }
    let name = rest.strip_prefix(' ')?.trim_start_matches("./");
    let kind = f[0].chars().next()?;
    if !matches!(kind, '-' | 'd') || name.is_empty() { return None; }
    Some(Item { name: name.trim_end_matches('/').into(), size: f[4].parse().ok()?, dir: kind == 'd', locked: false })
}

pub fn list(p: &Path) -> Result<Vec<Item>, String> {
    if !is_zip(p) {
        let o = tar().arg("-tvf").arg(p).output().map_err(|_| NO_TAR)?;
        let v: Vec<Item> = String::from_utf8_lossy(&o.stdout).lines().filter_map(parse).collect();
        return if v.is_empty() && !o.status.success() { Err(NO_TAR.into()) } else { Ok(v) };
    }
    let mut z = open(p)?;
    let mut out = Vec::with_capacity(z.len());
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(why)?;
        out.push(Item { name: f.name().replace('\\', "/").trim_end_matches('/').into(), size: f.size(), dir: f.is_dir(), locked: f.encrypted() });
    }
    Ok(out)
}

/// Isi satu file untuk pratinjau, paling banyak `cap` byte.
pub fn read(p: &Path, i: usize, item: &Item, cap: u64) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    if is_zip(p) {
        open(p)?.by_index(i).map_err(why)?.take(cap).read_to_end(&mut b).map_err(|_| "Isinya rusak, tidak bisa dibaca.")?;
    } else {
        // Nama di tar.exe dibaca sebagai pola, jadi tandanya dinetralkan.
        let pat: String = item.name.chars().flat_map(|c| if "*?[]\\".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
        let mut c = tar().arg("-xOf").arg(p).arg("--").arg(pat).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().map_err(|_| NO_TAR)?;
        let r = c.stdout.take().unwrap().take(cap).read_to_end(&mut b);
        let _ = c.kill();
        let _ = c.wait();
        r.map_err(|_| NO_TAR)?;
    }
    Ok(b)
}

/// Folder baru yang belum dipakai: "Foto", "Foto (1)", ...
pub fn free_dir(parent: &Path, archive: &Path) -> PathBuf {
    let n = archive.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let n = n.strip_suffix(".tar").unwrap_or(&n).trim_end_matches(['.', ' ']).to_string();
    let n = if n.is_empty() { "Hasil ekstrak".into() } else { n };
    let mut d = parent.join(&n);
    let mut k = 1;
    while std::fs::symlink_metadata(&d).is_ok() { d = parent.join(format!("{n} ({k})")); k += 1; }
    d
}

/// Tanda "dari internet" diteruskan ke hasil ekstrak, supaya peringatan keamanan Windows tetap muncul saat programnya dijalankan.
fn origin(p: &Path) -> Option<Vec<u8>> {
    if !cfg!(windows) { return None; }
    let mut s = p.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    std::fs::read(s).ok()
}
fn stamp(p: &Path, mark: &Option<Vec<u8>>) {
    if let Some(m) = mark {
        let mut s = p.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        let _ = std::fs::write(s, m);
    }
}

/// Ekstrak ke `dest`, folder baru yang belum ada. Mengembalikan jumlah file.
pub fn extract(p: &Path, only: Option<&HashSet<usize>>, dest: &Path, cancel: &AtomicBool, mut tell: impl FnMut(usize, usize)) -> Result<usize, String> {
    let items = list(p)?;
    let want = |i: usize| only.is_none_or(|s| s.contains(&i));
    let need: u64 = items.iter().enumerate().filter(|x| want(x.0)).map(|x| x.1.size).sum();
    let root = dest.parent().unwrap_or(dest);
    if let Some((free, _)) = crate::platform::space(root) {
        if need + (200 << 20) > free { return Err(format!("Ruangnya tidak cukup. Butuh {}, sisa {}.", crate::ui::human(need), crate::ui::human(free))); }
    }
    let io = |e: std::io::Error| crate::why::Cause::from_io(&e).text();
    std::fs::create_dir(dest).map_err(io)?;
    let mark = origin(p);
    let all = items.iter().enumerate().filter(|(i, x)| want(*i) && !x.dir).count();
    let mut done = 0;
    if !is_zip(p) {
        let mut c = tar().arg("-xf").arg(p).arg("-C").arg(dest).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|_| NO_TAR)?;
        let ok = loop {
            if cancel.load(Ordering::Relaxed) { let _ = c.kill(); let _ = c.wait(); return Err("Dihentikan. Yang sudah keluar tetap ada di foldernya.".into()); }
            match c.try_wait() { Ok(Some(s)) => break s.success(), Ok(None) => std::thread::sleep(std::time::Duration::from_millis(60)), Err(_) => break false }
        };
        for f in walkdir::WalkDir::new(dest).into_iter().flatten().filter(|f| f.file_type().is_file()) { stamp(f.path(), &mark); done += 1; }
        if done == 0 { let _ = std::fs::remove_dir(dest); }
        return if ok { Ok(done) } else if done > 0 { Err(format!("Cuma {done} file yang bisa dikeluarkan, sisanya rusak atau dikunci.")) } else { Err(NO_TAR.into()) };
    }
    let mut z = open(p)?;
    let mut bad = None;
    for i in (0..z.len()).filter(|i| want(*i)) {
        if cancel.load(Ordering::Relaxed) { return Err(format!("Dihentikan. {done} file sudah diekstrak.")); }
        let mut f = match z.by_index(i) { Ok(f) => f, Err(e) => { bad = Some(why(e)); continue } };
        let Some(rel) = safe(f.name()) else { bad = Some("Ada nama file yang tidak aman, jadi dilewati.".into()); continue };
        let to = dest.join(rel);
        if f.is_dir() { let _ = std::fs::create_dir_all(&to); continue; }
        // Tautan di dalam arsip tidak diikuti.
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) { continue; }
        let dir = to.parent().unwrap_or(dest);
        std::fs::create_dir_all(dir).map_err(io)?;
        let to = if to.exists() { crate::mover::free_name(dir, &to.file_name().unwrap_or_default().to_string_lossy()) } else { to };
        // Ukurannya dipegang sesuai yang tertulis, supaya arsip jebakan tidak memenuhi disk.
        let size = f.size();
        let r = std::fs::File::create_new(&to).and_then(|mut o| {
            let mut b = vec![0u8; 1 << 17];
            let mut n = 0u64;
            loop {
                if cancel.load(Ordering::Relaxed) { return Err(std::io::Error::other("stop")); }
                let k = f.read(&mut b)?;
                if k == 0 { break; }
                n += k as u64;
                if n > size { return Err(std::io::Error::other("lebih besar dari yang tertulis")); }
                o.write_all(&b[..k])?;
            }
            Ok(())
        });
        match r {
            Ok(()) => { stamp(&to, &mark); done += 1; if done % 8 == 0 || size > (8 << 20) { tell(done, all); } }
            Err(e) => {
                let _ = std::fs::remove_file(&to);
                if e.raw_os_error().is_some() { return Err(format!("{} {done} file sudah diekstrak.", io(e))); }
                bad = Some("Ada file yang rusak di dalam arsip, jadi dilewati.".into());
            }
        }
    }
    if done == 0 { let _ = std::fs::remove_dir(dest); }
    match bad { Some(b) if done == 0 => Err(b), Some(b) => Err(format!("{done} file diekstrak. {b}")), None => Ok(done) }
}

/// Jadikan ZIP. Folder ikut beserta isinya; gambar dan video tidak dipadatkan lagi karena percuma.
pub fn pack(list: &[PathBuf], to: &Path, cancel: &AtomicBool, mut tell: impl FnMut(usize, usize)) -> Result<usize, String> {
    let io = |e: std::io::Error| crate::why::Cause::from_io(&e).text();
    let mut all: Vec<(PathBuf, String)> = vec![];
    for p in list {
        let base = p.parent().unwrap_or(p);
        for e in walkdir::WalkDir::new(p).follow_links(false).into_iter().flatten().filter(|e| e.file_type().is_file()) {
            if let Ok(r) = e.path().strip_prefix(base) { all.push((e.path().into(), r.to_string_lossy().replace('\\', "/"))); }
        }
    }
    if all.is_empty() { return Err("Tidak ada file di dalamnya.".into()); }
    // Dibuat di luar: kalau namanya sudah dipakai, berhenti di sini dan file lama itu tidak disentuh.
    let out = std::fs::File::create_new(to).map_err(io)?;
    let run = || -> Result<usize, String> {
        let mut z = zip::ZipWriter::new(std::io::BufWriter::new(out));
        let n = all.len();
        for (i, (p, name)) in all.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) { return Err("Dihentikan".into()); }
            tell(i + 1, n);
            let mut f = std::fs::File::open(p).map_err(|e| format!("{}: {}", p.file_name().unwrap_or_default().to_string_lossy(), io(e)))?;
            let big = f.metadata().map_or(0, |m| m.len()) >= u32::MAX as u64;
            let e = crate::rules::ext_of(&name.to_lowercase()).to_string();
            let done = ["jpg", "jpeg", "png", "mp4", "mkv", "mov", "webm", "mp3", "m4a", "zip", "rar", "7z", "docx", "xlsx", "pptx", "heic", "webp"].contains(&e.as_str());
            let o = zip::write::SimpleFileOptions::default().large_file(big).compression_method(if done { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated });
            z.start_file(name.as_str(), o).map_err(|_| "ZIP-nya tidak bisa ditulis.")?;
            let mut b = vec![0u8; 1 << 17];
            loop {
                if cancel.load(Ordering::Relaxed) { return Err("Dihentikan".into()); }
                let k = f.read(&mut b).map_err(io)?;
                if k == 0 { break; }
                z.write_all(&b[..k]).map_err(io)?;
            }
        }
        z.finish().map_err(|_| "ZIP-nya tidak bisa diselesaikan.")?.flush().map_err(io)?;
        Ok(n)
    };
    let r = run();
    // ZIP setengah jadi tidak ditinggalkan.
    if r.is_err() { let _ = std::fs::remove_file(to); }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_bolak_balik() {
        let d = std::env::temp_dir().join(format!("rapiin_pk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("isi/dalam")).unwrap();
        std::fs::write(d.join("isi/dalam/a.txt"), "halo ".repeat(500)).unwrap();
        std::fs::write(d.join("isi/b.png"), "gambar").unwrap();
        let (z, stop) = (d.join("isi.zip"), AtomicBool::new(false));
        assert_eq!(pack(&[d.join("isi")], &z, &stop, |_, _| {}).unwrap(), 2);
        assert!(pack(&[d.join("isi")], &z, &stop, |_, _| {}).is_err());
        assert!(z.exists());
        let to = d.join("keluar");
        assert_eq!(extract(&z, None, &to, &stop, |_, _| {}).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(to.join("isi/dalam/a.txt")).unwrap(), "halo ".repeat(500));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn nama_jahat() {
        assert_eq!(safe("../../x.exe"), None);
        assert_eq!(safe("a\\..\\..\\x"), None);
        assert_eq!(safe("/etc/x").unwrap(), PathBuf::from("etc").join("x"));
        assert_eq!(safe("C:/Windows/x").unwrap(), PathBuf::from("C_").join("Windows").join("x"));
        assert_eq!(safe("a/CON.txt").unwrap(), PathBuf::from("a").join("_CON.txt"));
        assert_eq!(safe("foto/1.png:evil").unwrap(), PathBuf::from("foto").join("1.png_evil"));
    }
    #[test]
    fn zip_jahat_tidak_keluar() {
        let d = std::env::temp_dir().join(format!("rapiin_zip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("uji.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (n, t) in [("aman/a.txt", "isi"), ("../keluar.txt", "jahat"), ("aman/a.txt.", "dua")] { w.start_file(n, o).unwrap(); w.write_all(t.as_bytes()).unwrap(); }
        w.finish().unwrap();
        let to = free_dir(&d, &p);
        assert!(extract(&p, None, &to, &AtomicBool::new(false), |_, _| {}).is_err());
        assert_eq!(std::fs::read_to_string(to.join("aman/a.txt")).unwrap(), "isi");
        assert_eq!(std::fs::read_to_string(to.join("aman/a (1).txt")).unwrap(), "dua");
        assert!(!d.join("keluar.txt").exists());
        assert_eq!(free_dir(&d, &p), d.join("uji (1)"));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn baris_tar() {
        let i = parse("-rw-r--r--  0 0      0         1234 Dec 24 21:51 foto liburan/a b.jpg").unwrap();
        assert_eq!((i.name.as_str(), i.size, i.dir), ("foto liburan/a b.jpg", 1234, false));
    }
}
