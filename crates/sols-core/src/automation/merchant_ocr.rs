//! Merchant detection from the chat box (OCR), read-only: no input is sent, so this runs on the
//! supervisor thread. Each merchant's arrival text is read through its own color mask
//! (J.JARAM `ocr_worker.py`): Jester purple, Mari white, Rin orange.
//!
//! An arrival line stays in the chat until enough newer messages push it out, which in a quiet
//! server can take much longer than the repeat filter on the Merchants page. So instead of
//! reporting every read that shows the line, [`ArrivalTracker`] counts each merchant's arrival
//! lines and reports a merchant only when the chat shows more of them than before.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::config::calibration::Rect;
use crate::data::merchants::{MERCHANTS, MerchantInfo};
use crate::platform::capture::{self, Frame};
use crate::platform::fuzzy;
use crate::platform::ocr::{OcrOptions, OcrService};

/// One read of the chat box.
pub struct ChatRead {
    /// Arrival lines of each merchant.
    pub counts: Vec<(&'static str, usize)>,
    /// The chat showed text at all (so a missing arrival line really scrolled away, rather than the
    /// chat being closed or covered).
    pub visible: bool,
    pub crop: Frame,
}

/// Read the chat region: how many arrival lines of each merchant it shows.
pub fn read(cfg: &Config, client: Rect, ocr: &OcrService) -> Option<ChatRead> {
    let region = cfg.calibration.region("chat_box_ocr_pos", client)?;
    let frame = capture::grab(region)?;
    let (counts, visible) = count_lines(&frame, ocr, cfg.merchants.ocr_threshold as f64);
    Some(ChatRead { counts, visible, crop: frame })
}

/// Each merchant's arrival lines in a picture of the chat, and whether it shows text at all. Something bright
/// behind the chat, such as snow, gets through the color mask and hides the line, but not in a read without the
/// mask. That one misses lines the mask finds, so the larger number counts.
fn count_lines(chat: &Frame, ocr: &OcrService, threshold: f64) -> (Vec<(&'static str, usize)>, bool) {
    let plain = ocr.read(chat, OcrOptions { scale: 2, color_mask: None }).unwrap_or_default();
    let counts = MERCHANTS
        .iter()
        .map(|m| {
            let opts = OcrOptions { scale: 2, color_mask: Some((m.chat_rgb, 60)) };
            let masked = ocr.read(chat, opts).unwrap_or_default();
            (m.name, count_arrivals(&masked, m, threshold).max(count_arrivals(&plain, m, threshold)))
        })
        .collect();
    let visible = plain.lines().filter(|l| l.chars().filter(|c| c.is_alphabetic()).count() >= 3).count() >= 2;
    (counts, visible)
}

/// How well `text` reads as `m`'s arrival line, compared with the other merchants' lines (Mari's
/// "...arrived on the island..." and Rin's "...arrived on the island!!" are close).
fn arrival_score(text: &str, m: &MerchantInfo) -> Option<f64> {
    let own = fuzzy::best_line_score(text, m.chat_text, 1);
    let other = MERCHANTS
        .iter()
        .filter(|o| o.name != m.name)
        .map(|o| fuzzy::best_line_score(text, o.chat_text, 1))
        .fold(0.0f64, f64::max);
    (own >= other).then_some(own)
}

/// Arrival lines of merchant `m` in an OCR'd chat (a line may wrap onto the next one).
pub fn count_arrivals(text: &str, m: &MerchantInfo, threshold: f64) -> usize {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (mut i, mut n) = (0, 0);
    while i < lines.len() {
        let matched = (1..=2)
            .take_while(|len| i + len <= lines.len())
            .find(|&len| arrival_score(&lines[i..i + len].join(" "), m).is_some_and(|s| s >= threshold));
        match matched {
            Some(len) => {
                n += 1;
                i += len;
            }
            None => i += 1,
        }
    }
    n
}

/// Reads in a row (with the chat showing text) that must show fewer arrival lines before the
/// tracker believes one scrolled away, and how long they have to go on. A few reads missing a line are the
/// background, not a scroll. Believing it late costs nothing: the next merchant's line comes on top of the old
/// one, or long after it.
const SCROLLED_READS: u32 = 3;
const SCROLLED_AFTER: Duration = Duration::from_secs(120);

/// Tells a merchant's new arrival line from one that is still in the chat.
#[derive(Default)]
pub struct ArrivalTracker {
    /// Arrival lines per merchant the chat is known to show.
    shown: HashMap<&'static str, usize>,
    /// Reads in a row that showed fewer, and when the first one was.
    fewer: HashMap<&'static str, (u32, Instant)>,
    seeded: bool,
}

impl ArrivalTracker {
    /// Forget everything; the next read only takes note of the lines already in the chat
    /// (when the macro starts, an old arrival line is not a new merchant).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Take in one read; returns the merchants that just arrived.
    pub fn update(&mut self, counts: &[(&'static str, usize)], visible: bool, now: Instant) -> Vec<&'static str> {
        let mut arrived = Vec::new();
        for &(name, n) in counts {
            let shown = self.shown.entry(name).or_insert(0);
            if n > *shown {
                if self.seeded {
                    arrived.push(name);
                }
                *shown = n;
                self.fewer.remove(name);
            } else if n == *shown {
                self.fewer.remove(name);
            } else if visible {
                let (reads, since) = self.fewer.entry(name).or_insert((0, now));
                *reads += 1;
                if *reads >= SCROLLED_READS && now.duration_since(*since) >= SCROLLED_AFTER {
                    *shown = n;
                    self.fewer.remove(name);
                }
            }
        }
        self.seeded = true;
        arrived
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::merchants::lookup;

    #[test]
    fn counts_arrival_lines() {
        let mari = lookup("Mari").unwrap();
        let chat = "[Tip]: If you found an issue, please join our community\nserver and let the devs know it.\n\
                    [Merchant]: Mari has arrived on the island...\n[Windy]: A refreshing and cool wind\n\
                    [Merchant]: Mari has arrived\non the island...";
        assert_eq!(count_arrivals(chat, mari, 0.8), 2);
        assert_eq!(count_arrivals("[Tip]: There is a Black Merchant that appears", mari, 0.8), 0);
        assert_eq!(count_arrivals("[Merchant]: Mori hos orrived on the islond...", mari, 0.8), 1);
        let rin = lookup("Rin").unwrap();
        assert_eq!(count_arrivals("[Merchant]: Rin has arrived on the island!!", rin, 0.8), 1);
        assert_eq!(count_arrivals("[Merchant]: Rin has arrived on the island!!", mari, 0.8), 0);
    }

    /// Reads every 10 seconds, like the supervisor's.
    #[derive(Default)]
    struct Chat {
        tracker: ArrivalTracker,
        reads: u64,
        start: Option<Instant>,
    }

    impl Chat {
        fn read(&mut self, counts: &[(&'static str, usize)], visible: bool) -> Vec<&'static str> {
            self.reads += 1;
            let now = *self.start.get_or_insert_with(Instant::now) + Duration::from_secs(self.reads * 10);
            self.tracker.update(counts, visible, now)
        }
    }

    /// The live logs of 2026-11-08 had Mari "arrive" at 04:56, 05:06, 05:25, 05:36 and 05:48: one
    /// chat line read again each time the 10-minute repeat filter ran out.
    #[test]
    fn a_line_still_in_the_chat_is_not_a_new_arrival() {
        let mut t = Chat::default();
        assert!(t.read(&[("Mari", 0), ("Jester", 0)], true).is_empty());
        assert_eq!(t.read(&[("Mari", 1), ("Jester", 0)], true), ["Mari"]);
        for _ in 0..200 {
            assert!(t.read(&[("Mari", 1), ("Jester", 0)], true).is_empty());
        }
        // OCR missing it now and then, or the chat closed for a while: still the same line.
        assert!(t.read(&[("Mari", 0)], true).is_empty());
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        for _ in 0..20 {
            assert!(t.read(&[("Mari", 0)], false).is_empty());
        }
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        // Snow behind the chat hides it for almost two minutes.
        for _ in 0..12 {
            assert!(t.read(&[("Mari", 0)], true).is_empty());
        }
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        // The next Mari while the old line is still there: two lines.
        assert_eq!(t.read(&[("Mari", 2)], true), ["Mari"]);
        // Both scroll away; a later arrival is new again.
        for _ in 0..13 {
            assert!(t.read(&[("Mari", 0)], true).is_empty());
        }
        assert_eq!(t.read(&[("Mari", 1)], true), ["Mari"]);
    }

    /// Counts on a real screenshot (1920x1080, Roblox windowed, chat open, one line of Mari's), with the preset's
    /// chat region: `CHAT_SHOT=path cargo test -- --ignored chat_screenshot --nocapture`.
    #[test]
    #[ignore]
    fn chat_screenshot() {
        let Ok(path) = std::env::var("CHAT_SHOT") else { return };
        let shot = crate::platform::capture::frame_from_png(&std::fs::read(path).unwrap(), (0, 0)).unwrap();
        let v = crate::config::calibration::PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == "chat_box_ocr_pos");
        let v = v.unwrap().1;
        // The preset counts from the monitor's corner, a screenshot from the game's.
        let y = if shot.height() < 1080 { v[1] - 23 } else { v[1] };
        let frame = shot.crop(Rect::new(v[0], y, v[2], v[3])).unwrap();
        let ocr = OcrService::start();
        std::thread::sleep(Duration::from_secs(2));
        for m in MERCHANTS {
            let text = ocr.read(&frame, OcrOptions { scale: 2, color_mask: Some((m.chat_rgb, 60)) }).unwrap();
            println!("{}: {} line(s) in {text:?}", m.name, count_arrivals(&text, m, 0.8));
        }
        let (counts, visible) = count_lines(&frame, &ocr, 0.8);
        println!("{counts:?}");
        assert!(visible);
        assert!(counts.contains(&("Mari", 1)));
    }

    #[test]
    fn lines_already_in_the_chat_at_start_are_not_reported() {
        let mut t = Chat::default();
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        t.tracker.reset();
        assert!(t.read(&[("Mari", 1)], true).is_empty());
        assert_eq!(t.read(&[("Jester", 1)], true), ["Jester"]);
    }
}
