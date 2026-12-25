//! Gambar kecil dari potongan file, tanpa mengambil filenya utuh.
//! Foto: gambar mungil yang sudah ditanam kamera di awal file. Video: daftar isinya plus satu gambar kunci, dirakit jadi MP4 mungil.

/// Ambil sekian byte mulai dari sini.
pub type Read<'a> = &'a dyn Fn(u64, usize) -> Option<Vec<u8>>;

pub enum Peek {
    /// JPEG dan arah putarnya (0, 90, 180, 270)
    Photo(Vec<u8>, u16),
    /// MP4 berisi satu gambar, dan arah putarnya
    Film(Vec<u8>, u16),
}

const HEAD: usize = 64 << 10;

pub fn peek(ext: &str, size: u64, read: Read) -> Option<Peek> {
    if size == 0 { return None; }
    match ext {
        "jpg" | "jpeg" => photo(size, read),
        "png" if size < 6 << 20 => Some(Peek::Photo(all(size, read)?, 0)),
        "mp4" | "mov" | "m4v" | "3gp" => film(size, read),
        _ => None,
    }
}

fn all(size: u64, read: Read) -> Option<Vec<u8>> { read(0, size as usize).filter(|v| v.len() as u64 == size) }

fn photo(size: u64, read: Read) -> Option<Peek> {
    let head = read(0, HEAD.min(size as usize))?;
    let (turn, small) = exif(&head).unwrap_or((0, None));
    if let Some((at, len)) = small.filter(|x| x.1 > 200 && x.0 as u64 + x.1 as u64 <= size && x.1 < 1 << 20) {
        let v = match head.get(at..at + len) { Some(v) => v.to_vec(), None => read(at as u64, len)? };
        if v.starts_with(&[0xFF, 0xD8]) { return Some(Peek::Photo(v, turn)); }
    }
    // Kiriman WhatsApp dan tangkapan layar tidak membawa gambar mungil, tapi filenya sendiri kecil.
    if size > 5 << 20 { return None; }
    Some(Peek::Photo(if head.len() as u64 == size { head } else { all(size, read)? }, turn))
}

/// Arah putar, serta letak dan panjang gambar mungil di dalam file.
fn exif(b: &[u8]) -> Option<(u16, Option<(usize, usize)>)> {
    let mut p = 2;
    if !b.starts_with(&[0xFF, 0xD8]) { return None; }
    loop {
        let h = b.get(p..p + 4)?;
        if h[0] != 0xFF || h[1] == 0xDA { return None; }
        let n = u16::from_be_bytes([h[2], h[3]]) as usize;
        if h[1] == 0xE1 && b.get(p + 4..p + 10)? == b"Exif\0\0" { p += 10; break; }
        p += 2 + n;
    }
    let t = b.get(p..)?;
    let le = match t.get(..2)? { b"II" => true, b"MM" => false, _ => return None };
    let u16a = |i: usize| t.get(i..i + 2).map(|x| if le { u16::from_le_bytes([x[0], x[1]]) } else { u16::from_be_bytes([x[0], x[1]]) });
    let u32a = |i: usize| t.get(i..i + 4).map(|x| if le { u32::from_le_bytes([x[0], x[1], x[2], x[3]]) } else { u32::from_be_bytes([x[0], x[1], x[2], x[3]]) } as usize);
    let find = |ifd: usize, tag: u16| (0..u16a(ifd)? as usize).map(|k| ifd + 2 + k * 12).find(|&e| u16a(e) == Some(tag)).map(|e| e + 8);
    let one = u32a(4)?;
    let turn = match find(one, 0x112).and_then(u16a) { Some(3) => 180, Some(6) => 90, Some(8) => 270, _ => 0 };
    let small = (|| {
        let two = u32a(one + 2 + u16a(one)? as usize * 12)?;
        if two == 0 { return None; }
        Some((p + u32a(find(two, 0x201)?)?, u32a(find(two, 0x202)?)?))
    })();
    Some((turn, small))
}

fn be32(b: &[u8], i: usize) -> Option<u32> { b.get(i..i + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])) }
fn be64(b: &[u8], i: usize) -> Option<u64> { Some((be32(b, i)? as u64) << 32 | be32(b, i + 4)? as u64) }

