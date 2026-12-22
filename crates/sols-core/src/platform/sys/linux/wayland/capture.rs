//! Screen capture: the monitor the user shared with the macro.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use zbus::blocking::Connection;

use super::display::display;
use super::geometry::{Area, Screen};
use super::pipewire::Stream;
use super::portal::{self, PortalError, Share};
use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

struct Shared {
    stream: Stream,
    share: Share,
    since: Instant,
    /// Which monitor it is, found when its first picture is there.
    monitor: OnceLock<Monitor>,
}

struct Monitor {
    /// Its name, if it could be told, so a change of its place or scale is noticed.
    output: Option<String>,
    /// Where it was when it was shared.
    area: Area,
}

impl Shared {
    fn monitor(&self, px: (i32, i32)) -> &Monitor {
        self.monitor.get_or_init(|| {
            let outputs = display().map(|d| d.outputs()).unwrap_or_default();
            let outputs: Vec<(String, Area)> = outputs.into_iter().map(|o| (o.name, o.area)).collect();
            let output = find_output(&outputs, self.share.area, px);
            let whole = Area::new(0.0, 0.0, px.0 as f64, px.1 as f64);
            let area = output.as_ref().map(|o| o.1).or(self.share.area).unwrap_or(whole);
            tracing::info!("the shared screen is {output:?}: {px:?} pixels at {area:?}");
            Monitor { output: output.map(|o| o.0).filter(|n| !n.is_empty()), area }
        })
    }
}

#[derive(Clone)]
enum State {
    /// Not asked yet.
    Off,
    /// The desktop's dialog is open.
    Asking,
    On(Arc<Shared>),
    /// Why there is no picture, in words for the user.
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Off);

fn token_file() -> std::path::PathBuf {
    crate::util::data_dir().join("shared-screen.txt")
}

fn shared() -> Option<Arc<Shared>> {
    match &*STATE.lock() {
        State::On(s) => Some(s.clone()),
        _ => None,
    }
}

/// The shared monitor, once its first picture is there.
pub fn screen() -> Option<Screen> {
    let s = shared()?;
    let px = s.stream.size()?;
    let m = s.monitor(px);
    let live = m.output.as_ref().and_then(|name| display()?.outputs().into_iter().find(|o| o.name == *name));
    Some(Screen { px, area: live.map_or(m.area, |o| o.area) })
}

/// The name of the shared monitor.
pub fn output() -> Option<String> {
    let s = shared()?;
    s.monitor(s.stream.size()?).output.clone()
}

pub fn grab(r: Rect) -> Option<Frame> {
    shared()?.stream.grab(r)
}

/// Has the screen been shared for a while without a picture of it? Some compositors send the first
/// one when something on the screen changes, so that alone is no problem.
pub fn is_blank() -> bool {
    shared().is_some_and(|s| s.since.elapsed() > Duration::from_secs(10) && s.stream.size().is_none())
}

/// What keeps the macro from seeing the screen, for the user. `None` while it works or is starting.
pub fn problem() -> Option<String> {
    match &*STATE.lock() {
        State::Failed(e) => Some(e.clone()),
        _ => None,
    }
}

/// Did the compositor end the stream, or the user stop the sharing? Then the macro has to ask again.
pub fn check_lost() {
    if shared().is_some_and(|s| s.stream.is_lost()) {
        *STATE.lock() = State::Failed("The screen is no longer shared with the macro.".into());
    }
}

/// Ask the desktop for the monitor Roblox is on, and start reading it. Blocks while the dialog is
/// open. `choose` shows the dialog even if a monitor was chosen before.
pub fn start(choose: bool) -> Result<(), String> {
    let before = {
        let mut state = STATE.lock();
        if matches!(*state, State::Asking) {
            return Err("The desktop is already asking which screen to share.".into());
        }
        std::mem::replace(&mut *state, State::Asking)
    };
    let result = super::bus().ok_or("The desktop's message bus (D-Bus) can't be reached.".into()).and_then(|conn| {
        if let State::On(old) = before {
            old.share.close(conn);
        }
        share(conn, choose)
    });
    if let Err(e) = &result {
        tracing::warn!("screen sharing: {e}");
    }
    let (state, result) = match result {
        Ok(s) => (State::On(Arc::new(s)), Ok(())),
        Err(e) => (State::Failed(e.clone()), Err(e)),
    };
    *STATE.lock() = state;
    result
}

fn message(e: PortalError) -> String {
    match e {
        PortalError::Dismissed => "The macro may not see the screen, because the dialog was closed.".into(),
        PortalError::Missing => "This desktop can't share the screen yet. Install its desktop portal \
            (xdg-desktop-portal-kde, -gnome, -hyprland or -wlr), then log out and back in."
            .into(),
        PortalError::Failed(e) => format!("The desktop didn't share the screen ({e})."),
    }
}

fn share(conn: &Connection, choose: bool) -> Result<Shared, String> {
    let token = if choose { None } else { std::fs::read_to_string(token_file()).ok() };
    let share = portal::share_screen(conn, token.as_deref().map(str::trim)).map_err(message)?;
    match &share.token {
        Some(t) => {
            let _ = crate::util::atomic_write(&token_file(), t.as_bytes());
        }
        None => {
            let _ = std::fs::remove_file(token_file());
        }
    }
    let stream = share.pipewire(conn).map_err(message).and_then(|fd| Stream::open(fd, share.node));
    let stream = stream.inspect_err(|_| share.close(conn))?;
    Ok(Shared { stream, share, since: Instant::now(), monitor: OnceLock::new() })
}

/// Which monitor was shared: the one at that place, the only one, or the only one of that shape.
fn find_output(outputs: &[(String, Area)], area: Option<Area>, px: (i32, i32)) -> Option<(String, Area)> {
    if let Some(a) = area
        && let Some(o) = outputs.iter().find(|(_, o)| (o.x, o.y) == (a.x, a.y))
    {
        return Some(o.clone());
    }
    if let [only] = outputs {
        return Some(only.clone());
    }
    let shape = px.0 as f64 / px.1 as f64;
    let mut alike = outputs.iter().filter(|(_, o)| (o.w / o.h - shape).abs() < 0.01);
    match (alike.next(), alike.next()) {
        (Some(o), None) => Some(o.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_shared_output() {
        let left = ("DP-1".to_string(), Area::new(0.0, 0.0, 1920.0, 1080.0));
        let right = ("DP-2".to_string(), Area::new(1920.0, 0.0, 2560.0, 1080.0));
        let both = [left.clone(), right.clone()];
        // By its place.
        assert_eq!(find_output(&both, Some(right.1), (2560, 1080)), Some(right.clone()));
        // Without one: by its shape, also when it's scaled.
        assert_eq!(find_output(&both, None, (3840, 1620)), Some(right));
        assert_eq!(find_output(&both[..1], None, (800, 600)), Some(left.clone()));
        // Two monitors alike: no guess.
        let twin = ("DP-3".to_string(), Area::new(1920.0, 0.0, 1920.0, 1080.0));
        assert_eq!(find_output(&[left, twin], None, (1920, 1080)), None);
    }
}
