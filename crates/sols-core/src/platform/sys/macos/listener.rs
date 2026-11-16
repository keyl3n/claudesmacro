//! Hotkeys and physical-input tracking with a listen-only Quartz event tap (needs the Input
//! Monitoring permission).
//!
//! The tap sees every key and mouse event of the login session on a thread of its own, so a key
//! is timestamped the moment macOS delivers it. Events the macro posted itself carry
//! [`input::MAGIC`] and are ignored.
//!
//! The hotkeys are watched, not taken: the key still reaches the focused app. On a Mac keyboard
//! the F-keys are media keys unless Fn is held (or "Use F1, F2, etc. keys as standard function
//! keys" is on in System Settings > Keyboard).

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

use core_foundation::base::TCFType;
use core_foundation::mach_port::CFMachPortRef;
use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    EventField,
};
use crossbeam_channel::Sender;
use parking_lot::Mutex;

use super::input;
use crate::config::HotkeyConfig;
use crate::platform::keys::vk_from_mac_keycode;
use crate::platform::listener::{ListenerEvent, forward_key, note_physical_input};
use crate::platform::unix::hotkeys;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
}

/// The tap's mach port, so the callback can switch the tap back on when macOS disables it.
static TAP_PORT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub struct Backend {
    hotkeys: Arc<Mutex<HotkeyConfig>>,
    errors: Arc<Mutex<Vec<String>>>,
    /// Missing permissions, kept apart so a rebind doesn't lose them.
    env_errors: Arc<Mutex<Vec<String>>>,
}

/// Is a modifier key down after a flags-changed event for it? (With both Shift keys held,
/// releasing one still reads as down; the other key's release corrects it.)
fn modifier_down(vk: u16, flags: CGEventFlags) -> bool {
    let flag = match vk {
        0x10 | 0xA0 | 0xA1 => CGEventFlags::CGEventFlagShift,
        0x11 | 0xA2 | 0xA3 => CGEventFlags::CGEventFlagControl,
        0x12 | 0xA4 | 0xA5 => CGEventFlags::CGEventFlagAlternate,
        _ => CGEventFlags::CGEventFlagCommand,
    };
    flags.contains(flag)
}

fn on_event(kind: CGEventType, event: &CGEvent, hotkeys: &Mutex<HotkeyConfig>, ev_tx: &Sender<ListenerEvent>) {
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        let port = TAP_PORT.load(Ordering::SeqCst);
        if !port.is_null() {
            unsafe { CGEventTapEnable(port as CFMachPortRef, true) };
        }
        return;
    }
    if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == input::MAGIC {
        return;
    }
    note_physical_input();
    let key = || vk_from_mac_keycode(event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16);
    match kind {
        CGEventType::KeyDown => {
            let Some(vk) = key() else { return };
            forward_key(vk, true);
            let repeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
            if !repeat && let Some(ev) = hotkeys::event_for(&hotkeys.lock(), vk) {
                let _ = ev_tx.send(ev);
            }
        }
        CGEventType::KeyUp => {
            if let Some(vk) = key() {
                forward_key(vk, false);
            }
        }
        CGEventType::FlagsChanged => {
            if let Some(vk) = key() {
                forward_key(vk, modifier_down(vk, event.get_flags()));
            }
        }
        _ => {}
    }
}

fn run(hotkeys: Arc<Mutex<HotkeyConfig>>, ev_tx: Sender<ListenerEvent>, env_errors: Arc<Mutex<Vec<String>>>) {
    let events = vec![
        CGEventType::KeyDown,
        CGEventType::KeyUp,
        CGEventType::FlagsChanged,
        CGEventType::MouseMoved,
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
        CGEventType::LeftMouseDragged,
        CGEventType::RightMouseDragged,
        CGEventType::ScrollWheel,
    ];
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        events,
        move |_proxy, kind, event| {
            on_event(kind, event, &hotkeys, &ev_tx);
            None
        },
    );
    let Ok(tap) = tap else {
        env_errors.lock().push(
            "Could not watch the keyboard (hotkeys, path recording and waiting for you to stop typing are off). \
             Allow ClaudesMacro under System Settings > Privacy & Security > Input Monitoring, then restart it."
                .into(),
        );
        return;
    };
    let Ok(source) = tap.mach_port.create_runloop_source(0) else { return };
    TAP_PORT.store(tap.mach_port.as_concrete_TypeRef() as *mut c_void, Ordering::SeqCst);
    unsafe {
        CFRunLoop::get_current().add_source(&source, kCFRunLoopCommonModes);
    }
    tap.enable();
    // Runs until the process ends; the tap and its callback live on this stack frame.
    CFRunLoop::run_current();
}

impl Backend {
    pub fn spawn(
        hotkeys: Arc<Mutex<HotkeyConfig>>,
        errors: Arc<Mutex<Vec<String>>>,
        ev_tx: Sender<ListenerEvent>,
    ) -> Backend {
        let env_errors = Arc::new(Mutex::new(super::permission_problems()));
        let backend = Backend { hotkeys: hotkeys.clone(), errors: errors.clone(), env_errors: env_errors.clone() };
        backend.rebind();
        std::thread::Builder::new()
            .name("listener".into())
            .spawn(move || {
                run(hotkeys.clone(), ev_tx, env_errors.clone());
                // Only reached when the tap could not be created: show why.
                let mut all = env_errors.lock().clone();
                all.dedup();
                all.extend(hotkeys::unknown_names(&hotkeys.lock()));
                *errors.lock() = all;
            })
            .expect("spawn listener thread");
        backend
    }

    /// The hotkey configuration changed. The keys are looked up on every press, so only the list
    /// of problems has to be rebuilt.
    pub fn rebind(&self) {
        let mut all = self.env_errors.lock().clone();
        all.extend(hotkeys::unknown_names(&self.hotkeys.lock()));
        *self.errors.lock() = all;
    }
}
