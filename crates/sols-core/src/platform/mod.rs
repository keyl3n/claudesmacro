//! Operating-system glue: window lookup and focus, input injection, screen capture, OCR, hotkeys.
//!
//! The modules here are the same on every system; the code that talks to the OS is in `sys`:
//! - Windows: Win32/WinRT. Coordinates are physical virtual-desktop pixels (the process is
//!   per-monitor-v2 DPI aware; see [`dpi::set_per_monitor_v2`]).
//! - Linux: the Sober client is an X11 window in an X11 session and a Wayland window in a Wayland
//!   session, so there are two backends (see `sys/linux`). Coordinates are X11 root-window pixels,
//!   or on Wayland the pixels of the monitor that is shared with the macro.
//! - macOS: Quartz (CGEvent, CGWindowList). Coordinates are global display points; captures are
//!   taken at one pixel per point so they line up with them on Retina displays.

#[cfg(windows)]
#[path = "sys/windows/mod.rs"]
pub(crate) mod sys;

#[cfg(target_os = "linux")]
#[path = "sys/linux/mod.rs"]
pub(crate) mod sys;

#[cfg(target_os = "macos")]
#[path = "sys/macos/mod.rs"]
pub(crate) mod sys;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
compile_error!("ClaudesMacro supports Windows, Linux and macOS.");

/// Code shared by the Linux and macOS backends.
#[cfg(unix)]
#[path = "sys/unix/mod.rs"]
pub(crate) mod unix;

pub mod capture;
pub mod fuzzy;
pub mod keys;
pub mod listener;
pub mod ocr;
pub mod setup;
pub mod timing;

#[cfg(windows)]
pub use sys::input;
#[cfg(not(windows))]
pub mod input;

#[cfg(windows)]
pub use sys::dpi;
#[cfg(not(windows))]
pub mod dpi {
    //! Only Windows needs to opt in to physical pixels.
    pub fn set_per_monitor_v2() {}
}

pub use sys::{elevate, single_instance, window};

/// Open a folder in the system's file manager.
pub fn open_folder(dir: &std::path::Path) {
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    let _ = std::process::Command::new(program).arg(dir).spawn();
}

/// Open a web page in the browser.
pub fn open_web_page(url: &str) {
    let url = url.to_string();
    // On Linux this waits for `xdg-open`.
    std::thread::spawn(move || {
        if let Err(e) = sys::open_url(&url) {
            tracing::warn!("{url} couldn't be opened: {e:#}");
        }
    });
}
