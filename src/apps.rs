//! Aplikasi terpasang dan kapan terakhir dibuka, dibaca dari catatan Windows.

use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, Default)]
pub struct AppInfo {
    pub name: String,
    pub publisher: String,
    /// Perkiraan ukuran menurut pemasangnya; 0 kalau tidak dicatat.
    pub size: u64,
    pub folder: String,
    pub uninstall: String,
    pub last: Option<SystemTime>,
    /// Catatan alamat ikon dari pemasangnya
    pub icon: String,
    /// Nama kuncinya di catatan Windows; untuk paket MSI berupa {GUID}
    pub key: String,
}

/// "C:\\a\\b.exe,-3" jadi alamat dan nomor ikonnya.
pub fn icon_spec(s: &str) -> Option<(String, i32)> {
    let s = s.trim();
    let (p, n) = match s.rsplit_once(',') { Some((a, b)) if b.trim().parse::<i32>().is_ok() => (a, b.trim().parse().unwrap()), _ => (s, 0) };
    let p = p.trim().trim_matches('"').trim();
    (!p.is_empty()).then(|| (p.to_string(), n))
}

/// {12345678-ABCD-...} ditulis terbalik per bagian di catatan Windows Installer.
pub fn packed(guid: &str) -> Option<String> {
    let g: Vec<&str> = guid.strip_prefix('{')?.strip_suffix('}')?.split('-').collect();
    if g.iter().map(|x| x.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] || !g.iter().all(|x| x.chars().all(|c| c.is_ascii_hexdigit())) { return None; }
    let mut out: String = g[..3].iter().flat_map(|x| x.chars().rev()).collect();
    for x in &g[3..] { for c in x.as_bytes().chunks(2) { out.push(c[1] as char); out.push(c[0] as char); } }
    Some(out)
}

/// Seberapa cocok nama program atau pintasan dengan nama aplikasinya; 0 berarti bukan.
pub fn alike(app: &str, file: &str) -> usize {
    let f = |s: &str| -> String { s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() };
    let (a, b) = (f(app), f(file));
    let bad = ["unins", "uninst", "update", "setup", "crash", "helper", "report", "install", "readme", "website"];
    if b.len() < 3 || bad.iter().any(|w| b.contains(w) && !a.contains(w)) { return 0; }
    if a == b { 1000 } else if a.starts_with(&b) || b.starts_with(&a) { 500 + b.len().min(a.len()) } else if a.contains(&b) { 200 + b.len() } else { 0 }
}

/// Pecah perintah copot jadi program dan argumennya.
pub fn split_command(c: &str) -> Option<(String, String)> {
    let c = c.trim();
    let (exe, args) = if let Some(r) = c.strip_prefix('"') {
        let i = r.find('"')?;
        (r[..i].to_string(), r[i + 1..].trim().to_string())
    } else {
        // Alamat tanpa kutip yang mengandung spasi: potong setelah ".exe".
        let i = c.to_ascii_lowercase().find(".exe").map(|i| i + 4).or_else(|| c.find(' ')).unwrap_or(c.len());
        (c[..i].to_string(), c[i..].trim().to_string())
    };
    if exe.is_empty() { return None; }
    // MsiExec /I membuka menu ubah; /X langsung ke proses copot.
    let msi = exe.to_ascii_lowercase().ends_with("msiexec.exe") || exe.eq_ignore_ascii_case("msiexec");
    let args = if msi { args.replacen("/I{", "/X{", 1).replacen("/i{", "/X{", 1) } else { args };
    Some((exe, args))
}

/// Pencopotnya sudah tidak ada di laptop, biasanya karena aplikasinya memang sudah dicopot.
pub fn orphan(a: &AppInfo) -> bool {
    split_command(&a.uninstall).is_some_and(|(e, _)| { let p = std::path::Path::new(&e); p.is_absolute() && !p.exists() })
}

/// Aplikasi lain dari pembuat yang sama dengan ukuran persis sama: Windows menghitung file bersama di keduanya, misalnya Copilot dan Edge.
pub fn shares(v: &[AppInfo], i: usize) -> Option<usize> {
    let a = &v[i];
    if a.size < 50 << 20 || a.publisher.is_empty() { return None; }
    v.iter().enumerate().position(|(k, b)| k != i && b.size == a.size && b.publisher == a.publisher && b.name != a.name)
}

