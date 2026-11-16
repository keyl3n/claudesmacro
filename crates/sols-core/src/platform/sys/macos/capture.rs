//! Screen capture with `CGWindowListCreateImage` (global display points).
//!
//! The image is asked for at nominal resolution, one pixel per point, so a capture lines up with
//! the window and cursor coordinates on Retina displays too. Needs the Screen Recording
//! permission; without it macOS returns the desktop picture with no windows on it.

use core_graphics::display::{
    CGDisplay, CGPoint, CGRect, CGSize, kCGNullWindowID, kCGWindowImageNominalResolution,
    kCGWindowListOptionOnScreenOnly,
};
use core_graphics::image::CGImage;
use foreign_types::ForeignType;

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

fn image_to_frame(image: &CGImage, r: Rect) -> Option<Frame> {
    if image.bits_per_pixel() != 32 {
        return None;
    }
    let info = unsafe { CGImageGetBitmapInfo(image.as_ptr()) };
    let data = image.data();
    let size = (image.width(), image.height());
    let bgra = to_bgra(data.bytes(), size, image.bytes_per_row(), info, (r.w as usize, r.h as usize))?;
    Some(Frame { rect: r, bgra })
}

/// Grab a screen rectangle.
pub fn grab(r: Rect) -> Option<Frame> {
    let bounds = CGRect::new(&CGPoint::new(r.x as f64, r.y as f64), &CGSize::new(r.w as f64, r.h as f64));
    let image = CGDisplay::screenshot(
        bounds,
        kCGWindowListOptionOnScreenOnly,
        kCGNullWindowID,
        kCGWindowImageNominalResolution,
    )?;
    image_to_frame(&image, r)
}

#[cfg(test)]
mod tests {
    use super::*;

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
