//! Reading the shared monitor from PipeWire.
//!
//! `libpipewire` is loaded while the macro runs instead of being linked: the same program has to
//! start on X11 systems that don't have it. This file declares the few functions and structures of
//! its C interface that a video stream needs.
//!
//! The compositor sends a new picture when something on the monitor changed. The newest one is kept
//! (not copied), and [`Stream::grab`] copies the part that is asked for.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

// ---------------------------------------------------------------------------------------------
// The C interface (pipewire/stream.h, spa/buffer/buffer.h, spa/utils/hook.h)

#[repr(C)]
struct SpaHook {
    link: [*mut c_void; 2],
    callbacks: [*mut c_void; 2],
    removed: *mut c_void,
    private: *mut c_void,
}

#[repr(C)]
struct StreamEvents {
    version: u32,
    destroy: Option<extern "C" fn(*mut c_void)>,
    state_changed: Option<extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    control_info: Option<extern "C" fn(*mut c_void, u32, *const c_void)>,
    io_changed: Option<extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    param_changed: Option<extern "C" fn(*mut c_void, u32, *const c_void)>,
    add_buffer: Option<extern "C" fn(*mut c_void, *mut PwBuffer)>,
    remove_buffer: Option<extern "C" fn(*mut c_void, *mut PwBuffer)>,
    process: Option<extern "C" fn(*mut c_void)>,
    drained: Option<extern "C" fn(*mut c_void)>,
    command: Option<extern "C" fn(*mut c_void, *const c_void)>,
    trigger_done: Option<extern "C" fn(*mut c_void)>,
}

/// Only the first field is used; the library allocates these.
#[repr(C)]
struct PwBuffer {
    buffer: *mut SpaBuffer,
}

#[repr(C)]
struct SpaBuffer {
    n_metas: u32,
    n_datas: u32,
    metas: *mut SpaMeta,
    datas: *mut SpaData,
}

#[repr(C)]
struct SpaMeta {
    kind: u32,
    size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct SpaData {
    kind: u32,
    flags: u32,
    fd: i64,
    mapoffset: u32,
    maxsize: u32,
    data: *mut c_void,
    chunk: *mut SpaChunk,
}

#[repr(C)]
struct SpaChunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

const PW_DIRECTION_INPUT: c_int = 0;
const PW_STREAM_FLAG_AUTOCONNECT: c_int = 1 << 0;
const PW_STREAM_FLAG_MAP_BUFFERS: c_int = 1 << 2;
const PW_STREAM_STATE_UNCONNECTED: c_int = 0;
const CHUNK_FLAG_CORRUPTED: i32 = 1 << 0;
const HEADER_FLAG_CORRUPTED: u32 = 1 << 1;

type Ptr = *mut c_void;

macro_rules! library {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Lib {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Lib {
            fn load() -> Result<Lib, String> {
                unsafe {
                    let lib = libloading::Library::new("libpipewire-0.3.so.0")
                        .map_err(|_| "PipeWire (libpipewire-0.3.so.0) is not installed".to_string())?;
                    let functions = Lib {
                        $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| e.to_string())?,)*
                    };
                    // Never unloaded: the functions are used until the program ends.
                    std::mem::forget(lib);
                    Ok(functions)
                }
            }
        }
    };
}

