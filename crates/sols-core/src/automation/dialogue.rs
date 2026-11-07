//! NPC dialogue: click through the text, then pick the LAST option button, however many options
//! the NPC shows (e.g. Jake: "[ Open ]  Who are you?  [ Leave ]" plus any quest option).

use crate::platform::capture::Frame;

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
    let mut best: Option<(i32, i32)> = None;
    for ly in 0..f.height() {
        for (s, e) in runs_on_row(f, ly) {
            // Prefer the run that ends furthest right; among equal ends, the longer one (the
            // full outline rather than a partial label run inside the same button).
            if best.is_none_or(|(bs, be)| e > be || (e == be && s < bs)) {
                best = Some((s, e));
            }
        }
    }
    best.map(|(s, e)| f.rect.x + (s + e) / 2)
}

/// Click through an NPC conversation that was just opened with E: spam-click the dialogue box
/// until the option buttons show, click the last one, and repeat for follow-up dialogue until
/// the conversation is over. Returns how many options were picked.
pub fn talk_pick_last(ctx: &mut Ctx, who: &str) -> Step<usize> {
    for k in ["npc_dialogue_box", "npc_dialogue_options_region"] {
        if !ctx.has_key(k) {
            return fail(format!("NPC dialogue needs '{k}' calibrated (Calibration tab, Quest Helpers)"));
        }
    }
    let row = ctx.region("npc_dialogue_options_region")?;
    let mut picked = 0;
    // A few rounds: an option can lead to more dialogue with its own options.
    for round in 0..4 {
        // Up to ~6 s of skip clicks (first round), less once something was already picked.
        let max_clicks = if round == 0 { 24 } else { 10 };
        let mut option_x = None;
        for _ in 0..max_clicks {
            if let Some(x) = ctx.grab(row).and_then(|f| last_option_x(&f)) {
                option_x = Some(x);
                break;
            }
            ctx.click_key("npc_dialogue_box")?;
            ctx.sleep_ms(250)?;
        }
        let Some(x) = option_x else {
            break;
        };
        // Let the buttons finish appearing, then re-read so a late extra option is not missed.
        ctx.sleep_ms(400)?;
        let x = ctx.grab(row).and_then(|f| last_option_x(&f)).unwrap_or(x);
        ctx.log(format!("{who}: picking the last dialogue option"));
        ctx.click_xy(x, row.y + row.h / 2)?;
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
