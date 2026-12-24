//! Folder hasil unduhan atau hasil build di proyek kode, yang bisa dibuat ulang.

use crate::rules::{norm_path, system_dir, SysPaths};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Heavy {
    pub path: PathBuf,
    pub project: String,
    pub what: &'static str,
    /// Cara mengembalikannya
    pub fix: &'static str,
    pub size: u64,
    pub files: usize,
    /// APK atau AAB jadi di dalamnya, yang mungkin masih dibutuhkan
    pub apks: usize,
    pub touched: Option<SystemTime>,
    pub sel: bool,
    /// Alasan kalau tadi gagal dihapus
    pub why: Option<crate::why::Cause>,
}

/// Dikenali hanya kalau berkas penanda proyeknya ada di sebelahnya.
fn kind(dir: &Path) -> Option<(&'static str, &'static str)> {
    // Aplikasi di folder alat (mis. phpMyAdmin di XAMPP) butuh isinya; hanya proyek di htdocs/www yang dihitung.
    let n = norm_path(dir);
    let tool = n.split('/').nth(1).is_some_and(|p| crate::rules::TOOL_DIRS.contains(&p));
    if tool && !n.contains("/htdocs/") && !n.contains("/www/") {
        return None;
    }
    let name = dir.file_name()?.to_str()?.to_lowercase();
    let up = dir.parent()?;
    let has = |f: &str| up.join(f).is_file();
    Some(match name.as_str() {
        "node_modules" if has("package.json") => ("Paket Node.js", "npm install"),
        ".next" if has("package.json") => ("Hasil build Next.js", "npm run build"),
        "vendor" if has("composer.json") && has("composer.lock") => ("Paket Composer", "composer install"),
        "target" if has("Cargo.toml") => ("Hasil build Rust", "cargo build"),
        "build" | ".dart_tool" if has("pubspec.yaml") => ("Hasil build Flutter", "flutter pub get, lalu flutter run"),
        "build" | ".gradle" if has("build.gradle") || has("build.gradle.kts") => ("Hasil build Gradle", "build ulang di Android Studio"),
        "venv" | ".venv" if dir.join("pyvenv.cfg").is_file() && has("requirements.txt") => {
            ("Lingkungan Python", "python -m venv, lalu pip install -r requirements.txt")
        }
        _ => return None,
    })
}

/// Diperiksa lagi tepat sebelum dihapus.
pub fn still_safe(p: &Path, sys: &SysPaths) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
        && kind(p).is_some()
        && system_dir(&norm_path(p), sys).is_none()
        && std::fs::canonicalize(p).is_ok_and(|r| system_dir(&norm_path(&r), sys).is_none())
}

pub fn find(roots: &[String], sys: &SysPaths, cancel: &AtomicBool) -> Vec<Heavy> {
    let mut out: Vec<Heavy> = vec![];
    for root in roots {
        let mut it = walkdir::WalkDir::new(root).follow_links(false).follow_root_links(false).into_iter();
        while let Some(e) = it.next() {
            if cancel.load(Ordering::Relaxed) {
                return out;
            }
            let Ok(e) = e else { continue };
            if !e.file_type().is_dir() || e.depth() == 0 {
                continue;
            }
            let p = e.path();
            if system_dir(&norm_path(p), sys).is_some() {
                it.skip_current_dir();
                continue;
            }
            if let Some((what, fix)) = kind(p) {
                it.skip_current_dir();
                if out.iter().any(|h| h.path == p) {
                    continue;
                }
                let (mut size, mut files, mut apks) = (0, 0, 0);
                for f in walkdir::WalkDir::new(p).into_iter().flatten().filter(|f| f.file_type().is_file()) {
                    size += f.metadata().map_or(0, |m| m.len());
                    files += 1;
                    let n = f.file_name().to_string_lossy().to_lowercase();
                    // Salinan sementara Gradle di "intermediates" tidak dihitung.
                    let temp = f.path().components().any(|c| c.as_os_str() == "intermediates");
                    if !temp && (n.ends_with(".apk") || n.ends_with(".aab")) { apks += 1; }
                }
                let up = p.parent().unwrap_or(p);
                // Kapan proyeknya terakhir disentuh, tanpa menghitung folder yang mau dibuang.
                let touched = std::fs::read_dir(up).into_iter().flatten().flatten()
                    .filter(|x| x.path() != p).filter_map(|x| x.metadata().ok()?.modified().ok()).max();
                let project = up.file_name().unwrap_or_default().to_string_lossy().into_owned();
                out.push(Heavy { path: p.into(), project, what, fix, size, files, apks, touched, sel: false, why: None });
            } else if e.file_name().to_string_lossy().starts_with('.') || e.file_name() == "node_modules" {
                it.skip_current_dir();
            }
        }
    }
    out.retain(|h| h.size > 1 << 20);
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn only_rebuildable_folders() {
        let d = std::env::temp_dir().join(format!("rapiin_prj_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let put = |p: &str, n: usize| {
            let p = d.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, vec![1u8; n]).unwrap();
        };
        let big = 2 << 20;
        put("web/package.json", 2);
        put("web/node_modules/a/i.js", big);
        put("web/node_modules/a/node_modules/b/i.js", 10);
        put("app/pubspec.yaml", 2);
        put("app/build/x", big);
        put("app/build/app/outputs/flutter-apk/app-release.apk", 10);
        put("app/build/app/intermediates/app.apk", 10);
        put("foto/build/liburan.jpg", big); // bukan proyek
        put("lepas/node_modules/a", big); // tanpa package.json
        put("php/composer.json", 2);
        put("php/vendor/a", big); // tanpa composer.lock tidak dijamin bisa dipasang ulang
        let s = SysPaths { roots: vec![], home: "zz".into() };
        let v = find(&[d.to_string_lossy().into_owned()], &s, &AtomicBool::new(false));
        let mut names: Vec<_> = v.iter().map(|h| (h.project.as_str(), h.files)).collect();
        names.sort();
        assert_eq!(names, [("app", 3), ("web", 2)]);
        assert_eq!(v.iter().map(|h| h.apks).sum::<usize>(), 1);
        assert!(still_safe(&d.join("app/build"), &s));
        assert!(!still_safe(&d.join("foto/build"), &s));
        fs::remove_file(d.join("app/pubspec.yaml")).unwrap();
        assert!(!still_safe(&d.join("app/build"), &s));
        fs::remove_dir_all(&d).unwrap();
    }
}
