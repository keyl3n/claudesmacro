//! NPC dialogue: click through the text, then pick the LAST option button, however many options
//! the NPC shows (e.g. Jake: "[ Open ]  Who are you?  [ Leave ]" plus any quest option).

use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::{OcrOptions, OcrService};

use super::ctx::{Ctx, Step, fail};
use super::roll_question;

/// Two colors differ when a channel is at least this far apart.
const DIFFERENT: i32 = 24;
/// A column counts as a button side when this share of its pixels is the outline (one color
/// down the column, unlike the pixels 2 px to the side). Outlines reach ~0.88 of the row, or ~0.7
/// where the world behind changes color halfway down; letters and the world behind stay below ~0.8.
const MIN_SIDE: f32 = 0.6;
/// How far (px) a found side may be from where the even layout puts it.
const SIDE_TOLERANCE: i32 = 6;
/// How many times [`leave`] picks an option before giving up: some NPCs have several lines, each
/// with its own "..." button, before the conversation is over.
const LEAVE_ROUNDS: u32 = 8;

/// What an NPC conversation shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialogue {
    Closed,
    /// The text box without option buttons: the NPC is still talking. Also while the box slides in.
    Talking,
    /// The option buttons (screen x ranges, left to right).
    Options(Vec<(i32, i32)>),
}

