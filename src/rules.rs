//! Aturan perlindungan file. Semua keputusan "boleh dihapus atau tidak" ada di sini,
//! dan dipanggil dua kali: saat pindai, lalu sekali lagi tepat sebelum menghapus.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Aturan bawaan, tidak bisa dimatikan dari aplikasi.
    System(Arc<str>),
    /// Aturan milik pengguna, bisa diubah di tab Aturan.
    User(Arc<str>),
}

/// Alasan dan nama kategori yang sama dipakai ribuan file, jadi cukup disimpan sekali.
pub fn intern(s: &str) -> Arc<str> {
    thread_local!(static T: std::cell::RefCell<std::collections::HashSet<Arc<str>>> = Default::default());
    T.with_borrow_mut(|t| match t.get(s) {
        Some(a) => a.clone(),
        None => {
            let a: Arc<str> = s.into();
            t.insert(a.clone());
            a
        }
    })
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

fn labels() -> Vec<(String, [u8; 3])> {
    [("Kuliah", [10, 132, 255]), ("Konten", [175, 82, 222]), ("Penting", [255, 69, 58])].map(|(n, c)| (n.to_string(), c)).into()
}

/// Satu tab: folder, kategori, pencarian, dan urutannya sendiri.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    /// Tab ini milik HP dengan nama ini
    pub phone: Option<String>,
    /// Tab baru yang belum dibawa ke mana-mana
    pub home: bool,
    pub inside: Vec<String>,
    pub cat: Option<String>,
    /// Pencarian, saran, dan status hanya diingat selama Rapiin terbuka.
    #[serde(skip)]
    pub search: String,
    #[serde(skip)]
    pub tip: Option<usize>,
    #[serde(skip)]
    pub label: Option<String>,
    #[serde(skip)]
    pub show: u8,
    #[serde(skip)]
    pub id: u64,
    pub view: u8,
    pub sort: u8,
    pub by_folder: bool,
    pub flat: bool,
    pub min_mb: f32,
    pub min_age: u32,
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
    /// Tiga pilihan ini mati secara bawaan: file-nya cuma diberi peringatan, tidak dikunci.
    pub lock_projects: bool,
    pub lock_apps: bool,
    pub lock_docs: bool,
    /// Versi aturan; 0 kalau pengaturan berasal dari versi lama.
    #[serde(default)]
    pub rules_v: u8,
    pub lock_recent_days: u32,
    /// 0 = detail; 1, 2, 3 = thumbnail kecil, sedang, besar
    pub view: u8,
    pub sort: u8,
    /// Tampilkan folder dulu, baru isinya
    pub by_folder: bool,
    /// Langsung ke folder tempat filenya, tanpa lewat folder utama
    pub flat: bool,
    /// Label warna: nama dan warnanya
    #[serde(default = "labels")]
    pub labels: Vec<(String, [u8; 3])>,
    /// Alamat ternormalisasi -> label yang dipasang
    #[serde(default)]
    pub tagged: BTreeMap<String, Vec<String>>,
    /// Cari juga di dalam isi dokumen
    #[serde(default)]
    pub deep: bool,
    /// Rapikan Downloads tiap Rapiin dibuka
    #[serde(default)]
    pub auto_tidy: bool,
    /// Folder yang disematkan di menu kiri
    #[serde(default)]
    pub pins: Vec<String>,
    #[serde(default)]
    pub pins_ready: bool,
    /// Tombol Semua / Folder utama / Folder langsung di atas daftar
    #[serde(default)]
    pub mode_bar: bool,
    /// Tab yang terbuka, supaya kembali seperti semula saat Rapiin dibuka lagi
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
    #[serde(default)]
    pub tab_on: usize,
    /// 0 = terang, 1 = gelap, 2 = ikut Windows
    pub theme: u8,
    /// Ingatkan kalau sisa ruang drive di bawah sekian persen
    pub low_pct: u32,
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
                cat("Dokumen", [0, 122, 255], "pdf doc docx xls xlsx csv ppt pptx txt md rtf odt ods odp epub"),
                cat("Foto", [255, 149, 0], "jpg jpeg png gif webp bmp heic tif tiff raw cr2 nef arw"),
                cat("Video", [175, 82, 222], "mp4 mkv mov avi webm m4v wmv flv 3gp"),
                cat("Audio", [255, 45, 85], "mp3 wav m4a aac flac ogg opus wma"),
                cat("Desain", [88, 86, 214], "psd ai svg fig afdesign afphoto afpub xd indd prproj aep drp"),
                cat("Kode", [48, 176, 199], "rs py js ts php java kt dart c cpp h cs go html css json sql ipynb sh yml yaml xml"),
                cat("Installer", [52, 199, 89], "exe msi msix appx apk iso"),
                cat("Arsip", [162, 132, 94], "zip rar 7z tar gz bz2 xz"),
            ],
            overrides: BTreeMap::new(),
            in_use_files: BTreeSet::new(),
            in_use_folders: BTreeSet::new(),
            keep_words: ["skripsi", "ijazah", "ktp", "kartu keluarga", "transkrip", "akta", "npwp", "password"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            keep_exts: list("kdbx key pem ppk pfx p12 jks keystore vdi vmdk vhdx vbox"),
            lock_projects: false,
            lock_apps: false,
            lock_docs: false,
            rules_v: RULES_V,
            lock_recent_days: 0,
            view: 0,
            sort: 0,
            by_folder: false,
            flat: false,
            theme: 0,
            labels: labels(),
            tagged: BTreeMap::new(),
            deep: false,
            auto_tidy: false,
            pins: vec![],
            pins_ready: false,
            mode_bar: false,
            tabs: vec![],
            tab_on: 0,
            low_pct: 10,
        }
    }
}

