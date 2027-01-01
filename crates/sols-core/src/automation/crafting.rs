//! Stella's cauldron crafting (EndSol `_potion_prep_sequence` / `_potion_simple_session`).

use std::collections::HashMap;

use crate::config::{AutoAddState, CraftJob};
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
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

/// "Stella's Workshop", at the top right of the open cauldron.
const TITLE: &str = "cauldron_title_region";
const READ: OcrOptions = OcrOptions { scale: 2, color_mask: None };

pub fn is_title(text: &str) -> bool {
    // Jake has a workshop too.
    let score = |name: &str| fuzzy::best_line_score(text, &format!("{name}'s workshop"), 1);
    score("stella") >= 0.6 && score("stella") > score("joke").max(score("jake"))
}

/// Is the cauldron open? `None` if nothing is calibrated that could tell. Without the title's place only the colour of
/// the Auto button is left, which grass, snow and the night often have too.
fn is_open(ctx: &mut Ctx) -> Step<Option<bool>> {
    if ctx.has_key(TITLE) {
        return Ok(Some(is_title(&ctx.ocr_key(TITLE, READ)?)));
    }
    Ok(ctx.has_key("potion_auto_state_region").then(|| auto_state(ctx).is_some()))
}

/// Press F at the cauldron to open it ("Craft Potion"; E would talk to Stella instead). F is pressed again only if it
/// did not open: on an open cauldron it could close it.
fn open_cauldron(ctx: &mut Ctx) -> Step {
    ctx.status("Opening Stella's cauldron");
    for attempt in 1..=2 {
        ctx.tap("f", 80)?;
        // The first check can come before the window has finished opening.
        for _ in 0..3 {
            ctx.sleep_ms(1200)?;
            if is_open(ctx)? != Some(false) {
                return Ok(());
            }
        }
        ctx.warn(format!("Stella's cauldron did not open after pressing F ({attempt}/2)"));
    }
    let shot = ctx.save_shot("crafting", "not-open");
    fail(format!(
        "Stella's cauldron did not open. Check that the 'stella_cauldron' path ends next to the cauldron, and the \
         workshop title under Crafting on the Calibration page.{shot}"
    ))
}

/// Something may have closed the cauldron since (the game does it, for example, when the character is moved away).
fn still_open(ctx: &mut Ctx) -> Step {
    for _ in 0..3 {
        if is_open(ctx)? != Some(false) {
            return Ok(());
        }
        ctx.sleep_ms(1000)?;
    }
    let shot = ctx.save_shot("crafting", "closed");
    fail(format!("Stella's cauldron isn't open anymore.{shot}"))
}

const CRAFT_BUTTON: &str = "potion_craft_button";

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
    clicks.push((CRAFT_BUTTON, craft_wait));
    if can_close {
        clicks.push(("potion_add_cancel_button", 400));
    }
    clicks
}

/// How far an interrupted job got, so it goes on there instead of starting over (`SharedState::craft_progress`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    done: u32,
    of: u32,
}

impl Progress {
    fn is_finished(self) -> bool {
        self.done >= self.of
    }
}

/// The cycles of a job that are done already. Nothing counts if their number was changed in the settings.
fn done_before(progress: Option<&Progress>, cycles: u32) -> u32 {
    progress.filter(|p| p.of == cycles).map_or(0, |p| p.done)
}

/// A job on a trip to the cauldron.
struct Work {
    job: CraftJob,
    /// Its entry in `SharedState::craft_progress`.
    key: String,
}

impl Work {
    fn cycles(&self) -> u32 {
        self.job.cycles.max(1)
    }
}

/// Jobs that came due and all of them (Run now, the Schedule page) don't share their progress.
fn progress_key(all: bool, potion: &str, nth: usize) -> String {
    format!("{}:{}:{nth}", if all { "all" } else { "due" }, crate::util::norm_key(potion))
}

/// The jobs of an interrupted [`TaskKind::CraftDue`](super::tasks::TaskKind) that aren't finished.
pub fn unfinished(progress: &mut HashMap<String, Progress>, jobs: &[(String, usize)]) -> Vec<(String, usize)> {
    let mut left = jobs.to_vec();
    left.retain(|(potion, nth)| {
        let key = progress_key(false, potion, *nth);
        let finished = progress.get(&key).is_some_and(|p| p.is_finished());
        if finished {
            progress.remove(&key);
        }
        !finished
    });
    left
}

/// Every enabled job from the Crafting settings.
pub fn run(ctx: &mut Ctx) -> Step {
    let cfg = &ctx.cfg.crafting;
    let work = (0..cfg.jobs.len())
        .filter_map(|i| cfg.job_ref(i).map(|(potion, nth)| (&cfg.jobs[i], progress_key(true, &potion, nth))))
        .filter(|(job, _)| wanted(job))
        .map(|(job, key)| Work { job: job.clone(), key })
        .collect();
    craft(ctx, work)
}

