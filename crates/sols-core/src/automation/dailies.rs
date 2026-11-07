//! Daily quests (EndSol `_perform_quest_claim_sequence_impl`) and the Season Pass "Claim All".
//!
//! Each run opens the Daily Quests window, claims finished quests, reads the 3 quests by OCR
//! and handles each by its type's setting (Daily quests settings):
//! - Do: passive quests (rolls, playtime, biomes, auras, auto-collected items) finish through
//!   normal play; Use / Craft / Catch / Obby quests get a helper task.
//! - Reroll: only with a FREE reroll. The macro never pays Robux: it reads the reroll button
//!   first and won't click "Buy Reroll", and if Roblox's purchase prompt shows up anyway it is
//!   closed before anything else is clicked (its Buy button covers the quest rows).
//! - Skip: left alone.
//!
//! Progress is kept per day in `data/dailies.json` so nothing is done twice. The day rolls over
//! at 00:00 UTC (9 am KST), when the game refreshes the quests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::CraftJob;
use crate::config::calibration::Rect;
use crate::data::daily_quests::{self, DailyAction, DailyWork};
use crate::discord::messages::{STATUS_GREY, STATUS_RED};
use crate::platform::capture::{Frame, rgb_close};
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, unix_now};

use super::ctx::{Abort, Ctx, Step, fail};
use super::tasks::TaskKind;
use super::{crafting, fishing, paths, ui};

const QUEST_KEYS: [&str; 3] = ["quest1_button", "quest2_button", "quest3_button"];
const OCR_KEYS: [&str; 3] = ["daily_quest1_ocr_region", "daily_quest2_ocr_region", "daily_quest3_ocr_region"];
const REROLL_BUTTON: &str = "daily_reroll_button";
const REROLL_TEXT: &str = "daily_reroll_ocr_region";
/// A helper that failed (e.g. no potions in the inventory) is tried again after this long.
const RETRY_AFTER_S: i64 = 2 * 60 * 60;

/// One daily quest as last read, for the GUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DailyQuestView {
    pub text: String,
    /// What the macro does about it ("doing: use 5x Speed Potion", "skipped", ...).
    pub plan: String,
}

/// Today's progress (`data/dailies.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct DayState {
    /// UTC date the state belongs to; a different date means the quests were refreshed.
    day: String,
    rerolls_used: u32,
    /// The reroll button said "Buy Reroll" (or a purchase prompt showed up): no free ones left.
    no_free_rerolls: bool,
    /// Quests (text without progress numbers) whose work is finished today.
    done: Vec<String>,
    /// Quest -> fish caught / obby runs done so far for it.
    progress: BTreeMap<String, u32>,
    /// Quest -> unix time of the last failed attempt.
    failed_at: BTreeMap<String, i64>,
}

fn today() -> String {
    chrono::Utc::now().date_naive().to_string()
}

fn state_path() -> std::path::PathBuf {
    data_dir().join("dailies.json")
}

fn load() -> DayState {
    let st: DayState =
        std::fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if st.day == today() { st } else { DayState { day: today(), ..DayState::default() } }
}

fn save(st: &DayState) {
    if let Ok(json) = serde_json::to_string_pretty(st)
        && let Err(e) = atomic_write(&state_path(), json.as_bytes())
    {
        tracing::warn!("saving daily quest progress failed: {e}");
    }
}

fn require(ctx: &Ctx, keys: &[&str]) -> Step {
    for k in keys {
        if !ctx.has_key(k) {
            return fail(format!("'{k}' is not calibrated (Calibration tab)"));
        }
    }
    Ok(())
}

fn obby_path_ready(ctx: &Ctx) -> bool {
    paths::exists(ctx.cfg.paths.slots.get("obby").map(String::as_str).unwrap_or("obby"))
}

