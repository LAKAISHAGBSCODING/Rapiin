//! Aturan perlindungan file. Semua keputusan "boleh dihapus atau tidak" ada di sini,
//! dan dipanggil dua kali: saat pindai, lalu sekali lagi tepat sebelum menghapus.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Aturan bawaan, tidak bisa dimatikan dari aplikasi.
    System(String),
    /// Aturan milik pengguna, bisa diubah di tab Aturan.
    User(String),
}

impl Lock {
    pub fn reason(&self) -> &str {
        match self {
            Lock::System(s) | Lock::User(s) => s,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Category {
    pub name: String,
    pub color: [u8; 3],
    /// Ekstensi tanpa titik, huruf kecil.
    pub exts: Vec<String>,
    /// Kata yang dicari di nama file.
    pub words: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub folders: Vec<String>,
    pub categories: Vec<Category>,
    /// path ternormalisasi -> nama kategori pilihan pengguna
    pub overrides: BTreeMap<String, String>,
    pub in_use_files: BTreeSet<String>,
    pub in_use_folders: BTreeSet<String>,
    pub keep_words: Vec<String>,
    pub keep_exts: Vec<String>,
    pub lock_projects: bool,
    /// Isi folder aplikasi terpasang, dan drive sistem di luar C:\Users.
    pub lock_apps: bool,
    pub lock_recent_days: u32,
    /// 0 = detail; 1, 2, 3 = thumbnail kecil, sedang, besar
    pub view: u8,
    pub sort: u8,
}

fn list(s: &str) -> Vec<String> {
    s.split_whitespace().map(|x| x.to_string()).collect()
}

impl Default for Config {
    fn default() -> Self {
        let cat = |name: &str, color, exts: &str| Category {
            name: name.into(),
            color,
            exts: list(exts),
            words: vec![],
        };
        Config {
            folders: vec![],
            categories: vec![
                cat("Dokumen", [47, 111, 208], "pdf doc docx xls xlsx csv ppt pptx txt md rtf odt ods odp epub"),
                cat("Foto", [214, 90, 49], "jpg jpeg png gif webp bmp heic tif tiff raw cr2 nef arw"),
                cat("Video", [142, 68, 173], "mp4 mkv mov avi webm m4v wmv flv 3gp"),
                cat("Audio", [22, 138, 120], "mp3 wav m4a aac flac ogg opus wma"),
                cat("Desain", [200, 52, 110], "psd ai svg fig afdesign afphoto afpub xd indd prproj aep drp"),
                cat("Kode", [72, 84, 104], "rs py js ts php java kt dart c cpp h cs go html css json sql ipynb sh yml yaml xml"),
                cat("Installer", [180, 120, 10], "exe msi msix appx apk iso"),
                cat("Arsip", [120, 94, 60], "zip rar 7z tar gz bz2 xz"),
            ],
            overrides: BTreeMap::new(),
            in_use_files: BTreeSet::new(),
            in_use_folders: BTreeSet::new(),
            keep_words: ["skripsi", "ijazah", "ktp", "kartu keluarga", "transkrip", "akta", "npwp", "password"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            keep_exts: list("kdbx key pem ppk pfx p12 jks keystore vdi vmdk vhdx vbox"),
            lock_projects: true,
            lock_apps: true,
            lock_recent_days: 0,
            view: 0,
            sort: 0,
        }
    }
}

pub const NO_CATEGORY: &str = "Lainnya";

/// Huruf kecil, pemisah "/", tanpa awalan \\?\ dan tanpa "/" di akhir.
pub fn norm(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    if let Some(r) = s.strip_prefix("//?/UNC/") {
        s = format!("//{r}");
    } else if let Some(r) = s.strip_prefix("//?/") {
        s = r.to_string();
    }
    let s = s.to_lowercase();
    let t = s.trim_end_matches('/');
    if t.is_empty() { s } else { t.to_string() }
}

pub fn norm_path(p: &Path) -> String {
    norm(&p.to_string_lossy())
}

/// `child` sama dengan `parent` atau ada di dalamnya (keduanya sudah dinormalisasi).
pub fn inside(child: &str, parent: &str) -> bool {
    !parent.is_empty()
        && (child == parent
            || child
                .strip_prefix(parent)
                .is_some_and(|r| parent.ends_with('/') || r.starts_with('/')))
}

/// Lokasi sistem yang ditentukan oleh Windows sendiri di komputer ini.
#[derive(Clone, Debug, Default)]
pub struct SysPaths {
    pub roots: Vec<String>,
    pub home: String,
}

impl SysPaths {
    pub fn detect() -> Self {
        let mut roots = vec![];
        for k in [
            "SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData",
            "APPDATA", "LOCALAPPDATA",
        ] {
            if let Ok(v) = std::env::var(k) {
                if v.len() > 3 {
                    roots.push(norm(&v));
                }
            }
        }
        if let Some(d) = std::env::current_exe().ok().as_deref() {
            roots.push(norm_path(d));
        }
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .map(|h| norm(&h))
            .unwrap_or_default();
        SysPaths { roots, home }
    }
}

const SYS_TOP: &[&str] = &[
    "windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "boot", "efi",
    "$recycle.bin", "system volume information", "perflogs", "msocache", "$winreagent", "$windows.~bt",
    "$windows.~ws", "config.msi", "documents and settings",
];
const SYS_EXT: &[&str] = &["sys", "dll", "drv", "efi", "ocx", "cpl", "mui", "cat"];

/// Folder sistem atau folder pengaturan aplikasi: tidak dipindai dan tidak bisa dihapus.
pub fn system_dir(n: &str, sys: &SysPaths) -> Option<String> {
    if let Some(r) = sys.roots.iter().find(|r| inside(n, r)) {
        let _ = r;
        return Some("Folder sistem / data aplikasi".into());
    }
    let parts: Vec<&str> = n.split('/').filter(|s| !s.is_empty()).collect();
    // "c:/windows/..." di drive mana pun
    if parts.len() >= 2 && parts[0].ends_with(':') {
        if SYS_TOP.contains(&parts[1]) {
            return Some("Folder sistem Windows".into());
        }
        if parts[1] == "users" && parts.get(3) == Some(&"appdata") {
            return Some("Data aplikasi (AppData)".into());
        }
    }
    None
}

fn hidden_config_dir(n: &str) -> bool {
    let mut parts: Vec<&str> = n.split('/').collect();
    parts.pop();
    parts.iter().any(|p| p.len() > 1 && p.starts_with('.') && *p != "..")
}

pub fn ext_of(n: &str) -> &str {
    let name = n.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(i) if i > 0 => &name[i + 1..],
        _ => "",
    }
}

fn has_word(name: &str, word: &str) -> bool {
    // Kata pendek (mis. "ktp") harus berdiri sendiri supaya tidak kena nama acak.
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return false;
    }
    if w.chars().count() > 4 {
        let flat = |s: &str| s.replace(['_', '-', '.'], " ");
        return flat(name).contains(&flat(&w));
    }
    name.split(|c: char| !c.is_alphanumeric())
        .any(|t| t == w || t.trim_matches(|c: char| c.is_ascii_digit()) == w)
}

pub struct Facts<'a> {
    /// path ternormalisasi
    pub path: &'a str,
    pub system_attr: bool,
    pub in_project: bool,
    /// di dalam folder aplikasi (ada .exe bersama .dll)
    pub in_app: bool,
    /// umur sejak terakhir diubah, dalam hari
    pub age_days: Option<i64>,
}

pub fn check(f: &Facts, cfg: &Config, sys: &SysPaths) -> Option<Lock> {
    let n = f.path;
    let s = |m: &str| Some(Lock::System(m.to_string()));
    if n.split('/').any(|p| p == "..") || n.is_empty() {
        return s("Alamat file tidak jelas");
    }
    if let Some(r) = system_dir(n, sys) {
        return Some(Lock::System(r));
    }
    let parts: Vec<&str> = n.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 2 && parts[0].ends_with(':') {
        return s("File di akar drive");
    }
    if f.system_attr {
        return s("Ditandai Windows sebagai file sistem");
    }
    if let Some((parent, _)) = n.rsplit_once('/') {
        if parent == sys.home {
            return s("File pengaturan di folder akun");
        }
    }
    if hidden_config_dir(n) {
        return s("Folder pengaturan aplikasi");
    }
    let ext = ext_of(n);
    if SYS_EXT.contains(&ext) {
        return s("Komponen program");
    }

    let u = |m: String| Some(Lock::User(m));
    if cfg.in_use_files.contains(n) {
        return u("Kamu tandai Dipakai".into());
    }
    if let Some(d) = cfg.in_use_folders.iter().find(|d| inside(n, d)) {
        return u(format!("Di folder Dipakai: {}", d.rsplit('/').next().unwrap_or(d)));
    }
    let name = parts.last().copied().unwrap_or("");
    if let Some(w) = cfg.keep_words.iter().find(|w| has_word(name, w)) {
        return u(format!("Nama mengandung \"{w}\""));
    }
    if cfg.keep_exts.iter().any(|e| e == ext) {
        return u(format!("Jenis .{ext} dilindungi"));
    }
    if cfg.lock_projects && f.in_project {
        return u("Bagian dari proyek kode".into());
    }
    if cfg.lock_apps {
        if f.in_app {
            return u("Bagian dari aplikasi terpasang".into());
        }
        let drive = sys.home.split('/').next().unwrap_or("");
        if drive.ends_with(':') && parts[0] == drive && parts.get(1) != Some(&"users") {
            return u("Di luar folder akunmu".into());
        }
    }
    if cfg.lock_recent_days > 0 {
        match f.age_days {
            Some(d) if d >= cfg.lock_recent_days as i64 => {}
            _ => return u(format!("Diubah kurang dari {} hari lalu", cfg.lock_recent_days)),
        }
    }
    None
}

pub fn category_of(n: &str, cfg: &Config) -> String {
    if let Some(c) = cfg.overrides.get(n) {
        if c == NO_CATEGORY || cfg.categories.iter().any(|x| &x.name == c) {
            return c.clone();
        }
    }
    let name = n.rsplit('/').next().unwrap_or("");
    // Kata kunci lebih spesifik daripada ekstensi, jadi diperiksa lebih dulu.
    if let Some(c) = cfg.categories.iter().find(|c| c.words.iter().any(|w| has_word(name, w))) {
        return c.name.clone();
    }
    let ext = ext_of(n);
    cfg.categories
        .iter()
        .find(|c| !ext.is_empty() && c.exts.iter().any(|e| e == ext))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| NO_CATEGORY.into())
}