/// Kotak di dalam kotak: (jenis, seluruhnya, isinya)
fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8], &[u8])> {
    let (mut v, mut p) = (vec![], 0);
    while let Some(n) = be32(b, p) {
        let (n, h) = match n { 0 => (b.len() - p, 8), 1 => (be64(b, p + 8).unwrap_or(0) as usize, 16), n => (n as usize, 8) };
        let Some(w) = p.checked_add(n).and_then(|e| b.get(p..e)).filter(|w| w.len() >= h) else { break };
        v.push(([w[4], w[5], w[6], w[7]], w, &w[h..]));
        p += n;
    }
    v
}
fn inner<'a>(b: &'a [u8], t: &[u8; 4]) -> Option<&'a [u8]> { boxes(b).into_iter().find(|x| &x.0 == t).map(|x| x.2) }
fn whole<'a>(b: &'a [u8], t: &[u8; 4]) -> Option<&'a [u8]> { boxes(b).into_iter().find(|x| &x.0 == t).map(|x| x.1) }
fn pack(t: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let n = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut v = (n as u32).to_be_bytes().to_vec();
    v.extend(t);
    for p in parts { v.extend(*p); }
    v
}
fn table(t: &[u8; 4], n: &[u32]) -> Vec<u8> { let b: Vec<u8> = std::iter::once(0).chain(n.iter().copied()).flat_map(|x: u32| x.to_be_bytes()).collect(); pack(t, &[&b]) }

fn film(size: u64, read: Read) -> Option<Peek> {
    let head = read(0, HEAD.min(size as usize))?;
    let (mut p, mut moov, mut ftyp) = (0u64, None, None);
    for _ in 0..48 {
        if p + 8 > size { break; }
        let far;
        let h: &[u8] = match head.get(p as usize..p as usize + 16) { Some(h) => h, None => { far = read(p, 16.min((size - p) as usize))?; &far } };
        let n = match be32(h, 0)? { 0 => size - p, 1 => be64(h, 8)?, n => n as u64 };
        if n < 8 { return None; }
        match &h[4..8] { b"ftyp" if n < 1024 => ftyp = head.get(p as usize..(p + n) as usize).map(|x| x.to_vec()), b"moov" => { moov = Some((p, n)); break; } _ => {} }
        p = p.checked_add(n)?;
    }
    let (at, n) = moov.filter(|m| m.1 < 32 << 20 && m.0 + m.1 <= size)?;
    let moov = match head.get(at as usize..(at + n) as usize) { Some(v) => v.to_vec(), None => read(at, n as usize).filter(|v| v.len() as u64 == n)? };
    let moov = inner(&moov, b"moov")?;
    let trak = boxes(moov).into_iter().filter(|x| &x.0 == b"trak").map(|x| x.2).find(|t| inner(t, b"mdia").and_then(|m| inner(m, b"hdlr")).and_then(|h| h.get(8..12)) == Some(b"vide"))?;
    let mdia = inner(trak, b"mdia")?;
    let minf = inner(mdia, b"minf")?;
    let stbl = inner(minf, b"stbl")?;
    // Gambar kunci pertama sering masih gelap, jadi pakai yang kedua kalau ada.
    let sync = inner(stbl, b"stss");
    let keys = sync.and_then(|s| be32(s, 4)).unwrap_or(0) as usize;
    let nth = sync.filter(|_| keys > 0).and_then(|s| be32(s, 8 + 4 * (keys > 2) as usize)).unwrap_or(1).max(1) - 1;
    let stsz = inner(stbl, b"stsz")?;
    let (same, count) = (be32(stsz, 4)?, be32(stsz, 8)?);
    if nth >= count { return None; }
    let len = |i: u32| if same > 0 { Some(same) } else { be32(stsz, 12 + i as usize * 4) };
    // Cari potongan tempat gambar itu berada, lalu lewati gambar sebelumnya di potongan yang sama.
    let stsc = inner(stbl, b"stsc")?;
    let rows = be32(stsc, 4)? as usize;
    let (mut first, mut place) = (0u32, None);
    for r in 0..rows {
        let (from, per) = (be32(stsc, 8 + r * 12)?, be32(stsc, 12 + r * 12)?);
        let to = if r + 1 < rows { be32(stsc, 20 + r * 12)? } else { u32::MAX };
        if per == 0 { return None; }
        let span = (to.saturating_sub(from) as u64 * per as u64).min(u32::MAX as u64) as u32;
        if nth - first < span { let k = (nth - first) / per; place = Some((from + k, first + k * per)); break; }
        first += span;
    }
    let (chunk, first) = place?;
    let c = chunk.checked_sub(1)? as usize;
    let start = match (inner(stbl, b"stco"), inner(stbl, b"co64")) { (Some(s), _) => be32(s, 8 + c * 4)? as u64, (_, Some(s)) => be64(s, 8 + c * 8)?, _ => return None };
    let skip: u64 = (first..nth).map(|i| len(i).unwrap_or(0) as u64).sum();
    let n = len(nth)?;
    if n == 0 || n > 12 << 20 { return None; }
    let data = read(start + skip, n as usize).filter(|v| v.len() == n as usize)?;

    // Rakit: satu gambar, lamanya satu detik, tanpa putaran.
    let mut mvhd = whole(moov, b"mvhd")?.to_vec();
    let scale = clock(&mut mvhd)?;
    let mut tkhd = whole(trak, b"tkhd")?.to_vec();
    let turn = still(&mut tkhd, scale)?;
    let mut mdhd = whole(mdia, b"mdhd")?.to_vec();
    let beat = clock(&mut mdhd)?;
    let make = |at: u32| {
        let s = pack(b"stbl", &[whole(stbl, b"stsd")?, &table(b"stts", &[1, 1, beat]), &table(b"stsc", &[1, 1, 1, 1]), &table(b"stsz", &[0, 1, n]), &table(b"stco", &[1, at])]);
        let m = pack(b"minf", &[whole(minf, b"vmhd").unwrap_or(&[]), whole(minf, b"dinf")?, &s]);
        let t = pack(b"trak", &[&tkhd, &pack(b"mdia", &[&mdhd, whole(mdia, b"hdlr")?, &m])]);
        Some(pack(b"moov", &[&mvhd, &t]))
    };
    let ftyp = ftyp.unwrap_or_else(|| pack(b"ftyp", &[b"isom\0\0\x02\0isomiso2mp41"]));
    let at = ftyp.len() + make(0)?.len() + 8;
    let mut out = ftyp;
    out.extend(make(at as u32)?);
    out.extend(pack(b"mdat", &[&data]));
    Some(Peek::Film(out, turn))
}

