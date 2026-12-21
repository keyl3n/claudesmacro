//! From the compositor's layout to screen coordinates and back.
//!
//! A compositor places windows and monitors in a layout of its own units, which are larger than
//! pixels on a scaled monitor. The macro's screen coordinates are the pixels of the shared monitor,
//! counted from its top left corner: they line up with the captured picture at any scale.

use crate::config::calibration::Rect;

/// A rectangle in the compositor's layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Area {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Area {
        Area { x, y, w, h }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// The smallest area that covers all of `areas`: where a pointer can be.
    pub fn covering(areas: impl IntoIterator<Item = Area>) -> Option<Area> {
        areas.into_iter().reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
        })
    }
}

/// The monitor shared with the macro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// Size of its picture in pixels.
    pub px: (i32, i32),
    /// Where it is in the layout.
    pub area: Area,
}

impl Screen {
    pub fn rect(self) -> Rect {
        Rect::new(0, 0, self.px.0, self.px.1)
    }

    fn scale(self) -> (f64, f64) {
        (self.px.0 as f64 / self.area.w, self.px.1 as f64 / self.area.h)
    }

    /// A window's place in pixels. The edges are rounded, not the size, so neighbors still touch.
    pub fn to_px(self, a: Area) -> Rect {
        let (sx, sy) = self.scale();
        let edge = |v: f64, start: f64, scale: f64| ((v - start) * scale).round() as i32;
        let (x0, y0) = (edge(a.x, self.area.x, sx), edge(a.y, self.area.y, sy));
        let (x1, y1) = (edge(a.x + a.w, self.area.x, sx), edge(a.y + a.h, self.area.y, sy));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// The pixel that holds a point of the layout.
    pub fn point_to_px(self, x: f64, y: f64) -> (i32, i32) {
        let (sx, sy) = self.scale();
        // The small extra keeps a position that was rounded down on its way here in its pixel.
        let px = |v: f64| (v + 1e-3).floor() as i32;
        (px((x - self.area.x) * sx), px((y - self.area.y) * sy))
    }

    /// The middle of a pixel in the layout.
    pub fn to_layout(self, x: i32, y: i32) -> (f64, f64) {
        let (sx, sy) = self.scale();
        (self.area.x + (x as f64 + 0.5) / sx, self.area.y + (y as f64 + 0.5) / sy)
    }
}

/// Highest value of the virtual pointer's axes.
pub const AXIS_MAX: i32 = 65535;

/// The axis value that puts the pointer at `v`, when the whole axis covers `len` from `start`.
pub fn axis(v: f64, start: f64, len: f64) -> i32 {
    // libinput computes `value * len / (max - min + 1)`.
    ((v - start) / len * (AXIS_MAX as f64 + 1.0)).round().clamp(0.0, AXIS_MAX as f64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_monitors() {
        let layout = Area::covering([Area::new(0.0, 0.0, 1920.0, 1080.0), Area::new(1920.0, -200.0, 2560.0, 1440.0)]);
        assert_eq!(layout, Some(Area::new(0.0, -200.0, 4480.0, 1440.0)));
        assert_eq!(Area::covering([]), None);
    }

    #[test]
    fn unscaled_monitor_beside_another() {
        let s = Screen { px: (1920, 1080), area: Area::new(2560.0, 0.0, 1920.0, 1080.0) };
        assert_eq!(s.to_px(Area::new(2560.0, 30.0, 1920.0, 1050.0)), Rect::new(0, 30, 1920, 1050));
        // A window on the other monitor is outside the picture.
        assert!(s.to_px(Area::new(0.0, 0.0, 2560.0, 1440.0)).x < 0);
        assert_eq!(s.to_layout(10, 20), (2570.5, 20.5));
    }

    #[test]
    fn scaled_monitor() {
        // 1920x1080 at 125%.
        let s = Screen { px: (1920, 1080), area: Area::new(0.0, 0.0, 1536.0, 864.0) };
        assert_eq!(s.to_px(Area::new(0.0, 0.0, 1536.0, 864.0)), s.rect());
        assert_eq!(s.to_px(Area::new(0.0, 28.0, 1536.0, 836.0)), Rect::new(0, 35, 1920, 1045));
    }

    /// Every pixel survives the way through the layout, the axis value and libinput's rounding.
    #[test]
    fn pixels_round_trip() {
        let layout = Area::new(-1280.0, 0.0, 1280.0 + 1536.0 + 3840.0, 2160.0);
        for area in [Area::new(0.0, 0.0, 1536.0, 864.0), Area::new(-1280.0, 0.0, 1280.0, 720.0)] {
            let s = Screen { px: (1920, 1080), area };
            for x in 0..1920 {
                let (lx, _) = s.to_layout(x, 0);
                let back = axis(lx, layout.x, layout.w) as f64 * layout.w / 65536.0 + layout.x;
                assert_eq!(s.point_to_px(back, 0.0).0, x, "{area:?}");
            }
        }
        assert_eq!(axis(-5.0, 0.0, 100.0), 0);
        assert_eq!(axis(100.0, 0.0, 100.0), AXIS_MAX);
    }
}
