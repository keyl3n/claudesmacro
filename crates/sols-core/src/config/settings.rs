//! Settings as a flat list of labelled values, for changing them outside the settings pages (the
//! Discord bot's `/settings`). Works on the config's JSON form, so new config fields show up without
//! extra code: every on/off, number, text, choice, list of names and ping is one setting.

use std::collections::HashMap;
use std::sync::OnceLock;

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::labels::{self, human, join_labels};
use super::{Config, Ping};
use crate::util::norm_key;

/// Sections that cannot be changed this way: the bot's own settings (token, who may use it) and
/// calibration (screen positions, picked on screen).
const LOCKED: &[&str] = &["bot", "calibration"];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Integer,
    Number,
    Text,
    /// One of a fixed set of values (an enum in the config).
    Choice(Vec<String>),
    /// A list of names, written comma-separated.
    List,
    Ping,
}

#[derive(Clone, Debug)]
pub struct Setting {
    /// Dot-separated JSON path, e.g. `general.idle_activity` or `biomes.per_biome.Windy.ping`.
    pub path: String,
    /// Page heading, e.g. "General".
    pub section: &'static str,
    /// Label within the page, e.g. "Idle activity" or "Per biome > Windy > Ping".
    pub label: String,
    pub value: Value,
    pub kind: Kind,
}

impl Setting {
    /// "General > Idle activity"
    pub fn full_label(&self) -> String {
        format!("{} > {}", self.section, self.label)
    }

    /// The value as shown to the user (secrets masked).
    pub fn display_value(&self) -> String {
        if labels::is_secret(&self.path) {
            return match &self.value {
                Value::String(s) => labels::mask_secret(s),
                Value::Array(a) if a.is_empty() => "(empty list)".into(),
                Value::Array(a) => {
                    a.iter().filter_map(Value::as_str).map(labels::mask_secret).collect::<Vec<_>>().join(", ")
                }
                _ => String::new(),
            };
        }
        display(&self.value, &self.kind)
    }
}

/// Sections that can be listed / changed, as (key, heading).
pub fn sections() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    labels::SECTIONS.iter().filter(|(k, _)| !LOCKED.contains(k))
}

/// Every changeable setting, in page order.
pub fn list(cfg: &Config) -> Vec<Setting> {
    let root = serde_json::to_value(cfg).unwrap_or(Value::Null);
    let mut out = Vec::new();
    for (key, title) in sections() {
        if let Some(v) = root.get(*key) {
            walk(&root, v, title, &mut Vec::new(), &mut vec![key.to_string()], &mut out);
        }
    }
    out
}

/// The settings of one section (`general`, `fishing`, ...).
pub fn list_section(cfg: &Config, key: &str) -> Vec<Setting> {
    let prefix = format!("{key}.");
    list(cfg).into_iter().filter(|s| s.path.starts_with(&prefix)).collect()
}

fn walk(
    root: &Value,
    v: &Value,
    section: &'static str,
    labels: &mut Vec<String>,
    keys: &mut Vec<String>,
    out: &mut Vec<Setting>,
) {
    let mut child = |v: &Value, label: String, key: String, out: &mut Vec<Setting>| {
        labels.push(label);
        keys.push(key);
        walk(root, v, section, labels, keys, out);
        labels.pop();
        keys.pop();
    };
    match v {
        Value::Object(o) if !is_ping(v) => {
            for (k, v) in o {
                child(v, human(k), k.clone(), out);
            }
        }
        Value::Array(a) if !labels::is_scalar_list(a) => {
            for (i, v) in a.iter().enumerate() {
                child(v, format!("#{}", i + 1), i.to_string(), out);
            }
        }
        _ => {
            let path = keys.join(".");
            if let Some(kind) = kind_of(root, &path, v) {
                out.push(Setting { path, section, label: join_labels(labels), value: v.clone(), kind });
            }
        }
    }
}

fn is_ping(v: &Value) -> bool {
    v.as_object().is_some_and(|o| {
        o.len() <= 2
            && o.get("type").and_then(Value::as_str).is_some_and(|t| ["None", "Everyone", "Role", "User"].contains(&t))
    })
}

