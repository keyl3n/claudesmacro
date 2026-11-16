//! X11 backend for the Sober client.

pub mod capture;
pub mod input;
pub mod listener;
pub mod window;
mod x;

pub use super::unix::{elevate, ocr, process, single_instance};

use anyhow::{Context, Result, bail};
use std::process::{Command, Stdio};

/// Open a URL / deep link with its registered handler (Sober registers `roblox://`). If the
/// desktop has no working handler, the link is handed to Sober directly.
pub fn open_url(url: &str) -> Result<()> {
    let opened = Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if opened.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    if !url.to_lowercase().starts_with("roblox") {
        bail!("xdg-open could not open {url}");
    }
    // `flatpak run` stays alive as long as Sober does: a thread waits for it, so the finished
    // process doesn't linger as a zombie.
    let mut child = Command::new("flatpak")
        .args(["run", crate::roblox::SOBER_APP_ID, url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("neither xdg-open nor flatpak could open the link")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt, CreateWindowAux, EventMask, KeyButMask, PropMode, WindowClass,
    };
    use x11rb::wrapper::ConnectionExt as _;

    use super::{capture, listener, window, x};
    use crate::config::HotkeyConfig;
    use crate::config::calibration::Rect;
    use crate::platform::input;
    use crate::platform::keys::vk_from_name;
    use crate::platform::listener::ListenerEvent;

    /// Wait for an event on `conn` that `pick` accepts.
    fn wait_for<T>(conn: &impl Connection, mut pick: impl FnMut(Event) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            match conn.poll_for_event().unwrap() {
                Some(ev) => {
                    if let Some(found) = pick(ev) {
                        return Some(found);
                    }
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        None
    }

    /// The whole X11 backend against a real X server: a stand-in "Sober" window is found,
    /// focused, captured, clicked and typed into, and the listener sees the keys.
    ///
    /// It moves the mouse and presses keys, so it only runs when asked for, on a display nobody
    /// is using:
    /// `Xvfb :99 -screen 0 1280x800x24 & openbox & DISPLAY=:99 cargo test x11_end_to_end -- --ignored`
    #[test]
    #[ignore = "moves the mouse and presses keys; run it under Xvfb"]
    fn x11_end_to_end() {
        let shared = x::x().expect("an X11 display (set DISPLAY)");

        // A red 400x300 window with Sober's class, on a connection of its own (as another
        // program's window would be).
        let (conn, screen_num) = x11rb::connect(None).unwrap();
        let screen = &conn.setup().roots[screen_num];
        let win = conn.generate_id().unwrap();
        let aux = CreateWindowAux::new()
            .background_pixel(0x00FF_0000)
            .event_mask(EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::EXPOSURE);
        conn.create_window(0, win, screen.root, 200, 150, 400, 300, 0, WindowClass::INPUT_OUTPUT, 0, &aux).unwrap();
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"sober\0Sober\0").unwrap();
        conn.map_window(win).unwrap();
        conn.flush().unwrap();
        assert!(wait_for(&conn, |e| matches!(e, Event::Expose(_)).then_some(())).is_some(), "window never shown");

        // Discovery and geometry.
        let found = window::find_roblox_window().expect("the Sober window");
        assert!(found.is_valid());
        let client = found.client_rect().expect("client rect");
        assert_eq!((client.w, client.h), (400, 300));
        let monitor = found.monitor_rect().expect("monitor rect");
        assert!(monitor.contains(client.center().0, client.center().1), "{monitor:?} holds {client:?}");
        assert!(!found.is_minimized());

        // Focus (needs a window manager for _NET_ACTIVE_WINDOW; falls back to SetInputFocus).
        assert!(found.focus(), "could not focus the window");
        assert!(found.is_foreground());

        // Capture: the window is red; a grab that hangs off the screen is padded with black.
        let frame = capture::grab(client).expect("capture");
        assert_eq!(frame.bgra.len(), 400 * 300 * 4);
        let (cx, cy) = client.center();
        assert_eq!(frame.pixel(cx, cy), Some([255, 0, 0]));
        assert_eq!(frame.count_color([255, 0, 0], 0), 400 * 300);
        let edge = capture::grab(Rect::new(-5, -5, 10, 10)).expect("capture at the screen corner");
        assert_eq!(edge.local(0, 0), Some([0, 0, 0]));
        assert_eq!(edge.bgra.len(), 10 * 10 * 4);
        assert!(capture::grab(Rect::new(-50, -50, 10, 10)).is_none());

        // Mouse: the cursor goes where it is sent, and the window gets the click there.
        input::move_to(cx + 30, cy + 20);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(input::cursor_pos(), (cx + 30, cy + 20));
        input::click(cx, cy, Duration::from_millis(40));
        let click = wait_for(&conn, |e| match e {
            Event::ButtonPress(b) => Some((b.detail, b.root_x as i32, b.root_y as i32)),
            _ => None,
        });
        assert_eq!(click, Some((1, cx, cy)));
        assert_eq!(input::cursor_pos(), (cx, cy));
        input::scroll(-1, Duration::from_millis(10));
        let wheel = wait_for(&conn, |e| match e {
            Event::ButtonPress(b) => Some(b.detail),
            _ => None,
        });
        assert_eq!(wheel, Some(5));
        // A right-drag moves the pointer by the relative amount.
        input::right_drag(cx, cy, 40, -25, 5);
        assert_eq!(input::cursor_pos(), (cx + 40, cy - 25));

        // Keyboard: the focused window gets the key that carries the right symbol.
        let keysym_of = |keycode: u8| shared.with_keymap(|k| k.keysym(keycode));
        input::tap(vk_from_name("w").unwrap(), Duration::from_millis(30));
        let key = wait_for(&conn, |e| match e {
            Event::KeyPress(k) => Some(k.detail),
            _ => None,
        });
        assert_eq!(key.and_then(keysym_of), Some('w' as u32));
        // "A" is typed as Shift+a, "5" without Shift.
        input::type_text("A5", Duration::from_millis(10));
        let mut typed = Vec::new();
        while typed.len() < 2 {
            let Some(k) = wait_for(&conn, |e| match e {
                Event::KeyPress(k) => Some(k),
                _ => None,
            }) else {
                break;
            };
            if keysym_of(k.detail) != Some(0xFFE1) {
                typed.push((keysym_of(k.detail), k.state.contains(KeyButMask::SHIFT)));
            }
        }
        assert_eq!(typed, vec![(Some('a' as u32), true), (Some('5' as u32), false)]);

        // Listener: what the macro injects is ignored...
        let hotkeys = Arc::new(Mutex::new(HotkeyConfig::default()));
        let spawn_listener = |ignore_injected: bool| {
            let lx = x::connect().unwrap();
            listener::select_raw_events(&lx).expect("XInput2 raw events");
            let injected = if ignore_injected { listener::xtest_devices(&lx) } else { HashSet::new() };
            assert!(!ignore_injected || !injected.is_empty(), "no XTEST devices found");
            let (tx, rx) = crossbeam_channel::unbounded();
            let hk = hotkeys.clone();
            std::thread::spawn(move || listener::run(lx, hk, tx, injected));
            rx
        };
        let before = crate::platform::listener::last_physical_input_ms();
        let ignoring = spawn_listener(true);
        input::tap(vk_from_name("f1").unwrap(), Duration::from_millis(30));
        input::move_to(cx + 5, cy + 5);
        assert!(ignoring.recv_timeout(Duration::from_millis(400)).is_err(), "an injected key fired a hotkey");
        assert_eq!(crate::platform::listener::last_physical_input_ms(), before);

        // ...and with nothing ignored, the same keys are what a physical keyboard would send: the
        // hotkeys fire once per press, and the input time is noted.
        let seeing = spawn_listener(false);
        input::tap(vk_from_name("f1").unwrap(), Duration::from_millis(30));
        assert_eq!(seeing.recv_timeout(Duration::from_secs(2)), Ok(ListenerEvent::Start));
        input::move_to(cx + 7, cy + 9);
        std::thread::sleep(Duration::from_millis(50));
        input::tap(vk_from_name("f6").unwrap(), Duration::from_millis(30));
        assert_eq!(seeing.recv_timeout(Duration::from_secs(2)), Ok(ListenerEvent::Pick { x: cx + 7, y: cy + 9 }));
        input::tap(vk_from_name("w").unwrap(), Duration::from_millis(30));
        assert!(seeing.recv_timeout(Duration::from_millis(300)).is_err(), "a plain key fired a hotkey");
        assert!(crate::platform::listener::last_physical_input_ms() > before);

        // Held keys are released by release_all.
        input::key_down(vk_from_name("shift").unwrap());
        input::release_all();
        std::thread::sleep(Duration::from_millis(50));
        let pointer = shared.conn.query_pointer(shared.root).unwrap().reply().unwrap();
        assert!(!pointer.mask.contains(KeyButMask::SHIFT), "Shift is still down");

        // Maximize through the window manager, if there is one.
        found.maximize();
        std::thread::sleep(Duration::from_millis(300));
        if found.is_maximized() {
            let big = found.client_rect().unwrap();
            assert!(big.w > 400 && big.h > 300, "{big:?}");
        }
        conn.destroy_window(win).unwrap();
        conn.flush().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!found.is_valid());
    }
}
