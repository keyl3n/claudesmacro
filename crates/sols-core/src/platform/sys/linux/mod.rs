//! Linux backend for the Sober client, which opens a Wayland window in a Wayland session and an
//! X11 window in an X11 session. The two have nothing in common, so there is a backend for each:
//! - `x11`: XTest, XInput2, RandR and `GetImage`, all through the X server.
//! - `wayland`: a Wayland client can't see or control other windows, so every part comes from
//!   somewhere else (see that module).
//!
//! `capture`, `input`, `listener` and `window` pick the backend once, by the session.

pub mod capture;
pub mod input;
mod keymap;
pub mod listener;
pub mod wayland;
pub mod window;
mod x11;

pub use super::unix::{elevate, ocr, process, single_instance};

use anyhow::{Context, Result, bail};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Is this a Wayland session? `CLAUDESMACRO_BACKEND=x11` or `=wayland` overrides the answer.
pub fn is_wayland() -> bool {
    static WAYLAND: OnceLock<bool> = OnceLock::new();
    *WAYLAND.get_or_init(|| {
        let var = |name| std::env::var(name).unwrap_or_default().to_lowercase();
        let wayland = wayland_session(&var("CLAUDESMACRO_BACKEND"), &var("WAYLAND_DISPLAY"), &var("XDG_SESSION_TYPE"));
        tracing::info!("{} session", if wayland { "Wayland" } else { "X11" });
        wayland
    })
}

fn wayland_session(forced: &str, wayland_display: &str, session_type: &str) -> bool {
    match forced {
        "x11" => false,
        "wayland" => true,
        _ => !wayland_display.is_empty() || session_type == "wayland",
    }
}

/// Is this window class (`WM_CLASS`, or a Wayland app id) Sober's?
fn is_sober_class(class: &str) -> bool {
    class.to_lowercase().contains("sober")
}

/// Is this window title Sober's? Only the bare name counts: a browser tab or a folder that merely
/// mentions Sober or Roblox has more in its title.
fn is_sober_title(title: &str) -> bool {
    let title = title.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    title.eq_ignore_ascii_case("sober") || title.eq_ignore_ascii_case("roblox")
}

/// Open a URL / deep link with its registered handler (Sober registers `roblox://`). If the
/// desktop has no working handler, the link is handed to Sober directly.
pub fn open_url(url: &str) -> Result<()> {
    let opened = Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if opened.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    if !url.to_lowercase().starts_with("roblox") {
        bail!("xdg-open could not open {url}");
    }
    // `flatpak run` stays alive as long as Sober does: a thread waits for it, so the finished
    // process doesn't linger as a zombie.
    let mut child = Command::new("flatpak")
        .args(["run", crate::roblox::SOBER_APP_ID, url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("neither xdg-open nor flatpak could open the link")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session() {
        assert!(wayland_session("", "wayland-0", "wayland"));
        assert!(wayland_session("", "", "wayland"));
        assert!(!wayland_session("", "", "x11"));
        assert!(!wayland_session("", "", ""));
        assert!(!wayland_session("x11", "wayland-0", "wayland"));
        assert!(wayland_session("wayland", "", "x11"));
    }

    #[test]
    fn sober_window() {
        assert!(is_sober_class("sober\0Sober\0"));
        assert!(is_sober_class("org.vinegarhq.Sober"));
        assert!(!is_sober_class("firefox\0Firefox\0"));
        assert!(!is_sober_class("ClaudesMacro"));
        assert!(is_sober_title("Sober"));
        assert!(is_sober_title("Roblox\0"));
        assert!(!is_sober_title("Sober - Mozilla Firefox"));
        assert!(!is_sober_title("ClaudesMacro"));
    }
}
