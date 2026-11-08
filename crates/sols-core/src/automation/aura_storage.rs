//! Unequipping the current aura through the Aura Storage window.
//!
//! The action button under the selected aura (the "Equip aura button" calibration point) reads
//! **Unequip** (pink lettering #FA6F85..#FF8DB1, outline #673846) while the selected aura is the
//! equipped one and **Equip** (green lettering #7CFA71..#99FF8D, outline #3A6837) when it isn't
//! (measured on game version 5.052).
//! The flow reads that button to know what a click will do and whether it worked, instead of
//! waiting for Roblox's status line, which can lag by many seconds. It never clicks the button
//! while it says Equip: that click is what put the aura back on when a slow status line made the
//! old flow try a second time.

use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::platform::capture::{self, Frame, rgb_close};

use super::ctx::{Ctx, Step, fail};

const UNEQUIP_OUTLINE: [u8; 3] = [0x67, 0x38, 0x46];
const EQUIP_OUTLINE: [u8; 3] = [0x3A, 0x68, 0x37];

/// The "Unequip" lettering: a pink gradient (#FA6F85..#FF8DB1). The blue share keeps a red glow
/// showing through the game world (#FF2030) out.
fn pink_text(p: [u8; 3]) -> bool {
    let [r, g, b] = p;
    r >= 0xE0 && (0x60..=0xC0).contains(&g) && (0x70..=0xE8).contains(&b) && b > g
}

/// The "Equip" lettering: a green gradient (#7CFA71..#99FF8D).
fn green_text(p: [u8; 3]) -> bool {
    let [r, g, b] = p;
    g >= 0xE0 && (0x60..=0xB8).contains(&r) && (0x50..=0xB0).contains(&b)
}

/// What the Aura Storage's action button says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuraButton {
    /// The selected aura is equipped; a click unequips it.
    Unequip,
    /// The selected aura isn't equipped; a click would equip it.
    Equip,
    /// No such button at the calibrated point (the storage isn't open).
    Missing,
}

/// Area around the calibrated button point that [`button_state`] looks at (the whole button
/// when the point is anywhere on it).
pub fn button_rect(p: (i32, i32)) -> Rect {
    Rect::new(p.0 - 130, p.1 - 16, 261, 33)
}

/// Read the action button: its lettering colour and its outline colour both have to be there.
pub fn button_state(f: &Frame, p: (i32, i32)) -> AuraButton {
    let r = button_rect(p);
    let mut n = [0u32; 4]; // unequip text, unequip outline, equip text, equip outline
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            let Some(px) = f.pixel(x, y) else { continue };
            n[0] += pink_text(px) as u32;
            n[1] += rgb_close(px, UNEQUIP_OUTLINE, 20) as u32;
            n[2] += green_text(px) as u32;
            n[3] += rgb_close(px, EQUIP_OUTLINE, 20) as u32;
        }
    }
    match (n[0] >= 20 && n[1] >= 10, n[2] >= 20 && n[3] >= 10) {
        (true, false) => AuraButton::Unequip,
        (false, true) => AuraButton::Equip,
        _ => AuraButton::Missing,
    }
}

fn read_button(p: (i32, i32)) -> AuraButton {
    capture::grab(button_rect(p)).map_or(AuraButton::Missing, |f| button_state(&f, p))
}

/// Poll the button until `done` or `ms` pass; returns the last state seen.
fn wait_button(ctx: &mut Ctx, p: (i32, i32), ms: u64, done: impl Fn(AuraButton) -> bool) -> Step<AuraButton> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let s = read_button(p);
        if done(s) || Instant::now() >= end {
            return Ok(s);
        }
        ctx.sleep_ms(100)?;
    }
}

/// Click Unequip and wait for the button to turn into Equip. Clicks again only while it still
/// says Unequip (a click that didn't register).
fn click_unequip(ctx: &mut Ctx, p: (i32, i32)) -> Step<bool> {
    for _ in 0..3 {
        if read_button(p) != AuraButton::Unequip {
            break;
        }
        ctx.click_xy(p.0, p.1)?;
        if wait_button(ctx, p, 2000, |s| s == AuraButton::Equip)? == AuraButton::Equip {
            return Ok(true);
        }
    }
    Ok(read_button(p) == AuraButton::Equip)
}

/// Where to click the Aura Storage button so an open chat's quick-chat button isn't hit. With the
/// chat open, the quick-chat button (a 32 px circle, x 16..47 / y 383..414 on a 1920x1017 client)
/// sits on top of the middle of the Aura Storage tile (x ~8..58 / y ~374..422), right where the
/// button is calibrated. Its bottom-right corner, 21/20 px from the tile's middle (scaled to the
/// window height like Roblox scales its UI), is still the tile but outside the quick-chat button.
/// The same spot works with the chat closed.
pub fn aura_menu_dodge(menu: (i32, i32), client_h: i32) -> (i32, i32) {
    let s = client_h as f64 / 1017.0;
    (menu.0 + (21.0 * s).round() as i32, menu.1 + (20.0 * s).round() as i32)
}