library! {
    pw_init: fn(*mut c_int, *mut c_void);
    pw_thread_loop_new: fn(*const c_char, *const c_void) -> Ptr;
    pw_thread_loop_get_loop: fn(Ptr) -> Ptr;
    pw_thread_loop_start: fn(Ptr) -> c_int;
    pw_thread_loop_stop: fn(Ptr);
    pw_thread_loop_lock: fn(Ptr);
    pw_thread_loop_unlock: fn(Ptr);
    pw_thread_loop_destroy: fn(Ptr);
    pw_context_new: fn(Ptr, Ptr, usize) -> Ptr;
    pw_context_connect_fd: fn(Ptr, c_int, Ptr, usize) -> Ptr;
    pw_context_destroy: fn(Ptr);
    pw_properties_new_string: fn(*const c_char) -> Ptr;
    pw_stream_new: fn(Ptr, *const c_char, Ptr) -> Ptr;
    pw_stream_add_listener: fn(Ptr, *mut SpaHook, *const StreamEvents, *mut c_void);
    pw_stream_connect: fn(Ptr, c_int, u32, c_int, *const *const c_void, u32) -> c_int;
    pw_stream_update_params: fn(Ptr, *const *const c_void, u32) -> c_int;
    pw_stream_dequeue_buffer: fn(Ptr) -> *mut PwBuffer;
    pw_stream_queue_buffer: fn(Ptr, *mut PwBuffer) -> c_int;
    pw_stream_destroy: fn(Ptr);
}

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(|| {
        let lib = Lib::load()?;
        unsafe { (lib.pw_init)(null_mut(), null_mut()) };
        Ok(lib)
    })
    .as_ref()
    .map_err(Clone::clone)
}

// ---------------------------------------------------------------------------------------------
// Parameters ("pods", spa/pod/pod.h): size, type, contents, padded to 8 bytes

mod pod {
    const ID: u32 = 3;
    const INT: u32 = 4;
    #[cfg(test)]
    const RECTANGLE: u32 = 10;
    const FRACTION: u32 = 11;
    const OBJECT: u32 = 15;
    const CHOICE: u32 = 19;

    const CHOICE_RANGE: u32 = 1;
    const CHOICE_ENUM: u32 = 3;
    const CHOICE_FLAGS: u32 = 4;

    const OBJECT_FORMAT: u32 = 0x40003;
    const OBJECT_BUFFERS: u32 = 0x40004;
    const OBJECT_META: u32 = 0x40005;

    /// `enum spa_param_type`.
    const PARAM_ENUM_FORMAT: u32 = 3;
    pub const PARAM_FORMAT: u32 = 4;
    const PARAM_BUFFERS: u32 = 5;
    const PARAM_META: u32 = 6;

    const KEY_MEDIA_TYPE: u32 = 1;
    const KEY_MEDIA_SUBTYPE: u32 = 2;
    const KEY_VIDEO_FORMAT: u32 = 0x20001;
    const KEY_VIDEO_SIZE: u32 = 0x20003;
    const KEY_VIDEO_FRAMERATE: u32 = 0x20004;
    const KEY_VIDEO_MAX_FRAMERATE: u32 = 0x20005;

    /// `enum spa_video_format`: the 8-bit formats with 4 bytes per pixel.
    pub const RGBX: u32 = 7;
    pub const BGRX: u32 = 8;
    pub const XRGB: u32 = 9;
    pub const XBGR: u32 = 10;
    pub const RGBA: u32 = 11;
    pub const BGRA: u32 = 12;
    pub const ARGB: u32 = 13;
    pub const ABGR: u32 = 14;

