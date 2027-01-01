//! Shared in-game UI flows (EndSol / FishSol sequences on top of calibrated points).

use std::time::Duration;

use crate::config::calibration::{CalKind, Rect, key_info};
use crate::data::recipes::{GODLY_NAME, GodlyPotion};
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::input;
use crate::platform::ocr::OcrOptions;

use super::chat;
use super::ctx::{Abort, Ctx, Step, fail};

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
    // Same for a merchant's shop window left open by a visit that was stopped.
    if ctx.shared.state.read().merchant_window_open {
        ctx.log("A merchant window was left open; closing it before resetting");
        ctx.critical(super::merchant::close_leftover_window)?;
    }
    super::fishing_shop::close_leftover(ctx)?;
    ctx.status("Resetting character");
    ctx.critical(|ctx| {
        // If the chat box has the keyboard (someone clicked into it), Esc would only release it,
        // and "r" + Enter would then be typed and sent as a chat message instead of resetting.
        release_chat_focus(ctx)?;
        // Together: a Stop in between would leave Roblox's menu open, and the next reset's Esc would close it.
        ctx.tap_together(&[("esc", 650), ("r", 650), ("enter", 0)])?;
        ctx.sleep_ms(6500)
    })?;
    ctx.moved = true;
    ctx.shared.state.write().in_limbo = false;
    Ok(())
}

/// Open one of the game's menus with a button that would also close it, after closing whatever is open.
/// `SharedState::menu_open` stays set until the caller has closed the menu.
pub fn open_menu(ctx: &mut Ctx, button: &str) -> Step {
    close_menus(ctx)?;
    ctx.shared.state.write().menu_open = true;
    ctx.click_key(button)
}

/// Close the game's menus, whichever is open. The game shows one at a time, so opening the inventory closes any
/// other, and the inventory has a button that only closes.
fn close_menus(ctx: &mut Ctx) -> Step {
    if !ctx.has_key("inventory_menu") || !ctx.has_key("inventory_close_button") {
        return Ok(());
    }
    ctx.critical(|ctx| {
        ctx.click_key("inventory_menu")?;
        ctx.sleep_ms(400)?;
        ctx.click_key("inventory_close_button")?;
        ctx.sleep_ms(300)
    })
}

/// Close a menu that a stopped or failed task left open. It would cover what the next one looks at.
pub fn close_left_menu(ctx: &mut Ctx) -> Step {
    if !ctx.shared.state.read().menu_open {
        return Ok(());
    }
    ctx.log("A menu was left open; closing it first");
    ctx.focus()?;
    close_menus(ctx)?;
    ctx.shared.state.write().menu_open = false;
    Ok(())
}

/// Where a click reaches the game world and nothing else: right of the game's windows, left of the player
/// list. Not the middle: next to an NPC their "E Talk" prompt is there, and a click on it starts the
/// conversation just like E does.
fn empty_spot(client: Rect) -> (i32, i32) {
    (client.x + client.w * 78 / 100, client.y + client.h / 2)
}

/// Click the game world, which takes the keyboard away from a focused chat box (Roblox drops a
/// TextBox's focus on any click outside it). Harmless when nothing is focused.
pub fn release_chat_focus(ctx: &mut Ctx) -> Step {
    let (x, y) = empty_spot(ctx.client()?);
    input::smooth_move_to(x, y, 4, Duration::from_millis(40));
    ctx.click_xy(x, y)?;
    ctx.sleep_ms(150)
}

fn chat_keys_set(ctx: &Ctx) -> bool {
    ctx.has_key("chat_hover_pos") && ctx.has_key("chat_tab_ocr_pos") && ctx.has_key("chat_close_button")
}

