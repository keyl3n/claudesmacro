//! Screenshots of the Aura Storage and the item inventory (Discord `/aura-storage` and
//! `/inventory`): open the window, pick the tab, type the search, scroll the list to the top, take
//! the picture, then clear the search and close the window. Nothing in the list is ever clicked,
//! so no aura gets selected (the Aura Storage's Remove button stays out of play).
//!
//! **Scrolling to the top uses the mouse wheel**, which has one catch: once the list can't scroll
//! any further, Roblox hands the wheel to the camera, and wheel-up zooms in (towards first person,
//! where every click lands in the middle of the screen). So the camera is zoomed out 10 notches
//! before the window opens, and the wheel goes in bursts of [`BURST`] notches with a look at the
//! list after each one: as soon as a burst doesn't move it, the list is at the top. At most about
//! two bursts' worth of notches reach the camera, fewer than the 10 it was zoomed out.

use std::time::Duration;

use crate::config::calibration::Rect;
use crate::data::anniversary::{self, Anniversary};
use crate::data::recipes::{GODLY_NAME, GodlyPotion};
use crate::platform::capture::{self, Frame};
use crate::platform::fuzzy;
use crate::platform::input;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{aura_storage, storage_count, ui};

/// Wheel notches per burst while scrolling to the top (see the module docs).
const BURST: i32 = 3;
/// Upper bound on bursts: far more than the longest list needs.
const MAX_BURSTS: u32 = 80;

