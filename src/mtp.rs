//! Bahasa yang dipakai HP lewat USB (MTP), hanya untuk membaca: isi folder sekali tanya, dan potongan file.
//! Menyalin, memindah, dan menghapus tetap lewat Windows.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Instant, SystemTime};

/// Kirim satu perintah, terima datanya. Err berisi alasan untuk catatan.
pub trait Pipe { fn ask(&self, op: u16, params: &[u32]) -> Result<Vec<u8>, String>; }

pub struct Item { pub handle: u32, pub name: String, pub dir: bool, pub size: u64, pub mtime: Option<SystemTime> }

const FOLDER: u32 = 0x3001;
const ROOT: u32 = 0xFFFF_FFFF;

struct Bits<'a>(&'a [u8]);
impl<'a> Bits<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> { if n > self.0.len() { return Err("jawaban HP terpotong".into()); } let (a, b) = self.0.split_at(n); self.0 = b; Ok(a) }
    fn num(&mut self, n: usize) -> Result<u64, String> { Ok(self.take(n)?.iter().rev().fold(0, |a, b| a << 8 | *b as u64)) }
    fn text(&mut self) -> Result<String, String> {
        let n = self.num(1)? as usize;
        let v: Vec<u16> = self.take(n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Ok(String::from_utf16_lossy(&v).trim_end_matches('\0').to_string())
    }
}

enum Value { Num(u64), Text(String) }

/// Satu keterangan untuk semua isi folder.
fn column(p: &dyn Pipe, folder: u32, prop: u32) -> Result<Vec<(u32, Value)>, String> {
    let d = p.ask(0x9805, &[folder, 0, prop, 0, 1])?;
    let mut b = Bits(&d);
    let n = b.num(4)? as usize;
    let mut v = Vec::with_capacity(n.min(100_000));
    for _ in 0..n {
        let (h, code, kind) = (b.num(4)? as u32, b.num(2)? as u32, b.num(2)?);
        let x = match kind { 1 | 2 => Value::Num(b.num(1)?), 3 | 4 => Value::Num(b.num(2)?), 5 | 6 => Value::Num(b.num(4)?), 7 | 8 => Value::Num(b.num(8)?), 9 | 10 => { b.take(16)?; continue } 0xFFFF => Value::Text(b.text()?), _ => return Err(format!("jenis keterangan {kind:#x} tidak dikenal")) };
        if code == prop && h != folder { v.push((h, x)); }
    }
    Ok(v)
}

