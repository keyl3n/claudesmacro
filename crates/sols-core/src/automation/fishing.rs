//! Auto-fishing (FishSol v2.1 + EndSol `fishing.py` refinements) and selling at Captain Flarg.
//!
//! Cycle: click the Fish button -> wait for the bite indicator (pixel turns white) -> hook ->
//! sample the reel bar color -> for ~9 s click whenever that color is missing from a 3 px band of
//! the bar (normal mode) or the colored run is narrower than a threshold (advanced mode) ->
//! close the catch popup. A catch only counts if the bar was actually seen.

use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::platform::{capture, input};
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{paths, ui};

#[derive(Default)]
pub struct FishingState {
    pub casts_since_sell: u32,
    pub ready: bool,
    pub consecutive_misses: u32,
}

/// Walk to the fishing spot (if configured); otherwise fish where the character stands.
pub fn setup(ctx: &mut Ctx, st: &mut FishingState) -> Step {
    ctx.require_in_game()?;
    if ctx.cfg.fishing.walk_to_spot {
        ui::prelude(ctx)?;
        paths::play_named(ctx, "fishing_spot")?;
        ctx.sleep_ms(500)?;
    }
    st.ready = true;
    Ok(())
}

fn is_white(p: [u8; 3]) -> bool {
    p.iter().all(|c| *c >= 250)
}

