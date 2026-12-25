//! Halaman PDF jadi gambar, memakai pembaca PDF milik Windows.

use eframe::egui::{ColorImage, Context};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

pub enum Got {
    /// Ukuran tiap halaman
    Pages(Vec<(f32, f32)>),
    Page(usize, u32, Option<ColorImage>),
    Fail(String),
}

/// Buka di thread sendiri. Kirim (halaman, lebar piksel) untuk minta gambarnya.
pub fn open(ctx: &Context, p: PathBuf) -> (Sender<(usize, u32)>, Receiver<Got>) {
    let (ask, asked) = channel();
    let (tx, rx) = channel();
    let c = ctx.clone();
    std::thread::spawn(move || {
        let send = |g| { let _ = tx.send(g); c.request_repaint(); };
        if let Err(e) = imp::run(&p, asked, &send) { send(Got::Fail(e)); }
    });
    (ask, rx)
}

fn decode(b: &[u8]) -> Option<ColorImage> {
    let i = image::load_from_memory(b).ok()?.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::HSTRING;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    pub fn run(p: &std::path::Path, asked: Receiver<(usize, u32)>, send: &dyn Fn(Got)) -> Result<(), String> {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let doc = (|| {
            let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?.get()?;
            PdfDocument::LoadFromFileAsync(&f)?.get()
        })().map_err(|e: windows::core::Error| match e.code().0 as u32 {
            0x8007_052B => "PDF ini dikunci kata sandi.".to_string(),
            c => format!("PDF-nya tidak bisa dibaca ({c:08X})."),
        })?;
        let n = doc.PageCount().map_err(|e| e.message())?;
        let mut sizes = vec![];
        for i in 0..n {
            sizes.push(doc.GetPage(i).and_then(|p| p.Size()).map_or((595.0, 842.0), |s| (s.Width.max(1.0), s.Height.max(1.0))));
        }
        send(Got::Pages(sizes));
        while let Ok((i, w)) = asked.recv() {
            let r = (|| -> windows::core::Result<Vec<u8>> {
                let page = doc.GetPage(i as u32)?;
                let s = InMemoryRandomAccessStream::new()?;
                let o = PdfPageRenderOptions::new()?;
                o.SetDestinationWidth(w)?;
                page.RenderWithOptionsToStreamAsync(&s, &o)?.get()?;
                let len = s.Size()? as u32;
                let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
                r.LoadAsync(len)?.get()?;
                let mut b = vec![0u8; len as usize];
                r.ReadBytes(&mut b)?;
                Ok(b)
            })();
            send(Got::Page(i, w, r.ok().and_then(|b| decode(&b))));
        }
        Ok(())
    }
}

/// Untuk mencoba tampilannya di luar Windows.
#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn run(p: &std::path::Path, asked: Receiver<(usize, u32)>, send: &dyn Fn(Got)) -> Result<(), String> {
        let o = std::process::Command::new("pdfinfo").arg(p).output().map_err(|e| e.to_string())?;
        let t = String::from_utf8_lossy(&o.stdout).into_owned();
        let n: usize = t.lines().find_map(|l| l.strip_prefix("Pages:")).and_then(|x| x.trim().parse().ok()).ok_or("PDF-nya tidak bisa dibaca.")?;
        send(Got::Pages(vec![(595.0, 842.0); n]));
        while let Ok((i, w)) = asked.recv() {
            let k = (i + 1).to_string();
            let o = std::process::Command::new("pdftoppm").args(["-png", "-f", &k, "-l", &k, "-scale-to-x", &w.to_string(), "-scale-to-y", "-1"]).arg(p).output().map_err(|e| e.to_string())?;
            send(Got::Page(i, w, decode(&o.stdout)));
        }
        Ok(())
    }
}
