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
use std::sync::atomic::{AtomicU32, Ordering};

use crossbeam_channel::Sender;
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
use crate::platform::listener::{ListenerEvent, forward_key, hotkey_event, hotkey_slots, note_physical_input};

const MSG_REBIND: u32 = WM_APP + 1;
const MSG_QUIT: u32 = WM_APP + 2;

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let injected = kb.flags.contains(LLKHF_INJECTED) || kb.flags.contains(LLKHF_LOWER_IL_INJECTED);
            if !injected {
                note_physical_input();
                let msg = wparam.0 as u32;
                forward_key(kb.vkCode as u16, msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN);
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
                note_physical_input();
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn register_all(cfg: &HotkeyConfig, errors: &Mutex<Vec<String>>) {
    let mut errs = Vec::new();
    for (id, name) in hotkey_slots(cfg) {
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

pub struct Backend {
    thread_id: Arc<AtomicU32>,
}

impl Backend {
    pub fn spawn(
        hotkeys: Arc<Mutex<HotkeyConfig>>,
        errors: Arc<Mutex<Vec<String>>>,
        ev_tx: Sender<ListenerEvent>,
    ) -> Backend {
        let thread_id = Arc::new(AtomicU32::new(0));
        let (tid, hk, errs) = (thread_id.clone(), hotkeys, errors);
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
                            if let Some(ev) = hotkey_event(msg.wParam.0 as i32) {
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
        Backend { thread_id }
    }

    /// The hotkey configuration changed: register the new keys.
    pub fn rebind(&self) {
        self.post(MSG_REBIND);
    }

    fn post(&self, msg: u32) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.post(MSG_QUIT);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::config::HotkeyConfig;
    use crate::platform::listener::Listener;

    /// The listener thread starts, registers its hotkeys, installs the hooks and takes a new
    /// binding. Uses F-keys no keyboard has, so it can't collide with a running macro.
    #[test]
    fn starts_and_rebinds() {
        let keys = |a: &str, b: &str| HotkeyConfig {
            start: a.into(),
            pause: b.into(),
            stop: String::new(),
            pick: String::new(),
            record_stop: String::new(),
        };
        let listener = Listener::start(keys("F21", "F22"));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(*listener.errors.lock(), Vec::<String>::new());
        listener.rebind(keys("F23", "not-a-key"));
        let deadline = Instant::now() + Duration::from_secs(2);
        while listener.errors.lock().is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(*listener.errors.lock(), vec!["Unknown hotkey name: not-a-key".to_string()]);
        assert!(listener.events.try_recv().is_err());
    }
}
