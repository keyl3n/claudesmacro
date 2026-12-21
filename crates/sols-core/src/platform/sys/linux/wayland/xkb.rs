//! The keyboard layout, from the description the compositor hands to its clients.

use std::fs::File;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd};
use std::os::unix::fs::FileExt;
use std::time::Instant;

use xkbcommon_dl::{xkb_context_flags, xkb_keymap_compile_flags, xkb_keymap_format, xkbcommon_option};

use crate::platform::sys::keymap::Keymap;

/// Levels to read of each key: plain and with Shift.
const LEVELS: usize = 2;

/// A file that only exists in memory, filled with zeros.
pub fn anonymous_file(len: i64) -> std::io::Result<File> {
    let fd = unsafe { libc::memfd_create(c"claudesmacro".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    file.set_len(len as u64)?;
    Ok(file)
}

pub fn read_keymap(fd: BorrowedFd, size: usize) -> Result<Keymap, String> {
    // The file may be shared with other clients: read it at an offset instead of moving its
    // position. A duplicate keeps `File` from closing the original.
    let dup = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if dup < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut text = vec![0u8; size];
    unsafe { File::from_raw_fd(dup) }.read_exact_at(&mut text, 0).map_err(|e| e.to_string())?;
    text.truncate(text.iter().position(|b| *b == 0).unwrap_or(text.len()));
    parse_keymap(&text)
}

/// The first layout of a keymap in xkb's text format.
pub fn parse_keymap(text: &[u8]) -> Result<Keymap, String> {
    let xkb = xkbcommon_option().ok_or("libxkbcommon is not installed")?;
    unsafe {
        let context = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
        if context.is_null() {
            return Err("libxkbcommon could not start".into());
        }
        let keymap = (xkb.xkb_keymap_new_from_buffer)(
            context,
            text.as_ptr().cast(),
            text.len(),
            xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
            xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
        );
        (xkb.xkb_context_unref)(context);
        if keymap.is_null() {
            return Err("the layout could not be read".into());
        }
        let min = (xkb.xkb_keymap_min_keycode)(keymap).clamp(8, 255);
        let max = (xkb.xkb_keymap_max_keycode)(keymap).clamp(min, 255);
        let mut keysyms = Vec::with_capacity((max - min + 1) as usize * LEVELS);
        for key in min..=max {
            for level in 0..LEVELS as u32 {
                let mut syms = std::ptr::null();
                let n = (xkb.xkb_keymap_key_get_syms_by_level)(keymap, key, 0, level, &mut syms);
                keysyms.push(if n > 0 && !syms.is_null() { *syms } else { 0 });
            }
        }
        (xkb.xkb_keymap_unref)(keymap);
        Ok(Keymap { min_keycode: min as u8, per_keycode: LEVELS, keysyms, loaded: Instant::now() })
    }
}
