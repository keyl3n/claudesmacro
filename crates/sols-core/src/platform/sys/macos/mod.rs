//! Quartz backend for the macOS Roblox client.
//!
//! macOS asks the user before an app may do any of this (System Settings > Privacy & Security):
//! Screen Recording to read the screen, Accessibility to click and type, Input Monitoring to see
//! the hotkeys. [`permission_problems`] says which are missing.

pub mod capture;
pub mod input;
pub mod listener;
pub mod window;

pub use super::unix::{elevate, ocr, process, single_instance};

use anyhow::{Context, Result, bail};
use std::process::{Command, Stdio};

/// Open a URL / deep link with its registered handler (Roblox registers `roblox://`). The error leaves the link out: it
/// can be the private server's, and errors end up in the log.
pub fn open_url(url: &str) -> Result<()> {
    let status = Command::new("/usr/bin/open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running open")?;
    if !status.success() {
        bail!("open failed ({status})");
    }
    Ok(())
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // All macOS 10.15+. "Preflight" only checks; "Request" also shows the system's prompt (once)
    // and adds the app to the list in System Settings.
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
}

/// Ask for the permissions the macro needs and describe the ones it doesn't have. A permission
/// granted while the app is open only takes effect after a restart.
pub fn permission_problems() -> Vec<String> {
    let mut out = Vec::new();
    let mut check = |granted: bool, request: unsafe extern "C" fn() -> bool, pane: &str, what: &str| {
        if !granted {
            unsafe {
                request();
            }
            out.push(format!(
                "macOS permission missing: allow ClaudesMacro under System Settings > Privacy & Security > {pane} \
                 ({what}), then restart it."
            ));
        }
    };
    unsafe {
        check(
            CGPreflightScreenCaptureAccess(),
            CGRequestScreenCaptureAccess,
            "Screen Recording",
            "reading the game's screen",
        );
        check(CGPreflightPostEventAccess(), CGRequestPostEventAccess, "Accessibility", "clicking and pressing keys");
        check(
            CGPreflightListenEventAccess(),
            CGRequestListenEventAccess,
            "Input Monitoring",
            "hotkeys and path recording",
        );
    }
    out
}