/// The scheduled jobs that came due (see [`TaskKind::CraftDue`](super::tasks::TaskKind)). Jobs
/// switched off or removed since they were queued are left out.
pub fn run_due(ctx: &mut Ctx, due: &[(String, usize)]) -> Step {
    let work = due
        .iter()
        .filter_map(|(potion, nth)| Some((ctx.cfg.crafting.job(potion, *nth)?, progress_key(false, potion, *nth))))
        .filter(|(job, _)| wanted(job))
        .map(|(job, key)| Work { job: job.clone(), key })
        .collect();
    craft(ctx, work)
}

fn wanted(job: &CraftJob) -> bool {
    job.enabled && !job.potion.trim().is_empty()
}

/// Craft `potion` once, for a daily quest.
pub fn craft_once(ctx: &mut Ctx, potion: &str) -> Step {
    let job = CraftJob { enabled: true, potion: potion.to_string(), cycles: 1, ..CraftJob::default() };
    craft(ctx, vec![Work { job, key: format!("quest:{potion}") }])
}

/// Calibration entries crafting can't run without.
pub const REQUIRED: &[&str] = &[
    "potion_search_bar",
    "potion_first_potion_slot_pos",
    "potion_recipe_button",
    "potion_add_everything_button",
    "potion_craft_button",
];

/// Walk to the cauldron and craft what's left of `work`.
fn craft(ctx: &mut Ctx, work: Vec<Work>) -> Step {
    let keys: Vec<String> = work.iter().map(|w| w.key.clone()).collect();
    let result = craft_left(ctx, work);
    // After an interruption it goes on where it was.
    if matches!(result, Ok(()) | Err(Abort::Failed(_))) {
        let mut st = ctx.shared.state.write();
        for key in keys {
            st.craft_progress.remove(&key);
        }
    }
    result
}