fn describe(work: &DailyWork) -> String {
    match work {
        DailyWork::Passive => "finishes through normal play".into(),
        DailyWork::UseItem { item, amount } => format!("use {amount}x {item}"),
        DailyWork::Craft { potion } => format!("craft {potion} at Stella's cauldron"),
        DailyWork::Fish { count } => format!("catch {count} fish"),
        DailyWork::Obby { count } => format!("run the obby {count}x"),
        DailyWork::Impossible => "the macro can't do this one".into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Robux safety

/// Roblox's purchase prompt "Buy" button (#335FFF).
const BUY_BLUE: [u8; 3] = [51, 95, 255];

/// The purchase prompt's Buy button in `f` (screen rect), if one is showing: a solid block of
/// Roblox blue (416x40 at 1080p). Scattered blue pixels elsewhere don't count.
pub fn find_buy_button(f: &Frame) -> Option<Rect> {
    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0i64, i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for ly in 0..f.height() {
        for lx in 0..f.width() {
            if f.local(lx, ly).is_some_and(|p| rgb_close(p, BUY_BLUE, 14)) {
                n += 1;
                x0 = x0.min(lx);
                y0 = y0.min(ly);
                x1 = x1.max(lx);
                y1 = y1.max(ly);
            }
        }
    }
    if n < 2000 {
        return None;
    }
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    let solid = n * 2 >= (w as i64) * (h as i64);
    (solid && w >= 150).then(|| Rect::new(f.rect.x + x0, f.rect.y + y0, w, h))
}

/// Is a Roblox purchase prompt open? Returns its Buy button.
fn purchase_prompt(ctx: &mut Ctx) -> Option<Rect> {
    let c = ctx.client().ok()?;
    let area = Rect::new(c.x + c.w / 5, c.y + c.h / 5, c.w * 3 / 5, c.h * 3 / 5);
    ctx.grab(area).and_then(|f| find_buy_button(&f))
}

/// Close an open purchase prompt with its X (never the Buy button). If it won't close, stop
/// the macro so nothing can click Buy by accident.
fn close_purchase_prompt(ctx: &mut Ctx, mut buy: Rect) -> Step {
    for attempt in 0..3 {
        if attempt < 2 {
            // The X sits at the prompt's top-right, well above the right end of Buy
            // (1080p: Buy (752,578)-(1168,618), X (1156,437)).
            ctx.click_xy(buy.x + buy.w - 12, buy.y - 141)?;
        } else {
            ctx.tap("esc", 60)?;
        }
        ctx.sleep_ms(800)?;
        match purchase_prompt(ctx) {
            None => {
                ctx.log("Closed a Robux purchase prompt without buying");
                return Ok(());
            }
            Some(b) => buy = b,
        }
    }
    crate::engine::stop_macro(&ctx.shared);
    ctx.shared.send_status(
        "Robux prompt stuck open",
        "A Roblox purchase prompt could not be closed, so the macro stopped to make sure nothing clicks Buy. \
         Close it by hand.",
        STATUS_RED,
        None,
    );
    fail("a Robux purchase prompt could not be closed; macro stopped")
}

/// Before clicking anything in the quest window: no purchase prompt may be open.
fn guard(ctx: &mut Ctx) -> Step {
    if let Some(buy) = purchase_prompt(ctx) {
        ctx.warn("A Robux purchase prompt is open; closing it before clicking anything");
        close_purchase_prompt(ctx, buy)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum RerollLabel {
    Free,
    /// "Buy Reroll / 10R$": no free rerolls left.
    Paid,
    Unreadable,
}

/// Read the reroll button text. Anything that looks like a price or "Buy" counts as paid.
/// In game: "Reroll Quest (1/1)" while rerolls are left, "Buy Reroll 10R$" when none are.
fn reroll_label(text: &str) -> RerollLabel {
    let c: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '$').collect();
    let paid = ["buy", "bvy", "8uy", "$", "robux", "10r", "1or", "r$"].iter().any(|w| c.contains(w));
    // "(0/3)": the count of rerolls left is zero.
    let none_left = daily_quests::progress(text).is_some_and(|(left, _)| left == 0);
    if paid || none_left {
        RerollLabel::Paid
    } else if c.contains("reroll") || c.contains("rerol") {
        RerollLabel::Free
    } else {
        RerollLabel::Unreadable
    }
}

/// Reroll the selected quest if (and only if) a free reroll is left. Returns whether it rerolled.
fn try_reroll(ctx: &mut Ctx, st: &mut DayState, slot: usize) -> Step<bool> {
    if st.no_free_rerolls || st.rerolls_used >= ctx.cfg.dailies.free_rerolls {
        return Ok(false);
    }
    if !ctx.has_key(REROLL_BUTTON) || !ctx.has_key(REROLL_TEXT) {
        ctx.log("Daily quests: calibrate the Reroll button and its text region (Quests group) to reroll");
        return Ok(false);
    }
    guard(ctx)?;
    ctx.click_key(QUEST_KEYS[slot])?;
    ctx.sleep_ms(500)?;
    let label = ctx.ocr_key(REROLL_TEXT, OcrOptions { scale: 3, color_mask: None }).unwrap_or_default();
    match reroll_label(&label) {
        RerollLabel::Free => {}
        RerollLabel::Paid => {
            st.no_free_rerolls = true;
            save(st);
            ctx.log("Daily quests: no rerolls left today (the button says Buy Reroll or 0 left); not rerolling");
            return Ok(false);
        }
        RerollLabel::Unreadable => {
            let shown = label.split_whitespace().collect::<Vec<_>>().join(" ");
            ctx.log(format!("Daily quests: couldn't read the reroll button ('{shown}'); not rerolling"));
            return Ok(false);
        }
    }
    ctx.click_key(REROLL_BUTTON)?;
    // If a purchase prompt opens anyway, close it before any other click.
    for _ in 0..8 {
        ctx.sleep_ms(300)?;
        if let Some(buy) = purchase_prompt(ctx) {
            ctx.warn("Rerolling opened a Robux purchase prompt; closing it (no free rerolls left)");
            close_purchase_prompt(ctx, buy)?;
            st.no_free_rerolls = true;
            save(st);
            return Ok(false);
        }
    }
    st.rerolls_used += 1;
    save(st);
    Ok(true)
}

// ---------------------------------------------------------------------------------------------
// Claim + read + reroll

fn read_quest(ctx: &mut Ctx, slot: usize) -> Option<String> {
    if !ctx.has_key(OCR_KEYS[slot]) {
        return None;
    }
    let t = ctx.ocr_key(OCR_KEYS[slot], OcrOptions::default()).unwrap_or_default();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

/// Should this quest be rerolled (setting is Reroll and it isn't finished)?
fn wants_reroll(ctx: &Ctx, text: &str) -> bool {
    !daily_quests::is_complete(text)
        && ctx.cfg.dailies.action_for(daily_quests::classify(text).id) == DailyAction::Reroll
}

pub fn claim_dailies(ctx: &mut Ctx) -> Step {
    require(ctx, &["quest_menu", "quest1_button", "quest2_button", "quest3_button", "claim_quest_button"])?;
    ctx.require_in_game()?;
    ctx.focus()?;
    guard(ctx)?;
    ctx.status("Claiming daily quests");
    ctx.click_key("quest_menu")?;
    ctx.sleep_ms(700)?;
    if ctx.cfg.dailies.screenshot {
        ctx.webhook_status("Daily quests", "Quest menu before claiming.", STATUS_GREY, true);
    }
    let read = ctx.cfg.dailies.do_quests && ctx.shared.ocr.status().is_ok();
    let mut st = load();
    let mut texts: Vec<Option<String>> = Vec::new();
    for (slot, button) in QUEST_KEYS.iter().enumerate() {
        guard(ctx)?;
        ctx.click_key(button)?;
        ctx.sleep_ms(500)?;
        ctx.click_key("claim_quest_button")?;
        ctx.sleep_ms(700)?;
        let mut text = if read { read_quest(ctx, slot) } else { None };
        // Reroll unwanted quests while free rerolls last (a reroll can land on another unwanted one).
        for _ in 0..3 {
            let Some(old) = text.clone().filter(|t| wants_reroll(ctx, t)) else { break };
            if !try_reroll(ctx, &mut st, slot)? {
                break;
            }
            ctx.sleep_ms(800)?;
            text = read_quest(ctx, slot);
            let new = text.clone().unwrap_or_default();
            ctx.log(format!("Daily quest {}: rerolled '{old}' -> '{new}' (free reroll {} used today)", slot + 1, st.rerolls_used));
        }
        texts.push(text);
    }
    guard(ctx)?;
    ctx.click_key("quest_menu")?;
    ctx.sleep_ms(400)?;
    ctx.stat(Stat::DailiesRun);
    ctx.log("Daily quest claim pass done");
    if ctx.cfg.dailies.do_quests {
        plan(ctx, &texts, &mut st);
    }
    Ok(())
}

/// Decide what to do with each quest that was read, and queue the work.
fn plan(ctx: &mut Ctx, texts: &[Option<String>], st: &mut DayState) {
    if texts.iter().all(Option::is_none) {
        if !OCR_KEYS.iter().any(|k| ctx.has_key(k)) {
            ctx.log("Daily quests: calibrate the 'Daily quest N text (OCR)' regions so the macro can do the quests");
        }
        return;
    }
    let now = unix_now();
    let mut views = Vec::new();
    for (slot, text) in texts.iter().enumerate() {
        let Some(text) = text else {
            views.push(DailyQuestView { text: format!("(quest {} not read)", slot + 1), plan: String::new() });
            continue;
        };
        let key = daily_quests::quest_key(text);
        let t = daily_quests::classify(text);
        let work = daily_quests::work_for(text);
        if daily_quests::is_complete(text) && !st.done.contains(&key) {
            st.done.push(key.clone());
        }
        let plan = match ctx.cfg.dailies.action_for(t.id) {
            DailyAction::Skip => "skipped".to_string(),
            _ if st.done.contains(&key) => "done".to_string(),
            DailyAction::Reroll => "reroll wanted, but no free reroll left: left undone".to_string(),
            DailyAction::Do => match &work {
                DailyWork::Impossible => "the macro can't do this one: left undone".to_string(),
                DailyWork::Obby { .. } if !obby_path_ready(ctx) => {
                    "record the 'obby' path (Paths tab) to do this one: left undone".to_string()
                }
                DailyWork::Passive => describe(&work),
                _ if st.failed_at.get(&key).is_some_and(|t| now - t < RETRY_AFTER_S) => {
                    format!("{} (failed earlier; retrying later)", describe(&work))
                }
                _ => {
                    ctx.shared.queue_task(TaskKind::DailyQuest { quest: key.clone() }, false);
                    format!("doing: {}", describe(&work))
                }
            },
        };
        ctx.log(format!("Daily quest {}: '{text}' ({}) -> {plan}", slot + 1, t.label));
        views.push(DailyQuestView { text: text.clone(), plan });
    }
    save(st);
    ctx.shared.state.write().daily_quests = views;
}

// ---------------------------------------------------------------------------------------------
// Helpers that do the work

/// Work on one daily quest (queued by [`claim_dailies`]); `quest` is its text without progress.
pub fn work(ctx: &mut Ctx, quest: &str) -> Step {
    let mut st = load();
    if st.done.iter().any(|d| d == quest) {
        return Ok(());
    }
    let work = daily_quests::work_for(quest);
    ctx.status(format!("Daily quest: {quest}"));
    let result = match &work {
        DailyWork::Passive | DailyWork::Impossible => return Ok(()),
        DailyWork::UseItem { item, amount } => {
            ctx.require_in_game()?;
            match ui::use_item(ctx, item, *amount) {
                Ok(true) => Ok(()),
                Ok(false) => fail(format!("{item} was not found in the inventory")),
                Err(e) => Err(e),
            }
        }
        DailyWork::Craft { potion } => {
            crafting::craft(ctx, vec![CraftJob { enabled: true, potion: potion.clone(), cycles: 1 }])
        }
        DailyWork::Fish { count } => fish(ctx, quest, *count, &mut st),
        DailyWork::Obby { count } => obby(ctx, quest, *count, &mut st),
    };
    match &result {
        Ok(()) => {
            st.done.push(quest.to_string());
            st.failed_at.remove(quest);
            ctx.log(format!("Daily quest '{quest}': {} done", describe(&work)));
        }
        Err(Abort::Failed(m)) => {
            st.failed_at.insert(quest.to_string(), unix_now());
            ctx.warn(format!("Daily quest '{quest}': {m}; trying again in 2 hours"));
        }
        Err(_) => {}
    }
    save(&st);
    result
}

/// Catch `count` fish for a quest, counting catches across runs (a preempted run resumes).
fn fish(ctx: &mut Ctx, quest: &str, count: u32, st: &mut DayState) -> Step {
    if ctx.cfg.general.idle_activity == crate::config::IdleActivity::Fishing {
        ctx.log("Daily quest: fishing is already the idle activity, so the fish quest finishes on its own");
        return Ok(());
    }
    if !ctx.has_key("fishing_click_position") || !ctx.has_key("fishing_bar_region") {
        return fail("fishing needs its calibration (Fishing group)");
    }
    if !paths::exists(ctx.cfg.paths.slots.get("fishing_spot").map(String::as_str).unwrap_or("fishing_spot")) {
        return fail("record the 'fishing_spot' path first so the macro can walk to the water");
    }
    let mut fs = fishing::FishingState::default();
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "fishing_spot")?;
    ctx.sleep_ms(500)?;
    fs.ready = true;
    ctx.moved = true;
    let mut casts = 0;
    while st.progress.get(quest).copied().unwrap_or(0) < count {
        if casts >= count * 4 + 4 {
            return fail("too many casts without catching enough fish");
        }
        casts += 1;
        if fishing::cycle(ctx, &mut fs)? {
            *st.progress.entry(quest.to_string()).or_default() += 1;
            save(st);
        }
    }
    Ok(())
}

/// Run the recorded 'obby' path (spawn -> through the obby to the finish) `count` times.
fn obby(ctx: &mut Ctx, quest: &str, count: u32, st: &mut DayState) -> Step {
    if !obby_path_ready(ctx) {
        return fail("record the 'obby' path first (Paths tab)");
    }
    ctx.require_in_game()?;
    ctx.moved = true;
    while st.progress.get(quest).copied().unwrap_or(0) < count {
        let run = st.progress.get(quest).copied().unwrap_or(0) + 1;
        ctx.status(format!("Daily quest: obby run {run}/{count}"));
        // The prelude resets the character, so every run starts from spawn.
        ui::prelude(ctx)?;
        paths::play_named(ctx, "obby")?;
        ctx.sleep_ms(1500)?;
        *st.progress.entry(quest.to_string()).or_default() += 1;
        save(st);
    }
    Ok(())
}

pub fn claim_season_pass(ctx: &mut Ctx) -> Step {
    require(
        ctx,
        &["menu_button", "season_pass_open_button", "season_pass_claim_all_button", "season_pass_close_button"],
    )?;
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Claiming season pass rewards");
    ctx.click_key("menu_button")?;
    ctx.sleep_ms(700)?;
    ctx.click_key("season_pass_open_button")?;
    ctx.sleep_ms(1200)?;
    ctx.click_key("season_pass_claim_all_button")?;
    ctx.sleep_ms(1500)?;
    if ctx.cfg.season_pass.screenshot {
        ctx.webhook_status("Season Pass", "Claimed all available rewards.", STATUS_GREY, true);
    }
    ctx.click_key("season_pass_close_button")?;
    ctx.sleep_ms(500)?;
    ctx.stat(Stat::SeasonPassRun);
    ctx.log("Season pass claim pass done");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reroll_button_text() {
        assert_eq!(reroll_label("Buy Reroll\n10R$"), RerollLabel::Paid);
        assert_eq!(reroll_label("Buy Reroll"), RerollLabel::Paid);
        assert_eq!(reroll_label("8uy Rerol1 1ORS"), RerollLabel::Paid);
        assert_eq!(reroll_label("Reroll 10R$"), RerollLabel::Paid);
        assert_eq!(reroll_label("Reroll"), RerollLabel::Free);
        // The real button with a reroll available, and OCR variants of it.
        assert_eq!(reroll_label("Reroll Quest\n(1/1)"), RerollLabel::Free);
        assert_eq!(reroll_label("Reroll Quest [1/1]"), RerollLabel::Free);
        assert_eq!(reroll_label("Reroll Quest (3/3)"), RerollLabel::Free);
        assert_eq!(reroll_label("Reroll Quest"), RerollLabel::Free);
        // A zero count means none are left.
        assert_eq!(reroll_label("Reroll Quest (0/3)"), RerollLabel::Paid);
        assert_eq!(reroll_label(""), RerollLabel::Unreadable);
        assert_eq!(reroll_label("Rewards"), RerollLabel::Unreadable);
    }

    fn frame(w: i32, h: i32, paint: impl Fn(i32, i32) -> [u8; 3]) -> Frame {
        let mut bgra = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = paint(x, y);
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        Frame { rect: Rect::new(100, 50, w, h), bgra }
    }

    #[test]
    fn finds_the_buy_button_only_when_shown() {
        let f = frame(600, 200, |x, y| {
            if (100..516).contains(&x) && (80..120).contains(&y) { BUY_BLUE } else { [25, 26, 31] }
        });
        assert_eq!(find_buy_button(&f), Some(Rect::new(200, 130, 416, 40)));
        // Scattered blue (a potion icon, the sky) is not a prompt.
        let g = frame(600, 200, |x, y| if (x + y) % 7 == 0 { BUY_BLUE } else { [25, 26, 31] });
        assert_eq!(find_buy_button(&g), None);
    }

    /// `DAILY_SHOTS="with_prompt.png;without.png" cargo test -- --ignored`
    #[test]
    #[ignore]
    fn real_screenshots() {
        let Ok(paths) = std::env::var("DAILY_SHOTS") else { return };
        let mut it = paths.split(';');
        let load = |p: &str| {
            let img = image::open(p).unwrap().to_rgb8();
            let r = Rect::new(384, 216, 1152, 648);
            frame(r.w, r.h, |x, y| img.get_pixel((r.x + x) as u32, (r.y + y) as u32).0)
        };
        let with = find_buy_button(&load(it.next().unwrap()));
        println!("with prompt: {with:?}");
        let b = with.unwrap();
        // Frame origin in the test is (100, 50); screen = local + origin.
        assert_eq!((b.x - 100 + 384, b.y - 50 + 216, b.w, b.h), (752, 578, 416, 40));
        // Where close_purchase_prompt clicks: the prompt's X at (1156, 437).
        assert_eq!((b.x - 100 + 384 + b.w - 12, b.y - 50 + 216 - 141), (1156, 437));
        assert_eq!(find_buy_button(&load(it.next().unwrap())), None);
    }
}
