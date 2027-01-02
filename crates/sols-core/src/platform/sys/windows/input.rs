//! Keyboard and mouse injection with `SendInput`.
//!
//! - Keys carry both the virtual key and the scan code (`KEYEVENTF_SCANCODE`), which Roblox reads.
//! - Mouse moves are absolute over the whole virtual desktop (`MOUSEEVENTF_VIRTUALDESK`), so the
//!   Roblox window on the second monitor (x >= 1920) is reachable.
//! - Clicks: visible movement + a 1-2 px wiggle (Roblox needs hover), then move+down in ONE
//!   `SendInput` call so the user's own mouse cannot interleave, hold, then up.
//! - Held keys/buttons are tracked so [`release_all`] can always clean up (stop, pause, panic).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_MOVE_NOCOALESCE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyW, SendInput, ToUnicode,
    VIRTUAL_KEY, VK_SHIFT, VkKeyScanW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::platform::keys::{VK_LCONTROL, VK_LSHIFT};

static HELD_KEYS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static LEFT_HELD: AtomicBool = AtomicBool::new(false);
static RIGHT_HELD: AtomicBool = AtomicBool::new(false);

fn send(inputs: &[INPUT]) -> u32 {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) }
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn key_input(vk: u16, up: bool) -> INPUT {
    let sc = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
    let mut flags = KEYEVENTF_SCANCODE;
    if (sc & 0xFF00) == 0xE000 || (sc & 0xFF00) == 0xE100 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: (sc & 0xFF) as u16, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    let mut flags: KEYBD_EVENT_FLAGS = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

pub fn key_down(vk: u16) {
    send(&[key_input(vk, false)]);
    let mut held = HELD_KEYS.lock();
    if !held.contains(&vk) {
        held.push(vk);
    }
}

pub fn key_up(vk: u16) {
    send(&[key_input(vk, true)]);
    HELD_KEYS.lock().retain(|k| *k != vk);
}

/// Press/release several keys in one `SendInput` call, in order, so Roblox sees them in the same
/// frame (`(vk, down)` pairs). Recorded walks use this for keys that change at the same moment.
pub fn key_events(events: &[(u16, bool)]) {
    if events.is_empty() {
        return;
    }
    let inputs: Vec<INPUT> = events.iter().map(|&(vk, down)| key_input(vk, !down)).collect();
    send(&inputs);
    let mut held = HELD_KEYS.lock();
    for &(vk, down) in events {
        if down {
            if !held.contains(&vk) {
                held.push(vk);
            }
        } else {
            held.retain(|k| *k != vk);
        }
    }
}

/// Press and release a key, holding it for `hold`.
pub fn tap(vk: u16, hold: Duration) {
    key_down(vk);
    std::thread::sleep(hold);
    key_up(vk);
}

/// Ctrl+<key>.
pub fn ctrl(vk: u16) {
    key_down(VK_LCONTROL);
    sleep_ms(30);
    tap(vk, Duration::from_millis(40));
    sleep_ms(30);
    key_up(VK_LCONTROL);
}

/// The key that types a character, and whether it needs Shift. `scan` is what `VkKeyScanW` says: the key in the low
/// byte, and Shift (1), Ctrl (2), Alt (4) and others in the high one. `None` when it takes AltGr (Ctrl and Alt) or
/// isn't on the keyboard.
fn plain_key(scan: i16) -> Option<(u16, bool)> {
    let [key, modifiers] = scan.to_le_bytes();
    matches!(modifiers, 0 | 1).then_some((u16::from(key), modifiers == 1))
}

/// Does this key type nothing by itself, but an accent onto the next letter? On many layouts ^ and ' do.
fn is_dead_key(vk: u16, shift: bool) -> bool {
    /// Leave the keyboard's state as it is.
    const NO_CHANGE: u32 = 1 << 2;
    let mut keys = [0u8; 256];
    keys[usize::from(VK_SHIFT.0)] = if shift { 0x80 } else { 0 };
    let mut out = [0u16; 8];
    unsafe {
        let scan = MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX);
        ToUnicode(u32::from(vk), scan, Some(&keys), &mut out, NO_CHANGE) < 0
    }
}

/// Type text: characters with a key of their own as real key presses (with Shift), others as Unicode events.
pub fn type_text(text: &str, per_char: Duration) {
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        let key = if units.len() == 1 { plain_key(unsafe { VkKeyScanW(units[0]) }) } else { None };
        if let Some((vk, shift)) = key.filter(|&(vk, shift)| !is_dead_key(vk, shift)) {
            if shift {
                key_down(VK_LSHIFT);
                sleep_ms(10);
            }
            tap(vk, Duration::from_millis(25));
            if shift {
                sleep_ms(10);
                key_up(VK_LSHIFT);
            }
        } else {
            for u in units.iter() {
                send(&[unicode_input(*u, false), unicode_input(*u, true)]);
            }
        }
        std::thread::sleep(per_char);
    }
}

fn virtual_screen() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    }
}

fn normalize(x: i32, y: i32) -> (i32, i32) {
    let (vx, vy, vw, vh) = virtual_screen();
    let nx = (((x - vx) as i64 * 65536) / vw as i64 + 1).clamp(0, 65535) as i32;
    let ny = (((y - vy) as i64 * 65536) / vh as i64 + 1).clamp(0, 65535) as i32;
    (nx, ny)
}

