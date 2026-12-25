//! Mencari kata di dalam dokumen. Teksnya dibaca sekali lalu disimpan di laptop ini saja, supaya pencarian berikutnya cepat.

use crate::office::{self, Doc, Line};
use crate::rules::ext_of;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

const KINDS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "txt", "md", "csv", "log", "srt", "tex", "html", "htm", "ipynb", "json", "rtf"];
const KEEP: usize = 400_000;

pub fn fits(name_low: &str, size: u64) -> bool {
    let e = ext_of(name_low);
    KINDS.contains(&e) && size > 0 && size < if e == "pdf" || office::KINDS.contains(&e) { 60 << 20 } else { 5 << 20 }
}

fn home() -> Option<PathBuf> {
    Some(crate::platform::known("Local")?.join("Rapiin").join("isi"))
}

/// Dipanggil saat fiturnya dimatikan.
pub fn forget() {
    if let Some(d) = home() { let _ = std::fs::remove_dir_all(d); }
}

fn pdf(b: &[u8]) -> Option<String> {
    // PDF rusak bisa membuat pembacanya berhenti mendadak; itu tidak boleh menghentikan pencarian.
    std::panic::catch_unwind(|| {
        let d = lopdf::Document::load_mem(b).ok()?;
        let mut out = String::new();
        for n in d.get_pages().keys() {
            if let Ok(t) = d.extract_text(&[*n]) { out += &t; out.push(' '); }
            if out.len() > KEEP { break; }
        }
        Some(out)
    }).ok().flatten()
}

fn text(p: &Path) -> String {
    let n = p.to_string_lossy().to_lowercase().replace('\\', "/");
    let e = ext_of(&n);
    if office::KINDS.contains(&e) {
        let mut out = String::new();
        match office::read(p) {
            Ok(Doc::Lines(l)) => for x in l { match x { Line::Title(t) | Line::Head(t) | Line::Text(t) | Line::Item(t) => { out += &t; } Line::Row(r) => out += &r.join(" ") } out.push(' '); },
            Ok(Doc::Sheets(s)) => for r in s.iter().flat_map(|s| &s.rows) { for c in r { out += c; out.push(' '); } if out.len() > KEEP { break; } },
            Err(_) => {}
        }
        return out;
    }
    let mut b = vec![];
    if std::fs::File::open(p).and_then(|f| f.take(60 << 20).read_to_end(&mut b)).is_err() { return String::new(); }
    if e == "pdf" { pdf(&b).unwrap_or_default() } else { String::from_utf8_lossy(&b).into_owned() }
}

/// Huruf kecil dan spasi tunggal, supaya kata yang terpotong baris tetap ketemu.
fn flat(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(KEEP));
    for w in s.split_whitespace() {
        if out.len() + w.len() > KEEP { break; }
        if !out.is_empty() { out.push(' '); }
        out += &w.to_lowercase();
    }
    out
}

fn stored(p: &Path, size: u64, t: Option<SystemTime>) -> String {
    let secs = t.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let f = home().map(|d| d.join(blake3::hash(format!("{}|{size}|{secs}", p.display()).as_bytes()).to_hex().as_str()));
    if let Some(s) = f.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) { return s; }
    let s = flat(&text(p));
    if let Some(f) = f { let _ = f.parent().map(std::fs::create_dir_all); let _ = std::fs::write(f, &s); }
    s
}

/// Potongan kalimat di sekitar kata yang dicari.
fn around(s: &str, w: &str) -> String {
    let i = s.find(w).unwrap_or(0);
    let mut a = i.saturating_sub(36);
    while !s.is_char_boundary(a) { a -= 1; }
    let t: String = s[a..].chars().take(110).collect();
    let t = if a > 0 { t.split_once(' ').map_or(t.clone(), |x| x.1.to_string()) } else { t };
    format!("{}{}...", if a > 0 { "..." } else { "" }, t)
}

/// `tell(sudah, semua, ketemu)`
pub fn search(list: Vec<(PathBuf, u64, Option<SystemTime>)>, words: &[String], stop: &AtomicBool, mut tell: impl FnMut(usize, usize, Vec<(PathBuf, String)>)) {
    let all = list.len();
    let (mut got, mut last) = (vec![], std::time::Instant::now());
    for (i, (p, size, t)) in list.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) { return; }
        let s = stored(&p, size, t);
        if words.iter().all(|w| s.contains(w.as_str())) { got.push((p, around(&s, &words[0]))); }
        if last.elapsed().as_millis() > 250 { tell(i + 1, all, std::mem::take(&mut got)); last = std::time::Instant::now(); }
    }
    tell(all, all, got);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rapi_dan_potongan() {
        let s = flat("Bab 1\n  Pendahuluan   Klasifikasi\tKESIAPAN pranikah dengan random forest pada data survei mahasiswa tingkat akhir");
        assert!(s.contains("pendahuluan klasifikasi kesiapan"));
        assert!(around(&s, "random forest").contains("random forest"));
        assert!(fits("a.pdf", 10) && !fits("a.mp4", 10) && !fits("a.txt", 9 << 20));
        assert!(pdf(b"bukan pdf").is_none());
    }
}
