//! Sambungan langsung ke HP untuk mtp.rs, lewat driver bawaan Windows.

use crate::mtp::Pipe;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Devices::PortableDevices::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

pub struct Wire { dev: Mutex<Dev>, name: String, live: Mutex<Option<(Hold, Instant)>>, hung: AtomicBool }
/// Perangkat yang sedang ditunggu jawabannya, supaya bisa dibatalkan dari thread lain.
struct Hold(IPortableDevice);
unsafe impl Send for Hold {}
struct Dev { it: Option<IPortableDevice>, sour: u32, good: u32, why: String }
// Perangkatnya dibuat dengan penengah bebas-thread, dan selalu dipakai bergantian lewat Mutex.
unsafe impl Send for Dev {}

type Lines = Mutex<HashMap<String, Arc<Wire>>>;
fn lines() -> &'static Lines { static L: OnceLock<Lines> = OnceLock::new(); L.get_or_init(Default::default) }

/// Sambungan ke HP ini, dibuat sekali.
pub fn wire(name: &str) -> Arc<Wire> {
    lines().lock().unwrap().entry(name.into()).or_insert_with(|| Arc::new(Wire { dev: Mutex::new(Dev { it: None, sour: 0, good: 0, why: String::new() }), name: name.into(), live: Mutex::new(None), hung: AtomicBool::new(false) })).clone()
}
/// HP dicolok atau dicabut: mulai dari awal lagi.
pub fn reset() {
    lines().lock().unwrap().clear();
    static ONE: OnceLock<()> = OnceLock::new();
    ONE.get_or_init(|| { std::thread::spawn(watch); });
}

/// HP yang diam terlalu lama tidak boleh menahan Rapiin: permintaannya dibatalkan, lalu dibaca lewat cara Windows.
fn watch() {
    let _com = crate::platform::Com::new();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let v: Vec<Arc<Wire>> = lines().lock().unwrap().values().cloned().collect();
        for w in v {
            let late = w.live.lock().unwrap().as_ref().filter(|x| x.1.elapsed() > Duration::from_secs(25)).map(|x| Hold(x.0 .0.clone()));
            if let Some(d) = late { w.hung.store(true, Ordering::Relaxed); let _ = unsafe { d.0.Cancel() }; }
        }
    }
}

fn say(at: &str, e: windows::core::Error) -> String { format!("{at} 0x{:08X}", e.code().0 as u32) }

impl Wire {
    /// Jalur cepat masih layak dicoba.
    pub fn on(&self) -> bool { !self.hung.load(Ordering::Relaxed) && self.dev.lock().unwrap().sour < 3 }
    /// Kabar untuk Riwayat: sudah pernah berhasil atau belum, dan keluhan terakhirnya.
    pub fn news(&self) -> (bool, String) { let d = self.dev.lock().unwrap(); (d.good > 0, d.why.clone()) }

