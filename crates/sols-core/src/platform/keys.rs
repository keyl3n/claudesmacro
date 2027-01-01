//! Key names <-> virtual-key codes.
//!
//! Windows virtual-key codes are the macro's key identity on every system (recorded paths store
//! key names, which map to them). The Linux and macOS backends translate to and from their own
//! codes with the tables at the end of this file.

pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_LMENU: u16 = 0xA4;
/// Left Windows key; the Command key on macOS.
pub const VK_LWIN: u16 = 0x5B;
pub const VK_OEM_5: u16 = 0xDC; // backslash

/// Virtual-key code for a key name ("w", "space", "esc", "f1", "\\", ...).
pub fn vk_from_name(name: &str) -> Option<u16> {
    let n = name.trim().to_lowercase();
    if n.chars().count() == 1 {
        let c = n.chars().next()?;
        if c.is_ascii_lowercase() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
        return match c {
            ' ' => Some(VK_SPACE),
            '\\' => Some(VK_OEM_5),
            '/' => Some(0xBF),
            '.' => Some(0xBE),
            ',' => Some(0xBC),
            '-' => Some(0xBD),
            '=' => Some(0xBB),
            ';' => Some(0xBA),
            '\'' => Some(0xDE),
            '[' => Some(0xDB),
            ']' => Some(0xDD),
            '`' => Some(0xC0),
            _ => None,
        };
    }
    if let Some(rest) = n.strip_prefix('f')
        && let Ok(k) = rest.parse::<u16>()
        && (1..=24).contains(&k)
    {
        return Some(0x70 + k - 1);
    }
    Some(match n.as_str() {
        "space" => VK_SPACE,
        "enter" | "return" => VK_RETURN,
        "esc" | "escape" => VK_ESCAPE,
        "tab" => VK_TAB,
        "backspace" | "back" => VK_BACK,
        "shift" | "lshift" => VK_LSHIFT,
        "ctrl" | "control" | "lctrl" => VK_LCONTROL,
        "alt" | "lalt" => VK_LMENU,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "delete" | "del" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "backslash" => VK_OEM_5,
        "slash" => 0xBF,
        _ => return None,
    })
}

/// Name for a virtual-key code (used when recording paths).
pub fn name_from_vk(vk: u16) -> Option<String> {
    Some(match vk {
        0x41..=0x5A => ((vk as u8) as char).to_ascii_lowercase().to_string(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        VK_SPACE => "space".into(),
        VK_RETURN => "enter".into(),
        VK_ESCAPE => "esc".into(),
        VK_TAB => "tab".into(),
        VK_BACK => "backspace".into(),
        0x10 | VK_LSHIFT | 0xA1 => "shift".into(),
        0x11 | VK_LCONTROL | 0xA3 => "ctrl".into(),
        0x12 | VK_LMENU | 0xA5 => "alt".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0x70..=0x87 => format!("f{}", vk - 0x70 + 1),
        VK_OEM_5 => "\\".into(),
        _ => return None,
    })
}

/// A key with the modifiers held down for it, such as "Alt+F10".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub modifiers: Vec<u16>,
    pub key: u16,
}

