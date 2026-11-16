//! Keyboard and mouse injection with Quartz events (`CGEventPost`). Needs the Accessibility
//! permission.
//!
//! - Every event carries [`MAGIC`] in its user-data field, which is how the listener tells the
//!   macro's input from the user's.
//! - Modifier keys are tracked here and written into each key event's flags; a posted Shift or
//!   Command key press does not reliably apply to the events that follow it otherwise.
//! - While a button is down, macOS wants "dragged" events instead of "moved", and a camera drag
//!   reads the delta fields, so those are filled in on every move.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField, ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;

use crate::platform::keys::{VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, mac_keycode, us_key_for_char};

/// Marks the events this module posts ("CLMC").
pub const MAGIC: i64 = 0x434C_4D43;

static MODIFIERS: AtomicU64 = AtomicU64::new(0);
static LEFT_DOWN: AtomicBool = AtomicBool::new(false);
static RIGHT_DOWN: AtomicBool = AtomicBool::new(false);

fn modifier_bits() -> CGEventFlags {
    CGEventFlags::CGEventFlagShift
        | CGEventFlags::CGEventFlagControl
        | CGEventFlags::CGEventFlagAlternate
        | CGEventFlags::CGEventFlagCommand
}

/// The modifier flag a virtual key stands for, if it is a modifier.
fn modifier_flag(vk: u16) -> Option<CGEventFlags> {
    match vk {
        0x10 | VK_LSHIFT | 0xA1 => Some(CGEventFlags::CGEventFlagShift),
        0x11 | VK_LCONTROL | 0xA3 => Some(CGEventFlags::CGEventFlagControl),
        0x12 | VK_LMENU | 0xA5 => Some(CGEventFlags::CGEventFlagAlternate),
        VK_LWIN => Some(CGEventFlags::CGEventFlagCommand),
        _ => None,
    }
}

fn source() -> Option<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()
}

fn post(event: &CGEvent) {
    event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, MAGIC);
    event.post(CGEventTapLocation::HID);
}

/// Give a key event the tracked modifiers (plus `extra`), keeping its other flags.
fn apply_modifiers(event: &CGEvent, extra: CGEventFlags) {
    let held = CGEventFlags::from_bits_truncate(MODIFIERS.load(Ordering::SeqCst));
    event.set_flags((event.get_flags() - modifier_bits()) | held | extra);
}

/// Press/release keys, in order (`(vk, down)` pairs).
pub fn keys(events: &[(u16, bool)]) {
    for &(vk, down) in events {
        let Some(code) = mac_keycode(vk) else { continue };
        if let Some(flag) = modifier_flag(vk) {
            if down {
                MODIFIERS.fetch_or(flag.bits(), Ordering::SeqCst);
            } else {
                MODIFIERS.fetch_and(!flag.bits(), Ordering::SeqCst);
            }
        }
        let Some(src) = source() else { return };
        if let Ok(event) = CGEvent::new_keyboard_event(src, code, down) {
            apply_modifiers(&event, CGEventFlags::CGEventFlagNull);
            post(&event);
        }
    }
}

/// Type one character. The event carries the character itself, so the keyboard layout doesn't
/// matter for text; the key code is the US-layout key for it (the A key for anything else).
pub fn type_char(ch: char) {
    let (code, shift) =
        us_key_for_char(ch).and_then(|(vk, shift)| mac_keycode(vk).map(|c| (c, shift))).unwrap_or((0, false));
    let extra = if shift { CGEventFlags::CGEventFlagShift } else { CGEventFlags::CGEventFlagNull };
    let text = ch.to_string();
    for down in [true, false] {
        let Some(src) = source() else { return };
        if let Ok(event) = CGEvent::new_keyboard_event(src, code, down) {
            apply_modifiers(&event, extra);
            event.set_string(&text);
            post(&event);
        }
        if down {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn cursor() -> CGPoint {
    source().and_then(|src| CGEvent::new(src).ok()).map(|e| e.location()).unwrap_or(CGPoint::new(0.0, 0.0))
}

pub fn cursor_pos() -> (i32, i32) {
    let p = cursor();
    (p.x.round() as i32, p.y.round() as i32)
}

/// Move the pointer to `to`, as a drag when a button is held.
fn move_event(to: CGPoint, from: CGPoint) {
    let (kind, button) = if LEFT_DOWN.load(Ordering::SeqCst) {
        (CGEventType::LeftMouseDragged, CGMouseButton::Left)
    } else if RIGHT_DOWN.load(Ordering::SeqCst) {
        (CGEventType::RightMouseDragged, CGMouseButton::Right)
    } else {
        (CGEventType::MouseMoved, CGMouseButton::Left)
    };
    let Some(src) = source() else { return };
    if let Ok(event) = CGEvent::new_mouse_event(src, kind, to, button) {
        event.set_integer_value_field(EventField::MOUSE_EVENT_DELTA_X, (to.x - from.x).round() as i64);
        event.set_integer_value_field(EventField::MOUSE_EVENT_DELTA_Y, (to.y - from.y).round() as i64);
        post(&event);
    }
}

pub fn move_abs(x: i32, y: i32) {
    move_event(CGPoint::new(x as f64, y as f64), cursor());
}

pub fn move_rel(dx: i32, dy: i32) {
    let from = cursor();
    move_event(CGPoint::new(from.x + dx as f64, from.y + dy as f64), from);
}

/// Press or release a mouse button at `at` (the current position when `None`).
pub fn button(right: bool, down: bool, at: Option<(i32, i32)>) {
    let pos = at.map(|(x, y)| CGPoint::new(x as f64, y as f64)).unwrap_or_else(cursor);
    let (kind, which, held) = match (right, down) {
        (false, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left, &LEFT_DOWN),
        (false, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left, &LEFT_DOWN),
        (true, true) => (CGEventType::RightMouseDown, CGMouseButton::Right, &RIGHT_DOWN),
        (true, false) => (CGEventType::RightMouseUp, CGMouseButton::Right, &RIGHT_DOWN),
    };
    held.store(down, Ordering::SeqCst);
    let Some(src) = source() else { return };
    if let Ok(event) = CGEvent::new_mouse_event(src, kind, pos, which) {
        event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, 1);
        post(&event);
    }
}

/// One wheel click (one line up or down).
pub fn wheel(up: bool) {
    let Some(src) = source() else { return };
    if let Ok(event) = CGEvent::new_scroll_event(src, ScrollEventUnit::LINE, 1, if up { 1 } else { -1 }, 0, 0) {
        post(&event);
    }
}
