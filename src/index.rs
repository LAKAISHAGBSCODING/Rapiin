//! Menyimpan hasil pindai terakhir di laptop, supaya daftar langsung muncul saat dibuka.

use crate::rules::*;
use crate::scan::{classify, Entry};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const MAGIC: &[u8; 8] = b"RAPIIN01";

pub fn encode(v: &[Entry], folders: &[String]) -> Vec<u8> {
    let mut b = Vec::with_capacity(v.len() * 64);
    b.extend(MAGIC);
    let text = |b: &mut Vec<u8>, s: &str| { b.extend((s.len() as u32).to_le_bytes()); b.extend(s.as_bytes()); };
    b.extend((folders.len() as u32).to_le_bytes());
    folders.iter().for_each(|f| text(&mut b, f));
    let mut ix: HashMap<&Path, u32> = HashMap::new();
    let mut dirs: Vec<&str> = vec![];
    let mut keep = vec![];
    for e in v {
        // Alamat yang bukan teks utuh tidak disimpan; muncul lagi setelah pindai.
        let Some(d) = e.folder.to_str() else { continue };
        let i = *ix.entry(&*e.folder).or_insert_with(|| { dirs.push(d); dirs.len() as u32 - 1 });
        keep.push((i, e));
    }
    b.extend((dirs.len() as u32).to_le_bytes());
    dirs.iter().for_each(|d| text(&mut b, d));
    b.extend((keep.len() as u32).to_le_bytes());
    for (i, e) in keep {
        b.extend(i.to_le_bytes());
        text(&mut b, &e.name);
        b.extend(e.size.to_le_bytes());
        let t = e.mtime.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
        b.extend(t.map_or(u64::MAX, |t| t.as_secs()).to_le_bytes());
        b.extend(t.map_or(0, |t| t.subsec_nanos()).to_le_bytes());
        b.push(e.system_attr as u8 | (e.cloud as u8) << 1 | (e.in_project as u8) << 2 | (e.in_app as u8) << 3);
    }
    b
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
    fn u64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)) }
    fn text(&mut self) -> Option<&'a str> { let n = self.u32()? as usize; std::str::from_utf8(self.take(n)?).ok() }
}

/// None kalau berkasnya rusak atau lokasi yang dipindai sudah berubah.
pub fn decode(b: &[u8], cfg: &Config, sys: &SysPaths) -> Option<Vec<Entry>> {
    let mut r = Reader(b);
    if r.take(8)? != MAGIC { return None; }
    let folders: Vec<&str> = (0..r.u32()?).map(|_| r.text()).collect::<Option<_>>()?;
    if folders != cfg.folders { return None; }
    let dirs: Vec<Arc<Path>> = (0..r.u32()?).map(|_| r.text().map(|s| Arc::from(Path::new(s)))).collect::<Option<_>>()?;
    let mut out = vec![];
    for _ in 0..r.u32()? {
        let folder = dirs.get(r.u32()? as usize)?.clone();
        let name = r.text()?.into();
        let size = r.u64()?;
        let (s, n) = (r.u64()?, r.u32()?);
        let f = r.take(1)?[0];
        let mtime = if s == u64::MAX { None } else { SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(s).checked_add(Duration::from_nanos(n as u64))?) };
        let mut e = Entry {
            folder, name, size, mtime, lock: None, warn: None, cat: intern(""), sel: false,
            system_attr: f & 1 != 0, cloud: f & 2 != 0, in_project: f & 4 != 0, in_app: f & 8 != 0,
        };
        classify(&mut e, cfg, sys);
        out.push(e);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    #[test]
    fn roundtrip_keeps_delete_check_valid() {
        let d = std::env::temp_dir().join(format!("rapiin_ix_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a b")).unwrap();
        std::fs::write(d.join("a b/é.txt"), "x").unwrap();
        std::fs::write(d.join("z.pdf"), "xy").unwrap();
        let s = SysPaths { roots: vec![], home: "zz".into() };
        let mut c = Config { folders: vec![d.to_string_lossy().into_owned()], ..Config::default() };
        let (v, _) = crate::scan::scan(&c.folders, &c, &s, &AtomicBool::new(false), |_, _| {});
        let b = encode(&v, &c.folders);
        let w = decode(&b, &c, &s).unwrap();
        assert_eq!(w.len(), 2);
        for (x, y) in v.iter().zip(&w) {
            assert_eq!((x.path(), x.size, x.mtime, &x.cat), (y.path(), y.size, y.mtime, &y.cat));
            let j = crate::scan::Job { warn: None, path: y.path(), size: y.size, mtime: y.mtime };
            assert!(crate::scan::verify(&j, &c, &s).is_ok());
        }
        for n in 0..b.len() { assert!(decode(&b[..n], &c, &s).is_none()); }
        c.folders.push("lain".into());
        assert!(decode(&b, &c, &s).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
