//! NPC dialogue: click through the text, then pick the LAST option button, however many options
//! the NPC shows (e.g. Jake: "[ Open ]  Who are you?  [ Leave ]" plus any quest option).

use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Ctx, Step, fail};

/// A pixel counts as part of a button outline/label when its brightest channel reaches this.
/// The outlines are fairly dim (~105 on a screenshot); the world behind them stays ~60.
const LIT_MIN: u8 = 90;
/// Dark pixels a lit run may contain (anti-aliasing, letter spacing) before it breaks.
const MAX_GAP: i32 = 3;
/// A button's top/bottom outline is a long unbroken lit line; shorter runs are text or noise.
const MIN_BORDER: i32 = 60;

fn lit(p: [u8; 3]) -> bool {
    p[0].max(p[1]).max(p[2]) >= LIT_MIN
}

/// Lit runs on frame-local row `ly` at least [`MIN_BORDER`] long: (start x, end x), local coords.
fn runs_on_row(f: &Frame, ly: i32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let mut start: Option<i32> = None;
    let mut last_lit = 0;
    for lx in 0..=f.width() {
        let on = f.local(lx, ly).is_some_and(lit);
        if on {
            start.get_or_insert(lx);
            last_lit = lx;
        } else if let Some(s) = start
            && lx - last_lit > MAX_GAP
        {
            if last_lit - s + 1 >= MIN_BORDER {
                out.push((s, last_lit));
            }
            start = None;
        }
    }
    if let Some(s) = start
        && last_lit - s + 1 >= MIN_BORDER
    {
        out.push((s, last_lit));
    }
    out
}

/// Screen x of the center of the right-most option button in the options-row frame, if any
/// buttons are showing. Uses the button whose outline reaches furthest right.
pub fn last_option_x(f: &Frame) -> Option<i32> {
    option_buttons(f).last().map(|(s, e)| (s + e) / 2)
}

