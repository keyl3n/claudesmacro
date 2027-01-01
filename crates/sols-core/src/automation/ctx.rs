//! The action context handed to every automation step.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::config::calibration::{self, Rect};
use crate::engine::Shared;
use crate::events::SessionState;
use crate::platform::capture::{self, Frame};
use crate::platform::ocr::OcrOptions;
use crate::platform::window::{RobloxWindow, find_roblox_window};
use crate::platform::{input, keys, listener};
use crate::tracking::stats::Stat;

use super::control::RunState;

#[derive(Debug, Clone, PartialEq)]
pub enum Abort {
    /// Stop pressed / relaunch forced.
    Stopped,
    /// A higher-priority task is waiting.
    Preempted,
    /// The game joined a server again, so nothing is where the task left it.
    Rejoined,
    Failed(String),
}

impl std::fmt::Display for Abort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Abort::Stopped => write!(f, "stopped"),
            Abort::Preempted => write!(f, "preempted by a higher-priority task"),
            Abort::Rejoined => write!(f, "the game joined a server again in the middle of it"),
            Abort::Failed(m) => write!(f, "{m}"),
        }
    }
}

pub type Step<T = ()> = Result<T, Abort>;

pub fn fail<T>(msg: impl Into<String>) -> Step<T> {
    Err(Abort::Failed(msg.into()))
}

/// Whether the game joined a server since a task started (see `Ctx::joins`).
fn rejoined(at_start: Option<u32>, now: u32) -> bool {
    at_start.is_some_and(|n| n != now)
}

pub struct Ctx {
    pub shared: Arc<Shared>,
    /// Config snapshot taken when the task started.
    pub cfg: Arc<Config>,
    epoch: u64,
    prio: u8,
    preemptible: bool,
    /// How often the game had joined a server when the task started. `None`: the task gets it to join one.
    joins: Option<u32>,
    critical: u32,
    /// Manual "Run now"/test tasks also run while the macro is stopped.
    pub manual: bool,
    win: Option<RobloxWindow>,
    /// Set by flows that move the character (idle activity must re-run its setup).
    pub moved: bool,
    /// The fish were sold, so the count towards the next sale starts over.
    pub sold_fish: bool,
    /// A picture the task took for whoever queued it (the Discord bot's reply).
    pub screenshot: Option<Vec<u8>>,
    /// Text for whoever queued it, such as what the game said about a code.
    pub answer: Option<String>,
}

impl Ctx {
    pub fn new(shared: Arc<Shared>, prio: u8, preemptible: bool, manual: bool) -> Self {
        let cfg = shared.config.load_full();
        let epoch = shared.control.epoch();
        let joins = Some(shared.state.read().joins);
        Self {
            shared,
            cfg,
            epoch,
            prio,
            preemptible,
            joins,
            critical: 0,
            manual,
            win: None,
            moved: false,
            sold_fish: false,
            screenshot: None,
            answer: None,
        }
    }

    /// For the tasks that get Roblox into the game: a join doesn't end them.
    pub fn joining(mut self) -> Self {
        self.joins = None;
        self
    }

    fn epoch_ok(&self) -> Step {
        if self.shared.control.epoch() != self.epoch {
            return Err(Abort::Stopped);
        }
        Ok(())
    }

    /// Stop / pause / rejoin / preemption check. Call between steps.
    pub fn checkpoint(&mut self) -> Step {
        self.epoch_ok()?;
        loop {
            match self.shared.control.state() {
                RunState::Running => break,
                RunState::Stopped => {
                    if self.manual {
                        break;
                    }
                    return Err(Abort::Stopped);
                }
                RunState::Paused => {
                    input::release_all();
                    self.shared.set_detail("Paused");
                    self.shared.control.sleep(Duration::from_millis(250));
                    self.epoch_ok()?;
                }
            }
        }
        if rejoined(self.joins, self.shared.state.read().joins) {
            return Err(Abort::Rejoined);
        }
        if self.critical == 0 && self.preemptible && self.shared.control.pending() > self.prio {
            return Err(Abort::Preempted);
        }
        Ok(())
    }

    /// Run `f` without preemption (Stop, Pause and a rejoin still apply).
    pub fn critical<T>(&mut self, f: impl FnOnce(&mut Self) -> Step<T>) -> Step<T> {
        self.critical += 1;
        let r = f(self);
        self.critical -= 1;
        r
    }