impl KeyCombo {
    /// "Alt+F10", "ctrl + shift + s", "F8". `None` when it isn't modifiers followed by one other key.
    pub fn parse(text: &str) -> Option<KeyCombo> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = vk_from_name(parts.pop().filter(|k| !k.is_empty())?)?;
        if [VK_LSHIFT, VK_LCONTROL, VK_LMENU].contains(&key) {
            return None;
        }
        let mut modifiers = Vec::new();
        for part in parts {
            let vk = match part.to_lowercase().as_str() {
                "ctrl" | "control" => VK_LCONTROL,
                "shift" => VK_LSHIFT,
                "alt" | "option" => VK_LMENU,
                "win" | "windows" | "super" | "cmd" | "command" => VK_LWIN,
                _ => return None,
            };
            if !modifiers.contains(&vk) {
                modifiers.push(vk);
            }
        }
        Some(KeyCombo { modifiers, key })
    }

    /// What this key does in Roblox or in the game, if it's one of theirs.
    pub fn in_roblox(&self) -> Option<&'static str> {
        if !self.modifiers.is_empty() {
            return None;
        }
        const F9: u16 = 0x78;
        const F11: u16 = 0x7A;
        const F12: u16 = 0x7B;
        const SLASH: u16 = 0xBF;
        const LEFT_TO_DOWN: std::ops::RangeInclusive<u16> = 0x25..=0x28;
        Some(match self.key {
            F9 => "opens Roblox's developer console in front of the game",
            F11 => "switches Roblox between fullscreen and a window",
            F12 => "takes a screenshot in Roblox",
            VK_ESCAPE => "opens Roblox's menu",
            VK_TAB => "opens Roblox's player list",
            VK_OEM_5 => "starts Roblox's menu navigation",
            SLASH => "opens Roblox's chat",
            VK_SPACE | VK_RETURN => "is used by the game",
            k if LEFT_TO_DOWN.contains(&k) || (b'A' as u16..=b'Z' as u16).contains(&k) => "is used by the game",
            k if (b'0' as u16..=b'9' as u16).contains(&k) => "is used by the game",
            _ => return None,
        })
    }
}

/// Keys other than letters, digits and F-keys: (virtual key, X11 keysym, macOS key code).
/// The generic Shift/Ctrl/Alt codes (0x10..0x12) are sent as the left key.
#[cfg_attr(windows, allow(dead_code))]
const NATIVE_KEYS: &[(u16, u32, u16)] = &[
    (VK_BACK, 0xFF08, 51),
    (VK_TAB, 0xFF09, 48),
    (VK_RETURN, 0xFF0D, 36),
    (VK_ESCAPE, 0xFF1B, 53),
    (VK_SPACE, 0x20, 49),
    (VK_LSHIFT, 0xFFE1, 56),
    (0xA1, 0xFFE2, 60),
    (VK_LCONTROL, 0xFFE3, 59),
    (0xA3, 0xFFE4, 62),
    (VK_LMENU, 0xFFE9, 58),
    (0xA5, 0xFFEA, 61),
    (VK_LWIN, 0xFFEB, 55),
    (0x10, 0xFFE1, 56),
    (0x11, 0xFFE3, 59),
    (0x12, 0xFFE9, 58),
    (0x25, 0xFF51, 123), // left
    (0x26, 0xFF52, 126), // up
    (0x27, 0xFF53, 124), // right
    (0x28, 0xFF54, 125), // down
    (0x2E, 0xFFFF, 117), // delete
    (0x24, 0xFF50, 115), // home
    (0x23, 0xFF57, 119), // end
    (0x21, 0xFF55, 116), // page up
    (0x22, 0xFF56, 121), // page down
    (VK_OEM_5, 0x5C, 42),
    (0xBF, 0x2F, 44), // /
    (0xBE, 0x2E, 47), // .
    (0xBC, 0x2C, 43), // ,
    (0xBD, 0x2D, 27), // -
    (0xBB, 0x3D, 24), // =
    (0xBA, 0x3B, 41), // ;
    (0xDE, 0x27, 39), // '
    (0xDB, 0x5B, 33), // [
    (0xDD, 0x5D, 30), // ]
    (0xC0, 0x60, 50), // `
];

/// macOS key codes of the letters A-Z (ANSI layout positions).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_LETTERS: [u16; 26] =
    [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
/// macOS key codes of the digits 0-9.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
/// macOS key codes of F1-F20.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_FKEYS: [u16; 20] =
    [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];

/// The key that types an ASCII character on a US keyboard, and whether Shift is held for it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn us_key_for_char(ch: char) -> Option<(u16, bool)> {
    const SHIFTED_DIGITS: &str = ")!@#$%^&*(";
    // (unshifted, shifted) symbols of the punctuation keys.
    const PUNCTUATION: &[(char, char)] = &[
        ('-', '_'),
        ('=', '+'),
        ('[', '{'),
        (']', '}'),
        ('\\', '|'),
        (';', ':'),
        ('\'', '"'),
        (',', '<'),
        ('.', '>'),
        ('/', '?'),
        ('`', '~'),
    ];
    if ch == ' ' {
        return Some((VK_SPACE, false));
    }
    if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
        return vk_from_name(&ch.to_string()).map(|vk| (vk, false));
    }
    if ch.is_ascii_uppercase() {
        return Some((ch as u16, true));
    }
    if let Some(i) = SHIFTED_DIGITS.find(ch) {
        return Some((0x30 + i as u16, true));
    }
    let (plain, shifted) = PUNCTUATION.iter().find(|(a, b)| *a == ch || *b == ch)?;
    vk_from_name(&plain.to_string()).map(|vk| (vk, *shifted == ch))
}

