//! Finding, placing and focusing the Sober window.
//!
//! Wayland itself has no way to ask about another program's window, so every compositor is asked in
//! its own way. Each module finds the windows that could be Sober's; [`super::window`] picks one.

mod generic;
pub mod gnome;
mod hyprland;
mod kwin;
mod sway;

use std::sync::OnceLock;

use super::geometry::Area;

/// The name of the GNOME backend, the only one that needs something installed.
pub const GNOME: &str = "GNOME Shell";

/// A window that may be Sober's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub id: u128,
    /// The app id, or the window class of an X11 window.
    pub class: String,
    pub title: String,
    /// The content without title bar and borders. `None` when the compositor doesn't tell.
    pub area: Option<Area>,
    pub fullscreen: bool,
    pub maximized: bool,
    /// Not on screen: minimized, or on a workspace that isn't shown.
    pub minimized: bool,
    pub active: bool,
}

pub trait Compositor: Send + Sync {
    fn name(&self) -> &'static str;

    fn windows(&self) -> Result<Vec<Win>, String>;

    /// Bring a window to the front and give it the keyboard, also when it's minimized.
    fn activate(&self, id: u128) -> Result<(), String>;

    fn maximize(&self, id: u128) -> Result<(), String>;

    /// The pointer's place in the layout, if the compositor tells.
    fn pointer(&self) -> Option<(f64, f64)> {
        None
    }

    /// Turn off what the user's mouse settings would do to the macro's own devices, whose names start
    /// with `prefix`: acceleration, inverted scrolling, swapped buttons.
    fn prepare_mouse(&self, _prefix: &str) {}
}

/// The running compositor. `None` when the macro has no way to work with it.
pub fn compositor() -> Option<&'static dyn Compositor> {
    static COMPOSITOR: OnceLock<Option<Box<dyn Compositor>>> = OnceLock::new();
    COMPOSITOR
        .get_or_init(|| {
            let found = detect();
            match &found {
                Some(c) => tracing::info!("compositor: {}", c.name()),
                None => tracing::warn!("unknown compositor ({})", desktop()),
            }
            found
        })
        .as_deref()
}

/// What the desktop calls itself, e.g. "KDE" or "ubuntu:GNOME".
pub fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
}

fn detect() -> Option<Box<dyn Compositor>> {
    if let Some(c) = hyprland::Hyprland::from_env() {
        return Some(Box::new(c));
    }
    if let Some(c) = sway::Sway::from_env() {
        return Some(Box::new(c));
    }
    if super::has_bus_name("org.kde.KWin") {
        return Some(Box::new(kwin::KWin::default()));
    }
    if super::has_bus_name("org.gnome.Shell") {
        return Some(Box::new(gnome::Gnome));
    }
    super::display::display().is_some_and(|d| d.lists_toplevels()).then(|| Box::new(generic::Generic) as _)
}
