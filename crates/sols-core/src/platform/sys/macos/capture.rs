//! Screen capture, in global display points: one pixel per point, so a capture lines up with the window and
//! cursor coordinates on Retina displays too. Needs the Screen Recording permission.
//!
//! `CGWindowListCreateImage` is fast and there on every macOS so far, but Apple deprecated it in macOS 14 and took it
//! out of the SDK for macOS 15. It's looked up while the program runs, so a macOS without it can still start the macro.
//! ScreenCaptureKit takes its place then.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::Duration;

use block2::RcBlock;
use core_graphics::display::{
    CGPoint, CGRect, CGSize, kCGNullWindowID, kCGWindowImageNominalResolution, kCGWindowListOptionOnScreenOnly,
};
use core_graphics::image::{CGImage, CGImageRef};
use foreign_types::{ForeignType, ForeignTypeRef};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, sel};

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetBitmapInfo(image: core_graphics::sys::CGImageRef) -> u32;
}

/// `CGBitmapInfo`: the low five bits say where the alpha byte is, bits 12-14 the byte order.
const ALPHA_MASK: u32 = 0x1F;
const BYTE_ORDER_MASK: u32 = 0x7000;
const BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

/// Byte offsets of (red, green, blue) inside a 32-bit pixel with this bitmap info.
pub(super) fn channel_offsets(bitmap_info: u32) -> (usize, usize, usize) {
    // PremultipliedFirst (2), First (4) and NoneSkipFirst (6) put alpha before the colors.
    let alpha_first = matches!(bitmap_info & ALPHA_MASK, 2 | 4 | 6);
    let little = bitmap_info & BYTE_ORDER_MASK == BYTE_ORDER_32_LITTLE;
    match (alpha_first, little) {
        (true, true) => (2, 1, 0),   // ARGB read as a little-endian word: B G R A (the usual one)
        (true, false) => (1, 2, 3),  // A R G B
        (false, true) => (3, 2, 1),  // RGBA read as a little-endian word: A B G R
        (false, false) => (0, 1, 2), // R G B A
    }
}

/// Convert image rows to a BGRA buffer of exactly `out_w` x `out_h` (nearest pixel when the image
/// came back at another size).
pub(super) fn to_bgra(
    data: &[u8],
    (w, h): (usize, usize),
    bytes_per_row: usize,
    bitmap_info: u32,
    (out_w, out_h): (usize, usize),
) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || bytes_per_row < w * 4 || data.len() < bytes_per_row * (h - 1) + w * 4 {
        return None;
    }
    let (r, g, b) = channel_offsets(bitmap_info);
    let mut bgra = Vec::with_capacity(out_w * out_h * 4);
    for y in 0..out_h {
        let row = &data[(y * h / out_h) * bytes_per_row..];
        for x in 0..out_w {
            let px = &row[(x * w / out_w) * 4..];
            bgra.extend_from_slice(&[px[b], px[g], px[r], 255]);
        }
    }
    Some(bgra)
}

fn image_to_frame(image: &CGImageRef, r: Rect) -> Option<Frame> {
    if image.bits_per_pixel() != 32 {
        return None;
    }
    let info = unsafe { CGImageGetBitmapInfo(image.as_ptr()) };
    let data = image.data();
    let size = (image.width(), image.height());
    let bgra = to_bgra(data.bytes(), size, image.bytes_per_row(), info, (r.w as usize, r.h as usize))?;
    Some(Frame { rect: r, bgra })
}

type WindowListCreateImage = unsafe extern "C" fn(CGRect, u32, u32, u32) -> core_graphics::sys::CGImageRef;

fn grab_window_list(r: Rect) -> Option<Frame> {
    static CREATE: OnceLock<Option<WindowListCreateImage>> = OnceLock::new();
    let create = (*CREATE.get_or_init(|| unsafe {
        let function = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        (!function.is_null()).then(|| std::mem::transmute::<*mut c_void, WindowListCreateImage>(function))
    }))?;
    let bounds = CGRect::new(&CGPoint::new(r.x as f64, r.y as f64), &CGSize::new(r.w as f64, r.h as f64));
    let image = unsafe {
        let image = create(bounds, kCGWindowListOptionOnScreenOnly, kCGNullWindowID, kCGWindowImageNominalResolution);
        (!image.is_null()).then(|| CGImage::from_ptr(image))?
    };
    image_to_frame(&image, r)
}

