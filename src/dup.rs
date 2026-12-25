//! Mencari file yang isinya sama persis. Awal, tengah, dan akhir file dibaca dulu; hanya yang cocok yang dibaca penuh.
//! Beberapa file dibaca sekaligus, dan hasilnya diingat supaya pengecekan berikutnya tidak membaca ulang.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

pub type Item = (PathBuf, String, u64, Option<SystemTime>);
type Sum = [u8; 32];
/// Sidik cuplikan dan sidik isi penuh
type Known = HashMap<[u8; 16], (Sum, Option<Sum>)>;

const PART: u64 = 16 * 1024;
const KEEP: usize = 300_000;
const MARK: &[u8; 8] = b"RAPSDK01";

/// Kunci simpanan: alamat, ukuran, dan waktu ubah. Berubah salah satunya berarti dibaca ulang.
fn key(x: &Item) -> Option<[u8; 16]> {
    let t = x.3?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    let mut h = blake3::Hasher::new();
    h.update(x.1.as_bytes()).update(&x.2.to_le_bytes()).update(&t.to_le_bytes());
    h.finalize().as_bytes()[..16].try_into().ok()
}

fn load(f: &Path) -> Known {
    let Ok(b) = std::fs::read(f) else { return Known::new() };
    let Some(b) = b.strip_prefix(MARK) else { return Known::new() };
    b.chunks_exact(81).map(|c| (c[..16].try_into().unwrap(), (c[16..48].try_into().unwrap(), (c[48] == 1).then(|| c[49..81].try_into().unwrap())))).collect()
}

fn store(f: &Path, k: &Known) {
    let mut b = Vec::with_capacity(8 + k.len() * 81);
    b.extend_from_slice(MARK);
    for (k, (a, z)) in k { b.extend_from_slice(k); b.extend_from_slice(a); b.push(z.is_some() as u8); b.extend_from_slice(&z.unwrap_or_default()); }
    let t = f.with_extension("tmp");
    let _ = f.parent().map(std::fs::create_dir_all);
    if std::fs::write(&t, b).is_ok() { let _ = std::fs::rename(t, f); }
}

fn sample(p: &Path, size: u64, buf: &mut [u8]) -> Option<Sum> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = blake3::Hasher::new();
    let part = PART as usize;
    if size <= PART * 3 {
        let n = size as usize;
        f.read_exact(&mut buf[..n]).ok()?;
        // Ukurannya harus persis; file yang bertambah sejak dipindai tidak dianggap sama.
        if f.read(&mut buf[n..n + 1]).ok()? != 0 { return None; }
        h.update(&buf[..n]);
    } else {
        for at in [0, size / 2, size - PART] {
            f.seek(SeekFrom::Start(at)).ok()?;
            f.read_exact(&mut buf[..part]).ok()?;
            h.update(&buf[..part]);
        }
    }
    Some(*h.finalize().as_bytes())
}

fn whole(p: &Path, size: u64, buf: &mut [u8], stop: &AtomicBool) -> Option<Sum> {
    let mut f = std::fs::File::open(p).ok()?;
    let (mut h, mut n) = (blake3::Hasher::new(), 0);
    loop {
        if stop.load(Ordering::Relaxed) { return None; }
        match f.read(buf).ok()? {
            0 => return (n == size).then(|| *h.finalize().as_bytes()),
            k => { h.update(&buf[..k]); n += k as u64; }
        }
    }
}

/// Kerjakan `f` untuk tiap nomor dengan beberapa pekerja, sambil melapor sekitar lima kali sedetik.
fn crew<T: Send>(list: &[usize], hands: usize, buf: usize, stop: &AtomicBool, f: impl Fn(usize, &mut [u8]) -> Option<T> + Sync, tell: &mut dyn FnMut(usize)) -> Vec<(usize, T)> {
    let (next, live, out) = (AtomicUsize::new(0), AtomicUsize::new(hands), Mutex::new(vec![]));
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| {
                // Mengalah pada aplikasi lain supaya laptop tetap terasa ringan.
                crate::platform::gentle();
                let (mut b, mut mine) = (vec![0u8; buf], vec![]);
                while !stop.load(Ordering::Relaxed) {
                    let Some(&i) = list.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    if let Some(x) = f(i, &mut b) { mine.push((i, x)); }
                }
                out.lock().unwrap().extend(mine);
                live.fetch_sub(1, Ordering::Release);
            });
        }
        let mut k = 0;
        while live.load(Ordering::Acquire) > 0 {
            std::thread::sleep(Duration::from_millis(10));
            k += 1;
            if k % 20 == 0 { tell(next.load(Ordering::Relaxed).min(list.len())); }
        }
    });
    out.into_inner().unwrap()
}

