//! Unequipping the current aura through the Aura Storage window.
//!
//! The action button under the selected aura (the "Equip aura button" calibration point) reads
//! **Unequip** (pink lettering #FA6F85..#FF8DB1, outline #673846) while the selected aura is the
//! equipped one and **Equip** (green lettering #7CFA71..#99FF8D, outline #3A6837) when it isn't
//! (measured on game version 5.052).
//! It's a dimmed Equip while no aura is selected, which is how the storage usually opens since
//! December 2026 (version 5.119).
//! The flow reads that button to know what a click will do and whether it worked, instead of
//! waiting for Roblox's status line, which can lag by many seconds. It never clicks the button
//! while it says Equip: that click is what put the aura back on when a slow status line made the
//! old flow try a second time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::platform::capture::{self, Frame, rgb_close};

use super::ctx::{Abort, Ctx, Step, fail};
use super::{storage_count, storage_view, ui};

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

/// The dimmed "Equip" lettering: the green gradient at about 60% (#4B9644..#5B9954).
fn dim_text(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    (0x80..=0xB8).contains(&g) && g - r >= 0x2A && g - b >= 0x2A
}

/// The dimmed button's outline: #375441 along the top, #254E2E along the bottom.
fn dim_outline(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    (0x40..=0x80).contains(&g) && g - r >= 0x18 && g - b >= 0x0E
}

/// Is the dimmed Equip button in `r`? Grass has the same greens, so the button has to be nearly black
/// inside (#172317), and the outline has to be there as a line: one color along at least half of `r`, with
/// something else 3 px above and below it.
fn dim_equip(f: &Frame, r: Rect) -> bool {
    let Some(f) = f.crop(r) else { return false };
    if f.median_rgb().into_iter().any(|c| c > 0x48) {
        return false;
    }
    let letters = f.bgra.chunks_exact(4).filter(|p| dim_text([p[2], p[1], p[0]])).count();
    let row_color = |ly: i32| f.crop(Rect::new(f.rect.x, f.rect.y + ly, f.rect.w, 1)).map(|row| row.median_rgb());
    letters >= 40
        && (0..f.height()).any(|ly| {
            row_color(ly).is_some_and(|c| {
                dim_outline(c)
                    && f.longest_run_on_row(ly, c, 10).is_some_and(|(_, w)| w >= r.w / 2)
                    && [ly - 3, ly + 3].into_iter().filter_map(row_color).all(|o| !dim_outline(o))
            })
        })
}

/// What the Aura Storage's action button says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuraButton {
    /// The selected aura is equipped; a click unequips it.
    Unequip,
    /// The selected aura isn't equipped; a click would equip it.
    Equip,
    /// A dimmed Equip: the storage is open, but no aura in it is selected. A click does nothing.
    NoneSelected,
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
        _ if dim_equip(f, r) => AuraButton::NoneSelected,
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

/// Wait up to `ms` for the storage to be open. It also counts as open when only its tab names can be read:
/// a click on the menu would close it then.
fn wait_open(ctx: &mut Ctx, p: (i32, i32), ms: u64) -> Step<AuraButton> {
    let s = wait_button(ctx, p, ms, |s| s != AuraButton::Missing)?;
    if s == AuraButton::Missing && storage_view::auras_open(ctx)? == Some(true) {
        return Ok(AuraButton::NoneSelected);
    }
    Ok(s)
}

