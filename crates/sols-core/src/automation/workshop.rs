//! Jake's Workshop: adding materials to gear, aura and item recipes, and crafting them once they're
//! complete.
//!
//! What it looks like (1920x1080, Roblox windowed): the tabs, the search box and the list are on the right,
//! the selected recipe on the left. "Open Recipe" opens the Add Ingredients panel in the middle, with Add
//! Everything and Craft. A recipe that was made shows "[ Crafted ]" across its box and can't be selected.

use std::time::{Duration, Instant};

use crate::config::calibration::{Rect, key_info};
use crate::config::{WorkshopJob, WorkshopTab};
use crate::data::workshop;
use crate::discord::messages::STATUS_GREEN;
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{dialogue, paths, ui};

const TITLE: &str = "jake_title_region";
const SEARCH: &str = "jake_search_bar";
const SLOT: &str = "jake_first_slot_region";
const NAME: &str = "jake_recipe_name_region";
const OPEN_RECIPE: &str = "jake_recipe_button";
const ADD_EVERYTHING: &str = "jake_add_everything_button";
const CRAFT: &str = "jake_craft_button";
const CANCEL: &str = "jake_add_cancel_button";
const CLOSE: &str = "jake_close_button";

/// Calibration entries it can't run without.
pub const REQUIRED: &[&str] = &[
    TITLE,
    "jake_gear_tab",
    "jake_aura_tab",
    "jake_item_tab",
    SEARCH,
    SLOT,
    NAME,
    OPEN_RECIPE,
    ADD_EVERYTHING,
    CRAFT,
    CANCEL,
    CLOSE,
    "npc_dialogue_box",
    "npc_dialogue_options_region",
];

const READ: OcrOptions = OcrOptions { scale: 2, color_mask: None };

fn tab_key(tab: WorkshopTab) -> &'static str {
    match tab {
        WorkshopTab::Gear => "jake_gear_tab",
        WorkshopTab::Aura => "jake_aura_tab",
        WorkshopTab::Item => "jake_item_tab",
    }
}

/// Every enabled recipe from the settings (Run now).
pub fn run(ctx: &mut Ctx) -> Step {
    let jobs: Vec<_> = ctx.cfg.workshop.jobs.iter().filter(|j| wanted(j)).cloned().collect();
    if jobs.is_empty() {
        return fail("no recipe is switched on for Jake's Workshop (Crafting page)");
    }
    visit(ctx, jobs)
}

/// The recipes that came due (see [`TaskKind::WorkshopDue`](super::tasks::TaskKind)), as far as they're
/// still switched on.
pub fn run_due(ctx: &mut Ctx, due: &[(String, usize)]) -> Step {
    let jobs: Vec<_> = due
        .iter()
        .filter_map(|(recipe, nth)| ctx.cfg.workshop.job(recipe, *nth))
        .filter(|j| wanted(j))
        .cloned()
        .collect();
    visit(ctx, jobs)
}

fn wanted(job: &WorkshopJob) -> bool {
    job.enabled && !job.recipe.trim().is_empty()
}

fn visit(ctx: &mut Ctx, jobs: Vec<WorkshopJob>) -> Step {
    if jobs.is_empty() {
        return Ok(());
    }
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        let label = key_info(k).map_or(*k, |i| i.label);
        return fail(format!("Jake's Workshop needs '{label}' calibrated (Calibration page)"));
    }
    if !paths::exists(ctx.cfg.paths.slots.get("jake").map(String::as_str).unwrap_or("jake")) {
        return fail("record the 'jake' path first (Paths page)");
    }
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "jake")?;
    // Not cut off halfway, so it's known whether there's a window to close.
    ctx.critical(open)?;
    let worked = jobs.iter().try_for_each(|job| {
        ctx.checkpoint()?;
        ctx.critical(|ctx| work_on(ctx, job))
    });
    // Also when a step failed or another task takes over. (After a Stop nothing can be clicked.)
    if !matches!(worked, Err(Abort::Stopped | Abort::Rejoined)) {
        ctx.critical(close)?;
    }
    worked
}

/// The game's "a" often reads as "o".
fn plain(text: &str) -> String {
    text.to_lowercase().replace('a', "o").replace('\n', " ")
}

