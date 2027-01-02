//! Quest Board: walk there, read each quest by OCR, claim finished ones, accept wanted ones and
//! dismiss blacklisted ones (EndSol `mixin_quest_board.py`). Accepted quests are tracked so the
//! fishing / resonance handlers can complete them. Quests that can't be done yet (missing setup,
//! tier filter, unreadable name) are left on the board for a later visit, never dismissed.
//! At most [`MAX_ACTIVE`] quests are held at once; accepted ones still unfinished after
//! [`QUEST_EXPIRE_S`] (24h) are dismissed on the next visit. A slot only counts as an accepted
//! quest when it shows a Claim button, and after a visit that read every slot, tracked quests the
//! board no longer shows as accepted (claimed or dismissed by hand) stop being tracked.

use std::sync::Arc;

use crate::config::calibration::{Calibration, Rect};
use crate::config::{Config, MerchantConfig};
use crate::data::biomes::same_biome;
use crate::data::game_text::fix_k;
use crate::data::quests::{self, QuestAction, QuestHandler};
use crate::discord::messages::STATUS_YELLOW;
use crate::engine::ActiveQuest;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, fmt_duration, load_saved, unix_now};

use super::ctx::{Ctx, Step, fail};
use super::{paths, ui};

/// Sol's RNG only lets you hold this many Quest Board quests at once.
pub const MAX_ACTIVE: usize = 3;
/// Accepted quests that are still not completed after this long get dismissed (24 hours).
pub const QUEST_EXPIRE_S: i64 = 24 * 60 * 60;

fn active_path() -> std::path::PathBuf {
    data_dir().join("quests.json")
}

/// Accepted quests saved by an earlier run (so the 3-quest cap and the 24h timer survive restarts).
pub fn load_active() -> Vec<ActiveQuest> {
    let mut list: Vec<ActiveQuest> = load_saved(&active_path()).or_default();
    let now = unix_now();
    for q in &mut list {
        if q.accepted_at <= 0 {
            q.accepted_at = now;
        }
        // Older versions saved the raw OCR text ("Hell Breol<through").
        q.name = resolve_name(&q.name);
        let qt = quests::classify(&q.name);
        if qt.id != quests::UNKNOWN.id {
            q.type_id = qt.id.to_string();
        }
        if q.biome.is_none() {
            q.biome = quests::quest_biome(&q.name);
        }
    }
    list
}

/// The quest name from an OCR read: whitespace collapsed and snapped to the real quest name
/// when the read is clearly one ("Hell Breol<through" -> "Hell Breakthrough").
fn resolve_name(raw: &str) -> String {
    let raw = fix_k(raw).split_whitespace().collect::<Vec<_>>().join(" ");
    quests::canonical_name(&raw).map(str::to_string).unwrap_or(raw)
}

fn is_known(name: &str) -> bool {
    quests::classify(name).id != quests::UNKNOWN.id
}

/// What a board slot shows.
struct Slot {
    name: String,
    /// The OCR text the name was made from.
    raw: String,
    claim: ClaimState,
    /// An unknown name that read the same twice. Otherwise something may lie over the title.
    sure: bool,
}

/// Read the current slot. A name that isn't known is read again a moment later: the "Potion Auto Added" message
/// can be in front of it.
fn read_slot(ctx: &mut Ctx) -> Step<Slot> {
    let (mut name, mut raw) = read_name(ctx)?;
    let mut sure = is_known(&name);
    if !sure {
        ctx.sleep_ms(1200)?;
        let before = name;
        (name, raw) = read_name(ctx)?;
        sure = !name.is_empty() && (is_known(&name) || name == before);
    }
    Ok(Slot { claim: claim_state(ctx), name, raw, sure })
}

/// Could a tracked quest be in this slot without being recognized? Not if there's no Claim button: then the quest
/// in it isn't accepted.
fn may_hide_a_quest(slot: &Slot, unmatched: &[ActiveQuest]) -> bool {
    slot.name.is_empty()
        || (slot.claim != ClaimState::Absent
            && !is_known(&slot.name)
            && !unmatched.iter().any(|q| same_quest(q, &slot.name)))
}

/// OCR the quest name in the current board slot. Returns (resolved name, raw OCR text).
/// When the plain read is unrecognizable, retries with only the white title text kept.
fn read_name(ctx: &mut Ctx) -> Step<(String, String)> {
    let raw = ctx.ocr_key("quest_board_ocr_region", OcrOptions::default())?;
    let name = resolve_name(&raw);
    if quests::canonical_name(&name).is_some() || is_known(&name) {
        return Ok((name, raw));
    }
    let masked = OcrOptions { scale: 3, color_mask: Some(([255, 255, 255], 60)) };
    let raw2 = ctx.ocr_key("quest_board_ocr_region", masked).unwrap_or_default();
    let name2 = resolve_name(&raw2);
    if quests::canonical_name(&name2).is_some() || is_known(&name2) {
        return Ok((name2, raw2));
    }
    Ok((name, raw))
}

/// Greyed-out Claim text is drawn at 60% brightness (gold 255,222,48 -> 153,133,29), so a lit
/// button has pixels clearly brighter than any greyed one.
const CLAIM_LIT_MIN: u8 = 200;
/// How many bright pixels the claim region needs before the button counts as lit.
const CLAIM_LIT_PIXELS: usize = 12;

