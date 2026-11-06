//! Offline replay of a Roblox log through the parser + interpreter (no webhooks, no input).
//! Used by the GUI's Logs tab and tests to verify detection against real logs.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use crate::events::GameEvent;
use crate::roblox::interpreter::LogInterpreter;
use crate::roblox::parser::{line_timestamp, parse_line};

#[derive(Debug, Default)]
pub struct ReplaySummary {
    pub lines: usize,
    pub events: Vec<String>,
    /// Biome -> number of non-join starts.
    pub biome_starts: BTreeMap<String, u32>,
    pub aura_changes: u32,
    pub merchants: u32,
    pub disconnects: u32,
    pub joins: u32,
}

pub fn replay_file(path: &Path, merchant_ids: &BTreeMap<String, String>, seed_window_s: u32) -> Result<ReplaySummary> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut interp = LogInterpreter::new(seed_window_s);
    let mut s = ReplaySummary::default();
    let mut last_ts = chrono::DateTime::<chrono::Utc>::UNIX_EPOCH;
    for line in text.lines() {
        s.lines += 1;
        if let Some(ts) = line_timestamp(line) {
            last_ts = ts;
        }
        let Some(fact) = parse_line(line, merchant_ids) else { continue };
        for ev in interp.feed(fact, last_ts) {
            match &ev {
                GameEvent::BiomeStarted { biome, at_join: false, .. } => {
                    *s.biome_starts.entry(biome.clone()).or_default() += 1;
                }
                GameEvent::AuraChanged { seeding: false, .. } => s.aura_changes += 1,
                GameEvent::Merchant { .. } => s.merchants += 1,
                GameEvent::Disconnect { .. } => s.disconnects += 1,
                GameEvent::Joining { .. } => s.joins += 1,
                _ => {}
            }
            if s.events.len() < 5000 {
                s.events.push(format!("{} {}", ev.at().format("%Y-%m-%d %H:%M:%S"), ev.describe()));
            }
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays the user's real logs when present (skipped on other machines).
    #[test]
    fn replay_real_logs_if_present() {
        let dir = crate::roblox::logs::logs_dir();
        let Ok(entries) = std::fs::read_dir(&dir) else { return };
        let map = crate::data::merchants::default_asset_map();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.contains("_player_") || name.contains("crashhandler") || !name.ends_with(".log") {
                continue;
            }
            let s = replay_file(&e.path(), &map, 15).unwrap();
            assert!(s.lines > 0);
            eprintln!(
                "{name}: lines={} joins={} biome_starts={:?} aura_changes={} merchants={} disconnect_lines={}",
                s.lines, s.joins, s.biome_starts, s.aura_changes, s.merchants, s.disconnects
            );
        }
    }
}
