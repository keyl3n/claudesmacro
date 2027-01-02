//! Turns [`LogFact`]s into [`GameEvent`]s (biome start/end, aura changes, session state).
//!
//! Rules (validated on the user's logs):
//! - The RPC repeats; only changes matter.
//! - In the main menu the RPC always reports NORMAL, so biomes are only tracked while in game.
//! - A biome ends when a different biome is reported.
//! - Limbo isn't a biome: if it's ever reported as one, the biome stays what it was.
//! - Right after a join the RPC goes `Equipped _None_` -> saved aura and reports the current biome;
//!   changes inside the seeding window are flagged so they are not announced as rolls/spawns.

use chrono::{DateTime, Duration, Utc};

use crate::data::biomes;
use crate::events::{DisconnectStrength, GameEvent, LogFact, MerchantSource, SessionState};
use crate::roblox::parser::{equipped_aura, is_main_menu};

/// The connection to the server is gone, or probably is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    /// When the first sign of it came.
    pub at: DateTime<Utc>,
    pub strength: DisconnectStrength,
    pub line: String,
}

pub struct LogInterpreter {
    session: SessionState,
    /// When the session became that.
    session_at: Option<DateTime<Utc>>,
    joined_at: Option<DateTime<Utc>>,
    /// Set until the game shows a sign of life again. A client that lost its connection says nothing about its
    /// session, which stays "in game".
    lost: Option<Lost>,
    in_game_since: Option<DateTime<Utc>>,
    biome: Option<(String, DateTime<Utc>)>,
    /// None = unknown (after start/join); Some(None) = nothing equipped.
    aura: Option<Option<String>>,
    seed_window: Duration,
    job_id: Option<String>,
}

impl LogInterpreter {
    pub fn new(seed_window_s: u32) -> Self {
        Self {
            session: SessionState::Unknown,
            session_at: None,
            joined_at: None,
            lost: None,
            in_game_since: None,
            biome: None,
            aura: None,
            seed_window: Duration::seconds(seed_window_s as i64),
            job_id: None,
        }
    }

    pub fn set_seed_window(&mut self, secs: u32) {
        self.seed_window = Duration::seconds(secs as i64);
    }

    pub fn session(&self) -> SessionState {
        self.session
    }

    pub fn session_at(&self) -> Option<DateTime<Utc>> {
        self.session_at
    }

    pub fn lost(&self) -> Option<&Lost> {
        self.lost.as_ref()
    }

    pub fn current_biome(&self) -> Option<(&str, DateTime<Utc>)> {
        self.biome.as_ref().map(|(b, t)| (b.as_str(), *t))
    }

    pub fn current_aura(&self) -> Option<&str> {
        self.aura.as_ref().and_then(|a| a.as_deref())
    }

    /// `None` = unknown, `Some(None)` = nothing equipped, `Some(Some(id))` = equipped aura.
    pub fn aura_state(&self) -> Option<Option<String>> {
        self.aura.clone()
    }

    pub fn job_id(&self) -> Option<&str> {
        self.job_id.as_deref()
    }

    pub fn in_game_since(&self) -> Option<DateTime<Utc>> {
        self.in_game_since
    }

    fn seeding(&self, at: DateTime<Utc>) -> bool {
        match self.in_game_since {
            Some(t) => at - t <= self.seed_window,
            None => true,
        }
    }

    fn set_session(&mut self, s: SessionState, at: DateTime<Utc>, out: &mut Vec<GameEvent>) {
        if self.session != s {
            self.session = s;
            self.session_at = Some(at);
            self.in_game_since = (s == SessionState::InGame).then_some(at);
            out.push(GameEvent::Session { state: s, at });
        }
    }

    /// The time of the first sign counts, but the clearest line.
    fn lose(&mut self, strength: DisconnectStrength, line: &str, at: DateTime<Utc>) {
        // Roblox cleans up the connection to the old server 2 to 7 seconds after it began to join the new one.
        let joining = self.joined_at.is_some_and(|t| at - t < Duration::seconds(30));
        if strength == DisconnectStrength::Suspicion && (joining || self.session == SessionState::Joining) {
            return;
        }
        match &mut self.lost {
            Some(lost) if strength == DisconnectStrength::Strong => {
                (lost.strength, lost.line) = (strength, line.to_string());
            }
            Some(_) => {}
            None => self.lost = Some(Lost { at, strength, line: line.to_string() }),
        }
    }

