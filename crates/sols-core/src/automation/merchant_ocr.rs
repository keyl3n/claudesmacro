//! Merchant detection from the chat box (OCR), read-only: no input is sent, so this runs on the
//! supervisor thread. Each merchant's arrival text is read through its own color mask
//! (J.JARAM `ocr_worker.py`): Jester purple, Mari white, Rin orange.

use crate::config::Config;
use crate::config::calibration::Rect;
use crate::data::merchants::MERCHANTS;
use crate::platform::capture::{self, Frame};
use crate::platform::fuzzy;
use crate::platform::ocr::{OcrOptions, OcrService};

pub struct OcrHit {
    pub merchant: String,
    pub score: f64,
    pub crop: Frame,
}

/// Read the chat region and return the best merchant match above the threshold.
pub fn check(cfg: &Config, client: Rect, ocr: &OcrService) -> Option<OcrHit> {
    let region = cfg.calibration.region("chat_box_ocr_pos", client)?;
    let frame = capture::grab(region)?;
    let mut best: Option<(String, f64, String)> = None;
    for m in MERCHANTS {
        let opts = OcrOptions { scale: 2, color_mask: Some((m.chat_rgb, 60)) };
        let Ok(text) = ocr.read(&frame, opts) else { continue };
        let score = fuzzy::best_line_score(&text, m.chat_text, 4);
        if score >= cfg.merchants.ocr_threshold as f64 && best.as_ref().map(|b| score > b.1).unwrap_or(true) {
            best = Some((m.name.to_string(), score, text));
        }
    }
    let (mut name, score, text) = best?;
    // Mari ("...") vs Rin ("!!") tie-break on punctuation.
    if name == "Mari" || name == "Rin" {
        if text.contains("!!") && !text.contains("...") {
            name = "Rin".into();
        } else if text.contains("...") && !text.contains("!!") {
            name = "Mari".into();
        }
    }
    Some(OcrHit { merchant: name, score, crop: frame })
}