/// Pixels in a BGRA buffer whose brightest channel reaches [`CLAIM_LIT_MIN`].
fn lit_pixels(bgra: &[u8]) -> usize {
    bgra.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) >= CLAIM_LIT_MIN).count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClaimState {
    /// No Claim button: the quest isn't accepted.
    Absent,
    /// Claim button shown but greyed out: accepted, not finished yet.
    Greyed,
    /// Claim button lit: finished, ready to claim.
    Ready,
}

fn claim_region(ctx: &mut Ctx) -> Option<Rect> {
    if ctx.has_key("quest_board_claim_region") {
        ctx.region("quest_board_claim_region").ok()
    } else {
        ctx.region("quest_board_ocr_region").ok().map(|r| Rect::new(r.x, r.y + r.h - 20, r.w, 40))
    }
}

/// Is there a Claim button in the current slot, and is it lit or greyed out?
fn claim_state(ctx: &mut Ctx) -> ClaimState {
    let Some(r) = claim_region(ctx) else {
        return ClaimState::Absent;
    };
    let t = ctx.ocr_rect(r, OcrOptions::default()).unwrap_or_default().to_lowercase();
    if !(fuzzy::contains_fuzzy(&t, "claim", 0.8) || t.contains("complete")) {
        return ClaimState::Absent;
    }
    match ctx.grab(r) {
        Some(f) if lit_pixels(&f.bgra) < CLAIM_LIT_PIXELS => ClaimState::Greyed,
        _ => ClaimState::Ready,
    }
}

/// Click Claim, then confirm it worked: the quest left the slot or its Claim button went away.
/// A click on a button that only looked lit does nothing in game, so this catches it.
fn try_claim(ctx: &mut Ctx, name: &str) -> Step<bool> {
    ctx.click_key("quest_board_claim_button")?;
    ctx.sleep_ms(1000)?;
    let after = read_slot(ctx)?;
    Ok(claim_worked(name, &after.name, after.claim))
}

/// After a click on Claim for the quest `before`, the slot shows `after`. The board moves on to another quest, which
/// can have a Claim button too. A name that can't be read says nothing.
fn claim_worked(before: &str, after: &str, claim: ClaimState) -> bool {
    let readable = is_known(after) || (!is_known(before) && !after.is_empty());
    claim == ClaimState::Absent || (readable && !same_name(before, after))
}

fn save_active(list: &[ActiveQuest]) {
    if let Ok(json) = serde_json::to_string_pretty(list)
        && let Err(e) = atomic_write(&active_path(), json.as_bytes())
    {
        tracing::warn!("saving accepted quests failed: {e}");
    }
}

/// Are these two names the same quest? Names in the game's list are exact by now ([`resolve_name`]), and many of them
/// differ in only a letter or two (Null and Hell Breakthrough, Delivery I and II). Only names that aren't in it may
/// have a misread letter, but never a different number at the end.
fn same_name(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    match (quests::canonical_name(a), quests::canonical_name(b)) {
        (Some(a), Some(b)) => a == b,
        _ => end_number(a) == end_number(b) && fuzzy::contains_fuzzy(a, b, 0.85),
    }
}

/// The number a quest name ends with ("#2", "IV"). OCR takes I, l and 1 for each other.
fn end_number(name: &str) -> Option<String> {
    let last = name.split_whitespace().last()?.trim_start_matches('#').to_lowercase().replace(['l', '1', '|'], "i");
    (!last.is_empty() && last.chars().all(|c| matches!(c, 'i' | 'v' | 'x') || c.is_ascii_digit())).then_some(last)
}

/// Is the OCR'd board name `name` the tracked quest `q`?
fn same_quest(q: &ActiveQuest, name: &str) -> bool {
    same_name(&q.name, name)
}

/// Stop tracking a quest (claimed or dismissed). Removes one entry: the board can show the same
/// quest name more than once.
fn forget(ctx: &Ctx, name: &str) {
    let mut st = ctx.shared.state.write();
    if let Some(i) = st.active_quests.iter().position(|q| same_quest(q, name)) {
        st.active_quests.remove(i);
    }
    save_active(&st.active_quests);
}

/// Take the tracked quest that a board slot showing `name` with a Claim button is.
fn take_match(unmatched: &mut Vec<ActiveQuest>, name: &str) -> Option<ActiveQuest> {
    let i = unmatched.iter().position(|q| same_quest(q, name))?;
    Some(unmatched.remove(i))
}

/// Is an accepted slot showing `name` a quest already counted on this visit? The right arrow
/// wraps around when the board has fewer than 5 quests, so the same accepted quest shows up in
/// several slots. Counting each view again tracked one quest many times (v0.4.2). Also, the game
/// never lets more than [`MAX_ACTIVE`] be accepted, so an untracked one past that is a repeat.
fn wrapped_around(seen_accepted: &[String], unmatched: &[ActiveQuest], held: usize, name: &str) -> bool {
    let seen = seen_accepted.iter().any(|n| same_name(n, name));
    seen || (held >= MAX_ACTIVE && !unmatched.iter().any(|q| same_quest(q, name)))
}

/// Tracked quests to stop tracking after a visit, from those no board slot showed as accepted.
/// When every slot was read, they're no longer accepted (claimed or dismissed by hand). When a
/// slot couldn't be read the quest may be in it, so only the expired ones go.
fn gone_quests(unmatched: Vec<ActiveQuest>, all_read: bool, now: i64) -> Vec<ActiveQuest> {
    unmatched.into_iter().filter(|q| all_read || now - q.accepted_at >= QUEST_EXPIRE_S).collect()
}

