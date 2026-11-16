//! Sober window discovery and focus (X11, EWMH).
//!
//! The window is found by its class (`WM_CLASS` contains "sober") or, failing that, by a title
//! of exactly "Sober" or "Roblox". The window's process id is no help: Sober runs in a Flatpak
//! sandbox, so the id it reports is the one inside the sandbox.

use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, InputFocus, MapState, Window,
};

use super::x::{X, x};
use crate::config::calibration::Rect;

/// The Sober top-level window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RobloxWindow {
    id: Window,
    /// Process id of the newest Sober process (0 when it could not be read).
    pub pid: u32,
}

fn property(x: &X, win: Window, prop: Atom, kind: impl Into<Atom>) -> Option<Vec<u8>> {
    let r = x.conn.get_property(false, win, prop, kind, 0, 4096).ok()?.reply().ok()?;
    (r.value_len > 0).then_some(r.value)
}

fn atoms_of(x: &X, win: Window, prop: Atom) -> Vec<Atom> {
    x.conn
        .get_property(false, win, prop, AtomEnum::ANY, 0, 4096)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect()))
        .unwrap_or_default()
}

/// Is this window class Sober's? `WM_CLASS` is "instance\0class\0".
pub(super) fn is_sober_class(wm_class: &[u8]) -> bool {
    String::from_utf8_lossy(wm_class).to_lowercase().contains("sober")
}

/// Is this window title Sober's? Only the bare name counts: a browser tab or a folder that merely
/// mentions Sober or Roblox has more in its title.
pub(super) fn is_sober_title(title: &[u8]) -> bool {
    let title = String::from_utf8_lossy(title);
    let title = title.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    title.eq_ignore_ascii_case("sober") || title.eq_ignore_ascii_case("roblox")
}

fn is_sober(x: &X, win: Window) -> bool {
    if property(x, win, AtomEnum::WM_CLASS.into(), AtomEnum::STRING).is_some_and(|c| is_sober_class(&c)) {
        return true;
    }
    property(x, win, x.atoms._NET_WM_NAME, x.atoms.UTF8_STRING)
        .or_else(|| property(x, win, AtomEnum::WM_NAME.into(), AtomEnum::STRING))
        .is_some_and(|t| is_sober_title(&t))
}

/// Top-level windows: the window manager's client list, or (without an EWMH window manager) the
/// root's children and theirs, which covers reparenting window managers.
fn top_level_windows(x: &X) -> Vec<Window> {
    let listed = atoms_of(x, x.root, x.atoms._NET_CLIENT_LIST);
    if !listed.is_empty() {
        return listed;
    }
    let children = |w: Window| -> Vec<Window> {
        x.conn.query_tree(w).ok().and_then(|c| c.reply().ok()).map(|r| r.children).unwrap_or_default()
    };
    let mut out = Vec::new();
    for child in children(x.root) {
        out.extend(children(child));
        out.push(child);
    }
    out
}

/// The Sober window: the largest one with Sober's class, preferring one that is on screen.
pub fn find_roblox_window() -> Option<RobloxWindow> {
    let x = x()?;
    let mut best: Option<((bool, i64), Window)> = None;
    for win in top_level_windows(x) {
        if !is_sober(x, win) {
            continue;
        }
        let Some(geom) = x.conn.get_geometry(win).ok().and_then(|c| c.reply().ok()) else { continue };
        let viewable = x
            .conn
            .get_window_attributes(win)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|a| a.map_state == MapState::VIEWABLE);
        let key = (viewable, geom.width as i64 * geom.height as i64);
        if best.as_ref().is_none_or(|b| key > b.0) {
            best = Some((key, win));
        }
    }
    let pid = crate::roblox::process::newest_roblox().map(|h| h.pid).unwrap_or(0);
    best.map(|(_, id)| RobloxWindow { id, pid })
}

impl RobloxWindow {
    pub fn is_valid(&self) -> bool {
        x().is_some_and(|x| x.conn.get_window_attributes(self.id).ok().and_then(|c| c.reply().ok()).is_some())
    }

    /// The window's content area in root coordinates. The window manager's title bar and borders
    /// belong to its frame window, not to this one.
    pub fn client_rect(&self) -> Option<Rect> {
        let x = x()?;
        let geom = x.conn.get_geometry(self.id).ok()?.reply().ok()?;
        let origin = x.conn.translate_coordinates(self.id, x.root, 0, 0).ok()?.reply().ok()?;
        let rect = Rect::new(origin.dst_x as i32, origin.dst_y as i32, geom.width as i32, geom.height as i32);
        rect.is_valid().then_some(rect)
    }

