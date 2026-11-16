//! Roblox window discovery and focus.
//!
//! The window is found by process id (`RobloxPlayerBeta.exe`) and class `WINDOWSCLIENT` — never by
//! title (the user's Fishstrap renames it to "Roadblocks").

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindow,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SW_MAXIMIZE, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

use crate::config::calibration::Rect;
use crate::roblox::process::roblox_pids;

/// A Roblox top-level window. The HWND is stored as an integer so the struct is `Send`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RobloxWindow {
    hwnd: isize,
    pub pid: u32,
}

impl RobloxWindow {
    pub fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut core::ffi::c_void)
    }

    pub fn is_valid(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd())).as_bool() }
    }

    pub fn client_rect(&self) -> Option<Rect> {
        client_rect(self.hwnd())
    }

    pub fn monitor_rect(&self) -> Option<Rect> {
        monitor_rect(self.hwnd())
    }

    pub fn is_foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd() }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd()).as_bool() }
    }

    pub fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd()).as_bool() }
    }

    pub fn maximize(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_MAXIMIZE);
        }
    }

    pub fn restore(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_RESTORE);
        }
    }

    /// Bring the window to the foreground (restore → SetForegroundWindow → Alt tap → AttachThreadInput).
    pub fn focus(&self) -> bool {
        let hwnd = self.hwnd();
        unsafe {
            if GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool() {
                return true;
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                std::thread::sleep(Duration::from_millis(200));
            }
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return true;
            }
            // Tapping Alt releases the foreground lock.
            crate::platform::input::tap(crate::platform::keys::VK_LMENU, Duration::from_millis(5));
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return true;
            }
            let fg = GetForegroundWindow();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let my_tid = GetCurrentThreadId();
            let attached = fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(fg_tid, my_tid, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(fg_tid, my_tid, false);
            }
            std::thread::sleep(Duration::from_millis(60));
            GetForegroundWindow() == hwnd
        }
    }
}

struct EnumCtx {
    pids: Vec<u32>,
    found: Vec<(isize, u32, bool, i64)>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if !ctx.pids.contains(&pid) || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        if GetWindow(hwnd, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut cls).max(0) as usize;
        let class = String::from_utf16_lossy(&cls[..n]);
        let lower = class.to_lowercase();
        if lower.contains("ime") || lower.contains("nvidia") {
            return BOOL(1);
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let area = ((r.right - r.left) as i64) * ((r.bottom - r.top) as i64);
        ctx.found.push((hwnd.0 as isize, pid, class.eq_ignore_ascii_case("WINDOWSCLIENT"), area));
        BOOL(1)
    }
}

/// The main Roblox window: visible, unowned, preferring class `WINDOWSCLIENT`, then the largest.
pub fn find_roblox_window() -> Option<RobloxWindow> {
    let pids = roblox_pids();
    if pids.is_empty() {
        return None;
    }
    let mut ctx = EnumCtx { pids, found: Vec::new() };
    unsafe {
        // EnumWindows reports an error when the callback stops early; we never stop early.
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    ctx.found
        .into_iter()
        .max_by_key(|(_, _, is_client, area)| (*is_client, *area))
        .map(|(hwnd, pid, _, _)| RobloxWindow { hwnd, pid })
}

pub fn client_rect(hwnd: HWND) -> Option<Rect> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let mut origin = POINT { x: 0, y: 0 };
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
        let rect = Rect::new(origin.x, origin.y, r.right - r.left, r.bottom - r.top);
        rect.is_valid().then_some(rect)
    }
}

pub fn monitor_rect(hwnd: HWND) -> Option<Rect> {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        let r = mi.rcMonitor;
        Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}
