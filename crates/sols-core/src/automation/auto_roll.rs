//! Keep the in-game Auto Roll toggle in the wanted state (EndSol `_enforce_auto_roll_biome`):
//! read "Auto Roll: ON/OFF" by OCR and click only when it disagrees — never blindly.

use crate::data::biomes;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Ctx, Step};

fn read_state(ctx: &mut Ctx) -> Step<Option<bool>> {
    let text = ctx.ocr_key("autoroll_status_region", OcrOptions::default())?;
    let letters: String = text.chars().filter(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase();
    Ok(if letters.contains("off") {
        Some(false)
    } else if letters.contains("on") {
        Some(true)
    } else {
        None
    })
}

/// Calibration entries the Auto Roll guard can't run without.
pub const REQUIRED: &[&str] = &["autoroll_status_region", "autoroll_toggle_button"];

pub fn check(ctx: &mut Ctx) -> Step {
    if !REQUIRED.iter().all(|k| ctx.has_key(k)) {
        ctx.log("Auto Roll guard: calibrate 'autoroll_status_region' and 'autoroll_toggle_button' first");
        return Ok(());
    }
    ctx.require_in_game()?;
    let want_on = match ctx.current_biome() {
        Some(b) => !ctx.cfg.auto_roll.off_in_biomes.iter().any(|x| biomes::same_biome(x, &b)),
        None => true,
    };
    ctx.focus()?;
    match read_state(ctx)? {
        None => ctx.warn("Auto Roll state unreadable by OCR; not clicking"),
        Some(on) if on == want_on => {}
        Some(_) => {
            ctx.click_key("autoroll_toggle_button")?;
            ctx.sleep_ms(800)?;
            let after = read_state(ctx)?;
            ctx.log(format!(
                "Auto Roll switched {} (now reads {})",
                if want_on { "ON" } else { "OFF" },
                match after {
                    Some(true) => "ON",
                    Some(false) => "OFF",
                    None => "?",
                }
            ));
        }
    }
    Ok(())
}
