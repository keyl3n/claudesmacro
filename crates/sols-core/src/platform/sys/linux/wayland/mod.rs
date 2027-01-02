//! Wayland backend. A Wayland program can't see the screen, other windows or the keyboard, nor send
//! input to anyone, so each part takes its own way around the compositor:
//! - capture: the monitor is shared with the macro through the desktop's own dialog (`portal`), and
//!   its picture arrives through PipeWire (`pipewire`).
//! - input: virtual input devices, which the kernel presents as hardware.
//! - listener: the hotkeys are read from the keyboards themselves.
//! - window: every compositor has its own way to ask for windows (`compositor`).
//!
//! The first needs the user's permission in a dialog, input and listener need a udev rule
//! (`access`), and GNOME needs an extension: [`steps`] says what is still missing.
//!
//! Coordinates are the pixels of the shared monitor (`geometry`).

pub mod access;
pub mod capture;
pub mod compositor;
mod display;
mod geometry;
pub mod input;
mod listener;
mod pipewire;
mod portal;
#[cfg(test)]
mod tests;
pub mod window;
mod xkb;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use zbus::blocking::Connection;

use crate::config::HotkeyConfig;
use crate::platform::listener::ListenerEvent;
use crate::platform::setup::{SetupAction, SetupStep};
use compositor::gnome::{self, Extension};

static STEPS: Mutex<Vec<SetupStep>> = Mutex::new(Vec::new());

/// A connection that's opened when it's first needed. If that fails it's tried again later: a macro that starts
/// with the session can be faster than what it connects to.
struct Lazy<T: 'static> {
    conn: Mutex<(Option<&'static T>, Option<Instant>)>,
}

impl<T> Lazy<T> {
    const fn new() -> Self {
        Self { conn: Mutex::new((None, None)) }
    }

    fn get(&self, what: &str, open: impl FnOnce() -> Result<T, String>) -> Option<&'static T> {
        let mut conn = self.conn.lock();
        let (open_already, failed) = &mut *conn;
        if open_already.is_some() || failed.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return *open_already;
        }
        match open() {
            Ok(c) => *open_already = Some(Box::leak(Box::new(c))),
            Err(e) => {
                if failed.is_none() {
                    tracing::warn!("{what}: {e}");
                }
                *failed = Some(Instant::now());
            }
        }
        *open_already
    }
}

/// The session bus.
fn bus() -> Option<&'static Connection> {
    static BUS: Lazy<Connection> = Lazy::new();
    BUS.get("the session bus", || {
        zbus::blocking::connection::Builder::session()
            .map(|b| b.method_timeout(Duration::from_secs(10)))
            .and_then(|b| b.build())
            .map_err(|e| e.to_string())
    })
}

fn has_bus_name(name: &str) -> bool {
    let has = |conn| {
        let bus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
        bus.name_has_owner(name.try_into().ok()?).ok()
    };
    bus().and_then(has).unwrap_or(false)
}

/// Where the pointer is on the shared monitor.
fn pointer() -> Option<(i32, i32)> {
    let screen = capture::screen()?;
    let (x, y) = match compositor::compositor().and_then(|c| c.pointer()) {
        Some(at) => at,
        None => {
            let (x, y) = display::pointer_on(&capture::output()?, input::nudge)?;
            (screen.area.x + x, screen.area.y + y)
        }
    };
    Some(screen.point_to_px(x, y))
}

/// Start the listener, ask for the screen, and keep an eye on what is missing.
pub fn start(hotkeys: Arc<Mutex<HotkeyConfig>>, ev_tx: Sender<ListenerEvent>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new().name(name.into()).spawn(f).expect("spawn a Wayland thread");
        };
        spawn("listener", Box::new(move || listener::run(hotkeys, ev_tx)));
        spawn("screen-share", Box::new(|| drop(capture::start(false))));
        spawn(
            "wayland-setup",
            Box::new(|| {
                loop {
                    if capture::check_lost() {
                        // On its own thread, because it can take minutes.
                        let _ = std::thread::Builder::new().name("screen-share".into()).spawn(capture::get_back);
                    }
                    let steps = missing();
                    let changed = *STEPS.lock() != steps;
                    if changed {
                        for s in &steps {
                            tracing::warn!("{}", s.text);
                        }
                        *STEPS.lock() = steps;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }),
        );
    });
}

/// What the user still has to allow or install.
pub fn steps() -> Vec<SetupStep> {
    STEPS.lock().clone()
}

fn missing() -> Vec<SetupStep> {
    let mut steps = Vec::new();
    let mut step = |text: String, action: Option<SetupAction>| steps.push(SetupStep { text, action });

    let input = input::open();
    if input.is_err() || listener::is_denied() {
        let text = if access::is_installed() {
            "The macro still can't use the keyboard and mouse. Restart the computer to apply the permission."
        } else {
            "On Wayland the macro needs permission to press keys, move the mouse and notice its hotkeys. It asks for \
             your password once. Every other program you run can then do the same, as it always can on X11."
        };
        step(text.into(), Some(SetupAction::AllowInput));
    }
    match compositor::compositor() {
        None => step(
            format!(
                "The macro can't work with windows on this desktop ({}). It supports KDE Plasma, GNOME, Hyprland, sway \
                 and most smaller ones. An X11 session works too.",
                compositor::desktop()
            ),
            None,
        ),
        Some(c) if c.name() == compositor::GNOME => match gnome::extension() {
            Extension::Running => {}
            Extension::NeedsLogin => {
                step("The GNOME extension is installed. Log out and back in to start it.".into(), None)
            }
            Extension::Broken(why) => step(
                format!(
                    "GNOME couldn't start the macro's extension, probably because this version of GNOME is newer than the \
                     macro. Look for an update of the macro. ({why})"
                ),
                None,
            ),
            Extension::Missing => step(
                "GNOME doesn't tell programs where windows are. A small extension lets the macro find the Roblox \
                 window (and no other)."
                    .into(),
                Some(SetupAction::InstallExtension),
            ),
        },
        Some(_) => {}
    }
    if let Some(problem) = capture::problem() {
        step(problem, Some(SetupAction::ShareScreen));
    } else if let Some((problem, action)) = window::problem() {
        step(problem.into(), action);
    }
    steps
}

/// Do a step. Blocks while the system asks the user; returns what to tell them.
pub fn run_step(action: SetupAction) -> Result<String, String> {
    match action {
        SetupAction::AllowInput => {
            match super::elevate::run_self_elevated("--input-access apply") {
                Ok(0) => {}
                Ok(code) => return Err(format!("The permission could not be set up (exit code {code}).")),
                Err(e) => return Err(format!("The permission could not be set up: {e}")),
            }
            // The new permissions take a moment, and so does the search for keyboards.
            for _ in 0..30 {
                if input::open().is_ok() && !listener::is_denied() {
                    return Ok("The macro can use the keyboard and mouse now.".into());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Ok("The permission is set up. Restart the computer to apply it.".into())
        }
        SetupAction::ShareScreen => capture::start(true).map(|()| "The macro can see the screen now.".into()),
        SetupAction::InstallExtension => {
            gnome::install_extension()?;
            Ok("The extension is installed. Log out and back in to start it.".into())
        }
    }
}
