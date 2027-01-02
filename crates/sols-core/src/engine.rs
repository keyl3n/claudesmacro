//! The engine: owns all threads and exposes [`Engine`] to the GUI.
//!
//! Threads:
//! - **log**: tails the Roblox log, parses + interprets lines, updates [`SharedState`], forwards
//!   [`GameEvent`]s to the dispatcher (backlog lines only seed state).
//! - **dispatcher**: webhooks, stats, and reactive tasks (biome items, Limbo exit/re-entry...).
//! - **supervisor**: hotkeys, calibration picks, relaunch watchdog, stats saving.
//! - **chat**: reads the chat for merchants and Eden (OCR).
//! - **actor**: the only thread that sends input; runs queued tasks by priority, interval tasks,
//!   and the idle activity (fishing / Limbo / anti-AFK).
//! - **discord-bot**: optional slash-command remote control (see [`crate::discord::bot`]).
//! - plus the webhook, OCR and listener threads.

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use arc_swap::ArcSwap;
use chrono::{DateTime, Local, NaiveDate, Utc};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Mutex, RwLock};

use crate::automation::clip::{Clips, Next};
use crate::automation::fishing::{self, FishingState};
use crate::automation::tasks::{self, QueuedTask, TaskKind, TaskUpdate};
use crate::automation::{
    Abort, Control, Ctx, RunState, auto_roll, chat, crafting, eden, fischl, fishing_shop, memory_match, merchant,
    merchant_ocr, quest_board, roll_question, schedule, ui,
};
use crate::config::calibration::{self, CalKind, Fit, Rect};
use crate::config::{Config, IdleActivity, MerchantSource as CfgMerchantSource, Ping, settings};
use crate::data::{auras, biomes};
use crate::discord::messages::{self, STATUS_GREEN, STATUS_GREY, STATUS_RED, STATUS_YELLOW};
use crate::discord::webhook::{self, Attachment, WebhookSender};
use crate::events::{DisconnectStrength, GameEvent, LogFact, MerchantSource, SessionState};
use crate::platform::listener::{self, Listener, ListenerEvent};
use crate::platform::ocr::OcrService;
use crate::platform::setup::{self, SetupAction, SetupStep};
use crate::platform::{capture, input, window};
use crate::roblox::interpreter::{LogInterpreter, Lost};
use crate::roblox::logs::{self, LogTailer, logs_dir};
use crate::roblox::parser::{line_timestamp, parse_line};
use crate::roblox::{fflags, hosts, links, process};
use crate::tracking::cleanup;
use crate::tracking::stats::{Stat, Stats};
use crate::tracking::summary;
use crate::update;
use crate::util::{crash_pause, fmt_duration, keep_running, take_broken_files};
use crate::watchdog::{self, Action};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub at: DateTime<Local>,
    pub level: LogLevel,
    pub text: String,
}

/// A quest the macro accepted on the Quest Board (saved to `data/quests.json`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActiveQuest {
    pub name: String,
    pub type_id: String,
    pub biome: Option<String>,
    /// Unix seconds when it was accepted; it is dismissed once it is older than
    /// [`QUEST_EXPIRE_S`](crate::automation::quest_board::QUEST_EXPIRE_S).
    #[serde(default)]
    pub accepted_at: i64,
}

#[derive(Clone, Debug)]
pub struct PickState {
    pub key: String,
    pub kind: CalKind,
    pub first: Option<(i32, i32)>,
}

/// Live status shown by the GUI.
#[derive(Clone, Debug, Default)]
pub struct SharedState {
    pub session: SessionState,
    pub biome: Option<(String, DateTime<Utc>)>,
    pub aura: Option<String>,
    pub aura_known: bool,
    pub job_id: Option<String>,
    /// How many times the client finished starting (only Sober says so) and joined a server since
    /// the macro started, so a relaunch can tell what its link did.
    pub client_starts: u32,
    pub joins: u32,
    pub roblox_pid: Option<u32>,
    pub log_file: Option<PathBuf>,
    pub current_task: Option<String>,
    /// The queued task that's running (`None` for the idle activity, which gives way to every task).
    pub current_kind: Option<TaskKind>,
    pub detail: String,
    pub notice: Option<String>,
    pub last_merchant: Option<(String, DateTime<Local>)>,
    pub in_limbo: bool,
    /// Don't enter Limbo before this: after a biome it was left for, and after failures.
    pub limbo_not_before: Option<Instant>,
    pub limbo_fails: u32,
    pub relaunching: bool,
    /// The desktop doesn't share the screen with the macro (only on Wayland), so nothing can be done in the game.
    pub blind: bool,
    pub recording: Option<String>,
    pub pick: Option<PickState>,
    /// Why the preset isn't filled in yet on a new install: what the user has to do first.
    pub preset_waits: Option<&'static str>,
    /// Saved files that couldn't be read since the macro was opened, and where they're kept.
    pub broken_files: Vec<String>,
    pub active_quests: Vec<ActiveQuest>,
    /// The 3 daily quests as last read, with what the macro does about each.
    pub daily_quests: Vec<crate::automation::dailies::DailyQuestView>,
    /// The macro opened the Quest Board and has not confirmed it closed (e.g. stopped mid-visit).
    /// The next character reset clicks the board's close button first.
    pub quest_board_open: bool,
    /// The quest menu or the season pass may be open (see `ui::open_menu`).
    pub menu_open: bool,
    /// The macro closed the chat and hasn't opened it again yet (see `automation::chat`).
    pub chat_closed_by_macro: bool,
    /// A merchant's shop / Item Exchanger is open (a visit was stopped halfway); the next character
    /// reset closes it first.
    pub merchant_window_open: bool,
    /// Captain Flarg's shop may be open (a sale or a purchase didn't get to close it); the next task
    /// or character reset closes it first.
    pub fishing_shop_open: bool,
    /// The same for the Christmas Roulette's window.
    pub roulette_open: bool,
    /// And for Fischl's shop.
    pub fischl_shop_open: bool,
    /// The biome before the one that's about to start.
    pub ended_biome: Option<String>,
    /// The last biome that the macro did something for, and when it started (see `missed_biome`).
    pub handled_biome: Option<(String, DateTime<Utc>)>,
    /// The craft jobs that were interrupted, or finished on a trip that was.
    pub craft_progress: HashMap<String, crafting::Progress>,
    /// Captain Flarg's buy button stopped taking clicks, which lasts until Roblox joins a server again.
    pub fishing_shop_stuck: bool,
    /// The relaunch that's due is for Captain Flarg's buy button: shop there again after it. Holds whether
    /// the visit was a manual one.
    pub shop_after_rejoin: Option<bool>,
    /// A click on Storage Upgrade bought nothing. Not tried again until Roblox joins a server again.
    pub storage_upgrade_stuck: bool,
    /// The last warning about a full Aura Storage.
    pub storage_told: crate::automation::storage_count::Told,
    /// When something was last offered at the Grail (see `config::GrailConfig::every_min`).
    pub last_grail_offer: Option<Instant>,
    /// How the last walks to the Grail went.
    pub grail_walks: quest_board::GrailWalks,
    /// When Eden's message was last seen in the chat.
    pub eden_seen: Option<Instant>,
    /// When each merchant was last visited (talked to), so one arrival gets one visit.
    pub merchant_visits: HashMap<String, Instant>,
    pub unmatched_assets: VecDeque<String>,
    pub fflag_warnings: Vec<String>,
    pub hosts: hosts::HostsStatus,
    pub started_at: Option<Instant>,
    /// When the session became what it is, by the Roblox log.
    pub session_at: Option<DateTime<Utc>>,
    /// Roblox's log can be read: the session was recognized in it at some point.
    pub log_known: bool,
    /// The connection was lost and hasn't come back.
    pub lost: Option<Lost>,
    pub relaunch_failed: Option<watchdog::Failed>,
    pub macro_unequip_at: Option<Instant>,
    /// What was already said about walks with another aura than they were recorded with.
    pub aura_mismatches: HashSet<String>,
    /// Bumped whenever the engine itself changes the config (calibration picks, presets).
    pub config_rev: u64,
    pub ocr_ok: Option<Result<(), String>>,
    pub bot: crate::discord::bot::BotStatus,
}

impl SharedState {
    /// Tasks can be done: Roblox is in the game and connected, and the macro sees it. The session alone isn't enough for that, because it
    /// stays "in game" when the connection is lost.
    pub fn playing(&self) -> bool {
        let lost = self.lost.as_ref().is_some_and(|l| l.strength == DisconnectStrength::Strong);
        self.session == SessionState::InGame && !self.relaunching && !lost && !self.blind
    }

    /// The character starts over on another server: outside Limbo, with no window open.
    pub fn left_server(&mut self) {
        self.in_limbo = false;
        self.quest_board_open = false;
        self.menu_open = false;
        self.merchant_window_open = false;
        self.fishing_shop_open = false;
        self.roulette_open = false;
        self.fischl_shop_open = false;
        self.fishing_shop_stuck = false;
        self.storage_upgrade_stuck = false;
    }
}

/// Result of [`Engine::set_setting`].
#[derive(Clone, Debug)]
pub struct SettingChanged {
    /// "General > Idle activity"
    pub label: String,
    pub old: String,
    pub new: String,
    /// Validation warnings the change introduced.
    pub warnings: Vec<String>,
}

pub struct Shared {
    pub config: ArcSwap<Config>,
    pub state: RwLock<SharedState>,
    pub stats: Mutex<Stats>,
    log: Mutex<VecDeque<LogLine>>,
    pub control: Control,
    pub webhook: WebhookSender,
    pub ocr: OcrService,
    pub listener: Listener,
    pub http: reqwest::blocking::Client,
    pub record_stop: AtomicBool,
    pub last_macro_input_ms: AtomicU64,
    /// Set when the app quits: the Discord bot closes its Gateway connection.
    pub bot_shutdown: AtomicBool,
    /// True while the Discord bot has a Gateway connection open (or is opening one).
    pub bot_connected: AtomicBool,
    /// Counts the reconnects the user asked for (see [`Engine::reconnect_bot`]).
    pub bot_reconnects: AtomicU64,
    /// When quitting stops waiting for the Discord bot (set by [`Engine::begin_shutdown`]).
    bot_close_by: OnceLock<Instant>,
    /// The update to start after the app has closed (see [`crate::update`]).
    pub restart_with: Mutex<Option<update::Installed>>,
    /// Held while the saved config is read, changed and stored (GUI, Discord bot, calibration).
    config_lock: Mutex<()>,
    task_tx: Sender<QueuedTask>,
    task_seq: AtomicU64,
    event_tx: Sender<(GameEvent, Option<Vec<u8>>)>,
    repaint: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    merchant_seen: Mutex<HashMap<String, Instant>>,
    /// When to press the recorder's hotkey (see [`Shared::press_due_clip`]).
    clips: Mutex<Clips>,
}

const LOG_MAX: usize = 2000;

impl Shared {
    fn push_log(&self, level: LogLevel, text: String) {
        match level {
            LogLevel::Info => tracing::info!("{text}"),
            LogLevel::Warn => tracing::warn!("{text}"),
            LogLevel::Error => tracing::error!("{text}"),
        }
        let mut log = self.log.lock();
        log.push_back(LogLine { at: Local::now(), level, text });
        while log.len() > LOG_MAX {
            log.pop_front();
        }
        drop(log);
        self.repaint();
    }

    pub fn info(&self, text: impl Into<String>) {
        self.push_log(LogLevel::Info, text.into());
    }
    pub fn warn(&self, text: impl Into<String>) {
        self.push_log(LogLevel::Warn, text.into());
    }
    pub fn error(&self, text: impl Into<String>) {
        self.push_log(LogLevel::Error, text.into());
    }

    pub fn log_lines(&self) -> Vec<LogLine> {
        self.log.lock().iter().cloned().collect()
    }

    pub fn clear_log(&self) {
        self.log.lock().clear();
    }

    pub fn set_detail(&self, text: impl Into<String>) {
        self.state.write().detail = text.into();
        self.repaint();
    }

    /// A message for the user (shown in the GUI status bar).
    pub fn notice(&self, text: impl Into<String>) {
        self.state.write().notice = Some(text.into());
        self.repaint();
    }

    pub fn repaint(&self) {
        if let Some(f) = self.repaint.lock().clone() {
            f();
        }
    }

    pub fn queue_task(&self, kind: TaskKind, manual: bool) {
        self.queue_task_with(kind, manual, None);
    }

    fn queue_task_with(&self, kind: TaskKind, manual: bool, reply: Option<Sender<TaskUpdate>>) {
        let prio = kind.cut_in_priority();
        let seq = self.task_seq.fetch_add(1, Ordering::SeqCst);
        let _ = self.task_tx.send(QueuedTask { kind, manual, seq, reply, paused_in: None });
        self.control.raise_pending(prio);
        self.control.notify();
    }

