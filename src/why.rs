//! Alasan sebuah file atau folder tidak bisa dihapus, dalam kalimat yang bisa dimengerti.

#[derive(Clone, Debug, PartialEq)]
pub enum Cause {
    /// panjang alamat terpanjang di dalamnya
    LongPath(usize),
    /// nama aplikasi yang memakainya; kosong kalau tidak ketahuan
    InUse(Vec<String>),
    Denied,
    TooBig,
    NoBin,
    Unknown(u32),
}

/// Batas panjang alamat yang sanggup ditangani Recycle Bin.
pub const MAX_PATH: usize = 260;

impl Cause {
    /// Dari kode error Windows; None kalau kodenya tidak menjelaskan apa-apa.
    pub fn from_code(c: u32) -> Option<Self> {
        Some(match c {
            0x8027_0027 | 0x8007_0020 | 0x8007_0021 => Cause::InUse(vec![]),
            0x8027_0021 | 0x8027_003F | 0x8007_0005 => Cause::Denied,
            0x8027_0037 | 0x8027_000D => Cause::TooBig,
            0x8027_003A => Cause::NoBin,
            _ => return None,
        })
    }

    pub fn from_io(e: &std::io::Error) -> Self {
        match e.raw_os_error() {
            Some(32 | 33) => Cause::InUse(vec![]),
            Some(5 | 19) => Cause::Denied,
            Some(n) => Cause::Unknown(n as u32),
            None => Cause::Unknown(0),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Cause::LongPath(n) => format!("Alamat file di dalamnya kepanjangan ({n} huruf). Recycle Bin Windows cuma sanggup sekitar {MAX_PATH}."),
            Cause::InUse(v) if v.is_empty() => "Sedang dipakai aplikasi lain.".into(),
            Cause::InUse(v) => format!("Sedang dipakai {}.", v.join(", ")),
            Cause::Denied => "Windows menolak aksesnya. Mungkin milik akun lain, atau butuh izin admin.".into(),
            Cause::TooBig => "Ukurannya melebihi kapasitas Recycle Bin.".into(),
            Cause::NoBin => "Drive ini tidak punya Recycle Bin.".into(),
            Cause::Unknown(c) => format!("Windows menolak tanpa penjelasan (kode {c:#010x})."),
        }
    }

    pub fn hint(&self) -> &'static str {
        match self {
            Cause::LongPath(_) => "Pendekkan nama foldernya, lalu coba lagi.",
            Cause::InUse(_) => "Tutup aplikasinya, termasuk terminal dan server, lalu coba lagi.",
            Cause::Denied => "Cek apakah folder itu memang milikmu.",
            Cause::TooBig => "Perbesar kapasitas Recycle Bin di Properties-nya, atau pindahkan ke drive lain.",
            Cause::NoBin => "File sengaja dibiarkan karena akan hilang permanen.",
            Cause::Unknown(_) => "Coba lagi setelah laptop dinyalakan ulang.",
        }
    }

    /// Hapus permanen bisa jadi jalan keluar? Tidak kalau sedang dipakai atau aksesnya ditolak.
    pub fn erasable(&self) -> bool {
        !matches!(self, Cause::InUse(_) | Cause::Denied)
    }
}

/// Alamat terpanjang di dalam folder, dihitung seperti Windows menghitungnya.
pub fn longest(p: &std::path::Path) -> usize {
    walkdir::WalkDir::new(p).into_iter().flatten().map(|e| e.path().to_string_lossy().encode_utf16().count()).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reasons() {
        assert_eq!(Cause::from_code(0x80270027), Some(Cause::InUse(vec![])));
        assert_eq!(Cause::from_code(0x80004001), None);
        assert!(Cause::LongPath(300).erasable() && !Cause::InUse(vec![]).erasable());
        assert!(Cause::InUse(vec!["Node.js".into()]).text().contains("Node.js"));
        let d = std::env::temp_dir().join(format!("rapiin_why_{}", std::process::id()));
        let deep = (0..12).fold(d.clone(), |p, _| p.join("nama-folder-yang-panjang-sekali"));
        std::fs::create_dir_all(&deep).unwrap();
        assert_eq!(longest(&d), deep.to_string_lossy().len());
        assert!(longest(&d) >= MAX_PATH);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
