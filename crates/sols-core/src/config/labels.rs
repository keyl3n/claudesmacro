//! Human-readable names for config JSON keys and values, worded like the settings pages. Shared by
//! the GUI's "Show changes" window and the Discord bot's `/settings` command.

use serde_json::Value;

/// Config sections (top-level JSON keys) in page order, with their headings. Calibration is saved
/// live by the engine, so it is not a section here.
pub const SECTIONS: &[(&str, &str)] = &[
    ("general", "General"),
    ("hotkeys", "General: Hotkeys"),
    ("webhook", "Webhook"),
    ("bot", "Discord bot"),
    ("biomes", "Biome notifications"),
    ("merchants", "Merchants"),
    ("fischl", "Merchants: Fischl"),
    ("auras", "Aura notifications"),
    ("storage_upgrade", "Auras: Storage upgrades"),
    ("items", "Items"),
    ("grail", "Items: Grail offerings"),
    ("limbo", "Limbo"),
    ("fishing", "Fishing"),
    ("dailies", "Quests: Daily quests"),
    ("season_pass", "Quests: Season pass"),
    ("daily_reward", "Quests: Daily login reward"),
    ("quest_board", "Quests: Quest board"),
    ("auto_roll", "Quests: Auto Roll guard"),
    ("memory_match", "Memory Match"),
    ("roulette", "Christmas: Roulette"),
    ("crafting", "Crafting"),
    ("workshop", "Crafting: Jake's Workshop"),
    ("schedule", "Schedule"),
    ("relaunch", "Relaunch"),
    ("paths", "Paths"),
];

/// Heading of a config section, e.g. `quest_board` -> "Quests: Quest board".
pub fn section_title(key: &str) -> Option<&'static str> {
    SECTIONS.iter().find(|(k, _)| *k == key).map(|(_, title)| *title)
}

/// Field names whose generated label would read badly; worded like the settings pages.
const LABELS: &[(&str, &str)] = &[
    ("vip", "I own VIP"),
    ("verify_with_ocr", "Check the first slot with OCR"),
    ("anti_afk", "Anti-AFK"),
    ("check_updates", "Check for updates on startup"),
    ("keep_screenshots", "Screenshots of problems to keep"),
    ("keep_reels", "Recordings of lost fish to keep"),
    ("biome_items", "Biome items"),
    ("interval_rules", "Interval rule"),
    ("jobs", "Craft"),
    ("pick", "Calibration pick"),
    ("record_stop", "Stop path recording"),
    ("reel_click_gap_ms", "Time between reel clicks (ms)"),
    ("reel_max_s", "Stop reeling after (s)"),
    ("sell_all_rounds", "Times to click Sell All per visit"),
    ("auto_buy", "Automatic purchasing"),
    ("order", "Buying order"),
    ("jester_exchange", "Jester's Item Exchanger"),
    ("repeat_after_s", "Ignore repeats of the same merchant for (s)"),
    ("webhook_summary", "Post what was bought to the webhook"),
    ("cooldown_s", "Wait before trying a failed relaunch again (s)"),
    ("rejoin_when_stuck", "Rejoin when his buy button stops working"),
    ("min_coins", "Only with at least this many Coins"),
    ("keep_coins", "Always keep this many Coins"),
    ("spend_kept_when_full", "Use the Coins to keep when the storage is full"),
    ("max_price", "Most Coins for one upgrade (0 = any price)"),
    ("max_per_visit", "Most upgrades at a time"),
    ("daily_summary_time", "Daily summary at"),
    ("delay_s", "Wait after the roll (s)"),
    ("webhook_result", "Post the result to the webhook"),
    ("skip", "Skipped rewards"),
    ("max_spins", "Most spins per visit (0 = no limit)"),
    ("sign_contract", "Walk to Eden and pick the contract"),
    ("craft", "Press Craft"),
    ("late_min", "Still run up to this late (min)"),
    ("utc", "In UTC"),
];

