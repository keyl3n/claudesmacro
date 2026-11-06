//! Item rules: use items when a biome starts, or on an interval.

use crate::data::biomes;

use super::ctx::{Ctx, Step};
use super::ui;

/// Run every enabled rule for `biome`, in order.
pub fn biome_items(ctx: &mut Ctx, biome: &str) -> Step {
    let rules: Vec<_> = ctx
        .cfg
        .items
        .biome_rules
        .iter()
        .filter(|r| r.enabled && !r.item.trim().is_empty() && biomes::same_biome(&r.biome, biome))
        .cloned()
        .collect();
    if rules.is_empty() {
        return Ok(());
    }
    ctx.require_in_game()?;
    let mut used = Vec::new();
    for r in rules {
        // The biome may have ended while we were busy.
        if let Some(cur) = ctx.current_biome()
            && !biomes::same_biome(&cur, biome)
        {
            ctx.warn(format!("{biome} ended before {} could be used", r.item));
            break;
        }
        if ui::use_item(ctx, &r.item, r.amount)? {
            used.push(format!("{}x {}", r.amount, r.item));
        }
    }
    if !used.is_empty() && ctx.cfg.webhook.status_messages {
        let msg = format!("Used {} for {biome}.", used.join(", "));
        ctx.webhook_status("Items used", &msg, crate::discord::messages::STATUS_GREY, false);
    }
    Ok(())
}

pub fn interval_item(ctx: &mut Ctx, index: usize) -> Step {
    let Some(rule) = ctx.cfg.items.interval_rules.get(index).cloned() else { return Ok(()) };
    if !rule.enabled || rule.item.trim().is_empty() {
        return Ok(());
    }
    if !rule.only_in_biomes.is_empty() {
        let cur = ctx.current_biome().unwrap_or_default();
        if !rule.only_in_biomes.iter().any(|b| biomes::same_biome(b, &cur)) {
            return Ok(());
        }
    }
    ctx.require_in_game()?;
    ui::use_item(ctx, &rule.item, rule.amount)?;
    Ok(())
}
