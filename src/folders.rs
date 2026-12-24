//! Menentukan folder mana yang ditampilkan saat menjelajah dari folder utama.

use crate::rules::{inside, norm_path};
use std::path::Path;

/// Titik awal untuk sebuah folder: folder akun, OneDrive di dalamnya, atau lokasi yang dipindai.
/// Yang tampil sebagai folder utama adalah folder satu tingkat di bawah titik ini.
fn start(n: &str, home: &str, roots: &[String]) -> String {
    if !home.is_empty() && inside(n, home) {
        let next = n[home.len()..].trim_start_matches('/').split('/').next().unwrap_or("");
        return if next.starts_with("onedrive") { format!("{home}/{next}") } else { home.into() };
    }
    let Some(r) = roots.iter().filter(|r| inside(n, r)).max_by_key(|r| r.len()) else { return String::new() };
    match r.rfind('/') {
        // "d:/foto" -> foldernya sendiri yang jadi folder utama
        Some(i) if i > 0 => r[..i].into(),
        Some(_) if r.len() > 1 => "/".into(),
        _ => r.clone(),
    }
}

/// Folder utama yang memuat `folder`; None kalau `folder` persis di titik awalnya.
pub fn top<'a>(folder: &'a Path, home: &str, roots: &[String]) -> Option<&'a Path> {
    let base = start(&norm_path(folder), home, roots);
    let mut last = None;
    for a in folder.ancestors() {
        if norm_path(a) == base {
            return last;
        }
        last = Some(a);
    }
    Some(folder)
}

/// Subfolder langsung dari `parent` yang memuat `folder`; None kalau `folder` adalah `parent`.
pub fn child<'a>(folder: &'a Path, parent: &Path) -> Option<&'a Path> {
    let mut last = None;
    for a in folder.ancestors() {
        if a == parent {
            return last;
        }
        last = Some(a);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn main_folders() {
        let t = |f: &str, home: &str, roots: &[&str]| {
            let r: Vec<String> = roots.iter().map(|s| s.to_string()).collect();
            top(Path::new(f), home, &r).map(|p| p.to_string_lossy().into_owned())
        };
        let all = ["/"];
        assert_eq!(t("/users/budi/Videos/Lomba/Final", "/users/budi", &all).unwrap(), "/users/budi/Videos");
        assert_eq!(t("/users/budi/Videos", "/users/budi", &all).unwrap(), "/users/budi/Videos");
        assert_eq!(t("/users/budi/OneDrive - Kampus/Dokumen/a", "/users/budi", &all).unwrap(), "/users/budi/OneDrive - Kampus/Dokumen");
        assert_eq!(t("/users/budi", "/users/budi", &all), None);
        assert_eq!(t("/xampp/htdocs/a", "/users/budi", &all).unwrap(), "/xampp");
        assert_eq!(t("/data/foto/2024/jan", "/users/budi", &["/data/foto"]).unwrap(), "/data/foto");
        assert_eq!(t("/data/foto", "/users/budi", &["/data/foto"]).unwrap(), "/data/foto");
        // nama mirip tidak dianggap folder akun
        assert_eq!(t("/users/budi2/x", "/users/budi", &all).unwrap(), "/users");
    }
    #[test]
    fn children() {
        let c = |f: &str, p: &str| child(Path::new(f), Path::new(p)).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(c("/a/b/c/d", "/a/b").unwrap(), "/a/b/c");
        assert_eq!(c("/a/b", "/a/b"), None);
    }
}
