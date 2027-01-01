//! OCR on a dedicated worker thread (never the GUI thread).
//!
//! The engine is the system's own on Windows (Windows.Media.Ocr) and Tesseract on Linux and macOS
//! (see `sys::ocr`). An engine that can't be created surfaces as an `Err` from
//! [`OcrService::status`] and disables the OCR features.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use crossbeam_channel::{RecvTimeoutError, Sender, bounded, unbounded};
use image::GrayImage;
use parking_lot::Mutex;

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

/// How long one reading may take.
const TIMEOUT: Duration = Duration::from_secs(10);
/// So many readings in a row without an answer mean that the engine hangs.
const MAX_TIMEOUTS: u32 = 3;
/// How often a new engine is started within an hour. One that hangs can't be ended, so each takes memory for good.
const MAX_RESTARTS: usize = 5;
const HANGS: &str = "OCR doesn't answer anymore. Restart the macro; if that doesn't help, restart the computer.";

type Status = Arc<Mutex<Result<(), String>>>;
/// Reads the text of a picture (width, height, BGRA).
type Engine = Box<dyn Fn(u32, u32, &[u8]) -> Result<String>>;
type CreateEngine = fn() -> Result<Engine>;

pub struct OcrService {
    worker: Mutex<Worker>,
    create: CreateEngine,
    timeout: Duration,
}

/// The thread with the engine, and how it's doing.
struct Worker {
    tx: Sender<Request>,
    status: Status,
    /// Counts the threads, so that a late answer isn't taken for the new one's.
    number: u32,
    timeouts: u32,
    restarts: Vec<Instant>,
}

/// Start a thread that answers requests until nobody can send any.
fn start_worker(create: CreateEngine) -> (Sender<Request>, Status) {
    let (tx, rx) = unbounded::<Request>();
    let status: Status = Arc::new(Mutex::new(Err("OCR is starting".to_string())));
    let st = status.clone();
    std::thread::Builder::new()
        .name("ocr".into())
        .spawn(move || {
            let engine = match create() {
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
                    Some(engine) => engine(req.w, req.h, &req.bgra).map_err(|e| e.to_string()),
                    None => Err("OCR unavailable".to_string()),
                };
                let _ = req.reply.send(res);
            }
        })
        .expect("spawn ocr thread");
    (tx, status)
}

impl OcrService {
    pub fn start() -> Self {
        let create = || {
            let engine = super::sys::ocr::Engine::create()?;
            Ok(Box::new(move |w, h, bgra: &[u8]| engine.recognize(w, h, bgra)) as Engine)
        };
        Self::with(create, TIMEOUT)
    }

    fn with(create: CreateEngine, timeout: Duration) -> Self {
        let (tx, status) = start_worker(create);
        let worker = Worker { tx, status, number: 0, timeouts: 0, restarts: Vec::new() };
        Self { worker: Mutex::new(worker), create, timeout }
    }

    /// `Ok(())` when OCR works, else the reason it doesn't.
    pub fn status(&self) -> Result<(), String> {
        self.worker.lock().status.lock().clone()
    }

    /// OCR a captured frame (preprocessed per `opts`).
    pub fn read(&self, frame: &Frame, opts: OcrOptions) -> Result<String> {
        let (w, h, bgra) = preprocess(frame, opts);
        let (rtx, rrx) = bounded(1);
        let number = {
            let worker = self.worker.lock();
            // A thread that's gone drops the request, which the wait below notices.
            let _ = worker.tx.send(Request { w, h, bgra, reply: rtx });
            worker.number
        };
        let answer = rrx.recv_timeout(self.timeout);
        let mut worker = self.worker.lock();
        if worker.number == number {
            match answer {
                Ok(_) => worker.timeouts = 0,
                Err(RecvTimeoutError::Timeout) => {
                    worker.timeouts += 1;
                    if worker.timeouts >= MAX_TIMEOUTS {
                        worker.restart(self.create);
                    }
                }
                // It crashed.
                Err(RecvTimeoutError::Disconnected) => worker.restart(self.create),
            }
        }
        drop(worker);
        answer.map_err(|_| anyhow!("OCR timed out"))?.map_err(|e| anyhow!(e))
    }
}

