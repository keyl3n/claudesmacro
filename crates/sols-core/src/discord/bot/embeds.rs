//! Reply embeds, styled like the webhook messages: same footer and colors, `**Label:** value`
//! lines and Discord timestamps.

use std::collections::BTreeMap;

use chrono::Utc;
use serde_json::{Value, json};

use crate::automation::{Abort, RunState};
use crate::config::{Config, IdleActivity, labels, settings};
use crate::data::{auras, biomes};
use crate::discord::messages::{STATUS_GREEN, STATUS_GREY, STATUS_RED, STATUS_YELLOW, footer};
use crate::engine::{Engine, LogLevel, LogLine, SettingChanged};
use crate::tracking::stats::Stats;
use crate::util::{fmt_duration, group_thousands};

/// Discord allows 4096 characters in a description and 1024 in a field.
const DESC_MAX: usize = 4000;
const FIELD_MAX: usize = 1000;

/// At most `max` characters, ending in "…" when cut.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn embed(title: &str, desc: &str, color: u32) -> Value {
    let mut e = json!({
        "title": clip(title, 250),
        "color": color,
        "footer": footer(),
        "timestamp": Utc::now().to_rfc3339(),
    });
    if !desc.is_empty() {
        e["description"] = json!(clip(desc, DESC_MAX));
    }
    e
}

pub fn info(title: &str, desc: &str) -> Value {
    embed(title, desc, STATUS_GREY)
}

pub fn error(title: &str, desc: &str) -> Value {
    embed(title, desc, STATUS_RED)
}

fn add_field(e: &mut Value, name: &str, value: &str, inline: bool) {
    if value.is_empty() {
        return;
    }
    let field = json!({ "name": clip(name, 250), "value": clip(value, FIELD_MAX), "inline": inline });
    match e["fields"].as_array_mut() {
        Some(fields) => fields.push(field),
        None => e["fields"] = json!([field]),
    }
}

/// Add an italic line under the description.
pub fn with_note(mut e: Value, note: &str) -> Value {
    let desc = e["description"].as_str().unwrap_or_default().to_string();
    let joined = if desc.is_empty() { format!("*{note}*") } else { format!("{desc}\n*{note}*") };
    e["description"] = json!(clip(&joined, DESC_MAX));
    e
}

/// Put `text` under the description as it is.
pub fn with_text(mut e: Value, text: &str) -> Value {
    let desc = e["description"].as_str().unwrap_or_default();
    let joined = if desc.is_empty() { text.to_string() } else { format!("{desc}\n{text}") };
    e["description"] = json!(clip(&joined, DESC_MAX));
    e
}

fn rel(unix: i64) -> String {
    format!("<t:{unix}:R>")
}

fn idle_label(a: IdleActivity) -> &'static str {
    match a {
        IdleActivity::None => "stay put (anti-AFK)",
        IdleActivity::Fishing => "fishing",
        IdleActivity::Limbo => "Limbo",
    }
}

pub fn status(engine: &Engine) -> Value {
    let st = engine.state();
    let cfg = engine.config();
    let (title, color) = match engine.run_state() {
        RunState::Running => ("Macro running", STATUS_GREEN),
        RunState::Paused => ("Macro paused", STATUS_YELLOW),
        RunState::Stopped => ("Macro stopped", STATUS_RED),
    };
    let mut d: Vec<String> = Vec::new();
    if let Some(t) = st.started_at {
        d.push(format!("**Running for:** {}", fmt_duration(t.elapsed().as_secs())));
    }
    let roblox = if st.relaunching {
        "relaunching"
    } else {
        match st.roblox_pid {
            Some(_) => st.session.label(),
            None => "not running",
        }
    };
    d.push(format!("**Roblox:** {roblox}"));
    match &st.biome {
        Some((b, since)) => {
            d.push(format!("**Biome:** {} (since {})", biomes::canonical_name(b), rel(since.timestamp())))
        }
        None => d.push("**Biome:** -".into()),
    }
    let aura = match (&st.aura, st.aura_known) {
        (_, false) => "unknown".to_string(),
        (None, true) => "none".to_string(),
        (Some(id), true) => auras::db().lookup(id).map(|i| i.name.clone()).unwrap_or_else(|| auras::pretty_id(id)),
    };
    d.push(format!("**Equipped aura:** {aura}"));
    let task = match &st.current_task {
        Some(t) if st.detail.is_empty() => t.clone(),
        Some(t) => format!("{t} ({})", st.detail),
        None => "idle".into(),
    };
    d.push(format!("**Task:** {task}"));
    d.push(format!("**Idle activity:** {}", idle_label(cfg.general.idle_activity)));
    if st.in_limbo {
        d.push("**Limbo:** in Limbo".into());
    }
    if let Some((m, at)) = &st.last_merchant {
        d.push(format!("**Last merchant:** {m} {}", rel(at.timestamp())));
    }
    if let Some(r) = &st.recording {
        d.push(format!("**Recording path:** {r}"));
    }
    let mut e = embed(title, &d.join("\n"), color);
    if let Some((b, _)) = &st.biome {
        e["thumbnail"] = json!({ "url": biomes::icon_url(&biomes::canonical_name(b)) });
    }

    let quests: Vec<String> = st
        .active_quests
        .iter()
        .map(|q| {
            let expires = q.accepted_at + crate::automation::quest_board::QUEST_EXPIRE_S;
            let biome = q.biome.as_ref().map(|b| format!(", {b}")).unwrap_or_default();
            format!("{} ({}{biome}), dismissed {} if not done", q.name, q.type_id, rel(expires))
        })
        .collect();
    let max = crate::automation::quest_board::MAX_ACTIVE;
    add_field(&mut e, &format!("Accepted quests ({}/{max})", quests.len()), &quests.join("\n"), false);

    let history: Vec<String> =
        engine.stats().history.iter().take(5).map(|h| format!("{} {}", h.text, rel(h.at))).collect();
    add_field(&mut e, "Recent events", &history.join("\n"), false);

    let setup = engine.setup_steps().into_iter().map(|s| s.text);
    let warnings: Vec<String> = setup.chain(engine.hotkey_errors()).chain(st.fflag_warnings.iter().cloned()).collect();
    add_field(&mut e, "Warnings", &warnings.join("\n"), false);
    e
}

