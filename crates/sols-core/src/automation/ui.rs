//! Shared in-game UI flows (EndSol / FishSol sequences on top of calibrated points).

use std::time::{Duration, Instant};

use crate::config::calibration::{CalKind, key_info};
use crate::platform::fuzzy;
use crate::platform::input;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Ctx, Step, fail};

/// Esc -> R -> Enter (respawn at spawn; also leaves Limbo). Waits for the respawn.
pub fn reset_character(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    ctx.focus()?;
    // An open Quest Board swallows Esc, so the reset would do nothing.
    if ctx.shared.state.read().quest_board_open {
        ctx.log("The Quest Board was left open; closing it before resetting");
        match ctx.critical(super::quest_board::close_board) {
            Err(super::ctx::Abort::Failed(e)) => ctx.warn(format!("Could not close the Quest Board: {e}")),
            other => other?,
        }
    }
    ctx.status("Resetting character");
    ctx.critical(|ctx| {
        ctx.tap("esc", 60)?;
        ctx.sleep_ms(650)?;
        ctx.tap("r", 60)?;
        ctx.sleep_ms(650)?;
        ctx.tap("enter", 60)?;
        ctx.sleep_ms(6500)
    })?;
    ctx.moved = true;
    Ok(())
}

/// Close the chat window if it is open (hover, OCR the tab, click close).
pub fn close_chat(ctx: &mut Ctx) -> Step {
    if !(ctx.has_key("chat_hover_pos") && ctx.has_key("chat_tab_ocr_pos") && ctx.has_key("chat_close_button")) {
        return Ok(());
    }
    let (hx, hy) = ctx.point("chat_hover_pos")?;
    input::smooth_move_to(hx, hy, 6, Duration::from_millis(80));
    ctx.sleep_ms(800)?;
    for _ in 0..3 {
        let text = ctx.ocr_key("chat_tab_ocr_pos", OcrOptions::default()).unwrap_or_default();
        if ["general", "server message", "here"].iter().any(|w| fuzzy::contains_fuzzy(&text, w, 0.75)) {
            ctx.log("Chat is open; closing it");
            ctx.click_key("chat_close_button")?;
            return ctx.sleep_ms(400);
        }
        ctx.sleep_ms(400)?;
    }
    Ok(())
}

/// Toggle the Collections menu (dismisses overlays and resets the camera), then tilt the camera
/// down 75 px like EndSol's walk prelude.
pub fn reset_camera(ctx: &mut Ctx) -> Step {
    if ctx.has_key("collections_button") && ctx.has_key("exit_collections_button") {
        ctx.click_key("collections_button")?;
        ctx.sleep_ms(350)?;
        ctx.click_key("exit_collections_button")?;
        ctx.sleep_ms(350)?;
        let (x, y) = ctx.point("exit_collections_button")?;
        input::right_drag(x, y, 0, 75, 8);
        ctx.sleep_ms(200)?;
    }
    Ok(())
}

/// Zoom all the way in, then out a fixed amount (FishSol zoom normalization).
pub fn zoom_normalize(ctx: &mut Ctx) -> Step {
    let c = ctx.client()?;
    let (cx, cy) = c.center();
    input::smooth_move_to(cx, cy, 4, Duration::from_millis(40));
    ctx.scroll(80, 25)?;
    ctx.sleep_ms(500)?;
    ctx.scroll(-45, 25)?;
    ctx.sleep_ms(300)
}

/// Spin the camera around the character: right-drag sideways by `px` mouse pixels from the
/// middle of the screen (positive = to the right). How many degrees a pixel is depends on the
/// Roblox camera sensitivity; at sensitivity 1 it is about half a degree, so 360 px ~ 180°.
/// The same pixel count always gives the same turn, which is all a recorded walk needs.
pub fn turn_camera(ctx: &mut Ctx, px: i32) -> Step {
    if px == 0 {
        return Ok(());
    }
    ctx.focus()?;
    let c = ctx.client()?;
    let (cx, cy) = c.center();
    let steps = (px.unsigned_abs() / 20).max(1);
    input::right_drag(cx, cy, px, 0, steps);
    ctx.sleep_ms(250)
}

/// Deterministic start for every recorded walk: (unequip) -> reset -> close chat -> camera -> zoom.
pub fn prelude(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    ctx.focus()?;
    if ctx.cfg.general.unequip_before_paths {
        unequip_aura(ctx)?;
    }
    reset_character(ctx)?;
    close_chat(ctx)?;
    reset_camera(ctx)?;
    zoom_normalize(ctx)
}

