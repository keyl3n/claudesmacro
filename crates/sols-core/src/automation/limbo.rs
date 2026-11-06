//! Limbo mode: idle in Limbo (Portable Crack), leave by resetting the character when a rare biome
//! starts on Sol's Island, and come back after it ends (EndSol `reset_on_rare` /
//! `teleport_back_to_limbo`).

use crate::tracking::stats::Stat;

use super::ctx::{Ctx, Step, fail};
use super::{items, ui};

pub fn enter(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    if ctx.shared.state.read().in_limbo {
        return Ok(());
    }
    if let Some(b) = ctx.current_biome()
        && ctx.cfg.limbo.exit_biomes.iter().any(|e| crate::data::biomes::same_biome(e, &b))
    {
        ctx.log(format!("Not entering Limbo while {b} is active"));
        return Ok(());
    }
    ctx.status("Entering Limbo (Portable Crack)");
    if !ui::use_item(ctx, "Portable Crack", 1)? {
        return fail("Portable Crack not found in the inventory");
    }
    ctx.sleep_ms(3000)?;
    ctx.shared.state.write().in_limbo = true;
    ctx.moved = true;
    ctx.log("Entered Limbo");
    Ok(())
}

pub fn exit(ctx: &mut Ctx, biome: &str) -> Step {
    ctx.status(format!("{biome}: leaving Limbo"));
    ui::reset_character(ctx)?;
    ctx.shared.state.write().in_limbo = false;
    ctx.stat(Stat::LimboExit);
    ctx.log(format!("Left Limbo for {biome}"));
    if ctx.cfg.webhook.status_messages {
        ctx.webhook_status(
            "Left Limbo",
            &format!("Reset to Sol's Island for {biome}."),
            crate::discord::messages::STATUS_GREEN,
            false,
        );
    }
    if ctx.cfg.limbo.run_biome_items_on_exit {
        items::biome_items(ctx, biome)?;
    }
    Ok(())
}
