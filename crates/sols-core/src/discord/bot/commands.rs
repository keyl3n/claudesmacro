//! Slash command definitions, the permission check, and the handlers.
//!
//! Each interaction runs on its own thread. Replies go out within Discord's 3 second limit: either
//! straight away, or deferred ("thinking...") and edited once a screenshot is ready. `/run`,
//! `/use-item`, `/aura-storage` and `/inventory` reply "Queued" and then edit that reply as the task
//! starts and ends.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use serde_json::{Value, json};

use super::{BotCtx, embeds, rest};
use crate::automation::{RunState, TaskKind, TaskUpdate};
use crate::config::{BotConfig, Config, settings};
use crate::data::{auras, items};
use crate::discord::messages::{STATUS_GREEN, STATUS_RED, STATUS_YELLOW};
use crate::engine::Engine;

const COMMAND: u64 = 2;
const AUTOCOMPLETE: u64 = 4;
const EPHEMERAL: u64 = 64;

/// `/run` choices: the Run now actions (Status, Auras, Quests, Crafting, Merchants, Fishing, Limbo and
/// Relaunch pages).
const RUN_ACTIONS: &[(&str, &str)] = &[
    ("dailies", "Claim daily quests"),
    ("season_pass", "Claim season pass"),
    ("daily_reward", "Claim daily login reward"),
    ("quest_board", "Quest board"),
    ("close_quest_board", "Close quest board"),
    ("crafting", "Craft at Stella"),
    ("unequip_aura", "Unequip aura"),
    ("auto_roll", "Auto Roll check"),
    ("merchant", "Visit merchant"),
    ("fishing_shop", "Buy from Captain Flarg"),
    ("storage_upgrade", "Buy storage upgrades"),
    ("reset_character", "Reset character"),
    ("enter_limbo", "Enter Limbo"),
    ("relaunch", "Relaunch Roblox"),
];

fn run_action(id: &str) -> Option<TaskKind> {
    Some(match id {
        "dailies" => TaskKind::Dailies,
        "season_pass" => TaskKind::SeasonPass,
        "daily_reward" => TaskKind::DailyReward,
        "quest_board" => TaskKind::QuestBoard,
        "close_quest_board" => TaskKind::CloseQuestBoard,
        "crafting" => TaskKind::Crafting,
        "unequip_aura" => TaskKind::UnequipAura,
        "auto_roll" => TaskKind::AutoRollCheck,
        "merchant" => TaskKind::MerchantVisit { merchant: String::new(), arrived_at: 0 },
        "fishing_shop" => TaskKind::FishingShop,
        "storage_upgrade" => TaskKind::StorageUpgrade,
        "reset_character" => TaskKind::ResetCharacter,
        "enter_limbo" => TaskKind::LimboEnter,
        "relaunch" => TaskKind::Relaunch { reason: "requested from Discord".into() },
        _ => return None,
    })
}