fn aura_is_none(ctx: &Ctx) -> Option<bool> {
    let st = ctx.shared.state.read();
    st.aura_known.then(|| st.aura.is_none())
}

/// Zoom the camera out a little over the middle of the screen. In first person Roblox locks the
/// cursor to the centre, so every click on a menu would land in the middle of the screen instead.
/// Wheel-down only ever zooms out, so this can never put the camera into first person.
fn leave_first_person(ctx: &mut Ctx) -> Step {
    let c = ctx.client()?;
    let (cx, cy) = c.center();
    input::smooth_move_to(cx, cy, 4, Duration::from_millis(40));
    ctx.scroll(-10, 25)?;
    ctx.sleep_ms(250)
}

/// Unequip the current aura (aura storage -> first slot -> Equip/Unequip), verified via the RPC.
pub fn unequip_aura(ctx: &mut Ctx) -> Step {
    if aura_is_none(ctx) == Some(true) {
        return Ok(());
    }
    for key in ["aura_menu", "first_aura_slot_pos", "equip_aura_button", "aura_close_button"] {
        if !ctx.has_key(key) {
            return fail(format!("aura unequip needs '{key}' calibrated"));
        }
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Unequipping aura");
    for attempt in 0..2 {
        leave_first_person(ctx)?;
        ctx.click_key("aura_menu")?;
        ctx.sleep_ms(800)?;
        // No mouse wheel in here: the storage opens at the top (equipped aura first), and when the
        // list cannot scroll any further Roblox hands the wheel to the camera, which zoomed into
        // first person and then sent every following click (and the zoom-out) into the list.
        let (sx, sy) = ctx.point("first_aura_slot_pos")?;
        ctx.click_xy(sx, sy)?;
        ctx.sleep_ms(400)?;
        ctx.click_key("equip_aura_button")?;
        ctx.sleep_ms(900)?;
        ctx.click_key("aura_close_button")?;
        ctx.shared.state.write().macro_unequip_at = Some(Instant::now());
        // Verify with the RPC (Equipped _None_), up to 4 s.
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if aura_is_none(ctx) == Some(true) {
                ctx.log("Aura unequipped");
                return Ok(());
            }
            ctx.sleep_ms(250)?;
        }
        if attempt == 0 {
            ctx.warn("Aura still equipped after unequip; retrying once");
        }
    }
    ctx.warn("Could not verify the aura was unequipped (continuing)");
    Ok(())
}

/// Open the inventory, search `item`, verify the first slot by OCR, set `amount`, press Use.
/// Returns false when the item was not found (verification mismatch).
pub fn use_item(ctx: &mut Ctx, item: &str, amount: u32) -> Step<bool> {
    for key in [
        "inventory_menu",
        "items_tab",
        "search_bar",
        "first_item_inventory_slot_pos",
        "amount_box",
        "use_button",
        "inventory_close_button",
    ] {
        if !ctx.has_key(key) {
            return fail(format!("item use needs '{key}' calibrated"));
        }
    }
    ctx.focus()?;
    ctx.status(format!("Using {amount}x {item}"));
    ctx.click_key("inventory_menu")?;
    ctx.sleep_ms(300)?;
    ctx.click_key("items_tab")?;
    ctx.sleep_ms(250)?;
    ctx.click_key("items_tab")?;
    ctx.sleep_ms(250)?;
    // Click the search box twice: if it is not focused, typed letters (w/a/s/d/e/f) would move or
    // interact with the character instead.
    ctx.click_key("search_bar")?;
    ctx.sleep_ms(200)?;
    ctx.click_key("search_bar")?;
    ctx.sleep_ms(200)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.sleep_ms(150)?;
    ctx.type_text(&exact_search(item))?;
    ctx.sleep_ms(500)?;
    ctx.click_key("first_item_inventory_slot_pos")?;
    ctx.sleep_ms(450)?;
    if ctx.cfg.items.verify_with_ocr && ctx.has_key("first_item_slot_ocr_pos") && ctx.shared.ocr.status().is_ok() {
        let text = ctx.ocr_key("first_item_slot_ocr_pos", OcrOptions::default()).unwrap_or_default();
        let ok = fuzzy::contains_fuzzy(&text, item, 0.6) || first_word_match(&text, item);
        if !ok {
            ctx.warn(format!(
                "First inventory slot does not look like '{item}' (OCR: {:?}); not using it",
                text.replace('\n', " ")
            ));
            ctx.click_key("inventory_close_button")?;
            return Ok(false);
        }
    }
    ctx.click_key("first_item_inventory_slot_pos")?;
    ctx.sleep_ms(300)?;
    ctx.click_key("amount_box")?;
    ctx.sleep_ms(150)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.sleep_ms(100)?;
    ctx.type_text(&amount.max(1).to_string())?;
    ctx.sleep_ms(200)?;
    ctx.click_key("use_button")?;
    ctx.sleep_ms(400)?;
    ctx.click_key("inventory_close_button")?;
    ctx.sleep_ms(250)?;
    ctx.stat(crate::tracking::stats::Stat::ItemUsed(item, amount.max(1) as u64));
    ctx.log(format!("Used {amount}x {item}"));
    Ok(true)
}