fn top(map: &BTreeMap<String, u64>, n: usize) -> String {
    let mut v: Vec<_> = map.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut lines: Vec<String> = v.iter().take(n).map(|(k, c)| format!("{k}: {}", group_thousands(**c))).collect();
    if v.len() > n {
        lines.push(format!("+{} more", v.len() - n));
    }
    lines.join("\n")
}

pub fn stats(stats: &Stats, lifetime: bool) -> Value {
    let c = if lifetime { &stats.lifetime } else { &stats.session };
    let mut d: Vec<String> = c.totals().iter().map(|(k, v)| format!("**{k}:** {}", group_thousands(*v))).collect();
    d.push(format!("**Uptime:** {}", fmt_duration(c.uptime_s)));
    let mut e = embed(if lifetime { "Lifetime stats" } else { "Session stats" }, &d.join("\n"), STATUS_GREY);
    for (name, map) in
        [("Biomes", &c.biomes), ("Merchants", &c.merchants), ("Auras", &c.auras_by_name), ("Items used", &c.items_used)]
    {
        add_field(&mut e, name, &top(map, 10), true);
    }
    e
}

/// `busy`: the running task it has to wait for.
pub fn task_queued(label: &str, paused: bool, busy: Option<&str>) -> Value {
    let desc = match busy {
        _ if paused => "The macro is paused: this runs after `/start`.".to_string(),
        Some(task) => format!("Waiting for this to finish: {task}"),
        None => "Waiting for its turn.".to_string(),
    };
    embed(&format!("Queued: {label}"), &desc, STATUS_YELLOW)
}

pub fn task_running(label: &str) -> Value {
    embed(&format!("Running: {label}"), "", STATUS_YELLOW)
}

pub fn task_paused(label: &str) -> Value {
    embed(&format!("Paused: {label}"), "A more urgent task cut in. This one goes on after it.", STATUS_YELLOW)
}

pub fn task_finished(label: &str, result: &Result<(), Abort>) -> Value {
    let (title, desc, color) = task_result(label, result);
    embed(&title, &desc, color)
}

/// How a task ended, as (title, description, color).
pub fn task_result(label: &str, result: &Result<(), Abort>) -> (String, String, u32) {
    let (end, desc, color) = match result {
        Ok(()) => ("done", "", STATUS_GREEN),
        Err(Abort::Stopped) => {
            ("stopped", "Stopped before it finished (Stop was pressed, or Roblox had to be relaunched).", STATUS_RED)
        }
        Err(Abort::Preempted) => {
            ("interrupted", "A higher-priority task needed the game. Run it again later.", STATUS_YELLOW)
        }
        Err(Abort::Rejoined) => {
            ("interrupted", "The game joined a server again in the middle of it. Run it again.", STATUS_YELLOW)
        }
        Err(Abort::Failed(m)) => ("failed", m.as_str(), STATUS_RED),
    };
    (format!("{label}: {end}"), desc.to_string(), color)
}

pub fn task_dropped(label: &str) -> Value {
    info(&format!("{label}: not queued"), "The same action is already waiting to run.")
}

/// `to_webhook`: its picture is posted to the webhook later.
pub fn task_still_waiting(label: &str, started: bool, to_webhook: bool) -> Value {
    let what = if started { "still running" } else { "still waiting" };
    let then = if to_webhook {
        "The screenshot goes to your webhook once it's taken."
    } else {
        "Check `/status` or `/logs` for the result."
    };
    info(&format!("{label}: {what}"), &format!("Discord only lets a reply be updated for 15 minutes. {then}"))
}

