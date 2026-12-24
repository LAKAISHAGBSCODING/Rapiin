//! Foto dan video yang mirip, dibandingkan dari sidik gambar kecilnya.

#[derive(Clone, Debug)]
pub struct Print {
    pub key: String,
    pub size: u64,
    pub hash: u128,
    /// warna rata-rata di 3x3 bagian gambar
    pub color: [[u8; 3]; 9],
    /// lebar / tinggi
    pub ratio: f32,
    /// durasi video dalam milidetik; 0 untuk foto
    pub ms: u64,
}

/// Sidik 128 bit dari arah terang-gelap antar petak. None untuk gambar polos.
pub fn fingerprint(w: usize, h: usize, rgba: &[u8]) -> Option<u128> {
    if w < 9 || h < 9 || rgba.len() < w * h * 4 {
        return None;
    }
    const N: usize = 9;
    let mut g = [[0f32; N]; N];
    for (y, row) in g.iter_mut().enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            let (x0, x1, y0, y1) = (x * w / N, (x + 1) * w / N, y * h / N, (y + 1) * h / N);
            let mut s = 0f32;
            for j in y0..y1 {
                for i in x0..x1 {
                    let p = &rgba[(j * w + i) * 4..];
                    s += p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11;
                }
            }
            *v = s / ((x1 - x0) * (y1 - y0)) as f32;
        }
    }
    let (lo, hi) = g.iter().flatten().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
    if hi - lo < 24.0 {
        return None;
    }
    let mut b = 0u128;
    for y in 0..8 {
        for x in 0..8 {
            b = b << 2 | ((g[y][x] > g[y][x + 1]) as u128) << 1 | (g[y][x] > g[y + 1][x]) as u128;
        }
    }
    Some(b)
}

pub fn colors(w: usize, h: usize, rgba: &[u8]) -> [[u8; 3]; 9] {
    let mut s = [[0u64; 4]; 9];
    for (i, p) in rgba.chunks_exact(4).take(w * h).enumerate() {
        let c = &mut s[(i / w * 3 / h) * 3 + i % w * 3 / w];
        for k in 0..3 { c[k] += p[k] as u64; }
        c[3] += 1;
    }
    s.map(|c| [0, 1, 2].map(|k| (c[k] / c[3].max(1)) as u8))
}

fn same_color(a: &Print, b: &Print) -> bool {
    a.color.iter().zip(&b.color).all(|(x, y)| x.iter().zip(y).all(|(p, q)| p.abs_diff(*q) <= 22))
}

fn alike(a: &Print, b: &Print) -> bool {
    let bits = (a.hash ^ b.hash).count_ones();
    if (a.ms > 0) != (b.ms > 0) || (a.ratio / b.ratio - 1.0).abs() > 0.06 || !same_color(a, b) {
        return false;
    }
    // Video baru dianggap mirip kalau durasinya juga nyaris sama.
    if a.ms > 0 { bits <= 14 && a.ms.abs_diff(b.ms) <= 700 } else { bits <= 9 }
}

/// Kelompok mirip; di tiap kelompok yang terbesar lebih dulu.
pub fn group(mut v: Vec<Print>) -> Vec<Vec<String>> {
    v.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.key.cmp(&b.key)));
    let mut taken = vec![false; v.len()];
    let mut out = vec![];
    for i in 0..v.len() {
        if taken[i] {
            continue;
        }
        let mut g = vec![v[i].key.clone()];
        for j in i + 1..v.len() {
            if !taken[j] && alike(&v[i], &v[j]) {
                taken[j] = true;
                g.push(v[j].key.clone());
            }
        }
        if g.len() > 1 {
            out.push(g);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img(w: usize, h: usize, f: impl Fn(f32, f32) -> f32) -> Vec<u8> {
        (0..w * h).flat_map(|i| {
            let v = f((i % w) as f32 / w as f32, (i / w) as f32 / h as f32) as u8;
            [v, v, v, 255]
        }).collect()
    }
    #[test]
    fn resized_matches_and_others_do_not() {
        let a = |x: f32, y: f32| 120.0 + 100.0 * (x * 9.0).sin() * (y * 7.0).cos();
        let b = |x: f32, y: f32| 120.0 + 100.0 * (x * 3.0 + 1.0).cos() * (y * 11.0).sin();
        let p = |k: &str, w, h, d: Vec<u8>, ms| Print { key: k.into(), size: (w * h) as u64, hash: fingerprint(w, h, &d).unwrap(), color: colors(w, h, &d), ratio: w as f32 / h as f32, ms };
        let v = vec![
            p("besar", 128, 96, img(128, 96, a), 0),
            p("kecil", 64, 48, img(64, 48, a), 0),
            p("warna beda", 128, 96, img(128, 96, a).chunks(4).flat_map(|c| [c[0] / 3, c[1], c[2] / 2, 255]).collect(), 0),
            p("lain", 128, 96, img(128, 96, b), 0),
            p("video1", 128, 96, img(128, 96, a), 60_000),
            p("video2", 64, 48, img(64, 48, a), 60_300),
            p("video beda durasi", 64, 48, img(64, 48, a), 95_000),
        ];
        assert_eq!(group(v), vec![vec!["besar".to_string(), "kecil".into()], vec!["video1".into(), "video2".into()]]);
        assert!(fingerprint(64, 48, &img(64, 48, |_, _| 10.0)).is_none());
    }
}
