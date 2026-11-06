//! Windows.Media.Ocr on a dedicated worker thread (never the GUI thread).
//!
//! The engine is created for en-US explicitly (the user also has ar-SA and zh-Hans OCR packs, and
//! the profile default could pick one of those). A missing language pack surfaces as an `Err` and
//! disables OCR features.

use std::time::Duration;

use anyhow::{Result, anyhow};
use crossbeam_channel::{Sender, bounded, unbounded};
use image::GrayImage;
use parking_lot::Mutex;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

use super::capture::Frame;

/// How to prepare a capture for OCR.
#[derive(Clone, Copy, Debug)]
pub struct OcrOptions {
    /// Upscale factor (2-3 helps small UI text).
    pub scale: u32,
    /// Keep only pixels close to this color (rendered as dark text on white).
    pub color_mask: Option<([u8; 3], u8)>,
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self { scale: 3, color_mask: None }
    }
}

struct Request {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
    reply: Sender<Result<String, String>>,
}

pub struct OcrService {
    tx: Sender<Request>,
    status: std::sync::Arc<Mutex<Result<(), String>>>,
}

fn create_engine() -> Result<OcrEngine> {
    let lang = Language::CreateLanguage(&HSTRING::from("en-US"))?;
    if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false)
        && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang)
    {
        return Ok(engine);
    }
    OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| anyhow!("No Windows OCR language pack is installed (install English OCR in Windows settings)."))
}

fn recognize(engine: &OcrEngine, w: u32, h: u32, bgra: &[u8]) -> Result<String> {
    let buf = CryptographicBuffer::CreateFromByteArray(bgra)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    let result = engine.RecognizeAsync(&bmp)?.join()?;
    let lines = result.Lines()?;
    let mut out = Vec::new();
    for i in 0..lines.Size()? {
        out.push(lines.GetAt(i)?.Text()?.to_string());
    }
    Ok(out.join("\n"))
}

impl OcrService {
    pub fn start() -> Self {
        let (tx, rx) = unbounded::<Request>();
        let status = std::sync::Arc::new(Mutex::new(Err("OCR is starting".to_string())));
        let st = status.clone();
        std::thread::Builder::new()
            .name("ocr".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let engine = match create_engine() {
                    Ok(e) => {
                        *st.lock() = Ok(());
                        Some(e)
                    }
                    Err(e) => {
                        tracing::warn!("OCR unavailable: {e}");
                        *st.lock() = Err(e.to_string());
                        None
                    }
                };
                while let Ok(req) = rx.recv() {
                    let res = match &engine {
                        Some(engine) => recognize(engine, req.w, req.h, &req.bgra).map_err(|e| e.to_string()),
                        None => Err("OCR unavailable".to_string()),
                    };
                    let _ = req.reply.send(res);
                }
            })
            .expect("spawn ocr thread");
        Self { tx, status }
    }

    /// `Ok(())` when OCR works, else the reason it doesn't.
    pub fn status(&self) -> Result<(), String> {
        self.status.lock().clone()
    }

    /// OCR a captured frame (preprocessed per `opts`).
    pub fn read(&self, frame: &Frame, opts: OcrOptions) -> Result<String> {
        let (w, h, bgra) = preprocess(frame, opts);
        let (rtx, rrx) = bounded(1);
        self.tx.send(Request { w, h, bgra, reply: rtx }).map_err(|_| anyhow!("OCR thread stopped"))?;
        rrx.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("OCR timed out"))?.map_err(|e| anyhow!(e))
    }
}

/// Mask/grayscale -> autocontrast -> dark-text-on-light -> upscale -> BGRA.
pub fn preprocess(frame: &Frame, opts: OcrOptions) -> (u32, u32, Vec<u8>) {
    let (w, h) = (frame.rect.w.max(1) as u32, frame.rect.h.max(1) as u32);
    let mut gray = GrayImage::new(w, h);
    for (i, p) in frame.bgra.chunks_exact(4).enumerate() {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        let rgb = [p[2], p[1], p[0]];
        let v = match opts.color_mask {
            Some((c, tol)) => {
                if super::capture::rgb_close(rgb, c, tol) {
                    0
                } else {
                    255
                }
            }
            None => ((rgb[0] as u32 * 299 + rgb[1] as u32 * 587 + rgb[2] as u32 * 114) / 1000) as u8,
        };
        gray.put_pixel(x, y, image::Luma([v]));
    }
    if opts.color_mask.is_none() {
        // Autocontrast, then make the text dark on a light background (Roblox UI is mostly light
        // text on dark panels).
        let (mut lo, mut hi, mut sum) = (255u8, 0u8, 0u64);
        for p in gray.pixels() {
            lo = lo.min(p[0]);
            hi = hi.max(p[0]);
            sum += p[0] as u64;
        }
        let mean = sum / (w as u64 * h as u64).max(1);
        let range = (hi.saturating_sub(lo)).max(1) as f32;
        let invert = mean < 128;
        for p in gray.pixels_mut() {
            let mut v = (((p[0].saturating_sub(lo)) as f32 / range) * 255.0) as u8;
            if invert {
                v = 255 - v;
            }
            p[0] = v;
        }
    }
    let max_dim = 9_000u32;
    let mut scale = opts.scale.max(1);
    while scale > 1 && (w * scale > max_dim || h * scale > max_dim) {
        scale -= 1;
    }
    let gray = if scale > 1 {
        image::imageops::resize(&gray, w * scale, h * scale, image::imageops::FilterType::Triangle)
    } else {
        gray
    };
    let (ow, oh) = gray.dimensions();
    let mut bgra = Vec::with_capacity((ow * oh * 4) as usize);
    for p in gray.pixels() {
        bgra.extend_from_slice(&[p[0], p[0], p[0], 255]);
    }
    (ow, oh, bgra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::Rect;

    #[test]
    fn preprocess_shapes() {
        let f = Frame { rect: Rect::new(0, 0, 4, 2), bgra: vec![10; 4 * 2 * 4] };
        let (w, h, bgra) = preprocess(&f, OcrOptions { scale: 3, color_mask: None });
        assert_eq!((w, h), (12, 6));
        assert_eq!(bgra.len(), 12 * 6 * 4);
        let (_, _, masked) = preprocess(&f, OcrOptions { scale: 1, color_mask: Some(([10, 10, 10], 0)) });
        assert_eq!(masked[0], 0); // matching pixels become dark text
    }

    /// Real OCR round trip on a rendered screen region is environment-dependent; just make sure
    /// the service starts and reports a status.
    #[test]
    fn service_starts() {
        let s = OcrService::start();
        std::thread::sleep(Duration::from_millis(1500));
        let _ = s.status();
    }
}
