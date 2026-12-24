//! Pembersih cache dan file sementara. Hanya menyentuh lokasi dalam daftar tetap di bawah,
//! yang isinya dibuat ulang sendiri oleh Windows atau aplikasinya.

use crate::rules::{inside, norm_path};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Root {
    pub path: PathBuf,
    /// Aplikasi pemiliknya; kalau sedang jalan, lokasi ini dilewati.
    pub app: Option<&'static str>,
}

pub struct Group {
    pub title: &'static str,
    pub about: &'static str,
    /// Umur minimum dalam hari
    pub age: u64,
    pub roots: Vec<Root>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub files: usize,
    pub bytes: u64,
    pub skipped: usize,
}

/// `local` = AppData\Local milik pengguna
pub fn groups(local: &Path) -> Vec<Group> {
    let plain = |v: &[&str]| -> Vec<Root> { v.iter().map(|p| Root { path: join(local, p), app: None }).collect() };
    let mut web = vec![];
    for (dir, app) in [
        ("Google/Chrome/User Data", "chrome"),
        ("Microsoft/Edge/User Data", "msedge"),
        ("BraveSoftware/Brave-Browser/User Data", "brave"),
    ] {
        for e in std::fs::read_dir(join(local, dir)).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n == "Default" || n.starts_with("Profile ") {
                for c in ["Cache/Cache_Data", "Code Cache", "GPUCache"] {
                    web.push(Root { path: join(&e.path(), c), app: Some(app) });
                }
            }
        }
    }
    vec![
        Group {
            title: "File sementara",
            about: "Isi folder Temp yang sudah lebih dari 7 hari.",
            age: 7,
            roots: plain(&["Temp"]),
        },
        Group {
            title: "Cache browser",
            about: "Chrome, Edge, dan Brave. Login, riwayat, dan kata sandi tidak tersentuh. Tutup browsernya dulu.",
            age: 0,
            roots: web,
        },
        Group {
            title: "Cache npm, pip, dan Composer",
            about: "Paket yang pernah diunduh. Akan diunduh lagi kalau dibutuhkan.",
            age: 0,
            roots: plain(&["npm-cache/_cacache", "pip/Cache", "Composer/files", "Composer/repo"]),
        },
        Group {
            title: "Laporan error dan cache grafis",
            about: "Catatan aplikasi yang macet dan cache kartu grafis, lebih dari 7 hari.",
            age: 7,
            roots: plain(&["CrashDumps", "Microsoft/Windows/WER/ReportArchive", "Microsoft/Windows/WER/ReportQueue", "D3DSCache", "NVIDIA/DXCache"]),
        },
    ]
}

fn join(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, x| p.join(x))
}

/// Jalankan `f` untuk setiap file yang memenuhi syarat.
fn walk(g: &Group, running: &[String], mut f: impl FnMut(&Path, u64) -> bool) -> Sum {
    let mut s = Sum::default();
    for r in &g.roots {
        if r.app.is_some_and(|a| running.iter().any(|x| x == a)) {
            continue;
        }
        // Lokasi yang ternyata tautan ke tempat lain tidak disentuh.
        let is_link = std::fs::symlink_metadata(&r.path).map_or(true, |m| !m.is_dir());
        let (Ok(real), false) = (std::fs::canonicalize(&r.path), is_link) else { continue };
        let real = norm_path(&real);
        for e in walkdir::WalkDir::new(&r.path).follow_links(false).follow_root_links(false).into_iter().flatten() {
            if !e.file_type().is_file() {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            let old = |t: std::io::Result<SystemTime>| {
                t.ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|d| d.as_secs() >= g.age * 86400)
            };
            // Tanggal ubah dan tanggal dibuat dua-duanya harus cukup lama.
            if g.age > 0 && !(old(m.modified()) && m.created().map_or(true, |t| old(Ok(t)))) {
                continue;
            }
            if !std::fs::canonicalize(e.path()).is_ok_and(|p| inside(&norm_path(&p), &real)) {
                continue;
            }
            if f(e.path(), m.len()) {
                s.files += 1;
                s.bytes += m.len();
            } else {
                s.skipped += 1;
            }
        }
    }
    s
}

pub fn measure(g: &Group) -> Sum {
    walk(g, &[], |_, _| true)
}

/// Menghapus permanen. File yang sedang dipakai aplikasi lain ditolak Windows dan dilewati.
pub fn clean(g: &Group, running: &[String]) -> Sum {
    walk(g, running, |p, _| std::fs::remove_file(p).is_ok())
}

pub fn running() -> Vec<String> {
    use sysinfo::*;
    let mut s = System::new();
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    s.processes().values().map(|p| p.name().to_string_lossy().to_lowercase().trim_end_matches(".exe").to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_listed_places_are_cleaned() {
        let d = std::env::temp_dir().join(format!("rapiin_junk_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let put = |p: &str| {
            let p = join(&d, p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "12345").unwrap();
            p
        };
        let chrome = "Google/Chrome/User Data/Default";
        let cache = put(&format!("{chrome}/Cache/Cache_Data/f_1"));
        let login = put(&format!("{chrome}/Login Data"));
        let cookies = put(&format!("{chrome}/Network/Cookies"));
        let pip = put("pip/Cache/x");
        let temp_new = put("Temp/baru.tmp");
        let other = put("AplikasiLain/data.db");
        let g = groups(&d);
        assert_eq!(measure(&g[1]), Sum { files: 1, bytes: 5, skipped: 0 });
        assert_eq!(clean(&g[1], &["chrome".into()]).files, 0); // browser masih jalan
        assert!(cache.exists());
        for x in &g {
            clean(x, &[]);
        }
        assert!(!cache.exists() && !pip.exists());
        assert!(login.exists() && cookies.exists() && other.exists());
        assert!(temp_new.exists(), "file Temp yang masih baru dibiarkan");
        fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let d = std::env::temp_dir().join(format!("rapiin_junk2_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("penting")).unwrap();
        fs::create_dir_all(d.join("local/pip/Cache")).unwrap();
        fs::create_dir_all(d.join("local/npm-cache")).unwrap();
        fs::write(d.join("penting/a"), "1").unwrap();
        std::os::unix::fs::symlink(d.join("penting"), d.join("local/pip/Cache/l")).unwrap();
        std::os::unix::fs::symlink(d.join("penting"), d.join("local/npm-cache/_cacache")).unwrap();
        for g in groups(&d.join("local")) {
            clean(&g, &[]);
        }
        assert!(d.join("penting/a").exists());
        fs::remove_dir_all(&d).unwrap();
    }
}
