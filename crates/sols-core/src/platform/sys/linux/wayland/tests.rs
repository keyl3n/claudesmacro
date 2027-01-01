//! The Wayland backend against a real compositor.

use std::os::fd::AsFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode};
use parking_lot::Mutex;
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
    wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
    zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

use super::{capture, compositor, input as devices, listener, window};
use crate::config::HotkeyConfig;
use crate::platform::input;
use crate::platform::keys::vk_from_name;
use crate::platform::listener::{ListenerEvent, last_physical_input_ms};
use crate::platform::setup::SetupAction;

/// What the stand-in for Sober notices.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Shown,
    Key(u32),
    Button(u32, f64, f64),
    /// Sum of the distances the mouse moved, told right before each button press. A game that holds the
    /// pointer goes by these, not by positions.
    Moved(f64, f64),
    Wheel(f64),
}

/// A red window with a blue square at (20, 30), 10 units wide, that calls itself Sober. It redraws all
/// the time, as a game does.
#[derive(Default)]
struct Standin {
    out: Option<Sender<Seen>>,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    surface: Option<wl_surface::WlSurface>,
    size: (i32, i32),
    drawn: (i32, i32),
    pointer: (f64, f64),
    relative: Option<ZwpRelativePointerManagerV1>,
    moved: (f64, f64),
    /// Whether the seat's pointer and keyboard are in use already.
    has: (bool, bool),
}

const RED: [u8; 4] = [0, 0, 255, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];