    fn webhook_send(&self, payload: serde_json::Value, png: Option<Vec<u8>>) {
        let file = png.map(|bytes| Attachment { name: "screenshot.png".into(), bytes });
        for url in &self.config.load().webhook.urls {
            self.webhook.send(url, payload.clone(), file.clone());
        }
    }

    pub fn send_status(&self, title: &str, desc: &str, color: u32, png: Option<Vec<u8>>) {
        let payload = messages::status(title, desc, color, png.is_some());
        self.webhook_send(payload, png);
    }

    fn client_screenshot(&self) -> Option<Vec<u8>> {
        let w = window::find_roblox_window()?;
        let r = w.client_rect()?;
        capture::grab(r).map(|f| f.to_png())
    }

    /// Press the recorder's hotkey once its time has come (after a rare roll). The actor thread calls this while it
    /// waits, so the keys never mix with a walk's or with typed text. Takes [`PRESS`](crate::automation::clip::PRESS).
    pub fn press_due_clip(&self) {
        while let Some(wait) = self.clip_step() {
            std::thread::sleep(wait);
        }
    }

    /// Is it time to press the recorder's hotkey?
    pub fn clip_due(&self) -> bool {
        self.clips.lock().is_due(Instant::now())
    }

    /// The next step of pressing the recorder's hotkey, for loops that can't wait for it. Returns how long until the
    /// one after it, while it's being pressed.
    pub fn clip_step(&self) -> Option<Duration> {
        let mut clips = self.clips.lock();
        if !clips.is_due(Instant::now()) {
            return None;
        }
        let hotkey = self.config.load().auras.clip.hotkey.clone();
        let next = clips.next(Instant::now(), &hotkey);
        drop(clips);
        match next {
            Next::Nothing => None,
            Next::Wait(d) => Some(d),
            Next::Send { keys, done } => {
                input::key_events(&keys);
                if !done {
                    return Some(Duration::ZERO);
                }
                self.stats.lock().record(Stat::Clip);
                self.info(format!("Clip: pressed {hotkey}"));
                None
            }
            Next::NotAKey => {
                self.warn(format!("Clip: '{hotkey}' is not a key"));
                None
            }
        }
    }

    pub(crate) fn modify_config(&self, f: impl FnOnce(&mut Config)) -> Result<()> {
        let _guard = self.config_lock.lock();
        let mut cfg = (*self.config.load_full()).clone();
        f(&mut cfg);
        cfg.save()?;
        self.config.store(Arc::new(cfg));
        self.state.write().config_rev += 1;
        self.repaint();
        Ok(())
    }
}

/// Handle to the running engine (cheap to clone).
#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
}

impl Engine {
    /// Load config + stats and start every thread.
    pub fn start() -> Result<Engine> {
        let config = Config::load();
        let (task_tx, task_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let listener = Listener::start(config.hotkeys.clone());
        let shared = Arc::new(Shared {
            config: ArcSwap::from_pointee(config),
            state: RwLock::new(SharedState {
                active_quests: crate::automation::quest_board::load_active(),
                chat_closed_by_macro: chat::left_closed(),
                ..SharedState::default()
            }),
            stats: Mutex::new(Stats::load()),
            log: Mutex::new(VecDeque::new()),
            control: Control::new(),
            webhook: WebhookSender::start(),
            ocr: OcrService::start(),
            listener,
            http: webhook::http_client(),
            record_stop: AtomicBool::new(false),
            last_macro_input_ms: AtomicU64::new(0),
            bot_shutdown: AtomicBool::new(false),
            bot_connected: AtomicBool::new(false),
            bot_reconnects: AtomicU64::new(0),
            bot_close_by: OnceLock::new(),
            restart_with: Mutex::new(None),
            config_lock: Mutex::new(()),
            task_tx,
            task_seq: AtomicU64::new(0),
            event_tx: event_tx.clone(),
            repaint: Mutex::new(None),
            merchant_seen: Mutex::new(HashMap::new()),
            clips: Mutex::default(),
        });
        shared.info(format!(
            "{} {} started. Data folder: {}",
            crate::APP_NAME,
            crate::APP_VERSION,
            crate::util::data_dir().display()
        ));

        let s = shared.clone();
        shared.keep_running("log", "reads the Roblox log", move || log_thread(&s, &event_tx));
        let s = shared.clone();
        shared.keep_running("dispatcher", "reacts to the game", move || dispatcher_thread(&s, &event_rx));
        let s = shared.clone();
        shared.keep_running("supervisor", "watches the game", move || supervisor_thread(&s));
        let s = shared.clone();
        shared.keep_running("chat", "reads the chat", move || chat_thread(&s));
        let s = shared.clone();
        shared.keep_running(ACTOR, "plays the game", move || actor_thread(&s, &task_rx));
        let s = shared.clone();
        spawn("startup-checks", move || {
            biomes::verify_icons(&s.http);
            s.state.write().hosts = hosts::status();
        });
        spawn("update-clean-up", update::clean_up);
        if auras::never_saved() {
            let s = shared.clone();
            spawn("first-aura-update", move || first_aura_update(&s.http));
        }
        let engine = Engine { shared };
        let e = engine.clone();
        engine.shared.keep_running("discord-bot", "runs the Discord bot", move || crate::discord::bot::run(e.clone()));
        Ok(engine)
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    pub fn config(&self) -> Arc<Config> {
        self.shared.config.load_full()
    }

    pub fn state(&self) -> SharedState {
        self.shared.state.read().clone()
    }

    pub fn run_state(&self) -> RunState {
        self.shared.control.state()
    }

    pub fn set_repaint(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *self.shared.repaint.lock() = Some(f);
    }

    pub fn start_macro(&self) {
        start_macro(&self.shared);
    }

    pub fn toggle_pause(&self) {
        toggle_pause(&self.shared);
    }

    pub fn stop_macro(&self) {
        stop_macro(&self.shared);
    }

    /// Pause when running (unlike [`Engine::toggle_pause`], never resumes).
    pub fn pause_macro(&self) {
        if self.run_state() == RunState::Running {
            toggle_pause(&self.shared);
        }
    }

    /// Validate, save and activate a config edited in the GUI. Calibration and path slots edited
    /// by the engine meanwhile are kept. Returns validation warnings.
    pub fn apply_config(&self, mut cfg: Config) -> Result<Vec<String>> {
        let _guard = self.shared.config_lock.lock();
        let live = self.shared.config.load_full();
        cfg.calibration = live.calibration.clone();
        cfg.normalize();
        let warnings = cfg.validate();
        cfg.save()?;
        self.shared.listener.rebind(cfg.hotkeys.clone());
        self.shared.config.store(Arc::new(cfg));
        self.shared.info("Settings saved");
        Ok(warnings)
    }

    /// Press the recorder's hotkey in a moment, to see whether it saves a clip.
    pub fn test_clip(&self) {
        self.shared.clips.lock().add(Instant::now() + Duration::from_millis(500));
        self.shared.control.notify();
    }

    pub fn run_now(&self, kind: TaskKind) {
        self.shared.info(format!("Queued: {}", kind.label()));
        self.shared.queue_task(kind, true);
    }

    /// [`Engine::run_now`] that reports when the task starts and how it ended.
    pub fn run_now_tracked(&self, kind: TaskKind) -> Receiver<TaskUpdate> {
        let (tx, rx) = unbounded();
        self.shared.info(format!("Queued: {}", kind.label()));
        self.shared.queue_task_with(kind, true, Some(tx));
        rx
    }

    /// The running task that `kind` would have to wait for, by its label.
    pub fn busy_for(&self, kind: &TaskKind) -> Option<String> {
        let st = self.shared.state.read();
        st.current_kind.as_ref().filter(|running| !running.yields_to(kind)).map(TaskKind::label)
    }

    /// PNG of the Roblox window's client area (None when Roblox has no window).
    pub fn screenshot(&self) -> Option<Vec<u8>> {
        self.shared.client_screenshot()
    }

    /// Change one setting outside the settings pages (Discord `/settings set`), then save and apply
    /// it. `query` is a path or label (see [`settings::find`]); `source` is named in the log.
    pub fn set_setting(&self, query: &str, value: &str, source: &str) -> Result<SettingChanged, String> {
        let _guard = self.shared.config_lock.lock();
        let live = self.shared.config.load_full();
        let (old, cfg) = settings::set(&live, query, value)?;
        let new = settings::find(&cfg, &old.path).map(|s| s.display_value()).unwrap_or_default();
        let before = live.validate();
        let warnings: Vec<String> = cfg.validate().into_iter().filter(|w| !before.contains(w)).collect();
        cfg.save().map_err(|e| format!("Saving the settings failed: {e:#}"))?;
        if cfg.hotkeys != live.hotkeys {
            self.shared.listener.rebind(cfg.hotkeys.clone());
        }
        self.shared.config.store(Arc::new(cfg));
        self.shared.state.write().config_rev += 1;
        let changed = SettingChanged { label: old.full_label(), old: old.display_value(), new, warnings };
        self.shared
            .info(format!("Setting changed from {source}: {} ({} -> {})", changed.label, changed.old, changed.new));
        Ok(changed)
    }

    pub fn test_webhook(&self) {
        let s = self.shared.clone();
        std::thread::spawn(move || {
            let urls: Vec<String> =
                s.config.load().webhook.urls.iter().filter(|u| !u.trim().is_empty()).cloned().collect();
            if urls.is_empty() {
                s.notice("Webhook test failed: no webhook URL saved.");
                return;
            }
            let payload = messages::status(
                "Webhook test",
                &format!("{} is connected. Biome, merchant and aura messages will appear here.", crate::APP_NAME),
                STATUS_GREEN,
                false,
            );
            // Queue them all at once (the webhook thread sends them in order), then collect the results.
            let waits: Vec<_> = urls
                .iter()
                .map(|url| {
                    let (s, url, payload) = (s.clone(), url.clone(), payload.clone());
                    std::thread::spawn(move || s.webhook.send_and_wait(&url, payload, None, Duration::from_secs(60)))
                })
                .collect();
            let failed: Vec<String> = waits
                .into_iter()
                .enumerate()
                .filter_map(|(i, h)| match h.join() {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(format!("#{}: {e}", i + 1)),
                    Err(_) => Some(format!("#{}: internal error", i + 1)),
                })
                .collect();
            match (failed.len(), urls.len()) {
                (0, 1) => s.notice("Webhook test sent."),
                (0, n) => s.notice(format!("Webhook test sent to all {n} webhooks.")),
                (f, n) => s.notice(format!("Webhook test failed for {f} of {n}: {}", failed.join("; "))),
            }
        });
    }

    /// Drop the Discord bot's connection and log in again with a new session. Also retries a token or
    /// setup that Discord refused. The outcome is shown as a notice.
    pub fn reconnect_bot(&self) {
        self.shared.notice("Discord bot: reconnecting...");
        self.shared.info("Discord bot: reconnecting (requested)");
        self.shared.bot_reconnects.fetch_add(1, Ordering::SeqCst);
    }

    /// The user answered the first startup's question about the tutorial: don't ask again.
    pub fn tutorial_answered(&self) {
        if let Err(e) = self.shared.modify_config(|c| c.offer_tutorial = false) {
            self.shared.warn(format!("Saving the settings failed: {e:#}"));
        }
    }

    /// Start a calibration pick: the user hovers the spot in Roblox and presses the pick hotkey.
    pub fn begin_pick(&self, key: &str) {
        let Some(info) = calibration::key_info(key) else { return };
        let hk = self.config().hotkeys.pick.clone();
        self.shared.state.write().pick = Some(PickState { key: key.to_string(), kind: info.kind, first: None });
        let label = info.label;
        self.shared.notice(match info.kind {
            CalKind::Point => format!("Picking '{label}': point at it in Roblox and press {hk}."),
            CalKind::Region => format!("Picking '{label}': point at its TOP LEFT corner in Roblox and press {hk}."),
        });
    }

    pub fn cancel_pick(&self) {
        self.shared.state.write().pick = None;
        self.shared.notice("Pick cancelled.");
    }

    pub fn clear_calibration(&self, key: &str) -> Result<()> {
        self.shared.modify_config(|c| c.calibration.clear(key))
    }

    /// Apply a monitor-relative preset to the current Roblox window.
    pub fn apply_preset(&self, name: &str) -> Result<usize, String> {
        let preset = calibration::preset(name).ok_or("unknown preset")?;
        let w = window::find_roblox_window().ok_or("Open Roblox first (the preset is applied to its window).")?;
        let client = w.client_rect().ok_or("Could not read the Roblox window size.")?;
        let mon = w.monitor_rect().ok_or("Could not read the monitor.")?;
        let fit = preset.fit(client, mon, maximized(&w));
        if let Fit::No(why) = fit {
            return Err(why.to_string());
        }
        let mut n = 0;
        self.shared
            .modify_config(|c| {
                n = c.calibration.apply_preset(preset, (mon.x, mon.y), client);
                c.calibration.unchecked = fit == Fit::Roughly;
            })
            .map_err(|e| e.to_string())?;
        self.shared.state.write().preset_waits = None;
        self.shared.info(format!("Applied calibration preset '{name}' ({n} points/regions)"));
        Ok(n)
    }

    /// The user has checked the places of a preset that only roughly suits their window.
    pub fn places_checked(&self) -> Result<()> {
        self.shared.modify_config(|c| c.calibration.unchecked = false)
    }

    pub fn stop_recording(&self) {
        self.shared.record_stop.store(true, Ordering::SeqCst);
    }

    /// Apply/remove the hosts-file merchant block through an elevated helper (the system asks for
    /// administrator permission).
    pub fn hosts_block(&self, enable: bool) {
        let s = self.shared.clone();
        std::thread::spawn(move || {
            let arg = if enable { "--hosts apply" } else { "--hosts remove" };
            match crate::platform::elevate::run_self_elevated(arg) {
                Ok(0) => {
                    s.notice(if enable { "Merchant hosts block applied." } else { "Merchant hosts block removed." })
                }
                Ok(code) => s.notice(format!("Hosts helper failed (exit code {code}).")),
                Err(e) => s.notice(format!("Hosts helper: {e}")),
            }
            s.state.write().hosts = hosts::status();
            s.repaint();
        });
    }

    pub fn refresh_hosts_status(&self) {
        self.shared.state.write().hosts = hosts::status();
    }

    pub fn clear_rbx_storage(&self) {
        if process::roblox_running() {
            self.shared.notice("Close Roblox first (the cache is in use while it runs).");
            return;
        }
        match hosts::clear_rbx_storage() {
            Ok(n) => self.shared.notice(format!("Cleared Roblox asset cache ({n} entries).")),
            Err(e) => self.shared.notice(format!("Clearing the cache failed: {e}")),
        }
    }

    /// Look for a newer version in the background. The receiver gets `None` when this is the newest.
    pub fn check_for_updates(&self) -> std::sync::mpsc::Receiver<Result<Option<update::Update>, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let s = self.shared.clone();
        std::thread::spawn(move || {
            let result = update::check(&s.http).map_err(|e| format!("{e:#}"));
            match &result {
                Ok(None) => tracing::info!("update check: this is the newest version"),
                Ok(Some(u)) => s.info(format!("Update available: v{} (you have v{})", u.version, crate::APP_VERSION)),
                Err(e) => tracing::warn!("update check failed: {e}"),
            }
            let _ = tx.send(result);
            s.repaint();
        });
        rx
    }

    /// Download an update in the background. It isn't used until [`update::Staged::install`].
    pub fn download_update(&self, update: &update::Update) -> update::Download {
        let (tx, result) = std::sync::mpsc::channel();
        let progress = Arc::new(update::Progress::default());
        let (s, p, update) = (self.shared.clone(), progress.clone(), update.clone());
        std::thread::spawn(move || {
            let result = update::download(&s.http, &update, &p).map_err(|e| format!("{e:#}"));
            if let Err(e) = &result {
                tracing::warn!("update: downloading v{} failed: {e}", update.version);
            }
            let _ = tx.send(result);
            s.repaint();
        });
        update::Download { progress, result }
    }

    /// Turn the update check on startup on or off, and save only that.
    pub fn set_check_updates(&self, on: bool) {
        if let Err(e) = self.shared.modify_config(|c| c.general.check_updates = on) {
            self.shared.warn(format!("Saving the settings failed: {e:#}"));
        }
    }

    /// Download aura data from the wiki in the background. The receiver gets what would change
    /// compared with the data in use (empty = already up to date); nothing is saved until
    /// [`Engine::apply_aura_changes`].
    pub fn fetch_aura_update(&self) -> std::sync::mpsc::Receiver<Result<Vec<auras::AuraChange>, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let s = self.shared.clone();
        std::thread::spawn(move || {
            s.notice("Downloading aura data from the wiki...");
            let result = auras::fetch_from_wiki(&s.http)
                .map(|wiki| auras::diff(&auras::db().entries(), &wiki))
                .map_err(|e| format!("{e:#}"));
            match &result {
                Ok(c) if c.is_empty() => s.notice("Aura data is already up to date with the wiki."),
                Ok(c) => s.notice(format!("Aura data downloaded: {} changes to review.", c.len())),
                Err(e) => s.notice(format!("Aura update failed: {e}")),
            }
            let _ = tx.send(result);
        });
        rx
    }

