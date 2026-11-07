//! Win32/WinRT glue. Everything here uses physical virtual-desktop pixels (the process is
//! per-monitor-v2 DPI aware; see [`dpi::set_per_monitor_v2`]).

pub mod capture;
pub mod dpi;
pub mod elevate;
pub mod fuzzy;
pub mod input;
pub mod keys;
pub mod listener;
pub mod ocr;
pub mod single_instance;
pub mod timing;
pub mod window;
