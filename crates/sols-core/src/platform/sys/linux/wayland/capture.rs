//! Screen capture: the monitor the user shared with the macro.

use std::sync::atomic::{AtomicBool, Ordering};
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

/// Getting a screen back that was shared before.
struct Retry {
    at: Instant,
    tries: u32,
}

static RETRY: Mutex<Option<Retry>> = Mutex::new(None);

/// How long to wait before the nth try.
fn pause(tries: u32) -> Duration {
    Duration::from_secs([5, 15, 30, 60, 120].get(tries as usize).copied().unwrap_or(300))
}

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

/// Is there no picture of the screen at the moment?
pub fn is_blind() -> bool {
    shared().is_none()
}

/// Whether a lost screen should be asked for again. It's only needed while the macro runs, and somebody who ends the
/// sharing while it's stopped wants it to stay that way.
static WANTED: AtomicBool = AtomicBool::new(false);

pub fn set_wanted(wanted: bool) {
    WANTED.store(wanted, Ordering::Relaxed);
}

/// Did the compositor end the stream (it restarted, a monitor went off), or somebody stop the sharing? Returns whether
/// it's time to call [`get_back`].
pub fn check_lost() -> bool {
    if shared().is_some_and(|s| s.stream.is_lost()) {
        tracing::warn!("the screen is no longer shared");
        *STATE.lock() = State::Failed("The screen is no longer shared with the macro.".into());
        retry_after(0);
    }
    WANTED.load(Ordering::Relaxed) && RETRY.lock().as_ref().is_some_and(|r| Instant::now() >= r.at)
}

/// Plan the next try. Without a saved permission each one would open the dialog, so then it's left to the user.
fn retry_after(tries: u32) {
    *RETRY.lock() = token_file().exists().then(|| Retry { at: Instant::now() + pause(tries), tries });
}

/// Ask for the screen that was lost.
pub fn get_back() {
    let Some(tries) = RETRY.lock().take().map(|r| r.tries + 1) else { return };
    if request(false, tries).is_ok() {
        tracing::info!("the screen is shared again");
    }
}

/// Ask the desktop for the monitor Roblox is on, and start reading it. Blocks while the dialog is
/// open. `choose` shows the dialog even if a monitor was chosen before.
pub fn start(choose: bool) -> Result<(), String> {
    request(choose, 0)
}

fn request(choose: bool, tries: u32) -> Result<(), String> {
    let before = {
        let mut state = STATE.lock();
        if matches!(*state, State::Asking) {
            return Err("The desktop is already asking which screen to share.".into());
        }
        std::mem::replace(&mut *state, State::Asking)
    };
    let bus = super::bus().ok_or_else(|| PortalError::Failed("its message bus, D-Bus, can't be reached".into()));
    let result = bus.and_then(|conn| {
        if let State::On(old) = before {
            old.share.close(conn);
        }
        share(conn, choose)
    });
    match result {
        Ok(s) => {
            *RETRY.lock() = None;
            *STATE.lock() = State::On(Arc::new(s));
            Ok(())
        }
        Err(e) => {
            // Somebody who closes the dialog doesn't want to be asked again.
            if e == PortalError::Dismissed {
                *RETRY.lock() = None;
            } else {
                retry_after(tries);
            }
            let text = message(e);
            tracing::warn!("screen sharing: {text}");
            *STATE.lock() = State::Failed(text.clone());
            Err(text)
        }
    }
}

fn message(e: PortalError) -> String {
    match e {
        PortalError::Dismissed => "The macro may not see the screen, because the dialog was closed.".into(),
        PortalError::Missing => "This desktop can't share the screen yet. Install its desktop portal \
            (xdg-desktop-portal-kde, -gnome, -hyprland or -wlr), then log out and back in."
            .into(),
        PortalError::NoAnswer => "Nobody answered the question which screen the macro may see, or the desktop portal \
            hangs."
            .into(),
        PortalError::Failed(e) => format!("The desktop didn't share the screen ({e})."),
    }
}

fn share(conn: &Connection, choose: bool) -> Result<Shared, PortalError> {
    let token = if choose { None } else { std::fs::read_to_string(token_file()).ok() };
    let share = portal::share_screen(conn, token.as_deref().map(str::trim))?;
    match &share.token {
        Some(t) => {
            let _ = crate::util::atomic_write(&token_file(), t.as_bytes());
        }
        None => {
            let _ = std::fs::remove_file(token_file());
        }
    }
    let stream = share.pipewire(conn).and_then(|fd| Stream::open(fd, share.node).map_err(PortalError::Failed));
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

/// End the sharing the way the desktop does.
#[cfg(test)]
pub fn end_sharing() {
    shared().expect("a shared screen").share.close(super::bus().unwrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_screen_is_asked_for_less_and_less_often() {
        assert_eq!([0, 1, 2, 3, 4, 5, 99].map(|n| pause(n).as_secs()), [5, 15, 30, 60, 120, 300, 300]);
    }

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