/// Open the Aura Storage. First click: beside the quick-chat button (see [`aura_menu_dodge`]).
/// If that doesn't open it, close the chat for a moment and click the calibrated point itself.
/// The camera is zoomed out once, before the first click, and only with the storage closed: the wheel
/// would scroll its list down.
fn open_storage(ctx: &mut Ctx, p: (i32, i32)) -> Step<AuraButton> {
    storage_view::close_leftovers(ctx)?;
    if read_button(p) != AuraButton::Missing {
        // Open, but its tab names can't be read.
        close_storage(ctx, p)?;
    }
    ui::leave_first_person(ctx)?;
    let menu = ctx.point("aura_menu")?;
    let (dx, dy) = aura_menu_dodge(menu, ctx.client()?.h);
    ctx.click_xy(dx, dy)?;
    let s = wait_open(ctx, p, 2500)?;
    if s != AuraButton::Missing {
        return Ok(s);
    }
    // The dodge spot missed (a calibration point far from the tile's middle): with the chat
    // closed there is no quick-chat button, so the calibrated point is safe. The chat is reopened
    // right after; it doesn't cover anything in the storage window.
    ctx.log("The Aura Storage didn't open; trying again with the chat closed");
    ui::with_chat_closed(ctx, |ctx| {
        // It may only have been slow, and the menu button would close it again.
        let s = wait_open(ctx, p, 0)?;
        if s != AuraButton::Missing {
            return Ok(s);
        }
        ctx.click_key("aura_menu")?;
        wait_open(ctx, p, 2500)
    })
}

fn close_storage(ctx: &mut Ctx, p: (i32, i32)) -> Step {
    storage_count::note(ctx)?;
    for _ in 0..2 {
        ctx.click_key("aura_close_button")?;
        if wait_button(ctx, p, 1500, |s| s == AuraButton::Missing)? == AuraButton::Missing {
            return Ok(());
        }
    }
    ctx.warn("The Aura Storage still seems open after clicking its close button; check 'Aura storage close button'");
    Ok(())
}

/// Select the first aura in the list and say whether it's the equipped one.
fn select_first(ctx: &mut Ctx, p: (i32, i32)) -> Step<AuraButton> {
    let Some((x, y)) = ctx.point_opt("first_aura_slot_pos") else { return Ok(read_button(p)) };
    ctx.click_xy(x, y)?;
    wait_button(ctx, p, 1200, |s| s == AuraButton::Unequip)
}

/// Slots in a row of the list.
const COLUMNS: i32 = 8;
/// Rows of the list that are in view as a whole.
const ROWS: i32 = 4;

/// The slots in view after the first one, at `first`. The distance between two is the same both ways, give
/// or take 2 px: 81 px in a 1920 px wide window.
fn other_slots(first: (i32, i32), pitch: f64) -> impl Iterator<Item = (i32, i32)> {
    let at = move |from: i32, n: i32| from + (n as f64 * pitch).round() as i32;
    (1..COLUMNS * ROWS).map(move |n| (at(first.0, n % COLUMNS), at(first.1, n / COLUMNS)))
}

/// Select the auras in view after the first one until one of them is the equipped one.
fn select_others(ctx: &mut Ctx, p: (i32, i32)) -> Step<AuraButton> {
    let mut state = read_button(p);
    let Some(first) = ctx.point_opt("first_aura_slot_pos") else { return Ok(state) };
    let pitch = if ctx.has_key("aura_list_region") {
        ctx.region("aura_list_region")?.w as f64 / COLUMNS as f64
    } else {
        ctx.client()?.w as f64 * 81.0 / 1920.0
    };
    for (x, y) in other_slots(first, pitch) {
        if matches!(state, AuraButton::Unequip | AuraButton::Missing) {
            break;
        }
        ctx.click_xy(x, y)?;
        state = wait_button(ctx, p, 300, |s| s == AuraButton::Unequip)?;
    }
    Ok(state)
}

/// The equipped aura's name according to Roblox's status line. `None` when it isn't known, or when the
/// macro unequipped an aura a moment ago and the line may not show that yet.
fn equipped_name(ctx: &Ctx) -> Option<String> {
    let st = ctx.shared.state.read();
    let lagging = st.macro_unequip_at.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
    st.aura.clone().filter(|_| !lagging)
}

/// The storage's tabs. Auras from events are only in Special.
const REGULAR: &str = "aura_regular_tab";
const SPECIAL: &str = "aura_special_tab";

