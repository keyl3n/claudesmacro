//! Aura rarity database.
//!
//! Bundled snapshot: `assets/auras.json`, generated from the Sol's RNG wiki (Fandom API,
//! `Category:Auras`, `{{Aura Infobox}}` fields). `data/auras.json` (written by
//! [`update_from_wiki`]) overrides the bundled copy.
//!
//! The game's RPC uses internal ids such as `AbyssalHunter`, `Virtual_Ultimate`, `veylune` or
//! `:Flushed:_Pumpkinity`; lookups compare lowercase alphanumerics only, so these all match their
//! wiki names ("Abyssal Hunter", "Virtual : Ultimate", "Veylune", "Flushed : Pumpkinity").

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::{Context, Result};
use arc_swap::ArcSwap;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::data::biomes;
use crate::util::norm_key;

const BUNDLED: &str = include_str!("../../../../assets/auras.json");

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AuraEntry {
    /// General (breakthrough / outside native biome) rarity, "1 in N".
    pub rarity: Option<u64>,
    /// Rarity inside the native biome.
    pub native_rarity: Option<u64>,
    pub native_biome: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AuraInfo {
    pub name: String,
    pub entry: AuraEntry,
}

#[derive(Default)]
pub struct AuraDb {
    by_key: HashMap<String, AuraInfo>,
}

impl AuraDb {
    pub fn from_json(json: &str) -> Result<Self> {
        let map: BTreeMap<String, AuraEntry> = serde_json::from_str(json)?;
        let by_key = map.into_iter().map(|(name, entry)| (norm_key(&name), AuraInfo { name, entry })).collect();
        Ok(Self { by_key })
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// Find an aura by RPC internal id or display name.
    pub fn lookup(&self, id: &str) -> Option<&AuraInfo> {
        self.by_key.get(&norm_key(id))
    }

    /// Rarity to show for an aura rolled while `current_biome` is active: the native rarity applies
    /// in its native biome, and in Glitched for auras native to non-rare biomes.
    pub fn effective_rarity(&self, info: &AuraInfo, current_biome: Option<&str>) -> Option<u64> {
        let e = &info.entry;
        if let (Some(native), Some(native_rarity), Some(cur)) = (&e.native_biome, e.native_rarity, current_biome) {
            if biomes::same_biome(native, cur) {
                return Some(native_rarity);
            }
            let native_is_rare = biomes::lookup(native).map(|b| b.rare).unwrap_or(false);
            if biomes::same_biome(cur, "Glitched") && !native_is_rare && biomes::lookup(native).is_some() {
                return Some(native_rarity);
            }
        }
        e.rarity.or(e.native_rarity)
    }
}

/// Human-readable form of an internal aura id when it is not in the database.
pub fn pretty_id(id: &str) -> String {
    let trimmed = id.trim().trim_start_matches(':');
    let s = trimmed.replace(":_", " : ").replace(':', " : ").replace('_', " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

static DB: std::sync::OnceLock<ArcSwap<AuraDb>> = std::sync::OnceLock::new();

fn cell() -> &'static ArcSwap<AuraDb> {
    DB.get_or_init(|| ArcSwap::from_pointee(load_initial()))
}

fn override_path() -> std::path::PathBuf {
    crate::util::data_dir().join("auras.json")
}

fn load_initial() -> AuraDb {
    if let Ok(text) = std::fs::read_to_string(override_path()) {
        match AuraDb::from_json(&text) {
            Ok(db) if !db.is_empty() => return db,
            Ok(_) => {}
            Err(e) => tracing::warn!("data/auras.json is invalid, using bundled aura data: {e}"),
        }
    }
    AuraDb::from_json(BUNDLED).unwrap_or_default()
}

/// The current aura database (cheap clone of an Arc).
pub fn db() -> Arc<AuraDb> {
    cell().load_full()
}

/// Download aura data from the wiki, save it to `data/auras.json`, and swap it in.
/// Returns the number of auras with a known rarity.
pub fn update_from_wiki(client: &reqwest::blocking::Client) -> Result<usize> {
    const API: &str = "https://sol-rng.fandom.com/api.php";
    let infobox = Regex::new(r"(?i)\{\{\s*Aura[ _]Infobox")?;
    let num = Regex::new(r"(?i)1\s*in\s*([\d,]+)")?;
    let biome_re = Regex::new(r"\{\{Biome\|([^|{}\]]+)")?;
    let field = |text: &str, name: &str| -> String {
        let re = Regex::new(&format!(r"\|\s*{name}\s*=([^\n]*)")).expect("static regex");
        re.captures(text).map(|c| c[1].trim().to_string()).unwrap_or_default()
    };
    let parse_num = |s: &str| -> Option<u64> { num.captures(s).and_then(|c| c[1].replace(',', "").parse().ok()) };

    let mut titles: Vec<String> = Vec::new();
    let mut cont: Option<String> = None;
    loop {
        let mut req = client.get(API).query(&[
            ("action", "query"),
            ("list", "categorymembers"),
            ("cmtitle", "Category:Auras"),
            ("cmlimit", "500"),
            ("cmnamespace", "0"),
            ("format", "json"),
        ]);
        if let Some(c) = &cont {
            req = req.query(&[("cmcontinue", c.as_str())]);
        }
        let v: serde_json::Value = req.send()?.error_for_status()?.json()?;
        for m in v["query"]["categorymembers"].as_array().into_iter().flatten() {
            if let Some(t) = m["title"].as_str() {
                titles.push(t.to_string());
            }
        }
        cont = v["continue"]["cmcontinue"].as_str().map(str::to_string);
        if cont.is_none() {
            break;
        }
    }

    let mut out: BTreeMap<String, AuraEntry> = BTreeMap::new();
    for chunk in titles.chunks(50) {
        let joined = chunk.join("|");
        let v: serde_json::Value = client
            .get(API)
            .query(&[
                ("action", "query"),
                ("prop", "revisions"),
                ("rvprop", "content"),
                ("rvslots", "main"),
                ("titles", joined.as_str()),
                ("format", "json"),
                ("formatversion", "2"),
            ])
            .send()?
            .error_for_status()?
            .json()?;
        for p in v["query"]["pages"].as_array().into_iter().flatten() {
            let Some(text) = p["revisions"][0]["slots"]["main"]["content"].as_str() else { continue };
            if !infobox.is_match(text) {
                continue;
            }
            let title = p["title"].as_str().unwrap_or_default().trim_end_matches(" (Aura)").to_string();
            let required = field(text, "required");
            out.insert(
                title,
                AuraEntry {
                    rarity: parse_num(&field(text, "aura_rarity")),
                    native_rarity: parse_num(&field(text, "native_rarity")),
                    native_biome: biome_re.captures(&required).map(|c| c[1].trim().to_string()),
                },
            );
        }
    }
    if out.is_empty() {
        anyhow::bail!("the wiki returned no aura pages");
    }
    let known = out.values().filter(|e| e.rarity.is_some() || e.native_rarity.is_some()).count();
    let json = serde_json::to_string_pretty(&out)?;
    crate::util::atomic_write(&override_path(), json.as_bytes()).context("writing data/auras.json")?;
    cell().store(Arc::new(AuraDb::from_json(&json)?));
    Ok(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_lookup_by_internal_ids() {
        let db = AuraDb::from_json(BUNDLED).unwrap();
        assert!(db.len() > 300);
        assert_eq!(db.lookup("AbyssalHunter").unwrap().name, "Abyssal Hunter");
        assert_eq!(db.lookup("Virtual_Ultimate").unwrap().name, "Virtual : Ultimate");
        assert_eq!(db.lookup(":Flushed:_Pumpkinity").unwrap().name, "Flushed : Pumpkinity");
        assert_eq!(db.lookup("veylune").unwrap().name, "Veylune");
    }

    #[test]
    fn effective_rarity_rules() {
        let db = AuraDb::from_json(BUNDLED).unwrap();
        let hunter = db.lookup("AbyssalHunter").unwrap();
        assert_eq!(db.effective_rarity(hunter, Some("RAINY")), Some(100_000_000));
        assert_eq!(db.effective_rarity(hunter, Some("GLITCHED")), Some(100_000_000));
        assert_eq!(db.effective_rarity(hunter, Some("WINDY")), Some(400_000_000));
        let virt = db.lookup("Virtual_Ultimate").unwrap();
        // Native to a rare biome: Glitched does not apply.
        assert_eq!(db.effective_rarity(virt, Some("GLITCHED")), Some(80_000_000));
    }

    #[test]
    fn pretty_ids() {
        assert_eq!(pretty_id(":Flushed:_Pumpkinity"), "Flushed : Pumpkinity");
        assert_eq!(pretty_id("Virtual_Ultimate"), "Virtual Ultimate");
        assert_eq!(pretty_id("Gaze"), "Gaze");
    }
}