    /// The monitor that holds the middle of the window (the whole screen without RandR).
    pub fn monitor_rect(&self) -> Option<Rect> {
        let x = x()?;
        let client = self.client_rect()?;
        let (cx, cy) = client.center();
        let monitors = x.conn.randr_get_monitors(x.root, true).ok().and_then(|c| c.reply().ok());
        let rects: Vec<Rect> = monitors
            .map(|m| {
                m.monitors.iter().map(|m| Rect::new(m.x as i32, m.y as i32, m.width as i32, m.height as i32)).collect()
            })
            .unwrap_or_default();
        if let Some(r) = rects.iter().find(|r| r.contains(cx, cy)) {
            return Some(*r);
        }
        if let Some(r) = rects.first() {
            return Some(*r);
        }
        let (w, h) = x.root_size()?;
        Some(Rect::new(0, 0, w, h))
    }

    fn states(&self, x: &X) -> Vec<Atom> {
        atoms_of(x, self.id, x.atoms._NET_WM_STATE)
    }

    pub fn is_foreground(&self) -> bool {
        let Some(x) = x() else { return false };
        match atoms_of(x, x.root, x.atoms._NET_ACTIVE_WINDOW).first() {
            Some(active) => *active == self.id,
            // No EWMH window manager: fall back to the keyboard focus.
            None => x.conn.get_input_focus().ok().and_then(|c| c.reply().ok()).is_some_and(|f| f.focus == self.id),
        }
    }

    pub fn is_minimized(&self) -> bool {
        x().is_some_and(|x| self.states(x).contains(&x.atoms._NET_WM_STATE_HIDDEN))
    }

    /// Maximized or fullscreen: either way the window fills its monitor.
    pub fn is_maximized(&self) -> bool {
        let Some(x) = x() else { return false };
        let s = self.states(x);
        s.contains(&x.atoms._NET_WM_STATE_FULLSCREEN)
            || (s.contains(&x.atoms._NET_WM_STATE_MAXIMIZED_VERT) && s.contains(&x.atoms._NET_WM_STATE_MAXIMIZED_HORZ))
    }

    /// Ask the window manager for something, the EWMH way: a client message to the root window.
    fn ask_wm(&self, x: &X, message: Atom, data: [u32; 5]) {
        let event = ClientMessageEvent::new(32, self.id, message, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let _ = x.conn.send_event(false, x.root, mask, event);
        let _ = x.conn.flush();
    }

    pub fn maximize(&self) {
        let Some(x) = x() else { return };
        // 1 = add the two states; source 2 = a pager/tool, which window managers obey.
        let (v, h) = (x.atoms._NET_WM_STATE_MAXIMIZED_VERT, x.atoms._NET_WM_STATE_MAXIMIZED_HORZ);
        self.ask_wm(x, x.atoms._NET_WM_STATE, [1, v, h, 2, 0]);
    }

    /// Un-minimize: activating a hidden window makes the window manager show it again.
    pub fn restore(&self) {
        let Some(x) = x() else { return };
        let _ = x.conn.map_window(self.id);
        self.ask_wm(x, x.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
    }

    /// Bring the window to the foreground.
    pub fn focus(&self) -> bool {
        let Some(x) = x() else { return false };
        if self.is_foreground() && !self.is_minimized() {
            return true;
        }
        // Source 2 (pager/tool) is exempt from focus-stealing prevention.
        self.ask_wm(x, x.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(30));
            if self.is_foreground() {
                return true;
            }
        }
        // No window manager answered: take the keyboard focus directly.
        let _ = x.conn.set_input_focus(InputFocus::POINTER_ROOT, self.id, x11rb::CURRENT_TIME);
        let _ = x.conn.flush();
        std::thread::sleep(Duration::from_millis(60));
        self.is_foreground()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sober_class() {
        assert!(super::is_sober_class(b"sober\0Sober\0"));
        assert!(super::is_sober_class(b"org.vinegarhq.Sober\0org.vinegarhq.Sober\0"));
        assert!(!super::is_sober_class(b"firefox\0Firefox\0"));
        assert!(!super::is_sober_class(b"ClaudesMacro\0ClaudesMacro\0"));
        assert!(super::is_sober_title(b"Sober"));
        assert!(super::is_sober_title(b"Roblox\0"));
        assert!(!super::is_sober_title(b"Sober - Mozilla Firefox"));
        assert!(!super::is_sober_title(b"ClaudesMacro"));
    }
}
