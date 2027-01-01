//! The daily summary: what happened since the last one, posted to the webhook once a day.

use std::collections::BTreeMap;

use chrono::{DateTime, Local, Utc};
use serde_json::Value;

use crate::automation::schedule;
use crate::config::{Config, ScheduledAction};
use crate::data::auras;
use crate::discord::messages;
use crate::util::{fmt_duration, fmt_rarity, group_thousands};

use super::stats::{Counters, Stats};

/// Names listed per topic; the rest is only counted.
const LISTED: usize = 12;

/// When the period that started at `since` ends: the next time of day set for the summary.
pub fn ends_at(cfg: &Config, since: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let every_day = ScheduledAction { time: cfg.webhook.daily_summary_time.clone(), ..Default::default() };
    schedule::next_after(&every_day, since)
}

/// Start a new period once the current one is over. Returns the message about it, unless the summary is off
/// or nothing happened.
pub fn take_due(stats: &mut Stats, cfg: &Config, now: DateTime<Utc>) -> Option<Value> {
    let since = DateTime::from_timestamp(stats.day_since, 0).filter(|t| stats.day_since > 0 && *t <= now);
    let Some(since) = since else {
        stats.day_since = now.timestamp();
        return None;
    };
    if ends_at(cfg, since)? > now {
        return None;
    }
    let day = std::mem::take(&mut stats.day);
    stats.day_since = now.timestamp();
    (cfg.webhook.daily_summary && day != Counters::default()).then(|| message(&day, since, now))
}

/// "Windy ×12, Snowy ×9 and 3 more"
fn list(map: &BTreeMap<String, u64>) -> String {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    join(entries.into_iter().map(|(name, n)| count(name, *n)).collect(), ", ")
}

fn count(name: &str, n: u64) -> String {
    if n == 1 { name.to_string() } else { format!("{name} ×{}", group_thousands(n)) }
}

fn join(mut parts: Vec<String>, sep: &str) -> String {
    let more = parts.len().saturating_sub(LISTED);
    parts.truncate(LISTED);
    let more = if more > 0 { format!("{sep}and {more} more") } else { String::new() };
    parts.join(sep) + &more
}

/// The auras, rarest first.
fn rolls(map: &BTreeMap<String, u64>) -> String {
    let db = auras::db();
    let rarity = |name: &str| db.lookup(name).and_then(|i| db.effective_rarity(i, None)).unwrap_or(0);
    let mut entries: Vec<_> = map.iter().map(|(name, n)| (rarity(name), name, *n)).collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let line = |(rarity, name, n): (u64, &String, u64)| match rarity {
        0 => count(name, n),
        r => format!("{} ({})", count(name, n), fmt_rarity(r)),
    };
    join(entries.into_iter().map(line).collect(), "\n")
}

fn merged(maps: &[&BTreeMap<String, u64>]) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for (name, n) in maps.iter().flat_map(|m| m.iter()) {
        *out.entry(name.clone()).or_default() += n;
    }
    out
}

/// The topics something happened in, as (title, text).
pub fn topics(day: &Counters) -> Vec<(&'static str, String)> {
    let mut out = vec![
        ("Biomes", list(&day.biomes)),
        ("Rolls", rolls(&day.auras_by_name)),
        ("Merchants", list(&day.merchants)),
        ("Bought", list(&merged(&[&day.merchant_bought, &day.fischl_bought, &day.fishing_shop_bought]))),
        ("Exchanged at the Jester", list(&day.merchant_exchanged)),
        ("Used", list(&day.items_used)),
        ("Crafting cycles", list(&day.crafted)),
        ("Jake's Workshop", list(&day.workshop)),
        ("Christmas Roulette", list(&day.roulette_won)),
    ];
    let other = [
        ("Fish caught", day.fish_caught),
        ("Quests claimed", day.quests_claimed),
        ("Memory Match pairs", day.memory_pairs),
        ("Christmas Roulette spins", day.roulette_spins),
        ("Storage upgrades", day.storage_upgrades),
        ("Grail offerings", day.grail_offers),
        ("Codes redeemed", day.codes_redeemed),
        ("Eden seen", day.eden_seen),
        ("Clips saved", day.clips),
        ("Disconnects", day.disconnects),
        ("Relaunches", day.relaunches),
    ];
    let other: Vec<String> =
        other.iter().filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name}: {}", group_thousands(*n))).collect();
    out.push(("Also", other.join("\n")));
    out.retain(|(_, text)| !text.is_empty());
    out
}

