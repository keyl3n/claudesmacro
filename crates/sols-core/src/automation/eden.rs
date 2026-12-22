//! Eden, the Devourer of the Void: rarely appears in The Limbo, announced in the chat, and stays for 30
//! minutes. The macro reads the chat while it's in Limbo, and can walk to Eden for the contract.
//!
//! The Limbo is islands over a void. Falling makes the screen black for a moment and puts the character
//! back where you arrive, looking the same way. So a walk that fell off can be tried again without leaving
//! (a reset would go back to Sol's Island, where Eden can't be reached from).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::config::{Config, EDEN_PATH};
use crate::discord::messages::{STATUS_GREEN, STATUS_YELLOW};
use crate::platform::capture::{self, Frame};
use crate::platform::ocr::{OcrOptions, OcrService};
use crate::platform::{fuzzy, input, keys};
use crate::util::unix_now;

use super::ctx::{Abort, Ctx, Step, fail};
use super::dialogue::{self, Dialogue};
use super::merchant_ocr::ChatRead;
use super::{limbo, paths, ui};

// ---------------------------------------------------------------------------------------------
// The chat message

/// Parts of what the chat says when Eden appears, as [`squash`] writes them. The wording isn't known for
/// certain, so any of them counts.
const PHRASES: &[&str] = &["edenhosoppeored", "edenhosorrived", "devourerofthevoid", "thevoidcrocks"];
/// Eden stays for 30 minutes. A message sooner than this after the last one is about the same visit.
pub const SAME_VISIT: Duration = Duration::from_secs(35 * 60);

/// Only the letters, with "a" as the "o" it often reads as.
fn squash(text: &str) -> Vec<char> {
    text.to_lowercase().chars().filter(|c| c.is_alphabetic()).map(|c| if c == 'a' { 'o' } else { c }).collect()
}

/// How many messages about Eden the chat shows.
pub fn count_messages(text: &str) -> usize {
    let text = squash(text);
    let count = |phrase: &str| {
        let len = phrase.chars().count();
        let (mut i, mut n) = (0, 0);
        while i + len <= text.len() {
            let window: String = text[i..i + len].iter().collect();
            if fuzzy::ratio(&window, phrase) >= 0.82 {
                n += 1;
                i += len;
            } else {
                i += 1;
            }
        }
        n
    };
    PHRASES.iter().map(|p| count(p)).max().unwrap_or(0)
}

/// Read the chat box for messages about Eden.
pub fn read_chat(cfg: &Config, client: Rect, ocr: &OcrService) -> Option<ChatRead> {
    let crop = capture::grab(cfg.calibration.region("chat_box_ocr_pos", client)?)?;
    let text = ocr.read(&crop, OcrOptions { scale: 2, color_mask: None }).ok()?;
    let visible = text.lines().filter(|l| l.chars().filter(|c| c.is_alphabetic()).count() >= 3).count() >= 2;
    let n = count_messages(&text);
    if n > 0 {
        tracing::info!("the chat with a message about Eden: {text:?}");
    }
    Some(ChatRead { counts: vec![("Eden", n)], visible, crop })
}

// ---------------------------------------------------------------------------------------------
// Falling

/// The mean brightness (0-255) of a grab.
fn brightness(f: &Frame) -> f32 {
    let sum: u64 = f.bgra.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2]) as u64).sum();
    sum as f32 / (f.bgra.len() / 4).max(1) as f32
}

/// The game's left menu, which is always there and only goes dark with the whole screen.
fn left_menu(ctx: &mut Ctx) -> Option<Rect> {
    let (x0, y0) = ctx.point_opt("aura_menu")?;
    let (x1, y1) = ctx.point_opt("menu_button")?;
    let half = ctx.client().ok()?.h / 50;
    let (left, right) = (x0.min(x1) - half, x0.max(x1) + half);
    Some(Rect::new(left, y0.min(y1) - half, right - left, (y1 - y0).abs() + 2 * half))
}

