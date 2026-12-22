//! The macro's own connection to the compositor: monitors, the keyboard layout, the window list of
//! compositors with the "foreign toplevel" protocol, and the pointer's position.

use std::os::fd::AsFd;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool,
    wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop, event_created_child};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as toplevel, zwlr_foreign_toplevel_manager_v1 as toplevel_manager,
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use super::compositor::Win;
use super::geometry::Area;
use crate::platform::sys::keymap::Keymap;

#[derive(Clone, Debug, Default)]
pub struct Output {
    global: u32,
    /// The connector, e.g. "DP-1" (empty when the compositor doesn't tell).
    pub name: String,
    pub area: Area,
}

struct Toplevel {
    handle: toplevel::ZwlrForeignToplevelHandleV1,
    win: Win,
    /// The compositor sends a window's properties one by one and then says it's done.
    ready: bool,
}

#[derive(Default)]
struct State {
    outputs: Vec<Output>,
    xdg_outputs: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1>,
    /// Outputs announced before the xdg-output manager was.
    waiting: Vec<(u32, wl_output::WlOutput)>,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keymap: Option<Keymap>,
    toplevel_manager: bool,
    toplevels: Vec<Toplevel>,
}

pub struct Display {
    conn: Connection,
    state: Arc<Mutex<State>>,
}

/// The connection, opened on first use. `None` when there is no compositor to talk to.
pub fn display() -> Option<&'static Display> {
    static DISPLAY: OnceLock<Option<Display>> = OnceLock::new();
    DISPLAY
        .get_or_init(|| match Display::connect() {
            Ok(d) => Some(d),
            Err(e) => {
                tracing::warn!("no Wayland display: {e}");
                None
            }
        })
        .as_ref()
}

/// The dispatch target: the state is shared with the threads that read it.
struct Events(Arc<Mutex<State>>);

