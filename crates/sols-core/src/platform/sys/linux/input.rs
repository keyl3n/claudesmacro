//! Keyboard and mouse injection: XTest, or virtual input devices on Wayland.

use super::{is_wayland, wayland, x11};

/// Press/release keys, in order (`(vk, down)` pairs).
pub fn keys(events: &[(u16, bool)]) {
    if is_wayland() { wayland::input::keys(events) } else { x11::input::keys(events) }
}

/// Type one character with the key (and Shift, if needed) that produces it on the current layout.
/// Characters the layout has no key for are skipped.
pub fn type_char(ch: char) {
    if is_wayland() { wayland::input::type_char(ch) } else { x11::input::type_char(ch) }
}

pub fn cursor_pos() -> (i32, i32) {
    if is_wayland() { wayland::input::cursor_pos() } else { x11::input::cursor_pos() }
}

pub fn move_abs(px: i32, py: i32) {
    if is_wayland() { wayland::input::move_abs(px, py) } else { x11::input::move_abs(px, py) }
}

/// Relative movement, which is what a camera drag reads.
pub fn move_rel(dx: i32, dy: i32) {
    if is_wayland() { wayland::input::move_rel(dx, dy) } else { x11::input::move_rel(dx, dy) }
}

/// Press or release a mouse button, after moving to `at` when given.
pub fn button(right: bool, down: bool, at: Option<(i32, i32)>) {
    if is_wayland() { wayland::input::button(right, down, at) } else { x11::input::button(right, down, at) }
}

/// One wheel click.
pub fn wheel(up: bool) {
    if is_wayland() { wayland::input::wheel(up) } else { x11::input::wheel(up) }
}