fn is_open(ctx: &mut Ctx) -> Step<bool> {
    Ok(is_title(&ctx.ocr_key(TITLE, READ)?))
}

fn is_title(text: &str) -> bool {
    fuzzy::contains_fuzzy(&plain(text), "joke's workshop", 0.7) && !super::crafting::is_title(text)
}

fn wait_open(ctx: &mut Ctx, ms: u64) -> Step<bool> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if is_open(ctx)? {
            return Ok(true);
        }
        if Instant::now() >= end {
            return Ok(false);
        }
        ctx.sleep_ms(300)?;
    }
}

/// Talk to Jake and pick "[ Open ]".
fn open(ctx: &mut Ctx) -> Step {
    ctx.status("Opening Jake's Workshop");
    for _ in 0..2 {
        if is_open(ctx)? {
            return Ok(());
        }
        if !dialogue::is_open(ctx) {
            ctx.tap("e", 80)?;
            ctx.sleep_ms(800)?;
        }
        let Some(buttons) = dialogue::wait_options(ctx, 20)? else { continue };
        let labels = dialogue::option_labels(ctx, &buttons)?;
        // It's the first option, also when its text can't be read.
        let i = dialogue::pick_option(&labels, &["Open"]).unwrap_or(0);
        dialogue::click_option(ctx, buttons[i])?;
        if wait_open(ctx, 5000)? {
            return Ok(());
        }
    }
    let shot = ctx.save_shot("workshop", "not-open");
    fail(format!("Jake's Workshop didn't open. Check that the 'jake' path ends next to Jake.{shot}"))
}

/// Close the workshop, and the Add Ingredients panel if a failed step left it open.
fn close(ctx: &mut Ctx) -> Step {
    for attempt in 0..3 {
        if !is_open(ctx)? {
            return Ok(());
        }
        if attempt > 0 {
            ctx.click_key(CANCEL)?;
            ctx.sleep_ms(400)?;
        }
        ctx.click_key(CLOSE)?;
        ctx.sleep_ms(700)?;
    }
    if is_open(ctx)? {
        ctx.warn("Jake's Workshop is still open after clicking its X");
    }
    Ok(())
}

/// What the first box of the list shows after a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Empty,
    /// Made before.
    Crafted,
    Listed,
    /// There are others below it, so the search didn't work.
    Several,
}

fn read_slot(text: &str) -> Slot {
    let text = plain(text);
    if fuzzy::contains_fuzzy(&text, "crofted", 0.85) {
        Slot::Crafted
    } else if text.chars().filter(|c| c.is_alphabetic()).count() >= 5 {
        Slot::Listed
    } else {
        Slot::Empty
    }
}

/// Whether a recipe's box is between these rows of the list, by the white corners of its frame. `slot` is the list's
/// first box.
fn has_box(f: &Frame, slot: Rect, top: i32, bottom: i32) -> bool {
    let (around, inside, corner) = (slot.h / 12, (slot.h / 23).max(3), (slot.h / 20).max(3));
    let brightness = |x: i32, y: i32| f.pixel(x, y).map_or(0, |p| p[0].min(p[1]).min(p[2]));
    // A bright sky behind the list isn't a line: that's dark a few pixels further in.
    let is_line = |x: i32, y: i32, inward: i32| brightness(x, y) >= 215 && brightness(x + inward * inside, y) < 150;
    let has_corner = |edge: i32, inward: i32| {
        (edge - around..=edge + around).any(|x| {
            let mut run = 0;
            (top..bottom).any(|y| {
                run = if is_line(x, y, inward) { run + 1 } else { 0 };
                run >= corner
            })
        })
    };
    has_corner(slot.x, 1) && has_corner(slot.x + slot.w, -1)
}

/// What's in the list, for a recipe whose name can't be read.
fn look_at_list(f: &Frame, slot: Rect) -> Slot {
    let below = slot.y + slot.h + slot.h / 20;
    if !has_box(f, slot, slot.y - slot.h / 12, below) {
        Slot::Empty
    } else if has_box(f, slot, below, below + slot.h) {
        Slot::Several
    } else {
        Slot::Listed
    }
}

/// The part of the screen that [`look_at_list`] needs.
fn list_area(slot: Rect) -> Rect {
    let around = slot.h / 8;
    Rect::new(slot.x - around, slot.y - around, slot.w + 2 * around, 2 * slot.h + 2 * around)
}