    pub fn sleep_ms(&mut self, ms: u64) -> Step {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            self.checkpoint()?;
            self.shared.press_due_clip();
            let now = Instant::now();
            if now >= end {
                return Ok(());
            }
            let left = end - now;
            if left > Duration::from_millis(60) {
                self.shared.control.sleep(Duration::from_millis(50));
            } else {
                std::thread::sleep(left);
            }
        }
    }

    pub fn status(&self, text: impl Into<String>) {
        self.shared.set_detail(text);
    }

    pub fn log(&self, text: impl Into<String>) {
        self.shared.info(text);
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.shared.warn(text);
    }

    pub fn stat(&self, s: Stat<'_>) {
        self.shared.stats.lock().record(s);
    }

    pub fn session(&self) -> SessionState {
        self.shared.state.read().session
    }

    pub fn current_biome(&self) -> Option<String> {
        self.shared.state.read().biome.as_ref().map(|(b, _)| b.clone())
    }

    pub fn require_in_game(&mut self) -> Step {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.session() != SessionState::InGame {
            if Instant::now() > deadline {
                return fail("Roblox is not in game (main menu or loading)");
            }
            self.sleep_ms(250)?;
        }
        Ok(())
    }

    pub fn window(&mut self) -> Step<RobloxWindow> {
        if let Some(w) = self.win
            && w.is_valid()
        {
            return Ok(w);
        }
        match find_roblox_window() {
            Some(w) => {
                self.win = Some(w);
                Ok(w)
            }
            None => fail("Roblox window not found"),
        }
    }

    pub fn client(&mut self) -> Step<Rect> {
        let w = self.window()?;
        if w.is_minimized() {
            w.restore();
            self.sleep_ms(300)?;
        }
        w.client_rect().ok_or_else(|| Abort::Failed("could not read the Roblox window size".into()))
    }

    /// Wait until the user has not touched mouse/keyboard for the configured time.
    pub fn wait_user_idle(&mut self) -> Step {
        if !self.cfg.general.pause_while_user_active || self.manual {
            return Ok(());
        }
        let need = self.cfg.general.user_idle_secs.max(0.5) as f64;
        let mut waited = false;
        while listener::secs_since_user_input() < need {
            if !waited {
                self.status("Waiting for you to stop using the mouse/keyboard...");
                waited = true;
            }
            self.sleep_ms(250)?;
        }
        Ok(())
    }

    /// Bring Roblox to the foreground (after the user is idle).
    pub fn focus(&mut self) -> Step {
        self.wait_user_idle()?;
        let w = self.window()?;
        for _ in 0..5 {
            if w.focus() {
                return Ok(());
            }
            self.sleep_ms(200)?;
        }
        fail("could not bring Roblox to the foreground")
    }

    pub(super) fn ensure_focus(&mut self) -> Step {
        let w = self.window()?;
        if !w.is_foreground() {
            self.focus()?;
        }
        Ok(())
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.cfg.calibration.is_set(key)
    }

    /// Fail if one of these places isn't set, and say which.
    pub fn require_places(&self, keys: &[&str]) -> Step {
        match keys.iter().find(|k| !self.has_key(k)) {
            Some(key) => fail(calibration::not_set(key)),
            None => Ok(()),
        }
    }

    pub fn point(&mut self, key: &str) -> Step<(i32, i32)> {
        let client = self.client()?;
        self.cfg.calibration.point(key, client).ok_or_else(|| Abort::Failed(calibration::not_set(key)))
    }

    pub fn point_opt(&mut self, key: &str) -> Option<(i32, i32)> {
        let client = self.client().ok()?;
        self.cfg.calibration.point(key, client)
    }

    pub fn region(&mut self, key: &str) -> Step<Rect> {
        let client = self.client()?;
        self.cfg.calibration.region(key, client).ok_or_else(|| Abort::Failed(calibration::not_set(key)))
    }

    fn after_input(&self) {
        self.shared.last_macro_input_ms.store(crate::util::unix_now_ms(), Ordering::Relaxed);
    }

    pub fn click_xy(&mut self, x: i32, y: i32) -> Step {
        self.checkpoint()?;
        self.ensure_focus()?;
        if super::roll_question::is_at(self, x, y) {
            return fail("the game is asking whether to equip or delete an aura you rolled, right where to click");
        }
        input::click(x, y, Duration::from_millis(40));
        self.after_input();
        self.sleep_ms(80 + self.cfg.general.click_delay_ms as u64)
    }

    pub fn click_key(&mut self, key: &str) -> Step {
        let (x, y) = self.point(key)?;
        self.click_xy(x, y)
    }

    /// Click the middle of a calibrated region (a button that is also read with OCR).
    pub fn click_key_center(&mut self, key: &str) -> Step {
        let (x, y) = self.region(key)?.center();
        self.click_xy(x, y)
    }

    /// Tap a named key ("e", "esc", "enter"...).
    pub fn tap(&mut self, name: &str, hold_ms: u64) -> Step {
        self.checkpoint()?;
        self.ensure_focus()?;
        let vk = keys::vk_from_name(name).ok_or_else(|| Abort::Failed(format!("unknown key '{name}'")))?;
        input::tap(vk, Duration::from_millis(hold_ms));
        self.after_input();
        Ok(())
    }

    /// Tap keys that belong together, each followed by a wait (ms). Not even Stop comes in between, so keep it short.
    pub fn tap_together(&mut self, keys: &[(&str, u64)]) -> Step {
        let mut codes = Vec::new();
        for (name, wait) in keys {
            let vk = keys::vk_from_name(name).ok_or_else(|| Abort::Failed(format!("unknown key '{name}'")))?;
            codes.push((vk, Duration::from_millis(*wait)));
        }
        self.checkpoint()?;
        self.ensure_focus()?;
        let w = self.window()?;
        for (i, (vk, wait)) in codes.into_iter().enumerate() {
            if i > 0 && !w.is_foreground() {
                return fail("another window came to the front between two key presses");
            }
            input::tap(vk, Duration::from_millis(60));
            std::thread::sleep(wait);
        }
        self.after_input();
        self.checkpoint()
    }

    pub fn ctrl_a(&mut self) -> Step {
        self.checkpoint()?;
        self.ensure_focus()?;
        input::ctrl(0x41);
        self.after_input();
        Ok(())
    }

    pub fn type_text(&mut self, text: &str) -> Step {
        self.checkpoint()?;
        self.ensure_focus()?;
        input::type_text(text, Duration::from_millis(25));
        self.after_input();
        Ok(())
    }

    pub fn scroll(&mut self, clicks: i32, per_click_ms: u64) -> Step {
        self.checkpoint()?;
        self.ensure_focus()?;
        input::scroll(clicks, Duration::from_millis(per_click_ms));
        self.after_input();
        Ok(())
    }

    pub fn grab(&mut self, r: Rect) -> Option<Frame> {
        capture::grab(r)
    }

    pub fn ocr_rect(&mut self, r: Rect, opts: OcrOptions) -> Step<String> {
        let frame = capture::grab(r).ok_or_else(|| Abort::Failed("screen capture failed".into()))?;
        self.shared.ocr.read(&frame, opts).map_err(|e| Abort::Failed(format!("OCR failed: {e}")))
    }

    pub fn ocr_key(&mut self, key: &str, opts: OcrOptions) -> Step<String> {
        let r = self.region(key)?;
        self.ocr_rect(r, opts)
    }

    /// PNG of the Roblox client area.
    pub fn screenshot_png(&mut self) -> Option<Vec<u8>> {
        let r = self.client().ok()?;
        capture::grab(r).map(|f| f.to_png())
    }

    /// Save a screenshot of Roblox to the logs folder as `<name>-<time>-<why>.png`. Returns a note for the
    /// log line.
    pub fn save_shot(&mut self, name: &str, why: &str) -> String {
        let Some(png) = self.screenshot_png() else { return String::new() };
        self.save_png(&png, name, why)
    }

    /// [`Ctx::save_shot`] for a picture taken before.
    pub fn save_png(&self, png: &[u8], name: &str, why: &str) -> String {
        let file = format!("{name}-{}-{why}.png", chrono::Local::now().format("%Y%m%d-%H%M%S"));
        let path = crate::util::data_subdir("logs").join(file);
        match std::fs::write(&path, png) {
            Ok(()) => format!(" Screenshot: {}", path.display()),
            Err(_) => String::new(),
        }
    }

    pub fn webhook_status(&mut self, title: &str, desc: &str, color: u32, screenshot: bool) {
        let png = if screenshot { self.screenshot_png() } else { None };
        self.shared.send_status(title, desc, color, png);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_join_ends_a_task() {
        assert!(!rejoined(Some(2), 2));
        assert!(rejoined(Some(2), 3));
        // A relaunch, which waits for the join.
        assert!(!rejoined(None, 3));
    }
}
