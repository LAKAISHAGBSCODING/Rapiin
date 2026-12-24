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