pub(super) fn diff(a: [u8; 3], b: [u8; 3]) -> i32 {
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

/// Frame-local x of every column that looks like a button side, neighbors merged into one: the
/// clear ones (about as good as the best one), then all of them, faint ones included.
fn sides(f: &Frame) -> (Vec<i32>, Vec<i32>) {
    let scores: Vec<f32> = (0..f.width()).map(|x| side_score(f, x)).collect();
    let best = scores.iter().copied().fold(0.0f32, f32::max);
    (columns(&scores, (best * 0.88).max(MIN_SIDE)), columns(&scores, MIN_SIDE))
}

/// The columns scoring at least `min`, neighbors merged into the best of them.
fn columns(scores: &[f32], min: f32) -> Vec<i32> {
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

/// The buttons that `sides` (sorted) are the outlines of; `all` has the faint sides too, which
/// count only where a layout expects one. The game spreads its N option buttons
/// evenly over a fixed row: all the same width, the same gap between them, the first starting at
/// the left-most side and the last ending at the right-most. The largest N whose sides were
/// (nearly) all found wins; extra sides (a letter that happened to look like one) don't matter.
/// The buttons always fill the row, so sides spanning less of `row_w` are something else.
fn fit_layout(sides: &[i32], all: &[i32], row_w: i32) -> Vec<(i32, i32)> {
    let (Some(&l), Some(&r)) = (sides.first(), sides.last()) else { return Vec::new() };
    if r - l < row_w * 3 / 4 {
        return Vec::new();
    }
    let near = |x: f32| all.iter().any(|&s| (s as f32 - x).abs() <= SIDE_TOLERANCE as f32);
    for n in (2..=6).rev() {
        // One side may be missed (washed out by the world behind it) when there are many.
        let may_miss = if n >= 3 { 1 } else { 0 };
        // As wide as the first button, or as the last one if a side of the first is the one that's missed.
        let widths = all.iter().filter(|&&s| s > l).map(|s| s - l).chain(all.iter().filter(|&&s| s < r).map(|s| r - s));
        for w in widths.map(|w| w as f32) {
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
    let (clear, all) = sides(f);
    fit_layout(&clear, &all, f.width()).into_iter().map(|(s, e)| (f.rect.x + s, f.rect.x + e)).collect()
}

/// Whether `f`, a strip through the middle of the text box as wide as the options row, shows the
/// box: its outline runs down both ends of the strip.
fn box_shown(f: &Frame) -> bool {
    let (s, near) = (sides(f).1, f.width() / 16);
    matches!((s.first(), s.last()), (Some(&l), Some(&r)) if l <= near && r >= f.width() - 1 - near)
}

/// What the options row and the strip through the text box show together. Buttons without a text box
/// aren't an NPC's: the game asks its own questions in the same place (see [`roll_question`]).
fn read(row: Option<&Frame>, text_box: Option<&Frame>) -> Dialogue {
    if text_box.is_some_and(box_shown) {
        let buttons = row.filter(|r| !roll_question::on_row(r)).map(option_buttons).unwrap_or_default();
        if buttons.is_empty() { Dialogue::Talking } else { Dialogue::Options(buttons) }
    } else if row.is_some_and(box_shown) && row.is_some_and(|r| option_buttons(r).len() == 1) {
        // Not a wide button but the text box, which slides up through the options row when it opens.
        Dialogue::Talking
    } else {
        Dialogue::Closed
    }
}

/// The strip of the text box that [`box_shown`] looks at: `row`'s width, around the "click to
/// skip" point.
fn box_strip(row: Rect, box_y: i32) -> Rect {
    Rect::new(row.x, box_y - row.h / 2, row.w, row.h)
}

/// Look for an NPC conversation (no clicks). `Closed` when the dialogue isn't calibrated.
/// The text box slides up through the options row when it opens, where its sides look like one
/// wide button for a moment: only [`wait_options`] returns buttons that are safe to click.
pub fn look(ctx: &mut Ctx) -> Dialogue {
    if !ctx.has_key("npc_dialogue_options_region") || !ctx.has_key("npc_dialogue_box") {
        return Dialogue::Closed;
    }
    let (Ok(row), Ok((_, box_y))) = (ctx.region("npc_dialogue_options_region"), ctx.point("npc_dialogue_box")) else {
        return Dialogue::Closed;
    };
    let (row, text_box) = (ctx.grab(row), ctx.grab(box_strip(row, box_y)));
    read(row.as_ref(), text_box.as_ref())
}

/// Whether an NPC conversation is on screen, with or without option buttons (no clicks).
pub fn is_open(ctx: &mut Ctx) -> bool {
    look(ctx) != Dialogue::Closed
}

/// End a conversation that a visit to `who` left open (it was stopped or failed). It stays through a
/// character reset and swallows clicks and keys until someone leaves it. Does nothing when no
/// conversation is open. Returns whether one was.
pub fn close_if_open(ctx: &mut Ctx, who: &str) -> Step<bool> {
    close(ctx, who, true)
}

/// [`close_if_open`] for whatever conversation there is (a stray E). Nobody knows what the last option
/// of an unknown NPC does, so this only clicks an option that reads like "Leave", or the only one.
pub fn sweep(ctx: &mut Ctx) -> Step<bool> {
    close(ctx, "an NPC", false)
}

fn close(ctx: &mut Ctx, who: &str, last_leaves: bool) -> Step<bool> {
    if !is_open(ctx) {
        return Ok(false);
    }
    // Something that isn't Roblox may be on screen there.
    ctx.focus()?;
    if !is_open(ctx) {
        return Ok(false);
    }
    end_conversation(ctx, who, last_leaves)?;
    Ok(true)
}

/// [`sweep`] for a conversation that may still be about to show up: E was pressed a moment ago, or a
/// shop was just closed. Looks for `ms`.
pub fn sweep_if_opens(ctx: &mut Ctx, ms: u64) -> Step<bool> {
    let end = Instant::now() + Duration::from_millis(ms);
    while !is_open(ctx) && Instant::now() < end {
        ctx.sleep_ms(100)?;
    }
    sweep(ctx)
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
    let mut without_box = 0;
    let mut question = false;
    for _ in 0..max_clicks {
        if let Dialogue::Options(_) = look(ctx) {
            // Let the buttons finish appearing, then re-read so a late extra option is not missed.
            ctx.sleep_ms(400)?;
            if let Dialogue::Options(buttons) = look(ctx) {
                return Ok(Some(buttons));
            }
            continue;
        }
        let seen = ctx.grab(row);
        question = seen.as_ref().is_some_and(roll_question::on_row);
        if !question {
            without_box += u32::from(seen.is_some_and(|f| option_buttons(&f).len() > 1));
            ctx.click_key("npc_dialogue_box")?;
        }
        ctx.sleep_ms(250)?;
    }
    if question {
        ctx.warn("No conversation opened in front of the game's Equip or Delete question");
    } else if without_box > 1 {
        ctx.warn(
            "There were option buttons, but no text box above them. If that was an NPC, set 'NPC dialogue box' on the \
             Calibration page to the middle of its text box",
        );
    }
    Ok(None)
}

/// The label on each option button ("Open", "Who are you?", "Leave"), read by OCR. Unreadable
/// labels come back empty.
pub fn option_labels(ctx: &mut Ctx, buttons: &[(i32, i32)]) -> Step<Vec<String>> {
    let row = ctx.region("npc_dialogue_options_region")?;
    let Some(f) = ctx.grab(row) else { return Ok(vec![String::new(); buttons.len()]) };
    Ok(read_labels(&ctx.shared.ocr, &f, buttons))
}

/// The colors of labels that OCR doesn't see on a bright background: red, green and gold.
const LABEL_COLORS: [[u8; 3]; 3] = [[255, 45, 45], [40, 255, 60], [255, 190, 50]];

fn read_labels(ocr: &OcrService, row: &Frame, buttons: &[(i32, i32)]) -> Vec<String> {
    let label = |&(s, e): &(i32, i32)| {
        // Inside the outline: the corner brackets would otherwise read as letters.
        let b = row.crop(Rect::new(s + 8, row.rect.y + 3, (e - s - 16).max(1), row.rect.h - 6))?;
        let plain = OcrOptions { scale: 2, color_mask: None };
        let colored = LABEL_COLORS.map(|c| OcrOptions { scale: 2, color_mask: Some((c, 70)) });
        std::iter::once(plain)
            .chain(colored)
            .filter_map(|o| Some(ocr.read(&b, o).ok()?.replace('\n', " ").trim().to_string()))
            .find(|t| t.chars().any(char::is_alphabetic))
    };
    buttons.iter().map(|b| label(b).unwrap_or_default()).collect()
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

/// Click option button `b` (an x range from [`option_buttons`]). Near its lower edge, because the upper part
/// may be in front of the game's Equip or Delete question, whose buttons then take the click.
pub fn click_option(ctx: &mut Ctx, b: (i32, i32)) -> Step {
    let row = ctx.region("npc_dialogue_options_region")?;
    ctx.click_xy((b.0 + b.1) / 2, row.y + row.h * 9 / 10)
}

/// End the conversation with `who`: click through to the options and pick Leave (or the last option when
/// the labels can't be read), until it's gone.
pub fn leave(ctx: &mut Ctx, who: &str) -> Step {
    end_conversation(ctx, who, true)
}

/// Which option ends a conversation (Fischl's is called "Nothing"). `last_leaves`: the last one is it when none reads like "Leave", which
/// only holds for an NPC the macro went to. A single option (often "...") only goes on.
fn leave_option(labels: &[String], last_leaves: bool) -> Option<usize> {
    pick_option(labels, &["Leave", "Goodbye", "Bye", "Nothing"])
        .or_else(|| (last_leaves || labels.len() == 1).then(|| labels.len().checked_sub(1)).flatten())
}

fn end_conversation(ctx: &mut Ctx, who: &str, last_leaves: bool) -> Step {
    for _ in 0..LEAVE_ROUNDS {
        let Some(buttons) = wait_options(ctx, 16)? else { break };
        let labels = option_labels(ctx, &buttons)?;
        let Some(i) = leave_option(&labels, last_leaves) else {
            let shot = ctx.save_shot("dialogue", "unknown");
            ctx.warn(format!(
                "A conversation is open, and none of its options reads like Leave: {labels:?}. It stays open.{shot}"
            ));
            return Ok(());
        };
        ctx.log(format!(
            "{who}: leaving the conversation ({})",
            if labels[i].is_empty() { "last option" } else { &labels[i] }
        ));
        click_option(ctx, buttons[i])?;
        ctx.sleep_ms(600)?;
        if !is_open(ctx) {
            return Ok(());
        }
    }
    if is_open(ctx) {
        ctx.warn(format!("{who}: the conversation is still open after trying to leave it"));
    }
    Ok(())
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

    /// A crop of the middle of the screen, starting at monitor (540, 653), read as the preset does.
    fn read_crop(png: &[u8]) -> Dialogue {
        let shot = crate::platform::capture::frame_from_png(png, (540, 653)).unwrap();
        let row = Rect::new(540, 880, 840, 48);
        read(shot.crop(row).as_ref(), shot.crop(box_strip(row, 760)).as_ref())
    }

    /// The Jester in the live game (2026-12-15) over black and red ground: two of the eight sides
    /// are faint, which used to make one wide button of the four. "Leave" was then clicked in the
    /// middle of the row and the conversation stayed open.
    #[test]
    fn splits_jesters_options_where_the_ground_changes_color() {
        let Dialogue::Options(b) = read_crop(include_bytes!("../../tests/fixtures/merchant/jester_dialogue_red.png"))
        else {
            panic!("no options")
        };
        let centers: Vec<i32> = b.iter().map(|(s, e)| (s + e) / 2).collect();
        assert_eq!(centers.len(), 4, "{b:?}");
        for (got, want) in centers.iter().zip([637, 852, 1067, 1282]) {
            assert!((got - want).abs() <= 6, "{centers:?}");
        }
    }

    /// Captain Flarg mid-sentence: the text box is up, the option buttons aren't yet.
    #[test]
    fn a_text_box_without_options_is_an_open_conversation() {
        assert_eq!(read_crop(include_bytes!("../../tests/fixtures/merchant/flarg_talking.png")), Dialogue::Talking);
        let empty = frame(840, 48, |_, _| [20, 40, 25]);
        assert_eq!(read(Some(&empty), Some(&empty)), Dialogue::Closed);
    }

    /// The text box on its way up: its sides cross the options row, so there is a conversation,
    /// but nothing to click yet ([`wait_options`] looks twice).
    #[test]
    fn the_text_box_sliding_in_is_an_open_conversation() {
        let seen = read_crop(include_bytes!("../../tests/fixtures/merchant/dialogue_sliding_in.png"));
        assert!(matches!(&seen, Dialogue::Options(b) if b.len() == 1), "{seen:?}");
        // A moment earlier it hasn't reached its place yet.
        let sides = frame(840, 48, |x, _| if x == 3 || x == 836 { [200, 200, 200] } else { [20, 20, 30] });
        let empty = frame(840, 48, |_, _| [20, 20, 30]);
        assert_eq!(read(Some(&sides), Some(&empty)), Dialogue::Talking);
    }

    /// The game's own question about a rolled aura, over dark ground and next to Stella. It isn't a
    /// conversation: its buttons were taken for an NPC's, and the last one is Delete.
    #[test]
    fn the_equip_or_delete_question_is_not_a_conversation() {
        for png in [
            include_bytes!("../../tests/fixtures/dialogue/equip_or_delete.png").as_slice(),
            include_bytes!("../../tests/fixtures/dialogue/equip_or_delete_stella.png").as_slice(),
        ] {
            assert_eq!(read_crop(png), Dialogue::Closed);
            let shot = crate::platform::capture::frame_from_png(png, (540, 653)).unwrap();
            let row = shot.crop(Rect::new(540, 880, 840, 48)).unwrap();
            assert_eq!(option_buttons(&row).len(), 2, "looks like two options");
            assert!(roll_question::on_row(&row));
            // Not even when a conversation is open behind it.
            let talking = crate::platform::capture::frame_from_png(
                include_bytes!("../../tests/fixtures/merchant/flarg_talking.png"),
                (540, 653),
            )
            .unwrap();
            let text_box = talking.crop(box_strip(row.rect, 760));
            assert_eq!(read(Some(&row), text_box.as_ref()), Dialogue::Talking);
        }
    }

    /// A conversation opens in front of that question, whose outlines then show between the options': Mari's
    /// three and the Jester's four were both taken for two wide ones.
    #[test]
    fn a_conversation_in_front_of_the_question() {
        for (png, want) in [
            (include_bytes!("../../tests/fixtures/dialogue/mari_over_question.png").as_slice(), vec![669, 960, 1251]),
            (
                include_bytes!("../../tests/fixtures/dialogue/jester_over_question.png").as_slice(),
                vec![637, 852, 1067, 1282],
            ),
        ] {
            let Dialogue::Options(b) = read_crop(png) else { panic!("no options") };
            let centers: Vec<i32> = b.iter().map(|(s, e)| (s + e) / 2).collect();
            assert_eq!(centers.len(), want.len(), "{b:?}");
            for (got, want) in centers.iter().zip(want) {
                assert!((got - want).abs() <= 6, "{centers:?}");
            }
        }
    }

    /// Sweeping up an unknown conversation never clicks an option it can't read, unless it's the only one.
    #[test]
    fn a_sweep_only_picks_leave() {
        let labels = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(leave_option(&labels(&["Open", "Leove", "Who ore you?"]), false), Some(1));
        assert_eq!(leave_option(&labels(&["Who are you?", "[ Shop ]", "[ Quests ]", "Nothing"]), false), Some(3));
        assert_eq!(leave_option(&labels(&["Equip", ""]), false), None);
        assert_eq!(leave_option(&labels(&["Equip", ""]), true), Some(1));
        assert_eq!(leave_option(&labels(&[""]), false), Some(0));
        assert_eq!(leave_option(&[], true), None);
    }

    /// Fischl over snow, and in front of another window. OCR sees nothing in the red label, so her conversation
    /// stayed open. Needs the system's OCR, so it isn't part of the normal test run.
    #[test]
    #[ignore]
    fn reads_fischls_colored_options() {
        let ocr = OcrService::start();
        std::thread::sleep(Duration::from_secs(2));
        for png in [
            &include_bytes!("../../tests/fixtures/dialogue/fischl.png")[..],
            include_bytes!("../../tests/fixtures/dialogue/fischl_over_window.png"),
        ] {
            let Dialogue::Options(buttons) = read_crop(png) else { panic!("no options") };
            assert_eq!(buttons.len(), 4, "{buttons:?}");
            let shot = crate::platform::capture::frame_from_png(png, (540, 653)).unwrap();
            let labels = read_labels(&ocr, &shot.crop(Rect::new(540, 880, 840, 48)).unwrap(), &buttons);
            println!("{labels:?}");
            assert_eq!(leave_option(&labels, false), Some(3), "{labels:?}");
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

    /// Prints what the detector sees in every full screenshot of a folder (monitor shots and
    /// shots of the game window): `DIALOGUE_SHOTS=dir cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn screenshot_folder() {
        let Ok(dir) = std::env::var("DIALOGUE_SHOTS") else { return };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "png")) {
            let Some(shot) = std::fs::read(path).ok().and_then(|b| {
                let top = if image::load_from_memory(&b).ok()?.height() < 1080 { 23 } else { 0 };
                crate::platform::capture::frame_from_png(&b, (0, top))
            }) else {
                continue;
            };
            let row = Rect::new(540, 880, 840, 48);
            let seen = read(shot.crop(row).as_ref(), shot.crop(box_strip(row, 760)).as_ref());
            let question = shot.crop(row).is_some_and(|r| roll_question::on_row(&r));
            let question = if question { " EQUIP OR DELETE" } else { "" };
            println!("{} {seen:?}{question}", path.file_name().unwrap().to_string_lossy());
        }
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
