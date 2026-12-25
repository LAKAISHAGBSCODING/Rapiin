//! Bagian yang bicara langsung dengan Windows. Versi non-Windows hanya untuk pengujian.

use std::path::{Path, PathBuf};

/// Any = thumbnail atau ikon, Icon = ikon saja, Only = hanya thumbnail asli
#[derive(Clone, Copy, PartialEq)]
pub enum Look { Any, Icon, Only }

/// Pekerjaan yang bisa lama dikerjakan di belakang supaya tampilan tidak ikut berhenti.
fn aside(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let _com = imp::Com::new();
        f();
    });
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};
    use crate::why::Cause;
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
    struct OnlyRecycle(std::rc::Rc<std::cell::Cell<u32>>);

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
        fn PostDeleteItem(&self, _: u32, _: Item, hr: HRESULT, _: Item) -> R {
            if hr.is_err() { self.0.set(hr.0 as u32); }
            Ok(())
        }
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

    /// Dibuka aplikasi lain dengan cara yang menghalangi penghapusan. Berlaku juga untuk folder.
    fn held(p: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        let r = std::fs::OpenOptions::new().access_mode(0x0001_0000).share_mode(7).custom_flags(0x0200_0000).open(p);
        matches!(r, Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)))
    }

    /// Nama aplikasi yang sedang memakai file ini, menurut Windows.
    fn holders(p: &Path) -> Vec<String> {
        use windows::Win32::System::RestartManager::*;
        let mut out: Vec<String> = vec![];
        unsafe {
            let (mut h, mut key) = (0u32, [0u16; 33]);
            if RmStartSession(&mut h, 0, windows::core::PWSTR(key.as_mut_ptr())).is_err() { return out; }
            let w = wide(p.as_os_str());
            if RmRegisterResources(h, Some(&[PCWSTR(w.as_ptr())]), None, None).is_ok() {
                let mut info = vec![RM_PROCESS_INFO::default(); 16];
                let (mut need, mut n, mut why) = (0u32, 16u32, 0u32);
                if RmGetList(h, &mut need, &mut n, Some(info.as_mut_ptr()), &mut why).is_ok() {
                    for i in &info[..(n as usize).min(16)] {
                        let s = String::from_utf16_lossy(&i.strAppName).split('\0').next().unwrap_or("").to_string();
                        if !s.is_empty() && !out.contains(&s) { out.push(s); }
                    }
                }
            }
            let _ = RmEndSession(h);
        }
        out
    }

    /// Cari isi folder yang sedang dipakai. Program dan pustaka diperiksa lebih dulu karena paling sering terkunci.
    pub fn in_use(p: &Path) -> Option<Cause> {
        if held(p) { return Some(Cause::InUse(holders(p))); }
        if !p.is_dir() { return None; }
        let (first, rest): (Vec<_>, Vec<_>) = walkdir::WalkDir::new(p).into_iter().flatten().map(|e| e.into_path())
            .partition(|p| p.extension().is_some_and(|x| ["exe", "dll", "node", "pyd", "lock", "log"].iter().any(|k| x.eq_ignore_ascii_case(k))));
        first.iter().chain(rest.iter().take(8000)).find(|p| held(p)).map(|p| Cause::InUse(holders(p)))
    }

    fn explain(p: &Path, code: u32) -> Cause {
        if let Some(c) = in_use(p) { return c; }
        let n = crate::why::longest(p);
        if n >= crate::why::MAX_PATH { return Cause::LongPath(n); }
        Cause::from_code(code).unwrap_or(Cause::Unknown(code))
    }

    pub fn recycle(p: &Path) -> Result<(), String> {
        recycle_why(p).map_err(|c| format!("{} {}", c.text(), c.hint()))
    }

    pub fn recycle_why(p: &Path) -> Result<(), Cause> {
        let s = p.to_string_lossy();
        let b = s.as_bytes();
        if b.len() < 3 || b[1] != b':' {
            return Err(Cause::NoBin);
        }
        let root = wide(std::ffi::OsStr::new(&s[..3]));
        // 3 = DRIVE_FIXED
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 {
            return Err(Cause::NoBin);
        }
        if busy(p) {
            return Err(Cause::InUse(holders(p)));
        }
        let code = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let run = || -> windows::core::Result<bool> {
            unsafe {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                op.SetOperationFlags(
                    FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI
                        | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE,
                )?;
                let w = wide(p.as_os_str());
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)?;
                let sink: IFileOperationProgressSink = OnlyRecycle(code.clone()).into();
                op.DeleteItem(&item, &sink)?;
                op.PerformOperations()?;
                Ok(op.GetAnyOperationsAborted()?.as_bool())
            }
        };
        let r = run();
        if !p.exists() {
            return Ok(());
        }
        let c = if code.get() != 0 { code.get() } else { r.err().map_or(0, |e| e.code().0 as u32) };
        Err(explain(p, c))
    }

    /// Isi gambar Windows sebagai RGBA.
    unsafe fn pixels(bmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
        use windows::Win32::Graphics::Gdi::*;
        let mut b = BITMAP::default();
        let got = GetObjectW(bmp, std::mem::size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _));
        let (x, y) = (b.bmWidth, b.bmHeight.abs());
        if got == 0 || x <= 0 || y <= 0 || x > 1024 || y > 1024 { return None; }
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
        for c in px.chunks_exact_mut(4) { c.swap(0, 2); }
        (n != 0).then_some((x as usize, y as usize, px))
    }

    /// Ikon asli dari dalam program atau file .ico. RGBA premultiplied.
    fn icon_from(p: &str, n: i32, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        use windows::Win32::Graphics::Gdi::DeleteObject;
        use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
        use windows::Win32::UI::Shell::SHDefExtractIconW;
        use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
        unsafe {
            let (w, mut full) = (wide(p.as_ref()), vec![0u16; 1024]);
            let k = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut full)) as usize;
            if k == 0 || k > full.len() { return None; }
            if !Path::new(&String::from_utf16_lossy(&full[..k - 1])).is_file() { return None; }
            let mut h = HICON::default();
            if SHDefExtractIconW(PCWSTR(full.as_ptr()), n, 0, Some(&mut h), None, px).is_err() || h.is_invalid() { return None; }
            let mut i = ICONINFO::default();
            let mut out = None;
            if GetIconInfo(h, &mut i).is_ok() {
                out = pixels(i.hbmColor);
                if let Some((_, _, v)) = &mut out {
                    // Ikon lama tidak punya data tembus pandang, jadi diambil dari topengnya.
                    if v.chunks_exact(4).all(|c| c[3] == 0) {
                        match pixels(i.hbmMask) {
                            Some((_, _, m)) if m.len() == v.len() => for (c, m) in v.chunks_exact_mut(4).zip(m.chunks_exact(4)) { c[3] = if m[0] == 0 { 255 } else { 0 }; },
                            _ => for c in v.chunks_exact_mut(4) { c[3] = 255; },
                        }
                    }
                    for c in v.chunks_exact_mut(4) { let a = c[3] as u16; for x in &mut c[..3] { *x = (*x as u16 * a / 255) as u8; } }
                }
                let _ = DeleteObject(i.hbmColor);
                let _ = DeleteObject(i.hbmMask);
            }
            let _ = DestroyIcon(h);
            out.filter(|o| o.2.iter().any(|b| *b != 0))
        }
    }

    /// Pintasan di Start Menu: nama dan alamatnya.
    pub fn shortcuts() -> Vec<(String, PathBuf)> {
        ["ProgramData", "APPDATA"].iter().filter_map(std::env::var_os).flat_map(|d| walkdir::WalkDir::new(PathBuf::from(d).join("Microsoft\\Windows\\Start Menu\\Programs")).max_depth(4).into_iter().flatten())
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))).filter_map(|e| Some((e.path().file_stem()?.to_str()?.to_string(), e.path().to_path_buf()))).collect()
    }

    /// Cari ikon asli sebuah aplikasi: catatan pemasangnya, catatan Windows Installer, pintasannya, lalu program di foldernya.
    pub fn app_icon(a: &crate::apps::AppInfo, links: &[(String, PathBuf)], px: u32) -> Option<(usize, usize, Vec<u8>)> {
        use crate::apps::{alike, icon_spec, packed, split_command};
        let from = |s: &str| icon_spec(s).and_then(|(p, n)| icon_from(&p, n, px));
        if let Some(i) = from(&a.icon) { return Some(i); }
        if let Some(g) = packed(&a.key) {
            for (root, path) in [(HKEY_LOCAL_MACHINE, "SOFTWARE\\Classes\\Installer\\Products"), (HKEY_CURRENT_USER, "Software\\Microsoft\\Installer\\Products")] {
                if let Some(i) = open_key(root, &format!("{path}\\{g}"), KEY_WOW64_64KEY).and_then(|k| from(&reg_str(k.0, "ProductIcon"))) { return Some(i); }
            }
        }
        if let Some(l) = links.iter().map(|l| (alike(&a.name, &l.0), l)).filter(|x| x.0 > 0).max_by_key(|x| x.0) {
            if let Some(i) = thumbnail(&l.1 .1, Look::Icon, px) { return Some(i); }
        }
        let un = split_command(&a.uninstall).map(|c| PathBuf::from(c.0)).filter(|p| p.is_absolute() && !p.ends_with("msiexec.exe") && !p.ends_with("rundll32.exe"));
        let dirs = [(!a.folder.is_empty()).then(|| PathBuf::from(&a.folder)), un.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf)];
        for d in dirs.into_iter().flatten().filter(|d| d.components().count() > 2) {
            let best = std::fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
                .filter_map(|e| Some((alike(&a.name, e.path().file_stem()?.to_str()?), e.path()))).filter(|x| x.0 > 0).max_by_key(|x| x.0);
            if let Some(i) = best.and_then(|b| icon_from(b.1.to_str()?, 0, px)) { return Some(i); }
        }
        un.and_then(|p| icon_from(p.to_str()?, 0, px))
    }

    /// Thumbnail dari Windows sendiri (foto, video, PDF, ikon aplikasi). RGBA premultiplied.
    pub fn thumbnail(p: &Path, look: Look, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        unsafe {
            let w = wide(p.as_os_str());
            let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
            picture_of(&f, look, px)
        }
    }

    pub fn phone_thumb(x: &crate::hp::Thing, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        let ext = crate::rules::ext_of(&x.name).to_lowercase();
        if let Some((w, h, _)) = wire_of(&x.key) {
            let read = |at: u64, n: usize| crate::mtp::read(&*w, h, at, n).ok();
            // Nama yang sudah berpindah penunjuk tidak boleh menampilkan gambar file lain.
            if crate::mtp::is(&*w, h, &x.name) {
                if let Some(t) = crate::mini::peek(&ext, x.size, &read).and_then(|p| super::small(p, px)) { return Some(t); }
                if let Ok(b) = crate::mtp::Pipe::ask(&*w, 0x100A, &[h]) { if let Some(t) = super::small(crate::mini::Peek::Photo(b, 0), px) { return Some(t); } }
            }
            // Mengambil video utuh demi gambar kecil terlalu berat.
            if crate::hp::kind(&x.name) == "Video" { return None; }
        }
        unsafe { picture_of(&item_of(&x.key).ok()?.cast().ok()?, Look::Only, px) }
    }

    unsafe fn picture_of(f: &IShellItemImageFactory, look: Look, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::*;
        {
            let flags = match look { Look::Icon => SIIGBF_ICONONLY, Look::Only => SIIGBF_THUMBNAILONLY, Look::Any => SIIGBF_RESIZETOFIT };
            let bmp = f.GetImage(SIZE { cx: px as i32, cy: px as i32 }, flags).ok()?;
            let out = pixels(bmp).filter(|x| x.2.iter().any(|b| *b != 0)).map(|(x, y, mut px)| {
                if px.chunks_exact(4).all(|c| c[3] == 0) { for c in px.chunks_exact_mut(4) { c[3] = 255; } }
                (x, y, px)
            });
            let _ = DeleteObject(bmp);
            out
        }
    }

    static OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    /// Jendela utama, supaya dialog Windows selalu muncul di depannya.
    fn owner() -> HWND {
        HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _)
    }

    /// Jawab pesan yang masuk ke thread ini.
    pub fn pump() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }

    pub fn open(p: &Path) {
        let w = wide(p.as_os_str());
        super::aside(move || unsafe {
            ShellExecuteW(HWND::default(), windows::core::w!("open"), PCWSTR(w.as_ptr()), None, None, SW_SHOWNORMAL);
        });
    }

    /// Taruh daftar file di papan klip, sama seperti Ctrl+C atau Ctrl+X di Explorer.
    pub fn clip_set(list: &[PathBuf], cut: bool) -> bool {
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::*;
        let mut w: Vec<u16> = list.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).collect();
        w.push(0);
        // DROPFILES: jarak ke daftar nama, titik jatuh, lalu tanda huruf lebar.
        let head: [u32; 5] = [20, 0, 0, 0, 1];
        unsafe fn put(kind: u32, parts: &[&[u8]]) -> bool {
            let len = parts.iter().map(|p| p.len()).sum();
            let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, len) else { return false };
            let mut p = GlobalLock(h) as *mut u8;
            if p.is_null() { return false; }
            for x in parts { std::ptr::copy_nonoverlapping(x.as_ptr(), p, x.len()); p = p.add(x.len()); }
            let _ = GlobalUnlock(h);
            SetClipboardData(kind, windows::Win32::Foundation::HANDLE(h.0)).is_ok()
        }
        unsafe {
            if OpenClipboard(HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _)).is_err() { return false; }
            let _ = EmptyClipboard();
            let bytes = |v: &[u16]| std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2).to_vec();
            let ok = put(15, &[&head.map(u32::to_le_bytes).concat(), &bytes(&w)]);
            let k = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
            put(k, &[&(if cut { 2u32 } else { 5 }).to_le_bytes()]);
            let _ = CloseClipboard();
            ok
        }
    }

    /// File di papan klip, dan apakah asalnya dari "potong".
    pub fn clip_get() -> Option<(Vec<PathBuf>, bool)> {
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::*;
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
        unsafe {
            IsClipboardFormatAvailable(15).ok()?;
            OpenClipboard(HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _)).ok()?;
            let r = (|| {
                let h = HDROP(GetClipboardData(15).ok()?.0);
                let mut v = vec![];
                for i in 0..DragQueryFileW(h, u32::MAX, None) {
                    let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                    let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                    v.push(PathBuf::from(String::from_utf16_lossy(&b[..n])));
                }
                let k = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
                let cut = GetClipboardData(k).ok().is_some_and(|h| {
                    let g = windows::Win32::Foundation::HGLOBAL(h.0);
                    let p = GlobalLock(g) as *const u32;
                    let x = if p.is_null() { 0 } else { p.read_unaligned() };
                    let _ = GlobalUnlock(g);
                    x & 2 != 0 && x & 1 == 0
                });
                Some((v, cut))
            })();
            let _ = CloseClipboard();
            r.filter(|r| !r.0.is_empty())
        }
    }
    pub fn clip_clear() {
        use windows::Win32::System::DataExchange::*;
        unsafe { if OpenClipboard(HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _)).is_ok() { let _ = EmptyClipboard(); let _ = CloseClipboard(); } }
    }

    /// Ctrl+V tidak diteruskan kerangka jendelanya kalau isi papan klip bukan teks, jadi tombolnya dibaca langsung.
    pub fn paste_held() -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        unsafe { GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(0x56) < 0 }
    }

    /// Seret file ke aplikasi lain. Berhenti sampai dilepas. Aplikasi tujuan hanya boleh menyalin, tidak memindahkan.
    pub fn drag_out(list: &[PathBuf]) {
        use windows::Win32::System::Com::IDataObject;
        use windows::Win32::System::Ole::DROPEFFECT_COPY;
        use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        use windows::Win32::UI::Shell::{BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
        unsafe {
            let mut ids = vec![];
            for p in list {
                let w = wide(p.as_os_str());
                let mut id = std::ptr::null_mut();
                if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut id, 0, None).is_ok() { ids.push(id as *const _); }
            }
            let hwnd = HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
            if !ids.is_empty() {
                let r = SHCreateShellItemArrayFromIDLists(&ids).and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
                if let Ok(d) = r {
                    let _ = ReleaseCapture();
                    let _ = SHDoDragDrop(hwnd, &d, None, DROPEFFECT_COPY);
                }
            }
            for id in ids { ILFree(Some(id)); }
            // Pelepasan tombolnya diterima aplikasi tujuan, jadi jendela ini perlu diberi tahu.
            let _ = PostMessageW(hwnd, WM_LBUTTONUP, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(-1));
        }
    }

    /// Pekerja di belakang mengalah pada aplikasi yang sedang dipakai.
    pub fn gentle() {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
    }

    /// Durasi video dalam milidetik
    pub fn media_ms(p: &Path) -> Option<u64> {
        use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
        const DURATION: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x64440490_4C8B_11D1_8B70_080036B11A03), pid: 3 };
        unsafe {
            let w = wide(p.as_os_str());
            let i: IShellItem2 = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
            i.GetUInt64(&DURATION).ok().map(|t| t / 10_000)
        }
    }

    pub fn run(exe: &str, args: &str) -> bool {
        let (e, a) = (wide(exe.as_ref()), wide(args.as_ref()));
        unsafe {
            ShellExecuteW(HWND::default(), windows::core::w!("open"), PCWSTR(e.as_ptr()), PCWSTR(a.as_ptr()), None, SW_SHOWNORMAL).0 as usize > 32
        }
    }

    use windows::Win32::System::Registry::*;

    fn reg_str(k: HKEY, name: &str) -> String {
        let n = wide(name.as_ref());
        let mut buf = vec![0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe { RegGetValueW(k, None, PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
        if r.is_err() { return String::new(); }
        String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]).trim_end_matches('\0').trim().to_string()
    }
    fn reg_u32(k: HKEY, name: &str) -> u32 {
        let n = wide(name.as_ref());
        let (mut v, mut len) = (0u32, 4u32);
        let r = unsafe { RegGetValueW(k, None, PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) };
        if r.is_ok() { v } else { 0 }
    }
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) { unsafe { let _ = RegCloseKey(self.0); } }
    }
    fn open_key(root: HKEY, path: &str, extra: REG_SAM_FLAGS) -> Option<Key> {
        let w = wide(path.as_ref());
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), 0, KEY_READ | extra, &mut k) }.is_ok().then_some(Key(k))
    }
    fn subkeys(k: &Key) -> Vec<String> {
        let mut v = vec![];
        for i in 0.. {
            let mut b = [0u16; 256];
            let mut n = 256u32;
            if unsafe { RegEnumKeyExW(k.0, i, windows::core::PWSTR(b.as_mut_ptr()), &mut n, None, windows::core::PWSTR::null(), None, None) }.is_err() { break; }
            v.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        v
    }

    pub fn apps() -> Vec<crate::apps::AppInfo> {
        const U: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
        let mut v: Vec<crate::apps::AppInfo> = vec![];
        for (root, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, REG_SAM_FLAGS(0))] {
            let Some(k) = open_key(root, U, view) else { continue };
            for s in subkeys(&k) {
                let Some(a) = open_key(k.0, &s, view) else { continue };
                let name = reg_str(a.0, "DisplayName");
                let uninstall = reg_str(a.0, "UninstallString");
                if name.is_empty() || uninstall.is_empty() || reg_u32(a.0, "SystemComponent") == 1 || !reg_str(a.0, "ParentKeyName").is_empty() { continue; }
                if v.iter().any(|x| x.name == name && x.uninstall == uninstall) { continue; }
                let mut folder = reg_str(a.0, "InstallLocation").trim_matches('"').trim_end_matches('\\').to_string();
                if folder.is_empty() {
                    let icon = reg_str(a.0, "DisplayIcon");
                    let icon = icon.trim_matches('"');
                    if icon.to_lowercase().contains(".exe") && !icon.to_lowercase().contains("\\installer\\") {
                        folder = icon.rfind('\\').map(|i| icon[..i].to_string()).unwrap_or_default();
                    }
                }
                v.push(crate::apps::AppInfo { name, publisher: reg_str(a.0, "Publisher"), size: reg_u32(a.0, "EstimatedSize") as u64 * 1024, folder, uninstall, last: None, icon: reg_str(a.0, "DisplayIcon"), key: s.clone() });
            }
        }
        v.retain(|a| !crate::apps::ghost(a));
        let used = used_programs();
        crate::apps::attach_last_used(&mut v, &used);
        v
    }

    /// Program yang pernah dibuka dan waktunya, dari catatan UserAssist milik akun ini.
    fn used_programs() -> Vec<(String, std::time::SystemTime)> {
        let mut out = vec![];
        let p = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count";
        let Some(k) = open_key(HKEY_CURRENT_USER, p, REG_SAM_FLAGS(0)) else { return out };
        let env = |n: &str| std::env::var(n).unwrap_or_default();
        let known = [
            ("{6D809377-6AF0-444B-8957-A3773F02200E}", env("ProgramW6432")),
            ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", env("ProgramFiles(x86)")),
            ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", env("SystemRoot")),
        ];
        for i in 0.. {
            let mut n = [0u16; 1024];
            let (mut nl, mut d, mut dl) = (1024u32, [0u8; 256], 256u32);
            let r = unsafe { RegEnumValueW(k.0, i, windows::core::PWSTR(n.as_mut_ptr()), &mut nl, None, None, Some(d.as_mut_ptr()), Some(&mut dl)) };
            if r == windows::Win32::Foundation::ERROR_MORE_DATA { continue; }
            if r.is_err() { break; }
            if dl < 68 { continue; }
            let mut path = crate::apps::rot13(&String::from_utf16_lossy(&n[..nl as usize]));
            for (g, to) in &known {
                if let Some(rest) = path.strip_prefix(g) { path = format!("{to}{rest}"); break; }
            }
            if let Some(t) = crate::apps::filetime(u64::from_le_bytes(d[60..68].try_into().unwrap())) { out.push((path, t)); }
        }
        out
    }

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    pub fn at_startup() -> bool {
        open_key(HKEY_CURRENT_USER, RUN, REG_SAM_FLAGS(0)).is_some_and(|k| !reg_str(k.0, "Rapiin").is_empty())
    }
    /// Menyalakan atau mematikan pengecekan ruang disk saat Windows menyala.
    pub fn set_startup(on: bool) -> bool {
        let Some(t) = target() else { return false };
        let (k, n) = (wide(RUN.as_ref()), windows::core::w!("Rapiin"));
        unsafe {
            if on {
                let v = wide(format!("\"{}\" --cek", t.display()).as_ref());
                RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), n, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32).is_ok()
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), n).is_ok()
            }
        }
    }
    /// Kotak pesan bawaan; true kalau dijawab Ya.
    pub fn ask(text: &str) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let w = wide(text.as_ref());
        unsafe { MessageBoxW(HWND::default(), PCWSTR(w.as_ptr()), windows::core::w!("Rapiin"), MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND) == IDYES }
    }

    /// Termasuk flashdisk, untuk memilih tujuan pindah.
    pub fn all_drives() -> Vec<PathBuf> {
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char))
            .filter(|d| matches!(unsafe { GetDriveTypeW(PCWSTR(wide(d.as_ref()).as_ptr())) }, 2..=4))
            .map(PathBuf::from).collect()
    }

    /// Flashdisk dan kartu memori
    pub fn removable(p: &Path) -> bool { p.file_name().is_none() && unsafe { GetDriveTypeW(PCWSTR(wide(p.as_os_str()).as_ptr())) == 2 } }
    pub fn drive_mark() -> u32 { unsafe { GetLogicalDrives() } }

    /// Sambungan HP dan kamera yang aktif; berubah berarti ada yang dicolok atau dicabut.
    pub fn phone_mark() -> Vec<u16> {
        use windows::Win32::Devices::DeviceAndDriverInstallation::*;
        const WPD: windows::core::GUID = windows::core::GUID::from_u128(0x6AC27878_A6FA_4155_BA85_F98F491D4F33);
        unsafe {
            let mut n = 0;
            if CM_Get_Device_Interface_List_SizeW(&mut n, &WPD, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || n < 2 { return vec![]; }
            let mut b = vec![0u16; n as usize];
            if CM_Get_Device_Interface_ListW(&WPD, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS { return vec![]; }
            b
        }
    }

    unsafe fn said(i: &IShellItem, how: SIGDN) -> Option<String> {
        let p = i.GetDisplayName(how).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
    unsafe fn key_of(i: &IShellItem) -> Option<crate::hp::Key> {
        let p = SHGetIDListFromObject(i).ok()?;
        let v = std::slice::from_raw_parts(p as *const u8, ILGetSize(Some(p)) as usize).to_vec();
        CoTaskMemFree(Some(p as *const _));
        Some(std::sync::Arc::new(v))
    }
    unsafe fn thing(i: &IShellItem, home: &crate::hp::Key) -> Option<crate::hp::Thing> {
        use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
        use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
        const STORE: windows::core::GUID = windows::core::GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC);
        const SIZE: PROPERTYKEY = PROPERTYKEY { fmtid: STORE, pid: 12 };
        const DATE: PROPERTYKEY = PROPERTYKEY { fmtid: STORE, pid: 14 };
        use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, GPS_FASTPROPERTIESONLY};
        const FULL: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x41CF5AE0_F75A_4806_BD87_59C7D9248EB9), pid: 100 };
        let a = i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).unwrap_or_default();
        let dir = a.contains(SFGAO_FOLDER) && !a.contains(SFGAO_STREAM);
        let two: Option<IShellItem2> = i.cast().ok();
        // Semua keterangan diambil sekali jalan dari catatan cepat Windows; yang tidak ada di situ baru ditanyakan ke HP satu per satu.
        let quick: Option<IPropertyStore> = two.as_ref().and_then(|t| t.GetPropertyStore(GPS_FASTPROPERTIESONLY).ok());
        let fast = |k: &PROPERTYKEY| quick.as_ref().and_then(|q| q.GetValue(k).ok()).filter(|v| !v.is_empty());
        // Nama lengkap dengan akhirannya, walaupun Windows disetel menyembunyikan akhiran.
        let full = fast(&FULL).map(|v| v.to_string()).filter(|s| !s.is_empty())
            .or_else(|| two.as_ref().and_then(|t| t.GetString(&FULL).ok()).and_then(|p| { let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const _)); s }).filter(|s| !s.is_empty()));
        let name = full.or_else(|| said(i, SIGDN_NORMALDISPLAY))?;
        let size = if dir { 0 } else { fast(&SIZE).and_then(|v| u64::try_from(&v).ok()).or_else(|| two.as_ref().and_then(|t| t.GetUInt64(&SIZE).ok())).unwrap_or(0) };
        // Tanggal folder tidak pernah ditampilkan, jadi tidak perlu ditanyakan.
        let mtime = if dir { None } else {
            fast(&DATE).and_then(|v| { let r = &v.as_raw().Anonymous.Anonymous; (r.vt == 64).then(|| { let t = r.Anonymous.filetime; windows::Win32::Foundation::FILETIME { dwLowDateTime: t.dwLowDateTime, dwHighDateTime: t.dwHighDateTime } }) }).or_else(|| two.as_ref().and_then(|t| t.GetFileTime(&DATE).ok())).and_then(|t| crate::apps::filetime((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64))
        };
        Some(crate::hp::Thing { key: key_of(i)?, home: home.clone(), name, dir, size, mtime })
    }
    unsafe fn inside_of(i: &IShellItem) -> windows::core::Result<Vec<IShellItem>> {
        let mut v = vec![];
        walk(i, &mut |x| { v.push(x); true })?;
        Ok(v)
    }
    /// Isi sebuah folder, satu per satu begitu dikirim HP. Berhenti kalau f menjawab false.
    unsafe fn walk(i: &IShellItem, f: &mut dyn FnMut(IShellItem) -> bool) -> windows::core::Result<()> {
        let e: IEnumShellItems = match i.BindToHandler(None, &BHID_EnumItems) {
            Ok(e) => e,
            Err(_) => {
                // Jalur lama, untuk perangkat yang tidak mendukung cara di atas.
                let d: IShellFolder = i.BindToHandler(None, &BHID_SFObject)?;
                let mut l = None;
                d.EnumObjects(HWND::default(), (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32, &mut l).ok()?;
                let Some(l) = l else { return Ok(()) };
                let home = SHGetIDListFromObject(i)?;
                let mut more = true;
                while more {
                    let mut b = [std::ptr::null_mut(); 1];
                    let mut n = 0u32;
                    let _ = l.Next(&mut b, Some(&mut n));
                    if n == 0 { break; }
                    let whole = ILCombine(Some(home), Some(b[0]));
                    if let Ok(x) = SHCreateItemFromIDList::<IShellItem>(whole) { more = f(x); }
                    ILFree(Some(whole));
                    CoTaskMemFree(Some(b[0] as *const _));
                }
                CoTaskMemFree(Some(home as *const _));
                return Ok(());
            }
        };
        loop {
            let (mut b, mut n) = ([const { None }; 32], 0u32);
            let r = e.Next(&mut b, Some(&mut n));
            for x in b.into_iter().take(n as usize).flatten() { if !f(x) { return Ok(()); } }
            if n == 0 || r.is_err() { return Ok(()); }
        }
    }
    /// Isi HP ditunjuk dengan alamatnya, misalnya "Penyimpanan bersama/DCIM/a.jpg", bukan dengan penunjuk Windows yang berganti-ganti.
    /// Bentuknya: tanda, nomor HP (8 byte), alamat.
    const SIGN: &[u8] = b"RPH1";
    #[derive(Default)]
    struct Atlas {
        /// Nomor HP -> penunjuk Windows dan alamat perangkatnya
        roots: std::collections::HashMap<u64, (crate::hp::Key, Option<String>)>,
        /// Penunjuk Windows yang sudah diketahui
        ids: std::collections::HashMap<(u64, String), crate::hp::Key>,
        /// Penunjuk di HP; 0 = penyimpanan, bukan folder
        handles: std::collections::HashMap<(u64, String), u32>,
        /// Jumlah penyimpanan di tiap HP
        stores: std::collections::HashMap<u64, usize>,
    }
    fn atlas() -> std::sync::MutexGuard<'static, Atlas> { static A: std::sync::OnceLock<std::sync::Mutex<Atlas>> = std::sync::OnceLock::new(); A.get_or_init(Default::default).lock().unwrap() }
    fn number(k: &[u8]) -> u64 { u64::from_le_bytes(blake3::hash(k).as_bytes()[..8].try_into().unwrap()) }
    /// Nomor HP dan alamatnya; alamat kosong berarti HP itu sendiri.
    fn split(k: &crate::hp::Key) -> (u64, String) {
        match k.strip_prefix(SIGN) { Some(r) if r.len() >= 8 => (u64::from_le_bytes(r[..8].try_into().unwrap()), String::from_utf8_lossy(&r[8..]).into_owned()), _ => (number(k), String::new()) }
    }
    fn sign(n: u64, at: &str) -> crate::hp::Key { std::sync::Arc::new([SIGN, &n.to_le_bytes(), at.as_bytes()].concat()) }
    fn under(at: &str, name: &str) -> String { if at.is_empty() { name.into() } else { format!("{at}/{name}") } }
    /// Isinya baru saja diubah: penunjuk lama di sekitar sini tidak dipakai lagi.
    fn stir(k: &crate::hp::Key) {
        let (n, at) = split(k);
        let near = |p: &str| p == at || p.strip_prefix(at.as_str()).is_some_and(|r| r.starts_with('/'));
        let mut a = atlas();
        a.ids.retain(|x, _| x.0 != n || !near(&x.1));
        a.handles.retain(|x, _| x.0 != n || !near(&x.1));
    }

    fn lost() -> windows::core::Error { windows::core::Error::from(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND) }

    unsafe fn item_of(k: &crate::hp::Key) -> windows::core::Result<IShellItem> {
        let (n, at) = split(k);
        if at.is_empty() {
            let id = if k.starts_with(SIGN) { atlas().roots.get(&n).map(|r| r.0.clone()).ok_or_else(lost)? } else { k.clone() };
            return SHCreateItemFromIDList(id.as_ptr() as *const _);
        }
        let known = atlas().ids.get(&(n, at.clone())).cloned();
        if let Some(i) = known { return SHCreateItemFromIDList(i.as_ptr() as *const _); }
        let (up, name) = at.rsplit_once('/').unwrap_or(("", &at));
        let home = item_of(&sign(n, up))?;
        // Coba langsung dengan namanya; tidak semua HP mendukung, jadi hasilnya dicek.
        let w = wide(name.as_ref());
        if let Ok(i) = SHCreateItemFromRelativeName::<_, _, _, IShellItem>(&home, PCWSTR(w.as_ptr()), None) {
            if full_name(&i).as_deref() == Some(name) { if let Some(id) = key_of(&i) { atlas().ids.insert((n, at.clone()), id); return Ok(i); } }
        }
        let mut hit = None;
        let mut seen = vec![];
        walk(&home, &mut |i| {
            if let (Some(x), Some(id)) = (full_name(&i), key_of(&i)) { if x == name { hit = Some(i); } seen.push(((n, under(up, &x)), id)); }
            true
        })?;
        atlas().ids.extend(seen);
        hit.ok_or_else(lost)
    }
    unsafe fn full_name(i: &IShellItem) -> Option<String> {
        use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
        const FULL: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x41CF5AE0_F75A_4806_BD87_59C7D9248EB9), pid: 100 };
        i.cast::<IShellItem2>().ok().and_then(|t| t.GetString(&FULL).ok()).and_then(|p| { let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const _)); s }).filter(|s| !s.is_empty()).or_else(|| said(i, SIGDN_NORMALDISPLAY))
    }

    /// Sambungan langsung ke HP dan penunjuk benda ini di sana. None = pakai cara Windows.
    fn wire_of(k: &crate::hp::Key) -> Option<(std::sync::Arc<crate::wpd::Wire>, u32, String)> {
        let (n, at) = split(k);
        let path = atlas().roots.get(&n)?.1.clone()?;
        let w = crate::wpd::wire(&path);
        if at.is_empty() || !w.on() { return None; }
        let find = || atlas().handles.get(&(n, at.clone())).copied();
        if let Some(h) = find() { return Some((w, h, at)); }
        let Some((up, _)) = at.rsplit_once('/') else { return Some((w, 0, at)) };
        let (_, h, _) = wire_of(&sign(n, up))?;
        // Beberapa gambar dari folder yang sama cukup satu yang mencari.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if find().is_none() { pull(&w, n, up, h, &|_| {}, &mut |x| under(up, &x.name) != at).ok()?; }
        let h = find()?;
        Some((w, h, at))
    }
    /// Isi satu folder langsung dari HP, dan catat penunjuknya.
    fn pull(w: &crate::wpd::Wire, n: u64, at: &str, h: u32, total: &dyn Fn(usize), f: &mut dyn FnMut(crate::mtp::Item) -> bool) -> Result<(), String> {
        let mut note = |x: crate::mtp::Item| { atlas().handles.insert((n, under(at, &x.name)), x.handle); f(x) };
        if at.contains('/') { return crate::mtp::feed(w, h, total, &mut note); }
        if !atlas().stores.contains_key(&n) { let _ = phone_list(&sign(n, "")); }
        let only = atlas().stores.get(&n) == Some(&1);
        for x in crate::mtp::top(w, at, only)? { if !note(x) { break; } }
        Ok(())
    }
    /// Folder ini tidak berubah sejak dicatat? Jawabannya folder-folder di dalamnya.
    pub fn phone_same(k: &crate::hp::Key, count: usize, known: &dyn Fn(&str, u64) -> bool) -> Option<Vec<crate::hp::Thing>> {
        let (n, at) = split(k);
        if !at.contains('/') { return None; }
        let (w, h, _) = wire_of(k)?;
        Some(crate::mtp::same(&*w, h, count, known)?.into_iter().map(|x| {
            let p = under(&at, &x.name);
            atlas().handles.insert((n, p.clone()), x.handle);
            crate::hp::Thing { key: sign(n, &p), home: k.clone(), name: x.name, dir: true, size: 0, mtime: None }
        }).collect())
    }
    /// Cara baca yang sedang dipakai, untuk Riwayat.
    pub fn phone_way(k: &crate::hp::Key) -> String {
        let p: Option<String> = atlas().roots.get(&split(k).0).and_then(|r| r.1.clone());
        let Some(p) = p else { return "cara biasa".into() };
        let (ok, why) = crate::wpd::wire(&p).news();
        match (ok, why.is_empty()) { (true, true) => "jalur cepat".into(), (true, _) => format!("jalur cepat, catatan: {why}"), (_, true) => "cara biasa".into(), _ => format!("cara biasa, karena {why}") }
    }
    /// Ambil satu file untuk dilihat. Isinya mengalir langsung, jadi kemajuannya kelihatan.
    pub fn phone_fetch(x: &crate::hp::Thing, to: &Path, stop: &std::sync::atomic::AtomicBool) -> Result<(), String> {
        let quick = || -> Option<()> {
            use std::io::Write;
            if x.size == 0 { return None; }
            let (w, h, _) = wire_of(&x.key)?;
            if !crate::mtp::is(&*w, h, &x.name) { return None; }
            let p = to.join(&x.name);
            let mut o = std::fs::File::create_new(&p).ok()?;
            let mut at = 0;
            while at < x.size {
                if stop.load(std::sync::atomic::Ordering::Relaxed) { break; }
                match crate::mtp::read(&*w, h, at, (x.size - at).min(1 << 20) as usize) { Ok(b) if o.write_all(&b).is_ok() => at += b.len() as u64, _ => break }
            }
            drop(o);
            if at == x.size { return Some(()); }
            let _ = std::fs::remove_file(p);
            None
        };
        if quick().is_some() { return Ok(()); }
        if stop.load(std::sync::atomic::Ordering::Relaxed) { return Err("Dibatalkan".into()); }
        phone_copy(x, to)
    }

    pub fn phones() -> Vec<crate::hp::Thing> {
        crate::wpd::reset();
        let v = phones_now();
        let mut a = atlas();
        *a = Atlas::default();
        for x in &v { a.roots.insert(number(&x.key), (x.key.clone(), unsafe { SHCreateItemFromIDList::<IShellItem>(x.key.as_ptr() as *const _).ok().and_then(|i| said(&i, SIGDN_DESKTOPABSOLUTEPARSING)) }.and_then(|p| p.find("\\\\?\\").map(|i| p[i..].to_string())))); }
        v
    }

    fn phones_now() -> Vec<crate::hp::Thing> {
        unsafe {
            // Uji tanpa HP: satu folder biasa dianggap sebagai HP.
            if let Some(d) = std::env::var_os("RAPIIN_HP") {
                let w = wide(&d);
                return SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None).ok().and_then(|i| thing(&i, &Default::default())).map(|mut t| { t.name = "HP Uji".into(); t }).into_iter().collect();
            }
            let Ok(pc) = SHCreateItemFromParsingName::<_, _, IShellItem>(windows::core::w!("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"), None) else { return vec![] };
            inside_of(&pc).unwrap_or_default().iter().filter(|i| said(i, SIGDN_DESKTOPABSOLUTEPARSING).is_some_and(|p| crate::hp::portable(&p))).filter_map(|i| thing(i, &Default::default())).collect()
        }
    }

    pub fn phone_list(k: &crate::hp::Key) -> Result<Vec<crate::hp::Thing>, String> {
        let mut v = vec![];
        phone_walk(k, &mut |x| { v.push(x); true })?;
        Ok(v)
    }
    pub fn phone_walk(k: &crate::hp::Key, f: &mut dyn FnMut(crate::hp::Thing) -> bool) -> Result<(), String> {
        let (n, at) = split(k);
        // Yang sudah terkirim sebelum jalur cepatnya putus tidak dikirim dua kali.
        let mut sent = std::collections::HashSet::new();
        if let Some((w, h, _)) = (!at.is_empty()).then(|| if at.contains('/') { wire_of(k) } else { let p = atlas().roots.get(&n)?.1.clone()?; Some((crate::wpd::wire(&p), 0, at.clone())) }).flatten().filter(|w| w.0.on()) {
            let mut give = |x: crate::mtp::Item| {
                let y = f(crate::hp::Thing { key: sign(n, &under(&at, &x.name)), home: k.clone(), name: x.name.clone(), dir: x.dir, size: x.size, mtime: x.mtime });
                sent.insert(x.name);
                y
            };
            if pull(&w, n, &at, h, &|c| crate::hp::TOTAL.store(c, std::sync::atomic::Ordering::Relaxed), &mut give).is_ok() { return Ok(()); }
        }
        // Cara biasa lewat Windows, kalau HP-nya tidak menerima jalur cepat.
        let mut count = 0;
        unsafe { item_of(k).and_then(|i| walk(&i, &mut |x| {
            let Some(mut t) = thing(&x, k) else { return true };
            let p = under(&at, &t.name);
            let id = std::mem::replace(&mut t.key, sign(n, &p));
            atlas().ids.insert((n, p), id);
            count += t.dir as usize;
            if sent.contains(&t.name) { true } else { f(t) }
        })).map_err(|_| "Pastikan kabelnya terpasang dan HP tidak terkunci, lalu klik tombol baca ulang di kanan atas.".to_string())?; }
        if at.is_empty() { atlas().stores.insert(n, count); }
        Ok(())
    }

    /// Menyalin satu file atau folder dari HP. Nama yang sudah ada tidak ditimpa.
    pub fn phone_copy(x: &crate::hp::Thing, to: &Path) -> Result<(), String> {
        phone_do(|op| unsafe {
            let w = wide(to.as_os_str());
            let dir: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)?;
            op.CopyItem(&item_of(&x.key)?, &dir, None, None)
        })
    }

    fn phone_do(f: impl Fn(&IFileOperation) -> windows::core::Result<()>) -> Result<(), String> {
        let run = || -> windows::core::Result<bool> {
            unsafe {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                op.SetOperationFlags(FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_SILENT | FOF_NOERRORUI | FOF_RENAMEONCOLLISION)?;
                f(&op)?;
                op.PerformOperations()?;
                Ok(!op.GetAnyOperationsAborted()?.as_bool())
            }
        };
        match run() { Ok(true) => Ok(()), Ok(false) => Err("Terhenti di tengah jalan, cek sambungan HP".into()), Err(e) => Err(format!("HP menolak (kode 0x{:08X})", e.code().0 as u32)) }
    }

    pub fn phone_put(p: &Path, k: &crate::hp::Key) -> Result<(), String> {
        let w = wide(p.as_os_str());
        phone_do(|op| unsafe {
            let x: IShellItem = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)?;
            op.CopyItem(&x, &item_of(k)?, None, None)
        })
    }
    /// Sisa dan jumlah ruang seluruh penyimpanan HP.
    pub fn phone_space(k: &crate::hp::Key) -> Option<(u64, u64)> {
        use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
        const VOLUME: windows::core::GUID = windows::core::GUID::from_u128(0x9B174B35_40FF_11D2_A27E_00C04FC30871);
        unsafe {
            let v = inside_of(&item_of(k).ok()?).ok()?;
            let t = v.iter().filter_map(|i| { let i: IShellItem2 = i.cast().ok()?; Some((i.GetUInt64(&PROPERTYKEY { fmtid: VOLUME, pid: 2 }).ok()?, i.GetUInt64(&PROPERTYKEY { fmtid: VOLUME, pid: 3 }).ok()?)) }).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            (t.1 > 0).then_some(t)
        }
    }

    /// Permanen: HP tidak punya Recycle Bin.
    pub fn phone_drop(x: &crate::hp::Thing) -> Result<(), String> {
        let r = phone_do(|op| unsafe { op.DeleteItem(&item_of(&x.key)?, None) });
        stir(&x.key);
        r
    }
    pub fn phone_name(x: &crate::hp::Thing, n: &str) -> Result<(), String> {
        let w = wide(n.as_ref());
        let r = phone_do(|op| unsafe { op.RenameItem(&item_of(&x.key)?, PCWSTR(w.as_ptr()), None) });
        stir(&x.key);
        r
    }
    pub fn phone_make(k: &crate::hp::Key, n: &str) -> Result<(), String> {
        let w = wide(n.as_ref());
        phone_do(|op| unsafe { op.NewItem(&item_of(k)?, 0x10, PCWSTR(w.as_ptr()), PCWSTR::null(), None) })
    }

    /// Folder tersembunyi atau milik sistem menurut Windows.
    pub fn hidden(e: &std::fs::DirEntry) -> bool {
        use std::os::windows::fs::MetadataExt;
        e.metadata().map_or(true, |m| m.file_attributes() & 6 != 0)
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
        super::aside(|| unsafe {
            ShellExecuteW(HWND::default(), windows::core::w!("open"), windows::core::w!("taskmgr.exe"), None, None, SW_SHOWNORMAL);
        });
    }

    /// Sudut membulat untuk jendela tanpa bar bawaan (Windows 11; diabaikan di versi lama).
    /// Sudut membulat dimatikan saat layar penuh, supaya tidak ada celah di pojok layar.
    pub fn corners(round: bool) {
        use windows::Win32::Graphics::Dwm::*;
        let pref = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        unsafe {
            let _ = DwmSetWindowAttribute(HWND(OWNER.load(std::sync::atomic::Ordering::Relaxed) as *mut _), DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const _ as *const _, std::mem::size_of_val(&pref) as u32);
        }
    }

    pub fn round_corners(cc: &eframe::CreationContext) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(h) = cc.window_handle() else { return };
        if let RawWindowHandle::Win32(w) = h.as_raw() {
            OWNER.store(w.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
            corners(true);
        }
    }

    /// (jumlah, ukuran) isi Recycle Bin di semua drive
    pub fn bin_size() -> Option<(u64, u64)> {
        let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(None, &mut q).ok()? };
        Some((q.i64NumItems as u64, q.i64Size as u64))
    }
    /// Beri tahu Windows supaya ikon Recycle Bin dan Explorer ikut diperbarui.
    pub fn bin_changed() {
        unsafe {
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, None, None);
        }
    }
    /// Windows sendiri yang menampilkan konfirmasinya.
    pub fn empty_bin() {
        unsafe { let _ = SHEmptyRecycleBinW(owner(), None, 0); }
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
            "Music" => FOLDERID_Music,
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
        let _ = std::fs::write(icon_file(&t), include_bytes!("../assets/icon.ico"));
        for l in links() {
            let make = || -> windows::core::Result<()> {
                unsafe {
                    let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                    let (w, d) = (wide(t.as_os_str()), wide(t.parent().unwrap().as_os_str()));
                    s.SetPath(PCWSTR(w.as_ptr()))?;
                    let i = wide(icon_file(&t).as_os_str());
                    s.SetIconLocation(PCWSTR(i.as_ptr()), 0)?;
                    s.SetWorkingDirectory(PCWSTR(d.as_ptr()))?;
                    let f: IPersistFile = s.cast()?;
                    let lw = wide(l.as_os_str());
                    f.Save(PCWSTR(lw.as_ptr()), true)
                }
            };
            make().map_err(|e| format!("Pintasan gagal dibuat: {e}"))?;
        }
        fix_icons();
        unsafe {
            // Gambar untuk program ini sudah berubah; jangan pakai yang tersimpan.
            let w = wide(t.as_os_str());
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(w.as_ptr() as *const _), None);
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
        Ok(t)
    }

    /// Nama berkasnya ikut versi gambar. Windows mengingat ikon per nama berkas, jadi nama baru
    /// memaksanya memakai gambar yang baru.
    fn icon_file(exe: &Path) -> PathBuf {
        exe.with_file_name("ikon-biru.ico")
    }

    /// Betulkan ikon di Desktop, Start Menu, dan taskbar yang masih memakai gambar lama.
    pub fn fix_icons() {
        let Some(t) = target().filter(|t| t.exists()) else { return };
        let ico = icon_file(&t);
        if !ico.exists() { let _ = std::fs::write(&ico, include_bytes!("../assets/icon.ico")); }
        let mut v = links();
        if let Some(r) = known("Roaming") {
            let pins = r.join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
            v.extend(std::fs::read_dir(pins).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))));
        }
        let ours = crate::rules::norm_path(&t);
        for l in v.iter().filter(|l| l.exists()) {
            let fix = || -> windows::core::Result<()> {
                unsafe {
                    let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                    let f: IPersistFile = s.cast()?;
                    let lw = wide(l.as_os_str());
                    f.Load(PCWSTR(lw.as_ptr()), STGM_READWRITE)?;
                    let text = |b: &[u16]| String::from_utf16_lossy(b).split('\0').next().unwrap_or("").to_string();
                    let mut b = [0u16; 1024];
                    s.GetPath(&mut b, std::ptr::null_mut(), 0)?;
                    // Pintasan milik aplikasi lain tidak disentuh.
                    if crate::rules::norm(&text(&b)) != ours { return Ok(()); }
                    let (mut c, mut n) = ([0u16; 1024], 0);
                    s.GetIconLocation(&mut c, &mut n)?;
                    if crate::rules::norm(&text(&c)) == crate::rules::norm_path(&ico) { return Ok(()); }
                    let i = wide(ico.as_os_str());
                    s.SetIconLocation(PCWSTR(i.as_ptr()), 0)?;
                    f.Save(PCWSTR(lw.as_ptr()), true)?;
                    SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(lw.as_ptr() as *const _), None);
                }
                Ok(())
            };
            let _ = fix();
        }
    }
    /// Hapus pintasan lalu tunjukkan programnya, karena .exe yang sedang jalan tidak bisa menghapus dirinya.
    pub fn uninstall() {
        set_startup(false);
        for l in links() {
            let _ = std::fs::remove_file(l);
        }
        if let Some(t) = target() {
            let a = format!("/select,\"{}\"", t.display());
            super::aside(move || { let _ = std::process::Command::new("explorer.exe").raw_arg(a).spawn(); });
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
    /// Pengujian: Recycle Bin tiruan di $RAPIIN_DRIVE.
    pub fn recycle_why(p: &Path) -> Result<(), crate::why::Cause> {
        let n = crate::why::longest(p);
        if n >= crate::why::MAX_PATH { return Err(crate::why::Cause::LongPath(n)); }
        recycle(p).map_err(|_| crate::why::Cause::Unknown(0))
    }
    pub fn in_use(_: &Path) -> Option<crate::why::Cause> { None }
    pub fn recycle(p: &Path) -> Result<(), String> {
        let t = PathBuf::from(std::env::var("RAPIIN_DRIVE").map_err(|_| "Tidak didukung di sistem ini")?).join("$Recycle.Bin/S-1");
        std::fs::create_dir_all(&t).map_err(|e| e.to_string())?;
        let k = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let w: Vec<u16> = p.to_string_lossy().encode_utf16().chain([0]).collect();
        let size = std::fs::metadata(p).map_or(0, |m| m.len());
        let mut b = [2u64, size, (k / 100) as u64 + 116_444_736_000_000_000].map(u64::to_le_bytes).concat();
        b.extend((w.len() as u32).to_le_bytes());
        b.extend(w.iter().flat_map(|c| c.to_le_bytes()));
        std::fs::rename(p, t.join(format!("$R{k}"))).and_then(|_| std::fs::write(t.join(format!("$I{k}")), b)).map_err(|e| e.to_string())
    }
    pub fn thumbnail(_: &Path, _: Look, _: u32) -> Option<(usize, usize, Vec<u8>)> { None }
    pub fn open(p: &Path) { println!("OPEN {}", p.display()); }
    static CLIP: std::sync::Mutex<Option<(Vec<PathBuf>, bool)>> = std::sync::Mutex::new(None);
    pub fn clip_set(v: &[PathBuf], cut: bool) -> bool { *CLIP.lock().unwrap() = Some((v.to_vec(), cut)); true }
    pub fn clip_get() -> Option<(Vec<PathBuf>, bool)> { CLIP.lock().unwrap().clone() }
    pub fn clip_clear() { *CLIP.lock().unwrap() = None; }
    pub fn paste_held() -> bool { false }
    pub fn gentle() {}
    pub fn drag_out(v: &[PathBuf]) { println!("DRAG {v:?}"); }
    pub fn known(which: &str) -> Option<PathBuf> {
        let h = PathBuf::from(std::env::var("HOME").ok()?);
        Some(if which == "Roaming" { h.join(".config") } else { h.join(which) })
    }
    pub fn installed_here() -> bool { std::env::var("RAPIIN_INSTALLED").is_ok() }
    pub fn older_installed() -> bool { false }
    pub fn task_manager() {}
    pub fn media_ms(_: &Path) -> Option<u64> { None }
    pub fn run(exe: &str, args: &str) -> bool { println!("RUN {exe} {args}"); true }
    pub fn at_startup() -> bool { false }
    pub fn set_startup(_: bool) -> bool { false }
    pub fn ask(_: &str) -> bool { false }
    pub fn apps() -> Vec<crate::apps::AppInfo> {
        // Uji: berkas /tmp/copot berarti Figma sudah dicopot.
        let gone = Path::new("/tmp/copot").exists();
        let now = std::time::SystemTime::now();
        [("Android Studio", "Google LLC", 4_200, Some(3)), ("Cisco Packet Tracer 8.2.2", "Cisco Systems, Inc.", 780, Some(210)), ("Adobe Premiere Pro", "Adobe Inc.", 6_900, Some(64)),
         ("Aplikasi Printer Lama", "Contoh", 320, None), ("Figma", "Figma, Inc.", 410, Some(1))].map(|(n, p, mb, d)| crate::apps::AppInfo {
            name: n.into(), publisher: p.into(), size: mb << 20, folder: String::new(), uninstall: format!("\"C:\\x\\{n}\\un.exe\" /S"),
            last: d.map(|d| now - std::time::Duration::from_secs(d * 86400)), key: n.into(), ..Default::default()
        }).into_iter().filter(|a| !(gone && a.name == "Figma")).collect()
    }
    pub fn shortcuts() -> Vec<(String, PathBuf)> { vec![] }
    pub fn app_icon(_: &crate::apps::AppInfo, _: &[(String, PathBuf)], _: u32) -> Option<(usize, usize, Vec<u8>)> { None }
    pub fn bin_size() -> Option<(u64, u64)> { Some((42, 1_800_000_000)) }
    pub fn empty_bin() {}
    pub fn bin_changed() {}
    pub fn round_corners(_: &eframe::CreationContext) {}
    pub fn corners(_: bool) {}
    pub fn pump() {}
    pub fn fix_icons() {}
    pub fn all_drives() -> Vec<PathBuf> { let mut v = drives(); if Path::new("/tmp/flashdisk").exists() { v.push("/tmp/flashdisk".into()); } v }
    pub fn removable(p: &Path) -> bool { p == Path::new("/tmp/flashdisk") }
    pub fn drive_mark() -> u32 { Path::new("/tmp/flashdisk").exists() as u32 }
    // HP tiruan: folder $RAPIIN_HP, hilang kalau foldernya hilang.
    fn fake(p: &Path) -> Option<crate::hp::Thing> {
        let m = std::fs::metadata(p).ok()?;
        Some(crate::hp::Thing { key: std::sync::Arc::new(p.to_string_lossy().as_bytes().to_vec()), home: std::sync::Arc::new(p.parent()?.to_string_lossy().as_bytes().to_vec()), name: p.file_name()?.to_string_lossy().into_owned(), dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, mtime: m.modified().ok() })
    }
    pub fn phone_mark() -> Vec<u16> { phones().iter().map(|_| 1).collect() }
    pub fn phones() -> Vec<crate::hp::Thing> { std::env::var_os("RAPIIN_HP").and_then(|p| fake(Path::new(&p))).into_iter().collect() }
    fn real(k: &crate::hp::Key) -> PathBuf { PathBuf::from(String::from_utf8_lossy(k).into_owned()) }
    pub fn phone_list(k: &crate::hp::Key) -> Result<Vec<crate::hp::Thing>, String> { Ok(std::fs::read_dir(real(k)).map_err(|e| e.to_string())?.flatten().filter_map(|e| fake(&e.path())).collect()) }
    pub fn phone_walk(k: &crate::hp::Key, f: &mut dyn FnMut(crate::hp::Thing) -> bool) -> Result<(), String> {
        // Tiruan HP yang lambat: RAPIIN_LAMBAT = mikrodetik per file.
        let slow = std::env::var("RAPIIN_LAMBAT").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
        let v = phone_list(k)?;
        crate::hp::TOTAL.store(v.len(), std::sync::atomic::Ordering::Relaxed);
        for x in v { if slow > 0 { std::thread::sleep(std::time::Duration::from_micros(slow)); } if !f(x) { break; } }
        Ok(())
    }
    pub fn phone_copy(x: &crate::hp::Thing, to: &Path) -> Result<(), String> { crate::shift::copy_any(&real(&x.key), to, &std::sync::atomic::AtomicBool::new(false)).map(|_| ()) }
    pub fn phone_put(p: &Path, k: &crate::hp::Key) -> Result<(), String> { crate::shift::copy_any(p, &real(k), &std::sync::atomic::AtomicBool::new(false)).map(|_| ()) }
    pub fn phone_space(_: &crate::hp::Key) -> Option<(u64, u64)> { Some((113 << 30, 478 << 30)) }
    pub fn phone_drop(x: &crate::hp::Thing) -> Result<(), String> { let p = real(&x.key); if x.dir { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string()) }
    pub fn phone_name(x: &crate::hp::Thing, n: &str) -> Result<(), String> { let p = real(&x.key); std::fs::rename(&p, p.with_file_name(n)).map_err(|e| e.to_string()) }
    pub fn phone_make(k: &crate::hp::Key, n: &str) -> Result<(), String> { std::fs::create_dir(real(k).join(n)).map_err(|e| e.to_string()) }
    pub fn phone_thumb(x: &crate::hp::Thing, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        use std::io::{Read, Seek, SeekFrom};
        let read = |at: u64, n: usize| { let mut f = std::fs::File::open(real(&x.key)).ok()?; f.seek(SeekFrom::Start(at)).ok()?; let mut v = vec![]; f.take(n as u64).read_to_end(&mut v).ok()?; Some(v) };
        crate::mini::peek(crate::rules::ext_of(&x.name.to_lowercase()), x.size, &read).and_then(|p| super::small(p, px))
    }
    pub fn phone_same(k: &crate::hp::Key, count: usize, known: &dyn Fn(&str, u64) -> bool) -> Option<Vec<crate::hp::Thing>> {
        let v = phone_list(k).ok()?;
        if v.len() != count || v.iter().any(|x| !x.dir && !x.name.starts_with('.') && !known(&x.name, x.size)) { return None; }
        Some(v.into_iter().filter(|x| x.dir).collect())
    }
    pub fn phone_way(_: &crate::hp::Key) -> String { "tiruan".into() }
    pub fn phone_fetch(x: &crate::hp::Thing, to: &Path, _: &std::sync::atomic::AtomicBool) -> Result<(), String> { phone_copy(x, to) }
    pub fn hidden(e: &std::fs::DirEntry) -> bool { e.file_name().to_string_lossy().starts_with('.') }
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

/// Potongan file jadi gambar kecil siap tampil.
fn small(p: crate::mini::Peek, px: u32) -> Option<(usize, usize, Vec<u8>)> {
    use crate::mini::{finish, Peek};
    match p {
        Peek::Photo(b, turn) => Some(finish(image::load_from_memory(&b).ok()?, turn, px)),
        Peek::Film(b, turn) => {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let f = std::env::temp_dir().join(format!("rapiin-mini-{}-{}.mp4", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            std::fs::write(&f, b).ok()?;
            let i = crate::player::frame(&f, px);
            let _ = std::fs::remove_file(&f);
            Some(finish(i?, turn, px))
        }
    }
}

/// Sekali per pembukaan, di belakang layar.
pub fn refresh_icons() { aside(fix_icons); }

pub use imp::*;