/// Search-box text that matches `name` and nothing else: `^name$`, so "Biome Randomizer" no longer
/// also lists "One-time Biome Randomizer" (which could land in the first slot and be used).
/// Pattern characters are put in a `[x]` class instead of being backslash/percent-escaped, which
/// reads the same as a regex and as a Lua pattern. The few characters that cannot go in a class
/// that way become `.` (any one character).
pub fn exact_search(name: &str) -> String {
    let mut out = String::from("^");
    for ch in name.trim().chars() {
        match ch {
            '(' | ')' | '.' | '*' | '+' | '-' | '?' | '$' | '{' | '}' | '|' => {
                out.push('[');
                out.push(ch);
                out.push(']');
            }
            '^' | '[' | ']' | '%' | '\\' => out.push('.'),
            _ => out.push(ch),
        }
    }
    out.push('$');
    out
}

/// OCR of a small slot often only catches part of the name; accept a match on the first word.
fn first_word_match(text: &str, item: &str) -> bool {
    let first = item.split_whitespace().next().unwrap_or("");
    first.len() >= 4 && fuzzy::contains_fuzzy(text, first, 0.8)
}

/// Anti-AFK: tap the configured key.
pub fn anti_afk(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    ctx.focus()?;
    let key = ctx.cfg.general.anti_afk.key.clone();
    ctx.tap(&key, 400)?;
    ctx.log("Anti-AFK key press");
    Ok(())
}

/// Calibration test: focus Roblox and move the cursor to the point (or trace the region).
pub fn test_point(ctx: &mut Ctx, key: &str) -> Step {
    let info = key_info(key).ok_or_else(|| super::ctx::Abort::Failed(format!("unknown key {key}")))?;
    let w = ctx.window()?;
    w.focus();
    match info.kind {
        CalKind::Point => {
            let (x, y) = ctx.point(key)?;
            input::smooth_move_to(x, y, 10, Duration::from_millis(200));
        }
        CalKind::Region => {
            let r = ctx.region(key)?;
            for (x, y) in [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h), (r.x, r.y)] {
                input::smooth_move_to(x, y, 8, Duration::from_millis(160));
                ctx.sleep_ms(120)?;
            }
        }
    }
    Ok(())
}

/// Calibration test: OCR a region and report the text.
pub fn ocr_test(ctx: &mut Ctx, key: &str) -> Step {
    let w = ctx.window()?;
    w.focus();
    ctx.sleep_ms(300)?;
    let text = ctx.ocr_key(key, OcrOptions::default())?;
    let msg = format!(
        "OCR '{key}': {}",
        if text.trim().is_empty() { "(nothing read)".into() } else { text.replace('\n', " | ") }
    );
    ctx.log(msg.clone());
    ctx.shared.notice(msg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::exact_search;

    #[test]
    fn exact_search_patterns() {
        assert_eq!(exact_search("Biome Randomizer"), "^Biome Randomizer$");
        assert_eq!(exact_search(" Godly Potion (Zeus) "), "^Godly Potion [(]Zeus[)]$");
        assert_eq!(exact_search("Axis Potion?"), "^Axis Potion[?]$");
        assert_eq!(exact_search("One-time Biome Randomizer"), "^One[-]time Biome Randomizer$");
    }

    #[test]
    fn exact_search_only_matches_the_item() {
        let names = crate::data::items::all();
        for name in names {
            let re = regex::Regex::new(&format!("(?i){}", exact_search(name))).unwrap();
            for other in names {
                assert_eq!(re.is_match(other), other.eq_ignore_ascii_case(name), "{name} vs {other}");
            }
        }
    }
}