/// `every_min` -> "Every (min)", `unequip_before_paths` -> "Unequip before paths". Keys that are
/// data rather than field names (biome / merchant names) are kept as they are.
pub fn human(key: &str) -> String {
    if let Some((_, label)) = LABELS.iter().find(|(k, _)| *k == key) {
        return label.to_string();
    }
    if !key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return key.to_string();
    }
    let (stem, unit) = [("_ms", " (ms)"), ("_min", " (min)"), ("_secs", " (s)"), ("_s", " (s)")]
        .iter()
        .find_map(|(suffix, unit)| key.strip_suffix(suffix).map(|s| (s, *unit)))
        .unwrap_or((key, ""));
    let words: Vec<&str> = stem
        .split('_')
        .map(|w| match w {
            "ocr" => "OCR",
            "afk" => "AFK",
            "vip" => "VIP",
            "url" => "URL",
            "urls" => "URLs",
            "id" => "ID",
            "ids" => "IDs",
            _ => w,
        })
        .collect();
    let mut out = words.join(" ");
    if let Some(first) = out.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    out + unit
}

/// "Items" > "Biome rule" > "#1" > "Item" reads "Biome rule #1 > Item".
pub fn join_labels(labels: &[String]) -> String {
    let mut out = String::new();
    for l in labels {
        if !out.is_empty() {
            out.push_str(if l.starts_with('#') { " " } else { " > " });
        }
        out.push_str(l);
    }
    out
}

pub fn is_scalar_list(v: &[Value]) -> bool {
    v.iter().all(|x| !x.is_object() && !x.is_array())
}

pub fn fmt_value(v: &Value) -> String {
    match v {
        Value::Null => "(none)".into(),
        Value::Bool(true) => "On".into(),
        Value::Bool(false) => "Off".into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) if s.is_empty() => "(empty)".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.is_empty() => "(empty list)".into(),
        Value::Array(a) if is_scalar_list(a) => a.iter().map(fmt_value).collect::<Vec<_>>().join(", "),
        Value::Array(a) => format!("{} entries", a.len()),
        Value::Object(o) => {
            o.iter().map(|(k, v)| format!("{}: {}", human(k), fmt_value(v))).collect::<Vec<_>>().join(", ")
        }
    }
}

/// Settings that are never shown in full (dot-separated JSON path): anyone who has them can post
/// as the webhook / log in as the bot.
pub fn is_secret(path: &str) -> bool {
    matches!(path, "bot.token" | "webhook.urls")
}

/// A copy of the config with the secrets masked, for showing it on screen.
pub fn masked(cfg: &crate::config::Config) -> crate::config::Config {
    let mut c = cfg.clone();
    c.bot.token = mask_secret(&c.bot.token);
    c.webhook.urls = c.webhook.urls.iter().map(|u| mask_secret(u)).collect();
    c
}

/// "••••••••wxyz": enough to tell two tokens apart without showing them.
pub fn mask_secret(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let tail: String = s.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(human("every_min"), "Every (min)");
        assert_eq!(human("unequip_before_paths"), "Unequip before paths");
        assert_eq!(human("reenter_delay_s"), "Reenter delay (s)");
        assert_eq!(human("Glitched"), "Glitched");
        assert_eq!(human("asset_ids"), "Asset IDs");
        assert_eq!(human("urls"), "URLs");
        assert_eq!(human("ignore_after_user_input_s"), "Ignore after user input (s)");
        assert_eq!(section_title("quest_board"), Some("Quests: Quest board"));
    }

    #[test]
    fn masking() {
        assert_eq!(mask_secret(""), "");
        assert_eq!(mask_secret("abcdefgh.wxyz"), "••••••••wxyz");
        assert!(is_secret("bot.token"));
        assert!(is_secret("webhook.urls"));
        assert!(!is_secret("general.private_server_link"));
    }
}