/// The slash commands, as registered with Discord.
pub(super) fn definitions() -> Value {
    let choices = |list: &[(&str, &str)]| -> Vec<Value> {
        list.iter().map(|(value, name)| json!({ "name": name, "value": value })).collect()
    };
    let pages: Vec<Value> = settings::sections().map(|(k, title)| json!({ "name": title, "value": k })).collect();
    let screenshot = |desc: &str| json!({ "type": 5, "name": "screenshot", "description": desc });
    let search = |what: &str| {
        json!({
            "type": 3, "name": "search", "description": format!("Type this in the search box first ({what})"),
            "max_length": 100, "autocomplete": true,
        })
    };
    let exact = json!({
        "type": 5, "name": "exact",
        "description": "Only that exact name: 'lucky potion' finds Lucky Potion but not Lucky Potion XL",
    });
    json!([
        {
            "name": "status",
            "description": "Show what the macro is doing",
            "options": [screenshot("Attach a screenshot of Roblox")],
        },
        { "name": "start", "description": "Start the macro, or resume it when paused" },
        { "name": "pause", "description": "Pause the macro (/start resumes it)" },
        { "name": "stop", "description": "Stop the macro (also cancels a running action)" },
        {
            "name": "run",
            "description": "Run an action now, like the Run now buttons",
            "options": [
                { "type": 3, "name": "action", "description": "What to run", "required": true, "choices": choices(RUN_ACTIONS) },
                screenshot("Attach a screenshot of Roblox when it finishes"),
            ],
        },
        {
            "name": "use-item",
            "description": "Use an item from the inventory",
            "options": [
                { "type": 3, "name": "item", "description": "Item name", "required": true, "autocomplete": true },
                { "type": 4, "name": "amount", "description": "How many (default 1)", "min_value": 1, "max_value": 1000 },
                screenshot("Attach a screenshot of Roblox when it finishes"),
            ],
        },
        {
            "name": "aura-storage",
            "description": "Screenshot your Aura Storage, scrolled to the top",
            "options": [
                {
                    "type": 3, "name": "tab", "description": "Regular (default) or Special",
                    "choices": [{ "name": "Regular", "value": "regular" }, { "name": "Special", "value": "special" }],
                },
                search("an aura name or a pattern"),
                exact.clone(),
            ],
        },
        {
            "name": "inventory",
            "description": "Screenshot your item inventory (Items tab), scrolled to the top",
            "options": [search("an item name or a pattern"), exact],
        },
        {
            "name": "stats",
            "description": "Show the macro's stats",
            "options": [{
                "type": 3, "name": "scope", "description": "This session (default) or lifetime",
                "choices": [{ "name": "This session", "value": "session" }, { "name": "Lifetime", "value": "lifetime" }],
            }],
        },
        { "name": "screenshot", "description": "Take a screenshot of the Roblox window" },
        {
            "name": "logs",
            "description": "Show the latest lines of the macro's log",
            "options": [{ "type": 4, "name": "lines", "description": "How many lines (default 20)", "min_value": 1, "max_value": 50 }],
        },
        {
            "name": "settings",
            "description": "View or change the macro's settings",
            "options": [
                {
                    "type": 1, "name": "view", "description": "Show the settings of one page",
                    "options": [{ "type": 3, "name": "page", "description": "Settings page", "required": true, "choices": pages }],
                },
                {
                    "type": 1, "name": "set", "description": "Change one setting (saved right away)",
                    "options": [
                        { "type": 3, "name": "setting", "description": "Start typing to search the settings", "required": true, "autocomplete": true },
                        { "type": 3, "name": "value", "description": "The new value", "required": true, "autocomplete": true },
                    ],
                },
            ],
        },
    ])
}

/// The names of the slash commands, without the slash, in [`definitions`]' order.
pub fn command_names() -> Vec<String> {
    let defs = definitions();
    defs.as_array().into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_string)).collect()
}

struct Opt {
    name: String,
    value: Value,
    focused: bool,
}

/// The parts of an INTERACTION_CREATE payload the handlers use.
struct Interaction {
    id: String,
    token: String,
    kind: u64,
    name: String,
    /// Subcommand (`/settings view`).
    sub: Option<String>,
    options: Vec<Opt>,
    user_id: String,
    user_name: String,
    /// Role ids (only inside servers).
    roles: Vec<String>,
}

impl Interaction {
    fn parse(v: &Value) -> Option<Interaction> {
        let data = &v["data"];
        let user = if v["member"].is_object() { &v["member"]["user"] } else { &v["user"] };
        let mut opts = data["options"].as_array().cloned().unwrap_or_default();
        let mut sub = None;
        if let Some(first) = opts.first().cloned()
            && matches!(first["type"].as_u64(), Some(1 | 2))
        {
            sub = first["name"].as_str().map(str::to_string);
            opts = first["options"].as_array().cloned().unwrap_or_default();
        }
        let strings = |v: &Value| -> Vec<String> {
            v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        Some(Interaction {
            id: v["id"].as_str()?.to_string(),
            token: v["token"].as_str()?.to_string(),
            kind: v["type"].as_u64()?,
            name: data["name"].as_str().unwrap_or_default().to_string(),
            sub,
            options: opts
                .iter()
                .map(|o| Opt {
                    name: o["name"].as_str().unwrap_or_default().to_string(),
                    value: o["value"].clone(),
                    focused: o["focused"].as_bool().unwrap_or(false),
                })
                .collect(),
            user_id: user["id"].as_str().unwrap_or_default().to_string(),
            user_name: user["username"].as_str().unwrap_or("someone").to_string(),
            roles: strings(&v["member"]["roles"]),
        })
    }

    fn opt(&self, name: &str) -> Option<&Value> {
        self.options.iter().find(|o| o.name == name).map(|o| &o.value)
    }

    fn str(&self, name: &str) -> Option<&str> {
        self.opt(name).and_then(Value::as_str)
    }

    fn int(&self, name: &str) -> Option<i64> {
        self.opt(name).and_then(Value::as_i64)
    }

    fn flag(&self, name: &str) -> bool {
        self.opt(name).and_then(Value::as_bool).unwrap_or(false)
    }

    fn focused(&self) -> Option<&Opt> {
        self.options.iter().find(|o| o.focused)
    }

    /// "/settings set setting:general.vip value:off" for the log.
    fn describe(&self) -> String {
        let mut s = format!("/{}", self.name);
        if let Some(sub) = &self.sub {
            s.push(' ');
            s.push_str(sub);
        }
        for o in &self.options {
            let v = match &o.value {
                Value::String(t) => t.clone(),
                v => v.to_string(),
            };
            s.push_str(&format!(" {}:{}", o.name, embeds::clip(&v, 60)));
        }
        s
    }
}

/// The bot's owner, listed users and members of listed roles may use the commands.
fn allowed(cfg: &BotConfig, owners: &[String], user_id: &str, roles: &[String]) -> bool {
    if user_id.is_empty() {
        return false;
    }
    let listed = |list: &[String], id: &str| list.iter().any(|x| x.trim() == id);
    owners.iter().any(|o| o == user_id)
        || listed(&cfg.allowed_users, user_id)
        || roles.iter().any(|r| listed(&cfg.allowed_roles, r))
}

/// Sends the replies for one interaction.
#[derive(Clone, Copy)]
struct Out<'a> {
    bot: &'a BotCtx,
    it: &'a Interaction,
    private: bool,
}

