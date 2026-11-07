//! Precise timing for recorded walks.
//!
//! `std::thread::sleep` is accurate to about a millisecond here (Rust uses high-resolution
//! waitable timers), but a normal-priority thread can still be woken late while Roblox keeps the
//! CPU busy. Path playback runs at time-critical priority and spins the last stretch before each
//! key, so keys go out within microseconds of their recorded time.

use std::time::Instant;

use windows::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY, THREAD_PRIORITY_TIME_CRITICAL,
};

/// What `GetThreadPriority` returns on failure.
const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;

/// Raises the current thread to time-critical priority until dropped.
pub struct TimeCritical {
    prev: i32,
}

impl TimeCritical {
    pub fn enter() -> TimeCritical {
        unsafe {
            let prev = GetThreadPriority(GetCurrentThread());
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            TimeCritical { prev }
        }
    }
}

impl Drop for TimeCritical {
    fn drop(&mut self) {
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