/// Open the Aura Storage. First click: beside the quick-chat button (see [`aura_menu_dodge`]).
/// If that doesn't open it, close the chat for a moment and click the calibrated point itself.
fn open_storage(ctx: &mut Ctx, p: (i32, i32)) -> Step<AuraButton> {
    super::ui::leave_first_person(ctx)?;
    let menu = ctx.point("aura_menu")?;
    let (dx, dy) = aura_menu_dodge(menu, ctx.client()?.h);
    ctx.click_xy(dx, dy)?;
    let s = wait_button(ctx, p, 2500, |s| s != AuraButton::Missing)?;
    if s != AuraButton::Missing {
        return Ok(s);
    }
    // The dodge spot missed (a calibration point far from the tile's middle): with the chat
    // closed there is no quick-chat button, so the calibrated point is safe. The chat is reopened
    // right after; it doesn't cover anything in the storage window.
    ctx.log("The Aura Storage didn't open; trying again with the chat closed");
    super::ui::with_chat_closed(ctx, |ctx| {
        super::ui::leave_first_person(ctx)?;
        ctx.click_key("aura_menu")?;
        wait_button(ctx, p, 2500, |s| s != AuraButton::Missing)
    })
}

fn close_storage(ctx: &mut Ctx, p: (i32, i32)) -> Step {
    for _ in 0..2 {
        ctx.click_key("aura_close_button")?;
        if wait_button(ctx, p, 1500, |s| s == AuraButton::Missing)? == AuraButton::Missing {
            return Ok(());
        }
    }
    ctx.warn("The Aura Storage still seems open after clicking its close button; check 'Aura storage close button'");
    Ok(())
}

/// Unequip the current aura: open the Aura Storage and, if the selected aura's button says
/// Unequip, click it. If it says Equip, the selected aura isn't the equipped one; the equipped aura
/// is listed first, so select the first slot and look again. If that one says Equip too, no aura is
/// equipped. Success is the button turning into Equip.
pub fn unequip(ctx: &mut Ctx) -> Step {
    for key in ["aura_menu", "equip_aura_button", "aura_close_button"] {
        if !ctx.has_key(key) {
            return fail(format!("aura unequip needs '{key}' calibrated"));
        }
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Unequipping aura");
    let p = ctx.point("equip_aura_button")?;
    let mut state = open_storage(ctx, p)?;
    if state == AuraButton::Missing {
        return fail(
            "the Aura Storage didn't open, or its Equip/Unequip button isn't at 'Equip aura button' (Calibration page)",
        );
    }
    if state == AuraButton::Equip
        && let Ok((sx, sy)) = ctx.point("first_aura_slot_pos")
    {
        ctx.click_xy(sx, sy)?;
        state = wait_button(ctx, p, 1200, |s| s == AuraButton::Unequip)?;
    }
    let outcome = match state {
        AuraButton::Unequip => {
            if click_unequip(ctx, p)? {
                ctx.shared.state.write().macro_unequip_at = Some(Instant::now());
                Ok("Aura unequipped")
            } else {
                Err("the aura's Unequip button didn't change to Equip after clicking it")
            }
        }
        AuraButton::Equip => Ok("No aura equipped"),
        AuraButton::Missing => Err("the Aura Storage closed before the aura could be unequipped"),
    };
    close_storage(ctx, p)?;
    match outcome {
        Ok(msg) => {
            ctx.log(msg);
            Ok(())
        }
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Client x 470..780, y 577..627 of the user's 1920x1017 window; the calibrated button point is
    /// (622, 599).
    fn fixture(name: &str) -> Frame {
        let bytes = match name {
            "unequip" => &include_bytes!("../../tests/fixtures/aura/unequip.png")[..],
            "equip" => &include_bytes!("../../tests/fixtures/aura/equip.png")[..],
            "no_storage" => &include_bytes!("../../tests/fixtures/aura/no_storage.png")[..],
            "no_storage_glow" => &include_bytes!("../../tests/fixtures/aura/no_storage_glow.png")[..],
            _ => panic!("no fixture {name}"),
        };
        let img = image::load_from_memory(bytes).unwrap().to_rgb8();
        let mut bgra = Vec::new();
        for p in img.pixels() {
            bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        Frame { rect: Rect::new(470, 577, img.width() as i32, img.height() as i32), bgra }
    }

    /// Measured on the user's 1920x1017 client (screen y = client y + 23): the dodge spot for the
    /// preset's Aura Storage point is on the tile but off the quick-chat button.
    #[test]
    fn aura_menu_dodge_misses_quick_chat() {
        let (x, y) = aura_menu_dodge((32, 395), 1017);
        let quick_chat = Rect::new(16, 383, 32, 32);
        let tile = Rect::new(9, 374, 50, 49);
        assert!(!quick_chat.contains(x, y), "({x}, {y}) hits quick chat");
        assert!(tile.contains(x, y), "({x}, {y}) is off the tile");
    }

    #[test]
    fn reads_the_equip_button() {
        let p = (622, 599);
        assert_eq!(button_state(&fixture("unequip"), p), AuraButton::Unequip);
        assert_eq!(button_state(&fixture("equip"), p), AuraButton::Equip);
        assert_eq!(button_state(&fixture("no_storage"), p), AuraButton::Missing);
        // A bright red aura glow where the button would be, with the storage closed.
        assert_eq!(button_state(&fixture("no_storage_glow"), p), AuraButton::Missing);
        // A calibration point anywhere on the button works.
        assert_eq!(button_state(&fixture("unequip"), (540, 605)), AuraButton::Unequip);
        assert_eq!(button_state(&fixture("equip"), (700, 590)), AuraButton::Equip);
    }
}
