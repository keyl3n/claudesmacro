//! Auto-fishing and selling at Captain Flarg.
//!
//! One cast: check that the fishing dialog offers **Fish** (otherwise the walk didn't end at the
//! water) -> click it and check that it turned into **Exit** -> wait for the reel minigame (its
//! icon and the bar) -> click whenever the bar's tip is below the middle of the target zone, until
//! the minigame closes -> close the result window ("Fishing Failed" / the catch), which otherwise
//! stays open and hides the Fishing dialog. A catch counts when the progress bar reached its red
//! line. What each of these looks like on screen is described in
//! [`super::fishing_vision`].
//!
//! Another task can take over at almost any point of a cast. [`clear_screen`] runs before it and
//! puts away what the cast left on screen.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::FishingConfig;
use crate::config::calibration::Rect;
use crate::platform::capture::{self, Frame};
use crate::platform::input;
use crate::tracking::stats::Stat;
use crate::util::group_thousands;

use super::ctx::{Abort, Ctx, Step, fail};
use super::fishing_vision::{self as vision, Dialog};
use super::{fishing_shop, paths, roll_question, ui};

#[derive(Default)]
pub struct FishingState {
    pub casts_since_sell: u32,
    pub ready: bool,
    pub consecutive_misses: u32,
    /// When a diagnostic screenshot was last saved, per reason (one per reason per 30 min).
    shots: HashMap<&'static str, Instant>,
}

impl FishingState {
    /// The character isn't at the water anymore. The fish are still there.
    pub fn moved_away(&mut self) {
        (self.ready, self.consecutive_misses) = (false, 0);
    }
}

/// Calibration entries fishing can't run without (see [`Spots::read`]).
pub const REQUIRED: &[&str] = &["fishing_click_position", "fishing_detect_pixel", "fishing_bar_region"];
/// Calibration entries selling at Captain Flarg can't run without.
pub const SELL_REQUIRED: &[&str] = &[
    "fishing_flarg_dialogue_box",
    "fishing_shop_open_button",
    "fishing_shop_first_fish",
    "fishing_shop_sell_all_button",
    "fishing_confirm_sell_all_button",
    "fishing_shop_close_button",
];

/// Calibrated screen positions for one cast.
struct Spots {
    cast: (i32, i32),
    icon: (i32, i32),
    bar: Rect,
    park: (i32, i32),
    /// The result window's X.
    close: Option<(i32, i32)>,
}

impl Spots {
    fn read(ctx: &mut Ctx) -> Step<Self> {
        let cast = ctx.point("fishing_click_position")?;
        let icon = ctx.point("fishing_detect_pixel")?;
        let bar = ctx.region("fishing_bar_region")?;
        let park = ctx.point_opt("fishing_park_pos").unwrap_or((bar.x + bar.w / 2, bar.y + bar.h + 120));
        let close = ctx.point_opt("fishing_close_button_pos");
        Ok(Self { cast, icon, bar, park, close })
    }
}

/// Save a screenshot of Roblox into `data/logs` so a failure can be looked at later. Returns a
/// note for the log line ("" when nothing was saved).
fn save_shot(ctx: &mut Ctx, st: &mut FishingState, why: &'static str) -> String {
    if st.shots.get(why).is_some_and(|t| t.elapsed() < Duration::from_secs(30 * 60)) {
        return String::new();
    }
    st.shots.insert(why, Instant::now());
    ctx.save_shot("fishing", why)
}

fn dialog(cast: (i32, i32)) -> Dialog {
    capture::grab(vision::button_rect(cast)).map_or(Dialog::Hidden, |f| vision::button_state(&f, cast))
}

/// Poll the fishing dialog until `done` or `ms` pass; returns the last state seen.
fn wait_dialog(ctx: &mut Ctx, cast: (i32, i32), ms: u64, done: impl Fn(Dialog) -> bool) -> Step<Dialog> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let d = dialog(cast);
        if done(d) || Instant::now() >= end {
            return Ok(d);
        }
        ctx.sleep_ms(100)?;
    }
}

/// Where the result window's X is, if the window is open.
fn result_x(close: Option<(i32, i32)>) -> Option<(i32, i32)> {
    let close = close?;
    capture::grab(vision::close_rect(close)).and_then(|f| vision::result_close(&f, close))
}

/// Close the fishing result window ("Fishing Failed" / the catch) if it is open. It stays open
/// until its X is clicked, even through a character reset, and hides the Fishing dialog meanwhile.
/// Returns whether one was closed.
fn close_result(ctx: &mut Ctx, close: Option<(i32, i32)>) -> Step<bool> {
    let Some((x, y)) = result_x(close) else { return Ok(false) };
    for _ in 0..3 {
        ctx.click_xy(x, y)?;
        let end = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < end {
            if result_x(close).is_none() {
                return Ok(true);
            }
            ctx.sleep_ms(100)?;
        }
    }
    fail("the fishing result window didn't close when its X was clicked three times")
}