pub fn settings_page(cfg: &Config, key: &str) -> Value {
    let title = labels::section_title(key).unwrap_or(key);
    let list = settings::list_section(cfg, key);
    if list.is_empty() {
        return info(&format!("Settings: {title}"), "Nothing on this page can be changed from Discord.");
    }
    let mut d = String::new();
    let mut shown = 0;
    for s in &list {
        let line = format!("**{}:** {}\n", s.label, s.display_value());
        if d.chars().count() + line.chars().count() > DESC_MAX - 150 {
            break;
        }
        d.push_str(&line);
        shown += 1;
    }
    if shown < list.len() {
        d.push_str(&format!("...and {} more (search them in `/settings set`)\n", list.len() - shown));
    }
    d.push_str("\nChange one with `/settings set`.");
    info(&format!("Settings: {title}"), &d)
}

pub fn setting_changed(c: &SettingChanged) -> Value {
    let mut d = format!("**{}**\n{} → {}", c.label, c.old, c.new);
    for w in &c.warnings {
        d.push_str(&format!("\n**Warning:** {w}"));
    }
    embed("Setting changed", &d, STATUS_GREEN)
}

pub fn screenshot() -> Value {
    info("Roblox screenshot", "")
}

pub fn logs(lines: &[LogLine], n: usize) -> Value {
    let mut out: Vec<String> = Vec::new();
    let mut len = 0;
    for l in lines.iter().rev().take(n) {
        let prefix = match l.level {
            LogLevel::Info => "",
            LogLevel::Warn => "WARN ",
            LogLevel::Error => "ERROR ",
        };
        // A backtick run would end the code block early.
        let line = clip(&format!("{} {prefix}{}", l.at.format("%H:%M:%S"), l.text.replace('`', "'")), 300);
        if len + line.chars().count() + 1 > DESC_MAX - 20 {
            break;
        }
        len += line.chars().count() + 1;
        out.push(line);
    }
    out.reverse();
    let desc = if out.is_empty() { "The log is empty.".to_string() } else { format!("```\n{}\n```", out.join("\n")) };
    info("Macro log", &desc)
}

pub fn not_allowed() -> Value {
    error(
        "Not allowed",
        "You can't control this macro. The bot's owner can add your Discord user ID (or one of your roles) on the \
         macro's Discord bot page.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::stats::Stat;

    #[test]
    fn clipping() {
        assert_eq!(clip("abc", 3), "abc");
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("ééééé", 3).chars().count(), 3);
    }

    #[test]
    fn stats_embed() {
        let mut s = Stats::default();
        s.record(Stat::Biome("Windy"));
        s.record(Stat::Biome("Windy"));
        s.record(Stat::Biome("Rainy"));
        let e = stats(&s, false);
        assert_eq!(e["title"], "Session stats");
        assert!(e["description"].as_str().unwrap().contains("**Biomes seen:** 3"));
        assert_eq!(e["fields"][0]["value"], "Windy: 2\nRainy: 1");
        assert_eq!(e["footer"]["text"], format!("{} {}", crate::APP_NAME, crate::APP_VERSION));
    }

    #[test]
    fn a_queued_task_says_what_it_waits_for() {
        let desc = |paused, busy| task_queued("Inventory screenshot (Items)", paused, busy)["description"].clone();
        assert_eq!(desc(false, None), "Waiting for its turn.");
        let crafting = Some("Stella crafting (Rage Potion)");
        assert_eq!(desc(false, crafting), "Waiting for this to finish: Stella crafting (Rage Potion)");
        assert_eq!(desc(true, crafting), "The macro is paused: this runs after `/start`.");
    }

    #[test]
    fn task_results() {
        assert_eq!(task_finished("Claim daily quests", &Ok(()))["color"], STATUS_GREEN);
        let e = task_finished("Quest board", &Err(Abort::Failed("Quest Board path missing".into())));
        assert_eq!(e["title"], "Quest board: failed");
        assert_eq!(e["description"], "Quest Board path missing");
    }

    #[test]
    fn settings_embed_fits() {
        let cfg = Config::first_run();
        for (key, _) in settings::sections() {
            let e = settings_page(&cfg, key);
            assert!(e["description"].as_str().unwrap().chars().count() <= 4096, "{key}");
        }
        let e = settings_page(&cfg, "general");
        assert!(e["description"].as_str().unwrap().contains("**Idle activity:** None"));
        assert!(settings_page(&cfg, "bot")["description"].as_str().unwrap().starts_with("Nothing on this page"));
    }

    #[test]
    fn logs_embed_is_a_code_block() {
        let line = |t: &str| LogLine { at: chrono::Local::now(), level: LogLevel::Warn, text: t.into() };
        let e = logs(&[line("a ```x```"), line("b")], 20);
        let d = e["description"].as_str().unwrap();
        assert!(d.starts_with("```\n") && d.ends_with("\n```"));
        assert_eq!(d.matches("```").count(), 2);
        assert!(d.contains("WARN b"));
    }
}
