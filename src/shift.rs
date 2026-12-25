//! Memindah dan menyalin file atau folder utuh. Tidak pernah menimpa yang sudah ada.

use crate::mover;
use crate::rules::{norm_path, system_dir, SysPaths};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// "Foto", "Foto (1)", ... Titik di nama folder tidak dianggap akhiran.
pub fn free_folder(dir: &Path, name: &str) -> PathBuf {
    let mut to = dir.join(name);
    let mut k = 1;
    while std::fs::symlink_metadata(&to).is_ok() { to = dir.join(format!("{name} ({k})")); k += 1; }
    to
}

/// Folder yang tidak boleh dipindah atau diganti namanya karena Windows dan aplikasi bergantung padanya.
pub fn fixed(p: &Path, sys: &SysPaths) -> Option<&'static str> {
    let n = norm_path(p);
    if p.file_name().is_none() { return Some("Drive tidak bisa dipindah."); }
    if system_dir(&n, sys).is_some() || sys.home == n || sys.home.starts_with(&format!("{n}/")) { return Some("Ini folder sistem, jadi tidak boleh dipindah."); }
    let base = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"];
    if base.iter().any(|k| crate::platform::known(k).is_some_and(|q| { let q = norm_path(&q); q == n || q.starts_with(&format!("{n}/")) })) { return Some("Ini folder bawaan Windows, jadi tidak boleh dipindah. Isinya boleh."); }
    None
}

fn within(inner: &Path, outer: &Path) -> bool {
    let (a, b) = (norm_path(inner), norm_path(outer));
    a == b || a.starts_with(&format!("{b}/"))
}

pub fn move_any(from: &Path, dir: &Path, sys: &SysPaths) -> Result<PathBuf, String> {
    if !from.is_dir() { return mover::move_file(from, dir); }
    if let Some(e) = fixed(from, sys) { return Err(e.into()); }
    if within(dir, from) { return Err("Folder tidak bisa dimasukkan ke dalam dirinya sendiri.".into()); }
    if from.parent().is_some_and(|p| norm_path(p) == norm_path(dir)) { return Err("Sudah ada di folder itu".into()); }
    let to = free_folder(dir, from.file_name().and_then(|n| n.to_str()).ok_or("Nama folder tidak terbaca")?);
    std::fs::rename(from, &to).map_err(|e| match e.raw_os_error() {
        Some(17) if cfg!(windows) => "Folder ke drive lain belum bisa dipindah langsung. Salin dulu, lalu hapus yang lama.".into(),
        _ => crate::platform::in_use(from).unwrap_or_else(|| crate::why::Cause::from_io(&e)).text(),
    })?;
    Ok(to)
}

pub fn copy_any(from: &Path, dir: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
    if !from.is_dir() { return mover::copy_file(from, dir); }
    if within(dir, from) { return Err("Folder tidak bisa disalin ke dalam dirinya sendiri.".into()); }
    let to = free_folder(dir, from.file_name().and_then(|n| n.to_str()).ok_or("Nama folder tidak terbaca")?);
    let io = |e: std::io::Error| crate::why::Cause::from_io(&e).text();
    std::fs::create_dir(&to).map_err(io)?;
    let mut bad = 0;
    for e in walkdir::WalkDir::new(from).min_depth(1).follow_links(false) {
        if cancel.load(Ordering::Relaxed) { return Err("Dihentikan, sebagian sudah tersalin".into()); }
        let Ok(e) = e else { bad += 1; continue };
        let Ok(rel) = e.path().strip_prefix(from) else { continue };
        let q = to.join(rel);
        if e.file_type().is_dir() { if std::fs::create_dir_all(&q).is_err() { bad += 1; } }
        else if e.file_type().is_file() && std::fs::copy(e.path(), &q).is_err() { let _ = std::fs::remove_file(&q); bad += 1; }
    }
    if bad > 0 { Err(format!("{bad} file di dalamnya tidak bisa disalin")) } else { Ok(to) }
}

/// Jumlah ukuran file di dalam daftar ini.
pub fn weight(v: &[PathBuf]) -> u64 {
    v.iter().map(|p| if p.is_dir() { walkdir::WalkDir::new(p).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum() } else { p.metadata().map_or(0, |m| m.len()) }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn folder_utuh() {
        let d = std::env::temp_dir().join(format!("rapiin_sh_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/v1.2/dalam")).unwrap();
        fs::create_dir_all(d.join("b/v1.2")).unwrap();
        fs::write(d.join("a/v1.2/dalam/x.txt"), "isi").unwrap();
        let sys = SysPaths::detect();
        let stop = AtomicBool::new(false);
        let c = copy_any(&d.join("a/v1.2"), &d.join("b"), &stop).unwrap();
        assert_eq!(c, d.join("b/v1.2 (1)"));
        assert_eq!(fs::read_to_string(c.join("dalam/x.txt")).unwrap(), "isi");
        assert!(move_any(&d.join("a"), &d.join("a/v1.2"), &sys).is_err());
        assert!(copy_any(&d.join("a"), &d.join("a/v1.2/dalam"), &stop).is_err());
        assert!(move_any(&d.join("a/v1.2"), &d.join("a"), &sys).is_err());
        let m = move_any(&d.join("a/v1.2"), &d.join("b"), &sys).unwrap();
        assert_eq!(m, d.join("b/v1.2 (2)"));
        assert!(!d.join("a/v1.2").exists() && m.join("dalam/x.txt").exists());
        fs::remove_dir_all(&d).unwrap();
    }
}