/// Whether the name at the top left is `recipe`'s.
fn is_selected(name: &str, tab: WorkshopTab, recipe: &str) -> bool {
    let name = plain(name);
    if fuzzy::contains_fuzzy(&name, "select o recipe", 0.75) {
        return false;
    }
    if !workshop::name_is_readable(tab, recipe) {
        return true;
    }
    // "Solar Device" and "Lunar Device" are close, so it has to be nearer to this one than to any other.
    let score = |r: &str| fuzzy::ratio(name.trim(), &plain(r));
    let own = score(recipe);
    own >= 0.6 && workshop::recipes(tab).iter().all(|r| *r == recipe || score(r) < own)
}

/// List only this recipe, and see whether it's there.
fn find(ctx: &mut Ctx, tab: WorkshopTab, recipe: &str) -> Step<Slot> {
    ctx.click_key(tab_key(tab))?;
    ctx.sleep_ms(500)?;
    ctx.click_key(SEARCH)?;
    ctx.sleep_ms(400)?;
    // The last search is still in the box, also after switching tabs.
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.type_text(&workshop::search(recipe))?;
    ctx.tap("enter", 40)?;
    ctx.sleep_ms(1200)?;
    let slot = read_slot(&ctx.ocr_key(SLOT, READ)?);
    if slot != Slot::Empty || workshop::name_is_readable(tab, recipe) {
        return Ok(slot);
    }
    let r = ctx.region(SLOT)?;
    Ok(ctx.grab(list_area(r)).map_or(Slot::Empty, |f| look_at_list(&f, r)))
}

fn work_on(ctx: &mut Ctx, job: &WorkshopJob) -> Step {
    let recipe = workshop::canonical(job.tab, &job.recipe);
    ctx.status(format!("Jake's Workshop: {recipe}"));
    let mut slot = find(ctx, job.tab, &recipe)?;
    if slot == Slot::Empty {
        slot = find(ctx, job.tab, &recipe)?;
    }
    match slot {
        Slot::Empty => {
            let shot = ctx.save_shot("workshop", "not-found");
            ctx.warn(format!("Jake's Workshop: {recipe} isn't in the {:?} tab's list.{shot}", job.tab));
            return Ok(());
        }
        // Materials added to another recipe are gone.
        Slot::Several => {
            let shot = ctx.save_shot("workshop", "several");
            ctx.warn(format!("Jake's Workshop: the search for {recipe} lists more than one recipe.{shot}"));
            return Ok(());
        }
        Slot::Crafted => return already_made(ctx, job, &recipe, false),
        Slot::Listed => {}
    }
    ctx.click_key_center(SLOT)?;
    ctx.sleep_ms(700)?;
    // Materials added to another recipe are gone, so nothing more is clicked unless it's the right one.
    if !is_selected(&ctx.ocr_key(NAME, READ)?, job.tab, &recipe) {
        ctx.click_key_center(SLOT)?;
        ctx.sleep_ms(900)?;
        let name = ctx.ocr_key(NAME, READ)?;
        if !is_selected(&name, job.tab, &recipe) {
            let shot = ctx.save_shot("workshop", "not-selected");
            let name = name.replace('\n', " ");
            ctx.warn(format!("Jake's Workshop: {recipe} wasn't selected (it shows \"{name}\").{shot}"));
            return Ok(());
        }
    }
    let wait = |s: f32| (s.max(1.0) * 1000.0) as u64;
    let (add_wait, craft_wait) = (wait(ctx.cfg.crafting.add_wait_s), wait(ctx.cfg.crafting.craft_wait_s));
    ctx.click_key(OPEN_RECIPE)?;
    ctx.sleep_ms(2000)?;
    ctx.click_key(ADD_EVERYTHING)?;
    ctx.sleep_ms(add_wait)?;
    if job.craft {
        ctx.click_key(CRAFT)?;
        ctx.sleep_ms(craft_wait)?;
    }
    ctx.click_key(CANCEL)?;
    ctx.sleep_ms(500)?;
    ctx.stat(Stat::WorkshopRecipe(&recipe));
    ctx.log(format!("Jake's Workshop: added what you have to {recipe}"));
    if job.craft && read_slot(&ctx.ocr_key(SLOT, READ)?) == Slot::Crafted {
        return already_made(ctx, job, &recipe, true);
    }
    Ok(())
}