/// One of the two windows, by its calibration keys.
struct Window {
    /// For log and error messages.
    name: &'static str,
    menu: &'static str,
    tab: &'static str,
    /// The tab to leave the window on (the unequip flow expects the Aura Storage on Regular).
    home_tab: &'static str,
    search: &'static str,
    list: &'static str,
    /// The window's tab names, read to know it is open.
    tabs_ocr: &'static str,
    tab_words: [&'static str; 2],
    close: &'static str,
}

const AURAS: Window = Window {
    name: "Aura Storage",
    menu: "aura_menu",
    tab: "aura_regular_tab",
    home_tab: "aura_regular_tab",
    search: "aura_search_bar",
    list: "aura_list_region",
    tabs_ocr: "aura_tabs_ocr_region",
    tab_words: ["regular", "special"],
    close: "aura_close_button",
};

const INVENTORY: Window = Window {
    name: "inventory",
    menu: "inventory_menu",
    tab: "items_tab",
    home_tab: "items_tab",
    search: "search_bar",
    list: "inventory_list_region",
    tabs_ocr: "inventory_tabs_ocr_region",
    tab_words: ["gears", "items"],
    close: "inventory_close_button",
};

/// Open the Aura Storage, or fail.
pub(super) fn open_auras(ctx: &mut Ctx) -> Step {
    open(ctx, &AURAS)
}

pub(super) fn close_auras(ctx: &mut Ctx) -> Step {
    close(ctx, &AURAS)
}

/// Close the Aura Storage and the inventory if something left them open. This goes before using an item,
/// because the inventory's button also closes it, and before every camera zoom: the wheel scrolls their lists
/// instead, and neither a search nor opening them again scrolls them back up, so the first slot wouldn't show
/// the first item anymore.
pub(super) fn close_leftovers(ctx: &mut Ctx) -> Step {
    for w in [&AURAS, &INVENTORY] {
        if ctx.has_key(w.close) && is_open(ctx, w)? == Some(true) {
            ctx.log(format!("The {} was left open; closing it first", w.name));
            close(ctx, w)?;
        }
    }
    Ok(())
}

/// Scroll the open Aura Storage's list to the top, if the list is calibrated. The camera has to be zoomed
/// out (see the module docs).
pub(super) fn auras_to_top(ctx: &mut Ctx) -> Step {
    if !ctx.has_key(AURAS.list) {
        return Ok(());
    }
    let list = ctx.region(AURAS.list)?;
    scroll_to_end(ctx, list, true, AURAS.name)
}

/// Is the Aura Storage open? `None` when that can't be checked (see [`is_open`]).
pub(super) fn auras_open(ctx: &mut Ctx) -> Step<Option<bool>> {
    is_open(ctx, &AURAS)
}

/// Type `text` in the open Aura Storage's search box, in place of what's there.
pub(super) fn search_auras(ctx: &mut Ctx, text: &str) -> Step {
    set_search(ctx, &AURAS, text)
}

/// The text typed in the search box: `term` as-is (the game's search reads it as a pattern), or
/// with `exact` a pattern that matches that whole name and nothing longer (see [`ui::exact_search`]).
pub fn search_text(term: &str, exact: bool) -> String {
    let term = term.trim();
    if GodlyPotion::from_name(term).is_some() {
        // The game lists all three as "Godly Potion"; the macro's names with "(Zeus)" find nothing.
        GODLY_NAME.to_string()
    } else if Anniversary::from_name(term).is_some() {
        ui::exact_search(anniversary::GAME_NAME)
    } else if term.is_empty() {
        String::new()
    } else if exact {
        ui::exact_search(term)
    } else {
        term.to_string()
    }
}

/// Screenshot the Aura Storage (Regular or Special tab), with an optional search.
pub fn aura_storage(ctx: &mut Ctx, special: bool, search: &str, exact: bool) -> Step {
    let tab = if special { "aura_special_tab" } else { "aura_regular_tab" };
    shoot(ctx, &Window { tab, ..AURAS }, &search_text(search, exact))
}

/// Screenshot the item inventory (Items tab), with an optional search.
pub fn inventory(ctx: &mut Ctx, search: &str, exact: bool) -> Step {
    shoot(ctx, &INVENTORY, &search_text(search, exact))
}

fn shoot(ctx: &mut Ctx, w: &Window, search: &str) -> Step {
    for key in [w.menu, w.tab, w.home_tab, w.search, w.list, w.close] {
        if !ctx.has_key(key) {
            return fail(format!("the {} screenshot needs '{key}' calibrated", w.name));
        }
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status(format!("Taking a screenshot of the {}", w.name));
    open(ctx, w)?;
    let r = inside(ctx, w, search);
    if r.is_err() {
        // Show what the window looked like when it went wrong.
        ctx.screenshot = ctx.screenshot_png();
    }
    if matches!(r, Err(Abort::Stopped | Abort::Rejoined)) {
        return r;
    }
    if !search.is_empty() {
        // Leave the search empty, as the other flows (item use, unequip) expect to find it.
        set_search(ctx, w, "")?;
    }
    if w.tab != w.home_tab {
        ctx.click_key(w.home_tab)?;
        ctx.sleep_ms(250)?;
    }
    close(ctx, w)?;
    r
}

fn inside(ctx: &mut Ctx, w: &Window, search: &str) -> Step {
    // Clicked twice like in item use: the first click on a freshly opened window can go missing.
    ctx.click_key(w.tab)?;
    ctx.sleep_ms(250)?;
    ctx.click_key(w.tab)?;
    ctx.sleep_ms(300)?;
    set_search(ctx, w, search)?;
    ctx.sleep_ms(500)?;
    let list = ctx.region(w.list)?;
    scroll_to_end(ctx, list, true, w.name)?;
    // Off the list (no hover tooltip in the picture), onto the game world right of the window.
    let c = ctx.client()?;
    input::smooth_move_to(c.x + c.w * 92 / 100, c.y + c.h / 2, 6, Duration::from_millis(100));
    ctx.sleep_ms(350)?;
    match ctx.screenshot_png() {
        Some(png) => {
            ctx.screenshot = Some(png);
            ctx.log(format!("Took a screenshot of the {}", w.name));
            Ok(())
        }
        None => fail("taking the screenshot failed"),
    }
}

/// Clear the search box and type `text` (nothing for an empty search).
fn set_search(ctx: &mut Ctx, w: &Window, text: &str) -> Step {
    // Clicked twice: if the box isn't focused, typed letters (w/a/s/d/e) would move or act instead.
    ctx.click_key(w.search)?;
    ctx.sleep_ms(200)?;
    ctx.click_key(w.search)?;
    ctx.sleep_ms(200)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.sleep_ms(150)?;
    if !text.is_empty() {
        ctx.type_text(text)?;
    }
    Ok(())
}

/// Is the window open? Reads its tab names. `None` when that can't be checked (no OCR, or the
/// tab-name region isn't calibrated).
fn is_open(ctx: &mut Ctx, w: &Window) -> Step<Option<bool>> {
    if !ctx.has_key(w.tabs_ocr) || ctx.shared.ocr.status().is_err() {
        return Ok(None);
    }
    let text = match ctx.ocr_key(w.tabs_ocr, OcrOptions { scale: 2, ..Default::default() }) {
        Ok(t) => t,
        Err(Abort::Failed(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(tabs_read_as_open(&text, w.tab_words)))
}

fn tabs_read_as_open(text: &str, words: [&str; 2]) -> bool {
    words.iter().any(|t| fuzzy::contains_fuzzy(text, t, 0.75))
}

fn wait_open(ctx: &mut Ctx, w: &Window, ms: u64) -> Step<Option<bool>> {
    let tries = (ms / 300).max(1);
    let mut last = None;
    for i in 0..tries {
        last = is_open(ctx, w)?;
        if last != Some(false) {
            return Ok(last);
        }
        if i + 1 < tries {
            ctx.sleep_ms(300)?;
        }
    }
    Ok(last)
}

/// Open the window. The camera is zoomed out first (see the module docs and [`ui::leave_first_person`]),
/// with the window closed: one left open is closed and opened again.
fn open(ctx: &mut Ctx, w: &Window) -> Step {
    close_leftovers(ctx)?;
    ui::leave_first_person(ctx)?;
    let (x, y) = ctx.point(w.menu)?;
    if w.menu == "aura_menu" {
        // Beside an open chat's quick-chat button, which sits on top of the Aura Storage button.
        let (dx, dy) = aura_storage::aura_menu_dodge((x, y), ctx.client()?.h);
        ctx.click_xy(dx, dy)?;
    } else {
        ctx.click_xy(x, y)?;
    }
    match wait_open(ctx, w, 2500)? {
        Some(true) => Ok(()),
        None => {
            // Can't check: give it the time it usually takes.
            ctx.sleep_ms(800)
        }
        Some(false) if w.menu == "aura_menu" => {
            ctx.log("The Aura Storage didn't open; trying again with the chat closed");
            // Without zooming out again, and without closing it again if it only was slow to open.
            let opened = ui::with_chat_closed(ctx, |ctx| {
                if is_open(ctx, w)? == Some(true) {
                    return Ok(Some(true));
                }
                ctx.click_key("aura_menu")?;
                wait_open(ctx, w, 2500)
            })?;
            if opened == Some(false) {
                return fail(format!("the {} didn't open (its tab names weren't found at '{}')", w.name, w.tabs_ocr));
            }
            Ok(())
        }
        Some(false) => fail(format!("the {} didn't open (its tab names weren't found at '{}')", w.name, w.tabs_ocr)),
    }
}

fn close(ctx: &mut Ctx, w: &Window) -> Step {
    if w.menu == AURAS.menu {
        storage_count::note(ctx)?;
    }
    for _ in 0..2 {
        ctx.click_key(w.close)?;
        ctx.sleep_ms(500)?;
        if wait_open(ctx, w, 600)? != Some(true) {
            return Ok(());
        }
    }
    ctx.warn(format!("The {} still seems open after clicking its close button; check '{}'", w.name, w.close));
    Ok(())
}

/// Share of pixels (every 2nd in both directions) that changed by more than a little between two
/// grabs of the same rectangle.
fn changed_share(a: &Frame, b: &Frame) -> f64 {
    if a.rect != b.rect {
        return 1.0;
    }
    let (mut n, mut diff) = (0u32, 0u32);
    for ly in (0..a.rect.h).step_by(2) {
        for lx in (0..a.rect.w).step_by(2) {
            let (Some(p), Some(q)) = (a.local(lx, ly), b.local(lx, ly)) else { continue };
            n += 1;
            if (0..3).any(|i| p[i].abs_diff(q[i]) > 40) {
                diff += 1;
            }
        }
    }
    if n == 0 { 0.0 } else { diff as f64 / n as f64 }
}

/// How much a burst has to change the list to count as "it scrolled": well above what the list
/// changes by itself (animated aura names, a tooltip fading in), and never below 6%.
fn moved_threshold(noise: f64) -> f64 {
    (noise * 2.0 + 0.03).max(0.06)
}

fn grab(r: Rect) -> Step<Frame> {
    capture::grab(r).ok_or_else(|| Abort::Failed("screen capture failed".into()))
}

/// Wheel up (or down) over the list at `r` in bursts until a burst no longer moves it (see the
/// module docs).
pub(super) fn scroll_to_end(ctx: &mut Ctx, r: Rect, up: bool, name: &str) -> Step {
    let (cx, cy) = r.center();
    input::smooth_move_to(cx, cy, 6, Duration::from_millis(100));
    ctx.sleep_ms(400)?;
    let a = grab(r)?;
    ctx.sleep_ms(250)?;
    let mut prev = grab(r)?;
    let threshold = moved_threshold(changed_share(&a, &prev));
    for _ in 0..MAX_BURSTS {
        ctx.scroll(if up { BURST } else { -BURST }, 30)?;
        ctx.sleep_ms(250)?;
        let cur = grab(r)?;
        let moved = changed_share(&prev, &cur) >= threshold;
        prev = cur;
        if !moved {
            return Ok(());
        }
    }
    let end = if up { "top" } else { "bottom" };
    ctx.warn(format!("The {name} list still moved after {MAX_BURSTS} wheel bursts; it may not be at the {end}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: i32, h: i32, f: impl Fn(i32, i32) -> [u8; 3]) -> Frame {
        let mut bgra = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = f(x, y);
                bgra.extend_from_slice(&[b, g, r, 255]);
            }
        }
        Frame { rect: Rect::new(0, 0, w, h), bgra }
    }

    /// A grid of bright slot borders on a dark background, scrolled down by `offset` pixels.
    fn grid(offset: i32) -> Frame {
        frame(200, 200, |x, y| {
            let yy = y + offset;
            if x % 40 < 3 || yy % 40 < 3 { [220, 220, 255] } else { [15, 18, 30] }
        })
    }

    #[test]
    fn a_scrolled_list_counts_as_moved_and_a_still_one_does_not() {
        let threshold = moved_threshold(changed_share(&grid(0), &grid(0)));
        assert_eq!(threshold, 0.06);
        assert!(changed_share(&grid(0), &grid(20)) >= threshold);
        assert!(changed_share(&grid(0), &grid(0)) < threshold);
    }

    #[test]
    fn animation_noise_raises_the_bar() {
        // 10% of the list flickers by itself: a still list must not count as moved.
        let flicker = |on: bool| {
            frame(100, 100, move |x, y| if on && (x + y) % 10 == 0 { [255, 255, 255] } else { [10, 10, 10] })
        };
        let noise = changed_share(&flicker(false), &flicker(true));
        assert!(noise > 0.05);
        assert!(changed_share(&flicker(true), &flicker(false)) < moved_threshold(noise));
    }

    #[test]
    fn search_text_exact_and_plain() {
        assert_eq!(search_text("  lucky potion ", false), "lucky potion");
        assert_eq!(search_text("lucky potion", true), "^lucky potion$");
        assert_eq!(search_text("   ", true), "");
        assert_eq!(search_text("Godly Potion (Hades)", true), "Godly Potion");
        assert_eq!(search_text("??? (3rd Anniversary, gold)", false), "^[?][?][?]$");
        let re = regex::Regex::new(&format!("(?i){}", search_text("lucky potion", true))).unwrap();
        assert!(re.is_match("Lucky Potion"));
        assert!(!re.is_match("Lucky Potion XL"));
    }

    #[test]
    fn tab_names_as_the_game_font_reads() {
        assert!(tabs_read_as_open("Regulor [ 512 / 523 ] Speciol", AURAS.tab_words));
        assert!(tabs_read_as_open("Geors Items", INVENTORY.tab_words));
        assert!(!tabs_read_as_open("Geors Items", AURAS.tab_words));
        assert!(!tabs_read_as_open("", INVENTORY.tab_words));
    }
}
