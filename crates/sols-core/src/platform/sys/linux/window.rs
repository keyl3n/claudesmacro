//! Sober window discovery and focus.

use super::{is_wayland, wayland, x11};
use crate::config::calibration::Rect;

/// The Sober top-level window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RobloxWindow {
    window: Window,
    /// Process id of the newest Sober process (0 when it could not be read). The window itself is
    /// no help: Sober runs in a Flatpak sandbox, so the id it reports is the one inside the sandbox.
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    X11(x11::window::SoberWindow),
    Wayland(wayland::window::SoberWindow),
}

/// The Sober window: the largest one that is Sober's, preferring one that is on screen.
pub fn find_roblox_window() -> Option<RobloxWindow> {
    let window =
        if is_wayland() { Window::Wayland(wayland::window::find()?) } else { Window::X11(x11::window::find()?) };
    let pid = crate::roblox::process::newest_roblox().map(|h| h.pid).unwrap_or(0);
    Some(RobloxWindow { window, pid })
}

/// Call the backend's method of the same name.
macro_rules! forward {
    ($self:ident.$method:ident()) => {
        match $self.window {
            Window::X11(w) => w.$method(),
            Window::Wayland(w) => w.$method(),
        }
    };
}

impl RobloxWindow {
    pub fn is_valid(&self) -> bool {
        forward!(self.is_valid())
    }

    /// The window's content area in screen coordinates, without its title bar and borders.
    pub fn client_rect(&self) -> Option<Rect> {
        forward!(self.client_rect())
    }

    /// The monitor that holds the middle of the window.
    pub fn monitor_rect(&self) -> Option<Rect> {
        forward!(self.monitor_rect())
    }

    pub fn is_foreground(&self) -> bool {
        forward!(self.is_foreground())
    }

    pub fn is_minimized(&self) -> bool {
        forward!(self.is_minimized())
    }

    /// Maximized or fullscreen: either way the window fills its monitor.
    pub fn is_maximized(&self) -> bool {
        forward!(self.is_maximized())
    }

    pub fn maximize(&self) {
        forward!(self.maximize())
    }

    /// Un-minimize.
    pub fn restore(&self) {
        forward!(self.restore())
    }

    /// Bring the window to the foreground.
    pub fn focus(&self) -> bool {
        forward!(self.focus())
    }
}
