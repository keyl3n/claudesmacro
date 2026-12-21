//! Which key types what: a table of key codes and the keysyms they produce.
//!
//! Key codes are X11's on both backends. The Linux input devices count from 8 lower
//! ([`EVDEV_OFFSET`]).

use std::time::Instant;

/// X11 key code = Linux input key code + 8.
pub const EVDEV_OFFSET: u8 = 8;

pub struct Keymap {
    pub min_keycode: u8,
    pub per_keycode: usize,
    pub keysyms: Vec<u32>,
    pub loaded: Instant,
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

/// Keysym of a character: Latin-1 maps directly, the rest of Unicode is offset by 0x01000000.
pub fn keysym_of(ch: char) -> u32 {
    let cp = ch as u32;
    if (0x20..=0x7E).contains(&cp) || (0xA0..=0xFF).contains(&cp) { cp } else { 0x0100_0000 + cp }
}
