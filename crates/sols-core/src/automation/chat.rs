//! Whether Roblox's chat is open. Merchants and Eden are announced in it, so with the chat closed neither of them
//! is ever noticed.
//!
//! Its text doesn't tell: Roblox fades it out when nobody has written for a while. The chat button at the top left
//! does. It's filled while the chat is open and only an outline while it's closed.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::config::calibration::{Calibration, Rect};
use crate::platform::capture::{self, Frame};

use super::ctx::{Ctx, Step};
use super::ui;

const BUTTON: &str = "chat_close_button";

/// Is the chat open, going by its button? `None` when the button isn't calibrated or isn't there.
pub fn is_open(cal: &Calibration, client: Rect) -> Option<bool> {
    let button = cal.point(BUTTON, client)?;
    icon_filled(&capture::grab(icon_rect(button))?)
}

/// The button's icon is about 22 x 18 px, and Roblox doesn't scale it with the window. The next buttons are 44 px
/// away.
fn icon_rect((x, y): (i32, i32)) -> Rect {
    Rect::new(x - 17, y - 15, 35, 31)
}

/// The white icon in this picture: its pixels, width and height. `None` when there is none, or a bright world
/// behind hidden buttons, which fills everything.
fn icon_size(f: &Frame) -> Option<(i32, i32, i32)> {
    let white = |x: i32, y: i32| f.local(x, y).is_some_and(|p| p.iter().all(|c| *c >= 190));
    let (mut n, mut left, mut right, mut top, mut bottom) = (0, i32::MAX, 0, i32::MAX, 0);
    for (x, y) in (0..f.height()).flat_map(|y| (0..f.width()).map(move |x| (x, y))).filter(|&(x, y)| white(x, y)) {
        n += 1;
        (left, right, top, bottom) = (left.min(x), right.max(x), top.min(y), bottom.max(y));
    }
    if n == 0 {
        return None;
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    (w < f.width() && h < f.height()).then_some((n, w, h))
}

/// Whether this is the microphone button. It takes the chat button's place while that one is hidden: when a server
/// is still loading, and during the cutscene of a rare roll. It's higher than wide.
fn is_microphone(f: &Frame) -> bool {
    icon_size(f).is_some_and(|(_, w, h)| h > w && h >= 14)
}

/// Wait for the chat button if the microphone is in its place, where a click would switch the user's microphone on
/// or off. False if it's still there after the longest cutscene.
pub fn wait_for_button(ctx: &mut Ctx) -> Step<bool> {
    let rect = icon_rect(ctx.point(BUTTON)?);
    for _ in 0..60 {
        if !ctx.grab(rect).is_some_and(|f| is_microphone(&f)) {
            return Ok(true);
        }
        ctx.sleep_ms(500)?;
    }
    Ok(false)
}

/// Whether the white icon in this picture is filled. `None` when it isn't the chat's.
fn icon_filled(f: &Frame) -> Option<bool> {
    let (n, w, h) = icon_size(f)?;
    if w < 14 || h < 10 || h > w {
        return None;
    }
    match n * 100 / (w * h) {
        60.. => Some(true),
        15..50 => Some(false),
        _ => None,
    }
}

/// The chat stays closed when Stop comes while the macro has it closed for a moment, and Roblox even remembers that
/// for the next start. This file says that the macro has to open it again.
fn marker() -> PathBuf {
    crate::util::data_dir().join("chat-closed")
}

/// Whether an earlier run of the macro left the chat closed.
pub fn left_closed() -> bool {
    marker().exists()
}

pub(super) fn set_closed_by_macro(ctx: &Ctx, closed: bool) {
    let was = std::mem::replace(&mut ctx.shared.state.write().chat_closed_by_macro, closed);
    if closed && !was {
        let _ = std::fs::write(marker(), "");
    } else if was && !closed {
        let _ = std::fs::remove_file(marker());
    }
}

/// Open the chat again if the macro closed it and was stopped before it could open it.
pub fn restore(ctx: &mut Ctx) -> Step {
    if !ctx.shared.state.read().chat_closed_by_macro {
        return Ok(());
    }
    ctx.ensure_focus()?;
    if ui::chat_is_open(ctx)? == Some(false) {
        ctx.log("The chat was still closed from the last time the macro was stopped; opening it again");
        ui::reopen_chat(ctx)?;
    }
    set_closed_by_macro(ctx, false);
    Ok(())
}

pub const CLOSED: &str = "The chat has been closed for a while, so the macro can't see merchants or Eden arrive. Open it \
                          with the chat button at the top left.";

/// Notices when the chat stays closed.
#[derive(Default)]
pub struct Watch {
    last: Option<Instant>,
    /// How long the chat has looked closed, counting only the time it was looked at.
    closed: Duration,
    told: bool,
}

impl Watch {
    const CLOSED_FOR: Duration = Duration::from_secs(10 * 60);
    /// Without the button to go by. A merchant comes every 15 to 45 minutes, and there's text in the chat then.
    const NO_TEXT_FOR: Duration = Duration::from_secs(60 * 60);
    /// Looks further apart than this had something else in between, such as Roblox in the background.
    const MAX_GAP: Duration = Duration::from_secs(60);

    /// Take in one look at the chat: whether it's `open` going by its button, and whether it showed text. True once
    /// when it has been closed for too long.
    pub fn update(&mut self, open: Option<bool>, text: bool, now: Instant) -> bool {
        let since = self.last.replace(now).map_or(Duration::ZERO, |last| now.duration_since(last));
        if open.unwrap_or(text) {
            *self = Self { last: Some(now), ..Self::default() };
            return false;
        }
        if since <= Self::MAX_GAP {
            self.closed += since;
        }
        let limit = if open.is_some() { Self::CLOSED_FOR } else { Self::NO_TEXT_FOR };
        !self.told && self.closed >= limit && {
            self.told = true;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::capture::frame_from_png;

    #[test]
    fn reads_the_chat_button() {
        for (png, open) in [
            (include_bytes!("../../tests/fixtures/chat/icon_open.png").as_slice(), true),
            (include_bytes!("../../tests/fixtures/chat/icon_open_hovered.png").as_slice(), true),
            (include_bytes!("../../tests/fixtures/chat/icon_closed.png").as_slice(), false),
            (include_bytes!("../../tests/fixtures/chat/icon_closed_unread.png").as_slice(), false),
        ] {
            // Calibrated by hand, the point can be anywhere on the button.
            for (dx, dy) in [(0, 0), (-5, -4), (5, 4), (4, -4)] {
                let f = frame_from_png(png, (106, 12)).unwrap();
                let icon = f.crop(icon_rect((138 + dx, 35 + dy))).unwrap();
                assert_eq!(icon_filled(&icon), Some(open), "{dx}, {dy}");
            }
        }
        // The muted microphone, in the same place during a cutscene.
        let microphone = include_bytes!("../../tests/fixtures/chat/icon_microphone.png").as_slice();
        for (dx, dy) in [(0, 0), (-5, -4), (5, 4), (4, -4)] {
            let f = frame_from_png(microphone, (106, 12)).unwrap();
            let icon = f.crop(icon_rect((138 + dx, 35 + dy))).unwrap();
            assert!(is_microphone(&icon) && icon_filled(&icon).is_none(), "{dx}, {dy}: {:?}", icon_size(&icon));
        }
        for png in [
            include_bytes!("../../tests/fixtures/chat/icon_open.png").as_slice(),
            include_bytes!("../../tests/fixtures/chat/icon_closed.png").as_slice(),
        ] {
            let f = frame_from_png(png, (106, 12)).unwrap();
            assert!(!is_microphone(&f.crop(icon_rect((138, 35))).unwrap()));
        }
        let nothing = |c: u8| Frame { rect: Rect::new(0, 0, 35, 31), bgra: vec![c; 35 * 31 * 4] };
        assert_eq!(icon_filled(&nothing(20)), None);
        assert_eq!(icon_filled(&nothing(250)), None);
        assert!(!is_microphone(&nothing(20)) && !is_microphone(&nothing(250)));
    }

    /// What the button says in each screenshot of a folder (1920x1080, Roblox windowed):
    /// `CHAT_SHOTS=folder cargo test -- --ignored chat_folder --nocapture`.
    #[test]
    #[ignore]
    fn chat_folder() {
        let Ok(dir) = std::env::var("CHAT_SHOTS") else { return };
        for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            let Some(f) = frame_from_png(&std::fs::read(&path).unwrap(), (0, 0)) else { continue };
            let open = f.crop(icon_rect((138, 36))).and_then(|f| icon_filled(&f));
            println!("{open:?} {}", path.file_name().unwrap().to_string_lossy());
        }
    }

    #[test]
    fn tells_once_that_the_chat_is_closed() {
        let start = Instant::now();
        // Looks every 10 seconds, from `from` to `to` minutes: how often it told.
        let looks = |w: &mut Watch, from: u64, to: u64, open, text| {
            (from * 6..to * 6).filter(|i| w.update(open, text, start + Duration::from_secs(i * 10))).count()
        };
        let mut w = Watch::default();
        // Open, but without any text for hours.
        assert_eq!(looks(&mut w, 0, 200, Some(true), false), 0);
        // Closed for a moment by the macro, now and then.
        assert_eq!(looks(&mut w, 200, 205, Some(false), false), 0);
        assert_eq!(looks(&mut w, 205, 206, Some(true), false), 0);
        assert_eq!(looks(&mut w, 206, 215, Some(false), false), 0);
        assert_eq!(looks(&mut w, 215, 400, Some(false), false), 1);
        // Opened, and closed again.
        assert_eq!(looks(&mut w, 400, 401, Some(true), true), 0);
        assert_eq!(looks(&mut w, 401, 420, Some(false), false), 1);

        // Without the button, only the text can tell, and it's gone for a while in a quiet chat.
        let mut w = Watch::default();
        assert_eq!(looks(&mut w, 0, 59, None, false), 0);
        assert_eq!(looks(&mut w, 59, 60, None, true), 0);
        assert_eq!(looks(&mut w, 60, 119, None, false), 0);
        assert_eq!(looks(&mut w, 119, 180, None, false), 1);

        // Roblox was in the background in between: nobody looked.
        let mut w = Watch::default();
        assert!(!w.update(Some(false), false, start));
        assert!(!w.update(Some(false), false, start + Duration::from_secs(3600)));
    }
}