    pub fn feed(&mut self, fact: LogFact, at: DateTime<Utc>) -> Vec<GameEvent> {
        let mut out = Vec::new();
        match fact {
            LogFact::Rpc { biome, state } => {
                // Only a server that's connected sends these.
                self.lost = None;
                if let Some(state) = state.as_deref() {
                    if is_main_menu(state) {
                        self.set_session(SessionState::Menu, at, &mut out);
                        return out;
                    }
                    if let Some(aura) = equipped_aura(state) {
                        self.set_session(SessionState::InGame, at, &mut out);
                        let changed = self.aura.as_ref() != Some(&aura);
                        if changed {
                            let from = self.aura.clone().flatten();
                            let seeding = self.aura.is_none() || self.seeding(at);
                            self.aura = Some(aura.clone());
                            out.push(GameEvent::AuraChanged { from, to: aura, at, seeding });
                        }
                    }
                }
                if self.session == SessionState::InGame
                    && let Some(raw) = biome.filter(|b| !biomes::is_limbo(b))
                {
                    let name = biomes::canonical_name(&raw);
                    let same = self.biome.as_ref().map(|(b, _)| *b == name).unwrap_or(false);
                    if !same {
                        if let Some((prev, started)) = self.biome.take() {
                            out.push(GameEvent::BiomeEnded { biome: prev, started, at });
                        }
                        let at_join = self.seeding(at);
                        self.biome = Some((name.clone(), at));
                        out.push(GameEvent::BiomeStarted { biome: name, at, at_join });
                    }
                }
            }
            LogFact::Joining { job_id } => {
                self.job_id = Some(job_id.clone());
                self.aura = None;
                self.lost = None;
                self.joined_at = Some(at);
                self.set_session(SessionState::Joining, at, &mut out);
                out.push(GameEvent::Joining { job_id, at });
            }
            LogFact::Teleported => {
                self.set_session(SessionState::Joining, at, &mut out);
            }
            LogFact::EnteredPlaySession | LogFact::ClientStarted => {}
            LogFact::LeftGame => {
                self.set_session(SessionState::Unknown, at, &mut out);
            }
            LogFact::Disconnect { strength, line } => {
                self.lose(strength, &line, at);
                out.push(GameEvent::Disconnect { strength, line, at });
            }
            LogFact::RejoinFailed { line } => {
                self.lose(DisconnectStrength::Strong, &line, at);
                out.push(GameEvent::RejoinFailed { line, at });
            }
            LogFact::MerchantAsset { merchant, .. } => {
                out.push(GameEvent::Merchant { merchant, at, source: MerchantSource::Logs })
            }
            LogFact::UnmatchedAsset { asset_id, line } => out.push(GameEvent::UnmatchedAsset { asset_id, line, at }),
        }
        out
    }

