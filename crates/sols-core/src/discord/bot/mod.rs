//! Discord bot remote control: slash commands handled inside the macro process.
//!
//! The bot connects out to the Discord Gateway (a WebSocket, so no port has to be opened) and only
//! listens for interactions (intents 0). Its slash commands are registered globally the first time
//! a token connects. Replies are embeds styled like the webhook messages.
//!
//! - [`gateway`]: the WebSocket session (heartbeats, resume, close codes).
//! - [`rest`]: Discord HTTP API calls (application info, command registration, replies).
//! - [`commands`]: command definitions, permission check and handlers.
//! - [`embeds`]: reply builders.

mod commands;
mod embeds;
mod gateway;
mod rest;

pub use commands::command_names;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::engine::Engine;

/// Connection state shown on the Discord bot page.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum BotStatus {
    #[default]
    Off,
    Connecting,
    Online {
        name: String,
        app_id: String,
    },
    /// Lost the connection or could not reach Discord; retrying.
    Retrying(String),
    /// Not retried until the token changes.
    Error(String),
}

impl BotStatus {
    pub fn label(&self) -> String {
        match self {
            BotStatus::Off => "Off".into(),
            BotStatus::Connecting => "Connecting...".into(),
            BotStatus::Online { name, .. } => format!("Online as {name}"),
            BotStatus::Retrying(why) => format!("Reconnecting ({why})"),
            BotStatus::Error(e) => format!("Error: {e}"),
        }
    }

    /// Link that adds the bot to a server (only known once it is online).
    pub fn invite_url(&self) -> Option<String> {
        match self {
            BotStatus::Online { app_id, .. } => {
                Some(format!("https://discord.com/oauth2/authorize?client_id={app_id}&scope=bot+applications.commands"))
            }
            _ => None,
        }
    }
}

/// What interaction handlers need.
pub(crate) struct BotCtx {
    pub engine: Engine,
    pub http: reqwest::blocking::Client,
    pub app_id: String,
    /// The application's owner (or its team's members): always allowed to use the commands.
    pub owners: Vec<String>,
}

fn set_status(engine: &Engine, status: BotStatus) {
    let shared = engine.shared();
    let mut st = shared.state.write();
    if st.bot != status {
        st.bot = status;
        drop(st);
        shared.repaint();
    }
}

/// The token to connect with: set while the bot is enabled and has a token.
fn wanted_token(engine: &Engine) -> Option<String> {
    if engine.shared().bot_shutdown.load(Ordering::SeqCst) {
        return None;
    }
    let cfg = engine.config();
    let t = cfg.bot.token.trim();
    // People sometimes paste the "Bot " prefix from the Authorization header.
    let t = t.strip_prefix("Bot ").unwrap_or(t).trim();
    (cfg.bot.enabled && !t.is_empty()).then(|| t.to_string())
}

/// The user asked for a reconnect this many times (see [`Engine::reconnect_bot`]).
fn reconnects(engine: &Engine) -> u64 {
    engine.shared().bot_reconnects.load(Ordering::SeqCst)
}

