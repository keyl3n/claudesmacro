//! Limbo mode: idle in Limbo (Portable Crack), leave by resetting the character when a rare biome
//! starts on Sol's Island, and come back after it ends (EndSol `reset_on_rare` /
//! `teleport_back_to_limbo`).

use std::time::{Duration, Instant};

use crate::discord::messages::STATUS_RED;
use crate::platform::capture::{self, Frame};
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{items, ui};

/// How long to wait after the nth failure in a row to enter Limbo.
fn pause_after(fails: u32) -> Duration {
    Duration::from_secs([10, 30, 60, 120].get(fails.max(1) as usize - 1).copied().unwrap_or(300))
}

/// Failures in a row until the webhook is told.
const TELL_AFTER: u32 = 5;

/// Use the Portable Crack. After a failure, the idle activity tries again when `SharedState::limbo_not_before` has
/// come.
pub fn enter(ctx: &mut Ctx) -> Step {
    let result = try_enter(ctx);
    let fails = {
        let mut st = ctx.shared.state.write();
        match &result {
            Ok(()) => (st.limbo_fails, st.limbo_not_before) = (0, None),
            Err(Abort::Failed(_)) => {
                st.limbo_fails += 1;
                st.limbo_not_before = Some(Instant::now() + pause_after(st.limbo_fails));
            }
            Err(_) => {}
        }
        st.limbo_fails
    };
    if let Err(Abort::Failed(why)) = &result
        && fails == TELL_AFTER
    {
        let text = format!("It failed {fails} times in a row: {why}. The macro keeps trying every 5 minutes.");
        ctx.webhook_status("Can't enter Limbo", &text, STATUS_RED, true);
    }
    result
}

fn try_enter(ctx: &mut Ctx) -> Step {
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
    // The character may be in Limbo after all (Stop forgets it), or somewhere the view changes by itself.
    ui::reset_character(ctx)?;
    ctx.status("Entering Limbo (Portable Crack)");
    let before = view(ctx);
    if !ui::use_item(ctx, "Portable Crack", 1)? {
        return fail("Portable Crack not found in the inventory");
    }
    ctx.sleep_ms(3000)?;
    if let (Some(before), Some(after)) = (before, view(ctx))
        && difference(&before, &after) < SAME_VIEW
    {
        return fail("the Portable Crack was used, but the character is still in the same place");
    }
    ctx.shared.state.write().in_limbo = true;
    ctx.moved = true;
    ctx.log("Entered Limbo");
    Ok(())
}

/// Two pictures of the same place differ less than this on average (of 255), even while the sun moves.
const SAME_VIEW: f64 = 5.0;

/// The middle of the screen, without the chat and the game's buttons.
fn view(ctx: &mut Ctx) -> Option<Frame> {
    let c = ctx.client().ok()?;
    capture::grab(crate::config::calibration::Rect::new(c.x + c.w / 4, c.y + c.h / 5, c.w / 2, c.h * 3 / 5))
}

/// How much two pictures differ on average, from 0 to 255.
fn difference(a: &Frame, b: &Frame) -> f64 {
    let (mut sum, mut n) = (0u64, 0u64);
    for y in (0..a.height().min(b.height())).step_by(6) {
        for x in (0..a.width().min(b.width())).step_by(6) {
            if let (Some(p), Some(q)) = (a.local(x, y), b.local(x, y)) {
                sum += (0..3).map(|i| u64::from(p[i].abs_diff(q[i]))).sum::<u64>();
                n += 3;
            }
        }
    }
    sum as f64 / n.max(1) as f64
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_place_is_recognized() {
        let load = |png: &[u8]| capture::frame_from_png(png, (0, 0)).unwrap();
        // The island's snow at two times of the day, and the same picture a little brighter.
        let dawn = load(include_bytes!("../../tests/fixtures/fishing/snow_dawn.png"));
        let dusk = load(include_bytes!("../../tests/fixtures/fishing/snow_dusk.png"));
        let mut later = dawn.clone();
        later.bgra.iter_mut().for_each(|v| *v = v.saturating_add(3));
        assert_eq!(difference(&dawn, &dawn), 0.0);
        assert!(difference(&dawn, &later) < SAME_VIEW);
        assert!(difference(&dawn, &dusk) > SAME_VIEW * 4.0);
    }

    #[test]
    fn failures_are_retried_less_and_less_often() {
        assert_eq!([1, 2, 3, 4, 5, 50].map(|n| pause_after(n).as_secs()), [10, 30, 60, 120, 300, 300]);
    }
}
