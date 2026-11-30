//! NPC dialogue: click through the text, then pick the LAST option button, however many options
//! the NPC shows (e.g. Jake: "[ Open ]  Who are you?  [ Leave ]" plus any quest option).

use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;

use super::ctx::{Ctx, Step, fail};

/// Two colors differ when a channel is at least this far apart.
const DIFFERENT: i32 = 24;
/// A column counts as a button side when this share of its pixels is the outline (one color
/// down the column, unlike the pixels 2 px to the side). Outlines reach ~0.88 of the row; letters
/// and the world behind stay below ~0.8.
const MIN_SIDE: f32 = 0.6;
/// How far (px) a found side may be from where the even layout puts it.
const SIDE_TOLERANCE: i32 = 6;

fn diff(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).max().unwrap_or(0)
}

/// How much frame-local column `lx` looks like a button's side outline: the share of rows where
/// the pixel has the column's usual color and differs from a pixel 2 px left or right of it.
fn side_score(f: &Frame, lx: i32) -> f32 {
    let h = f.height();
    let col: Vec<[u8; 3]> = (0..h).filter_map(|y| f.local(lx, y)).collect();
    if col.is_empty() {
        return 0.0;
    }
    let mut med = [0u8; 3];
    for (c, m) in med.iter_mut().enumerate() {
        let mut v: Vec<u8> = col.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        *m = v[v.len() / 2];
    }
    let n = (0..h)
        .filter(|&y| {
            let Some(c) = f.local(lx, y) else { return false };
            let stands_out = |dx: i32| f.local(lx + dx, y).is_some_and(|o| diff(c, o) >= DIFFERENT);
            diff(c, med) <= DIFFERENT && (stands_out(-2) || stands_out(2))
        })
        .count();
    n as f32 / h as f32
}

/// Frame-local x of every column that looks like a button side, neighbors merged into one.
fn sides(f: &Frame) -> Vec<i32> {
    let scores: Vec<f32> = (0..f.width()).map(|x| side_score(f, x)).collect();
    let best = scores.iter().copied().fold(0.0f32, f32::max);
    if best < MIN_SIDE {
        return Vec::new();
    }
    let min = (best * 0.88).max(MIN_SIDE);
    let mut out: Vec<(i32, f32)> = Vec::new();
    let mut last = i32::MIN;
    for (x, &sc) in scores.iter().enumerate() {
        let x = x as i32;
        if sc < min {
            continue;
        }
        match out.last_mut() {
            Some(o) if x - last <= 4 => {
                if sc > o.1 {
                    *o = (x, sc);
                }
            }
            _ => out.push((x, sc)),
        }
        last = x;
    }
    out.into_iter().map(|(x, _)| x).collect()
}

/// The buttons that `sides` (sorted) are the outlines of. The game spreads its N option buttons
/// evenly over a fixed row: all the same width, the same gap between them, the first starting at
/// the left-most side and the last ending at the right-most. The largest N whose sides were
/// (nearly) all found wins; extra sides (a letter that happened to look like one) don't matter.
/// The buttons always fill the row, so sides spanning less of `row_w` are something else.
fn fit_layout(sides: &[i32], row_w: i32) -> Vec<(i32, i32)> {
    let (Some(&l), Some(&r)) = (sides.first(), sides.last()) else { return Vec::new() };
    if r - l < row_w * 3 / 4 {
        return Vec::new();
    }
    let near = |x: f32| sides.iter().any(|&s| (s as f32 - x).abs() <= SIDE_TOLERANCE as f32);
    for n in (2..=6).rev() {
        // One side may be missed (washed out by the world behind it) when there are many.
        let may_miss = if n >= 3 { 1 } else { 0 };
        for &first_end in &sides[1..] {
            let w = (first_end - l) as f32;
            let gap = ((r - l) as f32 - n as f32 * w) / (n - 1) as f32;
            if w < 40.0 || gap < 5.0 || gap > w {
                continue;
            }
            let buttons: Vec<(f32, f32)> = (0..n)
                .map(|i| {
                    let s = l as f32 + i as f32 * (w + gap);
                    (s, s + w)
                })
                .collect();
            let missed = buttons.iter().flat_map(|&(s, e)| [s, e]).filter(|&x| !near(x)).count();
            if missed <= may_miss {
                return buttons.into_iter().map(|(s, e)| (s.round() as i32, e.round() as i32)).collect();
            }
        }
    }
    // One button across the whole row (e.g. Lime's "...").
    vec![(l, r)]
}

