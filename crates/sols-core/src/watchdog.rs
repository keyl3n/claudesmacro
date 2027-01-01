//! What to do when Roblox isn't in the game: wait, press Start, or relaunch. The supervisor asks once a second
//! while the macro runs.
//!
//! [`decide`] only looks at what it's given, so every situation can be tested without Roblox. All times are the
//! Roblox log's.

use std::time::Instant;

use chrono::{DateTime, Duration, Utc};

use crate::config::RelaunchConfig;
use crate::events::{DisconnectStrength, SessionState};
use crate::roblox::interpreter::Lost;

/// What's known about Roblox right now.
#[derive(Clone, Debug)]
pub struct View {
    pub now: DateTime<Utc>,
    /// Whether the program runs. `None` when it doesn't, but isn't expected to either.
    pub running: Option<bool>,
    /// Since when both Roblox and the macro run.
    pub up_since: Option<DateTime<Utc>>,
    pub session: SessionState,
    pub session_at: Option<DateTime<Utc>>,
    /// The session was recognized in a Roblox log before. If it never was, "unknown" says nothing.
    pub log_known: bool,
    pub lost: Option<Lost>,
    /// When Start was last pressed because the game stayed on the title screen.
    pub pressed_at: Option<DateTime<Utc>>,
    /// There's a private server link to relaunch with.
    pub has_link: bool,
    pub failed: Option<Failed>,
}

/// The relaunches that failed since Roblox was last in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub times: u32,
    pub last: DateTime<Utc>,
}

