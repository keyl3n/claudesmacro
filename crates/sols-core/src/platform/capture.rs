//! Captured screen regions and the pixel queries the automation runs on them.
//!
//! [`grab`] reads the screen through the OS backend (BitBlt on Windows, X11 `GetImage` or PipeWire on
//! Linux, Quartz on macOS). The Roblox window is in the foreground while the macro acts on it, so a plain
//! screen read is fast and reliable. Alpha is always 255.

use crate::config::calibration::Rect;

/// A captured BGRA (top-down) image with its screen position.
#[derive(Clone, Debug)]
pub struct Frame {
    pub rect: Rect,
    pub bgra: Vec<u8>,
}

fn close(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

pub fn rgb_close(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    close(a[0], b[0], tol) && close(a[1], b[1], tol) && close(a[2], b[2], tol)
}

impl Frame {
    pub fn width(&self) -> i32 {
        self.rect.w
    }
    pub fn height(&self) -> i32 {
        self.rect.h
    }

    /// RGB at frame-local coordinates.
    pub fn local(&self, lx: i32, ly: i32) -> Option<[u8; 3]> {
        if lx < 0 || ly < 0 || lx >= self.rect.w || ly >= self.rect.h {
            return None;
        }
        let i = ((ly * self.rect.w + lx) * 4) as usize;
        Some([self.bgra[i + 2], self.bgra[i + 1], self.bgra[i]])
    }

    /// RGB at screen coordinates.
    pub fn pixel(&self, sx: i32, sy: i32) -> Option<[u8; 3]> {
        self.local(sx - self.rect.x, sy - self.rect.y)
    }

    /// First pixel (screen coords) within `tol` of `rgb`.
    pub fn find_color(&self, rgb: [u8; 3], tol: u8) -> Option<(i32, i32)> {
        for ly in 0..self.rect.h {
            for lx in 0..self.rect.w {
                if let Some(p) = self.local(lx, ly)
                    && rgb_close(p, rgb, tol)
                {
                    return Some((self.rect.x + lx, self.rect.y + ly));
                }
            }
        }
        None
    }

    pub fn count_color(&self, rgb: [u8; 3], tol: u8) -> usize {
        self.bgra.chunks_exact(4).filter(|p| rgb_close([p[2], p[1], p[0]], rgb, tol)).count()
    }

    /// Longest contiguous run of `rgb` (within `tol`) on frame-local row `ly`: (start x, width).
    pub fn longest_run_on_row(&self, ly: i32, rgb: [u8; 3], tol: u8) -> Option<(i32, i32)> {
        let mut best: Option<(i32, i32)> = None;
        let mut start: Option<i32> = None;
        for lx in 0..=self.rect.w {
            let hit = self.local(lx, ly).map(|p| rgb_close(p, rgb, tol)).unwrap_or(false);
            match (hit, start) {
                (true, None) => start = Some(lx),
                (false, Some(s)) => {
                    let w = lx - s;
                    if best.map(|b| w > b.1).unwrap_or(true) {
                        best = Some((self.rect.x + s, w));
                    }
                    start = None;
                }
                _ => {}
            }
        }
        best
    }

    /// Per-channel median color.
    pub fn median_rgb(&self) -> [u8; 3] {
        let mut ch: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for p in self.bgra.chunks_exact(4) {
            ch[0].push(p[2]);
            ch[1].push(p[1]);
            ch[2].push(p[0]);
        }
        let mut out = [0u8; 3];
        for (i, c) in ch.iter_mut().enumerate() {
            if c.is_empty() {
                continue;
            }
            c.sort_unstable();
            out[i] = c[c.len() / 2];
        }
        out
    }

    /// The part of the frame inside screen rectangle `r` (clipped to the frame), if any.
    pub fn crop(&self, r: Rect) -> Option<Frame> {
        let x0 = r.x.max(self.rect.x);
        let y0 = r.y.max(self.rect.y);
        let x1 = (r.x + r.w).min(self.rect.x + self.rect.w);
        let y1 = (r.y + r.h).min(self.rect.y + self.rect.h);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let mut bgra = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0..y1 {
            let start = (((y - self.rect.y) * self.rect.w + (x0 - self.rect.x)) * 4) as usize;
            bgra.extend_from_slice(&self.bgra[start..start + ((x1 - x0) * 4) as usize]);
        }
        Some(Frame { rect: Rect::new(x0, y0, x1 - x0, y1 - y0), bgra })
    }

    pub fn to_rgba_image(&self) -> image::RgbaImage {
        let mut rgba = Vec::with_capacity(self.bgra.len());
        for p in self.bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        image::RgbaImage::from_raw(self.rect.w as u32, self.rect.h as u32, rgba)
            .unwrap_or_else(|| image::RgbaImage::new(1, 1))
    }

    pub fn to_png(&self) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = self.to_rgba_image().write_to(&mut out, image::ImageFormat::Png);
        out.into_inner()
    }
}

/// A PNG (e.g. a test fixture cropped from a screenshot) as a frame whose top-left is at `origin`.
pub fn frame_from_png(bytes: &[u8], origin: (i32, i32)) -> Option<Frame> {
    let img = image::load_from_memory(bytes).ok()?.to_rgb8();
    let mut bgra = Vec::with_capacity((img.width() * img.height() * 4) as usize);
    for p in img.pixels() {
        bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    Some(Frame { rect: Rect::new(origin.0, origin.1, img.width() as i32, img.height() as i32), bgra })
}

/// Grab a screen rectangle (screen coordinates; see [`crate::platform`] for the unit per system).
pub fn grab(r: Rect) -> Option<Frame> {
    if !r.is_valid() {
        return None;
    }
    super::sys::capture::grab(r)
}

/// Single pixel (RGB) at screen coordinates.
pub fn pixel(x: i32, y: i32) -> Option<[u8; 3]> {
    grab(Rect::new(x, y, 1, 1)).and_then(|f| f.local(0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: i32, h: i32, px: &[[u8; 3]]) -> Frame {
        let mut bgra = Vec::new();
        for p in px {
            bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        Frame { rect: Rect::new(100, 200, w, h), bgra }
    }

    #[test]
    fn pixel_queries() {
        let g = [0, 200, 0];
        let k = [0, 0, 0];
        let f = frame(5, 1, &[k, g, g, g, k]);
        assert_eq!(f.pixel(101, 200), Some(g));
        assert_eq!(f.find_color([0, 205, 0], 10), Some((101, 200)));
        assert_eq!(f.longest_run_on_row(0, g, 5), Some((101, 3)));
        assert_eq!(f.count_color(g, 0), 3);
        assert_eq!(f.median_rgb(), g);
        assert!(f.find_color([255, 0, 0], 10).is_none());
    }

    #[test]
    fn grabs_the_screen() {
        // Works on an interactive desktop; skip silently otherwise.
        if let Some(f) = grab(Rect::new(0, 0, 8, 8)) {
            assert_eq!(f.bgra.len(), 8 * 8 * 4);
            assert!(f.bgra.chunks_exact(4).all(|p| p[3] == 255));
        }
    }
}
