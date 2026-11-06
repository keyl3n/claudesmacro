//! Daily quests (EndSol `_perform_quest_claim_sequence_impl`) and the Season Pass "Claim All".

use crate::discord::messages::STATUS_GREY;
use crate::tracking::stats::Stat;

use super::ctx::{Ctx, Step, fail};

fn require(ctx: &Ctx, keys: &[&str]) -> Step {
    for k in keys {
        if !ctx.has_key(k) {
            return fail(format!("'{k}' is not calibrated (Calibration tab)"));
        }
    }
    Ok(())
}

pub fn claim_dailies(ctx: &mut Ctx) -> Step {
    require(ctx, &["quest_menu", "quest1_button", "quest2_button", "quest3_button", "claim_quest_button"])?;
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Claiming daily quests");
    ctx.click_key("quest_menu")?;
    ctx.sleep_ms(700)?;
    if ctx.cfg.dailies.screenshot {
        ctx.webhook_status("Daily quests", "Quest menu before claiming.", STATUS_GREY, true);
    }
    for q in ["quest1_button", "quest2_button", "quest3_button"] {
        ctx.click_key(q)?;
        ctx.sleep_ms(500)?;
        ctx.click_key("claim_quest_button")?;
        ctx.sleep_ms(700)?;
    }
    ctx.click_key("quest_menu")?;
    ctx.sleep_ms(400)?;
    ctx.stat(Stat::DailiesRun);
    ctx.log("Daily quest claim pass done");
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