fn craft_left(ctx: &mut Ctx, mut work: Vec<Work>) -> Step {
    {
        let st = ctx.shared.state.read();
        work.retain(|w| done_before(st.craft_progress.get(&w.key), w.cycles()) < w.cycles());
    }
    if work.is_empty() {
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
    // A walk that ended in the wrong place mostly works the second time.
    if let Err(Abort::Failed(why)) = trip(ctx, &work) {
        ctx.warn(format!("{why} Walking to the cauldron once more."));
        let st = ctx.shared.state.read();
        work.retain(|w| done_before(st.craft_progress.get(&w.key), w.cycles()) < w.cycles());
        drop(st);
        trip(ctx, &work)?;
    }
    ctx.stat(Stat::CraftSession);
    Ok(())
}

/// Walk to the cauldron, craft and close it.
fn trip(ctx: &mut Ctx, work: &[Work]) -> Step {
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "stella_cauldron")?;
    // Not cut off halfway, so it's known whether there's a cauldron to close.
    ctx.critical(open_cauldron)?;
    let crafted = work.iter().try_for_each(|w| craft_job(ctx, w));
    // Also when a step failed or another task takes over: no other menu opens behind the cauldron. (A Stop
    // can't click.)
    let closed = ctx.critical(|ctx| close_cauldron(ctx, crafted.is_ok()));
    crafted?;
    closed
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

/// Craft one job at the open cauldron, from the cycle where it was interrupted.
fn craft_job(ctx: &mut Ctx, work: &Work) -> Step {
    let (potion, cycles) = (&work.job.potion, work.cycles());
    let before = done_before(ctx.shared.state.read().craft_progress.get(&work.key), cycles);
    let mut done = before;
    let result = craft_cycles(ctx, work, &mut done);
    let now = done - before;
    if now > 0 {
        ctx.stat(Stat::Crafted(potion, now as u64));
    }
    // Whether the game had the materials isn't checked, so this says what was clicked.
    match (&result, done < cycles) {
        (Ok(()), _) | (_, false) if before == 0 => ctx.log(format!("{potion}: clicked Craft ({cycles} cycles)")),
        (Ok(()), _) | (_, false) => {
            ctx.log(format!("{potion}: clicked Craft ({now} more cycles, {cycles} with those from before)"));
        }
        (Err(_), true) if now == 0 => {}
        (Err(_), true) => {
            ctx.log(format!("{potion}: clicked Craft ({done} of {cycles} cycles) before it was interrupted"))
        }
    }
    result
}

fn craft_cycles(ctx: &mut Ctx, work: &Work, done: &mut u32) -> Step {
    let (add_wait, craft_wait) = (
        (ctx.cfg.crafting.add_wait_s.max(0.3) * 1000.0) as u64,
        (ctx.cfg.crafting.craft_wait_s.max(1.0) * 1000.0) as u64,
    );
    let (potion, cycles) = (&work.job.potion, work.cycles());
    ctx.status(format!("Crafting {potion}"));
    still_open(ctx)?;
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
    let (search, slot) = crate::data::recipes::cauldron_lookup(potion);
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
    let mut first = true;
    while *done < cycles {
        ctx.status(format!("Crafting {potion} ({} of {cycles})", *done + 1));
        // Without the X calibrated, the Add Ingredients panel may be in front.
        if can_close && !first {
            still_open(ctx)?;
        }
        for (key, wait_ms) in cycle_clicks(first, can_close, add_wait, craft_wait) {
            if key == CRAFT_BUTTON {
                // It counts as soon as it's clicked: most interruptions come in the wait after it.
                ctx.critical(|ctx| ctx.click_key(key))?;
                *done += 1;
                let progress = Progress { done: *done, of: cycles };
                ctx.shared.state.write().craft_progress.insert(work.key.clone(), progress);
            } else {
                ctx.click_key(key)?;
            }
            ctx.sleep_ms(wait_ms)?;
        }
        first = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::{PRESET_WINDOWED_1080, Rect};
    use crate::platform::capture;
    use crate::platform::ocr::OcrService;

    #[test]
    fn the_cauldrons_title() {
        for text in ["Stella's Workshop", "Stello's Workshop", "Stella•s Workshop\n"] {
            assert!(is_title(text), "{text}");
        }
        for text in [
            "",
            "Jake's Workshop",
            "Joke's Workshop",
            "Jol<e's Workshop",
            "dolce's Workshop",
            "Workshop",
            "Stella",
            "Start Memory Match",
        ] {
            assert!(!is_title(text), "{text}");
        }
    }

    fn reads_title(ocr: &OcrService, shot: &[u8], origin: (i32, i32)) -> Option<(bool, String)> {
        let v = PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == TITLE).unwrap().1;
        let title = capture::frame_from_png(shot, origin)?.crop(Rect::new(v[0], v[1], v[2], v[3]))?;
        let text = ocr.read(&title, READ).unwrap_or_default();
        Some((is_title(&text), text))
    }

    /// Needs the system's OCR, so it isn't part of the normal test run.
    #[test]
    #[ignore]
    fn reads_the_cauldrons_title() {
        let ocr = OcrService::start();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let open = include_bytes!("../../tests/fixtures/crafting/cauldron_title.png");
        let grass = include_bytes!("../../tests/fixtures/crafting/no_cauldron.png");
        assert!(reads_title(&ocr, open, (1480, 163)).unwrap().0);
        assert!(!reads_title(&ocr, grass, (1480, 163)).unwrap().0);
    }

    /// Which screenshots in a folder (Roblox in a 1920x1017 window) show an open cauldron:
    /// `CAULDRON_SHOTS=folder cargo test -- --ignored cauldron_folder --nocapture`.
    #[test]
    #[ignore]
    fn cauldron_folder() {
        let Ok(dir) = std::env::var("CAULDRON_SHOTS") else { return };
        let ocr = OcrService::start();
        std::thread::sleep(std::time::Duration::from_secs(2));
        for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if let Some(read) = reads_title(&ocr, &std::fs::read(&path).unwrap(), (0, 23)) {
                println!("{read:?} {}", path.display());
            }
        }
    }

    #[test]
    fn auto_colors() {
        assert_eq!(classify_auto([7, 7, 5]), Some(AutoAddState::Off));
        assert_eq!(classify_auto([22, 66, 17]), Some(AutoAddState::On));
        assert_eq!(classify_auto([18, 66, 54]), Some(AutoAddState::OnCraft));
        assert_eq!(classify_auto([200, 30, 30]), None);
    }

    #[test]
    fn an_interrupted_job_goes_on_where_it_was() {
        assert_eq!(done_before(None, 5), 0);
        assert_eq!(done_before(Some(&Progress { done: 3, of: 5 }), 5), 3);
        // The number of cycles was changed since.
        assert_eq!(done_before(Some(&Progress { done: 3, of: 5 }), 8), 0);

        let job = |potion: &str| (potion.to_string(), 0);
        let jobs = [job("Rage Potion"), job("Haste Potion I"), job("Lucky Potion L")];
        let mut progress = HashMap::from([
            (progress_key(false, "rage potion", 0), Progress { done: 80, of: 80 }),
            (progress_key(false, "Haste Potion I", 0), Progress { done: 62, of: 80 }),
            // Another trip, with every job.
            (progress_key(true, "Lucky Potion L", 0), Progress { done: 5, of: 5 }),
        ]);
        assert_eq!(unfinished(&mut progress, &jobs), jobs[1..]);
        // The next time the finished one is due, it starts from zero.
        assert_eq!(unfinished(&mut progress, &jobs), jobs);
        assert_eq!(progress.len(), 2);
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
