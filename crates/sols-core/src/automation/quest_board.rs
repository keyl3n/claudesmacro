//! Quest Board: walk there, read each quest by OCR, claim finished ones, accept wanted ones and
//! dismiss blacklisted ones (EndSol `mixin_quest_board.py`). Accepted quests are tracked so the
//! fishing / resonance handlers can complete them. Quests that can't be done yet (missing setup,
//! tier filter, unreadable name) are left on the board for a later visit, never dismissed.
//! At most [`MAX_ACTIVE`] quests are held at once; accepted ones still unfinished after
//! [`QUEST_EXPIRE_S`] (24h) are dismissed on the next visit.

use crate::config::calibration::Rect;
use crate::data::quests::{self, QuestAction, QuestHandler};
use crate::engine::ActiveQuest;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, fmt_duration, unix_now};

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
    let mut list: Vec<ActiveQuest> = std::fs::read_to_string(active_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let now = unix_now();
    for q in &mut list {
        if q.accepted_at <= 0 {
            q.accepted_at = now;
        }
    }
    list
}

fn save_active(list: &[ActiveQuest]) {
    if let Ok(json) = serde_json::to_string_pretty(list)
        && let Err(e) = atomic_write(&active_path(), json.as_bytes())
    {
        tracing::warn!("saving accepted quests failed: {e}");
    }
}

/// Is the OCR'd board name `name` the tracked quest `q`?
fn same_quest(q: &ActiveQuest, name: &str) -> bool {
    q.name.eq_ignore_ascii_case(name) || fuzzy::contains_fuzzy(&q.name, name, 0.85)
}

/// Stop tracking a quest (claimed or dismissed).
fn forget(ctx: &Ctx, name: &str) {
    let mut st = ctx.shared.state.write();
    st.active_quests.retain(|q| !same_quest(q, name));
    save_active(&st.active_quests);
}

fn path_ready(ctx: &Ctx, slot: &str) -> bool {
    paths::exists(ctx.cfg.paths.slots.get(slot).map(String::as_str).unwrap_or(slot))
}

/// Can the macro actually complete quests handled by `h` with the current setup?
fn handler_ready(ctx: &Ctx, h: QuestHandler, name: &str) -> bool {
    match h {
        QuestHandler::Passive => true,
        QuestHandler::Fishing => ctx.has_key("fishing_click_position") && ctx.has_key("fishing_bar_region"),
        QuestHandler::Resonance => path_ready(ctx, "grail") && ctx.has_key("grail_offer_button"),
        QuestHandler::Delivery => {
            let npc = delivery_npc(name);
            npc.is_some_and(|n| path_ready(ctx, n)) && ctx.has_key("npc_dialogue_option_1")
        }
        QuestHandler::Never => false,
    }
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
    /// Only for quest types the user set to Dismiss (or Player Hunt, which is always dismissed).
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
    let text = ctx.ocr_key("quest_board_ocr_region", OcrOptions::default()).unwrap_or_default();
    quests::classify(&text).id != quests::UNKNOWN.id
}

