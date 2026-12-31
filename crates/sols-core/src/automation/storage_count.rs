//! How full the Aura Storage is. The name of its first tab says it: "Regular [ 531 / 537 ]".
//!
//! The macro looks whenever it has the storage open anyway, and tells the user when it's nearly full. A full
//! storage stops the rolling: the game then asks "Equip or Delete?" (see [`roll_question`](super::roll_question)).

use chrono::{Local, NaiveDate};

use crate::discord::messages::STATUS_YELLOW;
use crate::platform::capture::Frame;

use super::ctx::{Ctx, Step};
use super::game_digits::{self, Ink};

const TABS: &str = "aura_tabs_ocr_region";

/// The auras in the storage and the slots it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub used: u64,
    pub total: u64,
}

impl Count {
    pub fn full(self) -> bool {
        self.used >= self.total
    }

    fn nearly_full(self) -> bool {
        self.used * 100 >= self.total * 95
    }
}

/// The count in a picture of the tab names.
fn read(tabs: &Frame) -> Option<Count> {
    let (used, total) = game_digits::read_fraction(tabs, Ink::White)?;
    // Anything else is a misread. It isn't known whether the game ever goes over the limit.
    (total >= 10 && used <= total * 3 / 2).then_some(Count { used, total })
}

/// The count in the open Aura Storage, once two looks in a row agree on it: the window may still be fading in.
pub(super) fn look(ctx: &mut Ctx) -> Step<Option<Count>> {
    if !ctx.has_key(TABS) {
        return Ok(None);
    }
    let r = ctx.region(TABS)?;
    let mut last = None;
    for _ in 0..3 {
        let now = ctx.grab(r).and_then(|f| read(&f));
        if now.is_some() && now == last {
            return Ok(now);
        }
        last = now;
        ctx.sleep_ms(100)?;
    }
    Ok(None)
}

/// What was last told about the storage: the day, and whether it was full.
pub type Told = Option<(NaiveDate, bool)>;

/// Whether there's something to tell: once a day while it's nearly full, and once more when it's full.
fn news(count: Count, told: Told, today: NaiveDate) -> bool {
    count.nearly_full() && !told.is_some_and(|(day, full)| day == today && (full || !count.full()))
}

/// Look at the count of the open Aura Storage, and tell the user when it's (nearly) full.
pub(super) fn note(ctx: &mut Ctx) -> Step {
    let Some(count) = look(ctx)? else { return Ok(()) };
    let today = Local::now().date_naive();
    if !news(count, ctx.shared.state.read().storage_told, today) {
        return Ok(());
    }
    ctx.shared.state.write().storage_told = Some((today, count.full()));
    let (title, text) = message(count);
    ctx.warn(text.as_str());
    ctx.webhook_status(title, &text, STATUS_YELLOW, false);
    Ok(())
}

fn message(count: Count) -> (&'static str, String) {
    let Count { used, total } = count;
    let what_then = "the game rolls nothing more until you answer \"Equip or Delete?\" for the aura it rolled";
    if count.full() {
        let text = format!(
            "The Aura Storage is full ({used} of {total}). From now on, {what_then}. Delete some auras or buy storage upgrades."
        );
        ("Aura Storage full", text)
    } else {
        let text = format!("The Aura Storage is nearly full ({used} of {total}). When it's full, {what_then}.");
        ("Aura Storage nearly full", text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::{PRESET_WINDOWED_1080, Rect};
    use crate::platform::capture::frame_from_png;

    #[test]
    fn reads_the_count_from_the_tab_name() {
        let tabs = PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == TABS).unwrap().1;
        let tabs = Rect::new(tabs[0], tabs[1], tabs[2], tabs[3]);
        for (png, used) in [
            (include_bytes!("../../tests/fixtures/aura/tabs_full.png").as_slice(), 537),
            (include_bytes!("../../tests/fixtures/aura/tabs_nearly_full.png").as_slice(), 531),
        ] {
            let f = frame_from_png(png, (780, 310)).unwrap();
            assert_eq!(read(&f.crop(tabs).unwrap()), Some(Count { used, total: 537 }));
            // The name of the other tab has no count.
            assert_eq!(read(&f.crop(Rect::new(1110, tabs.y, 290, tabs.h)).unwrap()), None);
        }
    }

    #[test]
    fn tells_once_a_day_and_again_when_full() {
        let count = |used| Count { used, total: 537 };
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        assert!(!news(count(510), None, day(1)));
        assert!(news(count(511), None, day(1)));
        assert!(!news(count(530), Some((day(1), false)), day(1)));
        assert!(news(count(537), Some((day(1), false)), day(1)));
        // Around the limit, it isn't told again and again.
        assert!(!news(count(536), Some((day(1), true)), day(1)));
        assert!(!news(count(537), Some((day(1), true)), day(1)));
        assert!(news(count(536), Some((day(1), true)), day(2)));
    }
}