/// Tinggal catatannya saja: pencopot dan foldernya sama-sama sudah hilang.
pub fn ghost(a: &AppInfo) -> bool {
    orphan(a) && (a.folder.trim().is_empty() || !std::path::Path::new(&a.folder).exists())
}

/// Nama di catatan UserAssist disamarkan dengan ROT13.
pub fn rot13(s: &str) -> String {
    s.chars().map(|c| match c {
        'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
        'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
        _ => c,
    }).collect()
}

pub fn filetime(t: u64) -> Option<SystemTime> {
    let t = t.checked_sub(116_444_736_000_000_000)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_micros(t / 10))
}

/// Cocokkan catatan pemakaian (alamat program, waktu) dengan folder pemasangan.
pub fn attach_last_used(apps: &mut [AppInfo], used: &[(String, SystemTime)]) {
    use crate::rules::{inside, norm};
    let used: Vec<_> = used.iter().map(|(p, t)| (norm(p), *t)).collect();
    for a in apps {
        let f = norm(&a.folder);
        // Folder yang terlalu umum tidak dipakai supaya tidak salah cocok.
        if f.matches('/').count() < 2 { continue; }
        a.last = used.iter().filter(|u| inside(&u.0, &f)).map(|u| u.1).max();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands() {
        let s = |c: &str| split_command(c).unwrap();
        assert_eq!(s(r#""C:\Program Files\A B\un.exe" /S"#), (r"C:\Program Files\A B\un.exe".into(), "/S".into()));
        assert_eq!(s(r"C:\Program Files\A B\un.exe /S"), (r"C:\Program Files\A B\un.exe".into(), "/S".into()));
        assert_eq!(s("MsiExec.exe /I{AB-1}"), ("MsiExec.exe".into(), "/X{AB-1}".into()));
        assert!(split_command("").is_none());
        assert_eq!(rot13(&rot13("Abc-9")), "Abc-9");
        assert_eq!(icon_spec(r#""C:\a, b\x.exe",-12"#), Some((r"C:\a, b\x.exe".into(), -12)));
        assert_eq!(icon_spec(r"C:\a\x.ico"), Some((r"C:\a\x.ico".into(), 0)));
        assert_eq!(icon_spec(" "), None);
        assert_eq!(packed("{90160000-008C-0000-1000-0000000FF1CE}").unwrap(), "00006109C80000000100000000F01FEC");
        assert!(packed("Laragon_is1").is_none());
        assert!(alike("Laragon 6.0.0", "laragon") > alike("Laragon 6.0.0", "ragon") && alike("Laragon", "unins000") == 0);
    }
    #[test]
    fn sisa_catatan() {
        let here = std::env::current_exe().unwrap().display().to_string();
        let dir = std::env::temp_dir().display().to_string();
        let mk = |u: String, f: &str| AppInfo { uninstall: u, folder: f.into(), ..Default::default() };
        let gone = std::env::temp_dir().join("tidak-ada-rapiin").join("un.exe").display().to_string();
        assert!(!orphan(&mk(format!("\"{here}\" /S"), "")) && !orphan(&mk("MsiExec.exe /X{A}".into(), "")));
        assert!(ghost(&mk(format!("\"{gone}\" /S"), "")) && !ghost(&mk(format!("\"{gone}\" /S"), &dir)));
    }
    #[test]
    fn ukuran_bersama() {
        let mk = |n: &str, p: &str, s: u64| AppInfo { name: n.into(), publisher: p.into(), size: s << 20, ..Default::default() };
        let v = [mk("Copilot", "MS", 3800), mk("Edge", "MS", 3800), mk("Lain", "X", 3800), mk("Kecil", "MS", 3), mk("Kecil 2", "MS", 3)];
        assert_eq!((0..5).map(|i| shares(&v, i)).collect::<Vec<_>>(), [Some(1), Some(0), None, None, None]);
    }
    #[test]
    fn last_used() {
        let t = SystemTime::now();
        let mk = |f: &str| AppInfo { folder: f.into(), ..Default::default() };
        let mut v = [mk(r"C:\Program Files\Figma"), mk(r"C:\Program Files"), mk(r"C:\Program Files\Fig"), mk("")];
        attach_last_used(&mut v, &[(r"C:\Program Files\Figma\app\Figma.exe".into(), t)]);
        assert_eq!(v.iter().map(|a| a.last.is_some()).collect::<Vec<_>>(), [true, false, false, false]);
    }
}