fn path_ready(ctx: &Ctx, slot: &str) -> bool {
    paths::exists(ctx.cfg.paths.slots.get(slot).map(String::as_str).unwrap_or(slot))
}

/// Can the macro actually complete quests handled by `h` with the current setup?
fn handler_ready(ctx: &Ctx, h: QuestHandler, name: &str) -> bool {
    match h {
        QuestHandler::Passive => true,
        QuestHandler::Fishing => ctx.has_key("fishing_click_position") && ctx.has_key("fishing_bar_region"),
        QuestHandler::Resonance => {
            path_ready(ctx, "grail") && !ctx.shared.state.read().grail_walks.given_up(&grail_recording(&ctx.cfg))
        }
        QuestHandler::Delivery => delivery_blocker(ctx, name).is_none(),
        QuestHandler::Jester => jester_blocker(&ctx.cfg.merchants, &ctx.cfg.calibration).is_none(),
        QuestHandler::Never => false,
    }
}

/// Why no Jester visit will finish "Finding a person", if none will.
pub fn jester_blocker(merchants: &MerchantConfig, calibration: &Calibration) -> Option<&'static str> {
    let ab = &merchants.auto_buy;
    if !ab.enabled {
        Some("merchant visits are off (Merchants page)")
    } else if !ab.wants_visit("Jester") {
        Some("nothing is ticked to buy from Jester or to exchange with him (Merchants page)")
    } else if !super::merchant::REQUIRED.iter().all(|k| calibration.is_set(k)) {
        Some("merchant visits aren't calibrated (Calibration page)")
    } else {
        None
    }
}

fn dialogue_ready(ctx: &Ctx) -> bool {
    ctx.has_key("npc_dialogue_box") && ctx.has_key("npc_dialogue_options_region")
}

/// NPC path slot for a Delivery tier (I/IV: Lime, II: Stella, V: Jake; III is Mari — a merchant).
fn delivery_npc(name: &str) -> Option<&'static str> {
    match quests::tier(name).as_deref() {
        Some("I") | Some("1") | Some("IV") | Some("4") => Some("lime"),
        Some("II") | Some("2") => Some("stella"),
        Some("V") | Some("5") => Some("jake"),
        _ => None,
    }
}

/// What to do with the quest in the current board slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Accept,
    /// Only for quest types the user set to Dismiss, Player Hunt, and "Finding a person" when the macro doesn't
    /// visit Jester: it would hold its place on the board for good.
    Dismiss,
    /// Leave it on the board untouched; a later visit picks it up once it can be done.
    Leave,
}

fn decide(ctx: &Ctx, name: &str) -> (Decision, &'static quests::QuestType, String) {
    let qt = quests::classify(name);
    // An unrecognized name is usually an OCR misread; nobody asked for it to be dismissed.
    if qt.id == quests::UNKNOWN.id {
        return (Decision::Leave, qt, format!("{} -> leaving it on the board", qt.label));
    }
    if ctx.cfg.quest_board.action_for(qt.id) == QuestAction::Dismiss {
        return (Decision::Dismiss, qt, format!("{} -> Dismiss", qt.label));
    }
    if let Some(allowed) = ctx.cfg.quest_board.allowed_tiers.get(qt.id)
        && !allowed.is_empty()
    {
        let t = quests::tier(name).unwrap_or_default();
        if !allowed.iter().any(|a| a.eq_ignore_ascii_case(&t)) {
            return (Decision::Leave, qt, format!("{} tier '{t}' not allowed -> leaving it on the board", qt.label));
        }
    }
    if qt.handler == QuestHandler::Jester
        && let Some(why) = jester_blocker(&ctx.cfg.merchants, &ctx.cfg.calibration)
    {
        return (Decision::Dismiss, qt, format!("{}: {why} -> Dismiss", qt.label));
    }
    if !handler_ready(ctx, qt.handler, name) {
        let why = format!("{}: needs paths/calibration that are not set up -> leaving it for later", qt.label);
        return (Decision::Leave, qt, why);
    }
    (Decision::Accept, qt, format!("{} -> Accept", qt.label))
}

/// Does the quest-name OCR region show a quest (i.e. is the board UI still on screen)?
/// When OCR is unavailable this can't tell and says no.
fn board_visible(ctx: &mut Ctx) -> bool {
    if ctx.shared.ocr.status().is_err() || !ctx.has_key("quest_board_ocr_region") {
        return false;
    }
    read_name(ctx).is_ok_and(|(name, _)| quests::classify(&name).id != quests::UNKNOWN.id)
}

/// Click the Quest Board's close button until the board is gone (up to 3 tries).
pub fn close_board(ctx: &mut Ctx) -> Step {
    if !ctx.has_key("quest_board_close_button") {
        return fail("calibrate the Quest Board 'Close button' (Calibration page) so the macro can close the board");
    }
    for attempt in 1..=3 {
        ctx.status("Closing the Quest Board");
        ctx.click_key("quest_board_close_button")?;
        ctx.sleep_ms(700)?;
        if !board_visible(ctx) {
            ctx.shared.state.write().quest_board_open = false;
            return Ok(());
        }
        ctx.warn(format!("Quest Board still open after clicking close ({attempt}/3)"));
    }
    fail("the Quest Board is still open after clicking close 3 times; check its 'Close button' calibration")
}

