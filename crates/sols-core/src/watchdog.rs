//! What to do when Roblox isn't in the game: wait, press Start, or relaunch. The supervisor asks once a second
//! while the macro runs.
//!
//! [`decide`] only looks at what it's given, so every situation can be tested without Roblox. All times are the
//! Roblox log's.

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
/// Roblox may stay outside the game for this long: on its home page, or in an error window.
const OUTSIDE_LIMIT: Duration = Duration::minutes(5);

pub fn decide(v: &View, cfg: &RelaunchConfig) -> Action {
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
        && v.pressed_at.is_none_or(|pressed| pressed < at)
    {
        return Action::PressStart;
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_title_screen() {
        let v = view(SessionState::Menu, 39);
        assert_eq!(act(v.clone()), Action::Wait);
        assert_eq!(act(View { now: t(40), ..v.clone() }), Action::PressStart);
        assert_eq!(act(View { now: t(60), pressed_at: Some(t(40)), ..v.clone() }), Action::Wait);
        // Pressed the last time it was on the title screen.
        assert_eq!(act(View { now: t(60), pressed_at: Some(t(-500)), ..v }), Action::PressStart);
    }
}
