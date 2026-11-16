//! Keyboard and mouse injection with the XTest extension.
//!
//! XTest events enter the server like real device input, so Sober (an X11 window) reads them the
//! way it reads the user's keyboard and mouse. Key codes come from the server's keyboard map, so
//! any layout works.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;

use super::x::{X, x};
use crate::platform::keys::x11_keysym;

const SHIFT_L: u32 = 0xFFE1;

fn fake(x: &X, kind: u8, detail: u8, pos: (i32, i32)) {
    let _ = x.conn.xtest_fake_input(kind, detail, 0, x.root, pos.0 as i16, pos.1 as i16, 0);
}

fn keycode_for_vk(x: &X, vk: u16) -> Option<u8> {
    let sym = x11_keysym(vk)?;
    x.with_keymap(|k| k.keycode(sym)).map(|(code, _)| code)
}

/// Press/release keys, in order, in one write to the server (`(vk, down)` pairs).
pub fn keys(events: &[(u16, bool)]) {
    let Some(x) = x() else { return };
    for &(vk, down) in events {
        if let Some(code) = keycode_for_vk(x, vk) {
            fake(x, if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT }, code, (0, 0));
        }
    }
    let _ = x.conn.flush();
}

/// Keysym of a character: Latin-1 maps directly, the rest of Unicode is offset by 0x01000000.
fn keysym_of(ch: char) -> u32 {
    let cp = ch as u32;
    if (0x20..=0x7E).contains(&cp) || (0xA0..=0xFF).contains(&cp) { cp } else { 0x0100_0000 + cp }
}

/// Type one character with the key (and Shift, if needed) that produces it on the current layout.
/// Characters the layout has no key for are skipped.
pub fn type_char(ch: char) {
    let Some(x) = x() else { return };
    let sym = keysym_of(ch);
    let Some((code, shift)) = x.with_keymap(|k| k.keycode(sym)) else {
        tracing::warn!("no key types {ch:?} on this keyboard layout");
        return;
    };
    let shift_code = if shift { x.with_keymap(|k| k.keycode(SHIFT_L)).map(|(c, _)| c) } else { None };
    let pause = || std::thread::sleep(std::time::Duration::from_millis(10));
    if let Some(sc) = shift_code {
        fake(x, KEY_PRESS_EVENT, sc, (0, 0));
        let _ = x.conn.flush();
        pause();
    }
    fake(x, KEY_PRESS_EVENT, code, (0, 0));
    let _ = x.conn.flush();
    std::thread::sleep(std::time::Duration::from_millis(25));
    fake(x, KEY_RELEASE_EVENT, code, (0, 0));
    let _ = x.conn.flush();
    if let Some(sc) = shift_code {
        pause();
        fake(x, KEY_RELEASE_EVENT, sc, (0, 0));
        let _ = x.conn.flush();
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let reply = x().and_then(|x| x.conn.query_pointer(x.root).ok()?.reply().ok());
    reply.map(|p| (p.root_x as i32, p.root_y as i32)).unwrap_or((0, 0))
}

pub fn move_abs(px: i32, py: i32) {
    let Some(x) = x() else { return };
    fake(x, MOTION_NOTIFY_EVENT, 0, (px, py));
    let _ = x.conn.flush();
}

/// Relative movement (detail 1), which is what a camera drag reads.
pub fn move_rel(dx: i32, dy: i32) {
    let Some(x) = x() else { return };
    let _ = x.conn.xtest_fake_input(MOTION_NOTIFY_EVENT, 1, 0, x11rb::NONE, dx as i16, dy as i16, 0);
    let _ = x.conn.flush();
}

/// Press or release a mouse button, after moving to `at` in the same write when given.
pub fn button(right: bool, down: bool, at: Option<(i32, i32)>) {
    let Some(x) = x() else { return };
    if let Some(pos) = at {
        fake(x, MOTION_NOTIFY_EVENT, 0, pos);
    }
    fake(x, if down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT }, if right { 3 } else { 1 }, (0, 0));
    let _ = x.conn.flush();
}

/// One wheel click: X11 reports the wheel as buttons 4 (up) and 5 (down).
pub fn wheel(up: bool) {
    let Some(x) = x() else { return };
    let b = if up { 4 } else { 5 };
    fake(x, BUTTON_PRESS_EVENT, b, (0, 0));
    fake(x, BUTTON_RELEASE_EVENT, b, (0, 0));
    let _ = x.conn.flush();
}