    pub const META_HEADER: u32 = 1;

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_ne_bytes()).collect()
    }

    fn pod(kind: u32, body: &[u8]) -> Vec<u8> {
        let mut v = words(&[body.len() as u32, kind]);
        v.extend(body);
        v.resize(v.len().next_multiple_of(8), 0);
        v
    }

    /// Several values to choose from; each has `size` bytes.
    fn choice(how: u32, kind: u32, size: u32, values: &[u32]) -> Vec<u8> {
        let mut body = words(&[how, 0, size, kind]);
        body.extend(words(values));
        pod(CHOICE, &body)
    }

    fn object(kind: u32, id: u32, props: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut body = words(&[kind, id]);
        for (key, value) in props {
            body.extend(words(&[*key, 0]));
            body.extend(value);
        }
        pod(OBJECT, &body)
    }

    /// The pictures the macro can read. No format modifier, so they come in ordinary memory instead
    /// of the graphics card's. And no size: KWin offers to resize a virtual screen to what the
    /// other side wants, and any size named here would be taken as that.
    pub fn formats() -> Vec<u8> {
        // The first one is the default.
        let known = [BGRX, BGRX, BGRA, RGBX, RGBA, XRGB, XBGR, ARGB, ABGR];
        let props = [
            (KEY_MEDIA_TYPE, pod(ID, &words(&[2]))),    // video
            (KEY_MEDIA_SUBTYPE, pod(ID, &words(&[1]))), // raw
            (KEY_VIDEO_FORMAT, choice(CHOICE_ENUM, ID, 4, &known)),
            // 0 = whenever something changes. The upper limit keeps a 240 Hz monitor from being
            // copied 240 times a second.
            (KEY_VIDEO_FRAMERATE, choice(CHOICE_RANGE, FRACTION, 8, &[0, 1, 0, 1, 1000, 1])),
            (KEY_VIDEO_MAX_FRAMERATE, choice(CHOICE_RANGE, FRACTION, 8, &[60, 1, 1, 1, 60, 1])),
        ];
        object(OBJECT_FORMAT, PARAM_ENUM_FORMAT, &props)
    }

    /// Buffers in ordinary memory (`MemPtr` or `MemFd`), enough of them to keep one back.
    pub fn buffers() -> Vec<u8> {
        let props =
            [(1, choice(CHOICE_RANGE, INT, 4, &[4, 3, 16])), (6, choice(CHOICE_FLAGS, INT, 4, &[(1 << 1) | (1 << 2)]))];
        object(OBJECT_BUFFERS, PARAM_BUFFERS, &props)
    }

    /// Ask for the header that marks broken pictures.
    pub fn header_meta() -> Vec<u8> {
        let props = [(1, pod(ID, &words(&[META_HEADER]))), (2, pod(INT, &words(&[32])))];
        object(OBJECT_META, PARAM_META, &props)
    }

    /// Format and size from the format the two sides agreed on.
    pub fn read_format(data: &[u8]) -> Option<(u32, i32, i32)> {
        let word = |at: usize| Some(u32::from_ne_bytes(data.get(at..at + 4)?.try_into().ok()?));
        let end = 8 + word(0)? as usize;
        if word(4)? != OBJECT {
            return None;
        }
        let (mut format, mut size) = (None, None);
        let mut at = 16;
        while at + 16 <= end {
            let (key, len, kind) = (word(at)?, word(at + 8)? as usize, word(at + 12)?);
            // A single value can still be wrapped in a choice.
            let value = if kind == CHOICE { at + 32 } else { at + 16 };
            match key {
                KEY_VIDEO_FORMAT => format = word(value),
                KEY_VIDEO_SIZE => size = Some((word(value)? as i32, word(value + 4)? as i32)),
                _ => {}
            }
            at += 16 + len.next_multiple_of(8);
        }
        let (w, h) = size?;
        Some((format?, w, h))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn format_round_trip() {
            // What a compositor answers: single values, one of them wrapped in a choice.
            let props = [
                (KEY_MEDIA_TYPE, pod(ID, &words(&[2]))),
                (KEY_MEDIA_SUBTYPE, pod(ID, &words(&[1]))),
                (KEY_VIDEO_FORMAT, choice(0, ID, 4, &[BGRA])),
                (KEY_VIDEO_SIZE, pod(RECTANGLE, &words(&[2560, 1440]))),
                (KEY_VIDEO_FRAMERATE, pod(FRACTION, &words(&[0, 1]))),
            ];
            let answer = object(OBJECT_FORMAT, PARAM_FORMAT, &props);
            assert_eq!(answer.len() % 8, 0);
            assert_eq!(read_format(&answer), Some((BGRA, 2560, 1440)));
            assert_eq!(read_format(&answer[..40]), None);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The stream

/// What the callbacks and `grab` share. Only touched on the loop's thread or with its lock held.
struct Shared {
    lib: &'static Lib,
    stream: Ptr,
    format: Option<(u32, i32, i32)>,
    /// The newest picture. It goes back to the compositor when the next one is there.
    newest: *mut PwBuffer,
    lost: bool,
}

pub struct Stream {
    lib: &'static Lib,
    thread_loop: Ptr,
    context: Ptr,
    shared: *mut Shared,
    // Both are referenced by the library for as long as the stream exists.
    hook: Box<SpaHook>,
    events: Box<StreamEvents>,
}

// The pointers are only used with the thread loop's lock held.
unsafe impl Send for Stream {}
unsafe impl Sync for Stream {}

extern "C" fn on_state_changed(data: *mut c_void, _old: c_int, state: c_int, error: *const c_char) {
    let shared = unsafe { &mut *data.cast::<Shared>() };
    if state <= PW_STREAM_STATE_UNCONNECTED {
        shared.lost = true;
        if !error.is_null() {
            tracing::warn!("screen sharing: {}", unsafe { CStr::from_ptr(error) }.to_string_lossy());
        }
    }
}

extern "C" fn on_param_changed(data: *mut c_void, id: u32, param: *const c_void) {
    if id != pod::PARAM_FORMAT || param.is_null() {
        return;
    }
    let shared = unsafe { &mut *data.cast::<Shared>() };
    let bytes = unsafe {
        let len = 8 + param.cast::<u32>().read() as usize;
        std::slice::from_raw_parts(param.cast::<u8>(), len)
    };
    shared.format = pod::read_format(bytes);
    let (buffers, header) = (pod::buffers(), pod::header_meta());
    let params = [buffers.as_ptr().cast::<c_void>(), header.as_ptr().cast()];
    unsafe { (shared.lib.pw_stream_update_params)(shared.stream, params.as_ptr(), params.len() as u32) };
}

extern "C" fn on_remove_buffer(data: *mut c_void, buffer: *mut PwBuffer) {
    let shared = unsafe { &mut *data.cast::<Shared>() };
    if shared.newest == buffer {
        shared.newest = null_mut();
    }
}

extern "C" fn on_process(data: *mut c_void) {
    let shared = unsafe { &mut *data.cast::<Shared>() };
    loop {
        let buffer = unsafe { (shared.lib.pw_stream_dequeue_buffer)(shared.stream) };
        if buffer.is_null() {
            return;
        }
        let done = if unsafe { has_picture(buffer) } { std::mem::replace(&mut shared.newest, buffer) } else { buffer };
        if !done.is_null() {
            unsafe { (shared.lib.pw_stream_queue_buffer)(shared.stream, done) };
        }
    }
}

unsafe fn has_picture(buffer: *mut PwBuffer) -> bool {
    unsafe {
        let b = &*(*buffer).buffer;
        for i in 0..b.n_metas as usize {
            let meta = &*b.metas.add(i);
            if meta.kind == pod::META_HEADER
                && !meta.data.is_null()
                && meta.data.cast::<u32>().read() & HEADER_FLAG_CORRUPTED != 0
            {
                return false;
            }
        }
        if b.n_datas == 0 {
            return false;
        }
        let d = &*b.datas;
        !d.data.is_null() && !d.chunk.is_null() && (*d.chunk).size > 0 && (*d.chunk).flags & CHUNK_FLAG_CORRUPTED == 0
    }
}

impl Stream {
    /// Connect to the monitor's stream `node` on the PipeWire connection `fd`.
    pub fn open(fd: OwnedFd, node: u32) -> Result<Stream, String> {
        let lib = lib()?;
        unsafe {
            let thread_loop = (lib.pw_thread_loop_new)(c"claudesmacro-screen".as_ptr(), null());
            if thread_loop.is_null() {
                return Err("PipeWire's loop could not be created".into());
            }
            // Without the realtime module, which a screen capture doesn't need: it gives the whole
            // program a limit on realtime CPU time, and Sober started by the macro would inherit it.
            let props = (lib.pw_properties_new_string)(c"module.rt=false".as_ptr());
            let context = (lib.pw_context_new)((lib.pw_thread_loop_get_loop)(thread_loop), props, 0);
            if context.is_null() {
                (lib.pw_thread_loop_destroy)(thread_loop);
                return Err("PipeWire's context could not be created".into());
            }
            let shared = Box::new(Shared { lib, stream: null_mut(), format: None, newest: null_mut(), lost: false });
            let events = Box::new(StreamEvents {
                version: 2,
                destroy: None,
                state_changed: Some(on_state_changed),
                control_info: None,
                io_changed: None,
                param_changed: Some(on_param_changed),
                add_buffer: None,
                remove_buffer: Some(on_remove_buffer),
                process: Some(on_process),
                drained: None,
                command: None,
                trigger_done: None,
            });
            // From here on, dropping `stream` cleans up.
            let hook = Box::new(std::mem::zeroed());
            let mut stream = Stream { lib, thread_loop, context, shared: Box::into_raw(shared), hook, events };
            if (lib.pw_thread_loop_start)(thread_loop) < 0 {
                return Err("PipeWire's thread could not be started".into());
            }
            (lib.pw_thread_loop_lock)(thread_loop);
            let connected = stream.connect(fd, node);
            (lib.pw_thread_loop_unlock)(thread_loop);
            connected.map(|()| stream)
        }
    }

    /// With the loop's lock held.
    unsafe fn connect(&mut self, fd: OwnedFd, node: u32) -> Result<(), String> {
        let lib = self.lib;
        unsafe {
            // The connection closes the file descriptor itself.
            let core = (lib.pw_context_connect_fd)(self.context, fd.into_raw_fd(), null_mut(), 0);
            if core.is_null() {
                return Err(format!("PipeWire refused the connection ({})", std::io::Error::last_os_error()));
            }
            // Without "dont-reconnect", a stream whose screen is gone only pauses, and waits for another one. With it,
            // it ends, which is how `is_lost` notices.
            let props = c"media.type=Video media.category=Capture media.role=Screen node.dont-reconnect=true";
            let props = (lib.pw_properties_new_string)(props.as_ptr());
            let stream = (lib.pw_stream_new)(core, c"claudesmacro".as_ptr(), props);
            if stream.is_null() {
                return Err("PipeWire's stream could not be created".into());
            }
            (*self.shared).stream = stream;
            (lib.pw_stream_add_listener)(stream, &mut *self.hook, &*self.events, self.shared.cast());
            let formats = pod::formats();
            let params = [formats.as_ptr().cast::<c_void>()];
            let flags = PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS;
            match (lib.pw_stream_connect)(stream, PW_DIRECTION_INPUT, node, flags, params.as_ptr(), 1) {
                r if r < 0 => Err(format!("PipeWire's stream: {}", std::io::Error::from_raw_os_error(-r))),
                _ => Ok(()),
            }
        }
    }

    fn locked<T>(&self, f: impl FnOnce(&Shared) -> T) -> T {
        unsafe {
            (self.lib.pw_thread_loop_lock)(self.thread_loop);
            let out = f(&*self.shared);
            (self.lib.pw_thread_loop_unlock)(self.thread_loop);
            out
        }
    }

    /// Size of the pictures, once the first one is there.
    pub fn size(&self) -> Option<(i32, i32)> {
        self.locked(|s| s.format.filter(|_| !s.newest.is_null()).map(|(_, w, h)| (w, h)))
    }

    /// The compositor ended the stream.
    pub fn is_lost(&self) -> bool {
        self.locked(|s| s.lost)
    }

    /// Copy a part of the newest picture. What lies outside it comes back black.
    pub fn grab(&self, r: Rect) -> Option<Frame> {
        self.locked(|s| {
            let (format, w, h) = s.format?;
            if s.newest.is_null() {
                return None;
            }
            let picture = unsafe {
                let data = &*(*(*s.newest).buffer).datas;
                let chunk = &*data.chunk;
                let offset = chunk.offset.checked_rem(data.maxsize)? as usize;
                let len = (chunk.size as usize).min(data.maxsize as usize - offset);
                let stride = if chunk.stride > 0 { chunk.stride as usize } else { w as usize * 4 };
                let bytes = std::slice::from_raw_parts(data.data.cast::<u8>().add(offset), len);
                Picture { bytes, stride, size: (w, h), format }
            };
            picture.crop(r)
        })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            (self.lib.pw_thread_loop_stop)(self.thread_loop);
            let stream = (*self.shared).stream;
            if !stream.is_null() {
                (self.lib.pw_stream_destroy)(stream);
            }
            (self.lib.pw_context_destroy)(self.context);
            (self.lib.pw_thread_loop_destroy)(self.thread_loop);
            drop(Box::from_raw(self.shared));
        }
    }
}

struct Picture<'a> {
    bytes: &'a [u8],
    stride: usize,
    size: (i32, i32),
    format: u32,
}