    /// Save the aura changes the user accepted (see [`Engine::fetch_aura_update`]).
    pub fn apply_aura_changes(&self, changes: &[auras::AuraChange]) {
        match auras::apply_changes(changes) {
            Ok(n) => {
                self.shared.info(format!("Aura data: applied {} changes from the wiki ({n} auras)", changes.len()));
                self.shared.notice(format!("Aura data updated: {} changes applied ({n} auras).", changes.len()));
            }
            Err(e) => self.shared.notice(format!("Saving the aura data failed: {e:#}")),
        }
    }

    /// Replay a Roblox log file through the detectors (no webhooks); results go to the log view.
    pub fn replay(&self, path: PathBuf) {
        let s = self.shared.clone();
        std::thread::spawn(move || {
            let cfg = s.config.load_full();
            match crate::roblox::replay::replay_file(&path, &cfg.merchants.asset_ids, cfg.auras.seed_window_s) {
                Ok(sum) => {
                    s.info(format!("Replay of {}: {} lines, {} joins", path.display(), sum.lines, sum.joins));
                    for e in sum.events.iter().take(500) {
                        s.info(format!("  {e}"));
                    }
                    s.info(format!(
                        "Replay summary: biome starts {:?}; aura changes {}; merchants {}; disconnect lines {}",
                        sum.biome_starts, sum.aura_changes, sum.merchants, sum.disconnects
                    ));
                    s.notice("Replay finished (see Logs).");
                }
                Err(e) => s.notice(format!("Replay failed: {e}")),
            }
        });
    }

    pub fn reset_stats(&self) {
        let mut st = self.shared.stats.lock();
        st.reset_lifetime();
        st.session = Default::default();
        st.save();
    }

    pub fn stats(&self) -> Stats {
        self.shared.stats.lock().clone()
    }

    pub fn hotkey_errors(&self) -> Vec<String> {
        self.shared.listener.errors.lock().clone()
    }

    /// What the user has to allow or install before the macro can work (only on Wayland).
    pub fn setup_steps(&self) -> Vec<SetupStep> {
        setup::steps()
    }

    /// Do one of the steps. The system asks the user something, so it can take a while.
    pub fn run_setup(&self, action: SetupAction) {
        let s = self.shared.clone();
        std::thread::spawn(move || {
            s.notice(setup::run(action).unwrap_or_else(|e| e));
            s.repaint();
        });
    }

