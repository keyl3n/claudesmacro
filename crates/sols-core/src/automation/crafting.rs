//! Stella's cauldron crafting (EndSol `_potion_prep_sequence` / `_potion_simple_session`).

use crate::config::{AutoAddState, CraftJob};
use crate::tracking::stats::Stat;

use super::ctx::{Ctx, Step, fail};
use super::{paths, ui};

/// Distance between neighbouring potion slots in the cauldron list, as a fraction of the client
/// height (~128 px at 1080p), used to reach the 2nd/3rd result of a search.
const SLOT_SPACING: f64 = 0.1185;

/// Auto Add button state from its median color: OFF ~(7,7,5), ON ~(22,66,17) green,
/// ON+CRAFT ~(18,66,54) turquoise.
pub fn classify_auto(rgb: [u8; 3]) -> Option<AutoAddState> {
    let (r, g, b) = (rgb[0] as i32, rgb[1] as i32, rgb[2] as i32);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    if mx < 50 && mx - mn < 20 {
        return Some(AutoAddState::Off);
    }
    if g > r + 15 && g - b > 20 {
        return Some(AutoAddState::On);
    }
    if g > r + 15 && g - b <= 20 && b >= 25 {
        return Some(AutoAddState::OnCraft);
    }
    None
}

fn auto_state(ctx: &mut Ctx) -> Option<AutoAddState> {
    let r = ctx.region("potion_auto_state_region").ok()?;
    let f = ctx.grab(r)?;
    classify_auto(f.median_rgb())
}

fn order(s: AutoAddState) -> i32 {
    match s {
        AutoAddState::Off => 0,
        AutoAddState::On => 1,
        AutoAddState::OnCraft => 2,
    }
}