/// Click the Quest Board's close button until the board is gone (up to 3 tries).
pub fn close_board(ctx: &mut Ctx) -> Step {
    if !ctx.has_key("quest_board_close_button") {
        return fail("calibrate the Quest Board 'Close button' (Calibration tab) so the macro can close the board");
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

pub fn run(ctx: &mut Ctx) -> Step {
    for k in [
        "quest_board_ocr_region",
        "quest_board_accept_button",
        "quest_board_dismiss_button",
        "quest_board_right_arrow",
        "quest_board_close_button",
    ] {
        if !ctx.has_key(k) {
            return fail(format!("quest board needs '{k}' calibrated"));
        }
    }
    if !path_ready(ctx, "quest_board") {
        return fail("record the 'quest_board' path first (Paths tab)");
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
    closed
}

/// Go through the 5 board slots: claim, expire, dismiss, accept or leave each quest.
fn work_board(ctx: &mut Ctx, summary: &mut Vec<String>) -> Step {
    let opts = OcrOptions::default();
    let mut left = Vec::new();
    let mut seen = Vec::new();
    for slot in 1..=5 {
        ctx.status(format!("Quest board: slot {slot}/5"));
        let name = ctx.ocr_key("quest_board_ocr_region", opts)?.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            ctx.log(format!("Quest board slot {slot}: OCR read nothing (check the OCR region)"));
        } else {
            seen.push(name.clone());
            let claim_region = if ctx.has_key("quest_board_claim_region") {
                ctx.region("quest_board_claim_region").ok()
            } else {
                ctx.region("quest_board_ocr_region").ok().map(|r| Rect::new(r.x, r.y + r.h - 20, r.w, 40))
            };
            let claimable = match claim_region {
                Some(r) => {
                    let t = ctx.ocr_rect(r, opts).unwrap_or_default().to_lowercase();
                    fuzzy::contains_fuzzy(&t, "claim", 0.8) || t.contains("complete")
                }
                None => false,
            };
            let now = unix_now();
            let tracked = ctx.shared.state.read().active_quests.iter().find(|q| same_quest(q, &name)).cloned();
            if claimable && ctx.has_key("quest_board_claim_button") {
                ctx.click_key("quest_board_claim_button")?;
                ctx.stat(Stat::QuestClaimed);
                forget(ctx, &name);
                summary.push(format!("claimed '{name}'"));
            } else if let Some(q) = tracked {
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
                    ctx.log(format!(
                        "Quest board slot {slot}: '{name}' in progress ({} left before it is dismissed)",
                        fmt_duration((QUEST_EXPIRE_S - age) as u64)
                    ));
                }
            } else {
                let (mut action, qt, mut why) = decide(ctx, &name);
                if action == Decision::Accept && ctx.shared.state.read().active_quests.len() >= MAX_ACTIVE {
                    action = Decision::Leave;
                    why = format!("{}: already {MAX_ACTIVE} quests accepted -> leaving it for later", qt.label);
                }
                ctx.log(format!("Quest board slot {slot}: '{name}': {why}"));
                match action {
                    Decision::Accept => {
                        ctx.click_key("quest_board_accept_button")?;
                        ctx.stat(Stat::QuestAccepted);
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
    // Expired quests that weren't on the board are gone already (claimed or dismissed by hand);
    // stop tracking them so they don't hold one of the 3 slots forever.
    {
        let now = unix_now();
        let mut st = ctx.shared.state.write();
        let before = st.active_quests.len();
        st.active_quests
            .retain(|q| now - q.accepted_at < QUEST_EXPIRE_S || seen.iter().any(|n| same_quest(q, n)));
        let removed = before - st.active_quests.len();
        if removed > 0 {
            save_active(&st.active_quests);
            drop(st);
            ctx.log(format!("Quest board: stopped tracking {removed} expired quest(s) that were not on the board"));
        }
    }
    if !left.is_empty() {
        let list = left.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
        ctx.log(format!("Quest board: left {} on the board for a later visit: {list}", left.len()));
        summary.push(format!("left for later: {list}"));
    }
    Ok(())
}

/// Offer the biome item at the Grail of Resonance for an accepted "Resonance of X" quest.
pub fn resonance(ctx: &mut Ctx, biome: &str) -> Step {
    if !path_ready(ctx, "grail") || !ctx.has_key("grail_offer_button") {
        return fail("resonance needs the 'grail' path and 'grail_offer_button'");
    }
    let item = quests::resonance_item(biome).unwrap_or("?");
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "grail")?;
    ctx.status(format!("Offering {item} at the Grail ({biome})"));
    ctx.tap("e", 80)?;
    ctx.sleep_ms(1200)?;
    ctx.click_key("grail_offer_button")?;
    ctx.sleep_ms(1500)?;
    ctx.log(format!("Offered {item} at the Grail of Resonance for {biome}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_npcs() {
        assert_eq!(delivery_npc("Delivery IV"), Some("lime"));
        assert_eq!(delivery_npc("Delivery II"), Some("stella"));
        assert_eq!(delivery_npc("Delivery III"), None);
    }

    #[test]
    fn matches_tracked_quest_despite_ocr_noise() {
        let q = ActiveQuest { name: "River Angler".into(), type_id: "fishing".into(), biome: None, accepted_at: 1 };
        assert!(same_quest(&q, "river angler"));
        assert!(same_quest(&q, "Rlver Angler"));
        assert!(!same_quest(&q, "Basic Hunt"));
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
