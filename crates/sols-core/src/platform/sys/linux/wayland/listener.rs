//! Hotkeys and physical-input tracking, read from the input devices themselves
//! (`/dev/input/event*`): a Wayland client only sees keys while it has the focus.
//!
//! The hotkeys are watched, not grabbed: the key still reaches the focused window.

use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use evdev::{Device, EventSummary, KeyCode};
use parking_lot::Mutex;

use super::display::display;
use super::input::DEVICE_PREFIX;
use crate::config::HotkeyConfig;
use crate::platform::keys::vk_from_x11_keysym;
use crate::platform::listener::{ListenerEvent, forward_key, note_physical_input};
use crate::platform::sys::keymap::EVDEV_OFFSET;
use crate::platform::unix::hotkeys;

/// How often to look for devices that were plugged in, or that the user gave access to.
const RESCAN: Duration = Duration::from_secs(2);

static HAS_KEYBOARD: AtomicBool = AtomicBool::new(false);
static IS_DENIED: AtomicBool = AtomicBool::new(false);

/// Is a keyboard listened to?
#[cfg(test)]
pub fn has_keyboard() -> bool {
    HAS_KEYBOARD.load(Ordering::Relaxed)
}

/// Are there no hotkeys because the macro may not read the input devices? Not known, and so false,
/// before the first look at them.
pub fn is_denied() -> bool {
    IS_DENIED.load(Ordering::Relaxed)
}

fn is_keyboard(d: &Device) -> bool {
    d.supported_keys().is_some_and(|k| k.contains(KeyCode::KEY_A) && k.contains(KeyCode::KEY_ENTER))
}

/// Mice and touchpads. Game controllers, lid switches and the like say nothing about the user's
/// hands being on the mouse or keyboard.
fn is_pointer(d: &Device) -> bool {
    d.supported_keys().is_some_and(|k| k.contains(KeyCode::BTN_LEFT) || k.contains(KeyCode::BTN_TOUCH))
}

#[derive(Default)]
struct Devices {
    open: HashMap<PathBuf, Device>,
}

impl Devices {
    fn scan(&mut self) {
        let Ok(dir) = std::fs::read_dir("/dev/input") else { return };
        let mut denied = false;
        for path in dir.flatten().map(|e| e.path()) {
            let is_event = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event"));
            if is_event && !self.open.contains_key(&path) {
                denied |= self.add(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
            }
        }
        let keyboard = self.open.values().any(is_keyboard);
        HAS_KEYBOARD.store(keyboard, Ordering::Relaxed);
        IS_DENIED.store(denied && !keyboard, Ordering::Relaxed);
    }

    fn add(&mut self, path: &Path) -> std::io::Result<()> {
        let device = Device::open(path)?;
        let own = device.name().is_some_and(|n| n.starts_with(DEVICE_PREFIX));
        if !own && (is_keyboard(&device) || is_pointer(&device)) && device.set_nonblocking(true).is_ok() {
            self.open.insert(path.to_path_buf(), device);
        }
        Ok(())
    }
}

/// The listening loop.
pub(super) fn run(hotkeys: Arc<Mutex<HotkeyConfig>>, ev_tx: Sender<ListenerEvent>) {
    let mut devices = Devices::default();
    let mut scanned: Option<Instant> = None;
    loop {
        if scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
            devices.scan();
            scanned = Some(Instant::now());
        }
        let mut fds: Vec<libc::pollfd> = Vec::with_capacity(devices.open.len());
        let mut paths = Vec::with_capacity(devices.open.len());
        for (path, d) in &devices.open {
            fds.push(libc::pollfd { fd: d.as_raw_fd(), events: libc::POLLIN, revents: 0 });
            paths.push(path.clone());
        }
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, RESCAN.as_millis() as i32) };
        if ready <= 0 {
            continue;
        }
        for (path, fd) in paths.iter().zip(&fds) {
            if fd.revents == 0 {
                continue;
            }
            let Some(device) = devices.open.get_mut(path) else { continue };
            let events = device.fetch_events().map(|events| events.collect::<Vec<_>>());
            let events = match events {
                Ok(events) => events,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(_) => {
                    // Unplugged, or the access was taken away.
                    devices.open.remove(path);
                    scanned = None;
                    continue;
                }
            };
            for event in events {
                match event.destructure() {
                    EventSummary::Key(_, key, value) => {
                        note_physical_input();
                        on_key(&hotkeys, &ev_tx, key.0, value);
                    }
                    EventSummary::RelativeAxis(..) | EventSummary::AbsoluteAxis(..) => note_physical_input(),
                    _ => {}
                }
            }
        }
    }
}

/// `value`: 1 = pressed, 0 = released, 2 = the auto-repeat of a held key.
fn on_key(hotkeys: &Mutex<HotkeyConfig>, ev_tx: &Sender<ListenerEvent>, code: u16, value: i32) {
    if value == 2 {
        return;
    }
    // Buttons have codes far above the keyboard's.
    let Some(keycode) = u8::try_from(code).ok().and_then(|c| c.checked_add(EVDEV_OFFSET)) else { return };
    let sym = display().and_then(|d| d.with_keymap(|k| k.keysym(keycode)));
    let Some(vk) = sym.and_then(vk_from_x11_keysym) else { return };
    let down = value == 1;
    forward_key(vk, down);
    if down {
        let event = hotkeys::event_for(&hotkeys.lock(), vk);
        if let Some(event) = event {
            let _ = ev_tx.send(event);
        }
    }
}