impl Out<'_> {
    fn message(&self, mut embed: Value, png: Option<&[u8]>) -> Value {
        let mut data = json!({ "allowed_mentions": { "parse": [] } });
        if png.is_some() {
            embed["image"] = json!({ "url": "attachment://screenshot.png" });
            data["attachments"] = json!([{ "id": 0, "filename": "screenshot.png" }]);
        }
        data["embeds"] = json!([embed]);
        data
    }

    fn flags(&self) -> u64 {
        if self.private { EPHEMERAL } else { 0 }
    }

    fn reply(&self, embed: Value) {
        let mut data = self.message(embed, None);
        data["flags"] = json!(self.flags());
        let body = json!({ "type": 4, "data": data });
        self.check(rest::callback(&self.bot.http, &self.it.id, &self.it.token, &body, None));
    }

    /// "Thinking..." now, the real reply later with [`Out::edit`].
    fn defer(&self) {
        let body = json!({ "type": 5, "data": { "flags": self.flags() } });
        self.check(rest::callback(&self.bot.http, &self.it.id, &self.it.token, &body, None));
    }

    fn edit(&self, embed: Value, png: Option<Vec<u8>>) {
        let body = self.message(embed, png.as_deref());
        self.check(rest::edit_original(&self.bot.http, &self.bot.app_id, &self.it.token, &body, png.as_deref()));
    }

    fn choices(&self, list: Vec<(String, String)>) {
        let choices: Vec<Value> =
            list.into_iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
        let body = json!({ "type": 8, "data": { "choices": choices } });
        // A missed suggestion list is not worth a log line.
        let _ = rest::callback(&self.bot.http, &self.it.id, &self.it.token, &body, None);
    }

    fn check(&self, r: Result<(), rest::ApiError>) {
        if let Err(e) = r {
            self.bot.engine.shared().warn(format!("Discord bot: replying to /{} failed: {e}", self.it.name));
        }
    }
}