pub fn message(day: &Counters, since: DateTime<Utc>, now: DateTime<Utc>) -> Value {
    let time = |t: DateTime<Utc>| t.with_timezone(&Local).format("%b %-d, %H:%M");
    let desc = format!("{} to {}\nThe macro ran for {}.", time(since), time(now), fmt_duration(day.uptime_s));
    messages::summary("Daily summary", &desc, &topics(day))
}

#[cfg(test)]
mod tests {
    use super::super::stats::Stat;
    use super::*;
    use chrono::{Duration, NaiveDate, TimeZone};

    fn local(day: u32, hour: u32) -> DateTime<Utc> {
        let wall = NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(hour, 0, 0).unwrap();
        Local.from_local_datetime(&wall).unwrap().with_timezone(&Utc)
    }

    fn config(on: bool) -> Config {
        let mut cfg = Config::default();
        cfg.webhook.daily_summary = on;
        cfg.webhook.daily_summary_time = "09:00".into();
        cfg
    }

    #[test]
    fn once_a_day() {
        let (cfg, mut stats) = (config(true), Stats::default());
        // The first start only begins the period.
        assert_eq!(take_due(&mut stats, &cfg, local(20, 12)), None);
        stats.record(Stat::Biome("Windy"));
        assert_eq!(take_due(&mut stats, &cfg, local(20, 23)), None);
        assert_eq!(take_due(&mut stats, &cfg, local(21, 8)), None);
        let sent = take_due(&mut stats, &cfg, local(21, 9)).expect("the summary is due");
        assert!(sent.to_string().contains("Windy"));
        assert_eq!(stats.day, Counters::default());
        assert_eq!(stats.lifetime.biomes["Windy"], 1);
        assert_eq!(take_due(&mut stats, &cfg, local(21, 9) + Duration::minutes(1)), None);
        // Nothing happened the next day.
        assert_eq!(take_due(&mut stats, &cfg, local(22, 9)), None);
        // The program was closed at the time: sent when it's back.
        stats.record(Stat::Disconnect);
        assert!(take_due(&mut stats, &cfg, local(25, 15)).is_some());
        assert_eq!(stats.day_since, local(25, 15).timestamp());
    }

    #[test]
    fn a_period_ends_also_when_the_summary_is_off() {
        let mut stats = Stats { day_since: local(20, 12).timestamp(), ..Default::default() };
        stats.record(Stat::Biome("Windy"));
        assert_eq!(take_due(&mut stats, &config(false), local(21, 9)), None);
        assert_eq!(stats.day, Counters::default());
        // A clock that was wrong doesn't hold it up.
        stats.day_since = local(29, 0).timestamp();
        assert_eq!(take_due(&mut stats, &config(true), local(21, 10)), None);
        assert_eq!(stats.day_since, local(21, 10).timestamp());
    }

    #[test]
    fn what_it_says() {
        let mut stats = Stats::default();
        for _ in 0..3 {
            stats.record(Stat::Biome("Snowy"));
        }
        stats.record(Stat::Biome("Glitched"));
        stats.record(Stat::Aura("Common"));
        stats.record(Stat::Aura("Gaze"));
        stats.record(Stat::MerchantBought("Lucky Potion", 25));
        stats.record(Stat::FishingShopBought("Lucky Potion", 5));
        stats.record(Stat::Disconnect);
        let t = topics(&stats.day);
        let text = |title| t.iter().find(|(k, _)| *k == title).map(|(_, v)| v.as_str());
        assert_eq!(text("Biomes"), Some("Snowy ×3, Glitched"));
        assert_eq!(text("Bought"), Some("Lucky Potion ×30"));
        assert!(text("Rolls").unwrap().starts_with("Gaze (1 in "));
        assert_eq!(text("Also"), Some("Disconnects: 1"));
        assert_eq!(text("Used"), None);
        let many: BTreeMap<String, u64> = (10..40).map(|i| (format!("Item {i}"), 1)).collect();
        assert!(list(&many).ends_with("Item 21, and 18 more"), "{}", list(&many));
    }
}
