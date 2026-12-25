//! Memindahkan file. Ke drive lain: disalin, isinya dibandingkan, baru yang lama dihapus.

use std::io::Read;
use std::path::{Path, PathBuf};

/// Nama yang belum dipakai di folder tujuan: "a.txt", "a (1).txt", ...
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut to = dir.join(name);
    let mut k = 1;
    while std::fs::symlink_metadata(&to).is_ok() {
        to = dir.join(format!("{stem} ({k}){ext}"));
        k += 1;
    }
    to
}

fn digest(p: &Path) -> std::io::Result<blake3::Hash> {
    let mut f = std::fs::File::open(p)?;
    let mut h = blake3::Hasher::new();
    let mut b = vec![0u8; 1 << 18];
    loop {
        match f.read(&mut b)? {
            0 => return Ok(h.finalize()),
            n => { h.update(&b[..n]); }
        }
    }
}

pub fn same_drive(a: &Path, b: &Path) -> bool {
    a.components().next() == b.components().next()
}

pub fn move_file(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    let name = from.file_name().and_then(|n| n.to_str()).ok_or("Nama file tidak terbaca")?;
    if from.parent() == Some(dir) {
        return Err("Sudah ada di folder itu".into());
    }
    let to = free_name(dir, name);
    if std::fs::rename(from, &to).is_ok() {
        return Ok(to);
    }
    copy_then_remove(from, &to)
}

pub fn copy_file(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    let to = free_name(dir, from.file_name().and_then(|n| n.to_str()).ok_or("Nama file tidak terbaca")?);
    std::fs::copy(from, &to).map_err(|e| { let _ = std::fs::remove_file(&to); crate::why::Cause::from_io(&e).text() })?;
    Ok(to)
}

fn copy_then_remove(from: &Path, to: &Path) -> Result<PathBuf, String> {
    let undo = |e: String| { let _ = std::fs::remove_file(to); e };
    std::fs::copy(from, to).map_err(|e| undo(format!("Gagal menyalin: {e}")))?;
    let same = matches!((digest(from), digest(to)), (Ok(a), Ok(b)) if a == b);
    if !same {
        return Err(undo("Hasil salinan tidak sama, file asli dibiarkan".into()));
    }
    // Kalau yang lama tidak bisa dihapus, salinannya dibuang supaya tidak jadi dobel.
    std::fs::remove_file(from).map_err(|e| undo(format!("File asli sedang dipakai atau dilindungi: {e}")))?;
    Ok(to.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn never_overwrites() {
        let d = std::env::temp_dir().join(format!("rapiin_mv_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a")).unwrap();
        fs::create_dir_all(d.join("b")).unwrap();
        fs::write(d.join("a/x.txt"), "baru").unwrap();
        fs::write(d.join("b/x.txt"), "lama").unwrap();
        let to = move_file(&d.join("a/x.txt"), &d.join("b")).unwrap();
        assert_eq!(to, d.join("b/x (1).txt"));
        assert_eq!(fs::read_to_string(d.join("b/x.txt")).unwrap(), "lama");
        assert!(!d.join("a/x.txt").exists());
        assert!(move_file(&to, &d.join("b")).is_err());
        // jalur antar drive
        let r = copy_then_remove(&to, &d.join("a/y.txt")).unwrap();
        assert_eq!(fs::read_to_string(r).unwrap(), "baru");
        assert!(!to.exists());
        assert!(copy_then_remove(&d.join("tidakada"), &d.join("a/z")).is_err());
        assert!(!d.join("a/z").exists());
        fs::remove_dir_all(&d).unwrap();
    }
}