/// Select the equipped aura. The storage doesn't select it when it opens, and it isn't always the first in
/// the list (locked auras can come before it), so when the first one isn't it, its name is searched for in
/// both tabs: as the whole name, which lists every copy of the aura, then as part of one. The list is scrolled
/// to the top first, because it stays where it was left, also during a search. Returns what the button says
/// about the last one selected, and whether the search box or the tab was changed.
fn select_equipped(ctx: &mut Ctx, p: (i32, i32), name: Option<&str>) -> Step<(AuraButton, bool)> {
    storage_view::auras_to_top(ctx)?;
    let mut state = select_first(ctx, p)?;
    let mut searched = false;
    let Some(name) = name.filter(|_| ctx.has_key("aura_search_bar")) else { return Ok((state, searched)) };
    let whole = ui::exact_search(name);
    let has_tabs = ctx.has_key(REGULAR) && ctx.has_key(SPECIAL);
    let mut tab = REGULAR;
    // The other copies come after the Special tab: an aura that's only there would have all the empty slots of
    // the Regular tab clicked first.
    for (wanted, search, copies) in [
        (REGULAR, whole.as_str(), false),
        (SPECIAL, &whole, false),
        (REGULAR, &whole, true),
        (REGULAR, name, false),
        (SPECIAL, name, false),
    ] {
        // With the storage closed, the name would be typed into the game, where its letters are keys.
        if matches!(state, AuraButton::Unequip | AuraButton::Missing) {
            break;
        }
        if wanted != tab {
            if !has_tabs {
                continue;
            }
            storage_view::show_tab(ctx, wanted)?;
            tab = wanted;
        }
        searched = true;
        storage_view::search_auras(ctx, search)?;
        ctx.sleep_ms(500)?;
        state = select_first(ctx, p)?;
        if copies && state == AuraButton::Equip {
            state = select_others(ctx, p)?;
        }
    }
    Ok((state, searched))
}

/// With the storage open, unequip the equipped aura. The outer error ends the task, the inner one is why
/// the aura is still equipped.
fn unequip_open(ctx: &mut Ctx, p: (i32, i32), mut state: AuraButton) -> Step<Result<&'static str, String>> {
    let name = equipped_name(ctx);
    let mut searched = false;
    if state != AuraButton::Unequip {
        (state, searched) = select_equipped(ctx, p, name.as_deref())?;
    }
    let outcome = match (state, name) {
        (AuraButton::Unequip, _) => {
            if click_unequip(ctx, p)? {
                ctx.shared.state.write().macro_unequip_at = Some(Instant::now());
                Ok("Aura unequipped")
            } else {
                Err("the aura's Unequip button didn't change to Equip after clicking it".into())
            }
        }
        (AuraButton::Missing, _) => Err("the Aura Storage closed before the aura could be unequipped".into()),
        (_, None) => Ok("No aura equipped"),
        (_, Some(name)) => {
            // One picture is enough: this would happen before every walk.
            static SAVED: AtomicBool = AtomicBool::new(false);
            let shot = if SAVED.swap(true, Ordering::Relaxed) {
                String::new()
            } else {
                ctx.save_shot("aura-storage", "not-found")
            };
            Err(format!("\"{name}\" is equipped, but selecting it in the Aura Storage didn't work.{shot}"))
        }
    };
    if searched && state != AuraButton::Missing {
        // Whoever opens the storage next expects the Regular tab and an empty search.
        storage_view::search_auras(ctx, "")?;
        if ctx.has_key(REGULAR) {
            storage_view::show_tab(ctx, REGULAR)?;
        }
    }
    Ok(outcome)
}

