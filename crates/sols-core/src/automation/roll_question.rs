//! The game's own question after a roll: "Equip" (blue) or "Delete" (red). It asks when the Aura Storage is
//! full, and nothing is rolled until somebody answers. The macro never does: it tells the user, once per
//! question. Its two buttons are where an NPC's options are, and a click on "Delete" loses the aura.
//! "Equip" opens a second prompt, "Storage Full: This will remove (the equipped aura). Are you sure?",
//! whose own "Equip" button is right on top of the Fish button. So [`dialogue`](super::dialogue) doesn't
//! take the question for a conversation, and [`Ctx::click_xy`] doesn't click on any of these buttons.
//!
//! A conversation opened meanwhile is drawn in front of the question, which is dimmed then and not seen
//! here. Its options can be clicked, but where the question's buttons are behind them, those take the
//! click (see [`dialogue::click_option`](super::dialogue::click_option)).

use std::time::{Duration, Instant};

use crate::config::Calibration;
use crate::config::calibration::Rect;
use crate::platform::capture::{self, Frame};

use super::ctx::Ctx;
use super::dialogue::diff;

/// The buttons' outlines and labels.
const EQUIP_BLUE: [u8; 3] = [95, 160, 255];
const DELETE_RED: [u8; 3] = [255, 85, 85];
/// The same for the "Storage Full" prompt.
const PROMPT_EQUIP_GREEN: [u8; 3] = [145, 252, 152];
const PROMPT_CANCEL_BLUE: [u8; 3] = [112, 176, 255];
/// How far a pixel may be from these colors. The dimmed question behind a conversation is farther off.
const TOLERANCE: i32 = 45;

/// How long the question has to be open before the user is told: who is at the PC answers it sooner.
const TELL_AFTER: Duration = Duration::from_secs(10);
/// How long it has to be gone before another one counts as a new question.
const GONE_AFTER: Duration = Duration::from_secs(5);

/// Whether the left half of `f` shows a button of one color and the right half one of the other. Each is
/// between a quarter and 9/20 as wide as `f`.
fn two_buttons(f: &Frame, colors: [[u8; 3]; 2]) -> bool {
    let (w, h) = (f.width(), f.height());
    // The columns with several pixels of this color between `from` and `to`: how many such pixels there
    // are, and how far they reach.
    let button = |color: [u8; 3], from: i32, to: i32| {
        let (mut pixels, mut left, mut right) = (0, i32::MAX, i32::MIN);
        for x in from..to {
            let n = (0..h).filter(|&y| f.local(x, y).is_some_and(|p| diff(p, color) <= TOLERANCE)).count();
            if n >= 3 {
                pixels += n;
                left = left.min(x);
                right = right.max(x);
            }
        }
        let wide = right.saturating_sub(left);
        pixels * 200 >= (w * h) as usize && (w / 4..=w * 9 / 20).contains(&wide)
    };
    button(colors[0], 0, w / 2) && button(colors[1], w / 2, w)
}

/// Whether the question is on the options row. Unlike an NPC's options, its buttons don't fill the row,
/// and there's no text box above them.
pub fn on_row(row: &Frame) -> bool {
    two_buttons(row, [EQUIP_BLUE, DELETE_RED])
}

/// The "Storage Full" prompt above the question, and in it the part with its two buttons.
fn prompt(row: Rect) -> (Rect, Rect) {
    let (w, h) = (row.w as f32, row.h as f32);
    let rect = |x: f32, y: f32, to_x: f32, to_y: f32| {
        Rect::new(row.x + (x * w) as i32, row.y + (y * h) as i32, ((to_x - x) * w) as i32, ((to_y - y) * h) as i32)
    };
    (rect(0.27, -4.3, 0.73, -0.9), rect(0.27, -2.1, 0.73, -1.1))
}

fn is_prompt(buttons: &Frame) -> bool {
    two_buttons(buttons, [PROMPT_EQUIP_GREEN, PROMPT_CANCEL_BLUE])
}

/// Whether the "Storage Full" prompt is open. It covers the Fish button.
pub(super) fn prompt_open(ctx: &mut Ctx) -> bool {
    let Ok(row) = ctx.region("npc_dialogue_options_region") else { return false };
    ctx.grab(row).is_some_and(|f| on_row(&f)) && ctx.grab(prompt(row).1).is_some_and(|f| is_prompt(&f))
}

/// Whether the question is open in a window with this client area. `None` when the options row isn't
/// calibrated or can't be captured.
pub fn shown(cal: &Calibration, client: Rect) -> Option<bool> {
    let row = cal.region("npc_dialogue_options_region", client)?;
    capture::grab(row).map(|f| on_row(&f))
}

