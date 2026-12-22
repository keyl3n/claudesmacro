//! Events produced by the Roblox log pipeline.

use chrono::{DateTime, Utc};

/// How strongly a log line indicates that the client lost its server connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisconnectStrength {
    /// Also seen during normal teleports; only start a recovery window.
    Suspicion,
    /// A real connection error (reason 277, error codes, failed joins).
    Strong,
}

/// Raw, stateless facts extracted from one log line (see [`crate::roblox::parser`]).
#[derive(Clone, Debug, PartialEq)]
pub enum LogFact {
    /// A `[BloxstrapRPC]` SetRichPresence message.
    Rpc {
        biome: Option<String>,
        state: Option<String>,
    },
    Joining {
        job_id: String,
    },
    /// Sober finished starting; a link it was started with is handled right after.
    ClientStarted,
    EnteredPlaySession,
    Teleported,
    LeftGame,
    Disconnect {
        strength: DisconnectStrength,
        line: String,
    },
    RejoinFailed {
        line: String,
    },
    /// A known merchant asset id appeared (hosts-file trick).
    MerchantAsset {
        merchant: String,
        asset_id: String,
    },
    /// An asset failed to load but its id is not a known merchant (debug aid).
    UnmatchedAsset {
        asset_id: String,
        line: String,
    },
}

/// Client session state derived from the RPC `state` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Unknown,
    /// Loading / joining a server.
    Joining,
    /// "In Main Menu" (place loaded, Start not pressed yet).
    Menu,
    /// In the game (RPC state "Equipped ...").
    InGame,
}

impl SessionState {
    pub fn label(self) -> &'static str {
        match self {
            SessionState::Unknown => "Unknown",
            SessionState::Joining => "Joining",
            SessionState::Menu => "Main menu",
            SessionState::InGame => "In game",
        }
    }
}

/// Higher-level, stateful events produced by [`crate::roblox::interpreter::LogInterpreter`].
#[derive(Clone, Debug, PartialEq)]
pub enum GameEvent {
    BiomeStarted {
        biome: String,
        at: DateTime<Utc>,
        /// The biome was already active when we joined (not witnessed spawning).
        at_join: bool,
    },
    BiomeEnded {
        biome: String,
        started: DateTime<Utc>,
        at: DateTime<Utc>,
    },
    AuraChanged {
        from: Option<String>,
        to: Option<String>,
        at: DateTime<Utc>,
        /// Inside the seeding window right after a join (not a roll).
        seeding: bool,
    },
    Session {
        state: SessionState,
        at: DateTime<Utc>,
    },
    Joining {
        job_id: String,
        at: DateTime<Utc>,
    },
    Disconnect {
        strength: DisconnectStrength,
        line: String,
        at: DateTime<Utc>,
    },
    RejoinFailed {
        line: String,
        at: DateTime<Utc>,
    },
    Merchant {
        merchant: String,
        at: DateTime<Utc>,
        source: MerchantSource,
    },
    /// Eden's message showed up in the chat (see `automation::eden`).
    Eden {
        at: DateTime<Utc>,
    },
    UnmatchedAsset {
        asset_id: String,
        line: String,
        at: DateTime<Utc>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MerchantSource {
    Logs,
    ChatOcr,
}

impl GameEvent {
    pub fn at(&self) -> DateTime<Utc> {
        match self {
            GameEvent::BiomeStarted { at, .. }
            | GameEvent::BiomeEnded { at, .. }
            | GameEvent::AuraChanged { at, .. }
            | GameEvent::Session { at, .. }
            | GameEvent::Joining { at, .. }
            | GameEvent::Disconnect { at, .. }
            | GameEvent::RejoinFailed { at, .. }
            | GameEvent::Merchant { at, .. }
            | GameEvent::Eden { at }
            | GameEvent::UnmatchedAsset { at, .. } => *at,
        }
    }

    /// One-line human description for logs and the GUI.
    pub fn describe(&self) -> String {
        match self {
            GameEvent::BiomeStarted { biome, at_join, .. } => {
                if *at_join {
                    format!("Biome present at join: {biome}")
                } else {
                    format!("Biome started: {biome}")
                }
            }
            GameEvent::BiomeEnded { biome, started, at } => format!(
                "Biome ended: {biome} ({})",
                crate::util::fmt_duration((*at - *started).num_seconds().max(0) as u64)
            ),
            GameEvent::AuraChanged { from, to, seeding, .. } => format!(
                "Equipped aura: {} -> {}{}",
                from.as_deref().unwrap_or("none"),
                to.as_deref().unwrap_or("none"),
                if *seeding { " (join)" } else { "" }
            ),
            GameEvent::Session { state, .. } => format!("Session: {}", state.label()),
            GameEvent::Joining { job_id, .. } => format!("Joining server {job_id}"),
            GameEvent::Disconnect { strength, line, .. } => format!("Disconnect ({strength:?}): {line}"),
            GameEvent::RejoinFailed { line, .. } => format!("Rejoin failed: {line}"),
            GameEvent::Merchant { merchant, source, .. } => format!("Merchant: {merchant} ({source:?})"),
            GameEvent::Eden { .. } => "Eden appeared in The Limbo".into(),
            GameEvent::UnmatchedAsset { asset_id, .. } => format!("Unmatched failed asset {asset_id}"),
        }
    }
}
