//! Hotkeys and physical-input tracking with XInput2 raw events.
//!
//! Raw events are delivered for every key, button and pointer movement whichever window has the
//! focus, on a connection of their own that this thread blocks on, so a key is timestamped the
//! moment the server reports it. What the macro injects comes from the server's "XTEST" devices
//! and is ignored.
//!
//! The hotkeys are watched, not grabbed: the key still reaches the focused window. The default
//! F-keys do nothing in Roblox.

use std::collections::HashSet;
use std::sync::Arc;

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceId, XIEventMask};

use super::x::{X, connect};
use crate::config::HotkeyConfig;
use crate::platform::keys::vk_from_x11_keysym;
use crate::platform::listener::{ListenerEvent, forward_key, note_physical_input};
use crate::platform::unix::hotkeys;

/// `XIAllDevices` / `XIAllMasterDevices`.
const ALL_DEVICES: DeviceId = 0;
const ALL_MASTER_DEVICES: DeviceId = 1;

pub struct Backend {
    hotkeys: Arc<Mutex<HotkeyConfig>>,
    errors: Arc<Mutex<Vec<String>>>,
    /// Problems with the display itself, kept apart so a rebind doesn't lose them.
    env_errors: Arc<Mutex<Vec<String>>>,
}

/// Ids of the devices XTest injects through ("Virtual core XTEST pointer" / "... keyboard").
pub(super) fn xtest_devices(x: &X) -> HashSet<DeviceId> {
    let Some(reply) = x.conn.xinput_xi_query_device(ALL_DEVICES).ok().and_then(|c| c.reply().ok()) else {
        return HashSet::new();
    };
    reply.infos.iter().filter(|d| String::from_utf8_lossy(&d.name).contains("XTEST")).map(|d| d.deviceid).collect()
}

pub(super) fn select_raw_events(x: &X) -> Result<(), String> {
    let version =
        x.conn.xinput_xi_query_version(2, 1).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    if version.major_version < 2 {
        return Err("the X server has no XInput 2".into());
    }
    let mask = XIEventMask::RAW_KEY_PRESS
        | XIEventMask::RAW_KEY_RELEASE
        | XIEventMask::RAW_BUTTON_PRESS
        | XIEventMask::RAW_MOTION;
    let masks = [xinput::EventMask { deviceid: ALL_MASTER_DEVICES, mask: vec![mask] }];
    x.conn.xinput_xi_select_events(x.root, &masks).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())?;
    x.conn.flush().map_err(|e| e.to_string())
}

/// The listening loop. `injected` holds the device ids whose events are the macro's own.
pub(super) fn run(x: X, hotkeys: Arc<Mutex<HotkeyConfig>>, ev_tx: Sender<ListenerEvent>, injected: HashSet<DeviceId>) {
    let from_macro = |device: DeviceId, source: DeviceId| injected.contains(&device) || injected.contains(&source);
    // Keys currently held, to tell a press from the auto-repeat of a held key.
    let mut down: HashSet<u32> = HashSet::new();
    loop {
        let event = match x.conn.wait_for_event() {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("X11 listener stopped: {e}");
                return;
            }
        };
        match event {
            Event::XinputRawKeyPress(e) => {
                if from_macro(e.deviceid, e.sourceid) {
                    continue;
                }
                note_physical_input();
                let Some(vk) = x.with_keymap(|k| k.keysym(e.detail as u8)).and_then(vk_from_x11_keysym) else {
                    continue;
                };
                forward_key(vk, true);
                if down.insert(e.detail)
                    && let Some(ev) = hotkeys::event_for(&hotkeys.lock(), vk)
                {
                    let _ = ev_tx.send(ev);
                }
            }
            Event::XinputRawKeyRelease(e) => {
                if from_macro(e.deviceid, e.sourceid) {
                    continue;
                }
                note_physical_input();
                down.remove(&e.detail);
                if let Some(vk) = x.with_keymap(|k| k.keysym(e.detail as u8)).and_then(vk_from_x11_keysym) {
                    forward_key(vk, false);
                }
            }
            Event::XinputRawButtonPress(e) | Event::XinputRawMotion(e) if !from_macro(e.deviceid, e.sourceid) => {
                note_physical_input();
            }
            _ => {}
        }
    }
}

impl Backend {
    pub fn spawn(
        hotkeys: Arc<Mutex<HotkeyConfig>>,
        errors: Arc<Mutex<Vec<String>>>,
        ev_tx: Sender<ListenerEvent>,
    ) -> Backend {
        let env_errors = Arc::new(Mutex::new(Vec::new()));
        let backend = Backend { hotkeys: hotkeys.clone(), errors, env_errors: env_errors.clone() };
        // Connect here, not on the thread, so the problems are known before the first rebind.
        match connect().and_then(|x| select_raw_events(&x).map(|()| x)) {
            Ok(x) => {
                let injected = xtest_devices(&x);
                std::thread::Builder::new()
                    .name("listener".into())
                    .spawn(move || run(x, hotkeys, ev_tx, injected))
                    .expect("spawn listener thread");
            }
            Err(e) => env_errors.lock().push(format!(
                "No X11 display ({e}): hotkeys, clicking and screen reading need an X11 session or XWayland."
            )),
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            env_errors.lock().push(
                "This is a Wayland session: the macro only sees and controls X11 windows there, and the hotkeys \
                 only work while one has the focus. Log in to an X11 (Xorg) session for full support."
                    .into(),
            );
        }
        backend.rebind();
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