/// Calibration entries a visit can't run without.
pub const REQUIRED: &[&str] = &[
    "quest_board_ocr_region",
    "quest_board_accept_button",
    "quest_board_dismiss_button",
    "quest_board_right_arrow",
    "quest_board_close_button",
];

pub fn run(ctx: &mut Ctx) -> Step {
    ctx.require_places(REQUIRED)?;
    if !path_ready(ctx, "quest_board") {
        return fail("record the 'quest_board' path first (Paths page)");
    }
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "quest_board")?;
    ctx.tap("e", 80)?;
    ctx.shared.state.write().quest_board_open = true;
    let mut summary = Vec::new();
    let visit = ctx.sleep_ms(1500).and_then(|_| work_board(ctx, &mut summary));
    // Always close the board, even when the visit failed or was preempted (a Stop can't click;
    // then the next reset closes it, see `ui::reset_character`).
    let closed = ctx.critical(close_board);
    if !summary.is_empty() && ctx.cfg.webhook.status_messages {
        ctx.webhook_status("Quest board", &summary.join("\n"), crate::discord::messages::STATUS_GREY, false);
    }
    visit?;
    closed?;
    queue_deliveries(ctx);
    Ok(())
}

/// Go through the 5 board slots: claim, expire, dismiss, accept or leave each quest, then stop
/// tracking the quests the board no longer shows as accepted.
fn work_board(ctx: &mut Ctx, summary: &mut Vec<String>) -> Step {
    let mut left = Vec::new();
    // Tracked quests not matched to an accepted slot yet, and the ones confirmed on this visit.
    let mut unmatched: Vec<ActiveQuest> = ctx.shared.state.read().active_quests.clone();
    let mut held = 0usize;
    // Names of the accepted quests counted on this visit (to spot the board wrapping around).
    let mut seen_accepted: Vec<String> = Vec::new();
    // No tracked quest can be in a slot without being recognized (see `may_hide_a_quest`).
    let mut all_read = true;
    for slot in 1..=5 {
        ctx.status(format!("Quest board: slot {slot}/5"));
        let read = read_slot(ctx)?;
        if may_hide_a_quest(&read, &unmatched) {
            all_read = false;
        }
        let Slot { name, raw, mut claim, sure } = read;
        if name.is_empty() {
            ctx.log(format!("Quest board slot {slot}: OCR read nothing (check the OCR region)"));
        } else if !sure {
            ctx.log(format!("Quest board slot {slot}: something lies over the name ('{name}') -> skipping it"));
        } else {
            let raw = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            if raw != name {
                ctx.log(format!("Quest board slot {slot}: OCR read '{raw}' -> '{name}'"));
            }
            // A tracked quest's name without a Claim button: read the button once more before
            // treating the slot as a new quest (greyed Claim text is faint).
            if claim == ClaimState::Absent && unmatched.iter().any(|q| same_quest(q, &name)) {
                ctx.sleep_ms(300)?;
                claim = claim_state(ctx);
            }
            let mut claimed = false;
            if claim == ClaimState::Ready && ctx.has_key("quest_board_claim_button") {
                if try_claim(ctx, &name)? {
                    claimed = true;
                    ctx.log(format!("Quest board slot {slot}: claimed '{name}'"));
                    take_match(&mut unmatched, &name);
                    ctx.stat(Stat::QuestClaimed);
                    forget(ctx, &name);
                    summary.push(format!("claimed '{name}'"));
                } else {
                    ctx.log(format!(
                        "Quest board slot {slot}: '{name}': clicked Claim but the quest is still there (not finished yet)"
                    ));
                }
            }
            let now = unix_now();
            if claimed {
                // done with this slot
            } else if claim != ClaimState::Absent {
                // A Claim button (greyed or not) means this quest is accepted. If the macro isn't
                // tracking it (accepted by hand, or tracking was lost), track it from now on
                // instead of trying to accept it again.
                // With fewer than 5 quests the right arrow wraps around and shows a quest again.
                // An accepted quest already counted on this visit is that same quest, not another.
                if wrapped_around(&seen_accepted, &unmatched, held, &name) {
                    ctx.log(format!("Quest board slot {slot}: '{name}' again (the board wrapped around) -> already counted"));
                    ctx.sleep_ms(800)?;
                    ctx.click_key("quest_board_right_arrow")?;
                    ctx.sleep_ms(700)?;
                    continue;
                }
                seen_accepted.push(name.clone());
                let q = match take_match(&mut unmatched, &name) {
                    Some(q) => q,
                    None => {
                        let qt = quests::classify(&name);
                        let q = ActiveQuest {
                            name: name.clone(),
                            type_id: qt.id.to_string(),
                            biome: quests::quest_biome(&name),
                            accepted_at: now,
                        };
                        ctx.log(format!("Quest board slot {slot}: '{name}' is already accepted -> tracking it"));
                        let mut st = ctx.shared.state.write();
                        st.active_quests.push(q.clone());
                        save_active(&st.active_quests);
                        q
                    }
                };
                let age = now - q.accepted_at;
                if age >= QUEST_EXPIRE_S {
                    ctx.log(format!(
                        "Quest board slot {slot}: '{name}' accepted {} ago and not completed -> Dismiss",
                        fmt_duration(age.max(0) as u64)
                    ));
                    ctx.click_key("quest_board_dismiss_button")?;
                    ctx.stat(Stat::QuestDismissed);
                    forget(ctx, &name);
                    summary.push(format!("dismissed '{name}' (not completed within 24h)"));
                } else {
                    held += 1;
                    ctx.log(format!(
                        "Quest board slot {slot}: '{name}' in progress ({} left before it is dismissed)",
                        fmt_duration((QUEST_EXPIRE_S - age) as u64)
                    ));
                }
            } else {
                // Not accepted: a quest to decide on, even when a tracked quest has the same name
                // (that one shows a Claim button in its own slot).
                let (mut action, qt, mut why) = decide(ctx, &name);
                // Tracked quests not seen yet may still be in later slots, so they count too.
                if action == Decision::Accept && held + unmatched.len() >= MAX_ACTIVE {
                    action = Decision::Leave;
                    why = format!("{}: already {MAX_ACTIVE} quests accepted -> leaving it for later", qt.label);
                }
                ctx.log(format!("Quest board slot {slot}: '{name}': {why}"));
                match action {
                    Decision::Accept => {
                        ctx.click_key("quest_board_accept_button")?;
                        ctx.stat(Stat::QuestAccepted);
                        held += 1;
                        seen_accepted.push(name.clone());
                        let mut st = ctx.shared.state.write();
                        st.active_quests.push(ActiveQuest {
                            name: name.clone(),
                            type_id: qt.id.to_string(),
                            biome: quests::quest_biome(&name),
                            accepted_at: now,
                        });
                        save_active(&st.active_quests);
                        drop(st);
                        summary.push(format!("accepted '{name}'"));
                    }
                    Decision::Dismiss => {
                        ctx.click_key("quest_board_dismiss_button")?;
                        ctx.stat(Stat::QuestDismissed);
                        summary.push(format!("dismissed '{name}'"));
                    }
                    Decision::Leave if left.contains(&name) => {}
                    Decision::Leave => {
                        left.push(name.clone());
                    }
                }
            }
            ctx.sleep_ms(800)?;
        }
        ctx.click_key("quest_board_right_arrow")?;
        ctx.sleep_ms(700)?;
    }
    // Tracked quests the board didn't show as accepted were claimed or dismissed (by hand, or by
    // a visit that was cut short): stop tracking them, so they don't hold one of the 3 slots or
    // get more Delivery trips.
    let gone = gone_quests(unmatched, all_read, unix_now());
    if !gone.is_empty() {
        let mut st = ctx.shared.state.write();
        for q in &gone {
            if let Some(i) = st.active_quests.iter().position(|t| t == q) {
                st.active_quests.remove(i);
            }
        }
        save_active(&st.active_quests);
        drop(st);
        let list = gone.iter().map(|q| format!("'{}'", q.name)).collect::<Vec<_>>().join(", ");
        ctx.log(format!(
            "Quest board: stopped tracking {list}: no longer accepted on the board (claimed or dismissed)"
        ));
        summary.push(format!("no longer accepted: {list}"));
    }
    if !left.is_empty() {
        let list = left.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
        ctx.log(format!("Quest board: left {} on the board for a later visit: {list}", left.len()));
        summary.push(format!("left for later: {list}"));
    }
    Ok(())
}

