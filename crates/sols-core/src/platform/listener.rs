//! Global hotkeys and physical-input tracking.
//!
//! One background thread per system does the listening (see `sys::listener`):
//! - Hotkeys: start / pause / stop / pick / record-stop.
//! - The time of the last *physical* keyboard or mouse input (what the macro injects is ignored),
//!   so the macro can wait until the user's hands are off.
//! - While a path is being recorded, physical key events are forwarded with a high-resolution
//!   timestamp taken the moment the key changed.

use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;

use super::sys;
use crate::config::HotkeyConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerEvent {
    Start,
    Pause,
    Stop,
    /// Calibration pick: cursor position when the pick hotkey was pressed.
    Pick {
        x: i32,
        y: i32,
    },
    RecordStop,
}

/// A physical key event captured while recording.
#[derive(Clone, Copy, Debug)]
pub struct RawKey {
    pub vk: u16,
    pub down: bool,
    /// When the listener saw the key (high-resolution clock).
    pub at: Instant,
}

static LAST_PHYSICAL_MS: AtomicU64 = AtomicU64::new(0);
static RECORDING: AtomicBool = AtomicBool::new(false);
static KEY_TX: OnceLock<Sender<RawKey>> = OnceLock::new();

/// Milliseconds since the Unix epoch of the user's last physical keyboard/mouse input (0 = none).
pub fn last_physical_input_ms() -> u64 {
    LAST_PHYSICAL_MS.load(Ordering::Relaxed)
}

/// Seconds since the user's last physical input (large if never).
pub fn secs_since_user_input() -> f64 {
    let last = last_physical_input_ms();
    if last == 0 {
        return f64::MAX;
    }
    crate::util::unix_now_ms().saturating_sub(last) as f64 / 1000.0
}

/// Backend: the user touched the keyboard or mouse just now.
pub(crate) fn note_physical_input() {
    LAST_PHYSICAL_MS.store(crate::util::unix_now_ms(), Ordering::Relaxed);
}

/// Backend: a physical key changed. Forwarded only while a path is being recorded.
pub(crate) fn forward_key(vk: u16, down: bool) {
    if RECORDING.load(Ordering::Relaxed) {
        let at = Instant::now();
        if let Some(tx) = KEY_TX.get() {
            let _ = tx.try_send(RawKey { vk, down, at });
        }
    }
}

/// The hotkeys with their ids (1..=5), in the order the backends register them.
pub(crate) fn hotkey_slots(cfg: &HotkeyConfig) -> [(i32, &String); 5] {
    [(1, &cfg.start), (2, &cfg.pause), (3, &cfg.stop), (4, &cfg.pick), (5, &cfg.record_stop)]
}

/// The event for a hotkey id from [`hotkey_slots`].
pub(crate) fn hotkey_event(id: i32) -> Option<ListenerEvent> {
    match id {
        1 => Some(ListenerEvent::Start),
        2 => Some(ListenerEvent::Pause),
        3 => Some(ListenerEvent::Stop),
        4 => {
            let (x, y) = crate::platform::input::cursor_pos();
            Some(ListenerEvent::Pick { x, y })
        }
        5 => Some(ListenerEvent::RecordStop),
        _ => None,
    }
}

pub struct Listener {
    hotkeys: Arc<Mutex<HotkeyConfig>>,
    backend: sys::listener::Backend,
    pub events: Receiver<ListenerEvent>,
    pub keys: Receiver<RawKey>,
    /// Problems to show the user: hotkeys that could not be registered, missing permissions.
    pub errors: Arc<Mutex<Vec<String>>>,
}

impl Listener {
    pub fn start(hotkeys: HotkeyConfig) -> Listener {
        let (ev_tx, ev_rx) = unbounded();
        let (key_tx, key_rx) = unbounded();
        let _ = KEY_TX.set(key_tx);
        let hotkeys = Arc::new(Mutex::new(hotkeys));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let backend = sys::listener::Backend::spawn(hotkeys.clone(), errors.clone(), ev_tx);
        Listener { hotkeys, backend, events: ev_rx, keys: key_rx, errors }
    }

    pub fn rebind(&self, hotkeys: HotkeyConfig) {
        *self.hotkeys.lock() = hotkeys;
        self.backend.rebind();
    }

    /// Start/stop forwarding physical key events (path recording). Clears stale events on start.
    pub fn set_recording(&self, on: bool) {
        if on {
            while self.keys.try_recv().is_ok() {}
        }
        RECORDING.store(on, Ordering::SeqCst);
    }
}