/// Kinds found by trial (enum choices, lists that may hold names), cached per path: they depend on
/// the config's types only.
fn probed() -> &'static Mutex<HashMap<String, Option<Kind>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Kind>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn kind_of(root: &Value, path: &str, v: &Value) -> Option<Kind> {
    match v {
        Value::Bool(_) => Some(Kind::Bool),
        Value::Number(n) if n.is_f64() => Some(Kind::Number),
        Value::Number(_) => Some(Kind::Integer),
        Value::Object(_) => Some(Kind::Ping),
        Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_string) => Some(Kind::List),
        Value::String(_) | Value::Array(_) => {
            if let Some(k) = probed().lock().get(path) {
                return k.clone();
            }
            let k = if v.is_string() {
                // An enum rejects an unknown string and names its variants in the error.
                match try_set(root, path, json!("\u{1}")) {
                    Ok(_) => Some(Kind::Text),
                    Err(e) => Some(variants(&e).map(Kind::Choice).unwrap_or(Kind::Text)),
                }
            } else {
                // An empty list: editable when it holds names (not rules).
                try_set(root, path, json!(["x"])).ok().map(|_| Kind::List)
            };
            probed().lock().insert(path.to_string(), k.clone());
            k
        }
        Value::Null => None,
    }
}

/// "unknown variant `x`, expected one of `None`, `Fishing`, `Limbo`" -> [None, Fishing, Limbo]
/// (also "expected `A` or `B`" and "expected `A`").
fn variants(err: &str) -> Option<Vec<String>> {
    let rest = &err[err.find("unknown variant")?..];
    let rest = &rest[rest.find("expected")?..];
    let v: Vec<String> = rest.split('`').skip(1).step_by(2).map(str::to_string).collect();
    (!v.is_empty()).then_some(v)
}

/// JSON pointer for a dot-separated path.
fn pointer(path: &str) -> String {
    path.split('.').map(|k| format!("/{}", k.replace('~', "~0").replace('/', "~1"))).collect()
}