/// Close a fishing result window left open (it covers the middle of the screen, e.g. a merchant's
/// shop). Returns whether one was closed.
pub fn close_leftover_result(ctx: &mut Ctx) -> Step<bool> {
    let close = ctx.point_opt("fishing_close_button_pos");
    close_result(ctx, close)
}

/// Wait for the result window, which opens about a second after the minigame closes. Returns whether
/// it did (not when the Fish button came back instead). Other tasks wait too: [`clear_screen`] can't
/// close a window that isn't there yet, so it would open on top of the task.
fn wait_result(ctx: &mut Ctx, at: &Spots) -> Step<bool> {
    ctx.critical(|ctx| {
        let end = Instant::now() + Duration::from_secs(5);
        // The Fish button has to stay for a second: in Snowy, something else looked like it for a moment.
        let mut fish_since: Option<Instant> = None;
        while Instant::now() < end {
            if result_x(at.close).is_some() {
                return Ok(true);
            }
            if dialog(at.cast) != Dialog::Fish {
                fish_since = None;
            } else if fish_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1) {
                return Ok(false);
            }
            ctx.sleep_ms(100)?;
        }
        Ok(false)
    })
}

/// Whether the reel minigame is open.
fn minigame_open(at: &Spots) -> bool {
    capture::grab(vision::reel_rect(at.icon, at.bar))
        .is_some_and(|f| vision::reel_icon(&f, at.icon).is_some() && vision::locate_bar(&f, at.bar).is_some())
}

/// Put away what a cast left on screen, before a task that needs the screen: close the result
/// window, and reel in a line that is still out. A fish biting during the task would open the
/// minigame and then the result window on top of whatever the task has open. Also closes the Fishing
/// Shop when this task took over in the middle of a sale.
pub fn clear_screen(ctx: &mut Ctx) -> Step {
    fishing_shop::close_leftover(ctx)?;
    if !REQUIRED.iter().all(|k| ctx.has_key(k)) {
        return close_leftover_result(ctx).map(|_| ());
    }
    let at = Spots::read(ctx)?;
    let in_the_way = |at: &Spots| result_x(at.close).is_some() || dialog(at.cast) == Dialog::Exit || minigame_open(at);
    if !in_the_way(&at) {
        return Ok(());
    }
    // Something that isn't Roblox may be on screen there.
    ctx.focus()?;
    if !in_the_way(&at) {
        return Ok(());
    }
    ctx.status("Fishing: clearing the screen for the next task");
    match ctx.critical(|ctx| put_away(ctx, &at)) {
        Err(Abort::Failed(m)) => {
            ctx.warn(format!("Fishing: {m}"));
            Ok(())
        }
        other => other,
    }
}

fn put_away(ctx: &mut Ctx, at: &Spots) -> Step {
    let mut clicked: Option<Instant> = None;
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        if close_result(ctx, at.close)? {
            ctx.log("Fishing: closed the result window before the next task");
            return Ok(());
        }
        if minigame_open(at) {
            // A fish bit first. Reeling it in takes a few seconds and gets rid of the minigame.
            let cfg = ctx.cfg.fishing.clone();
            let caught = reel(ctx, &cfg, at, false)?.caught();
            if caught {
                ctx.stat(Stat::FishCaught(1));
            }
            ctx.log(format!(
                "Fishing: {} before the next task",
                if caught { "caught a fish" } else { "the fish got away" }
            ));
            if wait_result(ctx, at)? {
                close_result(ctx, at.close)?;
            }
            return Ok(());
        }
        match dialog(at.cast) {
            Dialog::Fish => return Ok(()),
            Dialog::Exit if clicked.is_none_or(|t| t.elapsed() >= Duration::from_millis(1500)) => {
                ctx.click_xy(at.cast.0, at.cast.1)?;
                clicked = Some(Instant::now());
            }
            _ => {}
        }
        ctx.sleep_ms(100)?;
    }
    Ok(())
}

/// The Fishing dialog, after closing a result window left open in front of it (e.g. by a cast that
/// was given up). Waits up to `ms` for the dialog.
fn find_dialog(ctx: &mut Ctx, cast: (i32, i32), close: Option<(i32, i32)>, ms: u64) -> Step<Dialog> {
    let d = wait_dialog(ctx, cast, ms, |d| d != Dialog::Hidden)?;
    if d == Dialog::Hidden && close_result(ctx, close)? {
        ctx.log("Fishing: closed a fishing result window that was left open");
        return wait_dialog(ctx, cast, 3000, |d| d != Dialog::Hidden);
    }
    Ok(d)
}

