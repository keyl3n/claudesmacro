//! Keyboard and mouse injection through virtual input devices (`/dev/uinput`).
//!
//! The kernel presents them like real hardware, so every compositor passes their events on to the
//! focused window. A device has two limits that shape this file:
//! - It works with key positions, not characters: which key types what comes from the compositor's
//!   keyboard layout.
//! - An absolute pointer covers the whole layout of monitors, not one of them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode, RelativeAxisCode,
    UinputAbsSetup,
};
use parking_lot::Mutex;

use super::display::display;
use super::geometry::{AXIS_MAX, axis};
use crate::platform::keys::x11_keysym;
use crate::platform::listener::last_physical_input_ms;
use crate::platform::sys::keymap::{EVDEV_OFFSET, keysym_of};

/// Start of the devices' names: the listener ignores devices called this.
pub const DEVICE_PREFIX: &str = "ClaudesMacro virtual";

const SHIFT_L: u32 = 0xFFE1;

struct Devices {
    keyboard: VirtualDevice,
    /// Absolute position, buttons and wheel, like the mouse of a virtual machine.
    pointer: VirtualDevice,
    /// Relative movement. Separate, since a device with both kinds of axes is ambiguous.
    mouse: VirtualDevice,
    /// The axis values sent last.
    axes: (i32, i32),
}

static DEVICES: Mutex<Option<Devices>> = Mutex::new(None);
/// Where the macro moved the pointer last, and when.
static LAST_MOVE: Mutex<(i32, i32)> = Mutex::new((0, 0));
static LAST_MOVE_MS: AtomicU64 = AtomicU64::new(0);

impl Devices {
    fn open() -> std::io::Result<Devices> {
        let id = |product| InputId::new(BusType::BUS_VIRTUAL, 0x434D, product, 1);
        let mut keys = AttributeSet::<KeyCode>::new();
        // The keys of an ordinary keyboard, and F13-F24.
        for code in (1..=127).chain(183..=194) {
            keys.insert(KeyCode::new(code));
        }
        let keyboard = VirtualDevice::builder()?
            .name(&format!("{DEVICE_PREFIX} keyboard"))
            .input_id(id(1))
            .with_keys(&keys)?
            .build()?;
        let buttons = AttributeSet::from_iter([KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT, KeyCode::BTN_MIDDLE]);
        let range = AbsInfo::new(0, 0, AXIS_MAX, 0, 0, 0);
        let pointer = VirtualDevice::builder()?
            .name(&format!("{DEVICE_PREFIX} pointer"))
            .input_id(id(2))
            .with_keys(&buttons)?
            .with_relative_axes(&AttributeSet::from_iter([RelativeAxisCode::REL_WHEEL]))?
            .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_X, range))?
            .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Y, range))?
            .build()?;
        let mouse = VirtualDevice::builder()?
            .name(&format!("{DEVICE_PREFIX} mouse"))
            .input_id(id(3))
            .with_keys(&buttons)?
            .with_relative_axes(&AttributeSet::from_iter([RelativeAxisCode::REL_X, RelativeAxisCode::REL_Y]))?
            .build()?;
        Ok(Devices { keyboard, pointer, mouse, axes: (0, 0) })
    }

    /// Put the pointer at an axis position.
    fn point(&mut self, (mut x, y): (i32, i32)) -> std::io::Result<()> {
        // The kernel drops an event that repeats the axis' last value. The user can have moved the
        // pointer away with their own mouse since, so the same place is sent one step (a fraction
        // of a pixel) off.
        if (x, y) == self.axes {
            x = if x == AXIS_MAX { x - 1 } else { x + 1 };
        }
        self.axes = (x, y);
        self.pointer.emit(&[
            InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_X.0, x),
            InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_Y.0, y),
        ])
    }
}

/// Create the devices, unless they exist. They stay for as long as the macro runs, because the
/// compositor takes a moment to notice a new one.
pub fn open() -> std::io::Result<()> {
    let mut devices = DEVICES.lock();
    if devices.is_none() {
        *devices = Some(Devices::open()?);
        tracing::info!("created the virtual keyboard and mouse");
    }
    Ok(())
}