pub const RULES_V: u8 = 2;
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
const SYS_EXT: &[&str] = &["sys", "drv", "efi"];
/// Folder alat yang lazim dipasang langsung di akar drive.
pub const TOOL_DIRS: &[&str] = &["xampp", "laragon", "wamp", "wamp64", "msys64", "mingw", "mingw64", "flutter", "android", "composer", "nodejs", "tools"];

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

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { App, Project, Doc }

/// Hal yang perlu diketahui sebelum menghapus. Tidak mengunci, kecuali diminta di tab Aturan.
pub fn caution(f: &Facts, cfg: &Config) -> Option<(Kind, String)> {
    let parts: Vec<&str> = f.path.split('/').filter(|p| !p.is_empty()).collect();
    let name = parts.last().copied().unwrap_or("");
    if let Some(w) = cfg.keep_words.iter().find(|w| has_word(name, w)) {
        return Some((Kind::Doc, format!("Mungkin penting: \"{w}\"")));
    }
    let ext = ext_of(f.path);
    if cfg.keep_exts.iter().any(|e| e == ext) {
        return Some((Kind::Doc, format!("Mungkin penting: .{ext}")));
    }
    let tool = parts.len() > 2 && parts[0].ends_with(':') && (TOOL_DIRS.contains(&parts[1]) || parts[1].starts_with("python"));
    if f.in_app || tool || ext == "dll" {
        return Some((Kind::App, "Bagian dari aplikasi".into()));
    }
    f.in_project.then(|| (Kind::Project, "Bagian dari proyek kode".into()))
}