    unsafe fn open(&self) -> Result<IPortableDevice, String> {
        let info: IPortableDeviceValues = CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER).map_err(|e| say("siap", e))?;
        let _ = info.SetStringValue(&WPD_CLIENT_NAME, windows::core::w!("Rapiin"));
        let _ = info.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1);
        let _ = info.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0);
        let _ = info.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0);
        // SECURITY_IMPERSONATION, syarat dari driver-nya
        let _ = info.SetUnsignedIntegerValue(&WPD_CLIENT_SECURITY_QUALITY_OF_SERVICE, 2 << 16);
        let d: IPortableDevice = CoCreateInstance(&PortableDeviceFTM, None, CLSCTX_INPROC_SERVER).map_err(|e| say("alat", e))?;
        let w: Vec<u16> = self.name.encode_utf16().chain([0]).collect();
        d.Open(PCWSTR(w.as_ptr()), &info).map_err(|e| say("buka", e))?;
        Ok(d)
    }

    unsafe fn send(d: &IPortableDevice, cmd: &PROPERTYKEY, fill: impl FnOnce(&IPortableDeviceValues) -> windows::core::Result<()>) -> Result<IPortableDeviceValues, String> {
        let run = || -> windows::core::Result<IPortableDeviceValues> {
            let v: IPortableDeviceValues = CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)?;
            v.SetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY, &cmd.fmtid)?;
            v.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, cmd.pid)?;
            fill(&v)?;
            let r = d.SendCommand(0, &v)?;
            r.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT).unwrap_or(HRESULT(0)).ok()?;
            Ok(r)
        };
        run().map_err(|e| say(&format!("perintah {}", cmd.pid), e))
    }

    /// Err(true, ..) = sambungannya sendiri bermasalah; Err(false, ..) = HP menjawab tidak bisa.
    unsafe fn talk(d: &IPortableDevice, op: u16, params: &[u32]) -> Result<Vec<u8>, (bool, String)> {
        let list: IPortableDevicePropVariantCollection = CoCreateInstance(&PortableDevicePropVariantCollection, None, CLSCTX_INPROC_SERVER).map_err(|e| (true, say("daftar", e)))?;
        for p in params { list.Add(&PROPVARIANT::from(*p)).map_err(|e| (true, say("isi", e)))?; }
        let r = Self::send(d, &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ, |v| {
            v.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, op as u32)?;
            v.SetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS, &list)
        }).map_err(|e| (true, e))?;
        let c: PWSTR = r.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT).map_err(|e| (true, say("sesi", e)))?;
        let all = r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE).unwrap_or(0) as usize;
        let step = (r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE).unwrap_or(0) as usize).clamp(64 << 10, 1 << 20);
        let mut out: Vec<u8> = Vec::with_capacity(all.min(32 << 20));
        let mut bad = None;
        while out.len() < all {
            let n = step.min(all - out.len());
            let blank = vec![0u8; n];
            let r = match Self::send(d, &WPD_COMMAND_MTP_EXT_READ_DATA, |v| {
                v.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, c)?;
                v.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ, n as u32)?;
                v.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &blank)
            }) { Ok(r) => r, Err(e) => { bad = Some(e); break; } };
            let got = r.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ).unwrap_or(0) as usize;
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            let ok = r.GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut p, &mut len).is_ok() && !p.is_null();
            if ok { out.extend_from_slice(std::slice::from_raw_parts(p, got.min(len as usize))); CoTaskMemFree(Some(p as *const _)); }
            if !ok || got == 0 { bad = Some("data berhenti di tengah".into()); break; }
        }
        // Selalu ditutup, supaya HP siap menerima perintah berikutnya.
        let end = Self::send(d, &WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, |v| v.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, c));
        CoTaskMemFree(Some(c.0 as *const _));
        if let Some(e) = bad { return Err((true, e)); }
        let code = end.map_err(|e| (true, e))?.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE).map_err(|e| (true, say("jawaban", e)))?;
        if code == 0x2001 { Ok(out) } else { Err((false, format!("perintah {op:04X} dijawab {code:04X}"))) }
    }
}

impl Pipe for Wire {
    fn ask(&self, op: u16, params: &[u32]) -> Result<Vec<u8>, String> {
        for turn in 0..4 {
            let mut g = self.dev.lock().unwrap();
            if self.hung.load(Ordering::Relaxed) { g.why = "HP tidak menjawab selama 25 detik".into(); return Err(g.why.clone()); }
            if g.sour >= 3 { return Err(g.why.clone()); }
            if g.it.is_none() { match unsafe { self.open() } { Ok(d) => g.it = Some(d), Err(e) => { g.sour += 1; g.why = e.clone(); return Err(e); } } }
            let d = g.it.clone().unwrap();
            *self.live.lock().unwrap() = Some((Hold(d.clone()), Instant::now()));
            let r = unsafe { Self::talk(&d, op, params) };
            *self.live.lock().unwrap() = None;
            match r {
                Ok(v) => { g.sour = 0; g.good += 1; return Ok(v); }
                // 2019 = HP sedang sibuk
                Err((false, e)) if e.ends_with("2019") && turn < 3 => { drop(g); std::thread::sleep(std::time::Duration::from_millis(120)); }
                Err((false, e)) => { g.why = e.clone(); return Err(e); }
                Err((true, e)) => { g.sour += 1; g.why = e.clone(); g.it = None; let _ = unsafe { d.Close() }; return Err(e); }
            }
        }
        Err("HP sedang sibuk".into())
    }
}