/// Handle one INTERACTION_CREATE payload.
pub(super) fn handle(bot: &BotCtx, raw: &Value) {
    let Some(it) = Interaction::parse(raw) else { return };
    if it.kind != COMMAND && it.kind != AUTOCOMPLETE {
        return;
    }
    let cfg = bot.engine.config();
    let out = Out { bot, it: &it, private: cfg.bot.private_replies };
    if !allowed(&cfg.bot, &bot.owners, &it.user_id, &it.roles) {
        if it.kind == AUTOCOMPLETE {
            out.choices(Vec::new());
        } else {
            bot.engine
                .shared()
                .warn(format!("Discord bot: {} ({}) is not allowed to use /{}", it.user_name, it.user_id, it.name));
            Out { private: true, ..out }.reply(embeds::not_allowed());
        }
        return;
    }
    if it.kind == AUTOCOMPLETE {
        out.choices(autocomplete(&cfg, &it));
        return;
    }
    bot.engine.shared().info(format!("Discord: {} used {}", it.user_name, it.describe()));
    let engine = &bot.engine;
    match it.name.as_str() {
        "status" => {
            if it.flag("screenshot") {
                out.defer();
                let png = engine.screenshot();
                let e = embeds::status(engine);
                let e = if png.is_none() { embeds::with_note(e, "Roblox window not found: no screenshot.") } else { e };
                out.edit(e, png);
            } else {
                out.reply(embeds::status(engine));
            }
        }
        "start" => {
            let before = engine.run_state();
            engine.start_macro();
            out.reply(match before {
                RunState::Running => embeds::info("Already running", ""),
                RunState::Paused => embeds::embed("Macro resumed", "", STATUS_GREEN),
                RunState::Stopped => embeds::embed("Macro started", "", STATUS_GREEN),
            });
        }
        "pause" => out.reply(match engine.run_state() {
            RunState::Running => {
                engine.pause_macro();
                embeds::embed("Macro paused", "Use `/start` to resume.", STATUS_YELLOW)
            }
            RunState::Paused => embeds::info("Already paused", "Use `/start` to resume."),
            RunState::Stopped => embeds::info("Not running", "The macro is stopped. Use `/start` to start it."),
        }),
        "stop" => {
            let before = engine.run_state();
            let task = engine.state().current_task;
            engine.stop_macro();
            out.reply(match (before, task) {
                (RunState::Running | RunState::Paused, _) => embeds::embed("Macro stopped", "", STATUS_RED),
                (RunState::Stopped, Some(t)) => embeds::embed(&format!("Cancelled: {t}"), "", STATUS_RED),
                (RunState::Stopped, None) => embeds::info("Already stopped", ""),
            });
        }
        "run" => match it.str("action").and_then(run_action) {
            Some(kind) => run_task(out, kind, it.flag("screenshot")),
            None => out.reply(embeds::error("Unknown action", "Pick an action from the list.")),
        },
        "use-item" => {
            let item = it.str("item").unwrap_or_default().trim().to_string();
            if item.is_empty() {
                out.reply(embeds::error("No item", "Type the item's name."));
            } else {
                let amount = it.int("amount").unwrap_or(1).clamp(1, 1000) as u32;
                run_task(out, TaskKind::UseItem { item, amount }, it.flag("screenshot"));
            }
        }
        "aura-storage" => {
            let kind = TaskKind::AuraStorageShot {
                special: it.str("tab") == Some("special"),
                search: it.str("search").unwrap_or_default().trim().to_string(),
                exact: it.flag("exact"),
            };
            run_task(out, kind, true);
        }
        "inventory" => {
            let kind = TaskKind::InventoryShot {
                search: it.str("search").unwrap_or_default().trim().to_string(),
                exact: it.flag("exact"),
            };
            run_task(out, kind, true);
        }
        "stats" => out.reply(embeds::stats(&engine.stats(), it.str("scope") == Some("lifetime"))),
        "screenshot" => {
            out.defer();
            match engine.screenshot() {
                Some(png) => out.edit(embeds::screenshot(), Some(png)),
                None => out.edit(embeds::error("No screenshot", "The Roblox window was not found."), None),
            }
        }
        "logs" => {
            let n = it.int("lines").unwrap_or(20).clamp(1, 50) as usize;
            out.reply(embeds::logs(&engine.shared().log_lines(), n));
        }
        "settings" => match (it.sub.as_deref(), it.str("setting"), it.str("value")) {
            (Some("view"), ..) => out.reply(embeds::settings_page(&cfg, it.str("page").unwrap_or("general"))),
            (Some("set"), Some(setting), Some(value)) => {
                match engine.set_setting(setting, value, &format!("Discord ({})", it.user_name)) {
                    Ok(changed) => out.reply(embeds::setting_changed(&changed)),
                    Err(e) => out.reply(embeds::error("Setting not changed", &e)),
                }
            }
            _ => out.reply(embeds::error("Unknown command", "Use `/settings view` or `/settings set`.")),
        },
        _ => out.reply(embeds::error("Unknown command", "This version of the macro doesn't know that command.")),
    }
}