impl Standin {
    fn run(out: Sender<Seen>) {
        let conn = Connection::connect_to_env().expect("a Wayland display");
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        conn.display().get_registry(&qh, ());
        let mut s = Standin { out: Some(out), size: (400, 300), ..Default::default() };
        queue.roundtrip(&mut s).unwrap();
        let surface = s.compositor.as_ref().unwrap().create_surface(&qh, ());
        let shell = s.shell.as_ref().unwrap().get_xdg_surface(&surface, &qh, ());
        let toplevel = shell.get_toplevel(&qh, ());
        toplevel.set_app_id("org.vinegarhq.Sober".into());
        toplevel.set_title("Roblox".into());
        if std::env::var_os("STANDIN_FULLSCREEN").is_some() {
            toplevel.set_fullscreen(None);
        }
        surface.commit();
        s.surface = Some(surface);
        while queue.blocking_dispatch(&mut s).is_ok() {}
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) {
        if self.drawn == self.size {
            return;
        }
        let (w, h) = self.size;
        let mut pixels = RED.repeat((w * h) as usize);
        for y in 30..40 {
            for x in 20..30 {
                let at = ((y * w + x) * 4) as usize;
                pixels[at..at + 4].copy_from_slice(&BLUE);
            }
        }
        let file = super::xkb::anonymous_file(pixels.len() as i64).unwrap();
        std::os::unix::fs::FileExt::write_all_at(&file, &pixels, 0).unwrap();
        let pool = self.shm.as_ref().unwrap().create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, ());
        let surface = self.surface.as_ref().unwrap();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage(0, 0, w, h);
        surface.frame(qh, ());
        surface.commit();
        self.drawn = self.size;
        self.say(Seen::Shown);
    }

    fn say(&self, seen: Seen) {
        let _ = self.out.as_ref().unwrap().send(seen);
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Standin {
    fn event(
        this: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global { name, interface, .. } = event else { return };
        match interface.as_str() {
            "wl_compositor" => this.compositor = Some(registry.bind(name, 4, qh, ())),
            "wl_shm" => this.shm = Some(registry.bind(name, 1, qh, ())),
            "xdg_wm_base" => this.shell = Some(registry.bind(name, 1, qh, ())),
            "zwp_relative_pointer_manager_v1" => this.relative = Some(registry.bind(name, 1, qh, ())),
            "wl_seat" => {
                registry.bind::<wl_seat::WlSeat, _, _>(name, 5, qh, ());
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Standin {
    fn event(
        _: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Standin {
    fn event(
        this: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event
            && width > 0
            && height > 0
        {
            this.size = (width, height);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Standin {
    fn event(
        this: &mut Self,
        surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            this.draw(qh);
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Standin {
    fn event(
        this: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event {
            if caps.contains(wl_seat::Capability::Pointer) && !std::mem::replace(&mut this.has.0, true) {
                let pointer = seat.get_pointer(qh, ());
                if let Some(relative) = &this.relative {
                    relative.get_relative_pointer(&pointer, qh, ());
                }
            }
            if caps.contains(wl_seat::Capability::Keyboard) && !std::mem::replace(&mut this.has.1, true) {
                seat.get_keyboard(qh, ());
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Standin {
    fn event(
        this: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface_x, surface_y, .. }
            | wl_pointer::Event::Motion { surface_x, surface_y, .. } => this.pointer = (surface_x, surface_y),
            wl_pointer::Event::Button { button, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                this.say(Seen::Moved(this.moved.0, this.moved.1));
                this.say(Seen::Button(button, this.pointer.0, this.pointer.1))
            }
            wl_pointer::Event::Axis { value, .. } => this.say(Seen::Wheel(value)),
            _ => {}
        }
    }
}

impl Dispatch<ZwpRelativePointerV1, ()> for Standin {
    fn event(
        this: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx_unaccel, dy_unaccel, .. } = event {
            this.moved = (this.moved.0 + dx_unaccel, this.moved.1 + dy_unaccel);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Standin {
    fn event(
        this: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            this.say(Seen::Key(key));
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Standin {
    fn event(
        this: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let surface = this.surface.as_ref().unwrap();
        surface.damage(0, 0, 1, 1);
        surface.frame(qh, ());
        surface.commit();
    }
}

delegate_noop!(Standin: ignore ZwpRelativePointerManagerV1);
delegate_noop!(Standin: ignore wl_compositor::WlCompositor);
delegate_noop!(Standin: ignore wl_surface::WlSurface);
delegate_noop!(Standin: ignore wl_shm::WlShm);
delegate_noop!(Standin: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Standin: ignore wl_buffer::WlBuffer);

/// The next thing the window noticed that `pick` accepts.
fn wait_for<T>(rx: &Receiver<Seen>, mut pick: impl FnMut(Seen) -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while let Ok(seen) = rx.recv_deadline(deadline) {
        if let Some(found) = pick(seen) {
            return Some(found);
        }
    }
    None
}

fn button(rx: &Receiver<Seen>) -> (u32, f64, f64) {
    wait_for(rx, |s| if let Seen::Button(b, x, y) = s { Some((b, x, y)) } else { None }).expect("a button press")
}

fn moved(rx: &Receiver<Seen>) -> (f64, f64) {
    wait_for(rx, |s| if let Seen::Moved(x, y) = s { Some((x, y)) } else { None }).expect("a button press")
}

fn key(rx: &Receiver<Seen>) -> Option<u32> {
    wait_for(rx, |s| if let Seen::Key(k) = s { Some(k) } else { None })
}

fn until(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The user's own keyboard and mouse.
struct Hardware {
    keyboard: VirtualDevice,
    mouse: VirtualDevice,
}

impl Hardware {
    fn new() -> Hardware {
        let keyboard = VirtualDevice::builder()
            .unwrap()
            .name("Test keyboard")
            .with_keys(&(1..=127).map(KeyCode::new).collect::<AttributeSet<_>>())
            .unwrap()
            .build()
            .unwrap();
        let mouse = VirtualDevice::builder()
            .unwrap()
            .name("Test mouse")
            .with_keys(&AttributeSet::from_iter([KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT]))
            .unwrap()
            .with_relative_axes(&AttributeSet::from_iter([RelativeAxisCode::REL_X, RelativeAxisCode::REL_Y]))
            .unwrap()
            .build()
            .unwrap();
        Hardware { keyboard, mouse }
    }

    fn tap(&mut self, key: KeyCode) {
        for value in [1, 0] {
            self.keyboard.emit(&[InputEvent::new(EventType::KEY.0, key.0, value)]).unwrap();
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn nudge(&mut self, dx: i32, dy: i32) {
        self.mouse
            .emit(&[
                InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, dx),
                InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, dy),
            ])
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The whole backend against a real compositor: the screen is shared, a stand-in for Sober is
/// found, focused, captured, clicked and typed into, and the hotkeys are noticed.
///
/// It needs `/dev/uinput`, a desktop portal, and somebody (or a portal setting) to answer the
/// dialog. `STANDIN_FULLSCREEN` starts the window in fullscreen, and `NO_LIBINPUT` leaves out the
/// parts a headless compositor without real input devices can't do. With `KEPT_DATA`, a folder, a
/// second run shares the same screen without the dialog. `NO_DISTANCES` allows a compositor that doesn't
/// tell the game how far the pointer jumped. On GNOME the first run only installs the
/// extension.
#[test]
#[ignore = "moves the mouse and presses keys; needs a Wayland compositor nobody is using"]
fn wayland_end_to_end() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let kept = std::env::var_os("KEPT_DATA").map(std::path::PathBuf::from);
    let data = kept
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("claudesmacro-wayland-{}", std::process::id())));
    crate::util::set_data_dir(data.clone());
    assert!(crate::platform::sys::is_wayland(), "WAYLAND_DISPLAY is not set");
    if let Some(on_gnome) = super::missing().iter().find(|s| s.action == Some(SetupAction::InstallExtension)) {
        super::run_step(SetupAction::InstallExtension).expect("install the extension");
        panic!("{} It is installed now: restart the shell and run this again.", on_gnome.text);
    }
    let mut user = Hardware::new();
    let (tx, hotkeys) = unbounded();
    super::start(Arc::new(Mutex::new(HotkeyConfig::default())), tx);
    let (tx, seen) = unbounded();
    std::thread::spawn(move || Standin::run(tx));
    assert_eq!(wait_for(&seen, |s| (s == Seen::Shown).then_some(())), Some(()), "window never shown");

    until("the screen was not shared", 60, || capture::screen().is_some());
    let screen = capture::screen().unwrap();
    eprintln!("{} at {screen:?}, output {:?}", compositor::compositor().unwrap().name(), capture::output());
    until("no input devices", 10, || devices::open().is_ok() && listener::has_keyboard());

    // Discovery, geometry, focus.
    until("Sober not found", 5, || window::find().is_some());
    let win = window::find().unwrap();
    assert!(win.is_valid());
    assert!(win.focus(), "could not focus the window");
    assert!(win.is_foreground() && !win.is_minimized());
    let client = win.client_rect().expect("client rect");
    eprintln!("window: {client:?}");
    assert_eq!(win.monitor_rect(), Some(screen.rect()));
    assert_eq!(window::problem(), None);

    // Capture: the window is where the compositor says, down to the blue square's corners.
    std::thread::sleep(Duration::from_millis(500));
    let scale = screen.px.0 as f64 / screen.area.w;
    let at = |v: i32| (v as f64 * scale) as i32;
    let frame = capture::grab(client).expect("capture");
    let (red, blue) = (Some([255, 0, 0]), Some([0, 0, 255]));
    assert_eq!(frame.local(client.w / 2, client.h / 2), red);
    assert_eq!(frame.local(at(21), at(31)), blue);
    assert_eq!(frame.local(at(28), at(38)), blue);
    assert_eq!(frame.local(at(18), at(31)), red);
    assert_eq!(frame.local(at(21), at(28)), red);
    assert_eq!(frame.local(at(32), at(38)), red);
    assert!(super::steps().is_empty(), "{:?}", super::steps());

    if std::env::var_os("NO_LIBINPUT").is_none() {
        input_reaches_the_window(&seen, &hotkeys, &mut user, client, scale);
    }
    if kept.is_none() {
        std::fs::remove_dir_all(data).unwrap();
    }
}

/// Needs a desktop that remembers the permission. Presses nothing. `END_SHARING` is a command that ends the sharing in
/// another way, such as restarting the portal.
#[test]
#[ignore = "needs a Wayland session with a desktop portal"]
fn a_lost_screen_comes_back() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let data = std::env::temp_dir().join(format!("claudesmacro-lost-{}", std::process::id()));
    crate::util::set_data_dir(data.clone());
    super::start(Arc::new(Mutex::new(HotkeyConfig::default())), unbounded().0);
    until("the screen was not shared", 60, || capture::screen().is_some());
    let end = || match std::env::var("END_SHARING") {
        Ok(command) => drop(std::process::Command::new("sh").args(["-c", &command]).status()),
        Err(_) => capture::end_sharing(),
    };
    let picture = || capture::screen().is_some_and(|s| capture::grab(s.rect()).is_some());
    until("no picture", 10, picture);

    // The macro is stopped: whoever ended the sharing meant it.
    end();
    until("the end was not noticed", 10, capture::is_blind);
    std::thread::sleep(Duration::from_secs(8));
    assert!(capture::is_blind(), "asked for the screen while the macro is stopped");

    capture::set_wanted(true);
    until("not shared again", 10, picture);
    assert_eq!(capture::problem(), None);

    end();
    until("the end was not noticed", 10, capture::is_blind);
    until("not shared again after the second time", 15, picture);
    let _ = std::fs::remove_dir_all(data);
}

fn input_reaches_the_window(
    seen: &Receiver<Seen>,
    hotkeys: &Receiver<ListenerEvent>,
    user: &mut Hardware,
    client: crate::config::calibration::Rect,
    scale: f64,
) {
    const LEFT: u32 = 0x110;
    const RIGHT: u32 = 0x111;
    let (cx, cy) = client.center();
    // Is a place in the window's own units on this pixel of the screen?
    let is_on = |(_, x, y): (u32, f64, f64), px: i32, py: i32, off: f64| {
        let middle = |p: i32, start: i32| (p - start) as f64 + 0.5;
        let far = (x * scale - middle(px, client.x)).abs().max((y * scale - middle(py, client.y)).abs());
        // An ordinary mouse moves by whole units, which are larger than a pixel on a scaled monitor.
        far <= 0.51 * scale + off
    };

    // Clicks land on their pixel, also at the edges.
    for (x, y) in [(cx, cy), (client.x + 3, client.y + 2), (client.x + client.w - 2, client.y + client.h - 3)] {
        input::click(x, y, Duration::from_millis(40));
        let b = button(seen);
        assert!(b.0 == LEFT && is_on(b, x, y, 0.0), "click at ({x}, {y}) of {client:?} landed at {b:?}");
    }

    // The game is told how far the mouse moved, not only where it is. (Not measured at the edges, where
    // a click's wiggle leaves the window.)
    let [(sum0, b0), (sum, b)] = [(cx, cy), (cx - 90, cy - 70)].map(|(x, y)| {
        input::click(x, y, Duration::from_millis(40));
        (moved(seen), button(seen))
    });
    let (told, real) = ((sum.0 - sum0.0, sum.1 - sum0.1), (b.1 - b0.1, b.2 - b0.2));
    eprintln!("moved by {real:?}, the game was told {told:?}");
    let same = (told.0 - real.0).abs().max((told.1 - real.1).abs()) <= 1.0;
    assert!(same || std::env::var_os("NO_DISTANCES").is_some(), "the game was told another distance");

    // The user moves the mouse away. A click at the place the macro clicked last still lands there.
    input::click(cx, cy, Duration::from_millis(40));
    button(seen);
    user.nudge(-60, 40);
    input::click_here(Duration::from_millis(40));
    let moved = button(seen);
    assert!(!is_on(moved, cx, cy, 5.0), "the test mouse does nothing");
    // The macro knows where the user left the pointer.
    let (px, py) = input::cursor_pos();
    assert!(is_on(moved, px, py, 1.0), "({px}, {py}) in {client:?} is not {moved:?}");
    input::move_to(cx, cy);
    input::click_here(Duration::from_millis(40));
    let b = button(seen);
    assert!(is_on(b, cx, cy, 0.0), "{b:?}");

    // Wheel and camera drag.
    input::scroll(-1, Duration::from_millis(10));
    let wheel = wait_for(seen, |s| if let Seen::Wheel(v) = s { Some(v) } else { None });
    assert!(wheel.is_some_and(|v| v > 0.0), "scrolling down gave {wheel:?}");
    input::right_drag(cx, cy, 40, -25, 5);
    assert_eq!(button(seen).0, RIGHT);

    // Keys, by what they type on this layout: "A" is Shift+a, "5" is plain.
    let (w, a, five, shift) = (17, 30, 6, 42);
    input::tap(vk_from_name("w").unwrap(), Duration::from_millis(30));
    assert_eq!(key(seen), Some(w));
    input::type_text("A5", Duration::from_millis(10));
    assert_eq!([key(seen), key(seen), key(seen)], [Some(shift), Some(a), Some(five)]);

    // Hotkeys: the macro's own keys and moves are ignored, the user's aren't.
    while hotkeys.try_recv().is_ok() {}
    let before = last_physical_input_ms();
    input::tap(vk_from_name("f1").unwrap(), Duration::from_millis(30));
    input::move_to(cx + 5, cy + 5);
    assert!(hotkeys.recv_timeout(Duration::from_millis(400)).is_err(), "the macro's own key fired a hotkey");
    assert_eq!(last_physical_input_ms(), before);
    user.tap(KeyCode::KEY_F1);
    assert_eq!(hotkeys.recv_timeout(Duration::from_secs(2)), Ok(ListenerEvent::Start));
    assert!(last_physical_input_ms() > before);
    // The pick key saves the pointer's place, which the compositor tells.
    user.tap(KeyCode::KEY_F6);
    let pick = hotkeys.recv_timeout(Duration::from_secs(2));
    let near = |a: i32, b: i32| (a - b).abs() <= 1; // see `display::pointer_on`
    assert!(matches!(pick, Ok(ListenerEvent::Pick { x, y }) if near(x, cx + 5) && near(y, cy + 5)), "{pick:?}");
    user.tap(KeyCode::KEY_W);
    assert!(hotkeys.recv_timeout(Duration::from_millis(300)).is_err(), "a plain key fired a hotkey");
}
