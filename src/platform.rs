//! Bagian yang bicara langsung dengan Windows. Versi non-Windows hanya untuk pengujian.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};
    use windows::core::{implement, Interface, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{E_ABORT, HWND};
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    pub struct Com;
    impl Com {
        pub fn new() -> Self {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            }
            Com
        }
    }

    /// Menolak penghapusan yang tidak lewat Recycle Bin (drive tanpa Recycle Bin,
    /// file terlalu besar, atau Recycle Bin dimatikan di pengaturan Windows).
    #[implement(IFileOperationProgressSink)]
    struct OnlyRecycle;

    type R = windows::core::Result<()>;
    type Item<'a> = Option<&'a IShellItem>;
    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
        fn StartOperations(&self) -> R { Ok(()) }
        fn FinishOperations(&self, _: HRESULT) -> R { Ok(()) }
        fn PreRenameItem(&self, _: u32, _: Item, _: &PCWSTR) -> R { Ok(()) }
        fn PostRenameItem(&self, _: u32, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> R { Ok(()) }
        fn PreMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> R { Ok(()) }
        fn PostMoveItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> R { Ok(()) }
        fn PreCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR) -> R { Ok(()) }
        fn PostCopyItem(&self, _: u32, _: Item, _: Item, _: &PCWSTR, _: HRESULT, _: Item) -> R { Ok(()) }
        fn PreDeleteItem(&self, flags: u32, _: Item) -> R {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { Err(E_ABORT.into()) } else { Ok(()) }
        }
        fn PostDeleteItem(&self, _: u32, _: Item, _: HRESULT, _: Item) -> R { Ok(()) }
        fn PreNewItem(&self, _: u32, _: Item, _: &PCWSTR) -> R { Ok(()) }
        fn PostNewItem(&self, _: u32, _: Item, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Item) -> R { Ok(()) }
        fn UpdateProgress(&self, _: u32, _: u32) -> R { Ok(()) }
        fn ResetTimer(&self) -> R { Ok(()) }
        fn PauseTimer(&self) -> R { Ok(()) }
        fn ResumeTimer(&self) -> R { Ok(()) }
    }

    /// File sedang dibuka aplikasi lain?
    pub fn busy(p: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        match std::fs::OpenOptions::new().access_mode(DELETE).share_mode(0).open(p) {
            Err(e) => matches!(e.raw_os_error(), Some(32) | Some(33)),
            Ok(_) => false,
        }
    }

    pub fn recycle(p: &Path) -> Result<(), String> {
        let s = p.to_string_lossy();
        let b = s.as_bytes();
        if b.len() < 3 || b[1] != b':' {
            return Err("Folder jaringan tidak punya Recycle Bin".into());
        }
        let root = wide(std::ffi::OsStr::new(&s[..3]));
        // 3 = DRIVE_FIXED
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 {
            return Err("Flashdisk/drive jaringan tidak punya Recycle Bin".into());
        }
        if busy(p) {
            return Err("Sedang dibuka aplikasi lain".into());
        }
        let run = || -> windows::core::Result<bool> {
            unsafe {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                op.SetOperationFlags(
                    FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI
                        | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE,
                )?;
                let w = wide(p.as_os_str());
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)?;
                let sink: IFileOperationProgressSink = OnlyRecycle.into();
                op.DeleteItem(&item, &sink)?;
                op.PerformOperations()?;
                Ok(op.GetAnyOperationsAborted()?.as_bool())
            }
        };
        match run() {
            Ok(false) if !p.exists() => Ok(()),
            Ok(_) => Err("Tidak bisa masuk Recycle Bin, jadi file dibiarkan".into()),
            Err(e) if p.exists() => Err(format!("Ditolak Windows ({:#010x}), file dibiarkan", e.code().0)),
            Err(_) => Ok(()),
        }
    }

    /// Thumbnail dari Windows sendiri (foto, video, PDF, ikon aplikasi). RGBA premultiplied.
    pub fn thumbnail(p: &Path, icon_only: bool) -> Option<(usize, usize, Vec<u8>)> {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let w = wide(p.as_os_str());
            let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
            let flags = if icon_only { SIIGBF_ICONONLY } else { SIIGBF_RESIZETOFIT };
            let bmp = f.GetImage(SIZE { cx: 256, cy: 256 }, flags).ok()?;
            let mut b = BITMAP::default();
            let got = GetObjectW(bmp, std::mem::size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _));
            let (x, y) = (b.bmWidth, b.bmHeight.abs());
            let mut out = None;
            if got != 0 && x > 0 && y > 0 && x <= 1024 && y <= 1024 {
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = x;
                info.bmiHeader.biHeight = -y;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let mut px = vec![0u8; (x * y * 4) as usize];
                let dc = CreateCompatibleDC(None);
                let n = GetDIBits(dc, bmp, 0, y as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
                let _ = DeleteDC(dc);
                // Gambar kosong berarti Windows tidak punya thumbnail-nya.
                if n != 0 && px.iter().any(|b| *b != 0) {
                    let opaque = px.chunks_exact(4).all(|c| c[3] == 0);
                    for c in px.chunks_exact_mut(4) {
                        c.swap(0, 2);
                        if opaque { c[3] = 255; }
                    }
                    out = Some((x as usize, y as usize, px));
                }
            }
            let _ = DeleteObject(bmp);
            out
        }
    }

    pub fn open(p: &Path) {
        let w = wide(p.as_os_str());
        unsafe {
            ShellExecuteW(HWND::default(), windows::core::w!("open"), PCWSTR(w.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    }
    pub fn reveal(p: &Path) {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
    pub fn open_recycle_bin() {
        let _ = std::process::Command::new("explorer.exe").arg("shell:RecycleBinFolder").spawn();
    }

    /// Semua drive tetap: C:\, D:\, dan seterusnya. Flashdisk dan drive jaringan tidak ikut.
    pub fn drives() -> Vec<PathBuf> {
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char))
            .filter(|d| {
                let w = wide(std::ffi::OsStr::new(d));
                unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 }
            })
            .map(PathBuf::from).collect()
    }

    /// Status kesehatan drive menurut Windows, tanpa perlu hak admin.
    pub fn drive_health() -> Option<Vec<crate::health::Drive>> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Disk {
            friendly_name: Option<String>,
            media_type: Option<u16>,
            health_status: Option<u16>,
        }
        let com = wmi::COMLibrary::new().ok()?;
        let c = wmi::WMIConnection::with_namespace_path("ROOT\\Microsoft\\Windows\\Storage", com).ok()?;
        let v: Vec<Disk> = c.raw_query("SELECT FriendlyName, MediaType, HealthStatus FROM MSFT_PhysicalDisk").ok()?;
        Some(v.into_iter().map(|d| crate::health::Drive {
            name: d.friendly_name.unwrap_or_else(|| "Drive".into()),
            kind: match d.media_type { Some(3) => "HDD", Some(4) => "SSD", _ => "Drive" },
            ok: match d.health_status { Some(0) => Some(true), Some(1 | 2) => Some(false), _ => None },
        }).collect())
    }
    /// (menganggur, total) sejak laptop menyala
    pub fn cpu_times() -> (u64, u64) {
        use windows::Win32::Foundation::FILETIME;
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let ok = unsafe { windows::Win32::System::Threading::GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_ok();
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // waktu kernel sudah termasuk waktu menganggur
        if ok { (n(i), n(k) + n(u)) } else { (0, 0) }
    }
    pub fn cpu_name() -> String {
        use windows::core::w;
        use windows::Win32::System::Registry::*;
        let mut buf = [0u16; 128];
        let mut len = std::mem::size_of_val(&buf) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString"),
                RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len))
        };
        if r.is_err() { return "Prosesor".into(); }
        String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string()
    }
    pub fn task_manager() {
        unsafe {
            ShellExecuteW(HWND::default(), windows::core::w!("open"), windows::core::w!("taskmgr.exe"), None, None, SW_SHOWNORMAL);
        }
    }

    /// (sisa, kapasitas) sebuah drive
    pub fn space(d: &Path) -> Option<(u64, u64)> {
        let (mut free, mut total) = (0u64, 0u64);
        let w = wide(d.as_os_str());
        unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None).ok()? };
        Some((free, total))
    }

    pub fn known(which: &str) -> Option<PathBuf> {
        let id = match which {
            "Downloads" => FOLDERID_Downloads,
            "Documents" => FOLDERID_Documents,
            "Desktop" => FOLDERID_Desktop,
            "Pictures" => FOLDERID_Pictures,
            "Videos" => FOLDERID_Videos,
            "Programs" => FOLDERID_Programs,
            "Local" => FOLDERID_LocalAppData,
            "Roaming" => FOLDERID_RoamingAppData,
            _ => return None,
        };
        unsafe {
            let p = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s.map(PathBuf::from)
        }
    }

    fn target() -> Option<PathBuf> {
        Some(known("Local")?.join("Programs").join("Rapiin").join("Rapiin.exe"))
    }
    pub fn installed_here() -> bool {
        let (Some(t), Ok(me)) = (target(), std::env::current_exe()) else { return false };
        crate::rules::norm_path(&t) == crate::rules::norm_path(&me)
    }
    pub fn older_installed() -> bool {
        target().is_some_and(|t| t.exists())
    }
    fn links() -> Vec<PathBuf> {
        ["Programs", "Desktop"].iter().filter_map(|k| known(k)).map(|d| d.join("Rapiin.lnk")).collect()
    }
    pub fn install() -> Result<PathBuf, String> {
        let t = target().ok_or("Folder pemasangan tidak ditemukan")?;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(t.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::copy(&me, &t).map_err(|e| format!("Gagal menyalin (tutup Rapiin yang lain dulu): {e}"))?;
        let _com = Com::new();
        for l in links() {
            let make = || -> windows::core::Result<()> {
                unsafe {
                    let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                    let (w, d) = (wide(t.as_os_str()), wide(t.parent().unwrap().as_os_str()));
                    s.SetPath(PCWSTR(w.as_ptr()))?;
                    s.SetWorkingDirectory(PCWSTR(d.as_ptr()))?;
                    let f: IPersistFile = s.cast()?;
                    let lw = wide(l.as_os_str());
                    f.Save(PCWSTR(lw.as_ptr()), true)
                }
            };
            make().map_err(|e| format!("Pintasan gagal dibuat: {e}"))?;
        }
        Ok(t)
    }
    /// Hapus pintasan lalu tunjukkan programnya, karena .exe yang sedang jalan tidak bisa menghapus dirinya.
    pub fn uninstall() {
        for l in links() {
            let _ = std::fs::remove_file(l);
        }
        if let Some(t) = target() {
            reveal(&t);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct Com;
    impl Com {
        pub fn new() -> Self { Com }
    }
    /// Pengujian: dipindah ke $RAPIIN_TRASH.
    pub fn recycle(p: &Path) -> Result<(), String> {
        let t = PathBuf::from(std::env::var("RAPIIN_TRASH").map_err(|_| "Tidak didukung di sistem ini")?);
        std::fs::rename(p, t.join(p.file_name().unwrap())).map_err(|e| e.to_string())
    }
    pub fn thumbnail(_: &Path, _: bool) -> Option<(usize, usize, Vec<u8>)> { None }
    pub fn open(p: &Path) { println!("OPEN {}", p.display()); }
    pub fn reveal(_: &Path) {}
    pub fn open_recycle_bin() {}
    pub fn known(which: &str) -> Option<PathBuf> {
        let h = PathBuf::from(std::env::var("HOME").ok()?);
        Some(if which == "Roaming" { h.join(".config") } else { h.join(which) })
    }
    pub fn installed_here() -> bool { std::env::var("RAPIIN_INSTALLED").is_ok() }
    pub fn older_installed() -> bool { false }
    pub fn task_manager() {}
    pub fn cpu_name() -> String { "Prosesor".into() }
    pub fn cpu_times() -> (u64, u64) {
        let s = std::fs::read_to_string("/proc/stat").unwrap_or_default();
        let v: Vec<u64> = s.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
        (v.get(3).copied().unwrap_or(0), v.iter().sum())
    }
    pub fn drive_health() -> Option<Vec<crate::health::Drive>> {
        Some(vec![crate::health::Drive { name: "Contoh NVMe 512GB".into(), kind: "SSD", ok: Some(true) }])
    }
    pub fn space(_: &Path) -> Option<(u64, u64)> { Some((62_000_000_000, 512_000_000_000)) }
    pub fn drives() -> Vec<PathBuf> { std::env::var("RAPIIN_DRIVE").map(|d| vec![d.into()]).unwrap_or_default() }
    pub fn install() -> Result<PathBuf, String> { Err("Hanya untuk Windows".into()) }
    pub fn uninstall() {}
}

pub use imp::*;