/// One cast + reel. Returns whether a fish was caught.
pub fn cycle(ctx: &mut Ctx, st: &mut FishingState) -> Step<bool> {
    let cfg = ctx.cfg.fishing.clone();
    let cast = ctx.point("fishing_click_position")?;
    let detect = ctx.point("fishing_detect_pixel")?;
    let mid = ctx.point("fishing_midbar_sample_pos")?;
    let bar = ctx.region("fishing_bar_region")?;
    let close = ctx.point("fishing_close_button_pos")?;
    let park = ctx.point_opt("fishing_park_pos").unwrap_or((bar.x + bar.w / 2, bar.y + bar.h + 90));
    ctx.require_in_game()?;
    ctx.status(format!("Fishing: casting ({} since last sell)", st.casts_since_sell));
    ctx.click_xy(cast.0, cast.1)?;

    // Wait for a bite.
    let start = Instant::now();
    let mut recast_done = false;
    loop {
        ctx.checkpoint()?;
        if capture::pixel(detect.0, detect.1).is_some_and(is_white) {
            break;
        }
        let el = start.elapsed().as_secs();
        if el >= cfg.pathing_failsafe_s as u64 {
            st.ready = false;
            st.consecutive_misses += 1;
            return fail(format!("no bite for {el}s; resetting the fishing position"));
        }
        if el >= cfg.bite_timeout_s as u64 && !recast_done {
            ctx.warn("Fishing failsafe: no bite; closing popups and recasting");
            ctx.click_xy(close.0, close.1)?;
            ctx.sleep_ms(300)?;
            ctx.click_xy(cast.0, cast.1)?;
            recast_done = true;
        }
        std::thread::sleep(Duration::from_millis(4));
    }

    // Reel (not preemptible; Stop/Pause still apply).
    let saw = ctx.critical(|ctx| {
        ctx.status("Fishing: reeling");
        input::click(cast.0, cast.1, Duration::from_millis(30));
        std::thread::sleep(Duration::from_millis(180));
        input::move_to(park.0, park.1);
        std::thread::sleep(Duration::from_millis(50));
        let color = capture::pixel(mid.0, mid.1).unwrap_or([255, 255, 255]);
        let band = Rect::new(bar.x, bar.y + bar.h / 2 - 1, bar.w, 3);
        let tol = cfg.bar_tolerance;
        let threshold =
            (cfg.advanced_threshold as f64 * ctx.client().map(|c| c.w).unwrap_or(1920) as f64 / 1920.0) as i32;
        let reel_until = Instant::now() + Duration::from_secs_f32(cfg.reel_seconds.clamp(2.0, 20.0));
        let mut saw = false;
        while Instant::now() < reel_until {
            ctx.checkpoint()?;
            let Some(f) = capture::grab(band) else { continue };
            let present = if cfg.advanced_detection {
                match f.longest_run_on_row(1, color, tol.max(10)) {
                    Some((_, w)) => {
                        saw = true;
                        w >= threshold
                    }
                    None => false,
                }
            } else {
                let found = f.find_color(color, tol).is_some();
                saw |= found;
                found
            };
            if !present {
                for _ in 0..cfg.click_burst.max(1) {
                    input::click_here(Duration::from_millis(12));
                }
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        Ok(saw)
    })?;

    ctx.sleep_ms(1000)?;
    for _ in 0..2 {
        ctx.click_xy(close.0, close.1)?;
        ctx.sleep_ms(500)?;
    }
    if saw {
        st.casts_since_sell += 1;
        st.consecutive_misses = 0;
        ctx.stat(Stat::FishCaught(1));
    } else {
        ctx.log("Fishing: no reel bar seen this cast (not counted)");
    }
    Ok(saw)
}

/// Reset, walk to Captain Flarg, sell, walk back.
pub fn sell_trip(ctx: &mut Ctx, st: &mut FishingState) -> Step {
    for k in [
        "fishing_flarg_dialogue_box",
        "fishing_shop_open_button",
        "fishing_shop_first_fish",
        "fishing_shop_sell_all_button",
        "fishing_confirm_sell_all_button",
        "fishing_shop_close_button",
    ] {
        if !ctx.has_key(k) {
            return fail(format!("selling needs '{k}' calibrated"));
        }
    }
    ctx.status("Fishing: selling at Captain Flarg");
    if ctx.cfg.webhook.status_messages {
        ctx.webhook_status(
            "Selling fish",
            &format!("Walking to Captain Flarg after {} catches.", st.casts_since_sell),
            crate::discord::messages::STATUS_GREY,
            false,
        );
    }
    ui::prelude(ctx)?;
    paths::play_named(ctx, "fishing_sell")?; // ends with E next to Flarg
    ctx.sleep_ms(1000)?;
    ctx.click_key("fishing_flarg_dialogue_box")?;
    ctx.sleep_ms(80)?;
    ctx.click_key("fishing_flarg_dialogue_box")?;
    ctx.sleep_ms(250)?;
    ctx.click_key("fishing_shop_open_button")?;
    ctx.sleep_ms(900)?;
    if ctx.has_key("fishing_shop_sell_tab") {
        ctx.click_key("fishing_shop_sell_tab")?;
        ctx.sleep_ms(500)?;
    }
    for _ in 0..ctx.cfg.fishing.sells_per_visit.max(1) {
        ctx.click_key("fishing_shop_first_fish")?;
        ctx.sleep_ms(250)?;
        ctx.click_key("fishing_shop_sell_all_button")?;
        ctx.sleep_ms(800)?;
        ctx.click_key("fishing_confirm_sell_all_button")?;
        ctx.sleep_ms(1000)?;
        // Stop when the fish list is empty (no white text left).
        if ctx.has_key("fishing_shop_fish_region") {
            let r = ctx.region("fishing_shop_fish_region")?;
            if ctx.grab(r).is_some_and(|f| f.count_color([255, 255, 255], 3) < 5) {
                break;
            }
        }
        if !ctx.cfg.fishing.sell_all {
            continue;
        }
    }
    ctx.click_key("fishing_shop_close_button")?;
    ctx.sleep_ms(400)?;
    ctx.stat(Stat::FishSellTrip);
    st.casts_since_sell = 0;
    paths::play_named(ctx, "fishing_return").map_err(|e| match e {
        Abort::Failed(m) => Abort::Failed(format!("walking back to the fishing spot: {m}")),
        other => other,
    })?;
    ctx.sleep_ms(500)?;
    ctx.moved = false;
    Ok(())
}