/// Is the chat window open? Looks at the chat button. If that doesn't tell, it hovers the chat (the tabs fade
/// out when the mouse is elsewhere) and reads its tab names. `None` when the chat keys aren't calibrated or OCR
/// isn't available.
pub fn chat_is_open(ctx: &mut Ctx) -> Step<Option<bool>> {
    let client = ctx.client()?;
    if let Some(open) = chat::is_open(&ctx.cfg.calibration, client) {
        return Ok(Some(open));
    }
    if !chat_keys_set(ctx) || ctx.shared.ocr.status().is_err() {
        return Ok(None);
    }
    let (hx, hy) = ctx.point("chat_hover_pos")?;
    input::smooth_move_to(hx, hy, 6, Duration::from_millis(80));
    ctx.sleep_ms(600)?;
    for attempt in 0..3 {
        let opts = OcrOptions { scale: if attempt == 0 { 3 } else { 2 }, ..Default::default() };
        let text = ctx.ocr_key("chat_tab_ocr_pos", opts).unwrap_or_default();
        if ["general", "server message", "here", "friends"].iter().any(|w| fuzzy::contains_fuzzy(&text, w, 0.75)) {
            return Ok(Some(true));
        }
        ctx.sleep_ms(300)?;
    }
    Ok(Some(false))
}

/// Close the chat window if it is open. Returns whether it was open (and is now closed).
pub fn close_chat(ctx: &mut Ctx) -> Step<bool> {
    if chat_is_open(ctx)? != Some(true) {
        return Ok(false);
    }
    ctx.log("Closing the chat for a moment (it covers the button the macro needs)");
    chat::set_closed_by_macro(ctx, true);
    ctx.click_key("chat_close_button")?;
    ctx.sleep_ms(400)?;
    Ok(true)
}

/// Open the chat again after [`close_chat`] closed it. The chat button toggles, so it is clicked
/// once more only if the chat still looks closed (never twice into a closed state).
pub fn reopen_chat(ctx: &mut Ctx) -> Step {
    for _ in 0..2 {
        if !chat::wait_for_button(ctx)? {
            break;
        }
        ctx.click_key("chat_close_button")?;
        ctx.sleep_ms(400)?;
        if chat_is_open(ctx)? != Some(false) {
            chat::set_closed_by_macro(ctx, false);
            return Ok(());
        }
    }
    ctx.warn("Could not reopen the chat after closing it for a moment; check 'Chat close button'");
    Ok(())
}

/// Run `f` with the chat window closed when it would be in the way, then put it back the way it
/// was. Runs uninterrupted by other tasks so the chat isn't left closed by a preemption; after a
/// failure inside `f` the chat is still reopened (after a Stop or a rejoin, [`chat::restore`] does it later).
pub fn with_chat_closed<T>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx) -> Step<T>) -> Step<T> {
    ctx.critical(|ctx| {
        let closed = close_chat(ctx)?;
        let r = f(ctx);
        if closed && !matches!(r, Err(Abort::Stopped | Abort::Rejoined)) {
            reopen_chat(ctx)?;
        }
        r
    })
}