/// The config with one value replaced, if it is still a valid config.
fn try_set(root: &Value, path: &str, value: Value) -> Result<Config, String> {
    let mut v = root.clone();
    *v.pointer_mut(&pointer(path)).ok_or_else(|| format!("'{path}' is not a setting."))? = value;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn fmt_number(f: f64) -> String {
    // f32 settings come out of JSON as e.g. 0.800000011920929.
    let r = (f * 1e6).round() / 1e6;
    format!("{r}")
}

fn ping_label(v: &Value) -> String {
    match serde_json::from_value::<Ping>(v.clone()) {
        Ok(Ping::None) => "No ping".into(),
        Ok(Ping::Everyone) => "@everyone".into(),
        Ok(Ping::Role(id)) => format!("Role {id}"),
        Ok(Ping::User(id)) => format!("User {id}"),
        Err(_) => labels::fmt_value(v),
    }
}

/// How a value is shown to the user.
pub fn display(v: &Value, kind: &Kind) -> String {
    match (kind, v) {
        (Kind::Ping, _) => ping_label(v),
        (Kind::Number, Value::Number(n)) => n.as_f64().map(fmt_number).unwrap_or_else(|| n.to_string()),
        _ => labels::fmt_value(v),
    }
}

/// Settings whose label or path contains every word of `query` (all settings when it is empty).
pub fn search<'a>(all: &'a [Setting], query: &str) -> Vec<&'a Setting> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    all.iter()
        .filter(|s| {
            let hay = format!("{} {}", s.full_label(), s.path).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// Find a setting by path ("general.vip"), label ("General > I own VIP" / "I own VIP") or words
/// that match exactly one setting.
pub fn find(cfg: &Config, query: &str) -> Result<Setting, String> {
    let q = query.trim();
    let all = list(cfg);
    if let Some(s) = all.iter().find(|s| s.path == q) {
        return Ok(s.clone());
    }
    if LOCKED.iter().any(|k| q.starts_with(&format!("{k}."))) {
        return Err("The Discord bot's settings and calibration can only be changed in the macro's window.".into());
    }
    let qn = norm_key(q);
    if !qn.is_empty() {
        let exact: Vec<&Setting> =
            all.iter().filter(|s| norm_key(&s.full_label()) == qn || norm_key(&s.label) == qn).collect();
        if exact.len() == 1 {
            return Ok(exact[0].clone());
        }
    }
    let hits = search(&all, q);
    match hits.len() {
        1 => Ok(hits[0].clone()),
        0 => Err(format!("No setting matches '{q}'. Pick one from the list while typing.")),
        n => {
            let some: Vec<String> = hits.iter().take(5).map(|s| s.full_label()).collect();
            Err(format!("'{q}' matches {n} settings ({}...). Pick one from the list while typing.", some.join("; ")))
        }
    }
}

/// Parse what the user typed for a setting of this kind.
pub fn parse(kind: &Kind, input: &str) -> Result<Value, String> {
    let t = input.trim();
    let number = || t.replace([',', '_', ' '], "");
    match kind {
        Kind::Bool => match norm_key(t).as_str() {
            "on" | "true" | "yes" | "y" | "1" | "enable" | "enabled" => Ok(json!(true)),
            "off" | "false" | "no" | "n" | "0" | "disable" | "disabled" => Ok(json!(false)),
            _ => Err(format!("'{t}' is not on or off.")),
        },
        Kind::Integer => number().parse::<i64>().map(|n| json!(n)).map_err(|_| format!("'{t}' is not a whole number.")),
        Kind::Number => match number().parse::<f64>() {
            Ok(f) if f.is_finite() => Ok(json!(f)),
            _ => Err(format!("'{t}' is not a number.")),
        },
        Kind::Text => Ok(json!(t)),
        Kind::Choice(options) => options
            .iter()
            .find(|o| norm_key(o) == norm_key(t))
            .map(|o| json!(o))
            .ok_or_else(|| format!("'{t}' is not one of: {}.", options.join(", "))),
        Kind::List => {
            if ["", "none", "empty", "clear", "nothing"].contains(&norm_key(t).as_str()) {
                return Ok(json!([]));
            }
            let items: Vec<&str> = t.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            Ok(json!(items))
        }
        Kind::Ping => parse_ping(t).and_then(|p| serde_json::to_value(p).map_err(|e| e.to_string())),
    }
}

fn parse_ping(t: &str) -> Result<Ping, String> {
    let compact: String = t.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let id_ok = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    match compact.as_str() {
        "none" | "noping" | "off" | "nobody" => return Ok(Ping::None),
        "everyone" | "@everyone" => return Ok(Ping::Everyone),
        _ => {}
    }
    // Mentions: <@&role>, <@user>, <@!user>.
    if let Some(inner) = compact.strip_prefix("<@").and_then(|s| s.strip_suffix('>')) {
        if let Some(id) = inner.strip_prefix('&') {
            if id_ok(id) {
                return Ok(Ping::Role(id.into()));
            }
        } else if id_ok(inner.trim_start_matches('!')) {
            return Ok(Ping::User(inner.trim_start_matches('!').into()));
        }
    }
    for (prefix, role) in [("role", true), ("user", false)] {
        if let Some(id) = compact.strip_prefix(prefix).map(|s| s.trim_start_matches([':', '=']))
            && id_ok(id)
        {
            return Ok(if role { Ping::Role(id.into()) } else { Ping::User(id.into()) });
        }
    }
    Err("Write none, everyone, role <id> or user <id> (or mention the role / user).".into())
}

/// Suggestions for the value of `s`, as (shown, value) pairs: what was typed, the current value,
/// and the valid options for on/off, choices and pings.
pub fn value_suggestions(s: &Setting, typed: &str) -> Vec<(String, String)> {
    let typed = typed.trim();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |shown: String, value: String| {
        if !value.is_empty() && !out.iter().any(|(_, v)| norm_key(v) == norm_key(&value)) {
            out.push((shown, value));
        }
    };
    let matches = |o: &str| typed.is_empty() || norm_key(o).contains(&norm_key(typed));
    match &s.kind {
        Kind::Bool => {
            for o in ["On", "Off"] {
                if matches(o) {
                    push(o.into(), o.to_lowercase());
                }
            }
        }
        Kind::Choice(options) => {
            for o in options.iter().filter(|o| matches(o)) {
                push(o.clone(), o.clone());
            }
        }
        Kind::Ping => {
            if parse_ping(typed).is_ok() {
                push(typed.into(), typed.into());
            }
            for (shown, value) in [("No ping", "none"), ("@everyone", "everyone")] {
                if matches(shown) {
                    push(shown.into(), value.into());
                }
            }
        }
        _ if labels::is_secret(&s.path) => push(typed.into(), typed.into()),
        _ => {
            push(typed.into(), typed.into());
            let current = match (&s.kind, &s.value) {
                (Kind::List, Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                (Kind::Text, Value::String(v)) => v.clone(),
                _ => s.display_value(),
            };
            push(format!("{current} (current)"), current);
        }
    }
    out
}

/// Change one setting. Returns the setting (with its old value) and the new, normalized config.
pub fn set(cfg: &Config, query: &str, input: &str) -> Result<(Setting, Config), String> {
    let s = find(cfg, query)?;
    let value = parse(&s.kind, input)?;
    let root = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
    let mut new =
        try_set(&root, &s.path, value).map_err(|e| format!("{} can't be set to '{}': {e}", s.label, input.trim()))?;
    new.normalize();
    Ok((s, new))
}

/// Copy what changed between `base` and `live` into `draft`, keeping the draft's other edits. Used
/// by the GUI when settings change while it has unsaved edits (Discord `/settings set`, calibration).
pub fn rebase(draft: &Config, base: &Config, live: &Config) -> Config {
    let to_value = |c: &Config| serde_json::to_value(c).unwrap_or(Value::Null);
    let mut d = to_value(draft);
    copy_changes(&mut d, &to_value(base), &to_value(live));
    serde_json::from_value(d).unwrap_or_else(|_| draft.clone())
}

fn copy_changes(draft: &mut Value, base: &Value, live: &Value) {
    if base == live {
        return;
    }
    if let (Value::Object(b), Value::Object(l)) = (base, live)
        && let Value::Object(d) = draft
    {
        for (k, lv) in l {
            match (b.get(k), d.get_mut(k)) {
                (Some(bv), Some(dv)) => copy_changes(dv, bv, lv),
                _ => {
                    d.insert(k.clone(), lv.clone());
                }
            }
        }
        for k in b.keys().filter(|k| !l.contains_key(*k)) {
            d.remove(k);
        }
        return;
    }
    *draft = live.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::IdleActivity;

    fn cfg() -> Config {
        Config::first_run()
    }

    #[test]
    fn lists_settings_with_kinds() {
        let all = list(&cfg());
        let get = |p: &str| all.iter().find(|s| s.path == p).unwrap_or_else(|| panic!("missing {p}"));
        assert_eq!(get("general.vip").kind, Kind::Bool);
        assert_eq!(get("general.vip").full_label(), "General > I own VIP");
        assert_eq!(get("general.click_delay_ms").kind, Kind::Integer);
        assert_eq!(get("fishing.reel_seconds").kind, Kind::Number);
        assert_eq!(get("webhook.urls").kind, Kind::List);
        assert_eq!(get("biomes.rare_biomes").kind, Kind::List);
        assert_eq!(get("biomes.per_biome.Windy.ping").kind, Kind::Ping);
        assert_eq!(get("biomes.per_biome.Windy.ping").label, "Per biome > Windy > Ping");
        assert_eq!(
            get("general.idle_activity").kind,
            Kind::Choice(vec!["None".into(), "Fishing".into(), "Limbo".into()])
        );
        assert_eq!(get("quest_board.actions.fishing").kind, Kind::Choice(vec!["Accept".into(), "Dismiss".into()]));
        // An empty list of names is editable; an empty list of rules is not.
        assert_eq!(get("auto_roll.off_in_biomes").kind, Kind::List);
        assert!(!all.iter().any(|s| s.path.starts_with("items.biome_rules")));
        // Locked sections never show up.
        assert!(!all.iter().any(|s| s.path.starts_with("bot.") || s.path.starts_with("calibration.")));
        assert_eq!(get("merchants.ocr_threshold").display_value(), "0.8");
        let mut c = cfg();
        c.webhook.urls = vec!["https://discord.com/api/webhooks/1/secretpart".into(), "https://x/2/abcd".into()];
        let url = find(&c, "webhook.urls").unwrap();
        assert_eq!(url.display_value(), "••••••••part, ••••••••abcd");
        assert!(value_suggestions(&url, "").is_empty());
    }

    #[test]
    fn set_values() {
        let c = cfg();
        let (s, new) = set(&c, "general.idle_activity", "fishing").unwrap();
        assert_eq!(s.display_value(), "None");
        assert_eq!(new.general.idle_activity, IdleActivity::Fishing);

        let (_, new) = set(&c, "General > I own VIP", "off").unwrap();
        assert!(!new.general.vip);
        let (_, new) = set(&c, "auras.min_rarity_ping", "1,000,000").unwrap();
        assert_eq!(new.auras.min_rarity_ping, 1_000_000);
        let (_, new) = set(&c, "fishing.reel_seconds", "7.5").unwrap();
        assert_eq!(new.fishing.reel_seconds, 7.5);
        let (_, new) = set(&c, "limbo.exit_biomes", "Glitched, Dreamspace").unwrap();
        assert_eq!(new.limbo.exit_biomes, vec!["Glitched", "Dreamspace"]);
        let (_, new) = set(&c, "limbo.exit_biomes", "none").unwrap();
        assert!(new.limbo.exit_biomes.is_empty());
        let (_, new) = set(&c, "biomes.per_biome.Windy.ping", "<@&123>").unwrap();
        assert_eq!(new.biomes.per_biome["Windy"].ping, Ping::Role("123".into()));
        let (_, new) = set(&c, "auras.ping", "user 42").unwrap();
        assert_eq!(new.auras.ping, Ping::User("42".into()));

        assert!(set(&c, "general.click_delay_ms", "-5").unwrap_err().contains("can't be set"));
        assert!(set(&c, "general.click_delay_ms", "1.5").is_err());
        assert!(set(&c, "general.idle_activity", "swimming").unwrap_err().contains("Fishing"));
        assert!(set(&c, "bot.token", "x").unwrap_err().contains("macro's window"));
        assert!(set(&c, "calibration.preset", "x").is_err());
        assert!(set(&c, "enabled", "on").unwrap_err().contains("matches"));
    }

    #[test]
    fn search_and_suggestions() {
        let all = list(&cfg());
        let hits = search(&all, "idle act");
        assert_eq!(hits[0].path, "general.idle_activity");
        let s = find(&cfg(), "general.idle_activity").unwrap();
        let sugg = value_suggestions(&s, "fi");
        assert_eq!(sugg, vec![("Fishing".to_string(), "Fishing".to_string())]);
        let s = find(&cfg(), "general.vip").unwrap();
        assert_eq!(value_suggestions(&s, "").len(), 2);
    }

    #[test]
    fn rebase_keeps_unsaved_edits() {
        let base = cfg();
        let mut draft = base.clone();
        draft.fishing.casts_before_sell = 99;
        let mut live = base.clone();
        live.general.idle_activity = IdleActivity::Limbo;
        let merged = rebase(&draft, &base, &live);
        assert_eq!(merged.fishing.casts_before_sell, 99);
        assert_eq!(merged.general.idle_activity, IdleActivity::Limbo);
        assert_eq!(rebase(&base, &base, &live), live);
    }

    #[test]
    fn variant_parsing() {
        assert_eq!(variants("unknown variant `x`, expected `A` or `B`"), Some(vec!["A".into(), "B".into()]));
        assert_eq!(variants("invalid type: string, expected u32"), None);
    }
}