/// X11 keysym for a virtual key (the unshifted symbol: lowercase letters).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn x11_keysym(vk: u16) -> Option<u32> {
    match vk {
        0x41..=0x5A => Some(vk as u32 + 0x20),
        0x30..=0x39 => Some(vk as u32),
        0x70..=0x87 => Some(0xFFBE + (vk as u32 - 0x70)),
        _ => NATIVE_KEYS.iter().find(|k| k.0 == vk).map(|k| k.1),
    }
}

/// Virtual key for an X11 keysym (either letter case).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn vk_from_x11_keysym(sym: u32) -> Option<u16> {
    match sym {
        0x61..=0x7A => Some(sym as u16 - 0x20),
        0x41..=0x5A | 0x30..=0x39 => Some(sym as u16),
        0xFFBE..=0xFFD5 => Some(0x70 + (sym - 0xFFBE) as u16),
        _ => NATIVE_KEYS.iter().find(|k| k.1 == sym).map(|k| k.0),
    }
}

/// macOS virtual key code (`kVK_*`) for a virtual key.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_keycode(vk: u16) -> Option<u16> {
    match vk {
        0x41..=0x5A => Some(MAC_LETTERS[(vk - 0x41) as usize]),
        0x30..=0x39 => Some(MAC_DIGITS[(vk - 0x30) as usize]),
        0x70..=0x83 => Some(MAC_FKEYS[(vk - 0x70) as usize]),
        _ => NATIVE_KEYS.iter().find(|k| k.0 == vk).map(|k| k.2),
    }
}

