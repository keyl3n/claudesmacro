//! Keyboard and mouse injection through virtual input devices (`/dev/uinput`).
//!
//! The kernel presents them like real hardware, so every compositor passes their events on to the
//! focused window. A device works with key positions, not characters: which key types what comes from
//! the compositor's keyboard layout.
//!
//! The pointer is moved in one of two ways ([`Travel`]):
//! - Like an ordinary mouse, by distances. KWin and GNOME tell a game only about these: a jump to a
//!   place arrives as a movement of zero, which a game that follows the distances doesn't notice. It
//!   needs a compositor that tells where the pointer is and doesn't accelerate the mouse.
//! - By jumping to a place, like the mouse of a virtual machine. The wlroots compositors work out the
//!   distance themselves.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode, RelativeAxisCode,
    UinputAbsSetup,
};
use parking_lot::Mutex;

use super::compositor::compositor;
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
    /// An ordinary mouse: movement, buttons and wheel.
    mouse: VirtualDevice,
    /// Absolute position and buttons. It must have nothing else: with a wheel, the kernel takes it for
    /// a joystick (`joydev_dev_is_absolute_mouse`), and a game for a gamepad whose stick is always
    /// tilted and whose A button is the left click.
    pointer: VirtualDevice,
    /// The axis values sent last.
    axes: (i32, i32),
}

/// How the pointer gets to a place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Travel {
    /// By distances, as an ordinary mouse. Tried and found exact.
    Mouse,
    /// By jumping there, because the other way isn't exact here, or wasn't tried yet. It is tried this
    /// many more times: the user or the game can get in the way of one try.
    Jump { tries: u32, next: Option<Instant> },
}

static TRAVEL: Mutex<Travel> = Mutex::new(Travel::Jump { tries: 5, next: None });
/// Where the pointer is in the layout, while the macro moves it as a mouse. `None` = ask.
static PLACE: Mutex<Option<(f64, f64)>> = Mutex::new(None);
/// The game may have held the pointer in place during the last drag.
static DRAGGED: AtomicBool = AtomicBool::new(false);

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
            .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_X, range))?
            .with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode::ABS_Y, range))?
            .build()?;
        let mouse = VirtualDevice::builder()?
            .name(&format!("{DEVICE_PREFIX} mouse"))
            .input_id(id(3))
            .with_keys(&buttons)?
            .with_relative_axes(&AttributeSet::from_iter([
                RelativeAxisCode::REL_X,
                RelativeAxisCode::REL_Y,
                RelativeAxisCode::REL_WHEEL,
            ]))?
            .build()?;
        Ok(Devices { keyboard, mouse, pointer, axes: (0, 0) })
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
    if !moved_last() {
        return super::pointer().unwrap_or(last);
    }
    if DRAGGED.swap(false, Ordering::Relaxed)
        && let Some(screen) = super::capture::screen()
        && let Some((x, y)) = compositor().and_then(|c| c.pointer())
    {
        let at = screen.point_to_px(x, y);
        note_move(|_| at);
        return at;
    }
    last
}

/// Whether the macro moved the pointer last, not the user.
fn moved_last() -> bool {
    LAST_MOVE_MS.load(Ordering::Relaxed) > last_physical_input_ms()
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

fn jump(px: i32, py: i32) {
    if let Some(at) = axes_of(px, py) {
        with_devices(|d| d.point(at));
    }
}

/// Farthest the pointer can be from where the mouse was moved to and still count as there, in layout
/// units: the distances are whole units, and a compositor may round the position it tells.
const CLOSE: f64 = 1.6;

fn is_close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs().max((a.1 - b.1).abs()) <= CLOSE
}

