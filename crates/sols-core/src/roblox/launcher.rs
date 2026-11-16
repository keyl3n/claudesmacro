//! Launching Roblox through the registered `roblox://` handler (Fishstrap on the user's Windows
//! machine, Roblox itself on macOS, Sober on Linux).

use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;

use super::process::{ProcessHandle, roblox_pids};

/// Open a URL / deep link with its registered handler.
pub fn open_url(url: &str) -> Result<()> {
    crate::platform::sys::open_url(url)
}

/// Wait for a Roblox client process created after `after` that stays alive for `stable`.
/// `cancelled` is polled; returns the pid.
pub fn wait_for_new_roblox(
    after: SystemTime,
    timeout: Duration,
    stable: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Option<u32> {
    let deadline = Instant::now() + timeout;
    let mut candidate: Option<(u32, Instant)> = None;
    while Instant::now() < deadline {
        if cancelled() {
            return None;
        }
        let newest = roblox_pids()
            .into_iter()
            .filter_map(ProcessHandle::open)
            .filter(|h| h.is_alive())
            .filter(|h| h.creation_time().map(|c| c >= after).unwrap_or(false))
            .max_by_key(|h| h.creation_time());
        match (newest, candidate) {
            (Some(h), Some((pid, since))) if h.pid == pid => {
                if since.elapsed() >= stable {
                    return Some(pid);
                }
            }
            (Some(h), _) => candidate = Some((h.pid, Instant::now())),
            (None, _) => candidate = None,
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    None
}
