//! Pemindaian folder dan pencarian duplikat. Hanya membaca, tidak pernah mengubah file.

use crate::rules::*;
use std::collections::HashMap;
use std::fs::Metadata;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Entry {
    /// Folder dipakai bersama oleh semua file di dalamnya, supaya hemat memori.
    pub folder: Arc<Path>,
    pub name: Box<str>,
    pub size: u64,
    pub mtime: Option<SystemTime>,
    pub lock: Option<Lock>,
    /// Boleh dihapus, tapi pengguna perlu tahu ini.
    pub warn: Option<Arc<str>>,
    pub cat: Arc<str>,
    pub system_attr: bool,
    /// Isi file hanya ada di awan (OneDrive), belum diunduh.
    pub cloud: bool,
    pub in_project: bool,
    pub in_app: bool,
    pub sel: bool,
}

impl Entry {
    pub fn path(&self) -> PathBuf {
        self.folder.join(&*self.name)
    }
    /// Alamat ternormalisasi
    pub fn n(&self) -> String {
        norm_path(&self.path())
    }
    pub fn dir(&self) -> String {
        self.folder.to_string_lossy().into_owned()
    }
}

#[derive(Default, Clone, Copy)]
pub struct ScanStats {
    pub skipped_dirs: usize,
    pub errors: usize,
}

pub fn age_days(m: Option<SystemTime>) -> Option<i64> {
    m.and_then(|t| SystemTime::now().duration_since(t).ok()).map(|d| (d.as_secs() / 86400) as i64)
}

#[cfg(windows)]
pub fn attrs(m: &Metadata) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    let a = m.file_attributes();
    // SYSTEM; OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
    (a & 0x4 != 0, a & (0x1000 | 0x4_0000 | 0x40_0000) != 0)
}
#[cfg(not(windows))]
pub fn attrs(_: &Metadata) -> (bool, bool) {
    (false, false)
}

const MARKERS: &[&str] = &[
    ".git", "cargo.toml", "package.json", "composer.json", "pubspec.yaml", "build.gradle", "build.gradle.kts",
    "pom.xml", "pyproject.toml", "docker-compose.yml", "go.mod",
];
/// Folder umum: satu package.json nyasar di Downloads tidak boleh mengunci semuanya.
const COMMON: &[&str] = &[
    "downloads", "documents", "desktop", "pictures", "videos", "music", "unduhan", "dokumen", "onedrive",
];

/// (bagian proyek kode, bagian aplikasi terpasang), diwarisi dari folder di atasnya.
pub type Kind = (bool, bool);

pub fn folder_kind(dir: &Path, sys: &SysPaths, cache: &mut HashMap<PathBuf, Kind>) -> Kind {
    if let Some(v) = cache.get(dir) {
        return *v;
    }
    let mut v = dir.parent().map(|p| folder_kind(p, sys, cache)).unwrap_or_default();
    let n = norm_path(dir);
    let common = n == sys.home || COMMON.contains(&n.rsplit('/').next().unwrap_or(""));
    if !common && dir.parent().is_some() && v != (true, true) {
        let (mut exe, mut dll) = (false, false);
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            v.0 |= MARKERS.contains(&name.as_str());
            exe |= name.ends_with(".exe");
            dll |= name.ends_with(".dll");
        }
        v.1 |= exe && dll;
    }
    cache.insert(dir.to_path_buf(), v);
    v
}

pub fn classify(e: &mut Entry, cfg: &Config, sys: &SysPaths) {
    let n = e.n();
    let f = Facts { path: &n, system_attr: e.system_attr, in_project: e.in_project, in_app: e.in_app, age_days: age_days(e.mtime) };
    e.lock = check(&f, cfg, sys);
    e.warn = if e.lock.is_some() { None } else { caution(&f, cfg).map(|c| intern(&c.1)) };
    e.cat = intern(&category_of(&n, cfg));
}

/// Untuk banyak file sekaligus, dibagi ke beberapa inti prosesor.
pub fn classify_all(v: &mut [Entry], cfg: &Config, sys: &SysPaths) {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    let size = v.len().div_ceil(n).max(2000);
    std::thread::scope(|s| for part in v.chunks_mut(size) {
        s.spawn(move || part.iter_mut().for_each(|e| classify(e, cfg, sys)));
    });
}

fn skip_dir(p: &Path, sys: &SysPaths) -> bool {
    let name = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    name == "node_modules" || (name.len() > 1 && name.starts_with('.')) || system_dir(&norm_path(p), sys).is_some()
}

