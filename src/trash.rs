//! Isi Recycle Bin. Windows menyimpan tiap item sebagai dua berkas: `$I...` (alamat asal,
//! ukuran, waktu dihapus) dan `$R...` (isinya).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct Item {
    pub info: PathBuf,
    pub data: PathBuf,
    pub orig: PathBuf,
    pub size: u64,
    pub deleted: Option<SystemTime>,
    pub is_dir: bool,
    pub sel: bool,
}

impl Item {
    pub fn name(&self) -> String {
        base(&self.orig)
    }
    pub fn folder(&self) -> String {
        let s = self.orig.to_string_lossy().into_owned();
        s.rfind(['\\', '/']).map(|i| s[..i.max(1)].to_string()).unwrap_or_default()
    }
}

fn base(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

/// Isi berkas `$I`: (ukuran, waktu dihapus, alamat asal)
fn parse(b: &[u8]) -> Option<(u64, Option<SystemTime>, String)> {
    let n = |i: usize| Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?));
    let name = match n(0)? {
        1 => b.get(24..)?,
        2 => {
            let len = u32::from_le_bytes(b.get(24..28)?.try_into().ok()?) as usize;
            b.get(28..28usize.checked_add(len.checked_mul(2)?)?)?
        }
        _ => return None,
    };
    let w: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    let path = String::from_utf16(&w).ok().filter(|s| !s.is_empty())?;
    // FILETIME: satuan 100 ns sejak 1601
    let when = n(16)?.checked_sub(116_444_736_000_000_000).map(|t| SystemTime::UNIX_EPOCH + Duration::from_micros(t / 10));
    Some((n(8)?, when, path))
}

pub fn list(drives: &[PathBuf]) -> Vec<Item> {
    let dirs = |p: PathBuf| std::fs::read_dir(p).into_iter().flatten().flatten();
    let mut out = vec![];
    for d in drives {
        // Tempat milik akun lain ditolak Windows, jadi otomatis terlewati.
        for user in dirs(d.join("$Recycle.Bin")) {
            for f in dirs(user.path()) {
                let name = f.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix("$I") else { continue };
                let data = user.path().join(format!("$R{rest}"));
                let Ok(m) = std::fs::symlink_metadata(&data) else { continue };
                let Some((size, deleted, orig)) = std::fs::read(f.path()).ok().and_then(|b| parse(&b)) else { continue };
                out.push(Item { info: f.path(), data, orig: orig.into(), size, deleted, is_dir: m.is_dir(), sel: false });
            }
        }
    }
    out.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    out
}

/// Kembalikan ke tempat asal. Kalau sudah ada file bernama sama, namanya ditambah angka.
pub fn restore(i: &Item) -> std::io::Result<PathBuf> {
    let dir = i.orig.parent().filter(|_| i.orig.is_absolute()).ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut to = i.orig.clone();
    let mut k = 1;
    while std::fs::symlink_metadata(&to).is_ok() {
        let stem = i.orig.file_stem().unwrap_or_default().to_string_lossy();
        let ext = i.orig.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        to = dir.join(format!("{stem} ({k}){ext}"));
        k += 1;
    }
    std::fs::rename(&i.data, &to)?;
    let _ = std::fs::remove_file(&i.info);
    Ok(to)
}

pub fn erase(i: &Item) -> std::io::Result<()> {
    if i.is_dir { std::fs::remove_dir_all(&i.data)? } else { std::fs::remove_file(&i.data)? }
    let _ = std::fs::remove_file(&i.info);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    pub fn info(path: &str, size: u64, v: u64) -> Vec<u8> {
        let mut w: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut b = v.to_le_bytes().to_vec();
        b.extend(size.to_le_bytes());
        b.extend(134_000_000_000_000_000u64.to_le_bytes());
        if v == 2 { b.extend((w.len() as u32).to_le_bytes()); } else { w.resize(260, 0); }
        w.iter().for_each(|c| b.extend(c.to_le_bytes()));
        b
    }

    #[test]
    fn list_restore_erase() {
        let d = std::env::temp_dir().join(format!("rapiin_bin_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let u = d.join("$Recycle.Bin/S-1-5");
        fs::create_dir_all(&u).unwrap();
        let orig = d.join("Foto/liburan.jpg");
        let put = |id: &str, p: &Path, v| {
            fs::write(u.join(format!("$I{id}.jpg")), info(&p.to_string_lossy(), 5, v)).unwrap();
            fs::write(u.join(format!("$R{id}.jpg")), id).unwrap();
        };
        put("AAA", &orig, 2);
        put("BBB", &orig, 1);
        put("CCC", &d.join("x.jpg"), 2);
        fs::write(u.join("$IRUSAK.jpg"), b"xx").unwrap();
        fs::write(u.join("$RRUSAK.jpg"), b"xx").unwrap();
        fs::write(u.join("desktop.ini"), b"xx").unwrap();
        let v = list(&[d.clone()]);
        assert_eq!(v.len(), 3);
        assert_eq!(v.iter().filter(|i| i.name() == "liburan.jpg" && i.size == 5).count(), 2);
        let both: Vec<_> = v.iter().filter(|i| i.orig == orig).collect();
        assert_eq!(restore(both[0]).unwrap(), orig);
        // yang kedua tidak menimpa yang pertama
        assert_eq!(restore(both[1]).unwrap(), d.join("Foto/liburan (1).jpg"));
        erase(v.iter().find(|i| i.name() == "x.jpg").unwrap()).unwrap();
        assert!(list(&[d.clone()]).is_empty());
        assert!(!d.join("x.jpg").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn broken_info_is_ignored() {
        assert!(parse(&[]).is_none());
        let mut b = info("C:\\a", 1, 2);
        b[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&b).is_none());
        assert_eq!(parse(&info("C:\\Users\\a b.txt", 7, 2)).unwrap().2, "C:\\Users\\a b.txt");
    }
}
