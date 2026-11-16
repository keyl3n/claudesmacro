//! Roblox window discovery and focus (Quartz window list).
//!
//! The window is found by the process that owns it (`RobloxPlayer`). The window list gives a
//! window's outer bounds only, so the content area is taken to be everything under a standard
//! title bar; the calibration (which is relative to that area) absorbs any difference.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::{CGDisplay, CGRect};
use core_graphics::window::{
    CGWindowID, CGWindowListOption, copy_window_info, kCGNullWindowID, kCGWindowBounds, kCGWindowIsOnscreen,
    kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionAll, kCGWindowListOptionIncludingWindow,
    kCGWindowListOptionOnScreenOnly, kCGWindowNumber, kCGWindowOwnerPID,
};

use crate::config::calibration::Rect;
use crate::roblox::process::{ProcessHandle, roblox_pids};

/// Height of a standard window title bar in points (macOS 11 and later).
const TITLE_BAR: i32 = 28;

/// The Roblox top-level window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RobloxWindow {
    id: CGWindowID,
    pub pid: u32,
}

struct Info {
    id: CGWindowID,
    pid: u32,
    /// 0 for ordinary windows; menus, the Dock and overlays are on other layers.
    layer: i64,
    bounds: Rect,
    onscreen: bool,
}

fn to_rect(r: CGRect) -> Rect {
    Rect::new(
        r.origin.x.round() as i32,
        r.origin.y.round() as i32,
        r.size.width.round() as i32,
        r.size.height.round() as i32,
    )
}

/// The window list, front to back.
fn windows(option: CGWindowListOption, relative_to: CGWindowID) -> Vec<Info> {
    let Some(array) = copy_window_info(option, relative_to) else { return Vec::new() };
    let mut out = Vec::new();
    for item in array.iter() {
        // Each entry is a dictionary owned by the array.
        let dict: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_get_rule(*item as CFDictionaryRef) };
        let number = |key: CFStringRef| -> Option<i64> { dict.find(key)?.downcast::<CFNumber>()?.to_i64() };
        let info = (|| unsafe {
            let bounds = dict.find(kCGWindowBounds)?.downcast::<CFDictionary>()?;
            Some(Info {
                id: number(kCGWindowNumber)? as CGWindowID,
                pid: number(kCGWindowOwnerPID)? as u32,
                layer: number(kCGWindowLayer)?,
                bounds: to_rect(CGRect::from_dict_representation(&bounds)?),
                onscreen: dict
                    .find(kCGWindowIsOnscreen)
                    .and_then(|v| v.downcast::<CFBoolean>())
                    .is_some_and(bool::from),
            })
        })();
        out.extend(info);
    }
    out
}

fn displays() -> Vec<Rect> {
    CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .map(|id| to_rect(CGDisplay::new(id).bounds()))
        .collect()
}

/// The content area of a window with these outer bounds. A window that covers a whole display is
/// fullscreen and has no title bar.
pub(super) fn content_rect(bounds: Rect, displays: &[Rect]) -> Rect {
    if displays.contains(&bounds) || bounds.h <= TITLE_BAR {
        return bounds;
    }
    Rect::new(bounds.x, bounds.y + TITLE_BAR, bounds.w, bounds.h - TITLE_BAR)
}

/// The main Roblox window: an ordinary window of the Roblox process, preferring one that is on
/// screen, then the largest.
pub fn find_roblox_window() -> Option<RobloxWindow> {
    let pids = roblox_pids();
    if pids.is_empty() {
        return None;
    }
    windows(kCGWindowListOptionAll | kCGWindowListExcludeDesktopElements, kCGNullWindowID)
        .into_iter()
        .filter(|w| w.layer == 0 && pids.contains(&w.pid) && w.bounds.w >= 200 && w.bounds.h >= 200)
        .max_by_key(|w| (w.onscreen, w.bounds.w as i64 * w.bounds.h as i64))
        .map(|w| RobloxWindow { id: w.id, pid: w.pid })
}

impl RobloxWindow {
    fn info(&self) -> Option<Info> {
        windows(kCGWindowListOptionIncludingWindow, self.id).into_iter().find(|w| w.id == self.id)
    }

    pub fn is_valid(&self) -> bool {
        self.info().is_some()
    }

    pub fn client_rect(&self) -> Option<Rect> {
        let rect = content_rect(self.info()?.bounds, &displays());
        rect.is_valid().then_some(rect)
    }

    /// The display that holds the middle of the window.
    pub fn monitor_rect(&self) -> Option<Rect> {
        let (cx, cy) = self.info()?.bounds.center();
        let all = displays();
        all.iter().find(|d| d.contains(cx, cy)).or(all.first()).copied()
    }

    /// Does the frontmost ordinary window belong to Roblox?
    pub fn is_foreground(&self) -> bool {
        windows(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)
            .into_iter()
            .find(|w| w.layer == 0)
            .is_some_and(|w| w.pid == self.pid)
    }

    /// Not on screen: minimized, hidden, or on another Space.
    pub fn is_minimized(&self) -> bool {
        self.info().is_some_and(|w| !w.onscreen)
    }

    /// macOS has no "maximized" state to read or set from outside the app (the green button
    /// zooms or goes fullscreen). The window is reported as maximized so nothing tries.
    pub fn is_maximized(&self) -> bool {
        true
    }

    pub fn maximize(&self) {}

    /// Opening an app that is already running brings it to the front and puts a minimized window
    /// back on screen.
    fn activate(&self) {
        let bundle = ProcessHandle::open(self.pid)
            .and_then(|p| p.exe_path())
            .and_then(|exe| exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from));
        let mut open = Command::new("/usr/bin/open");
        match bundle {
            Some(path) => open.arg(path),
            None => open.args(["-a", "Roblox"]),
        };
        let _ = open.stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    pub fn restore(&self) {
        self.activate();
    }

    /// Bring the window to the foreground.
    pub fn focus(&self) -> bool {
        if self.is_foreground() && !self.is_minimized() {
            return true;
        }
        self.activate();
        for _ in 0..15 {
            std::thread::sleep(Duration::from_millis(100));
            if self.is_foreground() {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_area() {
        let displays = [Rect::new(0, 0, 1440, 900), Rect::new(1440, 0, 1920, 1080)];
        // A normal window loses its title bar.
        assert_eq!(content_rect(Rect::new(100, 50, 800, 628), &displays), Rect::new(100, 78, 800, 600));
        // A fullscreen window (it covers a display exactly) has none.
        assert_eq!(content_rect(displays[1], &displays), displays[1]);
    }

    /// The window list can be read without any permission.
    #[test]
    fn lists_windows() {
        let all = windows(kCGWindowListOptionAll, kCGNullWindowID);
        for w in &all {
            assert!(w.bounds.w >= 0 && w.bounds.h >= 0);
        }
        let _ = find_roblox_window();
    }
}