/// Satu file, misalnya hasil salin.
pub fn entry(p: &Path, cfg: &Config, sys: &SysPaths) -> Option<Entry> {
    let m = std::fs::symlink_metadata(p).ok().filter(|m| m.is_file())?;
    let dir = p.parent()?;
    let (system_attr, cloud) = attrs(&m);
    let (in_project, in_app) = folder_kind(dir, sys, &mut HashMap::new());
    let mut e = Entry { name: p.file_name()?.to_str()?.into(), folder: dir.into(), in_project, in_app, size: m.len(), mtime: m.modified().ok(), system_attr, cloud, lock: None, warn: None, cat: intern(""), sel: false };
    classify(&mut e, cfg, sys);
    Some(e)
}

pub fn scan(
    folders: &[String],
    cfg: &Config,
    sys: &SysPaths,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, u64),
) -> (Vec<Entry>, ScanStats) {
    let mut out: Vec<Entry> = vec![];
    let mut st = ScanStats::default();
    let mut cache = HashMap::new();
    let mut total = 0u64;
    // Folder yang sudah termasuk di folder lain tidak dipindai dua kali.
    let roots: Vec<(usize, String)> = folders.iter().map(|f| norm(f)).enumerate().collect();
    let mut last: Option<Arc<Path>> = None;
    for (i, root) in folders.iter().enumerate() {
        if roots.iter().any(|(k, r)| *k != i && inside(&roots[i].1, r) && (*r != roots[i].1 || *k < i)) {
            continue;
        }
        let root = PathBuf::from(root);
        if skip_dir(&root, sys) {
            st.skipped_dirs += 1;
            continue;
        }
        let mut it = walkdir::WalkDir::new(&root).follow_links(false).follow_root_links(false).into_iter();
        while let Some(r) = it.next() {
            if cancel.load(Ordering::Relaxed) {
                return (out, st);
            }
            let Ok(d) = r else {
                st.errors += 1;
                continue;
            };
            if d.file_type().is_dir() {
                if d.depth() > 0 && skip_dir(d.path(), sys) {
                    st.skipped_dirs += 1;
                    it.skip_current_dir();
                }
                continue;
            }
            if !d.file_type().is_file() {
                continue; // tautan tidak diikuti
            }
            let Ok(m) = d.metadata() else {
                st.errors += 1;
                continue;
            };
            let path = d.path().to_path_buf();
            let Some(name) = d.file_name().to_str() else {
                st.errors += 1;
                continue;
            };
            let (system_attr, cloud) = attrs(&m);
            if system_attr && matches!(ext_of(&name.to_lowercase()), "ini" | "db") {
                continue; // desktop.ini, thumbs.db
            }
            let parent = path.parent().unwrap_or(Path::new(""));
            let dir = match &last {
                Some(l) if **l == *parent => l.clone(),
                _ => Arc::from(parent),
            };
            last = Some(dir.clone());
            let (in_project, in_app) = folder_kind(&dir, sys, &mut cache);
            let mut e = Entry {
                name: name.into(),
                folder: dir,
                in_project, in_app,
                size: m.len(),
                mtime: m.modified().ok(),
                system_attr, cloud,
                lock: None,
                warn: None,
                cat: intern(""),
                sel: false,
            };
            classify(&mut e, cfg, sys);
            total += e.size;
            out.push(e);
            if out.len() % 200 == 0 {
                progress(out.len(), total);
            }
        }
    }
    out.shrink_to_fit();
    (out, st)
}

fn hash(p: &Path, limit: Option<u64>, cancel: &AtomicBool) -> Option<[u8; 32]> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut left = limit.unwrap_or(u64::MAX);
    while left > 0 {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let want = left.min(buf.len() as u64) as usize;
        let k = f.read(&mut buf[..want]).ok()?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        left -= k as u64;
    }
    Some(*h.finalize().as_bytes())
}