pub fn check(f: &Facts, cfg: &Config, sys: &SysPaths) -> Option<Lock> {
    let n = f.path;
    let s = |m: &str| Some(Lock::System(intern(m)));
    if n.split('/').any(|p| p == "..") || n.is_empty() {
        return s("Alamat file tidak jelas");
    }
    if let Some(r) = system_dir(n, sys) {
        return Some(Lock::System(intern(&r)));
    }
    let parts: Vec<&str> = n.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 2 && parts[0].ends_with(':') && (parts[1].starts_with("boot") || parts[1].starts_with("dumpstack")) {
        return s("File untuk menyalakan Windows");
    }
    if f.system_attr {
        return s("Ditandai Windows sebagai file sistem");
    }
    if let Some((parent, _)) = n.rsplit_once('/') {
        let name = parts.last().copied().unwrap_or("");
        if parent == sys.home && (name.starts_with('.') || name.starts_with("ntuser")) {
            return s("File pengaturan akun Windows");
        }
    }
    if hidden_config_dir(n) {
        return s("Folder pengaturan aplikasi");
    }
    let ext = ext_of(n);
    if SYS_EXT.contains(&ext) {
        return s("Driver atau file sistem");
    }

    let u = |m: String| Some(Lock::User(intern(&m)));
    if cfg.in_use_files.contains(n) {
        return u("Kamu tandai Dipakai".into());
    }
    if let Some(d) = cfg.in_use_folders.iter().find(|d| inside(n, d)) {
        return u(format!("Di folder Dipakai: {}", d.rsplit('/').next().unwrap_or(d)));
    }
    if let Some((kind, m)) = caution(f, cfg) {
        let on = match kind { Kind::App => cfg.lock_apps, Kind::Project => cfg.lock_projects, Kind::Doc => cfg.lock_docs };
        if on {
            return Some(Lock::User(intern(&m)));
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

fn is_media(ext: &str) -> bool {
    matches!(ext, "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "3gp" | "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "tif" | "tiff" | "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "opus" | "wma")
}

/// Akhiran .ts dipakai kode TypeScript dan juga video. Kode tidak pernah sebesar ini.
pub fn film_ts(n: &str, size: u64) -> bool { size > 1 << 20 && ext_of(n) == "ts" && !n.ends_with(".d.ts") }

pub fn category_of(n: &str, cfg: &Config) -> String {
    // Video, foto, dan lagu tidak pernah jadi Kode, di mana pun ditaruh dan apa pun namanya.
    let media = |c: &str| c == "Kode" && is_media(ext_of(n));
    if let Some(c) = cfg.overrides.get(n).filter(|c| !media(c)) {
        if c == NO_CATEGORY || cfg.categories.iter().any(|x| &x.name == c) {
            return c.clone();
        }
    }
    let name = n.rsplit('/').next().unwrap_or("");
    // Kata kunci lebih spesifik daripada ekstensi, jadi diperiksa lebih dulu.
    if let Some(c) = cfg.categories.iter().find(|c| !media(&c.name) && c.words.iter().any(|w| has_word(name, w))) {
        return c.name.clone();
    }
    let ext = ext_of(n);
    cfg.categories
        .iter()
        .find(|c| !ext.is_empty() && !media(&c.name) && c.exts.iter().any(|e| e == ext))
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
    fn video_di_folder_kode_tetap_video() {
        let mut c = Config::default();
        let p = "c:/kuliah/coding/python/project cyber security/file/latihan.mp4";
        assert_eq!(category_of(p, &c), "Video");
        c.overrides.insert(p.into(), "Kode".into());
        c.categories.iter_mut().find(|x| x.name == "Kode").unwrap().words.push("latihan".into());
        assert_eq!(category_of(p, &c), "Video");
        assert_eq!(category_of("c:/a/latihan.py", &c), "Kode");
        assert!(film_ts("c:/a/rekaman.ts", 37 << 20) && !film_ts("c:/a/app.ts", 40_000));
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
            "C:\\Users\\Budi\\.gitconfig",
            "C:\\Users\\Budi\\NTUSER.DAT",
            "C:\\Users\\Budi\\.ssh\\id_rsa",
            "C:\\Users\\Budi\\Documents\\web\\.git\\config",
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
            "D:\\apa.txt",
            "C:\\lab\\PNET_4.2.10.ova",
            "C:\\Users\\Budi\\web\\storage\\logs\\laravel.log",
            "C:\\Users\\Budi\\Downloads\\tool\\lib.DLL",
            "C:\\Users\\Budi\\Documents\\scan-ktp.jpg",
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
    fn cautions_warn_but_do_not_lock() {
        let mut c = Config::default();
        let n = norm("D:\\Games\\x\\data.pak");
        let f = Facts { path: &n, system_attr: false, in_project: false, in_app: true, age_days: Some(9) };
        assert_eq!(check(&f, &c, &sys()), None);
        assert_eq!(caution(&f, &c).unwrap().0, Kind::App);
        c.lock_apps = true;
        assert!(matches!(check(&f, &c, &sys()), Some(Lock::User(_))));
        let n = norm("C:\\xampp\\mysql\\data\\ibdata1");
        assert!(caution(&Facts { path: &n, in_app: false, ..f }, &c).is_some());
        let n = norm("C:\\lab\\PNET_4.2.10.ova");
        assert!(caution(&Facts { path: &n, in_app: false, ..f }, &c).is_none());
    }

    #[test]
    fn old_settings_are_recognised() {
        let c: Config = serde_json::from_str(r#"{"lock_projects":true}"#).unwrap();
        assert_eq!(c.rules_v, 0);
    }

    #[test]
    fn user_rules() {
        let mut c = Config { lock_docs: true, ..Config::default() };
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
        let mut c = Config { lock_projects: true, ..Config::default() };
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
