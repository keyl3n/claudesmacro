//! Screen capture with `GetImage` on the X11 root window (root coordinates).
//!
//! Under a compositor the root window holds the composited screen, so this sees what the user
//! sees. In a Wayland session it only sees X11 (XWayland) windows, which Sober is by default.

use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

use super::x::{PixelLayout, x};
use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

/// Convert `GetImage` rows to BGRA and place them in a `full` frame at `at` (the captured part's
/// offset inside the frame). Pixels outside the captured part stay black.
#[allow(clippy::too_many_arguments)]
pub(super) fn to_bgra(
    data: &[u8],
    (cw, ch): (usize, usize),
    layout: PixelLayout,
    lsb_first: bool,
    masks: (u32, u32, u32),
    full: Rect,
    at: (usize, usize),
) -> Option<Vec<u8>> {
    let bytes_pp = layout.bits_per_pixel as usize / 8;
    if !(3..=4).contains(&bytes_pp) {
        return None;
    }
    let pad = (layout.scanline_pad as usize).max(8);
    let stride = (cw * layout.bits_per_pixel as usize).div_ceil(pad) * pad / 8;
    if data.len() < stride * ch {
        return None;
    }
    let (fw, fh) = (full.w as usize, full.h as usize);
    let mut bgra = vec![0u8; fw * fh * 4];
    for px in bgra.chunks_exact_mut(4) {
        px[3] = 255;
    }
    // The usual layout: 32 bits per pixel, little-endian, 0x00RRGGBB. That is BGRX in memory.
    let direct = bytes_pp == 4 && lsb_first && masks == (0x00FF_0000, 0x0000_FF00, 0x0000_00FF);
    let shift = |mask: u32| mask.trailing_zeros();
    for row in 0..ch {
        let src = &data[row * stride..row * stride + cw * bytes_pp];
        let start = ((at.1 + row) * fw + at.0) * 4;
        let dst = &mut bgra[start..start + cw * 4];
        if direct {
            dst.copy_from_slice(src);
            for px in dst.chunks_exact_mut(4) {
                px[3] = 255;
            }
            continue;
        }
        for (s, d) in src.chunks_exact(bytes_pp).zip(dst.chunks_exact_mut(4)) {
            let mut pixel = 0u32;
            for (i, b) in s.iter().enumerate() {
                let pos = if lsb_first { i } else { bytes_pp - 1 - i };
                pixel |= (*b as u32) << (8 * pos);
            }
            d[0] = ((pixel & masks.2) >> shift(masks.2)) as u8;
            d[1] = ((pixel & masks.1) >> shift(masks.1)) as u8;
            d[2] = ((pixel & masks.0) >> shift(masks.0)) as u8;
        }
    }
    Some(bgra)
}

/// Grab a screen rectangle. The part outside the screen comes back black (`GetImage` itself
/// refuses a rectangle that isn't fully on screen).
pub fn grab(r: Rect) -> Option<Frame> {
    let x = x()?;
    let (sw, sh) = x.root_size()?;
    let (x0, y0) = (r.x.max(0), r.y.max(0));
    let (x1, y1) = ((r.x + r.w).min(sw), (r.y + r.h).min(sh));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let reply = x
        .conn
        .get_image(ImageFormat::Z_PIXMAP, x.root, x0 as i16, y0 as i16, cw as u16, ch as u16, !0)
        .ok()?
        .reply()
        .ok()?;
    let layout = x.layout(reply.depth)?;
    let at = ((x0 - r.x) as usize, (y0 - r.y) as usize);
    let bgra = to_bgra(&reply.data, (cw, ch), layout, x.lsb_first, x.masks, r, at)?;
    Some(Frame { rect: r, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_pixel_layouts() {
        let rgb_masks = (0x00FF_0000, 0x0000_FF00, 0x0000_00FF);
        let l32 = PixelLayout { bits_per_pixel: 32, scanline_pad: 32 };
        let full = Rect::new(0, 0, 2, 1);
        // Little-endian 0x00RRGGBB: red, then green.
        let data = [0, 0, 255, 0, 0, 255, 0, 0];
        let out = to_bgra(&data, (2, 1), l32, true, rgb_masks, full, (0, 0)).unwrap();
        assert_eq!(out, [0, 0, 255, 255, 0, 255, 0, 255]);
        // The same pixels from a big-endian server.
        let data = [0, 255, 0, 0, 0, 0, 255, 0];
        let out = to_bgra(&data, (2, 1), l32, false, rgb_masks, full, (0, 0)).unwrap();
        assert_eq!(out, [0, 0, 255, 255, 0, 255, 0, 255]);
        // A BGR visual (red in the low byte).
        let data = [255, 0, 0, 0, 0, 255, 0, 0];
        let out = to_bgra(&data, (2, 1), l32, true, (0xFF, 0xFF00, 0xFF_0000), full, (0, 0)).unwrap();
        assert_eq!(out, [0, 0, 255, 255, 0, 255, 0, 255]);
        // 24 bits per pixel with rows padded to 32 bits: one red pixel per row.
        let l24 = PixelLayout { bits_per_pixel: 24, scanline_pad: 32 };
        let data = [0, 0, 255, 9, 0, 0, 255, 9];
        let out = to_bgra(&data, (1, 2), l24, true, rgb_masks, Rect::new(0, 0, 1, 2), (0, 0)).unwrap();
        assert_eq!(out, [0, 0, 255, 255, 0, 0, 255, 255]);
        // A capture clipped at the screen edge sits at its offset; the rest is black.
        let data = [0, 0, 255, 0];
        let out = to_bgra(&data, (1, 1), l32, true, rgb_masks, Rect::new(-1, 0, 2, 1), (1, 0)).unwrap();
        assert_eq!(out, [0, 0, 0, 255, 0, 0, 255, 255]);
        // Too little data is refused, not read out of bounds.
        assert!(to_bgra(&[0, 0, 255], (1, 1), l32, true, rgb_masks, Rect::new(0, 0, 1, 1), (0, 0)).is_none());
    }
}