/// Hand in an accepted "Delivery I-V" quest: walk to its NPC, press E to start the dialogue,
/// then click the calibrated dialogue option(s). The quest board visit claims the reward later.
pub fn delivery(ctx: &mut Ctx, quest: &str) -> Step {
    let Some(npc) = delivery_npc(quest) else {
        return fail(format!("'{quest}' has no NPC the macro can walk to"));
    };
    if !path_ready(ctx, npc) || !dialogue_ready(ctx) {
        return fail(format!("delivery needs the '{npc}' path and the NPC dialogue calibration (Quest Helpers)"));
    }
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, npc)?;
    ctx.status(format!("Handing in {quest} ({npc})"));
    ctx.tap("e", 80)?;
    ctx.sleep_ms(800)?;
    let picked = super::dialogue::talk_pick_last(ctx, npc)?;
    ctx.log(format!("Talked to {npc} to hand in {quest} ({picked} option(s) picked)"));
    Ok(())
}

/// Why an accepted Delivery quest can't be handed in, if it can't.
fn delivery_blocker(ctx: &Ctx, quest: &str) -> Option<String> {
    let Some(npc) = delivery_npc(quest) else {
        return Some("its NPC is a merchant the macro can't walk to".into());
    };
    if !path_ready(ctx, npc) {
        return Some(format!("record the '{npc}' path first (Paths page)"));
    }
    if !dialogue_ready(ctx) {
        return Some(
            "calibrate 'NPC dialogue box' and 'NPC dialogue option buttons' (Calibration page, Quest Helpers)".into(),
        );
    }
    None
}

/// Accepted Delivery quests get a hand-in trip after each board visit (until claimed or expired).
fn queue_deliveries(ctx: &Ctx) {
    let accepted: Vec<String> = ctx
        .shared
        .state
        .read()
        .active_quests
        .iter()
        .filter(|q| q.type_id == "delivery")
        .map(|q| q.name.clone())
        .collect();
    for quest in accepted {
        match delivery_blocker(ctx, &quest) {
            None => ctx.shared.queue_task(super::tasks::TaskKind::Delivery { quest }, false),
            Some(why) => ctx.log(format!("'{quest}' is accepted but can't be handed in: {why}")),
        }
    }
}

/// So many visits in a row that don't end at the Grail mean that the walk doesn't work (anymore). One can be a prompt
/// that wasn't read.
const MAX_GRAIL_MISSES: u32 = 2;