fn not_at_water(ctx: &Ctx, cast: (i32, i32), shot: &str) -> String {
    let fix = if ctx.cfg.fishing.walk_to_spot {
        "The walk didn't end at the water: record the 'fishing_spot' path again on the Paths page so it ends \
         where the Fishing dialog shows up (the default walk may not fit your spawn)"
    } else {
        "Stand at the water before starting (or turn on walking to the spot)"
    };
    format!(
        "the Fishing dialog with its Fish button isn't on screen at {},{}. {fix}, or check 'Fish / cast button' \
         on the Calibration page.{shot}",
        cast.0, cast.1
    )
}

/// [`find_dialog`], but when it's hidden behind an NPC conversation (a merchant standing at the
/// water catches the E/clicks meant for the fishing spot), leave that conversation and look again.
fn find_dialog_uncovered(ctx: &mut Ctx, cast: (i32, i32), close: Option<(i32, i32)>, ms: u64) -> Step<Dialog> {
    let d = find_dialog(ctx, cast, close, ms)?;
    if d == Dialog::Hidden && super::dialogue::sweep(ctx)? {
        ctx.log("Fishing: an NPC conversation was covering the fishing dialog; left it");
        ctx.sleep_ms(400)?;
        return find_dialog(ctx, cast, close, ms);
    }
    Ok(d)
}

/// Walk to the fishing spot (if configured) and check that the Fishing dialog is there.
pub fn setup(ctx: &mut Ctx, st: &mut FishingState) -> Step {
    ctx.require_in_game()?;
    if roll_question::prompt_open(ctx) {
        st.ready = false;
        return fail("the game's 'Storage Full' prompt covers the Fish button. Answer it to go on fishing");
    }
    let close = ctx.point_opt("fishing_close_button_pos");
    if ctx.cfg.fishing.walk_to_spot {
        // A result window left open survives the reset and would hide the dialog at the water.
        if close_result(ctx, close)? {
            ctx.log("Fishing: closed a fishing result window that was left open");
        }
        ui::prelude(ctx)?;
        paths::play_named(ctx, "fishing_spot")?;
        ctx.sleep_ms(500)?;
    } else {
        ctx.focus()?;
    }
    let cast = ctx.point("fishing_click_position")?;
    match find_dialog_uncovered(ctx, cast, close, 3000)? {
        Dialog::Hidden => {
            st.ready = false;
            let shot = save_shot(ctx, st, "no-dialog");
            fail(not_at_water(ctx, cast, &shot))
        }
        d => {
            ctx.log(format!("Fishing: at the water ({})", d.label()));
            st.ready = true;
            Ok(())
        }
    }
}

/// Click Fish and check that the button turned into Exit (the line is out).
fn cast_line(ctx: &mut Ctx, st: &mut FishingState, cast: (i32, i32)) -> Step {
    ctx.ensure_focus()?;
    // The button still reads Fish for a moment after the click, and a task starting then couldn't
    // tell that the line is going out (see [`clear_screen`]).
    ctx.critical(|ctx| {
        for attempt in 0..2 {
            ctx.click_xy(cast.0, cast.1)?;
            if wait_dialog(ctx, cast, 2500, |d| d != Dialog::Fish)? != Dialog::Fish {
                return Ok(());
            }
            if attempt == 0 {
                ctx.warn("Fishing: the Fish button didn't react to the click; clicking it again");
            }
        }
        // The game draws its own mouse cursor, so the picture shows where it thinks the mouse is.
        let shot = save_shot(ctx, st, "no-reaction");
        fail(format!(
            "clicking the Fish button did nothing twice; check 'Fish / cast button' on the Calibration page.{shot}"
        ))
    })
}

