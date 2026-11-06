//! Quest Board: walk there, read each quest by OCR, claim finished ones, accept wanted ones and
//! dismiss blacklisted ones (EndSol `mixin_quest_board.py`). Accepted quests are tracked so the
//! fishing / resonance handlers can complete them.

use crate::config::calibration::Rect;
use crate::data::quests::{self, QuestAction, QuestHandler};
use crate::engine::ActiveQuest;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;

use super::ctx::{Ctx, Step, fail};
use super::{paths, ui};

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

fn decide(ctx: &Ctx, name: &str) -> (QuestAction, &'static quests::QuestType, String) {
    let qt = quests::classify(name);
    let mut action = ctx.cfg.quest_board.action_for(qt.id);
    let mut why = format!("{} -> {:?}", qt.label, action);
    if action == QuestAction::Accept {
        if let Some(allowed) = ctx.cfg.quest_board.allowed_tiers.get(qt.id)
            && !allowed.is_empty()
        {
            let t = quests::tier(name).unwrap_or_default();
            if !allowed.iter().any(|a| a.eq_ignore_ascii_case(&t)) {
                action = QuestAction::Dismiss;
                why = format!("{} tier '{t}' not allowed -> Dismiss", qt.label);
            }
        }
        if action == QuestAction::Accept && !handler_ready(ctx, qt.handler, name) {
            action = QuestAction::Dismiss;
            why = format!("{}: needs paths/calibration that are not set up -> Dismiss", qt.label);
        }
    }
    (action, qt, why)
}

pub fn run(ctx: &mut Ctx) -> Step {
    for k in
        ["quest_board_ocr_region", "quest_board_accept_button", "quest_board_dismiss_button", "quest_board_right_arrow"]
    {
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
    ctx.sleep_ms(1500)?;
    let opts = OcrOptions::default();
    let mut summary = Vec::new();
    for slot in 1..=5 {
        ctx.status(format!("Quest board: slot {slot}/5"));
        let name = ctx.ocr_key("quest_board_ocr_region", opts)?.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            ctx.log(format!("Quest board slot {slot}: OCR read nothing (check the OCR region)"));
        } else {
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
            if claimable && ctx.has_key("quest_board_claim_button") {
                ctx.click_key("quest_board_claim_button")?;
                ctx.stat(Stat::QuestClaimed);
                ctx.shared.state.write().active_quests.retain(|q| !fuzzy::contains_fuzzy(&q.name, &name, 0.85));
                summary.push(format!("claimed '{name}'"));
            } else {
                let (action, qt, why) = decide(ctx, &name);
                ctx.log(format!("Quest board slot {slot}: '{name}': {why}"));
                match action {
                    QuestAction::Accept => {
                        ctx.click_key("quest_board_accept_button")?;
                        ctx.stat(Stat::QuestAccepted);
                        let mut st = ctx.shared.state.write();
                        if !st.active_quests.iter().any(|q| q.name == name) {
                            st.active_quests.push(ActiveQuest {
                                name: name.clone(),
                                type_id: qt.id.to_string(),
                                biome: quests::quest_biome(&name),
                            });
                        }
                        summary.push(format!("accepted '{name}'"));
                    }
                    QuestAction::Dismiss => {
                        ctx.click_key("quest_board_dismiss_button")?;
                        ctx.stat(Stat::QuestDismissed);
                        summary.push(format!("dismissed '{name}'"));
                    }
                }
            }
            ctx.sleep_ms(800)?;
        }
        ctx.click_key("quest_board_right_arrow")?;
        ctx.sleep_ms(700)?;
    }
    if ctx.has_key("quest_board_close_button") {
        ctx.click_key("quest_board_close_button")?;
        ctx.sleep_ms(400)?;
    }
    if !summary.is_empty() && ctx.cfg.webhook.status_messages {
        ctx.webhook_status("Quest board", &summary.join("\n"), crate::discord::messages::STATUS_GREY, false);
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
}