fn with_devices(f: impl FnOnce(&mut Devices) -> std::io::Result<()>) {
    let mut devices = DEVICES.lock();
    // Without permission the macro can't do anything; the Status page says so.
    let Some(d) = devices.as_mut() else { return };
    if let Err(e) = f(d) {
        tracing::warn!("sending input: {e}");
    }
}

fn key_event(code: u16, down: bool) -> InputEvent {
    InputEvent::new(EventType::KEY.0, code, down as i32)
}

/// The input device's code for the key that produces `sym`, and whether Shift is needed.
fn key_for(sym: u32) -> Option<(u16, bool)> {
    let (code, shift) = display()?.with_keymap(|k| k.keycode(sym))?;
    Some((code.checked_sub(EVDEV_OFFSET)? as u16, shift))
}

pub fn keys(events: &[(u16, bool)]) {
    let events: Vec<InputEvent> =
        events.iter().filter_map(|&(vk, down)| Some(key_event(key_for(x11_keysym(vk)?)?.0, down))).collect();
    if !events.is_empty() {
        with_devices(|d| d.keyboard.emit(&events));
    }
}

pub fn type_char(ch: char) {
    let Some((code, shift)) = key_for(keysym_of(ch)) else {
        tracing::warn!("no key types {ch:?} on this keyboard layout");
        return;
    };
    let shift = if shift { key_for(SHIFT_L).map(|(c, _)| c) } else { None };
    let send = |code, down, wait| {
        with_devices(|d| d.keyboard.emit(&[key_event(code, down)]));
        std::thread::sleep(Duration::from_millis(wait));
    };
    if let Some(shift) = shift {
        send(shift, true, 10);
    }
    send(code, true, 25);
    send(code, false, if shift.is_some() { 10 } else { 0 });
    if let Some(shift) = shift {
        send(shift, false, 0);
    }
}

/// Where the pointer is. If the user hasn't touched the mouse since the macro moved it, that is
/// known; otherwise the compositor is asked. Outside the shared monitor the answer is off the
/// screen, so a pick there is refused.
pub fn cursor_pos() -> (i32, i32) {
    let last = *LAST_MOVE.lock();
    if LAST_MOVE_MS.load(Ordering::Relaxed) > last_physical_input_ms() {
        return last;
    }
    super::pointer().unwrap_or(last)
}

fn note_move(to: impl FnOnce((i32, i32)) -> (i32, i32)) {
    let mut last = LAST_MOVE.lock();
    *last = to(*last);
    LAST_MOVE_MS.store(crate::util::unix_now_ms(), Ordering::Relaxed);
}

/// The axis position of a pixel on the shared monitor.
fn axes_of(px: i32, py: i32) -> Option<(i32, i32)> {
    let layout = display()?.layout()?;
    let (x, y) = super::capture::screen()?.to_layout(px, py);
    Some((axis(x, layout.x, layout.w), axis(y, layout.y, layout.h)))
}

pub fn move_abs(px: i32, py: i32) {
    let Some(at) = axes_of(px, py) else { return };
    with_devices(|d| d.point(at));
    note_move(|_| (px, py));
}

fn relative(dx: i32, dy: i32) {
    with_devices(|d| {
        d.mouse.emit(&[
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, dx),
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, dy),
        ])
    });
}

pub fn move_rel(dx: i32, dy: i32) {
    relative(dx, dy);
    note_move(|(x, y)| (x + dx, y + dy));
}

/// A step sideways that doesn't count as moving the pointer (see `display::pointer_on`).
pub fn nudge(dx: i32) {
    relative(dx, 0);
}

pub fn button(right: bool, down: bool, at: Option<(i32, i32)>) {
    let axes = at.and_then(|(x, y)| axes_of(x, y));
    let key = if right { KeyCode::BTN_RIGHT } else { KeyCode::BTN_LEFT };
    with_devices(|d| {
        if let Some(axes) = axes {
            d.point(axes)?;
        }
        d.pointer.emit(&[key_event(key.0, down)])
    });
    if let Some(at) = at {
        note_move(|_| at);
    }
}

pub fn wheel(up: bool) {
    let value = if up { 1 } else { -1 };
    with_devices(|d| d.pointer.emit(&[InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_WHEEL.0, value)]));
}