/// Wait until the reel minigame is open (its icon and its bar are both on screen).
fn wait_bite(ctx: &mut Ctx, st: &mut FishingState, cfg: &FishingConfig, at: &Spots) -> Step<Duration> {
    let start = Instant::now();
    let rect = vision::reel_rect(at.icon, at.bar);
    let mut recast = false;
    let mut next_dialog_check = Instant::now();
    let mut hidden_since: Option<Instant> = None;
    let mut icon_without_bar: Option<Instant> = None;
    loop {
        ctx.checkpoint()?;
        ctx.shared.press_due_clip();
        if let Some(f) = capture::grab(rect)
            && vision::reel_icon(&f, at.icon).is_some()
        {
            if vision::locate_bar(&f, at.bar).is_some() {
                return Ok(start.elapsed());
            }
            // The icon also passes through while the box animates; only a lasting one counts.
            if icon_without_bar.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(2) {
                st.ready = false;
                let shot = save_shot(ctx, st, "no-reel-bar");
                return fail(format!(
                    "the reel minigame opened but its bar wasn't found near 'Reel bar' (Calibration page, \
                     Fishing group).{shot}"
                ));
            }
        } else {
            icon_without_bar = None;
        }
        let waited = start.elapsed();
        if waited >= Duration::from_secs(cfg.pathing_failsafe_s.max(10) as u64) {
            st.ready = false;
            st.consecutive_misses += 1;
            return fail(format!("no bite for {}s; walking back to the fishing spot", waited.as_secs()));
        }
        if Instant::now() >= next_dialog_check {
            next_dialog_check = Instant::now() + Duration::from_millis(400);
            match dialog(at.cast) {
                Dialog::Exit => hidden_since = None,
                Dialog::Fish => {
                    // The line came back without a minigame (cancelled or the fish left early).
                    hidden_since = None;
                    cast_line(ctx, st, at.cast)?;
                }
                Dialog::Hidden => {
                    if hidden_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(4) {
                        st.ready = false;
                        let shot = save_shot(ctx, st, "dialog-gone");
                        return fail(format!(
                            "the Fishing dialog disappeared while waiting for a bite and no reel minigame was found: \
                             the character moved away from the water, or 'Reel icon' / 'Reel bar' (Calibration page, \
                             Fishing group) are far from where the minigame shows them.{shot}"
                        ));
                    }
                }
            }
        }
        if !recast && waited >= Duration::from_secs(cfg.bite_timeout_s.max(5) as u64) {
            recast = true;
            ctx.warn(format!("Fishing: no bite after {}s; reeling in and casting again", waited.as_secs()));
            if dialog(at.cast) == Dialog::Exit {
                ctx.click_xy(at.cast.0, at.cast.1)?; // Exit
                wait_dialog(ctx, at.cast, 3000, |d| d == Dialog::Fish)?;
            }
            if dialog(at.cast) == Dialog::Fish {
                cast_line(ctx, st, at.cast)?;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[derive(Default)]
struct Reel {
    /// Frames where the bar was read.
    frames: u32,
    /// Frames where the tip was inside the target zone.
    in_zone: u32,
    clicks: u32,
    /// Clicks after which a frame showed the tip rise, and clicks it never visibly moved.
    lifted: u32,
    unseen: u32,
    /// Highest catch progress seen and the bar's last level (1.0 = the red line).
    best: f32,
    last: f32,
    /// When `last` was read.
    last_read: Option<Instant>,
    /// Captures kept for a recording (every ~100 ms) with what was read from each.
    kept: Vec<(Frame, String)>,
}

/// A fall in catch progress between two readings that the fill can't really make. Measured on
/// saved reels: the biggest real fall was 0.02 in 100 ms.
const PROGRESS_MAX_FALL: f32 = 0.25;
/// How long a sudden fall can last and still be the bar fading out. In the saved reels the grey
/// bar only ever showed on the very last capture, and captures are at most ~100 ms apart.
const PROGRESS_FADE: Duration = Duration::from_millis(400);

impl Reel {
    /// The fish is caught when the progress is at the red line as the minigame ends.
    fn caught(&self) -> bool {
        self.last >= 0.97
    }

    /// Take a progress reading. As the minigame closes the game greys the whole bar out, and a grey
    /// bar reads as empty, so without this a full bar looks like the fish got away at the last
    /// moment. A sudden fall that lasts means the earlier reading was the wrong one, so it counts then.
    fn note_progress(&mut self, p: f32, now: Instant) {
        self.best = self.best.max(p);
        let fading = self.last - p >= PROGRESS_MAX_FALL
            && self.last_read.is_some_and(|t| now.saturating_duration_since(t) < PROGRESS_FADE);
        if !fading {
            self.last = p;
            self.last_read = Some(now);
        }
    }
}

/// When to click while reeling. Measured: a click lifts the tip about 40 px at once and it sinks
/// about 120 px/s. Clicking whenever the tip drops into the lower 30% of the zone lifts it into the
/// upper part, from where it sinks back through the zone. After a click, the next one waits for a
/// frame that shows the lift (or 150 ms): a frame captured before the game drew the click would
/// otherwise cause a second click and throw the tip past the zone.
struct ReelControl {
    min_gap: Duration,
    last_click: Option<Instant>,
    /// Tip position when the last click went out, until a frame shows it rise.
    waiting_from: Option<i32>,
    /// Clicks that a frame showed lifting the tip / that never showed.
    lifted: u32,
    unseen: u32,
}

impl ReelControl {
    fn new(min_gap: Duration) -> Self {
        Self { min_gap, last_click: None, waiting_from: None, lifted: 0, unseen: 0 }
    }

    /// Whether to click now, given the latest reading.
    fn update(&mut self, now: Instant, tip: i32, zone: (i32, i32)) -> bool {
        if let (Some(t), Some(from)) = (self.last_click, self.waiting_from) {
            if tip >= from + 15 {
                self.lifted += 1;
                self.waiting_from = None;
            } else if now.saturating_duration_since(t) >= Duration::from_millis(150) {
                self.unseen += 1;
                self.waiting_from = None;
            }
        }
        let (zl, zr) = zone;
        let trigger = zl + (zr - zl) * 3 / 10;
        let gap_ok = self.last_click.is_none_or(|t| now.saturating_duration_since(t) >= self.min_gap);
        if tip < trigger && self.waiting_from.is_none() && gap_ok {
            self.last_click = Some(now);
            self.waiting_from = Some(tip);
            true
        } else {
            false
        }
    }
}

/// Keep the tip on the target zone until the minigame closes (see [`ReelControl`]). With `record`,
/// keeps a capture every ~100 ms for [`save_reel`].
fn reel(ctx: &mut Ctx, cfg: &FishingConfig, at: &Spots, record: bool) -> Step<Reel> {
    ctx.status("Fishing: reeling");
    input::move_to(at.park.0, at.park.1); // the clicks below go wherever the mouse is
    std::thread::sleep(Duration::from_millis(30));
    let rect = vision::reel_rect(at.icon, at.bar);
    let deadline = Instant::now() + Duration::from_secs_f32(cfg.reel_max_s.clamp(5.0, 60.0));
    let mut control = ReelControl::new(Duration::from_millis(cfg.reel_click_gap_ms.clamp(20, 500) as u64));
    let mut geom = None;
    let mut gone_since: Option<Instant> = None;
    let mut out = Reel::default();
    let start = Instant::now();
    let mut next_keep = start;
    while Instant::now() < deadline {
        ctx.checkpoint()?;
        // Step by step: the tip can't wait.
        ctx.shared.clip_step();
        let Some(f) = capture::grab(rect) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        if vision::reel_icon(&f, at.icon).is_none() {
            // Closed (caught or got away); allow a few odd frames before believing it.
            if gone_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(250) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        gone_since = None;
        // The box slides into place over the first ~0.4 s: find it on every frame.
        geom = vision::locate_bar(&f, at.bar).or(geom);
        let Some(g) = geom else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let r = vision::read_bar(&f, &g);
        out.frames += 1;
        if let Some(p) = r.progress {
            out.note_progress(p, Instant::now());
        }
        let mut clicked = false;
        if let (Some(tip), Some(zone)) = (r.tip, r.zone) {
            if (zone.0..=zone.1).contains(&tip) {
                out.in_zone += 1;
            }
            if control.update(Instant::now(), tip, zone) {
                input::click_here(Duration::from_millis(12));
                out.clicks += 1;
                clicked = true;
            }
        }
        if record && out.kept.len() < 150 && (clicked || Instant::now() >= next_keep) {
            next_keep = Instant::now() + Duration::from_millis(100);
            let line = format!(
                "t={}ms bar={g:?} tip={:?} zone={:?} progress={:?}{}",
                start.elapsed().as_millis(),
                r.tip,
                r.zone,
                r.progress,
                if clicked { " CLICK" } else { "" }
            );
            out.kept.push((f, line));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    ctx.shared.press_due_clip();
    out.lifted = control.lifted;
    out.unseen = control.unseen;
    Ok(out)
}

/// Save the captures of a reel into `data/logs/fishing-reel-<time>/` (PNG per capture plus
/// `readings.txt`). Returns a note for the log line.
fn save_reel(reel: &Reel) -> String {
    if reel.kept.is_empty() {
        return String::new();
    }
    let dir =
        crate::util::data_subdir("logs").join(format!("fishing-reel-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    if std::fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let mut lines = Vec::new();
    for (i, (frame, line)) in reel.kept.iter().enumerate() {
        let name = format!("f{i:03}.png");
        let _ = std::fs::write(dir.join(&name), frame.to_png());
        lines.push(format!("{name} {line} capture={:?}", frame.rect));
    }
    let _ = std::fs::write(dir.join("readings.txt"), lines.join("\n"));
    format!(" Reel saved: {}", dir.display())
}

/// One cast and reel. Returns whether a fish was caught.
pub fn cycle(ctx: &mut Ctx, st: &mut FishingState) -> Step<bool> {
    let cfg = ctx.cfg.fishing.clone();
    let at = Spots::read(ctx)?;
    ctx.require_in_game()?;

    // Look before clicking.
    match find_dialog_uncovered(ctx, at.cast, at.close, 4000)? {
        Dialog::Hidden => {
            st.ready = false;
            let shot = save_shot(ctx, st, "no-dialog");
            return fail(not_at_water(ctx, at.cast, &shot));
        }
        Dialog::Exit => {} // the line is already out
        Dialog::Fish => {
            ctx.status(format!("Fishing: casting ({} caught since the last sell)", st.casts_since_sell));
            cast_line(ctx, st, at.cast)?;
        }
    }

    ctx.status("Fishing: waiting for a bite");
    let waited = match wait_bite(ctx, st, &cfg, &at) {
        Err(Abort::Preempted) => {
            // Between the bite and the minigame neither the button nor the minigame shows, and
            // `clear_screen` would take that for no cast at all.
            ctx.critical(|ctx| {
                let end = Instant::now() + Duration::from_millis(1500);
                while dialog(at.cast) == Dialog::Hidden && !minigame_open(&at) && Instant::now() < end {
                    ctx.sleep_ms(50)?;
                }
                Ok(())
            })?;
            return Err(Abort::Preempted);
        }
        other => other?,
    };
    // Record the reel when a recording may be saved (one per 30 min), in case the fish gets away.
    let record = st.shots.get("reel").is_none_or(|t| t.elapsed() >= Duration::from_secs(30 * 60));
    let reel = ctx.critical(|ctx| reel(ctx, &cfg, &at, record))?;

    let caught = reel.caught();
    let zone_pct = (reel.in_zone * 100).checked_div(reel.frames).unwrap_or(0);
    let saved = if caught || !record {
        String::new()
    } else {
        st.shots.insert("reel", Instant::now());
        save_reel(&reel)
    };
    ctx.log(format!(
        "Fishing: {} (bite after {}s; progress {:.0}% at the end, best {:.0}%, tip on the zone {zone_pct}% of the \
         time, {} clicks, {} of them seen lifting the tip).{saved}",
        if caught { "caught a fish" } else { "the fish got away" },
        waited.as_secs(),
        (reel.last * 100.0).min(100.0),
        (reel.best * 100.0).min(100.0),
        reel.clicks,
        reel.lifted,
    ));
    if reel.clicks >= 4 && reel.lifted == 0 {
        ctx.warn(format!(
            "Fishing: none of the {} reel clicks moved the bar. The clicks go to 'Mouse park point while reeling' \
             ({},{}); move that point to an empty spot in the game world (Calibration page, Fishing group).",
            reel.clicks, at.park.0, at.park.1
        ));
    }
    if caught {
        st.casts_since_sell += 1;
        st.consecutive_misses = 0;
        ctx.stat(Stat::FishCaught(1));
    } else {
        st.consecutive_misses += 1;
    }

    // The result window stays until its X is clicked. When another task is waiting, this stops at
    // the click and `clear_screen` closes the window.
    if wait_result(ctx, &at)? {
        close_result(ctx, at.close)?;
    }
    if wait_dialog(ctx, at.cast, 2500, |d| d == Dialog::Fish)? != Dialog::Fish
        && let Some((x, y)) = at.close
    {
        // Something still covers the dialog: click where the X is calibrated, as a last resort.
        ctx.click_xy(x, y)?;
        wait_dialog(ctx, at.cast, 2500, |d| d == Dialog::Fish)?;
    }
    Ok(caught)
}

/// Walk from spawn to Captain Flarg and open his shop. Nothing here checks that it opened: see
/// [`fishing_shop::walk_until_open`].
pub(super) fn walk_to_shop(ctx: &mut Ctx) -> Step {
    ui::prelude(ctx)?;
    ctx.shared.state.write().in_limbo = false;
    paths::play_named(ctx, "fishing_sell")?; // ends with E next to Flarg
    ctx.sleep_ms(1000)?;
    pick_shop_option(ctx)
}

/// Click through what Captain Flarg says, then his first option, which opens the shop.
pub(super) fn pick_shop_option(ctx: &mut Ctx) -> Step {
    ctx.click_key("fishing_flarg_dialogue_box")?;
    ctx.sleep_ms(80)?;
    ctx.click_key("fishing_flarg_dialogue_box")?;
    ctx.sleep_ms(250)?;
    ctx.shared.state.write().fishing_shop_open = true;
    ctx.click_key("fishing_shop_open_button")?;
    ctx.sleep_ms(900)
}

/// Reset, walk to Captain Flarg, sell, buy what's on today's list, walk back.
pub fn sell_trip(ctx: &mut Ctx, st: &mut FishingState) -> Step {
    for k in SELL_REQUIRED {
        if !ctx.has_key(k) {
            return fail(format!("selling needs '{k}' calibrated"));
        }
    }
    ctx.status("Fishing: selling at Captain Flarg");
    if ctx.cfg.webhook.status_messages {
        ctx.webhook_status(
            "Selling fish",
            &format!("Walking to Captain Flarg after {} catches.", st.casts_since_sell),
            crate::discord::messages::STATUS_GREY,
            false,
        );
    }
    if let Err(e) = fishing_shop::walk_until_open(ctx) {
        if matches!(e, Abort::Failed(_)) {
            // The fish stay for the next sale. Trying again after every catch would leave little time to fish.
            st.casts_since_sell = 0;
        }
        return Err(e);
    }
    sell_fish(ctx)?;
    st.casts_since_sell = 0;
    fishing_shop::buy_while_open(ctx)?;
    ctx.click_key("fishing_shop_close_button")?;
    ctx.shared.state.write().fishing_shop_open = false;
    ctx.sleep_ms(400)?;
    // Closing the shop ends the conversation, but if the shop never opened he is still talking.
    super::dialogue::close_if_open(ctx, "Captain Flarg")?;
    paths::play_named(ctx, "fishing_return").map_err(|e| match e {
        Abort::Failed(m) => Abort::Failed(format!("walking back to the fishing spot: {m}")),
        other => other,
    })?;
    ctx.sleep_ms(500)?;
    ctx.moved = false;
    Ok(())
}

/// Rounds of a sale without a change in your Fish Points after which nothing is left to sell.
const SOLD_OUT_ROUNDS: u32 = 3;

/// Tells from your Fish Points when a sale is over. It only trusts them once they went up during this
/// sale: before that, points that stay the same could also mean that they aren't shown right here.
#[derive(Default)]
struct SaleWatch {
    last: Option<u64>,
    went_up: bool,
    unchanged: u32,
}

impl SaleWatch {
    /// Take the points after a round (`None` = unreadable) and say whether the sale is over.
    fn over(&mut self, points: Option<u64>) -> bool {
        match (self.last, points) {
            (Some(last), Some(now)) if now == last => self.unchanged += 1,
            (Some(last), Some(now)) => {
                self.went_up |= now > last;
                self.unchanged = 0;
            }
            _ => self.unchanged = 0,
        }
        self.last = points.or(self.last);
        self.went_up && self.unchanged >= SOLD_OUT_ROUNDS
    }
}

/// Sell every fish in Captain Flarg's shop, which has to be open. Needs the [`SELL_REQUIRED`] entries.
pub(super) fn sell_fish(ctx: &mut Ctx) -> Step {
    let before = fishing_shop::points_shown(ctx)?;
    let mut watch = SaleWatch { last: before, ..SaleWatch::default() };
    if ctx.has_key("fishing_shop_sell_tab") {
        ctx.click_key("fishing_shop_sell_tab")?;
        ctx.sleep_ms(500)?;
    }
    for _ in 0..ctx.cfg.fishing.sells_per_visit.max(1) {
        ctx.click_key("fishing_shop_first_fish")?;
        ctx.sleep_ms(250)?;
        ctx.click_key("fishing_shop_sell_all_button")?;
        ctx.sleep_ms(800)?;
        ctx.click_key("fishing_confirm_sell_all_button")?;
        ctx.sleep_ms(1000)?;
        // Stop when the fish list is empty (no white text left).
        if ctx.has_key("fishing_shop_fish_region") {
            let r = ctx.region("fishing_shop_fish_region")?;
            if ctx.grab(r).is_some_and(|f| f.count_color([255, 255, 255], 3) < 5) {
                break;
            }
        }
        if watch.over(fishing_shop::glance_at_points(ctx)?) {
            break;
        }
        if !ctx.cfg.fishing.sell_all {
            continue;
        }
    }
    ctx.sold_fish = true;
    ctx.stat(Stat::FishSellTrip);
    let after = fishing_shop::points_shown(ctx)?;
    ctx.log(match (before, after) {
        (Some(b), Some(a)) => format!(
            "Captain Flarg: done selling fish, your Fish Points went from {} to {}",
            group_thousands(b),
            group_thousands(a)
        ),
        _ => "Captain Flarg: clicked through the sale, but couldn't read your Fish Points to check it".into(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays the reel minigame as measured against [`ReelControl`] reading frames that are a game
    /// frame late, and returns the share of game frames with the tip inside the zone. Measured on
    /// recordings: the tip sinks 120 px/s and a click lifts it `lift` px once the game draws it; the
    /// zone is 64 px wide, sits nearly still about 3/4 of the time and moves in bursts of up to
    /// ~365 px/s. A person reeling by hand kept the tip on the zone 84% of the time and caught both fish.
    fn simulate(lift: f64, seed: u64) -> f64 {
        let (left, right) = (759.0, 1162.0);
        let t0 = Instant::now();
        let mut control = ReelControl::new(Duration::from_millis(70));
        let mut rng = seed;
        let mut rand = move || {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 33) as f64 / (1u64 << 31) as f64
        };
        let (mut tip, mut zone, mut target): (f64, f64, f64) = (959.0, 927.0, 927.0);
        let mut rest = 0.5;
        let mut shown = (tip, zone); // what the last drawn frame shows
        let mut seen = shown; // what a capture sees (one game frame late)
        let mut clicks: Vec<f64> = Vec::new(); // when clicks reach the game
        let (mut inside, mut frames) = (0, 0);
        let step = 0.002; // controller loop every 2 ms
        let mut next_draw = 0.0;
        let mut t = 0.0;
        while t < 6.5 {
            if t >= next_draw {
                // One game frame (60 fps).
                let dt = 1.0 / 60.0;
                tip -= 120.0 * dt;
                for _ in clicks.iter().filter(|&&c| c <= t) {
                    tip += lift;
                }
                clicks.retain(|&c| c > t);
                tip = tip.clamp(left, right);
                // Rest, then ease towards a spot up to 160 px away (at most 350 px/s).
                if (zone - target).abs() < 1.0 {
                    rest -= dt;
                    if rest <= 0.0 {
                        target = (zone + (rand() - 0.5) * 320.0).clamp(left, right - 64.0);
                        rest = 0.3 + rand() * 0.8;
                    }
                }
                zone += ((target - zone) * 6.0 * dt).clamp(-350.0 * dt, 350.0 * dt);
                frames += 1;
                if tip >= zone && tip <= zone + 64.0 {
                    inside += 1;
                }
                seen = shown;
                shown = (tip, zone);
                next_draw += dt;
            }
            let now = t0 + Duration::from_secs_f64(t);
            if control.update(now, seen.0 as i32, (seen.1 as i32, seen.1 as i32 + 64)) {
                clicks.push(t + 0.010); // input reaches the game 10 ms later
            }
            t += step;
        }
        inside as f64 / frames as f64
    }

    #[test]
    fn reel_control_keeps_the_tip_on_the_zone() {
        for seed in 1..=5 {
            let share = simulate(40.0, seed);
            assert!(share >= 0.85, "seed {seed}: tip on the zone {:.0}% of the time", share * 100.0);
        }
        // A weaker or stronger rod (or a misjudged lift) still mostly works.
        for lift in [28.0, 52.0] {
            let share = simulate(lift, 7);
            assert!(share >= 0.7, "lift {lift}: tip on the zone {:.0}% of the time", share * 100.0);
        }
    }

    #[test]
    fn reel_control_waits_for_a_click_to_show() {
        let t0 = Instant::now();
        let ms = |v: u64| t0 + Duration::from_millis(v);
        let mut c = ReelControl::new(Duration::from_millis(20));
        assert!(c.update(ms(0), 900, (950, 1014)));
        // The next frames still show the old position: no second click.
        assert!(!c.update(ms(30), 898, (950, 1014)));
        assert!(!c.update(ms(60), 896, (950, 1014)));
        // The lift shows: click again while still below the zone.
        assert!(c.update(ms(80), 935, (950, 1014)));
        // In the zone's upper part: no click.
        assert!(!c.update(ms(200), 990, (950, 1014)));
        // Never shown (click lost): try again after 150 ms.
        let mut c = ReelControl::new(Duration::from_millis(20));
        assert!(c.update(ms(0), 900, (950, 1014)));
        assert!(!c.update(ms(140), 885, (950, 1014)));
        assert!(c.update(ms(160), 883, (950, 1014)));
    }

    #[test]
    fn a_sale_is_over_when_the_points_stop_going_up() {
        let rounds = |before: Option<u64>, points: &[Option<u64>]| {
            let mut watch = SaleWatch { last: before, ..SaleWatch::default() };
            points.iter().position(|p| watch.over(*p)).map(|i| i + 1)
        };
        // Two kinds of fish, then nothing.
        assert_eq!(rounds(Some(10), &[Some(900), Some(1500), Some(1500), Some(1500), Some(1500)]), Some(5));
        // A round that didn't register is no reason to stop.
        assert_eq!(rounds(Some(10), &[Some(900), Some(900), Some(900), Some(1500), Some(1500)]), None);
        // Points that never went up, or can't be read, say nothing: all rounds are played.
        assert_eq!(rounds(Some(10), &[Some(10); 20]), None);
        assert_eq!(rounds(None, &[None; 20]), None);
        assert_eq!(rounds(Some(10), &[Some(900), None, Some(900), Some(900), None, Some(900)]), None);
    }

    /// A reel that read `readings`, one capture every 30 ms.
    fn reel_reading(readings: &[f32]) -> Reel {
        let t0 = Instant::now();
        let mut r = Reel::default();
        for (i, p) in readings.iter().enumerate() {
            r.note_progress(*p, t0 + Duration::from_millis(30 * i as u64));
        }
        r
    }

    #[test]
    fn a_bar_greying_out_at_the_end_is_still_a_catch() {
        // As in the saved reels: full early on, then grey (read as empty) as the minigame closes.
        assert!(reel_reading(&[0.0, 0.4, 1.0, 1.0, 0.0]).caught());
        assert!(reel_reading(&[0.4, 1.0, 1.0, 0.0, 0.0, 0.0]).caught());
        assert!(reel_reading(&[0.4, 1.0, 1.0, 1.0]).caught());
    }

    #[test]
    fn a_fish_that_got_away_is_not_a_catch() {
        // Never reached the red line, greying out or not.
        assert!(!reel_reading(&[0.2, 0.5, 0.6, 0.0]).caught());
        assert!(!reel_reading(&[0.0, 0.0, 0.0]).caught());
        // Reached it, then slid back before the end.
        let sliding: Vec<f32> = (0..=40).map(|i| 1.0 - i as f32 * 0.02).collect();
        assert!(!reel_reading(&sliding).caught());
    }

    #[test]
    fn a_low_reading_that_lasts_replaces_a_wrong_high_one() {
        let mut readings = vec![1.0];
        readings.extend([0.3; 20]);
        assert!(!reel_reading(&readings).caught());
    }
}