fn mouse_abs(x: i32, y: i32, extra: MOUSE_EVENT_FLAGS) -> INPUT {
    let (nx, ny) = normalize(x, y);
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: nx,
                dy: ny,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | extra,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse_rel(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn move_to(x: i32, y: i32) {
    send(&[mouse_abs(x, y, MOUSE_EVENT_FLAGS(0))]);
}

/// Visible movement to (x, y) in `steps` steps over ~`total` time.
pub fn smooth_move_to(x: i32, y: i32, steps: u32, total: Duration) {
    let (sx, sy) = cursor_pos();
    let steps = steps.max(1);
    let per = total / steps;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let px = sx + ((x - sx) as f64 * t).round() as i32;
        let py = sy + ((y - sy) as f64 * t).round() as i32;
        send(&[mouse_abs(px, py, MOUSEEVENTF_MOVE_NOCOALESCE)]);
        std::thread::sleep(per);
    }
}

/// Move there visibly, wiggle, then left-click with the coordinates embedded in the button events.
pub fn click(x: i32, y: i32, hold: Duration) {
    smooth_move_to(x, y, 6, Duration::from_millis(60));
    send(&[mouse_abs(x + 2, y + 1, MOUSEEVENTF_MOVE_NOCOALESCE)]);
    sleep_ms(8);
    send(&[mouse_abs(x - 2, y - 1, MOUSEEVENTF_MOVE_NOCOALESCE)]);
    sleep_ms(8);
    send(&[mouse_abs(x, y, MOUSEEVENTF_MOVE_NOCOALESCE), mouse_abs(x, y, MOUSEEVENTF_LEFTDOWN)]);
    LEFT_HELD.store(true, Ordering::SeqCst);
    std::thread::sleep(hold);
    send(&[mouse_abs(x, y, MOUSEEVENTF_LEFTUP)]);
    LEFT_HELD.store(false, Ordering::SeqCst);
}

/// Left click at the current cursor position (fishing reel spam).
pub fn click_here(hold: Duration) {
    send(&[mouse_rel(0, 0, MOUSEEVENTF_LEFTDOWN, 0)]);
    LEFT_HELD.store(true, Ordering::SeqCst);
    std::thread::sleep(hold);
    send(&[mouse_rel(0, 0, MOUSEEVENTF_LEFTUP, 0)]);
    LEFT_HELD.store(false, Ordering::SeqCst);
}

/// Right-drag from (x, y) by (dx, dy) using relative moves (rotates the camera).
pub fn right_drag(x: i32, y: i32, dx: i32, dy: i32, steps: u32) {
    smooth_move_to(x, y, 4, Duration::from_millis(40));
    send(&[mouse_abs(x, y, MOUSEEVENTF_RIGHTDOWN)]);
    RIGHT_HELD.store(true, Ordering::SeqCst);
    sleep_ms(80);
    let steps = steps.max(1) as i32;
    let (mut done_x, mut done_y) = (0, 0);
    for i in 1..=steps {
        let tx = dx * i / steps;
        let ty = dy * i / steps;
        send(&[mouse_rel(tx - done_x, ty - done_y, MOUSEEVENTF_MOVE, 0)]);
        done_x = tx;
        done_y = ty;
        sleep_ms(10);
    }
    sleep_ms(60);
    send(&[mouse_rel(0, 0, MOUSEEVENTF_RIGHTUP, 0)]);
    RIGHT_HELD.store(false, Ordering::SeqCst);
}

/// Scroll the wheel: positive = up (zoom in), negative = down.
pub fn scroll(clicks: i32, per_click: Duration) {
    let dir = if clicks >= 0 { 120 } else { -120 };
    for _ in 0..clicks.unsigned_abs() {
        send(&[mouse_rel(0, 0, MOUSEEVENTF_WHEEL, dir)]);
        std::thread::sleep(per_click);
    }
}

/// Release every key/button this module pressed (safe to call any time).
pub fn release_all() {
    let keys: Vec<u16> = std::mem::take(&mut *HELD_KEYS.lock());
    for vk in keys {
        send(&[key_input(vk, true)]);
    }
    if LEFT_HELD.swap(false, Ordering::SeqCst) {
        send(&[mouse_rel(0, 0, MOUSEEVENTF_LEFTUP, 0)]);
    }
    if RIGHT_HELD.swap(false, Ordering::SeqCst) {
        send(&[mouse_rel(0, 0, MOUSEEVENTF_RIGHTUP, 0)]);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_dead_key, plain_key};

    #[test]
    fn only_keys_without_altgr_are_pressed() {
        assert_eq!(plain_key(0x0041), Some((0x41, false)));
        assert_eq!(plain_key(0x0141), Some((0x41, true)));
        // "@" on a German keyboard is AltGr+Q, "[" AltGr+8.
        assert_eq!(plain_key(0x0651), None);
        assert_eq!(plain_key(0x0638), None);
        // AltGr and Shift, and a character that no key has.
        assert_eq!(plain_key(0x0751), None);
        assert_eq!(plain_key(-1), None);
    }

    #[test]
    fn letters_and_digits_are_no_dead_keys() {
        assert!((0x30..=0x39).chain(0x41..=0x5A).all(|vk| !is_dead_key(vk, false)));
    }

    #[test]
    fn normalization_is_monotonic_and_in_range() {
        let (vx, vy, vw, vh) = super::virtual_screen();
        let (a, _) = super::normalize(vx, vy);
        let (b, _) = super::normalize(vx + vw - 1, vy + vh - 1);
        assert!(a >= 0 && b <= 65535 && a < b);
    }
}