/// Queue a task, reply "Queued", then edit the reply as it starts and ends. The final reply shows
/// the picture the task took, if it took one; otherwise, with `screenshot`, the Roblox window.
/// A storage screenshot that comes too late for the reply goes to the webhook.
fn run_task(out: Out, kind: TaskKind, screenshot: bool) {
    let engine = &out.bot.engine;
    let label = kind.label();
    let paused = engine.run_state() == RunState::Paused;
    let busy = engine.busy_for(&kind);
    let takes_picture = matches!(kind, TaskKind::AuraStorageShot { .. } | TaskKind::InventoryShot { .. });
    let rx = engine.run_now_tracked(kind);
    out.reply(embeds::task_queued(&label, paused, busy.as_deref()));
    // A reply can be edited for 15 minutes.
    let deadline = Instant::now() + Duration::from_secs(14 * 60);
    let mut started = false;
    let mut shot = None;
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(TaskUpdate::Started) => {
                started = true;
                out.edit(embeds::task_running(&label), None);
            }
            Ok(TaskUpdate::Screenshot(png)) => shot = Some(png),
            Ok(TaskUpdate::Finished(result)) => {
                let png = shot.or_else(|| if screenshot { engine.screenshot() } else { None });
                out.edit(embeds::task_finished(&label, &result), png);
                return;
            }
            Err(RecvTimeoutError::Disconnected) => {
                if !started {
                    out.edit(embeds::task_dropped(&label), None);
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                // Not a private reply's: others may see the webhook's channel.
                let to_webhook = takes_picture && !out.private && !engine.config().webhook.urls.is_empty();
                out.edit(embeds::task_still_waiting(&label, started, to_webhook), None);
                if to_webhook {
                    post_late_picture(engine, &label, &rx, shot);
                }
                return;
            }
        }
    }
}

/// Wait for a storage screenshot that the reply can't show anymore, then post it to the webhook.
fn post_late_picture(engine: &Engine, label: &str, rx: &Receiver<TaskUpdate>, mut shot: Option<Vec<u8>>) {
    // Ends when the task is dropped, too: that closes the channel.
    while let Ok(update) = rx.recv() {
        match update {
            TaskUpdate::Started => {}
            TaskUpdate::Screenshot(png) => shot = Some(png),
            TaskUpdate::Finished(result) => {
                let (title, desc, color) = embeds::task_result(label, &result);
                engine.shared().send_status(&title, &desc, color, shot);
                return;
            }
        }
    }
}

