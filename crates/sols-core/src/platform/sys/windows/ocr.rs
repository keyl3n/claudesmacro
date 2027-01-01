//! Windows.Media.Ocr.
//!
//! The engine is created for en-US explicitly (the user also has ar-SA and zh-Hans OCR packs, and
//! the profile default could pick one of those).

use anyhow::{Result, anyhow};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

/// The largest width and height the engine takes, which is up to the system (10,000 on a Windows 11 of 2026).
pub fn max_size() -> u32 {
    /// A cautious one, for when Windows doesn't say.
    const UNKNOWN: u32 = 2_600;
    OcrEngine::MaxImageDimension().unwrap_or(UNKNOWN)
}

pub struct Engine(OcrEngine);

impl Engine {
    /// Called on the OCR thread, which then owns the engine.
    pub fn create() -> Result<Engine> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let lang = Language::CreateLanguage(&HSTRING::from("en-US"))?;
        if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false)
            && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang)
        {
            return Ok(Engine(engine));
        }
        OcrEngine::TryCreateFromUserProfileLanguages().map(Engine).map_err(|_| {
            anyhow!("No Windows OCR language pack is installed (install English OCR in Windows settings).")
        })
    }

    /// Text in a BGRA image, one line per text line.
    pub fn recognize(&self, w: u32, h: u32, bgra: &[u8]) -> Result<String> {
        let buf = CryptographicBuffer::CreateFromByteArray(bgra)?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let result = self.0.RecognizeAsync(&bmp)?.join()?;
        let lines = result.Lines()?;
        let mut out = Vec::new();
        for i in 0..lines.Size()? {
            out.push(lines.GetAt(i)?.Text()?.to_string());
        }
        Ok(out.join(
            "
",
        ))
    }
}
