//! Isi Word, Excel, dan PowerPoint (docx, xlsx, pptx) untuk dibaca cepat. Tata letak aslinya tidak ikut.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub enum Line {
    Title(String),
    Head(String),
    Text(String),
    Item(String),
    Row(Vec<String>),
}
pub struct Sheet { pub name: String, pub rows: Vec<Vec<String>>, pub more: bool }
pub enum Doc { Lines(Vec<Line>), Sheets(Vec<Sheet>) }

pub const KINDS: &[&str] = &["docx", "xlsx", "pptx"];
const MAX_ROWS: usize = 5000;
const MAX_COLS: usize = 60;

enum Tok<'a> { Open(&'a str, &'a str, bool), Close(&'a str), Text(&'a str) }

/// Pembaca XML kecil: cukup untuk berkas Office, yang selalu rapi.
fn walk<'a>(x: &'a str, mut f: impl FnMut(Tok<'a>)) {
    let mut s = x;
    while let Some(i) = s.find('<') {
        if i > 0 { f(Tok::Text(&s[..i])); }
        s = &s[i..];
        if s.starts_with("<!--") { s = s.find("-->").map_or("", |k| &s[k + 3..]); continue; }
        let Some(j) = s.find('>') else { return };
        let t = &s[1..j];
        s = &s[j + 1..];
        if t.starts_with(['?', '!']) { continue; }
        let local = |n: &'a str| n.rsplit(':').next().unwrap_or(n);
        if let Some(n) = t.strip_prefix('/') { f(Tok::Close(local(n.trim()))); continue; }
        let (t, own) = match t.strip_suffix('/') { Some(t) => (t, true), None => (t, false) };
        let (n, a) = t.split_once(|c: char| c.is_whitespace()).unwrap_or((t, ""));
        f(Tok::Open(local(n), a, own));
    }
}

fn attr(a: &str, k: &str) -> Option<String> {
    let mut s = a;
    while let Some(e) = s.find('=') {
        let name = s[..e].trim();
        let r = s[e + 1..].trim_start();
        let q = r.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let end = r[1..].find(q)? + 1;
        if name == k || name.rsplit(':').next() == Some(k) && !k.contains(':') { return Some(plain(&r[1..end])); }
        s = &r[end + 1..];
    }
    None
}

fn plain(s: &str) -> String {
    if !s.contains('&') { return s.into(); }
    let mut out = String::new();
    let mut s = s;
    while let Some(i) = s.find('&') {
        out += &s[..i];
        let Some(j) = s[i..].find(';').filter(|j| *j < 12) else { out.push('&'); s = &s[i + 1..]; continue };
        let e = &s[i + 1..i + j];
        match e {
            "amp" => out.push('&'), "lt" => out.push('<'), "gt" => out.push('>'), "quot" => out.push('"'), "apos" => out.push('\''),
            _ => {
                let n = e.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or_else(|| e.strip_prefix('#').map(|d| d.parse()));
                if let Some(c) = n.and_then(|n| n.ok()).and_then(char::from_u32) { out.push(c); }
            }
        }
        s = &s[i + j + 1..];
    }
    out + s
}

struct Pack(zip::ZipArchive<std::io::BufReader<std::fs::File>>);
impl Pack {
    fn xml(&mut self, n: &str) -> Option<String> {
        let mut b = vec![];
        self.0.by_name(n).ok()?.take(80 << 20).read_to_end(&mut b).ok()?;
        Some(String::from_utf8_lossy(&b).into_owned())
    }
    fn links(&mut self, n: &str) -> HashMap<String, String> {
        let mut m = HashMap::new();
        if let Some(x) = self.xml(n) { walk(&x, |t| if let Tok::Open("Relationship", a, _) = t { if let (Some(i), Some(t)) = (attr(a, "Id"), attr(a, "Target")) { m.insert(i, t); } }); }
        m
    }
}

pub fn read(p: &Path) -> Result<Doc, String> {
    let f = std::fs::File::open(p).map_err(|e| crate::why::Cause::from_io(&e).text())?;
    let z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| "Dokumennya rusak atau dikunci kata sandi.")?;
    let mut z = Pack(z);
    match crate::rules::ext_of(&p.to_string_lossy().to_lowercase().replace('\\', "/")) {
        "xlsx" => sheets(&mut z),
        "pptx" => slides(&mut z),
        _ => word(&z.xml("word/document.xml").ok_or("Isi dokumennya tidak ditemukan.")?),
    }
}