/// ScreenCaptureKit's class for single pictures, if it can take one of a rectangle (from macOS 15.2 on).
fn screenshot_manager() -> Option<&'static AnyClass> {
    static LOADED: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *LOADED.get_or_init(|| {
        // Not linked, because a macOS older than 12.3 doesn't have it.
        let framework = c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";
        unsafe { libc::dlopen(framework.as_ptr(), libc::RTLD_LAZY) };
        AnyClass::get(c"SCScreenshotManager")
            .filter(|c| c.class_method(sel!(captureImageInRect:completionHandler:)).is_some())
    })
}

fn grab_screen_capture_kit(r: Rect) -> Option<Frame> {
    use objc2_core_foundation as cf;
    let manager = screenshot_manager()?;
    let (tx, rx) = crossbeam_channel::bounded(1);
    // Called on another thread. The image is only lent to it.
    let done = RcBlock::new(move |image: *mut c_void, _error: *mut AnyObject| {
        let frame = (!image.is_null()).then(|| image_to_frame(unsafe { CGImageRef::from_ptr(image.cast()) }, r));
        let _ = tx.send(frame.flatten());
    });
    let bounds = cf::CGRect::new(cf::CGPoint::new(r.x as f64, r.y as f64), cf::CGSize::new(r.w as f64, r.h as f64));
    objc2::rc::autoreleasepool(|_| {
        let _: () = unsafe { msg_send![manager, captureImageInRect: bounds, completionHandler: &*done] };
    });
    rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
}

/// Grab a screen rectangle.
pub fn grab(r: Rect) -> Option<Frame> {
    if r.w <= 0 || r.h <= 0 {
        return None;
    }
    grab_window_list(r).or_else(|| grab_screen_capture_kit(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ways have to show the same part of the screen.
    #[test]
    #[ignore = "needs macOS 15.2 or newer, a screen and the Screen Recording permission"]
    fn both_ways_show_the_same() {
        let r = Rect::new(0, 0, 400, 300);
        let timed = |f: fn(Rect) -> Option<Frame>| {
            f(r).expect("a picture");
            let start = std::time::Instant::now();
            let frame = (0..10).map(|_| f(r)).next_back().flatten().expect("a picture");
            (frame, start.elapsed() / 10)
        };
        let ((old, old_time), (new, new_time)) = (timed(grab_window_list), timed(grab_screen_capture_kit));
        let differences = old.bgra.iter().zip(&new.bgra).map(|(a, b)| u64::from(a.abs_diff(*b)));
        let average = differences.sum::<u64>() as f64 / old.bgra.len() as f64;
        let colors = new.bgra.chunks_exact(4).collect::<std::collections::HashSet<_>>().len();
        eprintln!("old {old_time:?}, new {new_time:?}, average difference {average:.2}, {colors} colors");
        assert_eq!(old.bgra.len(), new.bgra.len());
        assert!(average < 5.0 && colors > 1);
    }

    #[test]
    fn converts_pixel_layouts() {
        // One red pixel in each layout.
        let cases: [(u32, [u8; 4]); 4] = [
            (BYTE_ORDER_32_LITTLE | 2, [0, 0, 255, 255]), // BGRA
            (4, [255, 255, 0, 0]),                        // ARGB
            (BYTE_ORDER_32_LITTLE | 1, [255, 0, 0, 255]), // ABGR
            (5, [255, 0, 0, 255]),                        // RGBX
        ];
        for (info, px) in cases {
            assert_eq!(to_bgra(&px, (1, 1), 4, info, (1, 1)), Some(vec![0, 0, 255, 255]), "bitmap info {info:#x}");
        }
        // Rows can be padded; a 2x image is sampled down to the size that was asked for.
        let bgra = BYTE_ORDER_32_LITTLE | 2;
        let red = [0, 0, 255, 255];
        let blue = [255, 0, 0, 255];
        let mut data = Vec::new();
        for row in [[red, red, blue, blue], [red, red, blue, blue]] {
            for px in row {
                data.extend_from_slice(&px);
            }
            data.extend_from_slice(&[9; 8]);
        }
        assert_eq!(to_bgra(&data, (4, 2), 24, bgra, (2, 1)), Some([red, blue].concat()));
        // Too little data is refused.
        assert!(to_bgra(&data[..20], (4, 2), 24, bgra, (2, 1)).is_none());
    }
}