/// Walks per visit. It's the longest walk of all, and the character can slip off on the way.
const GRAIL_WALKS: u32 = 2;

/// How the last visits to the Grail went. Each walk takes a character reset and more than a minute.
#[derive(Clone, Debug, Default)]
pub struct GrailWalks {
    recording: String,
    missed: u32,
}

impl GrailWalks {
    /// Note whether a visit `arrived`. True when it was the last one with this recording.
    fn walked(&mut self, recording: String, arrived: bool) -> bool {
        if self.recording != recording {
            *self = Self { recording, missed: 0 };
        }
        self.missed = if arrived { 0 } else { self.missed + 1 };
        self.missed == MAX_GRAIL_MISSES
    }

    /// Whether the macro doesn't walk there by itself until the path is recorded again.
    pub fn given_up(&self, recording: &str) -> bool {
        self.missed >= MAX_GRAIL_MISSES && self.recording == recording
    }
}

/// Tells the recording that's used for the Grail from one made later.
pub fn grail_recording(cfg: &Config) -> String {
    let name = cfg.paths.slots.get("grail").map_or("grail", String::as_str);
    paths::load(name).map_or_else(String::new, |p| format!("{name}, {}, {}", p.created, p.events.len()))
}

/// Offer the biome's item at the Grail of Resonance: for an accepted "Resonance of X" quest, or as set on
/// the Items page. An empty `biome` (Run now) is the current one.
///
/// At the Grail a prompt says "x1 Hour Glass required" over "E Offer", and E offers the item right away.
pub fn resonance(ctx: &mut Ctx, biome: &str) -> Step {
    if !path_ready(ctx, "grail") {
        return fail("offering at the Grail needs the 'grail' path (Paths page)");
    }
    let now = ctx.current_biome();
    let biome = match (biome, &now) {
        ("", Some(now)) => now.clone(),
        ("", None) => return fail("the current biome isn't known, and the Grail takes another item in each one"),
        (b, _) => b.to_string(),
    };
    let Some(item) = quests::resonance_item(&biome) else {
        return fail(format!("the Grail takes nothing during {biome}"));
    };
    ctx.require_in_game()?;
    let mut there = false;
    for walk in 1..=GRAIL_WALKS {
        if biome_over(ctx, &biome) {
            return Ok(());
        }
        ui::prelude(ctx)?;
        let shared = Arc::clone(&ctx.shared);
        let over = || !shared.state.read().biome.as_ref().is_some_and(|(now, _)| same_biome(now, &biome));
        if !paths::play_named_unless(ctx, "grail", &over)? {
            ctx.log(format!("{biome} ended before the character was at the Grail"));
            return Ok(());
        }
        ctx.status(format!("Offering {item} at the Grail ({biome})"));
        there = at_grail(ctx)?;
        if there {
            break;
        }
        if walk < GRAIL_WALKS {
            ctx.log(format!(
                "The Grail's prompt isn't on screen after the walk; walking there again ({walk} of {GRAIL_WALKS})"
            ));
        }
    }
    // The Grail takes another item in the next biome, and E would offer that one.
    if biome_over(ctx, &biome) {
        return Ok(());
    }
    let shot = if there { String::new() } else { ctx.save_shot("grail", "no-prompt") };
    // Also when the prompt can't be read: away from the Grail, E offers nothing.
    ctx.tap("e", 80)?;
    ctx.sleep_ms(1200)?;
    // The game had a button here before; some may still have it calibrated.
    if ctx.has_key("grail_offer_button") {
        ctx.click_key("grail_offer_button")?;
        ctx.sleep_ms(800)?;
    }
    let recording = grail_recording(&ctx.cfg);
    let last = {
        let mut st = ctx.shared.state.write();
        st.last_grail_offer = Some(std::time::Instant::now());
        st.grail_walks.walked(recording, there)
    };
    if last {
        let text = format!(
            "The walk to the Grail of Resonance missed it on {MAX_GRAIL_MISSES} visits in a row, so the macro doesn't go \
             there by itself until you record the 'grail' path again (Paths page) or an offer with \"Run now\" works."
        );
        ctx.warn(&text);
        if ctx.cfg.webhook.status_messages {
            ctx.webhook_status("Grail walk doesn't arrive", &text, STATUS_YELLOW, true);
        }
    }
    if !there {
        return fail(format!(
            "the Grail's prompt couldn't be read at the end of the 'grail' path. E was pressed anyway. If the \
             screenshot isn't of the Grail, record the path again (Paths page).{shot}"
        ));
    }
    ctx.stat(Stat::GrailOffer);
    ctx.log(format!("Offered {item} at the Grail of Resonance for {biome}"));
    Ok(())
}

/// Whether `biome` has ended, with a note in the log.
fn biome_over(ctx: &Ctx, biome: &str) -> bool {
    let over = !ctx.current_biome().is_some_and(|now| same_biome(&now, biome));
    if over {
        ctx.log(format!("{biome} is over, so nothing is offered at the Grail"));
    }
    over
}

