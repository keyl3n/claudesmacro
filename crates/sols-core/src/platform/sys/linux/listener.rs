//! Hotkeys and physical-input tracking: XInput2 raw events, or the input devices on Wayland.

use std::sync::Arc;

use crossbeam_channel::Sender;
use parking_lot::Mutex;

use crate::config::HotkeyConfig;
use crate::platform::listener::ListenerEvent;
use crate::platform::unix::hotkeys;

pub struct Backend {
    hotkeys: Arc<Mutex<HotkeyConfig>>,
    errors: Arc<Mutex<Vec<String>>>,
    /// Problems with the display itself, kept apart so a rebind doesn't lose them.
    env_errors: Vec<String>,
}

impl Backend {
    pub fn spawn(
        hotkeys: Arc<Mutex<HotkeyConfig>>,
        errors: Arc<Mutex<Vec<String>>>,
        ev_tx: Sender<ListenerEvent>,
    ) -> Backend {
        let env_errors = if super::is_wayland() {
            // What is missing there can be fixed while the macro runs: see `wayland::steps`.
            super::wayland::start(hotkeys.clone(), ev_tx);
            Vec::new()
        } else {
            super::x11::listener::spawn(hotkeys.clone(), ev_tx).err().into_iter().collect()
        };
        let backend = Backend { hotkeys, errors, env_errors };
        backend.rebind();
        backend
    }

    /// The hotkey configuration changed. The keys are looked up on every press, so only the list
    /// of problems has to be rebuilt.
    pub fn rebind(&self) {
        let mut all = self.env_errors.clone();
        all.extend(hotkeys::unknown_names(&self.hotkeys.lock()));
        *self.errors.lock() = all;
    }
}