impl Picture<'_> {
    fn crop(&self, r: Rect) -> Option<Frame> {
        let (x0, y0) = (r.x.max(0), r.y.max(0));
        let (x1, y1) = ((r.x + r.w).min(self.size.0), (r.y + r.h).min(self.size.1));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        // Where blue, green and red are in a pixel.
        let (b, g, red) = match self.format {
            pod::BGRX | pod::BGRA => (0, 1, 2),
            pod::RGBX | pod::RGBA => (2, 1, 0),
            pod::XRGB | pod::ARGB => (3, 2, 1),
            pod::XBGR | pod::ABGR => (1, 2, 3),
            _ => return None,
        };
        let row = r.w as usize * 4;
        let mut bgra = vec![0u8; row * r.h as usize];
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        for y in y0..y1 {
            let start = y as usize * self.stride + x0 as usize * 4;
            let src = self.bytes.get(start..start + (x1 - x0) as usize * 4)?;
            let at = (y - r.y) as usize * row + (x0 - r.x) as usize * 4;
            for (s, d) in src.chunks_exact(4).zip(bgra[at..].chunks_exact_mut(4)) {
                d[..3].copy_from_slice(&[s[b], s[g], s[red]]);
            }
        }
        Some(Frame { rect: r, bgra })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_and_converts() {
        // 2x2 pixels in rows of 12 bytes: red, green / blue, white.
        let bgrx = [
            0, 0, 255, 0, 0, 255, 0, 0, 9, 9, 9, 9, //
            255, 0, 0, 0, 255, 255, 255, 0, 9, 9, 9, 9,
        ];
        let p = Picture { bytes: &bgrx, stride: 12, size: (2, 2), format: pod::BGRX };
        let f = p.crop(Rect::new(0, 0, 2, 2)).unwrap();
        assert_eq!(f.local(0, 0), Some([255, 0, 0]));
        assert_eq!(f.local(1, 0), Some([0, 255, 0]));
        assert_eq!(f.local(0, 1), Some([0, 0, 255]));
        assert_eq!(f.local(1, 1), Some([255, 255, 255]));
        // Hanging off a corner: the outside is black.
        let f = p.crop(Rect::new(1, 1, 3, 3)).unwrap();
        assert_eq!(f.local(0, 0), Some([255, 255, 255]));
        assert_eq!(f.local(1, 0), Some([0, 0, 0]));
        assert_eq!(f.bgra.len(), 3 * 3 * 4);
        assert!(p.crop(Rect::new(2, 0, 5, 5)).is_none());
        // The same red pixel in the other byte orders.
        for (format, px) in [
            (pod::RGBA, [255, 0, 0, 7]),
            (pod::ARGB, [7, 255, 0, 0]),
            (pod::ABGR, [7, 0, 0, 255]),
            (pod::BGRA, [0, 0, 255, 7]),
        ] {
            let p = Picture { bytes: &px, stride: 4, size: (1, 1), format };
            assert_eq!(p.crop(Rect::new(0, 0, 1, 1)).unwrap().local(0, 0), Some([255, 0, 0]), "{format}");
        }
        // Less data than the size promises is refused, not read out of bounds.
        let p = Picture { bytes: &bgrx[..16], stride: 12, size: (2, 2), format: pod::BGRX };
        assert!(p.crop(Rect::new(0, 0, 2, 2)).is_none());
    }
}
