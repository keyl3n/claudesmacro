//! Keyboard and mouse injection on Linux and macOS, on top of the backend's primitives
//! (`sys::input`: XTest or virtual devices on Linux, Quartz events on macOS). Windows has its own `SendInput`
//! implementation with the same functions.
//!
//! - Clicks: visible movement + a 1-2 px wiggle (Roblox needs hover), then move+down together so
//!   the user's own mouse cannot get in between, hold, then up.
//! - Held keys/buttons are tracked so [`release_all`] can always clean up (stop, pause, panic).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;

use super::keys::VK_LSHIFT;
use super::sys::input as sys;

/// The key that makes shortcuts such as "select all": Command on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
const SHORTCUT_KEY: u16 = super::keys::VK_LWIN;
#[cfg(not(target_os = "macos"))]
const SHORTCUT_KEY: u16 = super::keys::VK_LCONTROL;

static HELD_KEYS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static LEFT_HELD: AtomicBool = AtomicBool::new(false);
static RIGHT_HELD: AtomicBool = AtomicBool::new(false);

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

pub fn key_down(vk: u16) {
    key_events(&[(vk, true)]);
}

pub fn key_up(vk: u16) {
    key_events(&[(vk, false)]);
}

/// Press/release several keys together, in order, so Roblox sees them in the same frame
/// (`(vk, down)` pairs). Recorded walks use this for keys that change at the same moment.
pub fn key_events(events: &[(u16, bool)]) {
    if events.is_empty() {
        return;
    }
    sys::keys(events);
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

/// Ctrl+<key> (Command+<key> on macOS).
pub fn ctrl(vk: u16) {
    key_down(SHORTCUT_KEY);
    sleep_ms(30);
    tap(vk, Duration::from_millis(40));
    sleep_ms(30);
    key_up(SHORTCUT_KEY);
}

/// Type text, one key press per character (with Shift where the layout needs it).
pub fn type_text(text: &str, per_char: Duration) {
    // A Shift left down by something else would change every character.
    if HELD_KEYS.lock().contains(&VK_LSHIFT) {
        key_up(VK_LSHIFT);
    }
    for ch in text.chars() {
        sys::type_char(ch);
        std::thread::sleep(per_char);
    }
}

pub fn cursor_pos() -> (i32, i32) {
    sys::cursor_pos()
}

pub fn move_to(x: i32, y: i32) {
    sys::move_abs(x, y);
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
        sys::move_abs(px, py);
        std::thread::sleep(per);
    }
}

/// Move there visibly, wiggle, then left-click at exactly that point.
pub fn click(x: i32, y: i32, hold: Duration) {
    smooth_move_to(x, y, 6, Duration::from_millis(60));
    sys::move_abs(x + 2, y + 1);
    sleep_ms(8);
    sys::move_abs(x - 2, y - 1);
    sleep_ms(8);
    sys::button(false, true, Some((x, y)));
    LEFT_HELD.store(true, Ordering::SeqCst);
    std::thread::sleep(hold);
    sys::button(false, false, Some((x, y)));
    LEFT_HELD.store(false, Ordering::SeqCst);
}

/// Left click at the current cursor position (fishing reel spam).
pub fn click_here(hold: Duration) {
    sys::button(false, true, None);
    LEFT_HELD.store(true, Ordering::SeqCst);
    std::thread::sleep(hold);
    sys::button(false, false, None);
    LEFT_HELD.store(false, Ordering::SeqCst);
}

/// Right-drag from (x, y) by (dx, dy) using relative moves (rotates the camera).
pub fn right_drag(x: i32, y: i32, dx: i32, dy: i32, steps: u32) {
    smooth_move_to(x, y, 4, Duration::from_millis(40));
    sys::button(true, true, Some((x, y)));
    RIGHT_HELD.store(true, Ordering::SeqCst);
    sleep_ms(80);
    let steps = steps.max(1) as i32;
    let (mut done_x, mut done_y) = (0, 0);
    for i in 1..=steps {
        let tx = dx * i / steps;
        let ty = dy * i / steps;
        sys::move_rel(tx - done_x, ty - done_y);
        done_x = tx;
        done_y = ty;
        sleep_ms(10);
    }
    sleep_ms(60);
    sys::button(true, false, None);
    RIGHT_HELD.store(false, Ordering::SeqCst);
}

/// Scroll the wheel: positive = up (zoom in), negative = down.
pub fn scroll(clicks: i32, per_click: Duration) {
    for _ in 0..clicks.unsigned_abs() {
        sys::wheel(clicks >= 0);
        std::thread::sleep(per_click);
    }
}

/// Release every key/button this module pressed (safe to call any time).
pub fn release_all() {
    let keys: Vec<u16> = std::mem::take(&mut *HELD_KEYS.lock());
    if !keys.is_empty() {
        let ups: Vec<(u16, bool)> = keys.into_iter().map(|vk| (vk, false)).collect();
        sys::keys(&ups);
    }
    if LEFT_HELD.swap(false, Ordering::SeqCst) {
        sys::button(false, false, None);
    }
    if RIGHT_HELD.swap(false, Ordering::SeqCst) {
        sys::button(true, false, None);
    }
}