/// Toggle the Collections menu (dismisses overlays and resets the camera), then tilt the camera
/// down 75 px like EndSol's walk prelude. An open chat window covers the Collections [Exit]
/// button, so the chat is closed for the duration and reopened afterwards.
pub fn reset_camera(ctx: &mut Ctx) -> Step {
    if !(ctx.has_key("collections_button") && ctx.has_key("exit_collections_button")) {
        return Ok(());
    }
    with_chat_closed(ctx, |ctx| {
        ctx.click_key("collections_button")?;
        ctx.sleep_ms(350)?;
        ctx.click_key("exit_collections_button")?;
        ctx.sleep_ms(350)?;
        let (x, y) = ctx.point("exit_collections_button")?;
        input::right_drag(x, y, 0, 75, 8);
        ctx.sleep_ms(200)
    })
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

/// Deterministic start for every recorded walk: (unequip) -> reset -> camera -> zoom. The chat
/// stays as the user left it (open is fine: it's only closed for a moment where it covers a button).
pub fn prelude(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    ctx.focus()?;
    // The reset doesn't end a conversation, and it would cover what the walk leads to.
    super::dialogue::sweep(ctx)?;
    if ctx.cfg.general.unequip_before_paths {
        // A failed unequip shouldn't stop the walk (Stop/Pause still do).
        match unequip_aura(ctx) {
            Err(super::ctx::Abort::Failed(m)) => ctx.warn(format!("Could not unequip the aura: {m} (walking anyway)")),
            other => other?,
        }
    }
    reset_character(ctx)?;
    reset_camera(ctx)?;
    super::storage_view::close_leftovers(ctx)?;
    zoom_normalize(ctx)
}

fn aura_is_none(ctx: &Ctx) -> Option<bool> {
    let st = ctx.shared.state.read();
    st.aura_known.then(|| st.aura.is_none())
}

/// Zoom the camera out a little over the middle of the screen. In first person Roblox locks the
/// cursor to the centre, so every click on a menu would land in the middle of the screen instead.
/// Wheel-down only ever zooms out, so this can never put the camera into first person.
/// The wheel turns over the game world at the right edge, not the centre, where a window would catch it.
/// Never call it while the Aura Storage or the inventory may be open (see
/// [`super::storage_view::close_leftovers`]): the mouse can cross the list on its way there.
pub(super) fn leave_first_person(ctx: &mut Ctx) -> Step {
    let c = ctx.client()?;
    let (x, y) = (c.x + c.w * 92 / 100, c.y + c.h / 2);
    input::smooth_move_to(x, y, 4, Duration::from_millis(40));
    // Roblox takes a few frames to notice where the mouse is. Without the pause, the wheel still scrolled the
    // Aura Storage's list that the mouse had just crossed, in 3 of 6 tries in the game.
    ctx.sleep_ms(120)?;
    ctx.scroll(-10, 25)?;
    ctx.sleep_ms(250)
}

/// Unequip the current aura through the Aura Storage, checking its Equip/Unequip button (see
/// [`super::aura_storage`]). Skipped when the game's status already says no aura is equipped.
/// The only mouse wheel inside the storage is the careful scroll to the top of its list: when the list
/// can't scroll any further, Roblox hands the wheel to the camera, and zooming into first person sends
/// every click to the screen centre.
pub fn unequip_aura(ctx: &mut Ctx) -> Step {
    if aura_is_none(ctx) == Some(true) {
        return Ok(());
    }
    super::aura_storage::unequip(ctx)
}

/// Calibration entries using an item can't run without.
pub const ITEM_REQUIRED: &[&str] = &[
    "inventory_menu",
    "items_tab",
    "search_bar",
    "first_item_inventory_slot_pos",
    "amount_box",
    "use_button",
    "inventory_close_button",
];

/// Open the inventory, search `item`, verify the first slot by OCR, set `amount`, press Use.
/// Returns false when the item was not found (verification mismatch).
/// The Godly Potions share a name, so theirs is the slot whose name has the right colour.
pub fn use_item(ctx: &mut Ctx, item: &str, amount: u32) -> Step<bool> {
    use_item_checked(ctx, item, amount, false)
}

/// [`use_item`]; `must_verify` checks the first slot by OCR even when that check is turned off on
/// the Items page, and treats a slot that can't be checked as not found (the Merchant Teleporter
/// has to be there before the macro goes looking for the merchant).
pub fn use_item_checked(ctx: &mut Ctx, item: &str, amount: u32, must_verify: bool) -> Step<bool> {
    for key in ITEM_REQUIRED {
        if !ctx.has_key(key) {
            return fail(format!("item use needs '{key}' calibrated"));
        }
    }
    let godly = GodlyPotion::from_name(item);
    let can_verify = ctx.has_key("first_item_slot_ocr_pos") && ctx.shared.ocr.status().is_ok();
    if must_verify && !can_verify && godly.is_none() {
        ctx.warn(format!(
            "Can't check that the first inventory slot is '{item}' (calibrate 'First item slot (OCR check)'); not using it"
        ));
        return Ok(false);
    }
    // Other tasks may still take over while this waits for the user.
    ctx.focus()?;
    ctx.status(format!("Using {amount}x {item}"));
    // Not from here on: the inventory would stay open, and its button closes it the next time. The item could also
    // be used already, and would be used again.
    ctx.critical(|ctx| {
        super::storage_view::close_leftovers(ctx)?;
        let used =
            use_in_inventory(ctx, item, amount, godly, (ctx.cfg.items.verify_with_ocr || must_verify) && can_verify);
        // Whatever happened. (After a Stop nothing can be clicked, and the next use closes it.)
        if !matches!(used, Err(Abort::Stopped | Abort::Rejoined)) {
            ctx.click_key("inventory_close_button")?;
            ctx.sleep_ms(250)?;
        }
        if used == Ok(true) {
            ctx.stat(crate::tracking::stats::Stat::ItemUsed(item, amount.max(1) as u64));
            ctx.log(format!("Used {amount}x {item}"));
        }
        used
    })
}

/// The part of [`use_item_checked`] in the inventory, which is closed before and stays open after it.
fn use_in_inventory(ctx: &mut Ctx, item: &str, amount: u32, godly: Option<GodlyPotion>, verify: bool) -> Step<bool> {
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
    // The plain shared name for a Godly Potion: "Godly Potion (Zeus)" lists nothing.
    ctx.type_text(&if godly.is_some() { GODLY_NAME.to_string() } else { exact_search(item) })?;
    ctx.sleep_ms(500)?;
    let (x, y) = match godly {
        Some(potion) => {
            let Some(slot) = find_godly_slot(ctx, potion)? else {
                ctx.warn(format!("No slot in the inventory has the name colour of '{item}'; not using it"));
                return Ok(false);
            };
            ctx.click_xy(slot.0, slot.1)?;
            ctx.sleep_ms(450)?;
            slot
        }
        None => {
            ctx.click_key("first_item_inventory_slot_pos")?;
            ctx.sleep_ms(450)?;
            if verify {
                let text = ctx.ocr_key("first_item_slot_ocr_pos", OcrOptions::default()).unwrap_or_default();
                let ok = fuzzy::contains_fuzzy(&text, item, 0.6) || first_word_match(&text, item);
                if !ok {
                    ctx.warn(format!(
                        "First inventory slot does not look like '{item}' (OCR: {:?}); not using it",
                        text.replace('\n', " ")
                    ));
                    return Ok(false);
                }
            }
            ctx.point("first_item_inventory_slot_pos")?
        }
    };
    ctx.click_xy(x, y)?;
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
    Ok(true)
}

/// The top row of the item list, from the first slot to about four slots along.
fn godly_row((x, y): (i32, i32), client: Rect) -> Rect {
    Rect::new(x - client.w * 3 / 100, y - client.h * 55 / 1000, client.w / 4, client.h * 11 / 100)
}

/// Middle of the name written in `potion`'s colour in a grab of [`godly_row`].
fn find_label(row: &Frame, potion: GodlyPotion) -> Option<(i32, i32)> {
    let (w, h) = (row.rect.w, row.rect.h);
    let matches = |lx, ly| row.local(lx, ly).is_some_and(|p| potion.is_label_colour(p));
    // Group matching columns into words: letters are only a few pixels apart, two slots far more.
    let mut groups: Vec<(i32, i32, i32)> = Vec::new(); // (left, right, pixels)
    for lx in 0..w {
        let n = (0..h).filter(|&ly| matches(lx, ly)).count() as i32;
        if n == 0 {
            continue;
        }
        match groups.last_mut() {
            Some(g) if lx - g.1 <= h / 4 => (g.1, g.2) = (lx, g.2 + n),
            _ => groups.push((lx, lx, n)),
        }
    }
    // A name is well over this many pixels; a stray speck is not.
    let (left, right, _) = groups.into_iter().filter(|g| g.2 >= h / 3).max_by_key(|g| g.2)?;
    let mut rows = (0..h).filter(|&ly| (left..=right).any(|lx| matches(lx, ly)));
    let top = rows.next()?;
    let bottom = rows.next_back().unwrap_or(top);
    Some((row.rect.x + (left + right) / 2, row.rect.y + (top + bottom) / 2))
}

/// Where `potion` sits among the search results, waiting a moment for the list to fill.
fn find_godly_slot(ctx: &mut Ctx, potion: GodlyPotion) -> Step<Option<(i32, i32)>> {
    let first = ctx.point("first_item_inventory_slot_pos")?;
    let row = godly_row(first, ctx.client()?);
    for _ in 0..4 {
        let Some(frame) = ctx.grab(row) else {
            return fail("screen capture failed");
        };
        if let Some(slot) = find_label(&frame, potion) {
            return Ok(Some(slot));
        }
        ctx.sleep_ms(300)?;
    }
    Ok(None)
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
    use super::{empty_spot, exact_search, find_label, godly_row};
    use crate::config::calibration::Rect;
    use crate::data::recipes::GodlyPotion;
    use crate::platform::capture::frame_from_png;

    /// The inventory row of a 1920 px wide client with all three: cyan, yellow, red from the left.
    const GODLY_ROW: &[u8] = include_bytes!("../../tests/fixtures/inventory/godly_potions.png");

    #[test]
    fn godly_potions_are_found_by_name_colour() {
        let row = frame_from_png(GODLY_ROW, (791, 412)).unwrap();
        for (potion, x) in [(GodlyPotion::Poseidon, 848), (GodlyPotion::Zeus, 950), (GodlyPotion::Hades, 1052)] {
            let (sx, sy) = find_label(&row, potion).unwrap();
            assert!((sx - x).abs() <= 8 && (sy - 468).abs() <= 12, "{potion:?} at {sx},{sy}");
        }
        // The default calibration's first slot gives the same row.
        let r = godly_row((849, 467), Rect::new(0, 0, 1920, 1017));
        assert!((r.x - 791).abs() <= 2 && (r.y - 412).abs() <= 2 && (r.w, r.h) == (480, 111), "{r:?}");
    }

    #[test]
    fn a_godly_potion_that_is_not_listed_is_not_found() {
        let mut row = frame_from_png(GODLY_ROW, (0, 0)).unwrap();
        // Blank everything right of the first two slots, as when no Hades potion is owned.
        for (i, px) in row.bgra.chunks_exact_mut(4).enumerate() {
            if i as i32 % row.rect.w >= 212 {
                px[..3].fill(0);
            }
        }
        assert_eq!(find_label(&row, GodlyPotion::Hades), None);
        assert!(find_label(&row, GodlyPotion::Zeus).is_some());
    }

    /// Measured on screenshots of a 1920x1017 client.
    #[test]
    fn the_empty_spot_is_empty() {
        let client = Rect::new(0, 0, 1920, 1017);
        let flarg_prompt = Rect::new(855, 458, 170, 73);
        let mari_prompt = Rect::new(902, 486, 125, 72);
        let fishing_shop = Rect::new(431, 228, 1058, 561);
        let player_list = Rect::new(1523, 8, 393, 1009);
        let (cx, cy) = client.center();
        assert!(flarg_prompt.contains(cx, cy) && mari_prompt.contains(cx, cy), "why it isn't the middle");
        let (x, y) = empty_spot(client);
        for taken in [flarg_prompt, mari_prompt, fishing_shop, player_list] {
            assert!(!taken.contains(x, y), "({x}, {y}) is in {taken:?}");
        }
    }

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