impl Display {
    fn connect() -> Result<Display, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let mut queue = conn.new_event_queue::<Events>();
        let state = Arc::new(Mutex::new(State::default()));
        let mut events = Events(state.clone());
        conn.display().get_registry(&queue.handle(), ());
        // The globals, then what they announce, then what that announces.
        for _ in 0..3 {
            queue.roundtrip(&mut events).map_err(|e| e.to_string())?;
        }
        std::thread::Builder::new()
            .name("wayland".into())
            .spawn(move || {
                loop {
                    if let Err(e) = queue.blocking_dispatch(&mut events) {
                        tracing::warn!("the Wayland connection ended: {e}");
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Display { conn, state })
    }

    pub fn outputs(&self) -> Vec<Output> {
        self.state.lock().outputs.iter().filter(|o| o.area.w > 0.0 && o.area.h > 0.0).cloned().collect()
    }

    /// Everything the pointer can reach.
    pub fn layout(&self) -> Option<Area> {
        Area::covering(self.outputs().into_iter().map(|o| o.area))
    }

    /// Run `f` on the keyboard layout. `None` until a keyboard is there.
    pub fn with_keymap<T>(&self, f: impl Fn(&Keymap) -> Option<T>) -> Option<T> {
        self.state.lock().keymap.as_ref().and_then(f)
    }

    pub fn lists_toplevels(&self) -> bool {
        self.state.lock().toplevel_manager
    }

    pub fn toplevels(&self) -> Vec<Win> {
        self.state.lock().toplevels.iter().filter(|t| t.ready).map(|t| t.win.clone()).collect()
    }

    /// Ask for something on the window with this id.
    pub fn on_toplevel(&self, id: u128, f: impl FnOnce(&toplevel::ZwlrForeignToplevelHandleV1, &wl_seat::WlSeat)) {
        let state = self.state.lock();
        if let (Some(t), Some(seat)) = (state.toplevels.iter().find(|t| t.win.id == id), &state.seat) {
            f(&t.handle, seat);
            let _ = self.conn.flush();
        }
    }
}

fn add_output(state: &mut State, global: u32, output: wl_output::WlOutput, qh: &QueueHandle<Events>) {
    match &state.xdg_outputs {
        Some(m) => {
            m.get_xdg_output(&output, qh, global);
        }
        None => state.waiting.push((global, output)),
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Events {
    fn event(
        this: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let mut state = this.0.lock();
        match event {
            wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                "wl_output" => {
                    let output = registry.bind::<wl_output::WlOutput, _, _>(name, version.min(4), qh, ());
                    state.outputs.push(Output { global: name, ..Default::default() });
                    add_output(&mut state, name, output, qh);
                }
                "zxdg_output_manager_v1" => {
                    state.xdg_outputs = Some(registry.bind(name, version.min(3), qh, ()));
                    for (global, output) in std::mem::take(&mut state.waiting) {
                        add_output(&mut state, global, output, qh);
                    }
                }
                "wl_seat" if state.seat.is_none() => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "zwlr_foreign_toplevel_manager_v1" => {
                    registry.bind::<toplevel_manager::ZwlrForeignToplevelManagerV1, _, _>(name, version.min(3), qh, ());
                    state.toplevel_manager = true;
                }
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => state.outputs.retain(|o| o.global != name),
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for Events {
    fn event(
        this: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = this.0.lock();
        let Some(o) = state.outputs.iter_mut().find(|o| o.global == *global) else { return };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => (o.area.x, o.area.y) = (x as f64, y as f64),
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                (o.area.w, o.area.h) = (width as f64, height as f64)
            }
            zxdg_output_v1::Event::Name { name } => o.name = name,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Events {
    fn event(
        this: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event {
            let mut state = this.0.lock();
            if !caps.contains(wl_seat::Capability::Keyboard) {
                state.keyboard = None;
            } else if state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Events {
    fn event(
        this: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Sent to every client, focused or not, also when the layout changes.
        if let wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } = event {
            match super::xkb::read_keymap(fd.as_fd(), size as usize) {
                Ok(k) => this.0.lock().keymap = Some(k),
                Err(e) => tracing::warn!("reading the keyboard layout: {e}"),
            }
        }
    }
}

impl Dispatch<toplevel_manager::ZwlrForeignToplevelManagerV1, ()> for Events {
    fn event(
        this: &mut Self,
        _: &toplevel_manager::ZwlrForeignToplevelManagerV1,
        event: toplevel_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let toplevel_manager::Event::Toplevel { toplevel } = event {
            static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as u128;
            let win = Win { id, ..Default::default() };
            this.0.lock().toplevels.push(Toplevel { handle: toplevel, win, ready: false });
        }
    }

    event_created_child!(Events, toplevel_manager::ZwlrForeignToplevelManagerV1, [
        toplevel_manager::EVT_TOPLEVEL_OPCODE => (toplevel::ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<toplevel::ZwlrForeignToplevelHandleV1, ()> for Events {
    fn event(
        this: &mut Self,
        handle: &toplevel::ZwlrForeignToplevelHandleV1,
        event: toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = this.0.lock();
        let Some(i) = state.toplevels.iter().position(|t| t.handle == *handle) else { return };
        let t = &mut state.toplevels[i];
        match event {
            toplevel::Event::Title { title } => t.win.title = title,
            toplevel::Event::AppId { app_id } => t.win.class = app_id,
            toplevel::Event::State { state: list } => {
                // An array of 32-bit numbers.
                let has = |s: toplevel::State| {
                    list.chunks_exact(4).any(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]) == s as u32)
                };
                t.win.maximized = has(toplevel::State::Maximized);
                t.win.minimized = has(toplevel::State::Minimized);
                t.win.active = has(toplevel::State::Activated);
                t.win.fullscreen = has(toplevel::State::Fullscreen);
            }
            toplevel::Event::Done => t.ready = true,
            toplevel::Event::Closed => {
                handle.destroy();
                state.toplevels.remove(i);
            }
            _ => {}
        }
    }
}

delegate_noop!(Events: ignore wl_output::WlOutput);
delegate_noop!(Events: ignore zxdg_output_manager_v1::ZxdgOutputManagerV1);

// ---------------------------------------------------------------------------------------------
// The pointer's position

/// Where the pointer is on the output called `output`, for compositors that don't tell it any other
/// way: an invisible window over the whole monitor learns where the pointer enters it. The window is
/// gone again a moment later. The position counts from the output's corner, in layout units.
///
/// `nudge` moves the pointer a step sideways. Some compositors only tell a new window about the
/// pointer when it moves, so it is moved one step and back. With mouse acceleration the two steps
/// aren't equally long, which makes the answer up to a unit wrong there.
pub fn pointer_on(output: &str, nudge: impl Fn(i32)) -> Option<(f64, f64)> {
    let conn = Connection::connect_to_env().ok()?;
    let mut queue = conn.new_event_queue::<Probe>();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut p = Probe { wanted: output.to_string(), ..Default::default() };
    queue.roundtrip(&mut p).ok()?;
    queue.roundtrip(&mut p).ok()?; // output names, seat capabilities
    let surface = p.compositor.as_ref()?.create_surface(&qh, ());
    let layer = p.layer_shell.as_ref()?.get_layer_surface(
        &surface,
        p.output.as_ref(),
        zwlr_layer_shell_v1::Layer::Overlay,
        "claudesmacro-pointer".into(),
        &qh,
        (),
    );
    layer.set_anchor(zwlr_layer_surface_v1::Anchor::all());
    layer.set_exclusive_zone(-1);
    surface.commit();
    let mut drawn = None;
    let mut nudged = 0;
    let deadline = Instant::now() + Duration::from_millis(400);
    while Instant::now() < deadline {
        queue.roundtrip(&mut p).ok()?;
        if p.at.is_some() {
            break;
        }
        if drawn.is_some() {
            nudge(1);
            nudged += 1;
        }
        if drawn != p.size
            && let Some((w, h)) = p.size
        {
            // All zeros: fully transparent.
            let len = w as i64 * h as i64 * 4;
            let file = super::xkb::anonymous_file(len).ok()?;
            let pool = p.shm.as_ref()?.create_pool(file.as_fd(), len as i32, &qh, ());
            let buffer = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888, &qh, ());
            surface.attach(Some(&buffer), 0, 0);
            surface.commit();
            drawn = p.size;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if nudged > 0 {
        (0..nudged).for_each(|_| nudge(-1));
        std::thread::sleep(Duration::from_millis(20));
        queue.roundtrip(&mut p).ok()?;
    }
    layer.destroy();
    surface.destroy();
    let _ = conn.flush();
    p.at
}

#[derive(Default)]
struct Probe {
    wanted: String,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    output: Option<wl_output::WlOutput>,
    pointer: Option<wl_pointer::WlPointer>,
    /// The size the compositor gave the window.
    size: Option<(u32, u32)>,
    /// Where the pointer is.
    at: Option<(f64, f64)>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        this: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        match interface.as_str() {
            "wl_compositor" => this.compositor = Some(registry.bind(name, version.min(4), qh, ())),
            "wl_shm" => this.shm = Some(registry.bind(name, 1, qh, ())),
            "zwlr_layer_shell_v1" => this.layer_shell = Some(registry.bind(name, version.min(3), qh, ())),
            "wl_output" if version >= 4 => {
                registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, ());
            }
            "wl_seat" => {
                registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ());
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Probe {
    fn event(
        this: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && name == this.wanted
        {
            this.output = Some(output.clone());
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Probe {
    fn event(
        this: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event
            && caps.contains(wl_seat::Capability::Pointer)
            && this.pointer.is_none()
        {
            this.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        this: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Enter { surface_x, surface_y, .. }
        | wl_pointer::Event::Motion { surface_x, surface_y, .. } = event
        {
            this.at = Some((surface_x, surface_y));
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for Probe {
    fn event(
        this: &mut Self,
        layer: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_layer_surface_v1::Event::Configure { serial, width, height } = event {
            layer.ack_configure(serial);
            this.size = Some((width.max(1), height.max(1)));
        }
    }
}

delegate_noop!(Probe: ignore wl_compositor::WlCompositor);
delegate_noop!(Probe: ignore wl_surface::WlSurface);
delegate_noop!(Probe: ignore wl_region::WlRegion);
delegate_noop!(Probe: ignore wl_shm::WlShm);
delegate_noop!(Probe: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Probe: ignore wl_buffer::WlBuffer);
delegate_noop!(Probe: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