/// How long to wait before the next relaunch after `failed` ones in a row.
pub fn pause_after(failed: u32, cfg: &RelaunchConfig) -> Duration {
    let first = i64::from(cfg.cooldown_s);
    Duration::seconds(match failed {
        0 => 0,
        1 => first,
        2 => first.max(60),
        3 => first.max(2 * 60),
        4 => first.max(5 * 60),
        5 => first.max(10 * 60),
        _ => first.max(15 * 60),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Wait,
    PressStart,
    /// Holds the reason.
    Relaunch(String),
    /// Nothing can be done about it, but the user should know.
    Warn(&'static str),
}

/// Joining a server takes 15 to 30 seconds, and a few minutes on a slow PC. Longer than this, it's stuck.
const JOINING_LIMIT: Duration = Duration::minutes(5);
/// Pressing Start takes a minute at most. If the game is still on the title screen this long after it was asked for,
/// it didn't work.
const PRESS_LIMIT: Duration = Duration::minutes(2);
/// While a relaunch isn't possible, Start is pressed again this long after the last time.
const PRESS_AGAIN: Duration = Duration::minutes(5);
/// Roblox may stay outside the game for this long: on its home page, or in an error window.
const OUTSIDE_LIMIT: Duration = Duration::minutes(5);

pub fn decide(v: &View, cfg: &RelaunchConfig) -> Action {
    let action = needed(v, cfg);
    let pausing = v.failed.is_some_and(|f| v.now - f.last < pause_after(f.times, cfg));
    if !matches!(action, Action::Relaunch(_)) || (v.has_link && !pausing) {
        return action;
    }
    let on_title_screen = v.running == Some(true) && v.session == SessionState::Menu && v.lost.is_none();
    if on_title_screen && v.pressed_at.is_some_and(|at| v.now - at >= PRESS_AGAIN) {
        return Action::PressStart;
    }
    if v.has_link {
        return Action::Wait;
    }
    Action::Warn(
        "Roblox isn't in the game, and the macro can't relaunch it without a valid private server link (General page)",
    )
}

/// [`decide`], if a relaunch always worked.
fn needed(v: &View, cfg: &RelaunchConfig) -> Action {
    let since = |t: DateTime<Utc>| v.now - t;
    let secs = |s: u32| Duration::seconds(i64::from(s));
    match v.running {
        Some(true) => {}
        Some(false) => return Action::Relaunch("Roblox closed".into()),
        None => return Action::Wait,
    }
    // A client that lost its connection still says that it's in the game. It gets time to rejoin by itself.
    if let Some(lost) = &v.lost {
        if since(lost.at) < secs(cfg.recovery_window_s) {
            return Action::Wait;
        }
        return Action::Relaunch(match lost.strength {
            DisconnectStrength::Strong => format!("disconnected ({})", lost.line),
            DisconnectStrength::Suspicion => format!("no rejoin after '{}'", lost.line),
        });
    }
    if v.session == SessionState::Joining && v.session_at.is_some_and(|at| since(at) >= JOINING_LIMIT) {
        return Action::Relaunch("stuck while joining a server".into());
    }
    if v.session == SessionState::Menu
        && let Some(at) = v.session_at
        && since(at) >= secs(cfg.menu_stuck_s)
    {
        return match v.pressed_at.filter(|pressed| *pressed >= at) {
            None => Action::PressStart,
            Some(pressed) if since(pressed) >= PRESS_LIMIT => Action::Relaunch("stuck in the main menu".into()),
            Some(_) => Action::Wait,
        };
    }
    if v.session == SessionState::Unknown
        && let Some(up) = v.up_since
        && since(v.session_at.map_or(up, |at| at.max(up))) >= OUTSIDE_LIMIT
    {
        return if v.log_known {
            Action::Relaunch("Roblox is open, but not in the game".into())
        } else {
            Action::Warn("Roblox is open, but its log doesn't show whether it's in the game, so the macro only waits")
        };
    }
    Action::Wait
}

/// Keeps track of whether the macro can see the screen. On Wayland the desktop can end the sharing at any time.
#[derive(Debug, Default)]
pub struct Sight {
    lost: Option<Instant>,
    told: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SightNews {
    Lost,
    Back,
}

/// The first try to get the screen back comes after 5 seconds. This leaves time for that one and the next.
const TELL_BLIND: std::time::Duration = std::time::Duration::from_secs(30);

impl Sight {
    /// Returns what the user should hear about.
    pub fn update(&mut self, blind: bool, now: Instant) -> Option<SightNews> {
        if !blind {
            self.lost = None;
            return std::mem::take(&mut self.told).then_some(SightNews::Back);
        }
        let long = now - *self.lost.get_or_insert(now) >= TELL_BLIND;
        (long && !std::mem::replace(&mut self.told, true)).then_some(SightNews::Lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_screen_is_reported_once() {
        let start = Instant::now();
        let at = |s: u64| start + std::time::Duration::from_secs(s);
        let mut sight = Sight::default();
        assert_eq!(sight.update(false, at(0)), None);
        // Back after the first try: nobody has to know.
        assert_eq!(sight.update(true, at(1)), None);
        assert_eq!(sight.update(true, at(20)), None);
        assert_eq!(sight.update(false, at(21)), None);
        // Gone for longer.
        assert_eq!(sight.update(true, at(100)), None);
        assert_eq!(sight.update(true, at(129)), None);
        assert_eq!(sight.update(true, at(130)), Some(SightNews::Lost));
        assert_eq!(sight.update(true, at(131)), None);
        assert_eq!(sight.update(false, at(500)), Some(SightNews::Back));
        assert_eq!(sight.update(false, at(501)), None);
    }

    fn t(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap()
    }

    fn lost(at: i64, strength: DisconnectStrength) -> Option<Lost> {
        Some(Lost { at: t(at), strength, line: "x".into() })
    }

    /// Roblox in `session` since second 0, looked at in second `now`.
    fn view(session: SessionState, now: i64) -> View {
        View {
            now: t(now),
            running: Some(true),
            up_since: Some(t(0)),
            session,
            session_at: Some(t(0)),
            log_known: true,
            lost: None,
            pressed_at: None,
            has_link: true,
            failed: None,
        }
    }

    fn act(v: View) -> Action {
        decide(&v, &RelaunchConfig { recovery_window_s: 180, menu_stuck_s: 40, ..Default::default() })
    }

    fn relaunch(why: &str) -> Action {
        Action::Relaunch(why.into())
    }

    #[test]
    fn all_is_well() {
        assert_eq!(act(view(SessionState::InGame, 100_000)), Action::Wait);
    }

    #[test]
    fn roblox_closed() {
        let v = view(SessionState::Unknown, 1);
        assert_eq!(act(View { running: Some(false), ..v.clone() }), relaunch("Roblox closed"));
        // It never ran, and the macro isn't supposed to start it.
        assert_eq!(act(View { running: None, ..v }), Action::Wait);
    }

    /// The session stays "in game" when the connection is lost there.
    #[test]
    fn a_disconnect_in_the_game() {
        use DisconnectStrength::{Strong, Suspicion};
        for session in [SessionState::InGame, SessionState::Menu, SessionState::Unknown] {
            let v = View { lost: lost(1000, Strong), ..view(session, 1179) };
            assert_eq!(act(v.clone()), Action::Wait, "{session:?}");
            assert_eq!(act(View { now: t(1180), ..v }), relaunch("disconnected (x)"), "{session:?}");
        }
        let v = View { lost: lost(1000, Suspicion), ..view(SessionState::InGame, 1180) };
        assert_eq!(act(v), relaunch("no rejoin after 'x'"));
    }

    /// What happened to Roblox before the macro was started, or even the program, counts like anything later.
    #[test]
    fn started_when_something_is_already_wrong() {
        let up_since = Some(t(5000));
        let v = View { up_since, lost: lost(1000, DisconnectStrength::Strong), ..view(SessionState::InGame, 5001) };
        assert_eq!(act(v), relaunch("disconnected (x)"));
        assert_eq!(act(View { up_since, ..view(SessionState::Menu, 5001) }), Action::PressStart);
        // It only just happened: Roblox gets its time to rejoin.
        let v = View { up_since, lost: lost(4990, DisconnectStrength::Strong), ..view(SessionState::InGame, 5001) };
        assert_eq!(act(v), Action::Wait);
    }

    /// Longer than the recovery window, which is for clients that don't rejoin at all.
    #[test]
    fn a_slow_join() {
        assert_eq!(act(view(SessionState::Joining, 299)), Action::Wait);
        assert_eq!(act(view(SessionState::Joining, 300)), relaunch("stuck while joining a server"));
    }

    #[test]
    fn outside_the_game() {
        let v = view(SessionState::Unknown, 299);
        assert_eq!(act(v.clone()), Action::Wait);
        let v = View { now: t(300), ..v };
        assert_eq!(act(v.clone()), relaunch("Roblox is open, but not in the game"));
        // No session at all since the program started.
        assert_eq!(act(View { session_at: None, ..v.clone() }), relaunch("Roblox is open, but not in the game"));
        // It left the game, or was started, less than 5 minutes ago.
        assert_eq!(act(View { session_at: Some(t(10)), ..v.clone() }), Action::Wait);
        assert_eq!(act(View { up_since: Some(t(10)), ..v.clone() }), Action::Wait);
        assert_eq!(act(View { up_since: None, ..v.clone() }), Action::Wait);
        // It may well be in the game.
        assert!(matches!(act(View { log_known: false, ..v }), Action::Warn(_)));
    }

    #[test]
    fn pauses_between_failed_relaunches() {
        let cfg = RelaunchConfig { cooldown_s: 30, ..Default::default() };
        let pauses: Vec<_> = (0..9).map(|n| pause_after(n, &cfg).num_seconds()).collect();
        assert_eq!(pauses, [0, 30, 60, 120, 300, 600, 900, 900, 900]);
        assert_eq!(pause_after(2, &RelaunchConfig { cooldown_s: 200, ..cfg }).num_seconds(), 200);

        let closed = |now, times| View {
            running: Some(false),
            failed: Some(Failed { times, last: t(1000) }),
            ..view(SessionState::Unknown, now)
        };
        assert_eq!(act(closed(1029, 1)), Action::Wait);
        assert_eq!(act(closed(1030, 1)), relaunch("Roblox closed"));
        assert_eq!(act(closed(1299, 4)), Action::Wait);
        assert_eq!(act(closed(1300, 4)), relaunch("Roblox closed"));
    }

    #[test]
    fn no_link_to_relaunch_with() {
        let v = View { running: Some(false), has_link: false, ..view(SessionState::Unknown, 1) };
        assert!(matches!(act(v), Action::Warn(_)));
        // Nothing to relaunch for.
        assert_eq!(act(View { has_link: false, ..view(SessionState::InGame, 1) }), Action::Wait);
        assert_eq!(act(View { has_link: false, ..view(SessionState::Menu, 50) }), Action::PressStart);
    }

    #[test]
    fn the_title_screen() {
        let v = view(SessionState::Menu, 39);
        assert_eq!(act(v.clone()), Action::Wait);
        assert_eq!(act(View { now: t(40), ..v.clone() }), Action::PressStart);
        assert_eq!(act(View { now: t(60), pressed_at: Some(t(40)), ..v.clone() }), Action::Wait);
        // Pressed the last time it was on the title screen.
        assert_eq!(act(View { now: t(60), pressed_at: Some(t(-500)), ..v.clone() }), Action::PressStart);
        // Pressing it didn't help.
        let v = View { pressed_at: Some(t(40)), ..v };
        assert_eq!(act(View { now: t(159), ..v.clone() }), Action::Wait);
        assert_eq!(act(View { now: t(160), ..v.clone() }), relaunch("stuck in the main menu"));
        // Neither did the relaunches, or there's no link for one.
        let paused = View { failed: Some(Failed { times: 6, last: t(1) }), ..v.clone() };
        let no_link = View { has_link: false, ..v };
        assert_eq!(act(View { now: t(339), ..paused.clone() }), Action::Wait);
        assert_eq!(act(View { now: t(340), ..paused }), Action::PressStart);
        assert!(matches!(act(View { now: t(339), ..no_link.clone() }), Action::Warn(_)));
        assert_eq!(act(View { now: t(340), ..no_link }), Action::PressStart);
    }
}
