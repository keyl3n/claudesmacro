//! Item rules: use items when a biome starts, or on an interval.

use crate::data::biomes;

use super::ctx::{Ctx, Step};
use super::{anniversary, ui};

/// Use every enabled item set up for `biome`, in order.
pub fn biome_items(ctx: &mut Ctx, biome: &str) -> Step {
    let rules = ctx.cfg.items.for_biome(biome);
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
        if let Some(why) = anniversary::objection(&r.item) {
            ctx.log(format!("Not using {}: {why}", r.item));
            continue;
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

/// One interval rule, named by [`crate::config::ItemsConfig::interval_ref`] (it may have been
/// removed since it was queued).
pub fn interval_item(ctx: &mut Ctx, item: &str, nth: usize) -> Step {
    let Some(rule) = ctx.cfg.items.interval_rule(item, nth).cloned() else { return Ok(()) };
    if !rule.enabled || rule.item.trim().is_empty() {
        return Ok(());
    }
    if !rule.only_in_biomes.is_empty() {
        let cur = ctx.current_biome().unwrap_or_default();
        if !rule.only_in_biomes.iter().any(|b| biomes::same_biome(b, &cur)) {
            return Ok(());
        }
    }
    if let Some(why) = anniversary::objection(&rule.item) {
        tracing::debug!("not using {}: {why}", rule.item);
        return Ok(());
    }
    ctx.require_in_game()?;
    ui::use_item(ctx, &rule.item, rule.amount)?;
    Ok(())
}