/// Cycle the Auto button (off -> on -> on+craft) to `target`, verifying every click.
fn ensure_auto(ctx: &mut Ctx, target: AutoAddState) -> Step {
    if !ctx.has_key("potion_auto_state_region") || !ctx.has_key("potion_auto_add_button") {
        return Ok(());
    }
    let Some(mut state) = auto_state(ctx) else {
        ctx.warn("Cauldron Auto button state unreadable; leaving it alone");
        return Ok(());
    };
    let clicks = (order(target) - order(state)).rem_euclid(3);
    for _ in 0..clicks {
        ctx.click_key("potion_auto_add_button")?;
        ctx.sleep_ms(600)?;
        if ctx.has_key("potion_add_cancel_button") {
            ctx.click_key("potion_add_cancel_button")?;
            ctx.sleep_ms(400)?;
        }
        match auto_state(ctx) {
            Some(s) if s != state => state = s,
            _ => {
                ctx.warn("Cauldron Auto button did not change as expected; stopping Auto management");
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Press F at the cauldron to open it ("Craft Potion"; E would talk to Stella instead). When the
/// Auto button region is calibrated, its color tells whether the cauldron UI is up, so F is
/// retried (once more) only if it did not open; pressing F on an open cauldron could close it.
fn open_cauldron(ctx: &mut Ctx) -> Step {
    ctx.status("Opening Stella's cauldron");
    let can_check = ctx.has_key("potion_auto_state_region");
    for attempt in 1..=2 {
        ctx.tap("f", 80)?;
        ctx.sleep_ms(1500)?;
        if !can_check || auto_state(ctx).is_some() {
            return Ok(());
        }
        ctx.warn(format!("Stella's cauldron did not open after pressing F ({attempt}/2)"));
    }
    fail("Stella's cauldron did not open; check that the 'stella_cauldron' path ends next to the cauldron")
}

/// One "Add Everything + Craft" cycle as (button, ms to wait after clicking it). Both buttons are on the Add
/// Ingredients panel, so its X has to come after Craft. The X leaves the panel closed whether or not Craft already
/// closed it, so the next cycle's Open Recipe click always opens it. Without the X calibrated the panel's state
/// after Craft is unknown (Open Recipe could close it again), so only the first cycle opens it.
fn cycle_clicks(first: bool, can_close: bool, add_wait: u64, craft_wait: u64) -> Vec<(&'static str, u64)> {
    let mut clicks = Vec::new();
    if first || can_close {
        clicks.push(("potion_recipe_button", 2000));
    }
    clicks.push(("potion_add_everything_button", add_wait));
    clicks.push(("potion_craft_button", craft_wait));
    if can_close {
        clicks.push(("potion_add_cancel_button", 400));
    }
    clicks
}

/// The scheduled crafting session: every enabled job from the Crafting settings.
pub fn run(ctx: &mut Ctx) -> Step {
    let jobs: Vec<_> =
        ctx.cfg.crafting.jobs.iter().filter(|j| j.enabled && !j.potion.trim().is_empty()).cloned().collect();
    craft(ctx, jobs)
}

/// The scheduled jobs that came due (see [`TaskKind::CraftDue`](super::tasks::TaskKind)). Jobs
/// switched off or removed since they were queued are left out.
pub fn run_due(ctx: &mut Ctx, due: &[(String, usize)]) -> Step {
    let jobs: Vec<_> = due
        .iter()
        .filter_map(|(potion, nth)| ctx.cfg.crafting.job(potion, *nth))
        .filter(|j| j.enabled && !j.potion.trim().is_empty())
        .cloned()
        .collect();
    craft(ctx, jobs)
}

/// Calibration entries crafting can't run without.
pub const REQUIRED: &[&str] = &[
    "potion_search_bar",
    "potion_first_potion_slot_pos",
    "potion_recipe_button",
    "potion_add_everything_button",
    "potion_craft_button",
];

/// Walk to the cauldron and craft `jobs` (also used for "Craft <potion>" daily quests).
pub fn craft(ctx: &mut Ctx, jobs: Vec<CraftJob>) -> Step {
    if jobs.is_empty() {
        return Ok(());
    }
    for k in REQUIRED {
        if !ctx.has_key(k) {
            return fail(format!("crafting needs '{k}' calibrated"));
        }
    }
    if !paths::exists(ctx.cfg.paths.slots.get("stella_cauldron").map(String::as_str).unwrap_or("stella_cauldron")) {
        return fail("record the 'stella_cauldron' path first (Paths tab)");
    }
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "stella_cauldron")?;
    // Not cut off halfway, so it's known whether there's a cauldron to close.
    ctx.critical(open_cauldron)?;
    let crafted = craft_jobs(ctx, jobs);
    // Also when a step failed or another task takes over: no other menu opens behind the cauldron. (A Stop
    // can't click.)
    let closed = ctx.critical(|ctx| close_cauldron(ctx, crafted.is_ok()));
    crafted?;
    closed?;
    ctx.stat(Stat::CraftSession);
    Ok(())
}

/// Close the cauldron. Unless the jobs are `finished`, the Add Ingredients panel may be open on top of it, or
/// still opening from the last click.
fn close_cauldron(ctx: &mut Ctx, finished: bool) -> Step {
    if !finished && ctx.has_key("potion_add_cancel_button") {
        ctx.sleep_ms(1000)?;
        ctx.click_key("potion_add_cancel_button")?;
        ctx.sleep_ms(400)?;
    }
    if ctx.has_key("potion_close_button") {
        ctx.click_key("potion_close_button")?;
        ctx.sleep_ms(400)?;
    }
    Ok(())
}

/// Craft `jobs` at the open cauldron.
fn craft_jobs(ctx: &mut Ctx, jobs: Vec<CraftJob>) -> Step {
    let (add_wait, craft_wait) = (
        (ctx.cfg.crafting.add_wait_s.max(0.3) * 1000.0) as u64,
        (ctx.cfg.crafting.craft_wait_s.max(1.0) * 1000.0) as u64,
    );
    for job in jobs {
        ctx.status(format!("Crafting {}", job.potion));
        if ctx.has_key("potion_items_tab") {
            ctx.click_key("potion_items_tab")?;
            ctx.sleep_ms(300)?;
            ctx.click_key("potion_items_tab")?;
            ctx.sleep_ms(300)?;
        }
        ctx.click_key("potion_search_bar")?;
        ctx.sleep_ms(400)?;
        ctx.ctrl_a()?;
        ctx.tap("backspace", 40)?;
        let (search, slot) = crate::data::recipes::cauldron_lookup(&job.potion);
        ctx.type_text(&super::ui::exact_search(&search))?;
        ctx.tap("enter", 40)?;
        ctx.sleep_ms(1500)?;
        let (x, y) = ctx.point("potion_first_potion_slot_pos")?;
        let client_h = ctx.client()?.h;
        let y = y + (slot as f64 * SLOT_SPACING * client_h as f64).round() as i32;
        for _ in 0..2 {
            ctx.click_xy(x, y)?;
            ctx.sleep_ms(300)?;
        }
        ensure_auto(ctx, ctx.cfg.crafting.auto_state)?;
        let can_close = ctx.has_key("potion_add_cancel_button");
        for cycle in 0..job.cycles.max(1) {
            for (key, wait_ms) in cycle_clicks(cycle == 0, can_close, add_wait, craft_wait) {
                ctx.click_key(key)?;
                ctx.sleep_ms(wait_ms)?;
            }
        }
        ctx.stat(Stat::Crafted(&job.potion, job.cycles.max(1) as u64));
        ctx.log(format!("Crafted {} ({} cycles)", job.potion, job.cycles.max(1)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_colors() {
        assert_eq!(classify_auto([7, 7, 5]), Some(AutoAddState::Off));
        assert_eq!(classify_auto([22, 66, 17]), Some(AutoAddState::On));
        assert_eq!(classify_auto([18, 66, 54]), Some(AutoAddState::OnCraft));
        assert_eq!(classify_auto([200, 30, 30]), None);
    }

    #[test]
    fn craft_is_clicked_before_the_panel_closes() {
        let keys = |first, can_close| -> Vec<&str> {
            cycle_clicks(first, can_close, 1000, 4000).into_iter().map(|(key, _)| key).collect()
        };
        let (open, add, craft, close) =
            ("potion_recipe_button", "potion_add_everything_button", "potion_craft_button", "potion_add_cancel_button");
        // With the X calibrated, every cycle opens the panel and closes it only after Craft.
        assert_eq!(keys(true, true), [open, add, craft, close]);
        assert_eq!(keys(false, true), [open, add, craft, close]);
        // Without it, only the first cycle opens the panel.
        assert_eq!(keys(true, false), [open, add, craft]);
        assert_eq!(keys(false, false), [add, craft]);
    }
}