/// Virtual key for a macOS virtual key code.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn vk_from_mac_keycode(code: u16) -> Option<u16> {
    if let Some(i) = MAC_LETTERS.iter().position(|c| *c == code) {
        return Some(0x41 + i as u16);
    }
    if let Some(i) = MAC_DIGITS.iter().position(|c| *c == code) {
        return Some(0x30 + i as u16);
    }
    if let Some(i) = MAC_FKEYS.iter().position(|c| *c == code) {
        return Some(0x70 + i as u16);
    }
    NATIVE_KEYS.iter().find(|k| k.2 == code).map(|k| k.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combinations() {
        let combo = |modifiers: &[u16], key| Some(KeyCombo { modifiers: modifiers.to_vec(), key });
        assert_eq!(KeyCombo::parse("F8"), combo(&[], 0x77));
        assert_eq!(KeyCombo::parse(" alt + f10 "), combo(&[VK_LMENU], 0x79));
        assert_eq!(KeyCombo::parse("Win+Alt+G"), combo(&[VK_LWIN, VK_LMENU], 0x47));
        assert_eq!(KeyCombo::parse("Ctrl+Shift+S"), combo(&[VK_LCONTROL, VK_LSHIFT], 0x53));
        for free in ["F8", "F10", "Alt+F10", "Alt+F9", "Ctrl+Shift+S", "PageUp"] {
            assert_eq!(KeyCombo::parse(free).unwrap().in_roblox(), None, "{free}");
        }
        for taken in ["F9", "F11", "f12", "Esc", "Tab", "/", "W", "e", "Space", "3", "Up"] {
            assert!(KeyCombo::parse(taken).unwrap().in_roblox().is_some(), "{taken}");
        }
        for bad in ["", "+", "Alt+", "Alt", "F8+Alt", "Alt+Fancy", "F99"] {
            assert_eq!(KeyCombo::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn mapping() {
        assert_eq!(vk_from_name("w"), Some(0x57));
        assert_eq!(vk_from_name("F1"), Some(0x70));
        assert_eq!(vk_from_name("f12"), Some(0x7B));
        assert_eq!(vk_from_name("space"), Some(VK_SPACE));
        assert_eq!(vk_from_name("\\"), Some(VK_OEM_5));
        assert_eq!(vk_from_name("nope"), None);
        assert_eq!(name_from_vk(0x57).as_deref(), Some("w"));
        assert_eq!(name_from_vk(0x75).as_deref(), Some("f6"));
    }

    /// Every key a path or hotkey can name has a code on Linux and macOS, and a key recorded
    /// there comes back as the same name.
    #[test]
    fn native_codes_cover_every_named_key() {
        let mut names: Vec<String> = ('a'..='z').chain('0'..='9').map(|c| c.to_string()).collect();
        names.extend((1..=20).map(|n| format!("f{n}")));
        for n in [
            "space",
            "enter",
            "esc",
            "tab",
            "backspace",
            "shift",
            "ctrl",
            "alt",
            "left",
            "up",
            "right",
            "down",
            "delete",
            "home",
            "end",
            "pageup",
            "pagedown",
            "\\",
            "/",
            ".",
            ",",
            "-",
            "=",
            ";",
            "'",
            "[",
            "]",
            "`",
        ] {
            names.push(n.to_string());
        }
        for name in &names {
            let vk = vk_from_name(name).unwrap_or_else(|| panic!("no vk for {name}"));
            let sym = x11_keysym(vk).unwrap_or_else(|| panic!("no keysym for {name}"));
            assert_eq!(vk_from_x11_keysym(sym), Some(vk), "keysym round trip for {name}");
            let code = mac_keycode(vk).unwrap_or_else(|| panic!("no mac key code for {name}"));
            assert_eq!(vk_from_mac_keycode(code), Some(vk), "mac round trip for {name}");
        }
        // Each native code belongs to one key only (the generic modifiers share the left key's).
        let mut syms: Vec<u32> = NATIVE_KEYS.iter().filter(|k| !(0x10..=0x12).contains(&k.0)).map(|k| k.1).collect();
        let mut codes: Vec<u16> = NATIVE_KEYS.iter().filter(|k| !(0x10..=0x12).contains(&k.0)).map(|k| k.2).collect();
        codes.extend(MAC_LETTERS);
        codes.extend(MAC_DIGITS);
        codes.extend(MAC_FKEYS);
        let (n_syms, n_codes) = (syms.len(), codes.len());
        syms.sort_unstable();
        syms.dedup();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!((syms.len(), codes.len()), (n_syms, n_codes));
        // Typing: which key and whether Shift.
        assert_eq!(us_key_for_char('a'), Some((0x41, false)));
        assert_eq!(us_key_for_char('A'), Some((0x41, true)));
        assert_eq!(us_key_for_char('7'), Some((0x37, false)));
        assert_eq!(us_key_for_char('&'), Some((0x37, true)));
        assert_eq!(us_key_for_char(' '), Some((VK_SPACE, false)));
        assert_eq!(us_key_for_char('?'), Some((0xBF, true)));
        assert_eq!(us_key_for_char('\''), Some((0xDE, false)));
        assert_eq!(us_key_for_char('é'), None);
        // Spot checks against the system headers.
        assert_eq!(x11_keysym(vk_from_name("w").unwrap()), Some(0x77));
        assert_eq!(x11_keysym(vk_from_name("f8").unwrap()), Some(0xFFC5));
        assert_eq!(vk_from_x11_keysym(0x57), vk_from_name("w"));
        assert_eq!(mac_keycode(vk_from_name("w").unwrap()), Some(13));
        assert_eq!(mac_keycode(vk_from_name("e").unwrap()), Some(14));
        assert_eq!(mac_keycode(vk_from_name("f1").unwrap()), Some(122));
        assert_eq!(mac_keycode(vk_from_name("5").unwrap()), Some(23));
        assert_eq!(mac_keycode(vk_from_name("6").unwrap()), Some(22));
    }
}
