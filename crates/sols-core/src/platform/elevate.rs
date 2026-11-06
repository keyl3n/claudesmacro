//! Run this executable elevated (UAC) with arguments and wait for it — used for hosts-file edits.

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

/// Re-launch the current exe as administrator with `args`; returns its exit code.
/// A cancelled UAC prompt returns an error.
pub fn run_self_elevated(args: &str) -> Result<u32> {
    let exe = std::env::current_exe().context("locating the executable")?;
    let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let exe_h = HSTRING::from(exe.to_string_lossy().as_ref());
    let args_h = HSTRING::from(args);
    let dir_h = HSTRING::from(dir.to_string_lossy().as_ref());
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_h.as_ptr()),
        lpParameters: PCWSTR(args_h.as_ptr()),
        lpDirectory: PCWSTR(dir_h.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut sei).context("administrator permission was not granted")?;
        if sei.hProcess.is_invalid() {
            bail!("the elevated helper did not start");
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut code = 0u32;
        let res = GetExitCodeProcess(sei.hProcess, &mut code);
        let _ = CloseHandle(sei.hProcess);
        res.context("reading the helper's exit code")?;
        Ok(code)
    }
}