/// Screen x of the center of the right-most option button in the options-row frame, if any
/// buttons are showing.
pub fn last_option_x(f: &Frame) -> Option<i32> {
    option_buttons(f).last().map(|(s, e)| (s + e) / 2)
}

/// Screen x ranges (left, right) of every option button in the options-row frame, left to right.
/// Found from the buttons' thin side outlines, which stay one color from top to bottom whatever is
/// behind them; the world, the "Player will automatically rejoin." text and the letters don't.
/// (Bright scenery behind the row used to merge all the buttons into one.)
pub fn option_buttons(f: &Frame) -> Vec<(i32, i32)> {
    fit_layout(&sides(f), f.width()).into_iter().map(|(s, e)| (f.rect.x + s, f.rect.x + e)).collect()
}

/// Whether an NPC conversation is showing its option buttons (no clicks).
pub fn is_open(ctx: &mut Ctx) -> bool {
    if !ctx.has_key("npc_dialogue_options_region") || !ctx.has_key("npc_dialogue_box") {
        return false;
    }
    let Ok(row) = ctx.region("npc_dialogue_options_region") else { return false };
    ctx.grab(row).is_some_and(|f| !option_buttons(&f).is_empty())
}

/// End a conversation left open (a stopped or failed visit, a stray E): if option buttons are
/// showing, pick Leave. Does nothing when no dialogue is open. Returns whether one was open.
pub fn close_if_open(ctx: &mut Ctx, who: &str) -> Step<bool> {
    let mut was_open = false;
    for _ in 0..3 {
        if !is_open(ctx) {
            break;
        }
        was_open = true;
        leave(ctx, who)?;
    }
    Ok(was_open)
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

    /// The Jester's dialogue in the live game (2026-11-29) over bright sand, which used to merge
    /// all four buttons into one (its middle is "Who are you?"). Monitor coordinates, as the
    /// preset's: the crop starts at (540, 653).
    #[test]
    fn splits_jesters_four_options_over_bright_ground() {
        let shot = crate::platform::capture::frame_from_png(
            include_bytes!("../../tests/fixtures/merchant/jester_dialogue.png"),
            (540, 653),
        )
        .unwrap();
        let row = shot.crop(Rect::new(540, 880, 840, 48)).unwrap();
        let centers: Vec<i32> = option_buttons(&row).iter().map(|(s, e)| (s + e) / 2).collect();
        assert_eq!(centers.len(), 4, "{:?}", option_buttons(&row));
        for (got, want) in centers.iter().zip([637, 852, 1067, 1282]) {
            assert!((got - want).abs() <= 6, "{centers:?}");
        }
    }

    /// Lime's single "..." button spans the whole row.
    #[test]
    fn one_wide_button() {
        let f = frame(840, 48, |x, y| {
            let side = (x == 3 || x == 836) && (4..=44).contains(&y);
            let top = (y == 4 || y == 44) && (3..=836).contains(&x);
            if side || top { [200, 200, 200] } else { [20, 20, 30] }
        });
        let b = option_buttons(&f);
        assert!(b.len() == 1 && (b[0].0 - 1003).abs() <= 3 && (b[0].1 - 1836).abs() <= 3, "{b:?}");
        // Two sides close together (letters) are not a button row.
        let g = frame(840, 48, |x, _| if x == 300 || x == 420 { [200, 200, 200] } else { [20, 20, 30] });
        assert!(option_buttons(&g).is_empty());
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
