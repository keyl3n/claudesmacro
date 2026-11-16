//! The shared X11 connection: atoms, the root window and the keyboard map.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_ACTIVE_WINDOW,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_NAME,
        UTF8_STRING,
    }
}

/// How the server lays out image pixels for one depth.
#[derive(Clone, Copy, Debug)]
pub struct PixelLayout {
    pub bits_per_pixel: u8,
    pub scanline_pad: u8,
}

/// The server's key code <-> keysym table.
pub struct Keymap {
    min_keycode: u8,
    per_keycode: usize,
    keysyms: Vec<u32>,
    loaded: Instant,
}

impl Keymap {
    /// The key code that produces `sym`, and whether Shift has to be held for it.
    pub fn keycode(&self, sym: u32) -> Option<(u8, bool)> {
        if self.per_keycode == 0 {
            return None;
        }
        // An unshifted match anywhere beats a shifted one.
        for level in 0..self.per_keycode.min(2) {
            for (i, syms) in self.keysyms.chunks(self.per_keycode).enumerate() {
                if syms[level] == sym {
                    return Some((self.min_keycode.checked_add(i as u8)?, level == 1));
                }
            }
        }
        None
    }

    /// The unshifted keysym of a key code.
    pub fn keysym(&self, keycode: u8) -> Option<u32> {
        if self.per_keycode == 0 || keycode < self.min_keycode {
            return None;
        }
        self.keysyms.get((keycode - self.min_keycode) as usize * self.per_keycode).copied().filter(|s| *s != 0)
    }
}

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub atoms: Atoms,
    /// The root visual's channel masks (pixel values of red, green, blue).
    pub masks: (u32, u32, u32),
    pub lsb_first: bool,
    formats: Vec<(u8, PixelLayout)>,
    keymap: Mutex<Option<Keymap>>,
    root_size: Mutex<Option<(Instant, u16, u16)>>,
}

/// Connect to the display in `$DISPLAY`, with everything the backend needs to know about it.
pub fn connect() -> Result<X, String> {
    let (conn, screen_num) = RustConnection::connect(None).map_err(|e| e.to_string())?;
    let setup = conn.setup();
    let screen = setup.roots.get(screen_num).ok_or("the X server reported no screen")?;
    let root = screen.root;
    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.visual_id == screen.root_visual)
        .ok_or("the root window's visual is missing")?;
    let masks = (visual.red_mask, visual.green_mask, visual.blue_mask);
    let lsb_first = setup.image_byte_order == x11rb::protocol::xproto::ImageOrder::LSB_FIRST;
    let formats = setup
        .pixmap_formats
        .iter()
        .map(|f| (f.depth, PixelLayout { bits_per_pixel: f.bits_per_pixel, scanline_pad: f.scanline_pad }))
        .collect();
    let atoms = Atoms::new(&conn).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    Ok(X { conn, root, atoms, masks, lsb_first, formats, keymap: Mutex::new(None), root_size: Mutex::new(None) })
}

/// The process-wide connection used for capture, input and window queries. `None` when there is
/// no X server to talk to (a Wayland session without XWayland, or no display at all).
pub fn x() -> Option<&'static X> {
    static CONN: OnceLock<Option<X>> = OnceLock::new();
    CONN.get_or_init(|| match connect() {
        Ok(x) => Some(x),
        Err(e) => {
            tracing::warn!("no X11 display: {e}");
            None
        }
    })
    .as_ref()
}

impl X {
    pub fn layout(&self, depth: u8) -> Option<PixelLayout> {
        self.formats.iter().find(|f| f.0 == depth).map(|f| f.1)
    }

    /// Size of the root window (all monitors together). Cached for a second: it only changes
    /// when the monitor setup does.
    pub fn root_size(&self) -> Option<(i32, i32)> {
        let mut cached = self.root_size.lock();
        if let Some((at, w, h)) = *cached
            && at.elapsed() < Duration::from_secs(1)
        {
            return Some((w as i32, h as i32));
        }
        let g = self.conn.get_geometry(self.root).ok()?.reply().ok()?;
        *cached = Some((Instant::now(), g.width, g.height));
        Some((g.width as i32, g.height as i32))
    }

    fn load_keymap(&self) -> Option<Keymap> {
        let setup = self.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let reply = self.conn.get_keyboard_mapping(min, max - min + 1).ok()?.reply().ok()?;
        Some(Keymap {
            min_keycode: min,
            per_keycode: reply.keysyms_per_keycode as usize,
            keysyms: reply.keysyms,
            loaded: Instant::now(),
        })
    }

    /// Run `f` on the keyboard map. A lookup that finds nothing reloads the map (at most every
    /// few seconds) and tries once more, in case the layout changed.
    pub fn with_keymap<T>(&self, f: impl Fn(&Keymap) -> Option<T>) -> Option<T> {
        let mut guard = self.keymap.lock();
        if guard.is_none() {
            *guard = self.load_keymap();
        }
        if let Some(found) = guard.as_ref().and_then(&f) {
            return Some(found);
        }
        if guard.as_ref().is_some_and(|k| k.loaded.elapsed() < Duration::from_secs(3)) {
            return None;
        }
        *guard = self.load_keymap();
        guard.as_ref().and_then(&f)
    }
}