/// "PDF, .docx xlsx" -> ["pdf","docx","xlsx"]
pub fn parse_exts(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|x| x.trim_start_matches(['.', '*']).to_lowercase())
        .filter(|x| !x.is_empty())
        .collect();
    let mut seen = BTreeSet::new();
    v.retain(|x| seen.insert(x.clone()));
    v
}

/// Kata dipisah koma, boleh mengandung spasi.
pub fn parse_words(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys() -> SysPaths {
        SysPaths {
            roots: vec![norm("C:\\Windows"), norm("C:\\Users\\Budi\\AppData\\Local")],
            home: norm("C:\\Users\\Budi"),
        }
    }
    fn lock(p: &str, cfg: &Config) -> Option<Lock> {
        let n = norm(p);
        check(&Facts { path: &n, system_attr: false, in_project: false, in_app: false, age_days: Some(100) }, cfg, &sys())
    }
    fn is_sys(p: &str) -> bool {
        matches!(lock(p, &Config::default()), Some(Lock::System(_)))
    }

    #[test]
    fn system_locations_are_hard_locked() {
        for p in [
            "C:\\Windows\\System32\\notepad.exe",
            "\\\\?\\C:\\WINDOWS\\explorer.exe",
            "c:/windows/win.ini",
            "C:\\Program Files\\App\\a.txt",
            "D:\\Program Files (x86)\\x.txt",
            "C:\\ProgramData\\x.txt",
            "C:\\Users\\Lain\\AppData\\Roaming\\x.json",
            "C:\\Users\\Budi\\AppData\\Roaming\\x.json",
            "C:\\pagefile.sys",
            "D:\\apa.txt",
            "C:\\Users\\Budi\\.gitconfig",
            "C:\\Users\\Budi\\NTUSER.DAT",
            "C:\\Users\\Budi\\.ssh\\id_rsa",
            "C:\\Users\\Budi\\Documents\\web\\.git\\config",
            "C:\\Users\\Budi\\Downloads\\tool\\lib.DLL",
            "C:\\Users\\Budi\\Downloads\\..\\..\\x.txt",
        ] {
            assert!(is_sys(p), "{p}");
        }
    }

    #[test]
    fn normal_files_are_free() {
        for p in [
            "C:\\Users\\Budi\\Downloads\\setup.exe",
            "C:\\Users\\Budi\\Downloads\\film.mp4",
            "C:\\Users\\Budi\\Documents\\windows\\catatan.txt",
            "D:\\Foto\\a.jpg",
        ] {
            assert_eq!(lock(p, &Config::default()), None, "{p}");
        }
    }

    #[test]
    fn user_config_cannot_unlock_system() {
        let cfg = Config {
            keep_words: vec![], keep_exts: vec![], lock_projects: false, lock_recent_days: 0, ..Config::default()
        };
        assert!(matches!(lock("C:\\Windows\\a.txt", &cfg), Some(Lock::System(_))));
        assert_eq!(lock("C:\\Users\\Budi\\Documents\\skripsi.docx", &cfg), None);
    }

    #[test]
    fn apps_and_outside_users() {
        let mut c = Config::default();
        assert!(matches!(lock("C:\\xampp\\php\\php.ini", &c), Some(Lock::User(_))));
        assert!(matches!(lock("C:\\WindowsKu\\a.txt", &c), Some(Lock::User(_))));
        let n = norm("D:\\Games\\x\\data.pak");
        let f = Facts { path: &n, system_attr: false, in_project: false, in_app: true, age_days: Some(9) };
        assert!(check(&f, &c, &sys()).is_some());
        c.lock_apps = false;
        assert!(check(&f, &c, &sys()).is_none());
        assert_eq!(lock("C:\\WindowsKu\\a.txt", &c), None);
    }

    #[test]
    fn user_rules() {
        let mut c = Config::default();
        let user = |p: &str, c: &Config| matches!(lock(p, c), Some(Lock::User(_)));
        assert!(user("C:\\Users\\Budi\\Documents\\Skripsi_BAB1.docx", &c));
        assert!(user("C:\\Users\\Budi\\Documents\\scan-KTP.jpg", &c));
        assert!(user("C:\\Users\\Budi\\Documents\\ktp2.jpg", &c));
        assert!(user("C:\\Users\\Budi\\Documents\\Kartu_Keluarga.pdf", &c));
        assert!(!user("C:\\Users\\Budi\\Documents\\xktpq.jpg", &c));
        assert!(user("C:\\Users\\Budi\\Documents\\sandi.kdbx", &c));
        c.in_use_folders.insert(norm("C:\\Users\\Budi\\Documents\\Kuliah\\"));
        assert!(user("C:\\Users\\Budi\\Documents\\kuliah\\a\\b.txt", &c));
        assert!(!user("C:\\Users\\Budi\\Documents\\kuliah2\\b.txt", &c));
        c.in_use_files.insert(norm("D:\\Foto\\A.jpg"));
        assert!(user("d:/foto/a.JPG", &c));
    }

    #[test]
    fn project_and_recent() {
        let mut c = Config::default();
        let n = norm("D:\\web\\index.php");
        let mut f = Facts { path: &n, system_attr: false, in_project: true, in_app: false, age_days: Some(2) };
        assert!(check(&f, &c, &sys()).is_some());
        c.lock_projects = false;
        assert!(check(&f, &c, &sys()).is_none());
        c.lock_recent_days = 7;
        assert!(check(&f, &c, &sys()).is_some());
        f.age_days = None; // tanggal tidak diketahui: tetap dikunci
        assert!(check(&f, &c, &sys()).is_some());
        f.age_days = Some(7);
        assert!(check(&f, &c, &sys()).is_none());
        f.system_attr = true;
        assert!(matches!(check(&f, &c, &sys()), Some(Lock::System(_))));
    }

    #[test]
    fn categories() {
        let mut c = Config::default();
        assert_eq!(category_of("d:/a/b.pdf", &c), "Dokumen");
        assert_eq!(category_of("d:/a/tanpaekstensi", &c), NO_CATEGORY);
        c.categories.push(Category { name: "Kuliah".into(), color: [0; 3], exts: vec![], words: vec!["tugas".into()] });
        assert_eq!(category_of("d:/a/tugas_imk.pdf", &c), "Kuliah");
        c.overrides.insert("d:/a/b.pdf".into(), "Kuliah".into());
        assert_eq!(category_of("d:/a/b.pdf", &c), "Kuliah");
        c.categories.pop(); // kategori dihapus: kembali ke aturan otomatis
        assert_eq!(category_of("d:/a/b.pdf", &c), "Dokumen");
        assert_eq!(parse_exts("PDF, .docx *.xlsx pdf"), ["pdf", "docx", "xlsx"]);
    }
}