/// Kelompok file yang isinya sama persis (bukan sekadar nama atau ukuran). `memo` = tempat menyimpan hasilnya.
/// `tell(memastikan, sudah, semua)`
pub fn duplicates(items: &[Item], memo: Option<PathBuf>, stop: &AtomicBool, mut tell: impl FnMut(bool, usize, usize)) -> Vec<Vec<String>> {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, x) in items.iter().enumerate() { if x.2 > 0 { by_size.entry(x.2).or_default().push(i); } }
    let cand: Vec<usize> = by_size.into_values().filter(|v| v.len() > 1).flatten().collect();
    let mut known = memo.as_deref().map(load).unwrap_or_default();
    let was = known.len();
    let keys: HashMap<usize, [u8; 16]> = cand.iter().filter_map(|&i| Some((i, key(&items[i])?))).collect();
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());

    // Tahap 1: cuplikan. Yang lama di sini adalah membuka filenya, jadi pekerjanya boleh lebih banyak.
    let (mut head, mut todo): (HashMap<usize, Sum>, Vec<usize>) = (HashMap::new(), vec![]);
    for &i in &cand { match keys.get(&i).and_then(|k| known.get(k)) { Some(x) => { head.insert(i, x.0); } None => todo.push(i) } }
    let n = todo.len();
    let got = crew(&todo, cores.clamp(2, 8), PART as usize * 3 + 1, stop, |i, b| sample(&items[i].0, items[i].2, b), &mut |a| tell(false, a, n));
    let mut dirty = !got.is_empty();
    for (i, s) in got { if let Some(k) = keys.get(&i) { known.insert(*k, (s, None)); } head.insert(i, s); }

    // Tahap 2: file yang cuplikannya sama dibaca penuh, kecuali yang kecil karena sudah terbaca seluruhnya.
    let mut twins: HashMap<(u64, Sum), Vec<usize>> = HashMap::new();
    for (i, s) in head { twins.entry((items[i].2, s)).or_default().push(i); }
    twins.retain(|_, v| v.len() > 1);
    let (mut full, mut todo): (HashMap<usize, Sum>, Vec<usize>) = (HashMap::new(), vec![]);
    for ((size, s), v) in &twins {
        for &i in v {
            if *size <= PART * 3 { full.insert(i, *s); }
            else if let Some(x) = keys.get(&i).and_then(|k| known.get(k)).and_then(|x| x.1) { full.insert(i, x); }
            else { todo.push(i); }
        }
    }
    if !stop.load(Ordering::Relaxed) && !todo.is_empty() {
        let n = todo.len();
        let got = crew(&todo, cores.clamp(1, 3), 1 << 20, stop, |i, b| whole(&items[i].0, items[i].2, b, stop), &mut |a| tell(true, a, n));
        dirty |= !got.is_empty();
        for (i, s) in got { if let Some(x) = keys.get(&i).and_then(|k| known.get_mut(k)) { x.1 = Some(s); } full.insert(i, s); }
    }
    // Yang dihentikan pun tetap diingat, jadi lanjutannya tidak mulai dari nol.
    if let (Some(f), true) = (memo, dirty) {
        if was > KEEP { let now: std::collections::HashSet<_> = keys.values().collect(); known.retain(|k, _| now.contains(k)); }
        store(&f, &known);
    }
    if stop.load(Ordering::Relaxed) { return vec![]; }

    let mut same: HashMap<(u64, Sum), Vec<usize>> = HashMap::new();
    for (i, s) in full { same.entry((items[i].2, s)).or_default().push(i); }
    let mut out: Vec<(u64, Vec<usize>)> = same.into_iter().filter(|x| x.1.len() > 1).map(|((size, _), mut v)| { v.sort_unstable(); (size * (v.len() as u64 - 1), v) }).collect();
    // Yang paling banyak memakan tempat di atas.
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1[0].cmp(&b.1[0])));
    out.into_iter().map(|x| x.1.into_iter().map(|i| items[i].1.clone()).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn sama_persis_saja() {
        let d = std::env::temp_dir().join(format!("rapiin_dup_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let big: Vec<u8> = (0..400_000u32).map(|i| (i * 7 % 251) as u8).collect();
        // Cuplikannya sama tapi satu byte di sela-selanya beda.
        let mut sly = big.clone();
        sly[60_000] ^= 1;
        for (n, b) in [("a.bin", &big[..]), ("beda nama.dat", &big[..]), ("licik.bin", &sly[..]), ("x.txt", b"halo"), ("y.txt", b"halo"), ("z.txt", b"hola"), ("k1", b""), ("k2", b"")] { fs::write(d.join(n), b).unwrap(); }
        let items = || -> Vec<Item> { let mut v: Vec<Item> = fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name() != "memo.bin").map(|e| { let m = e.metadata().unwrap(); (e.path(), e.file_name().to_string_lossy().into_owned(), m.len(), m.modified().ok()) }).collect(); v.sort_by(|a, b| a.1.cmp(&b.1)); v };
        let (memo, stop) = (d.join("memo.bin"), AtomicBool::new(false));
        let want = vec![vec!["a.bin".to_string(), "beda nama.dat".into()], vec!["x.txt".into(), "y.txt".into()]];
        assert_eq!(duplicates(&items(), Some(memo.clone()), &stop, |_, _, _| {}), want);
        assert_eq!(load(&memo).len(), 6);
        // Kedua kali diambil dari simpanan; yang berubah dibaca ulang.
        assert_eq!(duplicates(&items(), Some(memo.clone()), &stop, |_, _, _| {}), want);
        fs::write(d.join("y.txt"), "holo").unwrap();
        assert_eq!(duplicates(&items(), Some(memo.clone()), &stop, |_, _, _| {}), want[..1]);
        stop.store(true, Ordering::Relaxed);
        assert!(duplicates(&items(), None, &stop, |_, _, _| {}).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    /// Bandingkan kecepatan: RAPIIN_UKUR=/folder cargo test --release ukur -- --nocapture
    #[test]
    fn ukur() {
        let Some(d) = std::env::var_os("RAPIIN_UKUR") else { return };
        let v: Vec<Item> = walkdir::WalkDir::new(d).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| { let m = e.metadata().unwrap(); (e.path().into(), e.path().display().to_string(), m.len(), m.modified().ok()) }).collect();
        let (memo, stop) = (std::env::temp_dir().join("rapiin_ukur.bin"), AtomicBool::new(false));
        let _ = fs::remove_file(&memo);
        for _ in 0..2 { let t = std::time::Instant::now(); let g = duplicates(&v, Some(memo.clone()), &stop, |_, _, _| {}); println!("{} file, {} kelompok, {:?}", v.len(), g.len(), t.elapsed()); }
    }
}