/// Lamanya jadi satu detik. Hasilnya satuan waktu kotak itu.
fn clock(b: &mut [u8]) -> Option<u32> {
    let (s, d, w) = if *b.get(8)? == 1 { (28, 32, 8) } else { (20, 24, 4) };
    let t = be32(b, s)?;
    let v = (t as u64).to_be_bytes();
    b.get_mut(d..d + w)?.copy_from_slice(&v[8 - w..]);
    Some(t)
}
/// Lamanya disamakan dan putarannya dilepas; arah putarnya dikembalikan.
fn still(b: &mut [u8], t: u32) -> Option<u16> {
    let (d, w, m) = if *b.get(8)? == 1 { (36, 8, 60) } else { (28, 4, 48) };
    let v = (t as u64).to_be_bytes();
    b.get_mut(d..d + w)?.copy_from_slice(&v[8 - w..]);
    let turn = match (be32(b, m)? as i32 >> 16, be32(b, m + 4)? as i32 >> 16) { (0, 1) => 90, (-1, 0) => 180, (0, -1) => 270, _ => 0 };
    let plain: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000].iter().flat_map(|x| x.to_be_bytes()).collect();
    b.get_mut(m..m + 36)?.copy_from_slice(&plain);
    Some(turn)
}

/// Kecilkan dan putar, siap ditampilkan.
pub fn finish(i: image::DynamicImage, turn: u16, px: u32) -> (usize, usize, Vec<u8>) {
    let i = if i.width().max(i.height()) > px { i.thumbnail(px, px) } else { i };
    let i = match turn { 90 => i.rotate90(), 180 => i.rotate180(), 270 => i.rotate270(), _ => i }.to_rgba8();
    let (w, h) = (i.width() as usize, i.height() as usize);
    let mut b = i.into_raw();
    for c in b.chunks_exact_mut(4) { let a = c[3] as u16; if a < 255 { for v in &mut c[..3] { *v = (*v as u16 * a / 255) as u8; } } }
    (w, h, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn run(p: &std::path::Path) -> (Option<Peek>, usize) {
        let b = std::fs::read(p).unwrap();
        let used = Cell::new(0);
        let r = |at: u64, n: usize| { let s = b.get(at as usize..(at as usize + n).min(b.len())).map(|v| v.to_vec()); used.set(used.get() + n); s };
        let ext = p.extension().unwrap().to_string_lossy().into_owned();
        (peek(&ext, b.len() as u64, &r), used.get())
    }

    /// Dijalankan dengan RAPIIN_UJI_VIDEO berisi alamat video.
    #[test]
    fn gambar_dari_pemutar() {
        let Some(p) = std::env::var_os("RAPIIN_UJI_VIDEO") else { return };
        let (Some(Peek::Film(b, turn)), used) = run(std::path::Path::new(&p)) else { panic!() };
        let f = std::env::temp_dir().join("rapiin-uji-mini.mp4");
        std::fs::write(&f, b).unwrap();
        let t = std::time::Instant::now();
        let i = crate::player::frame(&f, 192).expect("tidak ada gambar");
        println!("{}x{} putar {turn}, dibaca {used} byte, {} ms", i.width(), i.height(), t.elapsed().as_millis());
        i.save(std::env::temp_dir().join("rapiin-uji-mini.png")).unwrap();
    }

    /// Butuh ffmpeg; dilewati kalau tidak ada.
    #[test]
    fn satu_gambar_dari_video() {
        let d = std::env::temp_dir().join(format!("rapiin_mini_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (name, extra) in [("akhir.mp4", &["-c:v", "libx264"][..]), ("awal.mp4", &["-c:v", "libx264", "-movflags", "+faststart"]), ("hevc.mov", &["-c:v", "libx265", "-tag:v", "hvc1"])] {
            let p = d.join(name);
            let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=6", "-f", "lavfi", "-i", "sine=d=6"]).args(extra).args(["-g", "30", "-b:v", "8M", "-pix_fmt", "yuv420p"]).arg(&p).status();
            if !ok.is_ok_and(|s| s.success()) { continue; }
            let (r, used) = run(&p);
            let Some(Peek::Film(b, 0)) = r else { panic!("{name}") };
            let size = std::fs::metadata(&p).unwrap().len() as usize;
            assert!(used < size / 3, "{name}: {used} dari {size}");
            let (m, o) = (d.join("mini.mp4"), d.join("mini.png"));
            std::fs::write(&m, b).unwrap();
            let _ = std::fs::remove_file(&o);
            let e = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&m).args(["-frames:v", "1"]).arg(&o).output().unwrap();
            assert!(e.status.success() && e.stderr.is_empty(), "{name}: {}", String::from_utf8_lossy(&e.stderr));
            assert_eq!(image::open(&o).unwrap().width(), 1280);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn foto_memakai_gambar_mungilnya() {
        // JPEG besar dengan EXIF: diputar 90, gambar mungil 300 byte.
        let mut small = vec![0xFF, 0xD8];
        small.resize(300, 7);
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend([1, 0]); t.extend([0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]); t.extend(26u32.to_le_bytes());
        t.extend([2, 0]); t.extend([1, 2, 4, 0, 1, 0, 0, 0]); t.extend(56u32.to_le_bytes()); t.extend([2, 2, 4, 0, 1, 0, 0, 0]); t.extend(300u32.to_le_bytes()); t.extend([0; 4]);
        assert_eq!(t.len(), 56);
        t.extend(&small);
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE1];
        b.extend(((t.len() + 8) as u16).to_be_bytes()); b.extend(b"Exif\0\0"); b.extend(t);
        b.resize(9 << 20, 1);
        let r = |at: u64, n: usize| b.get(at as usize..at as usize + n).map(|v| v.to_vec());
        let Some(Peek::Photo(v, 90)) = peek("jpg", b.len() as u64, &r) else { panic!() };
        assert_eq!(v, small);
        // File rusak tidak boleh membuat Rapiin berhenti.
        for n in [0, 1, 5, 12, 40, 70] { let c = &b[..n]; let r = |at: u64, k: usize| c.get(at as usize..(at as usize + k).min(n)).map(|v| v.to_vec()); let _ = peek("jpg", n as u64, &r); let _ = peek("mp4", n as u64, &r); }
    }
}
