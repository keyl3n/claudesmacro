//! Keep the in-game Auto Roll toggle in the wanted state (EndSol `_enforce_auto_roll_biome`):
//! read "Auto Roll: ON/OFF" by OCR and click only when it disagrees — never blindly.

use crate::data::biomes;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Ctx, Step};
use super::tasks::TaskKind;

fn wanted_on(off_in: &[String], biome: Option<&str>) -> bool {
    !biome.is_some_and(|b| off_in.iter().any(|x| biomes::same_biome(x, b)))
}

/// What to do when the biome changes from `old` to `new`: nothing, unless Auto Roll has to be switched for it.
pub fn on_biome_change(off_in: &[String], old: Option<&str>, new: &str) -> Option<TaskKind> {
    match (wanted_on(off_in, old), wanted_on(off_in, Some(new))) {
        (true, false) => Some(TaskKind::AutoRollOff { biome: new.to_string() }),
        (false, true) => Some(TaskKind::AutoRollCheck),
        _ => None,
    }
}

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
    let want_on = wanted_on(&ctx.cfg.auto_roll.off_in_biomes, ctx.current_biome().as_deref());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_biome_on_the_list_changes_anything() {
        let list = ["Glitched".to_string(), "Cyberspace".to_string()];
        let change = |old, new| on_biome_change(&list, old, new);
        assert_eq!(change(Some("Normal"), "Windy"), None);
        assert_eq!(change(None, "Normal"), None);
        let off = |biome: &str| Some(TaskKind::AutoRollOff { biome: biome.into() });
        assert_eq!(change(Some("Normal"), "Glitched"), off("Glitched"));
        assert_eq!(change(None, "Glitched"), off("Glitched"));
        assert_eq!(change(Some("Glitched"), "Cyberspace"), None);
        assert_eq!(change(Some("Glitched"), "Normal"), Some(TaskKind::AutoRollCheck));
        assert_eq!(on_biome_change(&[], Some("Normal"), "Glitched"), None);
    }

    #[test]
    fn only_switching_it_off_interrupts_crafting() {
        assert!(TaskKind::Crafting.yields_to(&TaskKind::AutoRollOff { biome: "Glitched".into() }));
        assert!(!TaskKind::Crafting.yields_to(&TaskKind::AutoRollCheck));
        assert!(TaskKind::AntiAfk.yields_to(&TaskKind::AutoRollCheck));
    }
}