fn word(x: &str) -> Result<Doc, String> {
    let mut out = vec![];
    let (mut text, mut style, mut list, mut on) = (String::new(), String::new(), false, false);
    let (mut depth, mut row, mut cell) = (0, vec![], String::new());
    walk(x, |t| match t {
        Tok::Open("p", _, false) => { text.clear(); style.clear(); list = false; }
        Tok::Open("pStyle", a, _) => style = attr(a, "val").unwrap_or_default().to_lowercase(),
        Tok::Open("numPr", ..) => list = true,
        Tok::Open("t", _, false) => on = true,
        Tok::Close("t") => on = false,
        Tok::Open("tab", ..) => text.push(' '),
        Tok::Open("br", ..) | Tok::Open("cr", ..) => text.push('\n'),
        Tok::Open("blip", ..) => text.push_str("[gambar]"),
        Tok::Text(s) if on => text += &plain(s),
        Tok::Open("tbl", ..) => depth += 1,
        Tok::Close("tbl") => depth -= 1,
        Tok::Open("tr", ..) if depth == 1 => row.clear(),
        Tok::Open("tc", ..) if depth == 1 => cell.clear(),
        Tok::Close("tc") if depth == 1 => row.push(std::mem::take(&mut cell)),
        Tok::Close("tr") if depth == 1 => out.push(Line::Row(std::mem::take(&mut row))),
        Tok::Close("p") => {
            let s = text.trim().to_string();
            if depth > 0 { if !s.is_empty() { if !cell.is_empty() { cell.push('\n'); } cell += &s; } }
            else if style.contains("title") || style == "judul" { out.push(Line::Title(s)) }
            else if style.starts_with("heading") || style.starts_with("judul") { out.push(Line::Head(s)) }
            else if (list || style.starts_with("list")) && !s.is_empty() { out.push(Line::Item(s)) }
            else { out.push(Line::Text(s)) }
        }
        _ => {}
    });
    Ok(Doc::Lines(out))
}

fn slides(z: &mut Pack) -> Result<Doc, String> {
    let rel = z.links("ppt/_rels/presentation.xml.rels");
    let mut order = vec![];
    if let Some(x) = z.xml("ppt/presentation.xml") { walk(&x, |t| if let Tok::Open("sldId", a, _) = t { if let Some(i) = attr(a, "r:id") { order.push(i); } }); }
    let mut out = vec![];
    for (k, id) in order.iter().enumerate() {
        out.push(Line::Head(format!("Slide {}", k + 1)));
        let Some(x) = rel.get(id).and_then(|t| z.xml(&format!("ppt/{}", t.trim_start_matches("/ppt/")))) else { continue };
        let (mut text, mut on, mut first) = (String::new(), false, true);
        walk(&x, |t| match t {
            Tok::Open("p", _, false) => text.clear(),
            Tok::Open("t", _, false) => on = true,
            Tok::Close("t") => on = false,
            Tok::Open("br", ..) => text.push('\n'),
            Tok::Text(s) if on => text += &plain(s),
            Tok::Close("p") => { let s = text.trim(); if !s.is_empty() { out.push(if first { Line::Title(s.into()) } else { Line::Text(s.into()) }); first = false; } }
            _ => {}
        });
    }
    if out.is_empty() { Err("Presentasinya kosong.".into()) } else { Ok(Doc::Lines(out)) }
}

/// Kolom dari alamat sel: "B12" = 1
fn column(r: &str) -> Option<usize> {
    let n = r.bytes().take_while(|b| b.is_ascii_alphabetic()).fold(0usize, |a, b| a.saturating_mul(26).saturating_add((b.to_ascii_uppercase() - b'A') as usize + 1));
    n.checked_sub(1)
}

fn date(n: f64, time: bool) -> Option<String> {
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?.and_hms_opt(0, 0, 0)?;
    let d = base.checked_add_signed(chrono::Duration::seconds((n * 86400.0).round() as i64))?;
    Some(d.format(if n < 1.0 { "%H:%M" } else if time && n.fract() != 0.0 { "%d/%m/%Y %H:%M" } else { "%d/%m/%Y" }).to_string())
}