/// Ask the compositor for the pointer until it is at `there`, which takes a moment after a movement.
/// Returns where it is in the end.
fn arrives(there: (f64, f64)) -> Option<(f64, f64)> {
    let end = Instant::now() + Duration::from_millis(80);
    loop {
        let at = compositor()?.pointer()?;
        if is_close(at, there) || Instant::now() >= end {
            return Some(at);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Move the mouse by the distance to `to`, given that the pointer is at `from`. Returns where it is
/// then: less than a unit from there.
fn travel(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = ((to.0 - from.0).round(), (to.1 - from.1).round());
    if (dx, dy) != (0.0, 0.0) {
        relative(dx as i32, dy as i32);
    }
    (from.0 + dx, from.1 + dy)
}

/// Move the pointer to a pixel as an ordinary mouse. With `check`, make sure that it got there.
/// Returns false if that doesn't work here.
fn move_as_mouse(px: i32, py: i32, check: bool) -> bool {
    let mut way = TRAVEL.lock();
    if let Travel::Jump { tries, next } = *way
        && (tries == 0 || next.is_some_and(|t| Instant::now() < t))
    {
        return false;
    }
    let (Some(screen), Some(c)) = (super::capture::screen(), compositor()) else { return false };
    let to = screen.to_layout(px, py);
    let known = if moved_last() && !DRAGGED.load(Ordering::Relaxed) { *PLACE.lock() } else { None };
    let Some(from) = known.or_else(|| c.pointer()) else {
        *way = Travel::Jump { tries: 0, next: None };
        return false;
    };
    if let Travel::Jump { tries, .. } = *way {
        // Too short a way tells nothing about acceleration.
        if is_close(from, (from.0 + (to.0 - from.0) / 20.0, from.1 + (to.1 - from.1) / 20.0)) {
            return false;
        }
        c.prepare_mouse(DEVICE_PREFIX);
        let there = travel(from, to);
        let at = arrives(there);
        let exact = at.is_some_and(|at| is_close(at, there));
        if exact {
            *way = Travel::Mouse;
            tracing::info!("moving the pointer as an ordinary mouse");
        } else {
            *way = Travel::Jump { tries: tries - 1, next: Some(Instant::now() + Duration::from_secs(20)) };
            tracing::warn!("the mouse went from {from:?} to {at:?} instead of {there:?}; jumping to places for now");
        }
        *PLACE.lock() = Some(there);
        return exact;
    }
    let mut there = travel(from, to);
    if check {
        let mut at = arrives(there);
        if let Some(wrong) = at.filter(|at| !is_close(*at, there)) {
            there = travel(wrong, to);
            at = arrives(there);
        }
        if let Some(wrong) = at.filter(|at| !is_close(*at, there)) {
            warn_held(wrong, there);
            there = wrong;
        }
    }
    *PLACE.lock() = Some(there);
    true
}

/// A click is about to go to the wrong place. At most one message per minute.
fn warn_held(at: (f64, f64), wanted: (f64, f64)) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock();
    if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
        *last = Some(Instant::now());
        tracing::warn!(
            "the mouse pointer stays at {at:?} instead of going to {wanted:?}: the game holds it (first person or \
             Shift Lock), or something else moves it"
        );
    }
}

pub fn move_abs(px: i32, py: i32) {
    if !move_as_mouse(px, py, false) {
        jump(px, py);
    }
    DRAGGED.store(false, Ordering::Relaxed);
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
    DRAGGED.store(true, Ordering::Relaxed);
}

/// A step sideways that doesn't count as moving the pointer (see `display::pointer_on`).
pub fn nudge(dx: i32) {
    relative(dx, 0);
}

pub fn button(right: bool, down: bool, at: Option<(i32, i32)>) {
    /// Which device holds the left and the right button: it has to let go of it too.
    static HELD_BY_MOUSE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

    if let Some((x, y)) = at {
        if !move_as_mouse(x, y, down) {
            jump(x, y);
        }
        DRAGGED.store(false, Ordering::Relaxed);
        note_move(|_| (x, y));
    }
    let key = if right { KeyCode::BTN_RIGHT } else { KeyCode::BTN_LEFT };
    let by_mouse = if down {
        let by_mouse = *TRAVEL.lock() == Travel::Mouse;
        HELD_BY_MOUSE[right as usize].store(by_mouse, Ordering::Relaxed);
        by_mouse
    } else {
        HELD_BY_MOUSE[right as usize].load(Ordering::Relaxed)
    };
    with_devices(|d| {
        let device = if by_mouse { &mut d.mouse } else { &mut d.pointer };
        device.emit(&[key_event(key.0, down)])
    });
}

pub fn wheel(up: bool) {
    let value = if up { 1 } else { -1 };
    with_devices(|d| d.mouse.emit(&[InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_WHEEL.0, value)]));
}