/// Unequip the current aura: open the Aura Storage, select the equipped aura (see [`select_equipped`]) and
/// click Unequip. Success is the button turning into Equip. Other tasks wait, so the window isn't left open
/// in front of them.
pub fn unequip(ctx: &mut Ctx) -> Step {
    ctx.require_places(&["aura_menu", "equip_aura_button", "aura_close_button"])?;
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Unequipping aura");
    let p = ctx.point("equip_aura_button")?;
    ctx.critical(|ctx| {
        let state = open_storage(ctx, p)?;
        if state == AuraButton::Missing {
            // If it's open after all, the next camera zoom would scroll its list.
            ctx.click_key("aura_close_button")?;
            ctx.sleep_ms(300)?;
            return fail(
                "the Aura Storage didn't open, or its Equip/Unequip button isn't at 'Equip aura button' (Calibration \
                 page)",
            );
        }
        let outcome = unequip_open(ctx, p, state);
        if let Err(e @ (Abort::Stopped | Abort::Rejoined)) = outcome {
            return Err(e);
        }
        close_storage(ctx, p)?;
        match outcome? {
            Ok(msg) => {
                ctx.log(msg);
                Ok(())
            }
            Err(e) => fail(e),
        }
    })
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
            "no_storage_grass" => &include_bytes!("../../tests/fixtures/aura/no_storage_grass.png")[..],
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

    /// The slots of the list on a screenshot of the windowed preset's 1920 px wide window.
    #[test]
    fn finds_the_other_slots() {
        let slots: Vec<_> = other_slots((819, 423), 650.0 / 8.0).collect();
        assert_eq!(slots.len(), 31);
        for (n, (x, y)) in (1..).zip(slots) {
            let (middle_x, middle_y) = (819 + 81 * (n % 8), 427 + 83 * (n / 8));
            assert!((x - middle_x).abs() <= 12 && (y - middle_y).abs() <= 12, "slot {n}: ({x}, {y})");
        }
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

    /// The storage as it opened with Celestial equipped: nothing is selected. Cut from a screenshot of the
    /// whole 1920x1080 screen, so the button is 23 px lower than on the client.
    #[test]
    fn reads_the_dimmed_button() {
        let png = include_bytes!("../../tests/fixtures/aura/storage_upgrade.png");
        let f = capture::frame_from_png(png, (480, 600)).unwrap();
        for p in [(622, 622), (540, 630), (700, 616)] {
            assert_eq!(button_state(&f, p), AuraButton::NoneSelected, "{p:?}");
        }
        // Not on the Equip button: Remove, Lock and the price of an upgrade.
        for y in [665, 704, 765] {
            assert_eq!(button_state(&f, (622, y)), AuraButton::Missing, "{y}");
        }
        // Grass seen from above: its greens, and lines as even as the button's outline.
        assert_eq!(button_state(&fixture("no_storage_grass"), (622, 599)), AuraButton::Missing);
        // The same greens without the button's outline.
        let mut grass = f.crop(Rect::new(480, 612, 290, 27)).unwrap();
        for px in grass.bgra.chunks_exact_mut(4) {
            if dim_outline([px[2], px[1], px[0]]) {
                px[..3].fill(20);
            }
        }
        assert_eq!(button_state(&grass, (622, 622)), AuraButton::Missing);
    }

    /// What the button is taken for on saved 1920 px wide screenshots, whole screens or the client:
    /// `AURA_SHOTS=<folder> cargo test -p sols-core aura_screenshots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn aura_screenshots() {
        let dir = std::env::var("AURA_SHOTS").expect("set AURA_SHOTS");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|e| e == "png"));
        files.sort();
        let look = |path: &std::path::PathBuf| {
            let f = capture::frame_from_png(&std::fs::read(path).ok()?, (0, 0)).filter(|f| f.width() == 1920)?;
            let state = button_state(&f, (622, if f.height() >= 1080 { 622 } else { 599 }));
            if state != AuraButton::Missing {
                println!("{}: {state:?}", path.display());
            }
            Some(())
        };
        let read: usize = std::thread::scope(|s| {
            let part = files.len().div_ceil(4).max(1);
            let parts: Vec<_> =
                files.chunks(part).map(|c| s.spawn(move || c.iter().filter_map(look).count())).collect();
            parts.into_iter().map(|t| t.join().unwrap()).sum()
        });
        println!("{read} screenshots read");
    }
}