/// 20261225T101530, waktu setempat
fn when(t: &str) -> Option<SystemTime> {
    use chrono::TimeZone;
    let d = chrono::NaiveDateTime::parse_from_str(t.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
    if t.ends_with('Z') { return Some(d.and_utc().into()); }
    chrono::Local.from_local_datetime(&d).earliest().map(Into::into)
}

/// Lamanya per file, dalam mikrodetik: tanya sekaligus dan tanya satu-satu. 0 = belum pernah diukur.
static BULK: AtomicU64 = AtomicU64::new(0);
static EACH: AtomicU64 = AtomicU64::new(0);
const SMALL: usize = 250;

/// Isi satu folder. Folder kecil ditanyakan sekaligus; folder besar dicicil supaya kemajuannya kelihatan dan permintaan lain bisa menyela.
/// `total` diberi tahu jumlahnya begitu diketahui. f menjawab false untuk berhenti.
pub fn feed(p: &dyn Pipe, folder: u32, total: &dyn Fn(usize), f: &mut dyn FnMut(Item) -> bool) -> Result<(), String> {
    let Ok(all) = p.ask(0x1007, &[ROOT, 0, folder]).and_then(|d| array(&d)) else { for x in list(p, folder)? { if !f(x) { break; } } return Ok(()) };
    if all.is_empty() { return Ok(()); }
    total(all.len());
    // Kalau dari folder sebelumnya terbukti sekaligus itu cepat, folder besar pun boleh.
    let quick = |n: usize| { let (b, e) = (BULK.load(Relaxed), EACH.load(Relaxed)); b > 0 && b * (n as u64) < 1_500_000 && (e == 0 || b < e) };
    if all.len() <= SMALL || quick(all.len()) {
        let t = Instant::now();
        if let Ok(v) = list(p, folder) {
            if v.len() >= 20 { BULK.store((t.elapsed().as_micros() as u64 / v.len() as u64).max(1), Relaxed); }
            for x in v { if !f(x) { break; } }
            return Ok(());
        }
    }
    let t = Instant::now();
    for (i, h) in all.iter().enumerate() {
        if !f(info(p, *h)?) { return Ok(()); }
        if i == 99 { EACH.store((t.elapsed().as_micros() as u64 / 100).max(1), Relaxed); }
    }
    Ok(())
}

/// Folder ini masih sama seperti terakhir dibaca? Dicek dari jumlah isinya dan beberapa contoh, tanpa membaca semuanya.
/// Jawabannya folder-folder di dalamnya; None berarti berubah atau tidak yakin.
pub fn same(p: &dyn Pipe, folder: u32, count: usize, known: &dyn Fn(&str, u64) -> bool) -> Option<Vec<Item>> {
    let all = array(&p.ask(0x1007, &[ROOT, 0, folder]).ok()?).ok()?;
    if all.len() != count { return None; }
    let dirs = if all.is_empty() { vec![] } else { array(&p.ask(0x1007, &[ROOT, FOLDER, folder]).ok()?).ok()? };
    if dirs.len() > 400 { return None; }
    let inner: std::collections::HashSet<u32> = dirs.iter().copied().collect();
    let files: Vec<u32> = all.into_iter().filter(|h| !inner.contains(h)).collect();
    // File baru biasanya ada di ujung, jadi kedua ujungnya yang dicek, ditambah satu di tengah.
    let n = files.len();
    for i in (0..n.min(2)).chain([n / 2]).chain(n.saturating_sub(4)..n).filter(|i| *i < n) {
        let x = info(p, files[i]).ok()?;
        if x.dir || !(x.name.starts_with('.') || known(&x.name, x.size)) { return None; }
    }
    dirs.into_iter().map(|h| info(p, h).ok().filter(|x| x.dir)).collect()
}

/// Keterangan satu benda.
fn info(p: &dyn Pipe, h: u32) -> Result<Item, String> {
    let d = p.ask(0x1008, &[h])?;
    let mut b = Bits(&d);
    b.take(4)?;
    let dir = b.num(2)? as u32 == FOLDER;
    b.take(2)?;
    let mut size = b.num(4)?;
    b.take(40)?;
    let (name, _, t) = (b.text()?, b.text().unwrap_or_default(), b.text().unwrap_or_default());
    if name.is_empty() || name.contains(['/', '\\']) { return Err("nama file tidak terbaca".into()); }
    // Ukuran di jawaban ini mentok di 4 GB; yang lebih besar ditanyakan khusus.
    if !dir && size >= 0xFFFF_FFFF { size = p.ask(0x9803, &[h, 0xDC04]).ok().and_then(|d| Bits(&d).num(8).ok()).unwrap_or(size); }
    Ok(Item { handle: h, name, dir, size: if dir { 0 } else { size }, mtime: if dir { None } else { when(&t) } })
}

/// Isi satu folder dengan empat pertanyaan, berapa pun jumlah filenya.
fn list(p: &dyn Pipe, folder: u32) -> Result<Vec<Item>, String> {
    let names = column(p, folder, 0xDC07)?;
    if names.is_empty() { return Ok(vec![]); }
    let mut kinds = std::collections::HashMap::new();
    for (h, v) in column(p, folder, 0xDC02)? { if let Value::Num(n) = v { kinds.insert(h, n as u32); } }
    let mut v = Vec::with_capacity(names.len());
    for (h, x) in names {
        let Value::Text(name) = x else { return Err("nama file tidak terbaca".into()) };
        if name.is_empty() || name.contains(['/', '\\']) { return Err("nama file tidak terbaca".into()); }
        let k = *kinds.get(&h).ok_or("jenis file tidak lengkap")?;
        v.push(Item { handle: h, name, dir: k == FOLDER, size: 0, mtime: None });
    }
    if v.iter().all(|x| x.dir) { return Ok(v); }
    let at: std::collections::HashMap<u32, usize> = v.iter().enumerate().map(|(i, x)| (x.handle, i)).collect();
    let mut sized = 0;
    for (h, x) in column(p, folder, 0xDC04)? { if let (Some(&i), Value::Num(n)) = (at.get(&h), x) { sized += !v[i].dir as usize; v[i].size = if v[i].dir { 0 } else { n }; } }
    if sized < v.iter().filter(|x| !x.dir).count() { return Err("ukuran file tidak lengkap".into()); }
    // Tanpa tanggal masih bisa dipakai.
    for (h, x) in column(p, folder, 0xDC09).unwrap_or_default() { if let (Some(&i), Value::Text(t)) = (at.get(&h), x) { if !v[i].dir { v[i].mtime = when(&t); } } }
    Ok(v)
}

fn array(d: &[u8]) -> Result<Vec<u32>, String> { let mut b = Bits(d); let n = b.num(4)?; (0..n).map(|_| Ok(b.num(4)? as u32)).collect() }

/// Isi paling atas dari penyimpanan bernama ini.
pub fn top(p: &dyn Pipe, name: &str, only: bool) -> Result<Vec<Item>, String> {
    let ids: Vec<u32> = array(&p.ask(0x1004, &[])?)?.into_iter().filter(|x| x & 0xFFFF != 0).collect();
    let id = match &ids[..] {
        [one] if only => *one,
        _ => *ids.iter().find(|i| p.ask(0x1005, &[**i]).ok().and_then(|d| { let mut b = Bits(&d); b.take(26).ok()?; b.text().ok() }).is_some_and(|t| t.eq_ignore_ascii_case(name))).ok_or("penyimpanan tidak cocok")?,
    };
    let v = array(&p.ask(0x1007, &[id, 0, ROOT])?)?;
    if v.len() > 3000 { return Err("terlalu banyak isi di penyimpanan utama".into()); }
    v.into_iter().map(|h| info(p, h)).collect()
}

/// Potongan file, sedikit demi sedikit supaya permintaan lain bisa menyela.
pub fn read(p: &dyn Pipe, handle: u32, from: u64, len: usize) -> Result<Vec<u8>, String> {
    let mut v = Vec::with_capacity(len);
    while v.len() < len {
        let (at, n) = (from + v.len() as u64, (len - v.len()).min(1 << 20) as u32);
        let d = p.ask(0x95C1, &[handle, at as u32, (at >> 32) as u32, n])?;
        if d.is_empty() || d.len() > n as usize { return Err("potongan file tidak sesuai".into()); }
        v.extend(d);
    }
    Ok(v)
}

/// Memastikan penunjuk ini masih menunjuk file yang sama.
pub fn is(p: &dyn Pipe, handle: u32, name: &str) -> bool {
    p.ask(0x9803, &[handle, 0xDC07]).ok().and_then(|d| Bits(&d).text().ok()).is_some_and(|t| t == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// HP tiruan: penyimpanan > DCIM (10) > a.mp4 (11), b.jpg (12), Camera (13)
    struct Fake;
    fn text(s: &str) -> Vec<u8> { let u: Vec<u16> = s.encode_utf16().chain([0]).collect(); std::iter::once(u.len() as u8).chain(u.into_iter().flat_map(|x| x.to_le_bytes())).collect() }
    fn nums(v: &[u32]) -> Vec<u8> { std::iter::once(v.len() as u32).chain(v.iter().copied()).flat_map(|x| x.to_le_bytes()).collect() }
    impl Pipe for Fake {
        fn ask(&self, op: u16, q: &[u32]) -> Result<Vec<u8>, String> {
            Ok(match (op, q) {
                (0x1004, _) => nums(&[0x10001]),
                (0x1007, [0x10001, 0, ROOT]) => nums(&[10]),
                (0x1007, [ROOT, 0, 10]) => nums(&[11, 12, 13]),
                (0x1007, [ROOT, FOLDER, 10]) => nums(&[13]),
                (0x1007, [ROOT, FOLDER, 20]) => nums(&[]),
                (0x1008, [h @ (11 | 12 | 13)]) => { let mut v = vec![0u8; 52]; if *h == 13 { v[4..6].copy_from_slice(&0x3001u16.to_le_bytes()); } v[8] = 7; v.extend(text(["a.mp4", "b.jpg", "Camera"][*h as usize - 11])); v.extend([0, 0, 0]); v }
                (0x1007, [ROOT, 0, 20]) => nums(&(1000..2000).collect::<Vec<_>>()),
                (0x1008, [h]) if (1000..2000).contains(h) => { let mut v = vec![0u8; 52]; v[4..6].copy_from_slice(&0x3801u16.to_le_bytes()); v[8..12].copy_from_slice(&if *h == 1500 { u32::MAX } else { *h }.to_le_bytes()); v.extend(text(&format!("IMG_{h}.jpg"))); v.push(0); v.extend(text("20261225T101530")); v.push(0); v }
                (0x9803, [1500, 0xDC04]) => (6u64 << 30).to_le_bytes().to_vec(),
                (0x1008, [10]) => { let mut v = vec![0u8; 52]; v[4..6].copy_from_slice(&0x3001u16.to_le_bytes()); v.extend(text("DCIM")); v.extend([0, 0, 0]); v }
                (0x9805, [10, 0, prop, 0, 1]) => {
                    let row = |h: u32, kind: u16, x: Vec<u8>| -> Vec<u8> { h.to_le_bytes().into_iter().chain((*prop as u16).to_le_bytes()).chain(kind.to_le_bytes()).chain(x).collect() };
                    let r: Vec<Vec<u8>> = match prop {
                        0xDC07 => [(11, "a.mp4"), (12, "b.jpg"), (13, "Camera")].iter().map(|x| row(x.0, 0xFFFF, text(x.1))).collect(),
                        0xDC02 => [(11, 0xB982u16), (12, 0x3801), (13, 0x3001)].iter().map(|x| row(x.0, 4, x.1.to_le_bytes().to_vec())).collect(),
                        0xDC04 => [(11, 5u64 << 30), (12, 7), (13, 0)].iter().map(|x| row(x.0, 8, x.1.to_le_bytes().to_vec())).collect(),
                        _ => [(11, "20261225T101530"), (12, "20261224T000000")].iter().map(|x| row(x.0, 0xFFFF, text(x.1))).collect(),
                    };
                    (r.len() as u32).to_le_bytes().into_iter().chain(r.concat()).collect()
                }
                (0x95C1, [12, at, 0, n]) => (0..7u8).skip(*at as usize).take(*n as usize).collect(),
                (0x9803, [12, 0xDC07]) => text("b.jpg"),
                _ => return Err("tidak didukung".into()),
            })
        }
    }

    #[test]
    fn membaca_isi_hp() {
        let t = top(&Fake, "apa saja", true).unwrap();
        assert!(t.len() == 1 && t[0].dir && t[0].name == "DCIM");
        assert!(top(&Fake, "kartu lain", false).is_err());
        let v = list(&Fake, t[0].handle).unwrap();
        assert_eq!(v.iter().map(|x| (x.name.as_str(), x.dir, x.size)).collect::<Vec<_>>(), [("a.mp4", false, 5 << 30), ("b.jpg", false, 7), ("Camera", true, 0)]);
        assert!(v[0].mtime > v[1].mtime && v[1].mtime.is_some());
        let d = same(&Fake, 10, 3, &|n, _| n != "Camera").unwrap();
        assert!(d.len() == 1 && d[0].name == "Camera" && d[0].handle == 13);
        assert!(same(&Fake, 10, 4, &|_, _| true).is_none() && same(&Fake, 10, 3, &|n, _| n == "a.mp4").is_none());
        assert!(same(&Fake, 20, 1000, &|_, _| true).unwrap().is_empty());
        // Folder besar dicicil, dan bisa dihentikan di tengah.
        let (n, mut got) = (std::cell::Cell::new(0), vec![]);
        feed(&Fake, 20, &|x| n.set(x), &mut |x| { got.push(x); true }).unwrap();
        assert_eq!((n.get(), got.len(), got[3].size, got[500].size), (1000, 1000, 1003, 6 << 30));
        assert!(got[0].mtime.is_some() && got[0].name == "IMG_1000.jpg");
        let mut k = 0;
        feed(&Fake, 20, &|_| {}, &mut |_| { k += 1; k < 300 }).unwrap();
        assert_eq!(k, 300);
        let mut small = vec![];
        feed(&Fake, 10, &|_| {}, &mut |x| { small.push(x.name); true }).unwrap();
        assert_eq!(small, ["a.mp4", "b.jpg", "Camera"]);
        assert_eq!(read(&Fake, 12, 2, 4).unwrap(), [2, 3, 4, 5]);
        assert!(read(&Fake, 12, 2, 40).is_err());
        assert!(is(&Fake, 12, "b.jpg") && !is(&Fake, 12, "lain.jpg") && !is(&Fake, 11, "a.mp4"));
        assert!(list(&Fake, 99).is_err());
    }
}