/// Sleep up to `d`, or until `changed`.
fn wait_unless(changed: &dyn Fn() -> bool, d: Duration) {
    let end = std::time::Instant::now() + d;
    while std::time::Instant::now() < end && !changed() {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The bot thread: follows the Discord bot settings, connects, reconnects and shuts down.
pub(crate) fn run(engine: Engine) {
    let shared = engine.shared().clone();
    // A token Discord rejected; not retried until it changes or the user asks for a reconnect.
    let mut rejected: Option<String> = None;
    let mut app: Option<(String, rest::AppInfo)> = None;
    let mut registered_for: Option<String> = None;
    let mut resume: Option<gateway::Resume> = None;
    let mut failures = 0u32;
    let mut announced_for: Option<String> = None;
    let mut reconnects_done = 0;
    // The user pressed Reconnect and hasn't been told yet how it went.
    let mut asked = false;
    loop {
        if reconnects(&engine) != reconnects_done {
            reconnects_done = reconnects(&engine);
            asked = true;
            (resume, rejected, app, announced_for) = (None, None, None, None);
            failures = 0;
        }
        let tell = |asked: &mut bool, text: String| {
            if std::mem::take(asked) {
                shared.notice(format!("Discord bot: {text}"));
            }
        };
        let Some(token) = wanted_token(&engine) else {
            asked = false;
            set_status(&engine, BotStatus::Off);
            resume = None;
            rejected = None;
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        if rejected.as_deref() == Some(token.as_str()) {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        // The token or the enabled switch changed, or the user asked for a reconnect.
        let stop =
            || wanted_token(&engine).as_deref() != Some(token.as_str()) || reconnects(&engine) != reconnects_done;
        if app.as_ref().is_none_or(|(t, _)| *t != token) {
            resume = None;
            set_status(&engine, BotStatus::Connecting);
            match rest::application(&shared.http, &token) {
                Ok(info) => app = Some((token.clone(), info)),
                Err(rest::ApiError::Unauthorized) => {
                    shared.warn("Discord bot: Discord rejected the bot token");
                    tell(&mut asked, TOKEN_REJECTED.into());
                    set_status(&engine, BotStatus::Error(TOKEN_REJECTED.into()));
                    rejected = Some(token.clone());
                    continue;
                }
                Err(e) => {
                    failures += 1;
                    tell(&mut asked, format!("can't reach Discord ({e}); trying again"));
                    set_status(&engine, BotStatus::Retrying(format!("can't reach Discord: {e}")));
                    wait_unless(&stop, backoff(failures));
                    continue;
                }
            }
        }
        let Some((_, info)) = app.clone() else { continue };
        if registered_for.as_deref() != Some(token.as_str()) {
            match rest::register_commands(&shared.http, &token, &info.id, &commands::definitions()) {
                Ok(n) => {
                    shared.info(format!("Discord bot: registered {n} slash commands"));
                    registered_for = Some(token.clone());
                }
                Err(e) => shared.warn(format!("Discord bot: registering the slash commands failed: {e}")),
            }
        }

        let ctx = Arc::new(BotCtx {
            engine: engine.clone(),
            http: shared.http.clone(),
            app_id: info.id.clone(),
            owners: info.owners.clone(),
        });
        // The app quitting waits for this to go false (see `Engine::shutdown`).
        shared.bot_connected.store(true, Ordering::SeqCst);
        let session = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            gateway::run(&ctx, &token, &mut resume, &stop, &mut |name| {
                set_status(&engine, BotStatus::Online { name: name.to_string(), app_id: info.id.clone() });
                tell(&mut asked, format!("online as {name}"));
                if announced_for.as_deref() != Some(token.as_str()) {
                    shared.info(format!("Discord bot: online as {name}"));
                    announced_for = Some(token.clone());
                }
            })
        }));
        shared.bot_connected.store(false, Ordering::SeqCst);
        let (end, was_ready) = session.unwrap_or_else(|_| {
            resume = None;
            (gateway::End::Lost("internal error (panic)".into()), false)
        });
        failures = if was_ready { 0 } else { failures + 1 };
        match end {
            gateway::End::Stopped => {
                set_status(&engine, BotStatus::Off);
            }
            gateway::End::AuthFailed => {
                shared.warn("Discord bot: Discord rejected the bot token");
                tell(&mut asked, TOKEN_REJECTED.into());
                set_status(&engine, BotStatus::Error(TOKEN_REJECTED.into()));
                rejected = Some(token.clone());
                app = None;
            }
            gateway::End::Fatal(why) => {
                shared.warn(format!("Discord bot: {why}"));
                tell(&mut asked, why.clone());
                set_status(&engine, BotStatus::Error(why));
                rejected = Some(token.clone());
            }
            gateway::End::Lost(why) => {
                tracing::info!("Discord bot connection lost: {why}");
                if failures >= 2 {
                    // The resume host may be gone: start a new session on the main gateway.
                    resume = None;
                }
                if failures >= 3 {
                    shared.warn(format!("Discord bot: can't stay connected ({why})"));
                }
                tell(&mut asked, format!("can't connect ({why}); trying again"));
                set_status(&engine, BotStatus::Retrying(why));
                let wait = if failures == 0 { Duration::from_millis(500) } else { backoff(failures) };
                wait_unless(&stop, wait);
            }
        }
    }
}

const TOKEN_REJECTED: &str =
    "Discord rejected the bot token. Copy a new one from the Developer Portal (Bot > Reset Token).";

/// 1 s, 2 s, 4 s ... up to 60 s.
fn backoff(failures: u32) -> Duration {
    Duration::from_secs((1u64 << failures.saturating_sub(1).min(6)).min(60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), Duration::from_secs(1));
        assert_eq!(backoff(2), Duration::from_secs(2));
        assert_eq!(backoff(4), Duration::from_secs(8));
        assert_eq!(backoff(30), Duration::from_secs(60));
    }

    #[test]
    fn invite_link_needs_app_id() {
        assert_eq!(BotStatus::Off.invite_url(), None);
        let s = BotStatus::Online { name: "x".into(), app_id: "42".into() };
        assert!(s.invite_url().unwrap().contains("client_id=42"));
    }
}