/// A made recipe can't be made again, so its job is switched off.
fn already_made(ctx: &mut Ctx, job: &WorkshopJob, recipe: &str, just_now: bool) -> Step {
    let text = if just_now { format!("{recipe} is crafted") } else { format!("{recipe} was crafted before") };
    ctx.log(format!("Jake's Workshop: {text}; switching it off on the Crafting page"));
    let result = ctx.shared.modify_config(|c| {
        for j in c.workshop.jobs.iter_mut().filter(|j| j.tab == job.tab && j.recipe == job.recipe) {
            j.enabled = false;
        }
    });
    if let Err(e) = result {
        ctx.warn(format!("Saving the settings failed: {e:#}"));
    }
    if just_now {
        ctx.shared.stats.lock().add_history("workshop", text.clone());
        if ctx.cfg.webhook.status_messages {
            ctx.webhook_status("Jake's Workshop", &format!("{text}."), STATUS_GREEN, true);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots() {
        assert_eq!(read_slot("[ Crofted ]"), Slot::Crafted);
        assert_eq!(read_slot("Item Collector\n[ Crafted ]\nAutomatically collects"), Slot::Crafted);
        assert_eq!(read_slot("[T-1] Luck Glove [Right]\nA glove with a really simple structure."), Slot::Listed);
        assert_eq!(read_slot(""), Slot::Empty);
        assert_eq!(read_slot("' .- |"), Slot::Empty);
        // "Craft" alone, as in Craftsman's descriptions, isn't it.
        assert_eq!(read_slot("Crafting made easy"), Slot::Listed);
    }

    /// The Crimson Moon's name can't be read, so its box is found by its frame.
    #[test]
    fn unreadable_recipes_are_found_by_their_box() {
        let png = include_bytes!("../../tests/fixtures/workshop/one_recipe.png");
        let one = crate::platform::capture::frame_from_png(png, (1424, 289)).unwrap();
        let slot = Rect::new(1436, 301, 420, 116);
        assert_eq!(look_at_list(&one, slot), Slot::Listed);

        // The same list with the box gone, and with a second one below it.
        let row = (one.rect.w * 4) as usize;
        let rows = |from: i32, to: i32| ((from - one.rect.y) as usize * row)..((to - one.rect.y) as usize * row);
        let (first, below) = (rows(slot.y - 2, slot.y + 112), rows(slot.y + 122, slot.y + 236));
        let mut none = Frame { rect: one.rect, bgra: one.bgra.clone() };
        none.bgra.copy_within(below.clone(), first.start);
        none.bgra.copy_within(rows(slot.y + 122, slot.y + 130), rows(slot.y + 110, slot.y + 118).start);
        assert_eq!(look_at_list(&none, slot), Slot::Empty);
        let mut two = Frame { rect: one.rect, bgra: one.bgra.clone() };
        two.bgra.copy_within(first, below.start);
        assert_eq!(look_at_list(&two, slot), Slot::Several);
    }

    #[test]
    fn selected_recipe() {
        let gear = |name, recipe| is_selected(name, WorkshopTab::Gear, recipe);
        assert!(gear("Luck Glove", "Luck Glove"));
        assert!(gear("Luck Clove", "Luck Glove"));
        assert!(!gear("Desire Glove", "Luck Glove"));
        assert!(!gear("[ Select a Recipe ]", "Luck Glove"));
        assert!(!gear("", "Luck Glove"));
        assert!(!gear("Solar Device", "Lunar Device"));
        assert!(!gear("Lunar Device", "Solar Device"));
        // An aura's name can be in any font.
        assert!(is_selected("", WorkshopTab::Aura, "Eclipse"));
        assert!(!is_selected("[ Select o Recipe ]", WorkshopTab::Aura, "Eclipse"));
    }

    #[test]
    fn title() {
        assert!(is_title("Joke's Workshop"));
        assert!(is_title("Jake's Workshop"));
        assert!(is_title("Jol<e's Workshop"));
        assert!(!is_title("Stella's Workshop"));
        assert!(!is_title(""));
    }
}