/// Notices the screen going black while the character walks.
struct FallWatch {
    fell: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FallWatch {
    fn start(menu: Rect) -> FallWatch {
        let (fell, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (f, s) = (fell.clone(), stop.clone());
        let usual = capture::grab(menu).map_or(0.0, |g| brightness(&g));
        let thread = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                if capture::grab(menu).is_some_and(|g| is_dark(brightness(&g), usual)) {
                    f.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        FallWatch { fell, stop, thread: Some(thread) }
    }

    fn fell(&self) -> bool {
        self.fell.load(Ordering::Relaxed)
    }
}

impl Drop for FallWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn is_dark(now: f32, usual: f32) -> bool {
    now < usual * 0.5
}

/// Walk off the island on purpose, to stand where you arrive in The Limbo. Returns whether the camera was
/// turned for it.
fn fall_to_start(ctx: &mut Ctx) -> Step<bool> {
    let Some(menu) = left_menu(ctx) else {
        return fail("the left menu's buttons aren't calibrated (Calibration page)");
    };
    ctx.status("Walking off the island to start over");
    let back = keys::vk_from_name("s").unwrap_or(0x53);
    ctx.focus()?;
    // Another way each time, in case something blocks this one.
    for turns in 0..4 {
        let watch = FallWatch::start(menu);
        let end = Instant::now() + Duration::from_secs(12);
        input::key_down(back);
        // Released right away: from the arrival point the same way leads off again.
        let walked = loop {
            if watch.fell() || Instant::now() >= end {
                break Ok(());
            }
            if let Err(e) = ctx.checkpoint() {
                break Err(e);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        input::key_up(back);
        walked?;
        if watch.fell() {
            ctx.sleep_ms(3000)?;
            return Ok(turns > 0);
        }
        // A quarter turn at camera sensitivity 1.
        ui::turn_camera(ctx, 180)?;
    }
    fail("couldn't get back to where you arrive in The Limbo")
}

// ---------------------------------------------------------------------------------------------
// The visit

/// Attempts at the walk. The way leads over two rows of stones that are hardly wider than the differences
/// between two runs of the same walk, and falling only costs half a minute of the 30 that Eden stays.
const WALKS: u32 = 8;
/// Walks that ended without a fall and without Eden answering, before it's given up.
const NO_ANSWER: u32 = 3;
/// Eden can't be talked to right after the message.
const SETTLE_S: i64 = 25;

/// Stand where you arrive in The Limbo, ready for the walk. Also enters it.
pub fn go_to_start(ctx: &mut Ctx) -> Step {
    ctx.require_in_game()?;
    ctx.focus()?;
    dialogue::close_if_open(ctx, "an NPC")?;
    let arrived = !ctx.shared.state.read().in_limbo;
    if arrived {
        limbo::enter(ctx)?;
        if !ctx.shared.state.read().in_limbo {
            return fail("not in The Limbo");
        }
        ctx.sleep_ms(3000)?;
    }
    if ctx.cfg.general.unequip_before_paths {
        match ui::unequip_aura(ctx) {
            Err(Abort::Failed(m)) => ctx.warn(format!("Could not unequip the aura: {m} (walking anyway)")),
            other => other?,
        }
    }
    ui::reset_camera(ctx)?;
    super::storage_view::close_leftovers(ctx)?;
    ui::zoom_normalize(ctx)?;
    if !arrived && fall_to_start(ctx)? {
        ui::reset_camera(ctx)?;
    }
    Ok(())
}

/// Walk to Eden and pick the contract. `appeared_at`: unix seconds of the chat message, 0 for a walk without
/// one (Run now).
pub fn visit(ctx: &mut Ctx, appeared_at: i64) -> Step {
    let mut unanswered = 0;
    for walk in 1..=WALKS {
        go_to_start(ctx)?;
        let wait = (appeared_at + SETTLE_S - unix_now()).clamp(0, SETTLE_S);
        ctx.sleep_ms(wait as u64 * 1000)?;
        let watch = left_menu(ctx).map(FallWatch::start);
        let fell = || watch.as_ref().is_some_and(FallWatch::fell);
        if paths::play_named_unless(ctx, EDEN_PATH, &fell)? {
            ctx.sleep_ms(800)?;
        }
        if fell() {
            ctx.log(format!("Fell off on the way to Eden (try {walk} of {WALKS})"));
            continue;
        }
        if appeared_at == 0 {
            // Without a message Eden isn't there, and this was to see where the walk ends.
            ctx.log("The walk to Eden is over. Eden is only there after the chat announced it");
            return Ok(());
        }
        if let Some(outcome) = talk(ctx)? {
            report(ctx, &outcome);
            return Ok(());
        }
        unanswered += 1;
        ctx.log(format!("Eden didn't answer at the end of the walk (time {unanswered} of {NO_ANSWER})"));
        if unanswered == NO_ANSWER {
            break;
        }
    }
    ctx.webhook_status(
        "Eden wasn't reached",
        "The macro walked to Eden, but no conversation opened. Eden stays for 30 minutes after appearing.",
        STATUS_YELLOW,
        true,
    );
    fail("Eden wasn't reached. Watch where 'Walk to Eden' ends, or record the 'eden' path")
}

/// Options that lead to the contract.
const CONTRACT: &[&str] = &["Contract", "Sign", "Accept", "Agree", "Yes"];

/// Press E and follow the conversation to the contract. Returns what was done, `None` when no conversation
/// opened.
fn talk(ctx: &mut Ctx) -> Step<Option<String>> {
    ctx.status("Talking to Eden");
    for _ in 0..2 {
        ctx.tap("e", 80)?;
        let end = Instant::now() + Duration::from_secs(7);
        while dialogue::look(ctx) == Dialogue::Closed && Instant::now() < end {
            ctx.sleep_ms(250)?;
        }
        if dialogue::look(ctx) != Dialogue::Closed {
            return ctx.critical(contract).map(Some);
        }
    }
    Ok(None)
}

fn contract(ctx: &mut Ctx) -> Step<String> {
    let mut picked: Vec<String> = Vec::new();
    for _ in 0..8 {
        // Eden talks for a while before the options come.
        let Some(buttons) = dialogue::wait_options(ctx, if picked.is_empty() { 120 } else { 20 })? else { break };
        let labels = dialogue::option_labels(ctx, &buttons)?;
        ctx.log(format!("Eden's options: {}", labels.join(" / ")));
        let i = match dialogue::pick_option(&labels, CONTRACT) {
            Some(i) => i,
            // A single "..." only goes on.
            None if buttons.len() == 1 => 0,
            None => {
                let shot = ctx.save_shot("eden", "options");
                ctx.warn(format!("None of Eden's options is about the contract, so none was picked.{shot}"));
                return Ok(format!("Eden offers \"{}\". None was picked.", labels.join("\", \"")));
            }
        };
        dialogue::click_option(ctx, buttons[i])?;
        picked.push(if labels[i].is_empty() { "...".into() } else { labels[i].clone() });
        ctx.sleep_ms(1500)?;
        if !dialogue::is_open(ctx) {
            break;
        }
    }
    let _ = ctx.save_shot("eden", "end");
    Ok(match picked.is_empty() {
        true => "The conversation had no options.".into(),
        false => format!("Picked: {}.", picked.join(", ")),
    })
}

fn report(ctx: &mut Ctx, outcome: &str) {
    ctx.log(format!("Eden: {outcome}"));
    ctx.shared.stats.lock().add_history("eden", format!("Talked to Eden. {outcome}"));
    ctx.webhook_status("Talked to Eden", outcome, STATUS_GREEN, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eden_messages() {
        let quiet = "[Tip]: Did you know? Some stats are only obtainable during\nspecific weathers.\n\
                     [Snowy]: White snow and cold begin to cover the\nsurroundings..\n\
                     [Merchant]: Mari has arrived on the island...";
        assert_eq!(count_messages(quiet), 0);
        assert_eq!(count_messages(""), 0);
        for message in [
            "Eden has appeared somewhere in The Limbo.",
            "[Eden]: Eden hos oppeored\nsomewhere in The Limbo",
            "The Devourer of the Void, Eden, has appeared somewhere in The Limbo...",
            "THE VOID CRACKS...",
            "The Devourer\nof the Vold is here",
        ] {
            assert_eq!(count_messages(&format!("{quiet}\n{message}")), 1, "{message}");
        }
        let twice =
            "Eden has appeared somewhere in The Limbo.\n[Tip]: hello\nEden has appeared somewhere in The Limbo.";
        assert_eq!(count_messages(twice), 2);
        assert_eq!(count_messages("Eden has disappeared."), 0);
        // Somebody chatting about it.
        assert_eq!(count_messages("Player: did you see eden yet"), 0);
    }

    #[test]
    fn dark_screens() {
        assert!(is_dark(3.0, 90.0));
        assert!(!is_dark(80.0, 90.0));
        // Nothing to compare with.
        assert!(!is_dark(0.0, 0.0));
    }
}
