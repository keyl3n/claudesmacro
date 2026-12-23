//! Aura rarity database.
//!
//! Bundled snapshot: `assets/auras.json`, generated from the Sol's RNG wiki (Fandom API,
//! `Category:Auras`, `{{Aura Infobox}}` fields; December 2026). `data/auras.json` overrides it. That
//! file is written by [`apply_changes`]: on the first startup with a [`fetch_from_wiki`] download
//! (only [safe changes](AuraChange::is_safe)), and after the user reviewed a later download. Auras
//! it doesn't have are taken from the bundled copy, so it doesn't hide the ones an update adds.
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

impl AuraEntry {
    pub fn has_rarity(&self) -> bool {
        self.rarity.is_some() || self.native_rarity.is_some()
    }
}

/// What auras are matched by: [`norm_key`], or the name itself when that leaves nothing ("★" and
/// "★★" are different auras).
fn aura_key(name: &str) -> String {
    let key = norm_key(name);
    if key.is_empty() { name.split_whitespace().collect() } else { key }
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
        let map: AuraMap = serde_json::from_str(json)?;
        let by_key = map.into_iter().map(|(name, entry)| (aura_key(&name), AuraInfo { name, entry })).collect();
        Ok(Self { by_key })
    }

    /// Add the auras of `other` that this one doesn't have, and fill in the rarity fields of
    /// saved auras that have none yet (an aura saved before its rarity was known). An entry that
    /// already has a rarity was edited by the user or an older download, so it is left alone.
    fn add_missing(&mut self, other: AuraDb) {
        for (key, info) in other.by_key {
            match self.by_key.get_mut(&key) {
                None => {
                    self.by_key.insert(key, info);
                }
                Some(saved) if !saved.entry.has_rarity() => {
                    let bundled = info.entry;
                    saved.entry.rarity = saved.entry.rarity.or(bundled.rarity);
                    saved.entry.native_rarity = saved.entry.native_rarity.or(bundled.native_rarity);
                    saved.entry.native_biome = saved.entry.native_biome.take().or(bundled.native_biome);
                }
                Some(_) => {}
            }
        }
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// Every aura by its wiki name.
    pub fn entries(&self) -> AuraMap {
        self.by_key.values().map(|i| (i.name.clone(), i.entry.clone())).collect()
    }

    /// Find an aura by RPC internal id or display name.
    pub fn lookup(&self, id: &str) -> Option<&AuraInfo> {
        self.by_key.get(&aura_key(id))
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

/// No aura data was ever saved: the first startup, or no download has worked yet.
pub fn never_saved() -> bool {
    !override_path().exists()
}

fn load_initial() -> AuraDb {
    let bundled = AuraDb::from_json(BUNDLED).unwrap_or_default();
    if let Ok(text) = std::fs::read_to_string(override_path()) {
        match AuraDb::from_json(&text) {
            Ok(mut db) if !db.is_empty() => {
                db.add_missing(bundled);
                return db;
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("data/auras.json is invalid, using bundled aura data: {e}"),
        }
    }
    bundled
}

/// The current aura database (cheap clone of an Arc).
pub fn db() -> Arc<AuraDb> {
    cell().load_full()
}

/// Aura name -> rarities, the format of `assets/auras.json` and `data/auras.json`.
pub type AuraMap = BTreeMap<String, AuraEntry>;

/// One difference between the aura data in use and a wiki download. Auras are matched by name,
/// ignoring case and punctuation, so `old` and `new` can spell the name differently.
#[derive(Clone, Debug, PartialEq)]
pub struct AuraChange {
    /// The aura as the macro has it (None = new on the wiki).
    pub old: Option<(String, AuraEntry)>,
    /// The aura as the wiki has it (None = gone from the wiki).
    pub new: Option<(String, AuraEntry)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

impl AuraChange {
    pub fn kind(&self) -> ChangeKind {
        match (&self.old, &self.new) {
            (None, _) => ChangeKind::Added,
            (_, None) => ChangeKind::Removed,
            _ => ChangeKind::Changed,
        }
    }

    /// Whether the change can be applied without asking: it loses nothing the macro knows. Removing
    /// an aura does, and so does blanking its rarity, which the wiki does when an event ends
    /// ("Unobtainable").
    pub fn is_safe(&self) -> bool {
        match (&self.old, &self.new) {
            (_, None) => false,
            (Some((_, old)), Some((_, new))) => new.has_rarity() || !old.has_rarity(),
            (None, Some(_)) => true,
        }
    }

    pub fn name(&self) -> &str {
        self.new.as_ref().or(self.old.as_ref()).map(|(n, _)| n.as_str()).unwrap_or_default()
    }
}

/// What changes when `new` replaces `old`: added, removed and changed auras, each sorted by name.
pub fn diff(old: &AuraMap, new: &AuraMap) -> Vec<AuraChange> {
    let old_by_key: HashMap<String, (&String, &AuraEntry)> = old.iter().map(|(n, e)| (aura_key(n), (n, e))).collect();
    let new_by_key: HashMap<String, (&String, &AuraEntry)> = new.iter().map(|(n, e)| (aura_key(n), (n, e))).collect();
    let owned = |(n, e): (&String, &AuraEntry)| (n.clone(), e.clone());
    let mut out: Vec<AuraChange> = Vec::new();
    for (k, &(name, entry)) in &new_by_key {
        match old_by_key.get(k) {
            None => out.push(AuraChange { old: None, new: Some(owned((name, entry))) }),
            Some(&(old_name, old_entry)) if old_name != name || old_entry != entry => {
                out.push(AuraChange { old: Some(owned((old_name, old_entry))), new: Some(owned((name, entry))) })
            }
            Some(_) => {}
        }
    }
    for (k, &(name, entry)) in &old_by_key {
        if !new_by_key.contains_key(k) {
            out.push(AuraChange { old: Some(owned((name, entry))), new: None });
        }
    }
    let rank = |c: &AuraChange| match c.kind() {
        ChangeKind::Added => 0,
        ChangeKind::Removed => 1,
        ChangeKind::Changed => 2,
    };
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase())));
    out
}

/// `base` with `changes` applied.
pub fn with_changes(base: &AuraMap, changes: &[AuraChange]) -> AuraMap {
    let mut out = base.clone();
    for c in changes {
        for (name, _) in c.old.iter().chain(c.new.iter()) {
            let key = aura_key(name);
            out.retain(|n, _| aura_key(n) != key);
        }
        if let Some((name, entry)) = &c.new {
            out.insert(name.clone(), entry.clone());
        }
    }
    out
}

/// Apply `changes` (accepted by the user, or safe ones) to the aura data in use, save it to `data/auras.json` and
/// swap it in. Changes left out keep the current data. Returns the number of auras afterwards.
pub fn apply_changes(changes: &[AuraChange]) -> Result<usize> {
    let merged = with_changes(&db().entries(), changes);
    let json = serde_json::to_string_pretty(&merged)?;
    crate::util::atomic_write(&override_path(), json.as_bytes()).context("writing data/auras.json")?;
    let new_db = AuraDb::from_json(&json)?;
    let n = new_db.len();
    cell().store(Arc::new(new_db));
    Ok(n)
}

/// The first "1 in 1,234" (or "1/1,234") in a wiki rarity field.
fn parse_rarity(field: &str) -> Option<u64> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)\b1\s*(?:in|/)\s*(\d[\d,]*)").expect("static regex"));
    re.captures(field).and_then(|c| c[1].replace(',', "").parse().ok())
}

