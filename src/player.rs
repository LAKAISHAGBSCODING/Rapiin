//! Pemutar video dan lagu di dalam Rapiin. Dekodernya memakai Media Foundation milik Windows,
//! baru dimuat saat pertama kali memutar, jadi tidak menambah berat saat Rapiin dibuka.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

pub const VIDEO: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "3gp", "mpg", "mpeg", "mts", "m2ts"];
pub const AUDIO: &[&str] = &["mp3", "wav", "m4a", "aac", "flac", "wma", "ogg", "opus"];
pub const PHOTO: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "bmp", "gif", "tif", "tiff"];

/// File yang masih dipegang pemutar.
static HELD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Tunggu video yang baru ditutup benar-benar dilepas, supaya filenya bisa dihapus atau dipindah.
pub fn wait_free(p: &Path) {
    let t = std::time::Instant::now();
    while HELD.lock().unwrap().iter().any(|x| x == p) && t.elapsed().as_secs() < 3 {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

pub use imp::frame;

pub fn plays(ext: &str) -> bool {
    VIDEO.contains(&ext) || AUDIO.contains(&ext)
}

#[derive(Default)]
pub struct State {
    pub pos: f64,
    pub dur: f64,
    pub playing: bool,
    pub ended: bool,
    pub ready: bool,
    pub video: bool,
    /// Berapa derajat gambarnya harus diputar menurut catatan di file (video HP tegak).
    pub turn: u32,
    pub err: Option<String>,
    frame: Option<ColorImage>,
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Cmd {
    Play,
    Pause,
    Seek(f64),
    Volume(f64),
    /// Sisi terpanjang gambar di layar, supaya video 4K tidak disalin penuh.
    Fit(u32),
    Event(u32, usize),
    Quit,
}

pub struct Player {
    pub path: PathBuf,
    pub tex: Option<TextureHandle>,
    /// Putaran tambahan dari tombol, kelipatan 90 derajat.
    pub spin: u32,
    st: Arc<Mutex<State>>,
    tx: Sender<Cmd>,
    fit: u32,
    since: std::time::Instant,
}

impl Player {
    pub fn new(ctx: &Context, path: &Path, volume: f32) -> Self {
        let (tx, rx) = channel();
        let st = Arc::new(Mutex::new(State { playing: true, ..Default::default() }));
        let (s, c, p, t) = (st.clone(), ctx.clone(), path.to_path_buf(), tx.clone());
        HELD.lock().unwrap().push(p.clone());
        std::thread::spawn(move || {
            let r = imp::run(&p, volume as f64, &s, rx, t, &c);
            { let mut h = HELD.lock().unwrap(); if let Some(k) = h.iter().position(|x| *x == p) { h.swap_remove(k); } }
            if let Err(e) = r {
                let mut g = s.lock().unwrap();
                (g.err, g.playing) = (Some(e), false);
            }
            c.request_repaint();
        });
        Player { path: path.into(), tex: None, spin: 0, st, tx, fit: 0, since: std::time::Instant::now() }
    }

    /// Ambil gambar terbaru lalu baca keadaannya.
    pub fn look<T>(&mut self, ctx: &Context, f: impl FnOnce(&State) -> T) -> T {
        let mut g = self.st.lock().unwrap();
        if let Some(i) = g.frame.take() {
            match &mut self.tex {
                Some(t) => t.set(i, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("pemutar", i, TextureOptions::LINEAR)),
            }
        }
        f(&g)
    }

    /// Terlalu lama bersiap, misalnya drive-nya lambat.
    pub fn slow(&self) -> bool {
        self.since.elapsed().as_secs() >= 12
    }
    /// Balik putar/jeda. Kalau sudah habis, mulai lagi dari awal.
    pub fn toggle(&mut self, ctx: &Context, volume: f32) {
        let (on, ended) = { let g = self.st.lock().unwrap(); (g.playing, g.ended) };
        if !ended { return self.play(!on); }
        let mut p = Player::new(ctx, &self.path, volume);
        (p.tex, p.spin) = (self.tex.take(), self.spin);
        *self = p;
    }
    pub fn play(&self, on: bool) {
        self.st.lock().unwrap().playing = on;
        let _ = self.tx.send(if on { Cmd::Play } else { Cmd::Pause });
    }
    pub fn seek(&self, t: f64) {
        let mut g = self.st.lock().unwrap();
        let t = t.clamp(0.0, g.dur.max(0.0));
        (g.pos, g.ended) = (t, false);
        let _ = self.tx.send(Cmd::Seek(t));
    }
    pub fn volume(&self, v: f32) {
        let _ = self.tx.send(Cmd::Volume(v as f64));
    }
    pub fn fit(&mut self, px: u32) {
        let px = (px.div_ceil(160) * 160).clamp(320, 1920);
        if px != self.fit {
            self.fit = px;
            let _ = self.tx.send(Cmd::Fit(px));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

pub fn time(s: f64) -> String {
    let s = if s.is_finite() { s.max(0.0) as u64 } else { 0 };
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use eframe::egui::Color32;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::Duration;
    use windows::core::{implement, s, w, Interface, BSTR, GUID, HRESULT, PCSTR, PCWSTR};
    use windows::Win32::Foundation::{HMODULE, RECT};
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};

    type Raw = *mut core::ffi::c_void;
    type Res<T> = Result<T, String>;

    #[implement(IMFMediaEngineNotify)]
    struct Notify(Sender<Cmd>);
    #[allow(non_snake_case)]
    impl IMFMediaEngineNotify_Impl for Notify_Impl {
        fn EventNotify(&self, event: u32, p1: usize, _: u32) -> windows::core::Result<()> {
            let _ = self.0.send(Cmd::Event(event, p1));
            Ok(())
        }
    }

    /// Dimuat saat dipakai: Windows edisi N tidak punya mfplat.dll, dan Rapiin tetap harus bisa dibuka di sana.
    unsafe fn load<F: Copy>(dll: PCWSTR, name: PCSTR) -> Res<F> {
        let no = || "Windows di laptop ini tidak punya komponen pemutar media.".to_string();
        let h = LoadLibraryW(dll).map_err(|_| no())?;
        let f = GetProcAddress(h, name).ok_or_else(no)?;
        Ok(std::mem::transmute_copy(&f))
    }

    fn say(e: windows::core::Error) -> String {
        format!("Pemutarnya gagal dimulai ({:08X}).", e.code().0)
    }

    /// Satu gambar dari video pendek, sudah dikecilkan. Dipakai untuk gambar kecil.
    pub fn frame(path: &Path, px: u32) -> Option<image::DynamicImage> {
        let r = unsafe { frame_try(path, px) };
        #[cfg(test)]
        if let Err(e) = &r { println!("frame: {e}"); }
        r.ok()
    }
    unsafe fn frame_try(path: &Path, px: u32) -> Res<image::DynamicImage> {
        {
            let plat = w!("mfplat.dll");
            let up: unsafe extern "system" fn(u32, u32) -> HRESULT = load(plat, s!("MFStartup"))?;
            let attrs: unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT = load(plat, s!("MFCreateAttributes"))?;
            let kind: unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT = load(plat, s!("MFCreateMediaType"))?;
            let reader: unsafe extern "system" fn(PCWSTR, Option<IMFAttributes>, *mut Option<IMFSourceReader>) -> HRESULT = load(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromURL"))?;
            static UP: std::sync::OnceLock<HRESULT> = std::sync::OnceLock::new();
            UP.get_or_init(|| up(MF_VERSION, 0)).ok().map_err(|e| format!("langkah 1: {e:?}"))?;
            let (mut a, mut r, mut t) = (None, None, None);
            attrs(&mut a, 1).ok().map_err(|e| format!("langkah 2: {e:?}"))?;
            let a = a.ok_or("a")?;
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| format!("langkah 5: {e:?}"))?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            reader(PCWSTR(wide.as_ptr()), Some(a), &mut r).ok().map_err(|e| format!("langkah 3: {e:?}"))?;
            let r = r.ok_or("r")?;
            let film = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            kind(&mut t).ok().map_err(|e| format!("langkah 4: {e:?}"))?;
            let t = t.ok_or("t")?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| format!("langkah 6: {e:?}"))?;
            // RGB paling gampang; NV12 untuk pemecah video yang tidak bisa mengubahnya.
            let mut plain = true;
            let mut bad = String::new();
            for (k, way) in [MFVideoFormat_RGB32, MFVideoFormat_NV12].iter().enumerate() {
                let ok = t.SetGUID(&MF_MT_SUBTYPE, way).and_then(|_| r.SetCurrentMediaType(film, None, &t));
                match ok { Ok(()) => { plain = k == 0; bad.clear(); break; } Err(e) => bad = format!("format: {e:?}") }
            }
            if !bad.is_empty() { return Err(bad); }
            let size = r.GetCurrentMediaType(film).map_err(|e| format!("langkah 9: {e:?}"))?.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| format!("langkah 10: {e:?}"))?;
            let (w, h) = ((size >> 32) as usize, size as u32 as usize);
            if w < 2 || h < 2 || w > 8192 || h > 8192 { return Err(format!("ukuran {w}x{h}")); }
            for _ in 0..12 {
                let (mut flags, mut got) = (0u32, None);
                r.ReadSample(film, 0, None, Some(&mut flags), None, Some(&mut got)).map_err(|e| format!("langkah 11: {e:?}"))?;
                if let Some(x) = got {
                    let b: IMFMediaBuffer = x.ConvertToContiguousBuffer().map_err(|e| format!("langkah 12: {e:?}"))?;
                    let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
                    b.Lock(&mut p, None, Some(&mut n)).map_err(|e| format!("langkah 13: {e:?}"))?;
                    let v = std::slice::from_raw_parts(p, n as usize);
                    // Baris bisa punya sisa di ujungnya; tinggi yang dipakai pemecah video bisa dibulatkan.
                    let wide = r.GetCurrentMediaType(film).ok().and_then(|t| t.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok()).map_or(0, |s| s as i32);
                    let unit = if plain { 4 } else { 1 };
                    let stride = (wide.unsigned_abs() as usize).max(w * unit);
                    let (k, down) = ((w.max(h) as f32 / px as f32).max(1.0), wide < 0);
                    let (tw, th) = (((w as f32 / k) as u32).max(1), ((h as f32 / k) as u32).max(1));
                    // Pada NV12, warna ada setelah semua baris terang.
                    let rows = if plain { h } else { (v.len() * 2 / 3 / stride).max(h) };
                    let ok = v.len() >= if plain { stride * h } else { stride * rows + stride * (h / 2) };
                    let i = image::RgbImage::from_fn(tw, th, |x, y| {
                        if !ok { return image::Rgb([0; 3]); }
                        let (x, mut y) = ((((x as f32 + 0.5) * k) as usize).min(w - 1), (((y as f32 + 0.5) * k) as usize).min(h - 1));
                        if plain {
                            if down { y = h - 1 - y; }
                            let c = &v[y * stride + x * 4..];
                            return image::Rgb([c[2], c[1], c[0]]);
                        }
                        let c = stride * rows + (y / 2).min(h / 2 - 1) * stride + (x / 2 * 2).min(stride - 2);
                        let (l, u, v) = ((v[y * stride + x] as f32 - 16.0) * 1.164, v[c] as f32 - 128.0, v[c + 1] as f32 - 128.0);
                        image::Rgb([l + 1.793 * v, l - 0.213 * u - 0.533 * v, l + 2.112 * u].map(|x| x.clamp(0.0, 255.0) as u8))
                    });
                    let _ = b.Unlock();
                    return if ok { Ok(i.into()) } else { Err("isi gambar kurang".into()) };
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return Err("habis tanpa gambar".into()); }
            }
            Err("tidak ada gambar".into())
        }
    }

    /// Satu pemutar dalam satu waktu: yang lama ditutup sampai tuntas dulu, baru yang baru mulai.
    static ONE: Mutex<()> = Mutex::new(());

    struct Engine(IMFMediaEngine);
    impl Drop for Engine {
        fn drop(&mut self) { unsafe { let _ = self.0.Shutdown(); SetThreadExecutionState(ES_CONTINUOUS); } }
    }

    struct Canvas { dev: ID3D11Device, ctx: ID3D11DeviceContext, tex: Option<(u32, u32, ID3D11Texture2D, ID3D11Texture2D)> }
    impl Canvas {
        unsafe fn new() -> Res<Self> {
            let make: unsafe extern "system" fn(Raw, i32, HMODULE, u32, *const i32, u32, u32, *mut Option<ID3D11Device>, *mut i32, *mut Option<ID3D11DeviceContext>) -> HRESULT =
                load(w!("d3d11.dll"), s!("D3D11CreateDevice"))?;
            let bgra = D3D11_CREATE_DEVICE_BGRA_SUPPORT.0;
            for (kind, flags) in [(D3D_DRIVER_TYPE_HARDWARE, bgra | D3D11_CREATE_DEVICE_VIDEO_SUPPORT.0), (D3D_DRIVER_TYPE_HARDWARE, bgra), (D3D_DRIVER_TYPE_WARP, bgra)] {
                let (mut d, mut c) = (None, None);
                let r = make(std::ptr::null_mut(), kind.0, HMODULE::default(), flags, std::ptr::null(), 0, D3D11_SDK_VERSION, &mut d, std::ptr::null_mut(), &mut c);
                if let (true, Some(dev), Some(ctx)) = (r.is_ok(), d, c) {
                    if let Ok(m) = ctx.cast::<ID3D11Multithread>() { let _ = m.SetMultithreadProtected(true); }
                    return Ok(Canvas { dev, ctx, tex: None });
                }
            }
            Err("Kartu grafisnya tidak bisa dipakai untuk memutar video.".into())
        }

        /// Gambar yang sedang tampil, sudah dikecilkan ke ukuran layar.
        unsafe fn grab(&mut self, e: &IMFMediaEngine, w: u32, h: u32) -> windows::core::Result<ColorImage> {
            if !matches!(&self.tex, Some(t) if (t.0, t.1) == (w, h)) {
                let mut d = D3D11_TEXTURE2D_DESC {
                    Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, CPUAccessFlags: 0, MiscFlags: 0,
                };
                let (mut a, mut b) = (None, None);
                self.dev.CreateTexture2D(&d, None, Some(&mut a))?;
                (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                self.dev.CreateTexture2D(&d, None, Some(&mut b))?;
                self.tex = a.zip(b).map(|(a, b)| (w, h, a, b));
            }
            let (_, _, a, b) = self.tex.as_ref().ok_or_else(windows::core::Error::empty)?;
            let all = MFVideoNormalizedRect { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 };
            let to = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            e.TransferVideoFrame(a, Some(&all), &to, Some(&MFARGB { rgbAlpha: 255, ..Default::default() }))?;
            self.ctx.CopyResource(b, a);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(b, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut px = Vec::with_capacity((w * h) as usize);
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
                px.extend(row.chunks_exact(4).map(|c| Color32::from_rgb(c[2], c[1], c[0])));
            }
            self.ctx.Unmap(b, 0);
            Ok(ColorImage { size: [w as usize, h as usize], pixels: px })
        }
    }

    pub fn run(path: &Path, vol: f64, st: &Mutex<State>, rx: Receiver<Cmd>, tx: Sender<Cmd>, ctx: &Context) -> Res<()> {
        unsafe {
            let (from, mut early) = (std::time::Instant::now(), vec![]);
            // Kalau yang lama tersangkut, jangan ikut menunggu selamanya.
            let _one = loop {
                let g = ONE.try_lock().ok();
                while let Ok(c) = rx.try_recv() {
                    // Sudah pindah ke file lain selagi menunggu giliran.
                    if matches!(c, Cmd::Quit) { return Ok(()); }
                    early.push(c);
                }
                if g.is_some() || from.elapsed().as_secs() >= 3 { break g; }
                std::thread::sleep(Duration::from_millis(15));
            };
            for c in early { let _ = tx.send(c); }
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = play(path, vol, st, rx, tx, ctx);
            CoUninitialize();
            r
        }
    }

    unsafe fn play(path: &Path, vol: f64, st: &Mutex<State>, rx: Receiver<Cmd>, tx: Sender<Cmd>, ctx: &Context) -> Res<()> {
        let plat = w!("mfplat.dll");
        let up: unsafe extern "system" fn(u32, u32) -> HRESULT = load(plat, s!("MFStartup"))?;
        let attrs: unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT = load(plat, s!("MFCreateAttributes"))?;
        let manager: unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT = load(plat, s!("MFCreateDXGIDeviceManager"))?;
        let file: unsafe extern "system" fn(MF_FILE_ACCESSMODE, MF_FILE_OPENMODE, MF_FILE_FLAGS, PCWSTR, *mut Option<IMFByteStream>) -> HRESULT = load(plat, s!("MFCreateFile"))?;
        // Dinyalakan sekali untuk selama Rapiin terbuka.
        static UP: std::sync::OnceLock<HRESULT> = std::sync::OnceLock::new();
        UP.get_or_init(|| up(MF_VERSION, 0)).ok().map_err(say)?;

        let mut canvas = Canvas::new()?;
        let (mut token, mut man, mut at) = (0, None, None);
        manager(&mut token, &mut man).ok().map_err(say)?;
        attrs(&mut at, 3).ok().map_err(say)?;
        let (Some(man), Some(at)) = (man, at) else { return Err("Pemutarnya gagal dimulai.".into()) };
        let engine = (|| {
            man.ResetDevice(&canvas.dev, token)?;
            let note: IMFMediaEngineNotify = Notify(tx).into();
            at.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &note)?;
            at.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &man)?;
            at.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            f.CreateInstance(0, &at)
        })().map_err(say)?;
        let engine = Engine(engine);
        let e = &engine.0;

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut stream = None;
        file(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, PCWSTR(wide.as_ptr()), &mut stream)
            .ok().map_err(|x| format!("Filenya tidak bisa dibuka ({:08X}).", x.code().0))?;
        // Alirannya sudah terbuka; nama ini hanya petunjuk jenis file, jadi tidak perlu alamat lengkap.
        let hint = BSTR::from(format!("file.{}", path.extension().unwrap_or_default().to_string_lossy()));
        e.cast::<IMFMediaEngineEx>().and_then(|x| x.SetSourceFromByteStream(stream.as_ref(), &hint)).map_err(say)?;
        let _ = e.SetVolume(vol);
        // Bisa saja sudah dijeda selagi menyiapkan.
        if st.lock().unwrap().playing { e.Play().map_err(say)?; }

        let turn = orientation(path);
        let (mut side, mut size, mut dirty, mut shown) = (1280u32, (0u32, 0u32), false, 0u64);
        loop {
            let active = st.lock().unwrap().playing;
            let mut next = match rx.recv_timeout(Duration::from_millis(if active { 5 } else { 60 })) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return Ok(()),
            };
            let mut seek = None;
            while let Some(c) = next {
                match c {
                    Cmd::Quit => {
                        // Lepaskan filenya saat ini juga, supaya bisa langsung dihapus.
                        let _ = e.Pause();
                        if let Some(f) = &stream { let _ = f.Close(); }
                        return Ok(());
                    }
                    Cmd::Play => {
                        if let Some(t) = seek.take() { let _ = e.SetCurrentTime(t); }
                        let _ = e.Play();
                    }
                    Cmd::Pause => { let _ = e.Pause(); }
                    Cmd::Seek(t) => seek = Some(t),
                    Cmd::Volume(v) => { let _ = e.SetVolume(v); }
                    Cmd::Fit(p) => { side = p; dirty = true; }
                    Cmd::Event(n, p1) => {
                        let mut g = st.lock().unwrap();
                        match MF_MEDIA_ENGINE_EVENT(n as i32) {
                            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => {
                                let _ = e.GetNativeVideoSize(Some(&mut size.0), Some(&mut size.1));
                                (g.ready, g.video, g.turn) = (true, e.HasVideo().as_bool() && size.0 > 0, turn);
                                g.dur = Some(e.GetDuration()).filter(|d| d.is_finite()).unwrap_or(0.0);
                            }
                            MF_MEDIA_ENGINE_EVENT_PLAYING => { (g.playing, g.ended) = (true, false); SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED); }
                            MF_MEDIA_ENGINE_EVENT_PAUSE => { g.playing = false; SetThreadExecutionState(ES_CONTINUOUS); }
                            MF_MEDIA_ENGINE_EVENT_ENDED => { (g.playing, g.ended, g.pos) = (false, true, g.dur); SetThreadExecutionState(ES_CONTINUOUS); }
                            MF_MEDIA_ENGINE_EVENT_ERROR => return Err(match p1 {
                                3 => "File ini rusak, jadi tidak bisa diputar.",
                                5 => "File ini dilindungi hak cipta (DRM), jadi tidak bisa diputar di sini.",
                                _ => "Windows di laptop ini tidak punya pembaca untuk format ini, atau filenya rusak.",
                            }.into()),
                            _ => {}
                        }
                        drop(g);
                        ctx.request_repaint();
                    }
                }
                next = rx.try_recv().ok();
            }
            if let Some(t) = seek { let _ = e.SetCurrentTime(t); }

            // Dipanggil langsung supaya S_FALSE (belum ada gambar baru) bisa dibedakan dari S_OK.
            let mut pts = 0i64;
            let fresh = size.0 > 0 && (Interface::vtable(e).OnVideoStreamTick)(Interface::as_raw(e), &mut pts).0 == 0;
            let pos = e.GetCurrentTime();
            if fresh || (dirty && shown > 0) {
                let k = (side as f32 / size.0.max(size.1) as f32).min(1.0);
                let (w, h) = (((size.0 as f32 * k) as u32).max(2), ((size.1 as f32 * k) as u32).max(2));
                if let Ok(i) = canvas.grab(e, w, h) {
                    st.lock().unwrap().frame = Some(i);
                    shown += 1;
                    dirty = false;
                    ctx.request_repaint();
                }
            }
            let mut g = st.lock().unwrap();
            if seek.is_none() && !g.ended && !e.IsSeeking().as_bool() && (pos - g.pos).abs() > 0.2 { g.pos = pos; ctx.request_repaint(); }
        }
    }

    unsafe fn orientation(p: &Path) -> u32 {
        use windows::Win32::UI::Shell::{PropertiesSystem::PROPERTYKEY, IShellItem2, SHCreateItemFromParsingName};
        const KEY: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x64440491_4C8B_11D1_8B70_080036B11A03), pid: 42 };
        let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(w.as_ptr()), None).and_then(|i| i.GetUInt32(&KEY)).unwrap_or(0) % 360
    }
}

/// Hanya untuk mencoba tampilannya di luar Windows: waktunya berjalan, tanpa gambar.
#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn frame(p: &Path, _: u32) -> Option<image::DynamicImage> {
        let o = p.with_extension("png");
        std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(p).args(["-frames:v", "1"]).arg(&o).status().ok()?;
        let i = image::open(&o).ok();
        let _ = std::fs::remove_file(o);
        i
    }
    pub fn run(_: &Path, _: f64, st: &Mutex<State>, rx: std::sync::mpsc::Receiver<Cmd>, _: Sender<Cmd>, ctx: &Context) -> Result<(), String> {
        { let mut g = st.lock().unwrap(); (g.ready, g.playing, g.dur) = (true, true, 83.0); }
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(Cmd::Quit) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                _ => { let mut g = st.lock().unwrap(); if g.playing { g.pos = (g.pos + 0.1).min(g.dur); } ctx.request_repaint(); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waktu() {
        assert_eq!(super::time(0.0), "0:00");
        assert_eq!(super::time(75.9), "1:15");
        assert_eq!(super::time(3723.0), "1:02:03");
        assert_eq!(super::time(f64::NAN), "0:00");
    }
}
