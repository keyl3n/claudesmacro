//! The Roblox client's processes: finding, inspecting and closing them.
//!
//! Listing processes and reading their details is done by the OS backend (ToolHelp32 on Windows,
//! `/proc` on Linux, libproc on macOS), without polling every process' details like sysinfo does.

use std::time::UNIX_EPOCH;

pub use crate::platform::sys::process::{ProcInfo, ProcessHandle, list_processes};

use super::ROBLOX_EXE;

pub fn find_pids(exe_name: &str) -> Vec<u32> {
    list_processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case(exe_name)).map(|p| p.pid).collect()
}

/// Is this process name the Roblox client's?
#[cfg(not(target_os = "linux"))]
fn is_roblox(name: &str) -> bool {
    name.eq_ignore_ascii_case(ROBLOX_EXE)
}

/// Is this process name Sober's? Any name that starts with "sober" counts, in case the launcher
/// starts the client under a longer name. Missing the client would be worse than catching one of
/// its helpers: the macro would think Roblox had closed.
#[cfg(target_os = "linux")]
fn is_roblox(name: &str) -> bool {
    name.to_lowercase().starts_with(ROBLOX_EXE)
}

pub fn roblox_pids() -> Vec<u32> {
    list_processes().into_iter().filter(|p| is_roblox(&p.name)).map(|p| p.pid).collect()
}

pub fn roblox_running() -> bool {
    !roblox_pids().is_empty()
}

/// Close every Roblox client (a launcher such as Fishstrap is left running). Returns how many
/// processes were killed.
pub fn kill_roblox() -> usize {
    let mut n = 0;
    for pid in roblox_pids() {
        if let Some(h) = ProcessHandle::open(pid)
            && h.terminate()
        {
            n += 1;
        }
    }
    // Sober runs in a Flatpak sandbox; this also ends the sandbox's helper processes, and a sandbox
    // left without Sober in it.
    #[cfg(target_os = "linux")]
    if n > 0 || !roblox_closed() {
        let _ = std::process::Command::new("flatpak")
            .args(["kill", super::SOBER_APP_ID])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    n
}

/// Has every Roblox client exited? On Linux that includes Sober's Flatpak sandbox: Sober started
/// while the old one is still shutting down quits with "An instance of Sober is already running".
pub fn roblox_closed() -> bool {
    if roblox_running() {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        let ps = std::process::Command::new("flatpak")
            .args(["ps", "--columns=application"])
            .stderr(std::process::Stdio::null())
            .output();
        if let Ok(out) = ps {
            return !String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim() == super::SOBER_APP_ID);
        }
    }
    true
}

/// The newest running Roblox client (by creation time).
pub fn newest_roblox() -> Option<ProcessHandle> {
    roblox_pids()
        .into_iter()
        .filter_map(ProcessHandle::open)
        .filter(|h| h.is_alive())
        .max_by_key(|h| h.creation_time().unwrap_or(UNIX_EPOCH))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_own_process() {
        let me = std::process::id();
        assert!(list_processes().iter().any(|p| p.pid == me));
        let h = ProcessHandle::open(me).unwrap();
        assert!(h.is_alive());
        assert!(h.creation_time().is_some());
        assert!(h.exe_path().is_some());
    }
}