    /// Forget the current biome (e.g. when Roblox closes) and end it at `at`.
    pub fn reset(&mut self, at: DateTime<Utc>) -> Vec<GameEvent> {
        let mut out = Vec::new();
        if let Some((prev, started)) = self.biome.take() {
            out.push(GameEvent::BiomeEnded { biome: prev, started, at });
        }
        self.aura = None;
        self.lost = None;
        self.set_session(SessionState::Unknown, at, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::LogFact::*;

    fn t(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap()
    }
    fn rpc(b: &str, s: &str) -> LogFact {
        Rpc { biome: Some(b.into()), state: Some(s.into()) }
    }

    #[test]
    fn join_then_roll_then_biome() {
        let mut i = LogInterpreter::new(15);
        assert!(matches!(
            i.feed(Joining { job_id: "j".into() }, t(0))[..],
            [GameEvent::Session { .. }, GameEvent::Joining { .. }]
        ));
        // Main menu shows NORMAL: no biome yet.
        let ev = i.feed(rpc("NORMAL", "In Main Menu"), t(5));
        assert_eq!(ev, vec![GameEvent::Session { state: SessionState::Menu, at: t(5) }]);
        assert!(i.current_biome().is_none());
        // Game starts ~20 s later: session, seeding aura + biome at join.
        let ev = i.feed(rpc("WINDY", "Equipped _None_"), t(25));
        assert!(ev.iter().any(|e| matches!(e, GameEvent::AuraChanged { seeding: true, .. })));
        assert!(ev.iter().any(|e| matches!(e, GameEvent::BiomeStarted { at_join: true, .. })));
        let ev = i.feed(rpc("WINDY", "Equipped \"Eden\""), t(26));
        assert!(matches!(ev[..], [GameEvent::AuraChanged { seeding: true, .. }]));
        // Repeats do nothing.
        assert!(i.feed(rpc("WINDY", "Equipped \"Eden\""), t(60)).is_empty());
        // Later: real roll and real biome change.
        let ev = i.feed(rpc("WINDY", "Equipped \"Gaze\""), t(100));
        assert!(matches!(&ev[..], [GameEvent::AuraChanged { seeding: false, to: Some(a), .. }] if a == "Gaze"));
        let ev = i.feed(rpc("GLITCHED", "Equipped \"Gaze\""), t(200));
        assert!(
            matches!(&ev[..], [GameEvent::BiomeEnded { biome, .. }, GameEvent::BiomeStarted { biome: b2, at_join: false, .. }] if biome == "Windy" && b2 == "Glitched")
        );
        assert_eq!(i.current_biome().map(|(b, _)| b), Some("Glitched"));
    }

    #[test]
    fn limbo_is_not_taken_for_a_biome() {
        let mut i = LogInterpreter::new(15);
        i.feed(Joining { job_id: "j".into() }, t(0));
        i.feed(rpc("WINDY", "Equipped \"Eden\""), t(20));
        for name in ["LIMBO", "THE LIMBO"] {
            assert!(i.feed(rpc(name, "Equipped \"Eden\""), t(100)).is_empty());
            assert_eq!(i.current_biome(), Some(("Windy", t(20))));
        }
        // The aura in the same report still counts.
        let ev = i.feed(rpc("LIMBO", "Equipped \"Gaze\""), t(110));
        assert!(matches!(ev[..], [GameEvent::AuraChanged { seeding: false, .. }]));
    }

    #[test]
    fn a_lost_connection_stays_lost_until_the_game_is_heard_of_again() {
        let strong = |line: &str| Disconnect { strength: DisconnectStrength::Strong, line: line.into() };
        let suspicion = |line: &str| Disconnect { strength: DisconnectStrength::Suspicion, line: line.into() };
        let mut i = LogInterpreter::new(15);
        i.feed(Joining { job_id: "j".into() }, t(0));
        i.feed(rpc("WINDY", "Equipped \"Eden\""), t(20));
        assert_eq!((i.session_at(), i.lost()), (Some(t(20)), None));
        // The session doesn't change, and further lines don't start the wait again.
        i.feed(suspicion("Client:Disconnect"), t(100));
        i.feed(strong("Sending disconnect with reason: 277"), t(101));
        i.feed(RejoinFailed { line: "rejoin attempt : 2".into() }, t(140));
        i.feed(suspicion("lost connection"), t(150));
        assert_eq!(i.session(), SessionState::InGame);
        let lost = i.lost().unwrap();
        assert_eq!((lost.at, lost.strength), (t(100), DisconnectStrength::Strong));
        assert_eq!(lost.line, "rejoin attempt : 2");
        // The game's own rejoin.
        i.feed(Joining { job_id: "k".into() }, t(200));
        assert_eq!(i.lost(), None);
        // A false alarm: the server is still heard of, also without any change.
        i.feed(rpc("WINDY", "Equipped \"Eden\""), t(230));
        i.feed(suspicion("lost connection"), t(300));
        assert!(i.lost().is_some());
        i.feed(rpc("WINDY", "Equipped \"Eden\""), t(301));
        assert_eq!(i.lost(), None);
        // Roblox closed.
        i.feed(strong("x"), t(400));
        i.reset(t(410));
        assert_eq!((i.session(), i.session_at(), i.lost()), (SessionState::Unknown, Some(t(410)), None));
    }

    /// The order in every rejoin of the live logs.
    #[test]
    fn the_old_connection_ending_is_no_disconnect() {
        let old = || Disconnect { strength: DisconnectStrength::Suspicion, line: "Client:Disconnect".into() };
        let mut i = LogInterpreter::new(15);
        i.feed(Joining { job_id: "j".into() }, t(0));
        i.feed(old(), t(3));
        assert_eq!(i.lost(), None);
        // Faster than the clean-up.
        i.feed(rpc("NORMAL", "In Main Menu"), t(4));
        i.feed(old(), t(7));
        assert_eq!(i.lost(), None);
        // A clear one counts at any time.
        i.feed(Disconnect { strength: DisconnectStrength::Strong, line: "error code: 277".into() }, t(8));
        assert_eq!(i.lost().map(|l| l.at), Some(t(8)));
    }

    /// What the logs in a folder say about the session: `ROBLOX_LOGS=folder cargo test -- --ignored replay_logs
    /// --nocapture`.
    #[test]
    #[ignore]
    fn replay_logs() {
        let Ok(dir) = std::env::var("ROBLOX_LOGS") else { return };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "log")) {
            let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
            let mut i = LogInterpreter::new(15);
            let mut last = (i.session(), None);
            println!("== {}", path.file_name().unwrap().to_string_lossy());
            for line in text.lines() {
                let Some(fact) = crate::roblox::parser::parse_line(line, &Default::default()) else { continue };
                let what = format!("{fact:?}");
                i.feed(fact, crate::roblox::parser::line_timestamp(line).unwrap());
                let now = (i.session(), i.lost().cloned());
                if now != last {
                    let what: String = what.chars().take(90).collect();
                    let at = i.lost().map(|l| l.at.format("%H:%M:%S").to_string());
                    println!(
                        "{} {:?} lost {at:?} after {what}",
                        line.chars().take(19).collect::<String>(),
                        i.session()
                    );
                    last = now;
                }
            }
        }
    }

    #[test]
    fn merchants_and_disconnects_pass_through() {
        let mut i = LogInterpreter::new(15);
        let ev = i.feed(MerchantAsset { merchant: "Mari".into(), asset_id: "1".into() }, t(1));
        assert!(matches!(&ev[..], [GameEvent::Merchant { merchant, .. }] if merchant == "Mari"));
        let ev = i.feed(Disconnect { strength: crate::events::DisconnectStrength::Strong, line: "x".into() }, t(2));
        assert_eq!(ev.len(), 1);
    }
}
