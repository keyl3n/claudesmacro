//! Precise timing for recorded walks.
//!
//! `std::thread::sleep` is accurate to about a millisecond here (Rust uses high-resolution
//! waitable timers), but a normal-priority thread can still be woken late while Roblox keeps the
//! CPU busy. Path playback runs at time-critical priority and spins the last stretch before each
//! key, so keys go out within microseconds of their recorded time.
//!
//! Linux and macOS don't let an ordinary process raise a thread's priority, so there the walk
//! relies on the spin alone.

use std::time::Instant;

#[cfg(windows)]
use windows::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY, THREAD_PRIORITY_TIME_CRITICAL,
};

/// What `GetThreadPriority` returns on failure.
#[cfg(windows)]
const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;

/// Raises the current thread to time-critical priority until dropped (Windows only).
pub struct TimeCritical {
    #[cfg(windows)]
    prev: i32,
}

impl TimeCritical {
    #[cfg(windows)]
    pub fn enter() -> TimeCritical {
        unsafe {
            let prev = GetThreadPriority(GetCurrentThread());
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            TimeCritical { prev }
        }
    }

    #[cfg(not(windows))]
    pub fn enter() -> TimeCritical {
        TimeCritical {}
    }
}

impl Drop for TimeCritical {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.prev != THREAD_PRIORITY_ERROR_RETURN {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.prev));
            }
        }
    }
}

/// Busy-wait until `due`. Only for the last millisecond or two; sleep before that.
pub fn spin_until(due: Instant) {
    while Instant::now() < due {
        std::hint::spin_loop();
    }
}