/// Whether a click here would answer the question.
pub(super) fn is_at(ctx: &mut Ctx, x: i32, y: i32) -> bool {
    let Ok(row) = ctx.region("npc_dialogue_options_region") else { return false };
    // The buttons are a little higher than the row.
    let buttons = Rect::new(row.x, row.y - row.h / 2, row.w, row.h * 3 / 2);
    if buttons.contains(x, y) {
        ctx.grab(row).is_some_and(|f| on_row(&f))
    } else {
        prompt(row).0.contains(x, y) && prompt_open(ctx)
    }
}

/// Tells when the user has to hear about a question.
#[derive(Default)]
pub struct Watch {
    since: Option<Instant>,
    gone: Option<Instant>,
    told: bool,
}

impl Watch {
    /// `shown`: whether the question is on screen, `None` when something may be in front of it. True once
    /// for every question.
    pub fn update(&mut self, shown: Option<bool>, now: Instant) -> bool {
        match shown {
            Some(true) => {
                self.gone = None;
                let since = *self.since.get_or_insert(now);
                if !self.told && now.duration_since(since) >= TELL_AFTER {
                    self.told = true;
                    return true;
                }
            }
            Some(false) => {
                let gone = *self.gone.get_or_insert(now);
                if now.duration_since(gone) >= GONE_AFTER {
                    *self = Self::default();
                }
            }
            None => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preset's options row, on fixtures that start at monitor (540, 653).
    const ROW: Rect = Rect { x: 540, y: 880, w: 840, h: 48 };

    fn fixture(png: &[u8]) -> Frame {
        capture::frame_from_png(png, (540, 653)).unwrap()
    }

    /// The prompt after "Equip", over the Fishing dialog. The Fish button is under its own Equip button.
    #[test]
    fn the_storage_full_prompt() {
        let shot = fixture(include_bytes!("../../tests/fixtures/dialogue/storage_full_prompt.png"));
        assert!(on_row(&shot.crop(ROW).unwrap()));
        let (all, buttons) = prompt(ROW);
        assert!(is_prompt(&shot.crop(buttons).unwrap()));
        // The Fish button, and what's clicked first at Captain Flarg.
        assert!(all.contains(846, 800) && all.contains(795, 809));
        // The question alone, and a conversation in front of both.
        for png in [
            include_bytes!("../../tests/fixtures/dialogue/equip_or_delete.png").as_slice(),
            include_bytes!("../../tests/fixtures/dialogue/equip_or_delete_stella.png").as_slice(),
            include_bytes!("../../tests/fixtures/dialogue/mari_over_question.png").as_slice(),
            include_bytes!("../../tests/fixtures/merchant/flarg_talking.png").as_slice(),
        ] {
            assert!(!is_prompt(&fixture(png).crop(buttons).unwrap()));
        }
    }

    /// No NPC's options are taken for the question.
    #[test]
    fn npc_options_are_something_else() {
        for (png, top) in [
            (include_bytes!("../../tests/fixtures/merchant/mari_dialogue.png").as_slice(), 655),
            (include_bytes!("../../tests/fixtures/merchant/jester_dialogue.png").as_slice(), 653),
            (include_bytes!("../../tests/fixtures/merchant/jester_dialogue_red.png").as_slice(), 653),
            (include_bytes!("../../tests/fixtures/merchant/flarg_talking.png").as_slice(), 653),
            (include_bytes!("../../tests/fixtures/merchant/dialogue_sliding_in.png").as_slice(), 653),
            // With the question behind it.
            (include_bytes!("../../tests/fixtures/dialogue/mari_over_question.png").as_slice(), 653),
            (include_bytes!("../../tests/fixtures/dialogue/jester_over_question.png").as_slice(), 653),
        ] {
            let shot = capture::frame_from_png(png, (540, top)).unwrap();
            assert!(!on_row(&shot.crop(ROW).unwrap()));
        }
    }

    #[test]
    fn the_user_is_told_once_per_question() {
        let mut watch = Watch::default();
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        assert!(!watch.update(Some(true), at(0)));
        assert!(!watch.update(Some(true), at(6)));
        assert!(watch.update(Some(true), at(12)));
        assert!(!watch.update(Some(true), at(18)));
        // A window in front of it, or a look that missed it, doesn't make it a new one.
        assert!(!watch.update(None, at(24)));
        assert!(!watch.update(Some(false), at(300)));
        assert!(!watch.update(Some(true), at(303)));
        assert!(!watch.update(Some(true), at(330)));
        // Answered, and then the next one.
        assert!(!watch.update(Some(false), at(340)));
        assert!(!watch.update(Some(false), at(346)));
        assert!(!watch.update(Some(true), at(360)));
        assert!(watch.update(Some(true), at(372)));
        // One that was answered right away.
        let mut quick = Watch::default();
        assert!(!quick.update(Some(true), at(0)));
        assert!(!quick.update(Some(false), at(3)));
        assert!(!quick.update(Some(false), at(9)));
        assert!(!quick.update(Some(true), at(12)));
    }
}