/// Suggestions for the focused option, as (shown, value) pairs.
fn autocomplete(cfg: &Config, it: &Interaction) -> Vec<(String, String)> {
    let Some(f) = it.focused() else { return Vec::new() };
    let typed = f.value.as_str().unwrap_or_default();
    let list: Vec<(String, String)> = match (it.name.as_str(), f.name.as_str()) {
        ("use-item", "item") => {
            let names: Vec<&str> = if typed.trim().is_empty() {
                items::all().iter().map(String::as_str).take(25).collect()
            } else {
                items::suggest(typed, 25)
            };
            names.into_iter().map(|n| (n.to_string(), n.to_string())).collect()
        }
        ("inventory", "search") => {
            items::suggest(typed, 25).into_iter().map(|n| (n.to_string(), n.to_string())).collect()
        }
        ("aura-storage", "search") => {
            suggest_names(auras::db().entries().into_keys(), typed).into_iter().map(|n| (n.clone(), n)).collect()
        }
        ("settings", "setting") => {
            let all = settings::list(cfg);
            settings::search(&all, typed)
                .into_iter()
                .take(25)
                .map(|s| (format!("{} = {}", s.full_label(), s.display_value()), s.path.clone()))
                .collect()
        }
        ("settings", "value") => match it.str("setting").map(|q| settings::find(cfg, q)) {
            Some(Ok(s)) => settings::value_suggestions(&s, typed),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    list.into_iter()
        .filter(|(_, v)| !v.is_empty() && v.chars().count() <= 100)
        .map(|(n, v)| (embeds::clip(if n.trim().is_empty() { &v } else { &n }, 100), v))
        .take(25)
        .collect()
}

/// Names that start with `typed`, then names that contain it (ignoring case), at most 25.
fn suggest_names(names: impl Iterator<Item = String>, typed: &str) -> Vec<String> {
    let q = typed.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let (mut starts, mut contains) = (Vec::new(), Vec::new());
    for name in names {
        let lower = name.to_lowercase();
        if lower.starts_with(&q) {
            starts.push(name);
        } else if lower.contains(&q) {
            contains.push(name);
        }
    }
    starts.into_iter().chain(contains).take(25).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_options(opts: &[Value], at: &str) {
        assert!(opts.len() <= 25, "{at}: too many options");
        let mut optional_seen = false;
        for o in opts {
            let name = o["name"].as_str().unwrap();
            assert!(
                (1..=32).contains(&name.len())
                    && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'),
                "{at}: bad option name {name}"
            );
            let desc = o["description"].as_str().unwrap();
            assert!((1..=100).contains(&desc.chars().count()), "{at}.{name}: description length");
            let required = o["required"].as_bool().unwrap_or(false);
            assert!(!(required && optional_seen), "{at}.{name}: required after optional");
            optional_seen |= !required && o["type"].as_u64() != Some(1);
            if let Some(choices) = o["choices"].as_array() {
                assert!(choices.len() <= 25, "{at}.{name}: too many choices");
                assert!(o.get("autocomplete").is_none(), "{at}.{name}: choices + autocomplete");
                for c in choices {
                    assert!((1..=100).contains(&c["name"].as_str().unwrap().chars().count()));
                    assert!(c["value"].as_str().unwrap().len() <= 100);
                }
            }
            if let Some(sub) = o["options"].as_array() {
                check_options(sub, &format!("{at}.{name}"));
            }
        }
    }

    #[test]
    fn definitions_follow_discord_limits() {
        let defs = definitions();
        let cmds = defs.as_array().unwrap();
        assert!(cmds.len() <= 100);
        let names: Vec<&str> = cmds.iter().map(|c| c["name"].as_str().unwrap()).collect();
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
        check_options(cmds, "commands");
        // Settings pages list every editable section but not the bot's own.
        let settings = cmds.iter().find(|c| c["name"] == "settings").unwrap();
        let pages = &settings["options"][0]["options"][0]["choices"];
        assert!(pages.as_array().unwrap().iter().any(|c| c["value"] == "fishing"));
        assert!(!pages.as_array().unwrap().iter().any(|c| c["value"] == "bot"));
    }

    #[test]
    fn every_run_action_maps_to_a_task() {
        for (id, _) in RUN_ACTIONS {
            assert!(run_action(id).is_some(), "{id}");
        }
    }

    #[test]
    fn parse_guild_command_with_subcommand() {
        let raw = json!({
            "id": "1", "token": "tok", "type": 2,
            "member": { "user": { "id": "42", "username": "kel" }, "roles": ["7"] },
            "data": { "name": "settings", "options": [{ "type": 1, "name": "set", "options": [
                { "type": 3, "name": "setting", "value": "general.vip" },
                { "type": 3, "name": "value", "value": "off", "focused": true },
            ]}]},
        });
        let it = Interaction::parse(&raw).unwrap();
        assert_eq!(it.sub.as_deref(), Some("set"));
        assert_eq!(it.str("setting"), Some("general.vip"));
        assert_eq!(it.focused().unwrap().name, "value");
        assert_eq!(it.user_id, "42");
        assert_eq!(it.roles, vec!["7"]);
        assert_eq!(it.describe(), "/settings set setting:general.vip value:off");

        let dm = json!({ "id": "1", "token": "t", "type": 2, "user": { "id": "9", "username": "x" },
                         "data": { "name": "stats" } });
        let it = Interaction::parse(&dm).unwrap();
        assert_eq!(it.user_id, "9");
        assert!(it.roles.is_empty());
    }

    #[test]
    fn permissions() {
        let owners = vec!["1".to_string()];
        let mut cfg = BotConfig::default();
        assert!(allowed(&cfg, &owners, "1", &[]));
        assert!(!allowed(&cfg, &owners, "2", &[]));
        cfg.allowed_users = vec![" 2 ".into()];
        cfg.allowed_roles = vec!["50".into()];
        assert!(allowed(&cfg, &owners, "2", &[]));
        assert!(allowed(&cfg, &owners, "3", &["50".into()]));
        assert!(!allowed(&cfg, &owners, "3", &["51".into()]));
        assert!(!allowed(&cfg, &owners, "", &["50".into()]));
    }

    #[test]
    fn setting_suggestions_fit_discord() {
        let cfg = Config::first_run();
        let it = Interaction::parse(&json!({
            "id": "1", "token": "t", "type": 4, "user": { "id": "1" },
            "data": { "name": "settings", "options": [{ "type": 1, "name": "set", "options": [
                { "type": 3, "name": "setting", "value": "", "focused": true },
            ]}]},
        }))
        .unwrap();
        let list = autocomplete(&cfg, &it);
        assert_eq!(list.len(), 25);
        assert!(list.iter().all(|(n, v)| n.chars().count() <= 100 && v.len() <= 100));
    }
}
