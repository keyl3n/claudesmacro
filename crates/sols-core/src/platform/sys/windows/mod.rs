//! Win32/WinRT backend.

pub mod capture;
pub mod dpi;
pub mod elevate;
pub mod input;
pub mod listener;
pub mod ocr;
pub mod process;
pub mod protocol;
pub mod single_instance;
pub mod window;

use anyhow::{Result, bail};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Open a URL / deep link with its registered handler. The error leaves the link out: it can be the
/// private server's, and errors end up in the log.
pub fn open_url(url: &str) -> Result<()> {
    let target = HSTRING::from(url);
    let r = unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // ShellExecuteW returns a value > 32 on success.
    if r.0 as isize <= 32 {
        bail!("ShellExecuteW failed ({})", r.0 as isize);
    }
    Ok(())
}
