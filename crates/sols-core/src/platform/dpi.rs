//! DPI awareness: call first thing in `main` so every thread sees physical pixels.

use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

pub fn set_per_monitor_v2() {
    // Fails harmlessly if awareness was already set (e.g. by a manifest or winit).
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
