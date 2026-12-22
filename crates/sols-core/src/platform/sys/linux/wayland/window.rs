//! The Sober window, as the compositor describes it.

use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::capture;
use super::compositor::{Win, compositor};
use crate::config::calibration::Rect;
use crate::platform::setup::SetupAction;
use crate::platform::sys::{is_sober_class, is_sober_title};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoberWindow {
    id: u128,
}

/// The windows are asked for several times in a row for one action: remember them for a moment.
const FRESH: Duration = Duration::from_millis(25);
static LAST: Mutex<Option<(Instant, Vec<Win>)>> = Mutex::new(None);

fn windows() -> Vec<Win> {
    let mut last = LAST.lock();
    if let Some((at, windows)) = &*last
        && at.elapsed() < FRESH
    {
        return windows.clone();
    }
    let windows = compositor().and_then(|c| c.windows().inspect_err(|e| tracing::debug!("windows: {e}")).ok());
    let mut windows = windows.unwrap_or_default();
    windows.retain(|w| is_sober_class(&w.class) || is_sober_title(&w.title));
    *last = Some((Instant::now(), windows.clone()));
    windows
}

fn forget() {
    *LAST.lock() = None;
}

/// The largest one, preferring one that is on screen.
fn pick(windows: &[Win]) -> Option<&Win> {
    windows.iter().max_by_key(|w| (!w.minimized, w.area.map_or(0, |a| (a.w * a.h) as i64)))
}

pub fn find() -> Option<SoberWindow> {
    pick(&windows()).map(|w| SoberWindow { id: w.id })
}

/// Is there a Sober window the macro can't work with? In words for the user, with what helps.
pub fn problem() -> Option<(&'static str, Option<SetupAction>)> {
    let windows = windows();
    let w = pick(&windows).filter(|w| !w.minimized)?;
    let choose = Some(SetupAction::ShareScreen);
    if capture::is_blank() {
        return Some(("The screen is shared with the macro, but no picture of it arrives.", choose));
    }
    let Some(area) = w.area else {
        let text = "This desktop doesn't tell where the Roblox window is. Put Roblox in fullscreen (F11), where it \
                    covers the whole screen.";
        return (!w.fullscreen).then_some((text, None));
    };
    let elsewhere = !capture::screen()?.area.contains(area.x + area.w / 2.0, area.y + area.h / 2.0);
    elsewhere.then_some(("Roblox is on another screen than the one shared with the macro.", choose))
}

impl SoberWindow {
    fn win(&self) -> Option<Win> {
        windows().into_iter().find(|w| w.id == self.id)
    }

    pub fn is_valid(&self) -> bool {
        self.win().is_some()
    }

    pub fn client_rect(&self) -> Option<Rect> {
        let (w, screen) = (self.win()?, capture::screen()?);
        let rect = match w.area {
            // Exactly the monitor, whatever the compositor's rounding.
            _ if w.fullscreen && w.area.is_none_or(|a| screen.area.contains(a.x + a.w / 2.0, a.y + a.h / 2.0)) => {
                screen.rect()
            }
            Some(a) => screen.to_px(a),
            None => return None,
        };
        rect.is_valid().then_some(rect)
    }

    pub fn monitor_rect(&self) -> Option<Rect> {
        capture::screen().map(|s| s.rect())
    }

    pub fn is_foreground(&self) -> bool {
        self.win().is_some_and(|w| w.active)
    }

    pub fn is_minimized(&self) -> bool {
        self.win().is_some_and(|w| w.minimized)
    }

    pub fn is_maximized(&self) -> bool {
        self.win().is_some_and(|w| w.maximized || w.fullscreen)
    }

    pub fn maximize(&self) {
        self.ask(|c, id| c.maximize(id));
    }

    pub fn restore(&self) {
        self.ask(|c, id| c.activate(id));
    }

    pub fn focus(&self) -> bool {
        if self.is_foreground() && !self.is_minimized() {
            return true;
        }
        self.ask(|c, id| c.activate(id));
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(30));
            if self.is_foreground() {
                return true;
            }
        }
        false
    }

    fn ask(&self, f: impl FnOnce(&dyn super::compositor::Compositor, u128) -> Result<(), String>) {
        if let Some(Err(e)) = compositor().map(|c| f(c, self.id)) {
            tracing::warn!("the Roblox window: {e}");
        }
        forget();
    }
}

#[cfg(test)]
mod tests {
    use super::super::geometry::Area;
    use super::*;

    #[test]
    fn picks_the_window() {
        let win = |id, w: f64, minimized| Win {
            id,
            area: Some(Area::new(0.0, 0.0, w, 100.0)),
            minimized,
            ..Default::default()
        };
        let list = [win(1, 300.0, false), win(2, 800.0, false), win(3, 1920.0, true)];
        assert_eq!(pick(&list).map(|w| w.id), Some(2));
        assert_eq!(pick(&list[2..]).map(|w| w.id), Some(3));
        assert_eq!(pick(&[]), None);
    }
}
