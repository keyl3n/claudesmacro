//! One thread hosting the global hotkeys and the low-level keyboard/mouse hooks.
//!
//! - Hotkeys (`RegisterHotKey`, `MOD_NOREPEAT`): start / pause / stop / pick / record-stop.
//! - Hooks track the time of the last *physical* input (injected events are ignored) and, while a
//!   path is being recorded, forward physical key events. Hook procs only touch atomics/channels:
//!   Windows silently removes slow low-level hooks.
//! - Recorded keys are timestamped with the high-resolution clock inside the hook. The hook's own
//!   `time` field is the system tick, which only moves every 15.6 ms; that was enough to make long
//!   recorded walks drift. The thread runs at high priority so the hook is called (and the time
//!   taken) right when the key changes.

use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, LLMHF_INJECTED,
    LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_SYSKEYDOWN,
};
use windows::core::PCWSTR;

use crate::config::HotkeyConfig;
use crate::platform::keys::vk_from_name;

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
    /// When the hook saw the key (high-resolution clock).
    pub at: Instant,
}

static LAST_PHYSICAL_MS: AtomicU64 = AtomicU64::new(0);
static RECORDING: AtomicBool = AtomicBool::new(false);
static KEY_TX: OnceLock<Sender<RawKey>> = OnceLock::new();

const MSG_REBIND: u32 = WM_APP + 1;
const MSG_QUIT: u32 = WM_APP + 2;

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

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let injected = kb.flags.contains(LLKHF_INJECTED) || kb.flags.contains(LLKHF_LOWER_IL_INJECTED);
            if !injected {
                LAST_PHYSICAL_MS.store(crate::util::unix_now_ms(), Ordering::Relaxed);
                if RECORDING.load(Ordering::Relaxed) {
                    let at = Instant::now();
                    let msg = wparam.0 as u32;
                    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                    if let Some(tx) = KEY_TX.get() {
                        let _ = tx.try_send(RawKey { vk: kb.vkCode as u16, down, at });
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if ms.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) == 0 {
                LAST_PHYSICAL_MS.store(crate::util::unix_now_ms(), Ordering::Relaxed);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

pub struct Listener {
    thread_id: Arc<AtomicU32>,
    hotkeys: Arc<Mutex<HotkeyConfig>>,
    pub events: Receiver<ListenerEvent>,
    pub keys: Receiver<RawKey>,
    /// Hotkeys that could not be registered (already used by another app).
    pub errors: Arc<Mutex<Vec<String>>>,
}

fn register_all(cfg: &HotkeyConfig, errors: &Mutex<Vec<String>>) {
    let mut errs = Vec::new();
    for (id, name) in [(1, &cfg.start), (2, &cfg.pause), (3, &cfg.stop), (4, &cfg.pick), (5, &cfg.record_stop)] {
        unsafe {
            let _ = UnregisterHotKey(None, id);
        }
        if name.trim().is_empty() {
            continue;
        }
        match vk_from_name(name) {
            Some(vk) => unsafe {
                if RegisterHotKey(None, id, MOD_NOREPEAT, vk as u32).is_err() {
                    errs.push(format!("Hotkey {name} is already used by another program."));
                }
            },
            None => errs.push(format!("Unknown hotkey name: {name}")),
        }
    }
    *errors.lock() = errs;
}

impl Listener {
    pub fn start(hotkeys: HotkeyConfig) -> Listener {
        let (ev_tx, ev_rx) = unbounded();
        let (key_tx, key_rx) = unbounded();
        let _ = KEY_TX.set(key_tx);
        let thread_id = Arc::new(AtomicU32::new(0));
        let hotkeys = Arc::new(Mutex::new(hotkeys));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let (tid, hk, errs) = (thread_id.clone(), hotkeys.clone(), errors.clone());
        std::thread::Builder::new()
            .name("listener".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                tid.store(GetCurrentThreadId(), Ordering::SeqCst);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                register_all(&hk.lock(), &errs);
                let module = GetModuleHandleW(PCWSTR::null()).ok().map(|m| HINSTANCE(m.0));
                let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0).ok();
                let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0).ok();
                if kb.is_none() || ms.is_none() {
                    errs.lock().push("Could not install input hooks (activity detection / recording disabled).".into());
                }
                loop {
                    let r = GetMessageW(&mut msg, None, 0, 0);
                    if r.0 <= 0 {
                        break;
                    }
                    match msg.message {
                        WM_HOTKEY => {
                            let ev = match msg.wParam.0 {
                                1 => Some(ListenerEvent::Start),
                                2 => Some(ListenerEvent::Pause),
                                3 => Some(ListenerEvent::Stop),
                                4 => {
                                    let (x, y) = crate::platform::input::cursor_pos();
                                    Some(ListenerEvent::Pick { x, y })
                                }
                                5 => Some(ListenerEvent::RecordStop),
                                _ => None,
                            };
                            if let Some(ev) = ev {
                                let _ = ev_tx.send(ev);
                            }
                        }
                        MSG_REBIND => register_all(&hk.lock(), &errs),
                        MSG_QUIT => break,
                        _ => {}
                    }
                }
                for id in 1..=5 {
                    let _ = UnregisterHotKey(None, id);
                }
                if let Some(h) = kb {
                    let _ = UnhookWindowsHookEx(h);
                }
                if let Some(h) = ms {
                    let _ = UnhookWindowsHookEx(h);
                }
            })
            .expect("spawn listener thread");
        Listener { thread_id, hotkeys, events: ev_rx, keys: key_rx, errors }
    }

    pub fn rebind(&self, hotkeys: HotkeyConfig) {
        *self.hotkeys.lock() = hotkeys;
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, MSG_REBIND, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Start/stop forwarding physical key events (path recording). Clears stale events on start.
    pub fn set_recording(&self, on: bool) {
        if on {
            while self.keys.try_recv().is_ok() {}
        }
        RECORDING.store(on, Ordering::SeqCst);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, MSG_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
