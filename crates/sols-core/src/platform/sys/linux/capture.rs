//! Screen capture: the X server's root window, or the monitor shared with the macro on Wayland.

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

pub fn grab(r: Rect) -> Option<Frame> {
    if super::is_wayland() { super::wayland::capture::grab(r) } else { super::x11::capture::grab(r) }
}