/// Whether the Grail's prompt is up. It floats over the Grail, near the middle of the screen.
fn at_grail(ctx: &mut Ctx) -> Step<bool> {
    let c = ctx.client()?;
    let area = Rect::new(c.x + c.w / 4, c.y + c.h / 6, c.w / 2, c.h * 2 / 3);
    for _ in 0..4 {
        ctx.sleep_ms(500)?;
        let text = ctx.ocr_rect(area, OcrOptions { scale: 2, color_mask: None })?;
        if is_grail_prompt(&text) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_grail_prompt(text: &str) -> bool {
    text.lines().any(|l| fuzzy::contains_fuzzy(l, "required", 0.8) || fuzzy::ratio(&l.to_lowercase(), "offer") >= 0.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grail_walk_that_misses_twice_is_given_up() {
        let mut walks = GrailWalks::default();
        let old = || "grail, 2026-11-07 10:00, 304".to_string();
        assert!(!walks.walked(old(), false));
        assert!(!walks.given_up(&old()));
        // One that arrives clears the count.
        assert!(!walks.walked(old(), true));
        assert!(!walks.walked(old(), false));
        assert!(walks.walked(old(), false));
        assert!(walks.given_up(&old()));
        // By hand it's still tried. That says nothing new.
        assert!(!walks.walked(old(), false));
        assert!(walks.given_up(&old()));
        // A new recording starts over.
        let new = || "grail, 2026-12-31 10:00, 120".to_string();
        assert!(!walks.given_up(&new()));
        assert!(!walks.walked(new(), false));
        assert!(!walks.given_up(&new()));
    }

    #[test]
    fn grail_prompts() {
        assert!(is_grail_prompt("x1 Hour Gloss required\nE Offer"));
        assert!(is_grail_prompt("Offer"));
        assert!(!is_grail_prompt("Player will automatically rejoin.\nAuto Roll: ON"));
        assert!(!is_grail_prompt(""));
    }

    #[test]
    fn delivery_npcs() {
        assert_eq!(delivery_npc("Delivery IV"), Some("lime"));
        assert_eq!(delivery_npc("Delivery II"), Some("stella"));
        assert_eq!(delivery_npc("Delivery III"), None);
    }

    /// BGRA buffer: `text` pixels of `rgb` on a dark-brown background (colors from a screenshot).
    fn button(rgb: [u8; 3], text: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for i in 0..400 {
            let c = if i < text { rgb } else { [10, 5, 2] };
            v.extend_from_slice(&[c[2], c[1], c[0], 255]);
        }
        v
    }

    #[test]
    fn greyed_claim_button_is_not_lit() {
        // Greyed "Claim Rewards" text from the game.
        assert!(lit_pixels(&button([153, 133, 29], 80)) < CLAIM_LIT_PIXELS);
        // Lit buttons (gold claim at full brightness; the red Dismiss for reference).
        assert!(lit_pixels(&button([255, 222, 48], 80)) >= CLAIM_LIT_PIXELS);
        assert!(lit_pixels(&button([255, 70, 70], 80)) >= CLAIM_LIT_PIXELS);
    }

    #[test]
    fn resolves_ocr_damaged_names() {
        assert_eq!(resolve_name("Hell Breol<through"), "Hell Breakthrough");
        assert_eq!(resolve_name("  Hell\n Breakthrough "), "Hell Breakthrough");
        assert_eq!(resolve_name("Player Hunt #2"), "Player Hunt #2");
    }

    #[test]
    fn matches_tracked_quest_despite_ocr_noise() {
        let q = ActiveQuest { name: "River Angler".into(), type_id: "fishing".into(), biome: None, accepted_at: 1 };
        assert!(same_quest(&q, "river angler"));
        assert!(same_quest(&q, "Rlver Angler"));
        assert!(!same_quest(&q, "Basic Hunt"));
    }

    #[test]
    fn similar_names_are_different_quests() {
        let names = quests::known_names();
        for a in names {
            for b in names {
                assert_eq!(same_name(a, b), a == b, "{a} / {b}");
                assert_eq!(wrapped_around(std::slice::from_ref(a), &[], 1, b), a == b, "{a} / {b}");
            }
        }
        for (read, name) in [
            ("Hell Breol<through", "Hell Breakthrough"),
            ("Null Breol<through", "Null Breakthrough"),
            ("Starfall Breal<through I", "Starfall Breakthrough"),
            ("A symbol of lucl< #2", "A symbol of luck #2"),
            ("Meditation Il", "Meditation II"),
        ] {
            assert!(same_name(read, name) && same_name(name, read), "{read}");
        }
        assert!(!same_name("Strange Quest #1", "Strange Quest #2"));
        assert!(!same_name("Strange Quest I", "Strange Quest II"));
        assert!(same_name("Strange Quest II", "Stronge Quest Il"));
    }

    #[test]
    fn a_claim_that_moves_the_board_to_a_similar_quest() {
        use ClaimState::*;
        // December 11: Hell Breakthrough was claimed, and the board showed the accepted Null Breakthrough.
        assert!(claim_worked("Hell Breakthrough", "Null Breakthrough", Greyed));
        assert!(claim_worked("Delivery I", "Delivery II", Ready));
        assert!(claim_worked("Hell Breakthrough", "Hell Breakthrough", Absent));
        assert!(!claim_worked("Hell Breakthrough", "Hell Breakthrough", Ready));
        assert!(!claim_worked("Hell Breakthrough", "", Ready));
        assert!(!claim_worked("Hell Breakthrough", "Quest completed", Greyed));
        assert!(claim_worked("Strange Quest", "Another Quest", Greyed));
    }

    fn quest(name: &str, accepted_at: i64) -> ActiveQuest {
        ActiveQuest { name: name.into(), type_id: "delivery".into(), biome: None, accepted_at }
    }

    /// A board where "Delivery V" (handed in and claimed by hand) is gone and the tracked
    /// "Delivery III" is still accepted.
    #[test]
    fn quests_no_longer_on_the_board_stop_being_tracked() {
        let now = 1_000_000;
        let tracked = vec![quest("Delivery V", now - 3 * 3600), quest("Delivery III", now - 600)];
        let mut unmatched = tracked.clone();
        // Slot 1 has a Claim button: it is the tracked Delivery III. Slots 3-5 have none.
        assert_eq!(take_match(&mut unmatched, "Delivery III"), Some(tracked[1].clone()));
        let gone = gone_quests(unmatched.clone(), true, now);
        assert_eq!(gone, vec![tracked[0].clone()]);
        // A slot that couldn't be read may hold it: only expired quests go then.
        assert!(gone_quests(unmatched.clone(), false, now).is_empty());
        assert_eq!(gone_quests(unmatched, false, now + QUEST_EXPIRE_S), vec![tracked[0].clone()]);
    }

    /// The live board on 2026-11-08 00:36: one accepted "Delivery III", the Resonance quest
    /// dismissed, then the arrow wrapped back to the same Delivery III for slots 3-5. The saved
    /// list already held 4 copies from earlier visits; the visit must count one and drop the rest.
    #[test]
    fn board_wrapping_around_does_not_duplicate_a_quest() {
        let now = 1_000_000;
        let mut unmatched: Vec<ActiveQuest> = (0..4).map(|i| quest("Delivery III", now - 600 + i)).collect();
        let mut seen = Vec::new();
        let mut held = 0;
        for _slot in [1, 3, 4, 5] {
            if wrapped_around(&seen, &unmatched, held, "Delivery III") {
                continue;
            }
            seen.push("Delivery III".to_string());
            assert!(take_match(&mut unmatched, "Delivery III").is_some());
            held += 1;
        }
        assert_eq!(held, 1);
        assert_eq!(gone_quests(unmatched, true, now).len(), 3);
        // Different accepted quests are each counted, up to the game's cap.
        assert!(!wrapped_around(&["Delivery III".into()], &[], 1, "Basic Hunt"));
        assert!(wrapped_around(&[], &[], MAX_ACTIVE, "Basic Hunt"));
        assert!(!wrapped_around(&[], &[quest("Basic Hunt", 1)], MAX_ACTIVE, "Basic Hunt"));
    }

    #[test]
    fn only_an_accepted_unknown_quest_can_hide_a_tracked_one() {
        let tracked = [quest("Basic Hunt", 1), quest("Strange Name", 2)];
        let hides = |name: &str, claim| {
            may_hide_a_quest(&Slot { name: name.into(), raw: String::new(), claim, sure: true }, &tracked)
        };
        assert!(hides("", ClaimState::Absent));
        assert!(!hides("Some new quest", ClaimState::Absent));
        assert!(hides("Some new quest", ClaimState::Greyed));
        assert!(!hides("Strange Name", ClaimState::Greyed));
        assert!(!hides("Mythic Hunt", ClaimState::Ready));
    }

    #[test]
    fn finding_a_person_needs_jester_visits() {
        let mut merchants = MerchantConfig::default();
        let mut calibration = Calibration::default();
        merchants.auto_buy.enabled = false;
        assert!(jester_blocker(&merchants, &calibration).is_some_and(|why| why.contains("off")));
        merchants.auto_buy.enabled = true;
        for rule in merchants.auto_buy.items.get_mut("Jester").unwrap().values_mut() {
            rule.buy = false;
        }
        for rule in merchants.auto_buy.jester_exchange.values_mut() {
            rule.exchange = false;
        }
        assert!(jester_blocker(&merchants, &calibration).is_some_and(|why| why.contains("ticked")));
        merchants.auto_buy.items.get_mut("Jester").unwrap().values_mut().next().unwrap().buy = true;
        assert!(jester_blocker(&merchants, &calibration).is_some_and(|why| why.contains("calibrated")));
        let client = Rect::new(0, 23, 1920, 1017);
        calibration.apply_preset(crate::config::calibration::PRESETS[0], (0, 0), client);
        assert_eq!(jester_blocker(&merchants, &calibration), None);
    }

    #[test]
    fn take_match_takes_one_quest_per_slot() {
        let mut unmatched = vec![quest("Delivery III", 1), quest("Delivery III", 2), quest("Basic Hunt", 3)];
        assert_eq!(take_match(&mut unmatched, "Delivery III").map(|q| q.accepted_at), Some(1));
        assert_eq!(take_match(&mut unmatched, "delivery iii").map(|q| q.accepted_at), Some(2));
        assert_eq!(take_match(&mut unmatched, "Delivery III"), None);
        assert_eq!(unmatched.len(), 1);
    }

    #[test]
    fn active_quests_round_trip_and_old_files_load() {
        let q = ActiveQuest { name: "Basic Hunt".into(), type_id: "basic_hunt".into(), biome: None, accepted_at: 42 };
        let back: Vec<ActiveQuest> = serde_json::from_str(&serde_json::to_string(&[q]).unwrap()).unwrap();
        assert_eq!(back[0].accepted_at, 42);
        let old: ActiveQuest = serde_json::from_str(r#"{"name":"x","type_id":"y","biome":null}"#).unwrap();
        assert_eq!(old.accepted_at, 0);
    }
}