    /// Stop everything and wait (at most [`BOT_CLOSE_WAIT`]) for the Discord bot to disconnect.
    pub fn shutdown(&self) {
        self.begin_shutdown();
        while self.bot_disconnecting() {
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.bot_connected() {
            tracing::warn!("Discord bot: the connection didn't close in time");
        }
    }

    /// The part of [`Engine::shutdown`] that doesn't wait: stop the macro, save the stats and tell
    /// the Discord bot to close its Gateway connection the proper way (close code 1000), so Discord
    /// shows the bot offline right away instead of after its heartbeat times out (about a minute).
    pub fn begin_shutdown(&self) {
        stop_macro(&self.shared);
        self.shared.stats.lock().save();
        self.shared.bot_shutdown.store(true, Ordering::SeqCst);
        self.shared.bot_close_by.get_or_init(|| Instant::now() + BOT_CLOSE_WAIT);
    }

    /// The Discord bot has a connection open (or is opening one). Never true while it is off.
    pub fn bot_connected(&self) -> bool {
        self.shared.bot_connected.load(Ordering::SeqCst)
    }

    /// After [`Engine::begin_shutdown`]: the Discord bot is still closing its connection, and
    /// quitting should keep waiting for it.
    pub fn bot_disconnecting(&self) -> bool {
        self.bot_connected() && self.shared.bot_close_by.get().is_some_and(|t| Instant::now() < *t)
    }
}

/// How long quitting waits for the Discord bot to close its connection.
const BOT_CLOSE_WAIT: Duration = Duration::from_secs(3);

/// The thread that plays the game.
const ACTOR: &str = "actor";

impl Shared {
    /// Start a thread the macro can't do without. If it crashes, that's reported and it starts again. `part` says what
    /// it does.
    fn keep_running(self: &Arc<Self>, name: &'static str, part: &'static str, f: impl Fn() + Send + 'static) {
        let s = self.clone();
        let crashed = move |times: usize, wait: Duration| {
            if name == ACTOR {
                input::release_all();
                let mut st = s.state.write();
                st.current_task = None;
                st.current_kind = None;
                st.relaunching = false;
            }
            let text = format!(
                "The part of the macro that {part} crashed. It starts again in {}. The log file has the details.",
                fmt_duration(wait.as_secs())
            );
            s.error(&text);
            if times <= 3 && s.config.load().webhook.status_messages {
                s.send_status("Internal error", &text, STATUS_RED, None);
            }
        };
        spawn(name, move || keep_running(crash_pause, crashed, f));
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let n = name.to_string();
    let _ = std::thread::Builder::new().name(n.clone()).spawn(move || {
        if std::panic::catch_unwind(AssertUnwindSafe(f)).is_err() {
            tracing::error!("thread '{n}' panicked");
        }
    });
}

/// First startup: replace the bundled aura data with the wiki's current list. Nothing is shown to the
/// user, so only changes that lose nothing are applied. When it fails (no internet, wiki down), the
/// bundled data stays in use and the next startup tries again.
fn first_aura_update(http: &reqwest::blocking::Client) {
    let result = auras::fetch_from_wiki(http).and_then(|wiki| {
        // The user may have finished a manual update meanwhile; keep what they picked.
        if !auras::never_saved() {
            return Ok(());
        }
        let mut changes = auras::diff(&auras::db().entries(), &wiki);
        changes.retain(auras::AuraChange::is_safe);
        // Saved even without changes, so this runs once.
        let n = auras::apply_changes(&changes)?;
        tracing::info!("first startup: applied {} aura changes from the wiki ({n} auras)", changes.len());
        Ok(())
    });
    if let Err(e) = result {
        tracing::warn!("first startup: the aura data could not be updated from the wiki: {e:#}");
    }
}

fn start_macro(shared: &Arc<Shared>) {
    match shared.control.state() {
        RunState::Running => return,
        RunState::Paused => {
            shared.control.set_state(RunState::Running);
            shared.info("Resumed");
            catch_up_biome(shared);
            return;
        }
        RunState::Stopped => {}
    }
    let cfg = shared.config.load_full();
    for w in cfg.validate() {
        shared.warn(w);
    }
    for step in setup::steps() {
        shared.warn(step.text);
    }
    shared.stats.lock().session = Default::default();
    {
        let mut st = shared.state.write();
        st.started_at = Some(Instant::now());
        st.relaunch_failed = None;
        // The user may have walked out of Limbo meanwhile.
        (st.in_limbo, st.limbo_not_before, st.limbo_fails) = (false, None, 0);
    }
    shared.control.set_state(RunState::Running);
    shared.info("Macro started");
    if cfg.webhook.status_messages {
        shared.send_status("Macro started", &format!("{} {}", crate::APP_NAME, crate::APP_VERSION), STATUS_GREEN, None);
    }
    if !process::roblox_running() {
        // Without a link, the watchdog says so.
        let has_link = links::is_valid(&cfg.general.private_server_link);
        if cfg.general.launch_roblox_on_start && cfg.relaunch.enabled && has_link {
            shared.queue_task(TaskKind::Relaunch { reason: "Roblox is not running".into() }, false);
        }
        return;
    }
    let outside = {
        let st = shared.state.read();
        st.session == SessionState::Unknown && st.log_known
    };
    if outside {
        let text = "Roblox is open, but not in Sol's RNG. The macro waits until it is.";
        shared.warn(text);
        shared.notice(text);
    }
    catch_up_biome(shared);
}

fn toggle_pause(shared: &Arc<Shared>) {
    match shared.control.state() {
        RunState::Running => {
            shared.control.set_state(RunState::Paused);
            input::release_all();
            shared.info("Paused");
            if shared.config.load().webhook.status_messages {
                shared.send_status("Macro paused", "", STATUS_YELLOW, None);
            }
        }
        RunState::Paused => {
            shared.control.set_state(RunState::Running);
            shared.info("Resumed");
            catch_up_biome(shared);
        }
        RunState::Stopped => {}
    }
}

pub(crate) fn stop_macro(shared: &Arc<Shared>) {
    let was = shared.control.state();
    shared.control.set_state(RunState::Stopped);
    shared.control.bump_epoch();
    input::release_all();
    // Uptime is accumulated once per minute by the supervisor; just clear the session start.
    shared.state.write().started_at = None;
    shared.stats.lock().save();
    if was != RunState::Stopped {
        shared.info("Macro stopped");
        if shared.config.load().webhook.status_messages {
            shared.send_status("Macro stopped", "", STATUS_RED, None);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Log thread

fn sync_state(shared: &Shared, interp: &LogInterpreter) {
    let mut st = shared.state.write();
    st.session = interp.session();
    st.session_at = interp.session_at();
    st.log_known |= st.session != SessionState::Unknown;
    st.lost = interp.lost().cloned();
    st.biome = interp.current_biome().map(|(b, t)| (b.to_string(), t));
    match interp.aura_state() {
        Some(a) => {
            st.aura = a;
            st.aura_known = true;
        }
        None => {
            st.aura = None;
            st.aura_known = false;
        }
    }
    st.job_id = interp.job_id().map(str::to_string);
}

fn count_starts(shared: &Shared, fact: &LogFact) {
    match fact {
        LogFact::ClientStarted => shared.state.write().client_starts += 1,
        LogFact::Joining { .. } => shared.state.write().joins += 1,
        _ => {}
    }
}

fn log_thread(shared: &Arc<Shared>, tx: &Sender<(GameEvent, Option<Vec<u8>>)>) {
    let mut tailer = LogTailer::new(logs_dir());
    let mut interp = LogInterpreter::new(shared.config.load().auras.seed_window_s);
    // Check the process on the first iteration so the GUI does not show "not running" at startup.
    let mut last_proc_check = Instant::now() - Duration::from_secs(60);
    loop {
        let cfg = shared.config.load_full();
        interp.set_seed_window(cfg.auras.seed_window_s);
        let batch = tailer.poll();
        if let Some(p) = &batch.new_file {
            shared.info(format!(
                "Reading Roblox log: {}",
                p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            ));
            shared.state.write().log_file = Some(p.clone());
        }
        let ids = &cfg.merchants.asset_ids;
        if !batch.backlog.is_empty() {
            for line in &batch.backlog {
                if let Some(fact) = parse_line(line, ids) {
                    // The first log on this PC can be of a client that a relaunch just started.
                    count_starts(shared, &fact);
                    let at = line_timestamp(line).unwrap_or_else(Utc::now);
                    let _ = interp.feed(fact, at);
                }
            }
            sync_state(shared, &interp);
            shared.repaint();
        }
        if batch.new_file.is_some() && !shared.state.read().log_known {
            // Roblox may only have shown its home page since it was started.
            let known = |line: &str| {
                matches!(parse_line(line, ids), Some(LogFact::Joining { .. } | LogFact::Rpc { state: Some(_), .. }))
            };
            if logs::any_recent_line(&logs_dir(), known) {
                shared.state.write().log_known = true;
            }
        }
        let mut changed = false;
        for line in &batch.lines {
            let Some(fact) = parse_line(line, ids) else { continue };
            let at = line_timestamp(line).unwrap_or_else(Utc::now);
            let events = interp.feed(fact.clone(), at);
            sync_state(shared, &interp);
            // Last: a task that a join ends must find the session as it is now.
            count_starts(shared, &fact);
            changed |= !events.is_empty();
            for ev in events {
                let _ = tx.send((ev, None));
            }
        }
        if last_proc_check.elapsed() > Duration::from_secs(5) {
            last_proc_check = Instant::now();
            let pid = process::newest_roblox().map(|h| h.pid);
            shared.state.write().roblox_pid = pid;
            if pid.is_none() && interp.session() != SessionState::Unknown {
                for ev in interp.reset(Utc::now()) {
                    let _ = tx.send((ev, None));
                }
                sync_state(shared, &interp);
                changed = true;
            }
        }
        if changed {
            shared.repaint();
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

// ---------------------------------------------------------------------------------------------
// Dispatcher thread

fn dispatcher_thread(shared: &Arc<Shared>, rx: &Receiver<(GameEvent, Option<Vec<u8>>)>) {
    while let Ok((ev, png)) = rx.recv() {
        dispatch(shared, ev, png);
    }
}

fn link_for(cfg: &Config, include: bool) -> Option<String> {
    if !include {
        return None;
    }
    links::webhook_link(&cfg.general.private_server_link)
}

fn in_list(list: &[String], biome: &str) -> bool {
    list.iter().any(|b| biomes::same_biome(b, biome))
}

/// How the macro came to know of a biome.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BiomeSeen {
    Starting,
    /// It was there when a server was joined.
    AtJoin,
    /// It was there when the macro was started or resumed.
    AtStart,
}

/// The biome that's on now, if nothing was done for it yet: it began while the macro was stopped or paused.
fn missed_biome(st: &SharedState) -> Option<(String, DateTime<Utc>)> {
    st.biome.clone().filter(|b| st.playing() && st.handled_biome.as_ref() != Some(b))
}

/// On Start and Resume: a biome that's already on gets its items, its message and its other tasks too.
fn catch_up_biome(shared: &Shared) {
    let Some((biome, at)) = missed_biome(&shared.state.read()) else { return };
    shared.info(format!("Biome that was already on: {biome}"));
    on_biome(shared, &shared.config.load_full(), (&biome, at), BiomeSeen::AtStart, None);
}

/// Do what the settings say for a biome. `before` is the one it followed.
fn on_biome(shared: &Shared, cfg: &Config, (biome, at): (&str, DateTime<Utc>), when: BiomeSeen, before: Option<&str>) {
    // Start can be pressed just before its event arrives here.
    let this = Some((biome.to_string(), at));
    if std::mem::replace(&mut shared.state.write().handled_biome, this.clone()) == this {
        return;
    }
    let rare = cfg.biomes.is_rare(biome);
    let announce = match when {
        BiomeSeen::Starting => true,
        BiomeSeen::AtJoin => cfg.biomes.announce_present_at_join,
        BiomeSeen::AtStart => cfg.biomes.announce_present_at_join || rare,
    };
    if cfg.biomes.enabled && announce {
        let rule = cfg.biomes.rule_for(biome);
        if rare || rule.notify_start {
            let ping = if rare && cfg.biomes.rare_ping_everyone { Ping::Everyone } else { rule.ping.clone() };
            let link = link_for(cfg, cfg.biomes.include_link);
            let shot = if rare && cfg.webhook.screenshot_rare_biomes { shared.client_screenshot() } else { None };
            let payload = messages::biome_started(biome, at, link.as_deref(), &ping, rare);
            shared.webhook_send(payload, shot);
        }
    }
    let (in_limbo, quests, last_offer) = {
        let st = shared.state.read();
        (st.in_limbo, st.active_quests.clone(), st.last_grail_offer)
    };
    // At Start it isn't known where the character is. Leaving Limbo only resets it.
    let in_limbo = in_limbo || when == BiomeSeen::AtStart;
    if cfg.general.idle_activity == IdleActivity::Limbo && in_limbo && in_list(&cfg.limbo.exit_biomes, biome) {
        shared.queue_task(TaskKind::LimboExit { biome: biome.to_string() }, false);
    } else if !cfg.items.for_biome(biome).is_empty() {
        shared.queue_task(TaskKind::BiomeItems { biome: biome.to_string() }, false);
    }
    let for_quest = quests
        .iter()
        .any(|q| q.type_id == "resonance" && q.biome.as_deref().is_some_and(|b| biomes::same_biome(b, biome)));
    let again = Duration::from_secs(u64::from(cfg.grail.every_min) * 60);
    let for_buff = cfg.grail.wants(biome) && last_offer.is_none_or(|t| t.elapsed() >= again);
    if for_quest || for_buff {
        if shared.state.read().grail_walks.given_up(&quest_board::grail_recording(cfg)) {
            shared.info(format!("{biome}: nothing is offered, because the 'grail' path doesn't arrive at the Grail"));
        } else {
            shared.queue_task(TaskKind::Resonance { biome: biome.to_string() }, false);
        }
    }
    if cfg.auto_roll.enabled
        && let Some(kind) = auto_roll::on_biome_change(&cfg.auto_roll.off_in_biomes, before, biome)
    {
        shared.queue_task(kind, false);
    }
}

fn dispatch(shared: &Arc<Shared>, ev: GameEvent, png: Option<Vec<u8>>) {
    let cfg = shared.config.load_full();
    let running = shared.control.state() == RunState::Running;
    match ev {
        GameEvent::BiomeStarted { biome, at, at_join } => {
            shared.info(if at_join {
                format!("Biome present at join: {biome}")
            } else {
                format!("Biome started: {biome}")
            });
            let before = shared.state.write().ended_biome.take();
            if !at_join {
                let mut st = shared.stats.lock();
                st.record(Stat::Biome(&biome));
                st.add_history("biome", format!("{biome} started"));
            }
            let when = if at_join { BiomeSeen::AtJoin } else { BiomeSeen::Starting };
            if running {
                on_biome(shared, &cfg, (&biome, at), when, before.as_deref());
            }
        }
        GameEvent::BiomeEnded { biome, started, at } => {
            let dur = (at - started).num_seconds().max(0) as u64;
            shared.info(format!("Biome ended: {biome} ({})", fmt_duration(dur)));
            shared.state.write().ended_biome = Some(biome.clone());
            if !running {
                return;
            }
            if cfg.biomes.enabled && cfg.biomes.rule_for(&biome).notify_end {
                shared.webhook_send(messages::biome_ended(&biome, started, at), None);
            }
            if in_list(&cfg.limbo.exit_biomes, &biome) {
                shared.state.write().limbo_not_before = Some(reenter_at(&cfg));
            }
        }
        GameEvent::AuraChanged { to, seeding, .. } => {
            let Some(id) = to else { return };
            let clip = &cfg.auras.clip;
            if seeding || !running || !(cfg.auras.enabled || clip.enabled) {
                return;
            }
            if listener::secs_since_user_input() < cfg.auras.ignore_after_user_input_s as f64 {
                shared.info(format!("Equipped '{id}' right after your input; treated as a manual equip"));
                return;
            }
            let db = auras::db();
            let info = db.lookup(&id);
            let display = info.map(|i| i.name.clone()).unwrap_or_else(|| auras::pretty_id(&id));
            let biome = shared.state.read().biome.as_ref().map(|(b, _)| b.clone());
            let rarity = info.and_then(|i| db.effective_rarity(i, biome.as_deref()));
            if clip.enabled && rarity.is_some_and(|r| r >= clip.min_rarity) {
                shared.info(format!("Clip: {display} was rolled; pressing {} in {} s", clip.hotkey, clip.delay_s));
                shared.clips.lock().add(Instant::now() + Duration::from_secs(u64::from(clip.delay_s)));
            }
            if !cfg.auras.enabled {
                return;
            }
            if let Some(r) = rarity
                && r < cfg.auras.min_rarity_notify
            {
                shared.info(format!("Aura {display} ({}) is below the notify threshold", crate::util::fmt_rarity(r)));
                return;
            }
            shared.info(format!(
                "Aura rolled: {display}{}",
                rarity.map(|r| format!(" ({})", crate::util::fmt_rarity(r))).unwrap_or_default()
            ));
            {
                let mut st = shared.stats.lock();
                st.record(Stat::Aura(&display));
                st.add_history("aura", format!("{display} rolled"));
            }
            let ping = if rarity.is_some_and(|r| r >= cfg.auras.min_rarity_ping) {
                cfg.auras.ping.clone()
            } else {
                Ping::None
            };
            let shot = if cfg.auras.screenshot { shared.client_screenshot() } else { None };
            let payload = messages::aura(&display, rarity, biome.as_deref(), Utc::now(), &ping, shot.is_some());
            shared.webhook_send(payload, shot);
        }
        GameEvent::Session { state, .. } => {
            shared.info(format!("Roblox: {}", state.label()));
        }
        GameEvent::Joining { job_id, .. } => {
            shared.info(format!("Joining server {job_id}"));
            shared.state.write().left_server();
        }
        GameEvent::Disconnect { strength, line, .. } => {
            if strength == DisconnectStrength::Strong {
                shared.warn(format!("Disconnect: {line}"));
                shared.stats.lock().record(Stat::Disconnect);
            }
        }
        GameEvent::RejoinFailed { line, .. } => shared.warn(format!("Rejoin failed: {line}")),
        GameEvent::Merchant { merchant, at, source } => {
            // Before anything else: an arrival that doesn't count must not hide the one from the chosen source.
            if !cfg.merchants.source.accepts(source) {
                return;
            }
            {
                let mut seen = shared.merchant_seen.lock();
                let repeat = Duration::from_secs(cfg.merchants.repeat_after_s as u64);
                if seen.get(&merchant).is_some_and(|t| t.elapsed() < repeat) {
                    return;
                }
                seen.insert(merchant.clone(), Instant::now());
            }
            shared.info(format!("Merchant: {merchant} ({source:?})"));
            {
                let mut st = shared.stats.lock();
                st.record(Stat::Merchant(&merchant));
                st.add_history("merchant", format!("{merchant} arrived"));
            }
            shared.state.write().last_merchant = Some((merchant.clone(), Local::now()));
            if !running || !cfg.merchants.detect() {
                return;
            }
            let ab = &cfg.merchants.auto_buy;
            if ab.enabled {
                // The visit itself checks this too, but by then it has interrupted another task.
                let visited = shared.state.read().merchant_visits.get(&merchant).map(|t| t.elapsed());
                if let Some(ago) = visited.filter(|t| *t < merchant::REVISIT_AFTER) {
                    let min = ago.as_secs() / 60;
                    shared.info(format!("{merchant} was already visited {min} minutes ago, so no visit"));
                } else if ab.wants_visit(&merchant) {
                    let kind = TaskKind::MerchantVisit { merchant: merchant.clone(), arrived_at: at.timestamp() };
                    shared.queue_task(kind, false);
                } else {
                    shared.info(format!("Nothing is ticked to buy from {merchant}, so no visit"));
                }
            }
            let rule = cfg.merchants.rules.get(&merchant).cloned().unwrap_or_default();
            if cfg.merchants.enabled && rule.notify {
                let via_ocr = source == MerchantSource::ChatOcr;
                let shot = if via_ocr {
                    png
                } else if rule.screenshot {
                    shared.client_screenshot()
                } else {
                    None
                };
                let link = link_for(&cfg, cfg.merchants.include_link);
                let payload = messages::merchant(&merchant, at, link.as_deref(), &rule.ping, shot.is_some());
                shared.webhook_send(payload, shot);
            }
        }
        GameEvent::Eden { at } => {
            {
                let mut st = shared.state.write();
                if st.eden_seen.is_some_and(|t| t.elapsed() < eden::SAME_VISIT) {
                    return;
                }
                st.eden_seen = Some(Instant::now());
            }
            shared.info("Eden has appeared in The Limbo");
            {
                let mut st = shared.stats.lock();
                st.record(Stat::EdenSeen);
                st.add_history("eden", "Eden appeared in The Limbo");
            }
            if !running {
                return;
            }
            let ec = &cfg.limbo.eden;
            if ec.sign_contract {
                shared.queue_task(TaskKind::Eden { appeared_at: at.timestamp() }, false);
            }
            if ec.enabled {
                let png = png.filter(|_| ec.screenshot);
                shared.webhook_send(messages::eden(at, &ec.ping, png.is_some()), png);
            }
        }
        GameEvent::UnmatchedAsset { asset_id, line, .. } => {
            let mut st = shared.state.write();
            st.unmatched_assets.push_front(format!("{asset_id}: {line}"));
            st.unmatched_assets.truncate(30);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Supervisor thread

fn handle_pick(shared: &Arc<Shared>, x: i32, y: i32) {
    let Some(mut pick) = shared.state.write().pick.take() else { return };
    let Some(w) = window::find_roblox_window() else {
        shared.notice("Roblox window not found.");
        return;
    };
    let Some(client) = w.client_rect() else { return };
    if !client.contains(x, y) {
        shared.notice("That point is outside the Roblox window; try again.");
        shared.state.write().pick = Some(pick);
        return;
    }
    let key = pick.key.clone();
    let label = calibration::label(&key);
    match pick.kind {
        CalKind::Point => {
            let _ = shared.modify_config(|c| c.calibration.set_point_screen(&key, x, y, client));
            shared.notice(format!("Saved '{label}'."));
        }
        CalKind::Region => match pick.first {
            None => {
                pick.first = Some((x, y));
                let hk = shared.config.load().hotkeys.pick.clone();
                shared.state.write().pick = Some(pick);
                shared.notice(format!("Now point at its BOTTOM RIGHT corner and press {hk}."));
            }
            Some((x0, y0)) => {
                let r = Rect::new(x0.min(x), y0.min(y), (x - x0).abs().max(1), (y - y0).abs().max(1));
                let _ = shared.modify_config(|c| c.calibration.set_region_screen(&key, r, client));
                shared.notice(format!("Saved '{label}' ({}x{}).", r.w, r.h));
            }
        },
    }
}

/// Notice when the desktop stops sharing the screen with the macro, and when it's there again.
fn check_sight(shared: &Shared, cfg: &Config, sight: &mut watchdog::Sight) {
    let running = shared.control.state() == RunState::Running;
    let blind = setup::is_blind(running);
    if shared.state.read().blind != blind {
        shared.state.write().blind = blind;
    }
    let (title, text, color) = match sight.update(blind && running, Instant::now()) {
        None => return,
        Some(watchdog::SightNews::Lost) => (
            "The macro can't see the screen",
            "The desktop doesn't share the screen with the macro anymore, so tasks have to wait. The macro asks for it \
             again by itself if the desktop remembers the permission. Otherwise use the button on the Status page.",
            STATUS_YELLOW,
        ),
        // Or it was stopped.
        Some(watchdog::SightNews::Back) if blind => return,
        Some(watchdog::SightNews::Back) => {
            ("The macro sees the screen again", "The tasks that had to wait go on.", STATUS_GREEN)
        }
    };
    if blind {
        shared.warn(format!("{title}. {text}"));
    } else {
        shared.info(title);
    }
    if cfg.webhook.status_messages {
        shared.send_status(title, text, color, None);
    }
}

fn supervisor_thread(shared: &Arc<Shared>) {
    let mut last_watchdog = Instant::now();
    let mut last_save = Instant::now();
    let mut last_stats_hook = Instant::now();
    let mut last_slow = Instant::now() - Duration::from_secs(120);
    let mut last_cleanup: Option<Instant> = None;
    let mut watchdog = Watchdog::default();
    let mut first_preset = FirstPreset::default();
    let mut sight = watchdog::Sight::default();
    if shared.config.load().calibration.filled_in_small() {
        shared.warn(
            "Many places in the calibration are at the very edge of the Roblox window: the preset was probably filled in \
             while the window was small. The Status page has a button to fill it in again.",
        );
    }
    let mut last_question = Instant::now();
    let mut question = roll_question::Watch::default();
    loop {
        while let Ok(ev) = shared.listener.events.try_recv() {
            match ev {
                ListenerEvent::Start => start_macro(shared),
                ListenerEvent::Pause => toggle_pause(shared),
                ListenerEvent::Stop => stop_macro(shared),
                ListenerEvent::Pick { x, y } => handle_pick(shared, x, y),
                ListenerEvent::RecordStop => shared.record_stop.store(true, Ordering::SeqCst),
            }
        }
        let cfg = shared.config.load_full();
        let running = shared.control.state() == RunState::Running;

        if last_watchdog.elapsed() >= Duration::from_secs(1) {
            last_watchdog = Instant::now();
            for message in take_broken_files() {
                shared.warn(message.as_str());
                shared.state.write().broken_files.push(message);
            }
            first_preset.check(shared, &cfg);
            top_up_calibration(shared, &cfg);
            watchdog.check(shared, &cfg);
            check_sight(shared, &cfg, &mut sight);
        }

        if running && last_question.elapsed() >= ROLL_QUESTION_CHECK {
            last_question = Instant::now();
            if question.update(roll_question_shown(shared, &cfg), Instant::now()) {
                shared.warn(format!("{ROLL_QUESTION} The macro leaves that to you."));
                shared.notice(ROLL_QUESTION);
                shared.send_status("Equip or Delete?", ROLL_QUESTION, STATUS_YELLOW, shared.client_screenshot());
            }
        }

        if last_save.elapsed() >= Duration::from_secs(60) {
            last_save = Instant::now();
            let due = {
                let mut stats = shared.stats.lock();
                if running {
                    stats.record(Stat::Uptime(60));
                }
                let due = summary::take_due(&mut stats, &cfg, Utc::now());
                stats.save();
                due
            };
            if let Some(payload) = due {
                shared.webhook_send(payload, None);
                shared.info("Posted the daily summary");
            }
        }

        if running
            && cfg.webhook.stats_every_min > 0
            && last_stats_hook.elapsed() >= Duration::from_secs(cfg.webhook.stats_every_min as u64 * 60)
        {
            last_stats_hook = Instant::now();
            let s = shared.stats.lock().session.clone();
            let desc = format!(
                "Biomes: {}\nMerchants: {}\nAuras: {}\nFish: {}\nItems used: {}\nRelaunches: {}",
                s.biomes.values().sum::<u64>(),
                s.merchants.values().sum::<u64>(),
                s.auras,
                s.fish_caught,
                s.items_used.values().sum::<u64>(),
                s.relaunches
            );
            shared.send_status("Session stats", &desc, STATUS_GREY, None);
        }

        if last_cleanup.is_none_or(|t| t.elapsed() >= Duration::from_secs(24 * 3600)) {
            last_cleanup = Some(Instant::now());
            let (shared, keep) = (shared.clone(), (cfg.general.keep_screenshots, cfg.general.keep_reels));
            std::thread::spawn(move || {
                let (shots, reels) = cleanup::run(&crate::util::data_subdir("logs"), keep.0, keep.1);
                if shots + reels > 0 {
                    shared.info(format!(
                        "Logs folder: deleted {shots} old screenshots and {reels} old reel recordings (see the General \
                         page)"
                    ));
                }
            });
        }

        if last_slow.elapsed() >= Duration::from_secs(60) {
            last_slow = Instant::now();
            let warnings = fflags::check_running_client().unwrap_or_default();
            let ocr = shared.ocr.status();
            let mut st = shared.state.write();
            st.fflag_warnings = warnings;
            st.ocr_ok = Some(ocr);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Reads the chat for merchants and Eden. On a thread of its own, because a reading can take seconds, and the supervisor
/// has hotkeys to handle.
fn chat_thread(shared: &Arc<Shared>) {
    let mut last_ocr = Instant::now();
    let mut arrivals = merchant_ocr::ArrivalTracker::default();
    let mut last_eden = Instant::now();
    let mut eden_arrivals = merchant_ocr::ArrivalTracker::default();
    let mut chat_for: Option<(bool, Option<String>)> = None;
    let mut chat_watch = chat::Watch::default();
    loop {
        let cfg = shared.config.load_full();
        let running = shared.control.state() == RunState::Running;

        // The chat changes completely with a new server, and lines already in it when the macro
        // starts are not new arrivals: start over (the first read only takes note of them). A
        // pause keeps what was seen, so an arrival during the pause is reported on resume.
        let chat_key = (shared.control.state() != RunState::Stopped, shared.state.read().job_id.clone());
        if chat_for.as_ref() != Some(&chat_key) {
            arrivals.reset();
            eden_arrivals.reset();
            chat_for = Some(chat_key);
        }
        if running
            && cfg.merchants.detect()
            && cfg.merchants.source != CfgMerchantSource::Logs
            && last_ocr.elapsed() >= Duration::from_secs(cfg.merchants.ocr_interval_s.max(3) as u64)
        {
            last_ocr = Instant::now();
            let ok = {
                let st = shared.state.read();
                st.playing()
            };
            if ok
                && shared.ocr.status().is_ok()
                && let Some(client) =
                    window::find_roblox_window().and_then(|w| w.is_foreground().then(|| w.client_rect()).flatten())
                && let Some(read) = merchant_ocr::read(&cfg, client, &shared.ocr)
            {
                if chat_watch.update(chat::is_open(&cfg.calibration, client), read.visible, Instant::now()) {
                    shared.warn(chat::CLOSED);
                    shared.notice(chat::CLOSED);
                    shared.send_status("Chat closed", chat::CLOSED, STATUS_YELLOW, shared.client_screenshot());
                }
                for merchant in arrivals.update(&read.counts, read.visible, Instant::now()) {
                    let _ = shared.event_tx.send((
                        GameEvent::Merchant {
                            merchant: merchant.to_string(),
                            at: Utc::now(),
                            source: MerchantSource::ChatOcr,
                        },
                        Some(read.crop.to_png()),
                    ));
                }
            }
        }

        let ec = &cfg.limbo.eden;
        if running && (ec.enabled || ec.sign_contract) && last_eden.elapsed() >= EDEN_CHECK {
            last_eden = Instant::now();
            // Only somebody in The Limbo gets the message.
            let ok = {
                let st = shared.state.read();
                st.playing() && st.in_limbo
            };
            if ok
                && shared.ocr.status().is_ok()
                && let Some(client) =
                    window::find_roblox_window().and_then(|w| w.is_foreground().then(|| w.client_rect()).flatten())
                && let Some(read) = eden::read_chat(&cfg, client, &shared.ocr)
                && !eden_arrivals.update(&read.counts, read.visible, Instant::now()).is_empty()
            {
                let _ = shared.event_tx.send((GameEvent::Eden { at: Utc::now() }, Some(read.crop.to_png())));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// How often the chat is read for Eden's message, which stays in it for minutes.
const EDEN_CHECK: Duration = Duration::from_secs(10);

/// How often the screen is checked for the game's question about a rolled aura.
const ROLL_QUESTION_CHECK: Duration = Duration::from_secs(3);
const ROLL_QUESTION: &str = "The game asks whether to equip or delete an aura you rolled, because your Aura Storage is \
                             full. Nothing more is rolled until you answer.";

/// Whether the game asks what to do with a rolled aura. `None` when that can't be said: another window, or
/// one that a task opened, may be in front of it.
fn roll_question_shown(shared: &Shared, cfg: &Config) -> Option<bool> {
    let idle = {
        let st = shared.state.read();
        if !st.playing() {
            return None;
        }
        st.current_kind.is_none()
    };
    let w = window::find_roblox_window()?;
    let shown = roll_question::shown(&cfg.calibration, w.client_rect()?)?;
    (shown || (idle && w.is_foreground())).then_some(shown)
}

/// Is this window maximized, as far as the system can tell? Tiling compositors on Linux don't call a window that, and
/// macOS doesn't say.
fn maximized(w: &window::RobloxWindow) -> bool {
    w.is_maximized() || !cfg!(windows)
}

/// Fills in the preset on a new install, once the Roblox window is the size it was made for.
#[derive(Default)]
struct FirstPreset {
    /// The window's place and size, and since when it has been that: Roblox changes it while it starts.
    steady: Option<(Rect, Instant)>,
}

impl FirstPreset {
    fn check(&mut self, shared: &Arc<Shared>, cfg: &Config) {
        let waits = self.fill_in(shared, cfg);
        if shared.state.read().preset_waits != waits {
            shared.state.write().preset_waits = waits;
            if let Some(why) = waits {
                shared.warn(format!("The built-in places aren't filled in yet. {why}"));
            }
            shared.repaint();
        }
    }

    /// Returns what the user has to do first, if anything.
    fn fill_in(&mut self, shared: &Arc<Shared>, cfg: &Config) -> Option<&'static str> {
        let preset = calibration::preset(cfg.calibration.pending_preset.as_ref()?)?;
        let w = window::find_roblox_window()?;
        let (client, mon) = (w.client_rect()?, w.monitor_rect()?);
        let since = match self.steady {
            Some((r, since)) if r == client => since,
            _ => Instant::now(),
        };
        self.steady = Some((client, since));
        if since.elapsed() < Duration::from_secs(2) {
            return shared.state.read().preset_waits;
        }
        let fit = preset.fit(client, mon, maximized(&w));
        if let Fit::No(why) = fit {
            return Some(why);
        }
        let mut n = 0;
        let filled = shared.modify_config(|c| {
            n = c.calibration.apply_preset(preset, (mon.x, mon.y), client);
            c.calibration.unchecked = fit == Fit::Roughly;
        });
        if filled.is_ok() {
            let name = preset.name;
            shared.info(format!(
                "Applied default calibration preset '{name}' ({n} entries). Verify with the Test buttons."
            ));
        }
        None
    }
}

/// Fill in calibration keys that a newer version added to the preset the user applied (e.g. the
/// v0.4.0 daily quest and NPC dialogue entries). Without this, everyone who calibrated before an
/// update silently lacks the new keys and the features that need them never run. Keys that are
/// already calibrated, or that the user cleared, are left alone.
fn top_up_calibration(shared: &Arc<Shared>, cfg: &Config) {
    let Some(preset) = cfg.calibration.preset_with_new_keys() else { return };
    let Some(w) = window::find_roblox_window() else { return };
    let (Some(client), Some(mon)) = (w.client_rect(), w.monitor_rect()) else { return };
    // In fullscreen, or in the small window Roblox starts with, the preset's places would be off.
    if !cfg.calibration.fits(client, mon) || matches!(preset.fit(client, mon, maximized(&w)), Fit::No(_)) {
        return;
    }
    let mut added = Vec::new();
    if shared.modify_config(|c| added = c.calibration.top_up_preset(preset, (mon.x, mon.y), client)).is_err()
        || added.is_empty()
    {
        return;
    }
    let names: Vec<&str> = added.iter().map(|k| calibration::label(k)).collect();
    shared.info(format!(
        "Added {} calibration entries that are new in preset '{}': {}. Verify them with the Test buttons.",
        added.len(),
        preset.name,
        names.join(", ")
    ));
}

/// Carries out what [`watchdog::decide`] says, and remembers what that needs.
#[derive(Default)]
struct Watchdog {
    roblox_seen: bool,
    /// Since when both Roblox and the macro run, with no relaunch going on.
    up_since: Option<DateTime<Utc>>,
    start_pressed: Option<DateTime<Utc>>,
    /// The last warning, given once until Roblox is in the game again.
    told: Option<&'static str>,
}

impl Watchdog {
    fn check(&mut self, shared: &Arc<Shared>, cfg: &Config) {
        let running = process::roblox_running();
        self.roblox_seen |= running;
        if shared.control.state() != RunState::Running || !cfg.relaunch.enabled {
            (self.up_since, self.start_pressed, self.told) = (None, None, None);
            return;
        }
        let relaunch_prio = (TaskKind::Relaunch { reason: String::new() }).priority();
        if shared.control.pending() >= relaunch_prio || shared.state.read().relaunching {
            self.up_since = None;
            return;
        }
        let now = Utc::now();
        self.up_since = running.then(|| self.up_since.unwrap_or(now));
        let expected = self.roblox_seen || cfg.general.launch_roblox_on_start;
        let view = {
            let mut st = shared.state.write();
            if running && st.session == SessionState::InGame && st.lost.is_none() {
                st.relaunch_failed = None;
                self.told = None;
            }
            watchdog::View {
                now,
                running: (running || expected).then_some(running),
                up_since: self.up_since,
                session: st.session,
                session_at: st.session_at,
                log_known: st.log_known,
                lost: st.lost.clone(),
                pressed_at: self.start_pressed,
                has_link: links::is_valid(&cfg.general.private_server_link),
                failed: st.relaunch_failed,
            }
        };
        match watchdog::decide(&view, &cfg.relaunch) {
            Action::Wait => {}
            Action::PressStart => {
                self.start_pressed = Some(now);
                shared.info("Stuck in the main menu; pressing Start");
                shared.queue_task(TaskKind::PressStart, false);
            }
            Action::Relaunch(why) => force_relaunch(shared, &why),
            Action::Warn(text) => {
                if self.told.replace(text) != Some(text) {
                    shared.warn(text);
                    if cfg.webhook.status_messages {
                        shared.send_status("The macro is waiting", text, STATUS_YELLOW, None);
                    }
                }
            }
        }
    }
}

fn force_relaunch(shared: &Arc<Shared>, reason: &str) {
    shared.warn(format!("Relaunching: {reason}"));
    // Abort whatever the actor is doing (it cannot work without a game). This has to come first: a relaunch that had
    // begun already would be aborted too.
    shared.control.bump_epoch();
    shared.queue_task(TaskKind::Relaunch { reason: reason.to_string() }, false);
}

// ---------------------------------------------------------------------------------------------
// Actor thread

struct Scheduler {
    due: HashMap<String, Instant>,
    started: bool,
    /// UTC date of the last check. The game's daily reset is at 00:00 UTC (7 pm EST, 8 pm EDT).
    utc_day: NaiveDate,
    /// When to look for the Daily Rewards window next.
    daily_reward_checks: Vec<Instant>,
}

/// After the daily reset, the Daily Rewards window is looked for this long after it. The later
/// checks catch a window that opens late, or that another task had covered.
const DAILY_REWARD_AFTER_RESET: [Duration; 3] =
    [Duration::from_secs(20), Duration::from_secs(120), Duration::from_secs(300)];
/// The window can also open on joining a server; checked this long after starting or rejoining.
const DAILY_REWARD_AFTER_JOIN: Duration = Duration::from_secs(20);
/// When a trip to the Fishing Shop didn't get everything on today's list, the next one is this long
/// after it.
const FISHING_SHOP_RETRY: Duration = Duration::from_secs(60 * 60);
/// The same for Fischl, in case a visit ends without her knowing (something stopped it).
const FISCHL_RETRY: Duration = Duration::from_secs(20 * 60);
/// The same for the Memory Match, when a walk to it didn't end in a game.
const MEMORY_MATCH_RETRY: Duration = Duration::from_secs(30 * 60);
/// When it ended in the middle of one.
const MEMORY_MATCH_GO_ON: Duration = Duration::from_secs(3 * 60);

impl Scheduler {
    fn new() -> Self {
        Self { due: HashMap::new(), started: false, utc_day: Utc::now().date_naive(), daily_reward_checks: Vec::new() }
    }

    fn reset(&mut self) {
        self.due.clear();
        self.started = false;
        self.daily_reward_checks.clear();
    }

    /// The game was (re)joined: the Daily Rewards window may be open.
    fn joined(&mut self) {
        self.daily_reward_checks.push(Instant::now() + DAILY_REWARD_AFTER_JOIN);
    }

    fn start(&mut self, cfg: &Config) {
        let now = Instant::now();
        self.due.insert("dailies".into(), now + Duration::from_secs(60));
        self.due.insert("season_pass".into(), now + Duration::from_secs(120));
        self.due.insert("storage_upgrade".into(), now + Duration::from_secs(150));
        self.due.insert("quest_board".into(), now + Duration::from_secs(180));
        self.due.insert("auto_roll".into(), now + Duration::from_secs(10));
        self.due.insert("fishing_shop".into(), now + Duration::from_secs(300));
        self.due.insert("fischl".into(), now + Duration::from_secs(315));
        self.due.insert("roulette".into(), now + Duration::from_secs(330));
        self.daily_reward_checks.push(now + DAILY_REWARD_AFTER_JOIN);
        for i in 0..cfg.items.interval_rules.len() {
            if let Some((item, nth)) = cfg.items.interval_ref(i) {
                self.due.insert(item_key(&item, nth), now + Duration::from_secs(5 + 3 * i as u64));
            }
        }
        // A board from a stopped game covers the screen.
        let memory_match = if memory_match::unfinished() { 5 } else { 200 };
        self.due.insert("memory_match".into(), now + Duration::from_secs(memory_match));
        for i in 0..cfg.workshop.jobs.len() {
            if let Some((recipe, nth)) = cfg.workshop.job_ref(i) {
                self.due.insert(workshop_key(&recipe, nth), now + Duration::from_secs(270));
            }
        }
        // Every craft job's first run is together, so they share one trip to the cauldron.
        for i in 0..cfg.crafting.jobs.len() {
            if let Some((potion, nth)) = cfg.crafting.job_ref(i) {
                self.due.insert(craft_key(&potion, nth), now + Duration::from_secs(240));
            }
        }
        self.started = true;
    }

    /// `shop_stuck`: Captain Flarg can't sell anything (see `SharedState::fishing_shop_stuck`).
    fn due_tasks(&mut self, cfg: &Config, shop_stuck: bool) -> Vec<TaskKind> {
        if !self.started {
            self.start(cfg);
        }
        let now = Instant::now();
        let day = Utc::now().date_naive();
        if day != self.utc_day {
            self.utc_day = day;
            self.daily_reward_checks.extend(DAILY_REWARD_AFTER_RESET.iter().map(|d| now + *d));
        }
        let mut out = Vec::new();
        let mut check =
            |key: String, enabled: bool, every_min: f32, kind: TaskKind, due: &mut HashMap<String, Instant>| {
                if !enabled {
                    return;
                }
                let entry = due.entry(key).or_insert(now + Duration::from_secs(5));
                if now >= *entry {
                    *entry = now + Duration::from_secs_f32((every_min.max(0.5)) * 60.0);
                    out.push(kind);
                }
            };
        check("dailies".into(), cfg.dailies.enabled, cfg.dailies.every_min, TaskKind::Dailies, &mut self.due);
        check(
            "season_pass".into(),
            cfg.season_pass.enabled,
            cfg.season_pass.every_min,
            TaskKind::SeasonPass,
            &mut self.due,
        );
        check(
            "storage_upgrade".into(),
            cfg.storage_upgrade.enabled,
            cfg.storage_upgrade.every_min,
            TaskKind::StorageUpgrade,
            &mut self.due,
        );
        check("roulette".into(), cfg.roulette.enabled, cfg.roulette.every_min, TaskKind::Roulette, &mut self.due);
        check(
            "quest_board".into(),
            cfg.quest_board.enabled,
            cfg.quest_board.every_min,
            TaskKind::QuestBoard,
            &mut self.due,
        );
        check(
            "auto_roll".into(),
            cfg.auto_roll.enabled,
            cfg.auto_roll.check_every_min,
            TaskKind::AutoRollCheck,
            &mut self.due,
        );
        for (i, r) in cfg.items.interval_rules.iter().enumerate() {
            let Some((item, nth)) = cfg.items.interval_ref(i) else { continue };
            check(
                item_key(&item, nth),
                r.enabled && !r.item.trim().is_empty(),
                r.every_min,
                TaskKind::IntervalItem { item, nth },
                &mut self.due,
            );
        }
        // Once a day, so there's usually nothing to do. A new day (new stock) is noticed within a minute.
        let shop_due = self.due.entry("fishing_shop".into()).or_insert(now + Duration::from_secs(5));
        if now >= *shop_due {
            let go = !shop_stuck && fishing_shop::due_now(&cfg.fishing.auto_buy);
            *shop_due = now + if go { FISHING_SHOP_RETRY } else { Duration::from_secs(60) };
            if go {
                out.push(TaskKind::FishingShop);
            }
        }
        // She keeps the time of the next visit herself.
        let fischl_due = self.due.entry("fischl".into()).or_insert(now + Duration::from_secs(5));
        if now >= *fischl_due {
            let go = fischl::due_now(&cfg.fischl);
            *fischl_due = now + if go { FISCHL_RETRY } else { Duration::from_secs(60) };
            if go {
                out.push(TaskKind::Fischl);
            }
        }
        // Twice a day, by a time that's kept across restarts.
        let match_due = self.due.entry("memory_match".into()).or_insert(now + Duration::from_secs(5));
        if now >= *match_due {
            let go = memory_match::due_now(&cfg.memory_match);
            *match_due = now + if go { MEMORY_MATCH_RETRY } else { Duration::from_secs(60) };
            if go {
                out.push(TaskKind::MemoryMatch);
            }
        }
        // Each craft job has its own interval; the ones due now go in one task (one trip).
        let mut craft_due = Vec::new();
        if cfg.crafting.enabled {
            for (i, j) in cfg.crafting.jobs.iter().enumerate() {
                let Some((potion, nth)) = cfg.crafting.job_ref(i) else { continue };
                if !j.enabled || potion.is_empty() {
                    continue;
                }
                let entry = self.due.entry(craft_key(&potion, nth)).or_insert(now + Duration::from_secs(5));
                if now >= *entry {
                    *entry = now + Duration::from_secs_f32(j.every_min.max(0.5) * 60.0);
                    craft_due.push((potion, nth));
                }
            }
        }
        if !craft_due.is_empty() {
            out.push(TaskKind::CraftDue { jobs: craft_due });
        }
        let mut recipes_due = Vec::new();
        if cfg.workshop.enabled {
            for (i, j) in cfg.workshop.jobs.iter().enumerate() {
                let Some((recipe, nth)) = cfg.workshop.job_ref(i) else { continue };
                if !j.enabled || recipe.is_empty() {
                    continue;
                }
                let entry = self.due.entry(workshop_key(&recipe, nth)).or_insert(now + Duration::from_secs(5));
                if now >= *entry {
                    *entry = now + Duration::from_secs_f32(j.every_min.max(0.5) * 60.0);
                    recipes_due.push((recipe, nth));
                }
            }
        }
        if !recipes_due.is_empty() {
            out.push(TaskKind::WorkshopDue { jobs: recipes_due });
        }
        let checks = self.daily_reward_checks.len();
        self.daily_reward_checks.retain(|t| *t > now);
        if cfg.daily_reward.enabled && self.daily_reward_checks.len() < checks {
            out.push(TaskKind::DailyReward);
        }
        out
    }

    fn retry_soon(&mut self, kind: &TaskKind) {
        let key = match kind {
            TaskKind::Dailies => "dailies".to_string(),
            TaskKind::SeasonPass => "season_pass".into(),
            TaskKind::DailyReward => {
                self.daily_reward_checks.push(Instant::now() + Duration::from_secs(30));
                return;
            }
            TaskKind::QuestBoard => "quest_board".into(),
            TaskKind::FishingShop => "fishing_shop".into(),
            TaskKind::Fischl => "fischl".into(),
            TaskKind::StorageUpgrade => "storage_upgrade".into(),
            TaskKind::MemoryMatch => "memory_match".into(),
            TaskKind::Roulette => "roulette".into(),
            TaskKind::AutoRollCheck => "auto_roll".into(),
            TaskKind::IntervalItem { item, nth } => item_key(item, *nth),
            TaskKind::CraftDue { jobs } => {
                // Right after what cut it off, before the idle activity walks away from the cauldron.
                for (potion, nth) in jobs {
                    self.due.insert(craft_key(potion, *nth), Instant::now());
                }
                return;
            }
            TaskKind::WorkshopDue { jobs } => {
                for (recipe, nth) in jobs {
                    self.due.insert(workshop_key(recipe, *nth), Instant::now());
                }
                return;
            }
            _ => return,
        };
        self.due.insert(key, Instant::now() + Duration::from_secs(30));
    }
}

/// Scheduler key of an interval item rule. Rules are keyed by their item (and which copy of it),
/// not their place in the list, so reordering the list keeps every rule's timer.
fn item_key(item: &str, nth: usize) -> String {
    format!("item:{}:{nth}", crate::util::norm_key(item))
}

/// Scheduler key of a craft job (see [`item_key`]).
fn craft_key(potion: &str, nth: usize) -> String {
    format!("craft:{}:{nth}", crate::util::norm_key(potion))
}

/// Scheduler key of a recipe at Jake's Workshop.
fn workshop_key(recipe: &str, nth: usize) -> String {
    format!("workshop:{}:{nth}", crate::util::norm_key(recipe))
}

/// Add a scheduled task to the queue. Due craft jobs join a crafting task that is already waiting,
/// so they share its trip to the cauldron (or to Jake); other tasks are queued once.
fn queue_scheduled(queue: &mut Vec<QueuedTask>, kind: TaskKind) {
    for waiting in queue.iter_mut() {
        let (jobs, queued) = match (&kind, &mut waiting.kind) {
            (TaskKind::CraftDue { jobs }, TaskKind::CraftDue { jobs: queued })
            | (TaskKind::WorkshopDue { jobs }, TaskKind::WorkshopDue { jobs: queued }) => (jobs, queued),
            _ => continue,
        };
        for j in jobs {
            if !queued.contains(j) {
                queued.push(j.clone());
            }
        }
        return;
    }
    if !queue.iter().any(|q| q.kind == kind) {
        queue.push(QueuedTask { kind, manual: false, seq: 0, reply: None, paused_in: None });
    }
}

/// Add an action from the Schedule page. `seq`: actions for the same time run in the order of the list.
fn queue_planned(queue: &mut Vec<QueuedTask>, kind: TaskKind, seq: u64) {
    if !queue.iter().any(|q| q.kind == kind) {
        queue.push(QueuedTask { kind, manual: false, seq, reply: None, paused_in: None });
    }
}

fn pop_task(queue: &mut Vec<QueuedTask>, can_run: impl Fn(&QueuedTask) -> bool) -> Option<QueuedTask> {
    let idx = queue.iter().enumerate().filter(|(_, t)| can_run(t)).max_by(|a, b| a.1.cmp(b.1)).map(|(i, _)| i)?;
    Some(queue.remove(idx))
}

fn recompute_pending(shared: &Shared, queue: &[QueuedTask]) {
    shared.control.set_pending(queue.iter().map(|t| t.kind.cut_in_priority()).max().unwrap_or(0));
}

fn execute(shared: &Arc<Shared>, task: &QueuedTask, fishing_state: &mut FishingState) -> (bool, Option<Abort>) {
    let label = task.kind.label();
    {
        let mut st = shared.state.write();
        st.current_task = Some(label.clone());
        st.current_kind = Some(task.kind.clone());
        st.detail.clear();
    }
    shared.repaint();
    if let Some(tx) = &task.reply {
        let _ = tx.send(TaskUpdate::Started);
    }
    let mut ctx = Ctx::new(shared.clone(), task.prio(), task.kind.preemptible(), task.manual);
    if task.kind.enters_game() {
        ctx = ctx.joining();
    }
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| tasks::run(&mut ctx, &task.kind)));
    input::release_all();
    let moved = ctx.moved || task.kind.moves_character();
    if ctx.sold_fish {
        fishing_state.casts_since_sell = 0;
    }
    let (screenshot, answer) = (ctx.screenshot.take(), ctx.answer.take());
    let abort = match result {
        Ok(Ok(())) => {
            shared.info(format!("{label}: done"));
            None
        }
        Ok(Err(e)) => {
            match &e {
                Abort::Stopped => shared.info(format!("{label}: stopped")),
                Abort::Preempted => shared.info(format!("{label}: paused for a higher-priority task")),
                Abort::Rejoined => {
                    shared.warn(format!("{label}: given up, because {e}"));
                    if task.manual {
                        shared.notice(format!("{label}: given up, because {e}"));
                    }
                }
                Abort::Failed(m) => {
                    shared.warn(format!("{label} failed: {m}"));
                    if task.manual {
                        shared.notice(format!("{label} failed: {m}"));
                    }
                }
            }
            Some(e)
        }
        Err(_) => {
            // Or the macro would think that it's still relaunching.
            shared.state.write().relaunching = false;
            shared.error(format!("{label}: internal error (panic)"));
            Some(Abort::Failed("panic".into()))
        }
    };
    {
        let mut st = shared.state.write();
        st.current_task = None;
        st.current_kind = None;
        st.detail.clear();
    }
    shared.repaint();
    if let Some(tx) = &task.reply {
        if let Some(png) = screenshot {
            let _ = tx.send(TaskUpdate::Screenshot(png));
        }
        if let Some(text) = answer {
            let _ = tx.send(TaskUpdate::Answer(text));
        }
        let goes_on = task.manual && abort == Some(Abort::Preempted);
        let end = || TaskUpdate::Finished(abort.clone().map_or(Ok(()), Err));
        let _ = tx.send(if goes_on { TaskUpdate::Paused } else { end() });
    }
    (moved, abort)
}

/// Whether a task stays in the queue while the macro is stopped: one started by hand, unless Stop was pressed after
/// another task had cut it off.
fn stays_after_stop(task: &QueuedTask, epoch: u64) -> bool {
    let stopped_since = task.paused_in.is_some_and(|e| e != epoch);
    if stopped_since && let Some(tx) = &task.reply {
        let _ = tx.send(TaskUpdate::Finished(Err(Abort::Stopped)));
    }
    task.manual && !stopped_since
}

/// Tasks waited this long for Roblox to be in the game.
const TASKS_WAIT_WARNING: Duration = Duration::from_secs(5 * 60);

fn actor_thread(shared: &Arc<Shared>, rx: &Receiver<QueuedTask>) {
    let mut queue: Vec<QueuedTask> = Vec::new();
    let mut sched = Scheduler::new();
    let mut fishing_state = FishingState::default();
    let mut idle_dirty = true;
    let mut fish_fail_streak = 0u32;
    let mut planned = schedule::Progress::load();
    // The last join that was dealt with.
    let mut seen_join: Option<u32> = None;
    // Since when tasks wait for Roblox to be in the game, and whether that was reported.
    let mut waiting_since: Option<(Instant, bool)> = None;
    loop {
        while let Ok(t) = rx.try_recv() {
            if !queue.iter().any(|q| q.kind == t.kind) {
                queue.push(t);
            }
        }
        recompute_pending(shared, &queue);
        shared.press_due_clip();
        let cfg = shared.config.load_full();
        match shared.control.state() {
            RunState::Stopped => {
                sched.reset();
                seen_join = {
                    let st = shared.state.read();
                    st.playing().then_some(st.joins)
                };
                fishing_state = FishingState::default();
                idle_dirty = true;
                queue.retain(|t| stays_after_stop(t, shared.control.epoch()));
                if let Some(mut t) = pop_task(&mut queue, |t| t.manual) {
                    let (_, abort) = execute(shared, &t, &mut fishing_state);
                    if abort == Some(Abort::Preempted) {
                        t.paused_in = Some(shared.control.epoch());
                        queue.push(t);
                    }
                    continue;
                }
                waiting_since = None;
                if !shared.state.read().craft_progress.is_empty() {
                    shared.state.write().craft_progress.clear();
                }
                shared.control.sleep(Duration::from_millis(300));
                continue;
            }
            RunState::Paused => {
                waiting_since = None;
                shared.control.sleep(Duration::from_millis(300));
                continue;
            }
            RunState::Running => {}
        }
        for kind in planned.due(&cfg.schedule, Utc::now()) {
            shared.info(format!("Scheduled: {}", kind.label()));
            queue_planned(&mut queue, kind, shared.task_seq.fetch_add(1, Ordering::SeqCst));
        }
        let shop_stuck = shared.state.read().fishing_shop_stuck;
        for kind in sched.due_tasks(&cfg, shop_stuck) {
            queue_scheduled(&mut queue, kind);
        }
        let (playing, blind, joins) = {
            let st = shared.state.read();
            (st.playing(), st.blind, st.joins)
        };
        // In the game after a join, whether the macro's or the game's own.
        if playing && seen_join != Some(joins) {
            seen_join = Some(joins);
            sched.joined();
            idle_dirty = true;
            fishing_state.moved_away();
        }
        // A screen that isn't shared has its own message.
        if playing || blind || queue.is_empty() {
            waiting_since = None;
        } else if waiting_since.get_or_insert_with(|| (Instant::now(), false)).0.elapsed() >= TASKS_WAIT_WARNING
            && let Some((_, told)) = waiting_since.as_mut()
            && !std::mem::replace(told, true)
        {
            let text = format!("Roblox hasn't been in the game for a while. Tasks waiting for it: {}", queue.len());
            shared.warn(&text);
            // With it on, the watchdog reports what it does about it.
            if cfg.webhook.status_messages && !cfg.relaunch.enabled {
                shared.send_status("The macro is waiting", &text, STATUS_YELLOW, None);
            }
        }
        if let Some(mut t) = pop_task(&mut queue, |t| t.can_run(playing)) {
            recompute_pending(shared, &queue);
            let (moved, abort) = execute(shared, &t, &mut fishing_state);
            if moved {
                idle_dirty = true;
            }
            if matches!(abort, Some(Abort::Failed(_))) && t.kind == TaskKind::MemoryMatch && memory_match::unfinished()
            {
                sched.due.insert("memory_match".into(), Instant::now() + MEMORY_MATCH_GO_ON);
            }
            // Stopped, but the macro still runs: for a relaunch.
            let relaunch = abort == Some(Abort::Stopped) && shared.control.state() == RunState::Running;
            let rejoined = abort == Some(Abort::Rejoined) || relaunch;
            let preempted = abort == Some(Abort::Preempted);
            if t.manual {
                // After a rejoin the user was told to start it again.
                if preempted {
                    t.paused_in = Some(shared.control.epoch());
                    queue.push(t);
                }
            } else if preempted || rejoined {
                let mut kind = t.kind.clone();
                if let TaskKind::CraftDue { jobs } = &mut kind {
                    *jobs = crafting::unfinished(&mut shared.state.write().craft_progress, jobs);
                }
                sched.retry_soon(&kind);
                if t.kind.again_when_cut_off() {
                    queue.push(t);
                }
            }
            continue;
        }
        idle_step(shared, &cfg, &mut fishing_state, &mut idle_dirty, &mut fish_fail_streak);
    }
}

fn idle_step(
    shared: &Arc<Shared>,
    cfg: &Config,
    fishing_state: &mut FishingState,
    idle_dirty: &mut bool,
    fails: &mut u32,
) {
    let (playing, in_limbo, not_before, fishing_quest, biome) = {
        let st = shared.state.read();
        (
            st.playing(),
            st.in_limbo,
            st.limbo_not_before,
            st.active_quests.iter().any(|q| q.type_id == "fishing"),
            st.biome.as_ref().map(|(b, _)| b.clone()),
        )
    };
    if !playing {
        shared.control.sleep(Duration::from_millis(500));
        return;
    }
    let mut idle = cfg.general.idle_activity;
    if idle == IdleActivity::None && fishing_quest && cfg.calibration.is_set("fishing_bar_region") {
        idle = IdleActivity::Fishing;
    }
    match idle {
        IdleActivity::Fishing => {
            shared.state.write().current_task = Some("Fishing".into());
            let mut ctx = Ctx::new(shared.clone(), 10, true, false);
            let mut fish = || {
                ui::close_left_menu(&mut ctx)?;
                chat::restore(&mut ctx)?;
                if *idle_dirty || !fishing_state.ready {
                    fishing::setup(&mut ctx, fishing_state)?;
                    *idle_dirty = false;
                }
                fishing::cycle(&mut ctx, fishing_state)?;
                if cfg.fishing.sell_enabled && fishing_state.casts_since_sell >= cfg.fishing.casts_before_sell.max(1) {
                    fishing::sell_trip(&mut ctx, fishing_state)?;
                }
                Ok(())
            };
            let result = std::panic::catch_unwind(AssertUnwindSafe(&mut fish))
                .unwrap_or_else(|_| Err(Abort::Failed("internal error. The log file has the details".into())));
            input::release_all();
            shared.state.write().current_task = None;
            match result {
                Ok(()) => *fails = 0,
                Err(Abort::Failed(m)) => {
                    *fails += 1;
                    shared.warn(format!("Fishing: {m}"));
                    fishing_state.ready = false;
                    let backoff = (3 * (*fails).min(10)) as u64;
                    shared.control.sleep(Duration::from_secs(backoff));
                }
                Err(_) => {
                    fishing_state.ready = false;
                }
            }
        }
        IdleActivity::Limbo => {
            if biome.as_deref().is_some_and(|b| in_list(&cfg.limbo.exit_biomes, b)) {
                // Its end can be seen here before its event is handled.
                shared.state.write().limbo_not_before = Some(reenter_at(cfg));
            } else if !in_limbo && not_before.is_none_or(|t| Instant::now() >= t) {
                shared.queue_task(TaskKind::LimboEnter, false);
                return;
            }
            anti_afk_tick(shared, cfg);
        }
        IdleActivity::None => anti_afk_tick(shared, cfg),
    }
}

/// When to go back to Limbo if the biome it was left for ends now.
fn reenter_at(cfg: &Config) -> Instant {
    Instant::now() + Duration::from_secs(u64::from(cfg.limbo.reenter_delay_s))
}

fn anti_afk_tick(shared: &Arc<Shared>, cfg: &Config) {
    if cfg.general.anti_afk.enabled {
        let last = shared.last_macro_input_ms.load(Ordering::Relaxed);
        let since = crate::util::unix_now_ms().saturating_sub(last) / 1000;
        if last == 0 || since >= cfg.general.anti_afk.interval_s.max(30) as u64 {
            // Count from now even if the press fails, so we do not spin.
            shared.last_macro_input_ms.store(crate::util::unix_now_ms(), Ordering::Relaxed);
            shared.queue_task(TaskKind::AntiAfk, false);
            return;
        }
    }
    shared.control.sleep(Duration::from_millis(500));
}

/// Elevated helper entry point: `--hosts apply|remove`. Returns the process exit code.
pub fn run_hosts_helper(action: &str) -> i32 {
    let enable = match action {
        "apply" => true,
        "remove" => false,
        _ => return 2,
    };
    match hosts::set_block(enable) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_biome_from_before_start_is_handled_once() {
        let at = Utc::now();
        let biome = |name: &str, at| Some((name.to_string(), at));
        let mut st = SharedState {
            session: SessionState::InGame,
            biome: biome("Glitched", at),
            handled_biome: biome("Normal", at - chrono::Duration::minutes(20)),
            ..Default::default()
        };
        assert_eq!(missed_biome(&st), biome("Glitched", at));
        st.handled_biome = st.biome.clone();
        // Stop and Start during the same biome.
        assert_eq!(missed_biome(&st), None);
        // The same biome came again.
        st.biome = biome("Glitched", at + chrono::Duration::minutes(40));
        assert_eq!(missed_biome(&st), st.biome);
        // Its event comes when the server is joined.
        st.session = SessionState::Joining;
        assert_eq!(missed_biome(&st), None);
    }

    #[test]
    fn tasks_wait_until_the_game_is_back() {
        let task = |kind, manual, seq| QueuedTask { kind, manual, seq, reply: None, paused_in: None };
        let mut queue = vec![
            task(TaskKind::FishingShop, false, 1),
            task(TaskKind::UnequipAura, false, 2),
            task(TaskKind::PressStart, false, 3),
            task(TaskKind::QuestBoard, true, 4),
        ];
        let mut next = |playing| pop_task(&mut queue, |t| t.can_run(playing)).map(|t| t.kind);
        assert_eq!(next(false), Some(TaskKind::PressStart));
        // Run by hand: it has to say why it doesn't work.
        assert_eq!(next(false), Some(TaskKind::QuestBoard));
        assert_eq!(next(false), None);
        assert_eq!(next(true), Some(TaskKind::UnequipAura));
        assert_eq!(next(true), Some(TaskKind::FishingShop));
        assert_eq!(next(true), None);
    }

    #[test]
    fn a_new_server_has_no_windows_open() {
        let mut st = SharedState {
            session: SessionState::InGame,
            in_limbo: true,
            quest_board_open: true,
            merchant_window_open: true,
            fishing_shop_open: true,
            roulette_open: true,
            fischl_shop_open: true,
            fishing_shop_stuck: true,
            storage_upgrade_stuck: true,
            ..Default::default()
        };
        st.left_server();
        assert!(!st.in_limbo && !st.quest_board_open && !st.merchant_window_open && !st.fishing_shop_open);
        assert!(!st.roulette_open && !st.fischl_shop_open);
        assert!(!st.fishing_shop_stuck && !st.storage_upgrade_stuck);
        let mut fishing = FishingState::default();
        (fishing.casts_since_sell, fishing.ready) = (7, true);
        fishing.moved_away();
        assert_eq!((fishing.casts_since_sell, fishing.ready), (7, false));
    }

    #[test]
    fn a_stop_ends_a_task_that_waits_to_go_on() {
        let (tx, rx) = unbounded();
        let mut task = QueuedTask { kind: TaskKind::Crafting, manual: true, seq: 0, reply: Some(tx), paused_in: None };
        // Queued by hand while the macro was stopped.
        assert!(stays_after_stop(&task, 7));
        task.paused_in = Some(7);
        assert!(stays_after_stop(&task, 7));
        assert!(rx.try_recv().is_err());
        assert!(!stays_after_stop(&task, 8));
        assert_eq!(rx.try_recv(), Ok(TaskUpdate::Finished(Err(Abort::Stopped))));
        (task.manual, task.paused_in) = (false, None);
        assert!(!stays_after_stop(&task, 7));
    }

    #[test]
    fn when_tasks_can_be_done() {
        let lost = |strength| Some(Lost { at: Utc::now(), strength, line: String::new() });
        let mut st = SharedState { session: SessionState::InGame, ..Default::default() };
        assert!(st.playing());
        // Often nothing: the game goes on.
        st.lost = lost(DisconnectStrength::Suspicion);
        assert!(st.playing());
        st.lost = lost(DisconnectStrength::Strong);
        assert!(!st.playing());
        st.lost = None;
        st.relaunching = true;
        assert!(!st.playing());
        for session in [SessionState::Unknown, SessionState::Joining, SessionState::Menu] {
            assert!(!SharedState { session, ..Default::default() }.playing());
        }
    }

    #[test]
    fn a_rejoin_brings_a_task_back_once() {
        // The interval brings these back, so they mustn't be queued on top of that.
        for kind in [
            TaskKind::Dailies,
            TaskKind::QuestBoard,
            TaskKind::FishingShop,
            TaskKind::Fischl,
            TaskKind::MemoryMatch,
            TaskKind::Roulette,
            TaskKind::CraftDue { jobs: vec![("Rage Potion".into(), 0)] },
            TaskKind::IntervalItem { item: "Lucky Potion".into(), nth: 0 },
        ] {
            let mut sched = Scheduler::new();
            sched.retry_soon(&kind);
            assert!(!sched.due.is_empty() && !kind.again_when_cut_off(), "{kind:?}");
        }
        assert!(TaskKind::MerchantVisit { merchant: "Mari".into(), arrived_at: 0 }.again_when_cut_off());
        // It may have been used.
        assert!(!TaskKind::UseItem { item: "Heavenly Potion".into(), amount: 1 }.again_when_cut_off());
    }

    #[test]
    fn interrupted_crafting_is_due_again_right_away() {
        let mut cfg = Config::default();
        cfg.crafting.enabled = true;
        cfg.crafting.jobs =
            vec![crate::config::CraftJob { enabled: true, potion: "Rage Potion".into(), ..Default::default() }];
        let crafting = TaskKind::CraftDue { jobs: vec![("Rage Potion".into(), 0)] };
        let mut sched = Scheduler::new();
        assert!(!sched.due_tasks(&cfg, false).contains(&crafting));
        sched.retry_soon(&crafting);
        assert!(sched.due_tasks(&cfg, false).contains(&crafting));
        // Once, then it's back on its interval.
        assert!(!sched.due_tasks(&cfg, false).contains(&crafting));
    }
}