fn number(v: &str) -> String {
    match v.parse::<f64>() {
        Ok(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{n:.0}"),
        Ok(n) => { let s = format!("{n:.6}"); s.trim_end_matches('0').trim_end_matches('.').replace('.', ",") }
        Err(_) => v.into(),
    }
}

fn sheets(z: &mut Pack) -> Result<Doc, String> {
    let mut words: Vec<String> = vec![];
    if let Some(x) = z.xml("xl/sharedStrings.xml") {
        let (mut on, mut skip) = (false, false);
        walk(&x, |t| match t {
            Tok::Open("si", _, own) => { words.push(String::new()); let _ = own; }
            Tok::Open("rPh", ..) => skip = true, Tok::Close("rPh") => skip = false,
            Tok::Open("t", _, false) => on = true, Tok::Close("t") => on = false,
            Tok::Text(s) if on && !skip => if let Some(w) = words.last_mut() { *w += &plain(s); },
            _ => {}
        });
    }
    // Gaya mana saja yang berarti tanggal
    let mut dates: Vec<bool> = vec![];
    if let Some(x) = z.xml("xl/styles.xml") {
        let (mut own, mut xfs) = (HashMap::new(), false);
        walk(&x, |t| match t {
            Tok::Open("numFmt", a, _) => if let (Some(i), Some(c)) = (attr(a, "numFmtId"), attr(a, "formatCode")) {
                let mut q = false;
                let c: String = c.to_lowercase().chars().filter(|c| { if *c == '"' { q = !q; } !q }).collect();
                own.insert(i, c.contains('y') || c.contains("dd") || c.contains("hh") || c.contains("mmm"));
            },
            Tok::Open("cellXfs", ..) => xfs = true, Tok::Close("cellXfs") => xfs = false,
            Tok::Open("xf", a, _) if xfs => {
                let i = attr(a, "numFmtId").unwrap_or_default();
                dates.push(own.get(&i).copied().unwrap_or_else(|| i.parse::<u32>().is_ok_and(|n| (14..=22).contains(&n) || (45..=47).contains(&n))));
            }
            _ => {}
        });
    }
    let rel = z.links("xl/_rels/workbook.xml.rels");
    let mut names = vec![];
    if let Some(x) = z.xml("xl/workbook.xml") { walk(&x, |t| if let Tok::Open("sheet", a, _) = t { if let (Some(n), Some(i)) = (attr(a, "name"), attr(a, "r:id")) { names.push((n, i)); } }); }
    let mut out = vec![];
    for (name, id) in names.into_iter().take(40) {
        let Some(x) = rel.get(&id).and_then(|t| z.xml(&match t.strip_prefix('/') { Some(t) => t.to_string(), None => format!("xl/{t}") })) else { continue };
        let mut rows: Vec<Vec<String>> = vec![];
        let (mut at, mut kind, mut style, mut val, mut on, mut more) = (0usize, String::new(), 0usize, String::new(), false, false);
        walk(&x, |t| {
            if more { return; }
            match t {
                Tok::Open("row", a, own) => {
                    let n = attr(a, "r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(rows.len() + 1);
                    if n > MAX_ROWS { more = true; return; }
                    while rows.len() < n.max(1) { rows.push(vec![]); }
                    let _ = own;
                    at = 0;
                }
                Tok::Open("c", a, own) => {
                    if let Some(c) = attr(a, "r").and_then(|r| column(&r)) { at = c; }
                    kind = attr(a, "t").unwrap_or_default();
                    style = attr(a, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
                    val.clear();
                    if own { at += 1; }
                }
                Tok::Open("v", _, false) | Tok::Open("t", _, false) => on = true,
                Tok::Close("v") | Tok::Close("t") => on = false,
                Tok::Text(s) if on => val += &plain(s),
                Tok::Close("c") => {
                    let s = match kind.as_str() {
                        "s" => val.parse::<usize>().ok().and_then(|i| words.get(i)).cloned().unwrap_or_default(),
                        "b" => if val == "1" { "BENAR".into() } else { "SALAH".into() },
                        "str" | "inlineStr" | "e" | "d" => val.clone(),
                        _ => match val.parse::<f64>() { Ok(n) if dates.get(style) == Some(&true) => date(n, true).unwrap_or_else(|| number(&val)), _ => number(&val) },
                    };
                    if at < MAX_COLS && !s.is_empty() { if let Some(r) = rows.last_mut() { while r.len() <= at { r.push(String::new()); } r[at] = s; } }
                    at += 1;
                }
                _ => {}
            }
        });
        out.push(Sheet { name, rows, more });
    }
    if out.is_empty() { Err("Tidak ada lembar yang bisa dibaca.".into()) } else { Ok(Doc::Sheets(out)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xml_kecil() {
        assert_eq!(plain("a &amp; b &#39;c&#x27; &lt;d&gt; & e"), "a & b 'c' <d> & e");
        assert_eq!(attr(r#"r:id="rId3" name="Data &amp; Nilai""#, "name").unwrap(), "Data & Nilai");
        assert_eq!(attr(r#"sheetId="1" r:id='rId3'"#, "r:id").unwrap(), "rId3");
        assert_eq!((column("A1"), column("Z9"), column("AA10")), (Some(0), Some(25), Some(26)));
        assert_eq!(date(46016.0, true).unwrap(), "25/12/2025");
        assert_eq!((number("3.0"), number("0.30000000000000004")), ("3".into(), "0,3".into()));
    }
    #[test]
    fn word_kecil() {
        let x = r#"<w:document><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Bab 1</w:t></w:r></w:p><w:p/><w:p><w:r><w:t xml:space="preserve">Halo </w:t></w:r><w:r><w:t>dunia</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#;
        let Ok(Doc::Lines(v)) = word(x) else { panic!() };
        assert!(matches!(&v[0], Line::Head(t) if t == "Bab 1"));
        assert!(matches!(&v[1], Line::Text(t) if t == "Halo dunia"));
        assert!(matches!(&v[2], Line::Row(r) if r == &["a", "b"]));
    }
}