/// Download every aura page from the wiki. Nothing is saved; see [`diff`] and [`apply_changes`].
pub fn fetch_from_wiki(client: &reqwest::blocking::Client) -> Result<AuraMap> {
    const API: &str = "https://sol-rng.fandom.com/api.php";
    let infobox = Regex::new(r"(?i)\{\{\s*Aura[ _]Infobox")?;
    let biome_re = Regex::new(r"\{\{Biome\|([^|{}\]]+)")?;
    let field = |text: &str, name: &str| -> String {
        let re = Regex::new(&format!(r"\|\s*{name}\s*=([^\n]*)")).expect("static regex");
        re.captures(text).map(|c| c[1].trim().to_string()).unwrap_or_default()
    };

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
                    rarity: parse_rarity(&field(text, "aura_rarity")),
                    native_rarity: parse_rarity(&field(text, "native_rarity")),
                    native_biome: biome_re.captures(&required).map(|c| c[1].trim().to_string()),
                },
            );
        }
    }
    if out.is_empty() {
        anyhow::bail!("the wiki returned no aura pages");
    }
    Ok(out)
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
        // Names without letters or digits are still told apart.
        for (star, rarity) in [("★", 100), ("★★", 1000), ("★★★", 10_000)] {
            let info = db.lookup(star).unwrap();
            assert_eq!((info.name.as_str(), info.entry.native_rarity), (star, Some(rarity)));
        }
        assert!(db.lookup("").is_none());
        let map: AuraMap = serde_json::from_str(BUNDLED).unwrap();
        assert_eq!(db.entries(), map, "two bundled auras share a key");
    }

    #[test]
    fn wiki_rarity_fields() {
        assert_eq!(parse_rarity("1 in 30,000,000"), Some(30_000_000));
        assert_eq!(parse_rarity("1/270,000<br>{{Rarity|Event}}"), Some(270_000));
        assert_eq!(parse_rarity("1 in 19,000<br>1 in 50 from [[Miracle Rose]]"), Some(19_000));
        assert_eq!(parse_rarity("Unobtainable"), None);
        assert_eq!(parse_rarity("N/A (Unobtainable outside of [[Biomes]])"), None);
    }

    #[test]
    fn saved_data_gets_new_bundled_auras() {
        let mut db = AuraDb::from_json(r#"{"abyssal hunter": {"rarity": 5}}"#).unwrap();
        db.add_missing(AuraDb::from_json(BUNDLED).unwrap());
        assert_eq!(db.len(), AuraDb::from_json(BUNDLED).unwrap().len());
        assert_eq!(db.lookup("AbyssalHunter").unwrap().entry.rarity, Some(5));
        assert!(db.lookup("Entropy").is_some());
    }

    #[test]
    fn saved_data_fills_missing_rarity() {
        let bundled = AuraDb::from_json(BUNDLED).unwrap();
        let gaze = bundled.lookup("Gaze").unwrap().entry.clone();
        assert!(gaze.has_rarity());

        let mut db = AuraDb::from_json(r#"{"Gaze": {}}"#).unwrap();
        db.add_missing(AuraDb::from_json(BUNDLED).unwrap());
        assert_eq!(db.lookup("Gaze").unwrap().entry, gaze);

        let mut db = AuraDb::from_json(r#"{"Gaze": {"rarity": 12345, "native_biome": "Dreamspace"}}"#).unwrap();
        db.add_missing(AuraDb::from_json(BUNDLED).unwrap());
        let entry = &db.lookup("Gaze").unwrap().entry;
        assert_eq!(entry.rarity, Some(12345));
        assert_eq!(entry.native_biome.as_deref(), Some("Dreamspace"));
    }

    #[test]
    fn safe_changes_lose_nothing() {
        let map = |v: &[(&str, AuraEntry)]| -> AuraMap { v.iter().map(|(n, e)| (n.to_string(), e.clone())).collect() };
        let none = AuraEntry::default();
        let old = map(&[("Gaze", entry(977)), ("Gone", entry(10)), ("Common", entry(2)), ("Plain", none.clone())]);
        let wiki = map(&[("Gaze", none.clone()), ("Fresh", none.clone()), ("Common", entry(3)), ("Plain", entry(7))]);
        let safe: Vec<_> = diff(&old, &wiki).into_iter().filter(AuraChange::is_safe).collect();
        let want = map(&[
            ("Gaze", entry(977)),
            ("Gone", entry(10)),
            ("Common", entry(3)),
            ("Plain", entry(7)),
            ("Fresh", none),
        ]);
        assert_eq!(with_changes(&old, &safe), want);
    }

    /// Needs the internet: `cargo test -p sols-core bundled_matches_the_wiki -- --ignored`. Fails
    /// when the wiki has something the bundled list should get.
    #[test]
    #[ignore]
    fn bundled_matches_the_wiki() {
        let wiki = fetch_from_wiki(&crate::discord::webhook::http_client()).unwrap();
        let bundled = AuraDb::from_json(BUNDLED).unwrap().entries();
        let missing: Vec<_> = diff(&bundled, &wiki).into_iter().filter(AuraChange::is_safe).collect();
        assert!(missing.is_empty(), "{missing:#?}");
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

    fn entry(rarity: u64) -> AuraEntry {
        AuraEntry { rarity: Some(rarity), ..Default::default() }
    }

    #[test]
    fn diff_and_partial_apply() {
        let old: AuraMap =
            [("Common", entry(2)), ("Gone", entry(10)), ("Abyssal hunter", entry(100)), ("Same", entry(5))]
                .into_iter()
                .map(|(n, e)| (n.to_string(), e))
                .collect();
        let new: AuraMap =
            [("Common", entry(3)), ("Fresh", entry(50)), ("Abyssal Hunter", entry(100)), ("Same", entry(5))]
                .into_iter()
                .map(|(n, e)| (n.to_string(), e))
                .collect();
        let changes = diff(&old, &new);
        let summary: Vec<_> = changes.iter().map(|c| (c.kind(), c.name())).collect();
        assert_eq!(
            summary,
            vec![
                (ChangeKind::Added, "Fresh"),
                (ChangeKind::Removed, "Gone"),
                (ChangeKind::Changed, "Abyssal Hunter"),
                (ChangeKind::Changed, "Common"),
            ]
        );
        // Everything accepted gives the download; nothing accepted keeps the old data.
        assert_eq!(with_changes(&old, &changes), new);
        assert_eq!(with_changes(&old, &[]), old);
        // Keep "Gone", take the rest.
        let some: Vec<_> = changes.iter().filter(|c| c.kind() != ChangeKind::Removed).cloned().collect();
        let merged = with_changes(&old, &some);
        assert_eq!(merged.len(), 5);
        assert_eq!(merged["Gone"], entry(10));
        assert_eq!(merged["Common"], entry(3));
        assert!(merged.contains_key("Abyssal Hunter") && !merged.contains_key("Abyssal hunter"));
        assert!(diff(&new, &new).is_empty());
    }
}