/// Screen x ranges (left, right) of every option button in the options-row frame, left to right.
/// Each button's outline gives long lit runs; runs that overlap (the outline, the label inside it)
/// belong to the same button.
pub fn option_buttons(f: &Frame) -> Vec<(i32, i32)> {
    let mut runs: Vec<(i32, i32)> = (0..f.height()).flat_map(|ly| runs_on_row(f, ly)).collect();
    runs.sort_unstable();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (s, e) in runs {
        match out.last_mut() {
            Some(last) if s <= last.1 + MAX_GAP => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out.into_iter().map(|(s, e)| (f.rect.x + s, f.rect.x + e)).collect()
}

/// Click the dialogue box ("Click to skip") until the option buttons show. Returns them (see
/// [`option_buttons`]), or `None` when none showed up within `max_clicks` clicks (~250 ms apart).
pub fn wait_options(ctx: &mut Ctx, max_clicks: u32) -> Step<Option<Vec<(i32, i32)>>> {
    for k in ["npc_dialogue_box", "npc_dialogue_options_region"] {
        if !ctx.has_key(k) {
            return fail(format!("NPC dialogue needs '{k}' calibrated (Calibration tab, Quest Helpers)"));
        }
    }
    let row = ctx.region("npc_dialogue_options_region")?;
    for _ in 0..max_clicks {
        if ctx.grab(row).is_some_and(|f| !option_buttons(&f).is_empty()) {
            // Let the buttons finish appearing, then re-read so a late extra option is not missed.
            ctx.sleep_ms(400)?;
            return Ok(ctx.grab(row).map(|f| option_buttons(&f)).filter(|b| !b.is_empty()));
        }
        ctx.click_key("npc_dialogue_box")?;
        ctx.sleep_ms(250)?;
    }
    Ok(None)
}

/// The label on each option button ("Open", "Who are you?", "Leave"), read by OCR. Unreadable
/// labels come back empty.
pub fn option_labels(ctx: &mut Ctx, buttons: &[(i32, i32)]) -> Step<Vec<String>> {
    let row = ctx.region("npc_dialogue_options_region")?;
    let Some(f) = ctx.grab(row) else { return Ok(vec![String::new(); buttons.len()]) };
    Ok(buttons
        .iter()
        .map(|&(s, e)| {
            // Inside the outline: the corner brackets would otherwise read as letters.
            let inner = crate::config::calibration::Rect::new(s + 8, row.y + 3, (e - s - 16).max(1), row.h - 6);
            f.crop(inner)
                .and_then(|b| ctx.shared.ocr.read(&b, OcrOptions { scale: 2, color_mask: None }).ok())
                .map(|t| t.replace('\n', " ").trim().to_string())
                .unwrap_or_default()
        })
        .collect())
}

/// Which of `labels` best matches one of `wanted` (the game font draws "a" like "o", so
/// "Exchonge" is Exchange). `None` when nothing matches well.
pub fn pick_option(labels: &[String], wanted: &[&str]) -> Option<usize> {
    let norm = |s: &str| s.to_lowercase().replace('a', "o");
    labels
        .iter()
        .enumerate()
        .filter(|(_, l)| l.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        .map(|(i, l)| {
            let score = wanted.iter().map(|w| fuzzy::partial_ratio(&norm(l), &norm(w))).fold(0.0f64, f64::max);
            (i, score)
        })
        .filter(|(_, s)| *s >= 0.75)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Click option button `b` (an x range from [`option_buttons`]).
pub fn click_option(ctx: &mut Ctx, b: (i32, i32)) -> Step {
    let row = ctx.region("npc_dialogue_options_region")?;
    ctx.click_xy((b.0 + b.1) / 2, row.y + row.h / 2)
}

/// End the conversation: click through to the options and pick Leave (or the last option when
/// the labels can't be read).
pub fn leave(ctx: &mut Ctx, who: &str) -> Step {
    let Some(buttons) = wait_options(ctx, 16)? else { return Ok(()) };
    let labels = option_labels(ctx, &buttons)?;
    let i = pick_option(&labels, &["Leave", "Goodbye", "Bye"]).unwrap_or(buttons.len() - 1);
    ctx.log(format!(
        "{who}: leaving the conversation ({})",
        if labels[i].is_empty() { "last option" } else { &labels[i] }
    ));
    click_option(ctx, buttons[i])?;
    ctx.sleep_ms(600)
}

/// Click through an NPC conversation that was just opened with E: spam-click the dialogue box
/// until the option buttons show, click the last one, and repeat for follow-up dialogue until
/// the conversation is over. Returns how many options were picked.
pub fn talk_pick_last(ctx: &mut Ctx, who: &str) -> Step<usize> {
    let mut picked = 0;
    // A few rounds: an option can lead to more dialogue with its own options.
    for round in 0..4 {
        // Up to ~6 s of skip clicks (first round), less once something was already picked.
        let max_clicks = if round == 0 { 24 } else { 10 };
        let Some(buttons) = wait_options(ctx, max_clicks)? else {
            break;
        };
        ctx.log(format!("{who}: picking the last dialogue option"));
        click_option(ctx, buttons[buttons.len() - 1])?;
        picked += 1;
        ctx.sleep_ms(1000)?;
    }
    if picked == 0 {
        return fail(format!(
            "{who}'s dialogue options never showed up (check the path ends at {who} and the dialogue calibration)"
        ));
    }
    Ok(picked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::Rect;

    fn frame(w: i32, h: i32, paint: impl Fn(i32, i32) -> [u8; 3]) -> Frame {
        let mut bgra = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = paint(x, y);
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        Frame { rect: Rect::new(1000, 500, w, h), bgra }
    }

    /// Three outlined buttons like Jake's row; the last one (red) is picked.
    #[test]
    fn picks_the_rightmost_button() {
        let buttons = [(0, 250, [40, 255, 40]), (290, 540, [255, 255, 255]), (580, 830, [255, 60, 60])];
        let f = frame(840, 50, |x, y| {
            for (s, e, c) in buttons {
                let border = (y == 2 || y == 47) && x >= s && x <= e;
                let side = (x == s || x == e) && (2..=47).contains(&y);
                if border || side {
                    return c;
                }
            }
            [20, 40, 25]
        });
        assert_eq!(last_option_x(&f), Some(1000 + (580 + 830) / 2));
    }

    #[test]
    fn nothing_on_screen_means_no_options() {
        let f = frame(400, 40, |_, _| [20, 40, 25]);
        assert_eq!(last_option_x(&f), None);
    }

    /// Mari's real dialogue (monitor x 540.., y 655.. of a 1920x1080 screenshot, Roblox windowed):
    /// [Open] [Who are you?] [Leave] in the preset's options row.
    #[test]
    fn finds_maris_three_options() {
        let shot = crate::platform::capture::frame_from_png(
            include_bytes!("../../tests/fixtures/merchant/mari_dialogue.png"),
            (540, 655),
        )
        .unwrap();
        let row = shot.crop(Rect::new(540, 880, 840, 48)).unwrap();
        let centers: Vec<i32> = option_buttons(&row).iter().map(|(s, e)| (s + e) / 2).collect();
        assert_eq!(centers.len(), 3, "{:?}", option_buttons(&row));
        for (got, want) in centers.iter().zip([669, 960, 1251]) {
            assert!((got - want).abs() <= 6, "{centers:?}");
        }
        assert!(pick_option(&["Open".into(), "Who are you?".into(), "Leove".into()], &["Leave"]) == Some(2));
        assert!(pick_option(&["Open".into(), "Exchonge".into()], &["Exchange"]) == Some(1));
        assert!(pick_option(&["".into(), "Who are you?".into()], &["Open", "Shop"]).is_none());
    }

    /// Checks the detector against a real screenshot: `DIALOGUE_SHOT=path cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn real_screenshot() {
        let Ok(path) = std::env::var("DIALOGUE_SHOT") else { return };
        let img = image::open(path).unwrap().to_rgb8();
        let r = Rect::new(540, 880, 840, 48);
        let f = frame(r.w, r.h, |x, y| img.get_pixel((r.x + x) as u32, (r.y + y) as u32).0);
        let x = last_option_x(&f).map(|x| x - 1000 + r.x);
        println!("last option center x = {x:?}");
        assert!(x.is_some_and(|x| (1130..1370).contains(&x)), "{x:?}");
    }
}
