//! Key names <-> virtual-key codes.

pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_LMENU: u16 = 0xA4;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
