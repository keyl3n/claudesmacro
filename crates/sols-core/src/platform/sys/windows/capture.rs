//! Screen capture with BitBlt from the screen DC (virtual-desktop coordinates).
//!
//! A ~400x3 strip takes well under a millisecond.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

/// Grab a screen rectangle. Creates and frees the GDI objects per call (cheap for small regions).
pub fn grab(r: Rect) -> Option<Frame> {
    unsafe {
        let screen: HDC = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.w,
                biHeight: -r.h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let result = (|| -> Option<Frame> {
            let bmp: HBITMAP = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None::<HANDLE>, 0).ok()?;
            let old = SelectObject(mem, HGDIOBJ(bmp.0));
            let ok = BitBlt(mem, 0, 0, r.w, r.h, Some(screen), r.x, r.y, SRCCOPY).is_ok();
            let _ = GdiFlush();
            let frame = if ok && !bits.is_null() {
                let len = (r.w * r.h * 4) as usize;
                let mut bgra = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                Some(Frame { rect: r, bgra })
            } else {
                None
            };
            SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            frame
        })();
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        result
    }
}