/// Kelompok file yang isinya sama persis (bukan sekadar nama atau ukuran).
pub fn duplicates(
    items: &[(PathBuf, String, u64)],
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize),
) -> Vec<Vec<String>> {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, x) in items.iter().enumerate() {
        if x.2 > 0 {
            by_size.entry(x.2).or_default().push(i);
        }
    }
    let groups: Vec<_> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    let all: usize = groups.iter().map(|g| g.1.len()).sum();
    let mut done = 0;
    let mut out: Vec<(u64, Vec<String>)> = vec![];
    for (size, g) in groups {
        let mut head: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
        for i in g {
            if let Some(h) = hash(&items[i].0, Some(65536), cancel) {
                head.entry(h).or_default().push(i);
            }
            done += 1;
            progress(done, all);
        }
        for g in head.into_values().filter(|v| v.len() > 1) {
            let mut full: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
            for i in g {
                if let Some(h) = hash(&items[i].0, None, cancel) {
                    full.entry(h).or_default().push(i);
                }
            }
            for v in full.into_values().filter(|v| v.len() > 1) {
                out.push((size * (v.len() as u64 - 1), v.into_iter().map(|i| items[i].1.clone()).collect()));
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|x| x.1).collect()
}

#[derive(Clone, Debug)]
pub struct Job {
    pub warn: Option<Arc<str>>,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: Option<SystemTime>,
}

/// Pemeriksaan terakhir sebelum satu file dihapus. Err berisi alasan file dilewati.
pub fn verify(j: &Job, cfg: &Config, sys: &SysPaths) -> Result<(), String> {
    verify_with(j, cfg, sys, &mut HashMap::new())
}

/// `cache` dipakai bersama satu rombongan, supaya folder berisi ribuan file tidak dibaca ulang untuk tiap file.
pub fn verify_with(j: &Job, cfg: &Config, sys: &SysPaths, cache: &mut HashMap<PathBuf, Kind>) -> Result<(), String> {
    let m = std::fs::symlink_metadata(&j.path).map_err(|_| "File sudah tidak ada".to_string())?;
    if !m.is_file() {
        return Err("Bukan file biasa".into());
    }
    if m.len() != j.size || m.modified().ok() != j.mtime {
        return Err("File berubah sejak dipindai, pindai ulang dulu".into());
    }
    let real = std::fs::canonicalize(&j.path).map_err(|_| "Alamat asli file tidak terbaca".to_string())?;
    for p in [&j.path, &real] {
        let n = norm_path(p);
        let (in_project, in_app) = p.parent().map(|d| folder_kind(d, sys, cache)).unwrap_or_default();
        let f = Facts {
            path: &n,
            system_attr: attrs(&m).0,
            in_project, in_app,
            age_days: age_days(j.mtime),
        };
        if let Some(l) = check(&f, cfg, sys) {
            return Err(format!("Dilindungi: {}", l.reason()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rapiin_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn sys() -> SysPaths {
        SysPaths { roots: vec![], home: "zz".into() }
    }

    #[test]
    fn scan_verify_and_duplicates() {
        let d = tmp("a");
        fs::create_dir_all(d.join("web/src")).unwrap();
        fs::create_dir_all(d.join(".rahasia")).unwrap();
        fs::create_dir_all(d.join("web/node_modules/x")).unwrap();
        for (p, c) in [
            ("a.txt", "sama"), ("b.txt", "sama"), ("c.txt", "beda"), ("web/package.json", "{}"),
            ("web/src/x.js", "1"), (".rahasia/k", "1"), ("web/node_modules/x/i.js", "1"), ("kosong1", ""), ("kosong2", ""),
        ] {
            fs::write(d.join(p), c).unwrap();
        }
        let (cfg, no) = (Config { lock_projects: true, ..Config::default() }, AtomicBool::new(false));
        let roots = [d.to_string_lossy().into_owned(), d.join("web").to_string_lossy().into_owned()];
        let (v, st) = scan(&roots, &cfg, &sys(), &no, |_, _| {});
        assert_eq!(v.len(), 7, "{v:#?}"); // folder tumpang tindih tidak dihitung dua kali
        assert!(st.skipped_dirs >= 2);
        let get = |s: &str| v.iter().find(|e| &*e.name == s).unwrap();
        assert!(get("x.js").lock.is_some());
        assert!(get("a.txt").lock.is_none());

        let items: Vec<_> = v.iter().map(|e| (e.path(), e.n(), e.size)).collect();
        let g = duplicates(&items, &no, |_, _| {});
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].len(), 2);

        let job = |e: &Entry| Job { warn: None, path: e.path(), size: e.size, mtime: e.mtime };
        assert!(verify(&job(get("a.txt")), &cfg, &sys()).is_ok());
        assert!(verify(&job(get("x.js")), &cfg, &sys()).is_err());
        let j = job(get("a.txt"));
        // aturan yang ditambah setelah pindai tetap berlaku
        let mut c2 = cfg.clone();
        c2.in_use_files.insert(get("a.txt").n());
        assert!(verify(&j, &c2, &sys()).is_err());
        fs::write(d.join("a.txt"), "isi baru").unwrap();
        assert!(verify(&j, &cfg, &sys()).is_err());
        fs::remove_dir_all(&d).unwrap();
        assert!(verify(&j, &cfg, &sys()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn link_into_protected_folder_is_refused() {
        let d = tmp("b");
        fs::create_dir_all(d.join("sistem")).unwrap();
        fs::write(d.join("sistem/x.txt"), "1").unwrap();
        std::os::unix::fs::symlink(d.join("sistem"), d.join("pintas")).unwrap();
        let p = d.join("pintas/x.txt");
        let m = fs::metadata(&p).unwrap();
        let real = fs::canonicalize(d.join("sistem")).unwrap();
        let s = SysPaths { roots: vec![norm_path(&real)], home: "zz".into() };
        assert!(verify(&Job { warn: None, path: p, size: m.len(), mtime: m.modified().ok() }, &Config::default(), &s).is_err());
        fs::remove_dir_all(&d).unwrap();
    }
}