impl Worker {
    fn restart(&mut self, create: CreateEngine) {
        self.timeouts = 0;
        self.restarts.retain(|t| t.elapsed() < Duration::from_secs(60 * 60));
        if self.restarts.len() >= MAX_RESTARTS {
            if self.status.lock().is_ok() {
                tracing::error!("OCR stopped working again. It was started {MAX_RESTARTS} times within an hour");
            }
            *self.status.lock() = Err(HANGS.into());
            return;
        }
        tracing::error!("OCR doesn't answer: starting it again");
        self.restarts.push(Instant::now());
        self.number += 1;
        (self.tx, self.status) = start_worker(create);
    }
}

/// The largest width and height the engine takes.
fn max_size() -> u32 {
    static MAX: OnceLock<u32> = OnceLock::new();
    *MAX.get_or_init(super::sys::ocr::max_size)
}

/// The size to read a `w` by `h` picture at: `scale` times its own, or less if that's over `max`. A picture that is
/// too large itself is made smaller.
fn size_for(w: u32, h: u32, scale: u32, max: u32) -> (u32, u32) {
    let longest = w.max(h);
    let scale = scale.clamp(1, (max / longest).max(1));
    if longest <= max {
        return (w * scale, h * scale);
    }
    let shrink = |side: u32| (u64::from(side) * u64::from(max) / u64::from(longest)).max(1) as u32;
    (shrink(w), shrink(h))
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
    let size = size_for(w, h, opts.scale, max_size());
    let gray = if size != (w, h) {
        image::imageops::resize(&gray, size.0, size.1, image::imageops::FilterType::Triangle)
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

    #[test]
    fn pictures_fit_the_engine() {
        assert_eq!(size_for(950, 100, 3, 10_000), (2_850, 300));
        // With a lower limit.
        assert_eq!(size_for(950, 100, 3, 2_600), (1_900, 200));
        assert_eq!(size_for(2_000, 100, 3, 2_600), (2_000, 100));
        assert_eq!(size_for(3_840, 1_200, 2, 2_600), (2_600, 812));
        assert_eq!(size_for(5, 20_000, 1, 10_000), (2, 10_000));
        assert!((2_600..=32_767).contains(&max_size()), "{}", max_size());
    }

    /// Real OCR round trip on a rendered screen region is environment-dependent; just make sure
    /// the service starts and reports a status.
    #[test]
    fn service_starts() {
        let s = OcrService::start();
        std::thread::sleep(Duration::from_millis(1500));
        let _ = s.status();
    }

    #[test]
    fn a_hanging_or_crashed_engine_is_replaced() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static STARTED: AtomicU32 = AtomicU32::new(0);
        // The first engine hangs, the second one crashes, the third one works.
        let create: CreateEngine = || {
            let n = STARTED.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(move |_, _, _: &[u8]| match n {
                0 => loop {
                    std::thread::park();
                },
                1 => panic!("a crash in the engine"),
                _ => Ok(format!("read by {n}")),
            }))
        };
        let ocr = OcrService::with(create, Duration::from_millis(200));
        let frame = Frame { rect: Rect::new(0, 0, 4, 2), bgra: vec![10; 4 * 2 * 4] };
        let read = || ocr.read(&frame, OcrOptions::default()).map_err(|e| e.to_string());
        for _ in 0..MAX_TIMEOUTS {
            assert!(read().is_err());
        }
        assert!(read().is_err());
        assert_eq!(read(), Ok("read by 2".into()));
        assert_eq!(ocr.status(), Ok(()));
    }

    #[test]
    fn an_engine_that_always_crashes_is_given_up() {
        let create: CreateEngine = || Ok(Box::new(|_, _, _: &[u8]| panic!("a crash in the engine")));
        let ocr = OcrService::with(create, Duration::from_secs(5));
        let frame = Frame { rect: Rect::new(0, 0, 4, 2), bgra: vec![10; 4 * 2 * 4] };
        for _ in 0..MAX_RESTARTS + 2 {
            assert!(ocr.read(&frame, OcrOptions::default()).is_err());
        }
        assert_eq!(ocr.status(), Err(HANGS.to_string()));
    }
}
