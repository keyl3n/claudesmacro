//! Biome table. Colors and icons follow `C:\timeless-rng\definitions\biomes.js`
//! (icon = `https://keylens-website.web.app/biomes/<NAME IN CAPS>.png`); biomes missing there use
//! the wiki's text colors and fall back to `UnknownBiome.png` until an icon is uploaded.

use std::collections::HashMap;
use std::sync::OnceLock;

use parking_lot::RwLock;

pub const ICON_BASE_URL: &str = "https://keylens-website.web.app/";
pub const UNKNOWN_ICON_URL: &str = "https://keylens-website.web.app/biomes/UnknownBiome.png";
/// Grey used for biomes without a color (timeless-rng fallback).
pub const FALLBACK_COLOR: u32 = 0xadadad;

#[derive(Debug, Clone, Copy)]
pub struct BiomeInfo {
    /// Display / canonical name.
    pub name: &'static str,
    /// Extra spellings seen in RPC hover text or on the wiki (compared case/space-insensitively).
    pub aliases: &'static [&'static str],
    pub color: Option<u32>,
    pub rare: bool,
    /// Typical duration in seconds (None = until the day/night phase ends or unknown).
    pub duration_s: Option<u32>,
}

pub const BIOMES: &[BiomeInfo] = &[
    BiomeInfo { name: "Normal", aliases: &[], color: None, rare: false, duration_s: None },
    BiomeInfo { name: "Windy", aliases: &[], color: Some(0x91f7ff), rare: false, duration_s: Some(120) },
    BiomeInfo { name: "Snowy", aliases: &[], color: Some(0xc4f5f6), rare: false, duration_s: Some(120) },
    BiomeInfo { name: "Rainy", aliases: &[], color: Some(0x4385ff), rare: false, duration_s: Some(120) },
    BiomeInfo {
        name: "Sand Storm",
        aliases: &["Sandstorm"],
        color: Some(0xf4c27c),
        rare: false,
        duration_s: Some(650),
    },
    BiomeInfo { name: "Hell", aliases: &[], color: Some(0x5c1219), rare: false, duration_s: Some(666) },
    BiomeInfo { name: "Starfall", aliases: &[], color: Some(0x6784e0), rare: false, duration_s: Some(600) },
    BiomeInfo { name: "Heaven", aliases: &[], color: Some(0xe6d4a5), rare: false, duration_s: Some(240) },
    BiomeInfo { name: "Null", aliases: &[], color: Some(0x000000), rare: false, duration_s: Some(99) },
    BiomeInfo { name: "Corruption", aliases: &[], color: Some(0x9042ff), rare: false, duration_s: Some(650) },
    BiomeInfo { name: "Lost Forest", aliases: &[], color: Some(0x27f55e), rare: false, duration_s: Some(450) },
    BiomeInfo { name: "Aurora", aliases: &[], color: Some(0x1cade0), rare: false, duration_s: Some(300) },
    BiomeInfo { name: "Glitched", aliases: &[], color: Some(0x65ff65), rare: true, duration_s: Some(164) },
    BiomeInfo { name: "Dreamspace", aliases: &[], color: Some(0xff7dff), rare: true, duration_s: Some(192) },
    BiomeInfo { name: "Cyberspace", aliases: &[], color: Some(0x1d59ea), rare: true, duration_s: Some(720) },
    BiomeInfo { name: "Singularity", aliases: &[], color: Some(0xaa662a), rare: true, duration_s: Some(1200) },
    BiomeInfo {
        name: "The Radiant Forest",
        aliases: &["Radiant Forest"],
        color: Some(0x8a48a8),
        rare: true,
        duration_s: Some(900),
    },
    BiomeInfo { name: "Pumpkin Moon", aliases: &[], color: Some(0xd55f09), rare: false, duration_s: None },
    BiomeInfo { name: "Graveyard", aliases: &[], color: Some(0x454545), rare: false, duration_s: None },
    BiomeInfo { name: "Blood Rain", aliases: &[], color: Some(0xe73e40), rare: false, duration_s: Some(600) },
    BiomeInfo { name: "Blazing Sun", aliases: &[], color: Some(0xffe389), rare: false, duration_s: None },
    BiomeInfo { name: "Incinerator", aliases: &[], color: Some(0xd3593b), rare: false, duration_s: Some(200) },
    BiomeInfo { name: "Eggland", aliases: &[], color: None, rare: false, duration_s: None },
];

/// Default rare-biome list (pings @everyone; Limbo mode exits on these).
pub const DEFAULT_RARE: &[&str] = &["Glitched", "Dreamspace", "Cyberspace", "Singularity", "The Radiant Forest"];

fn key(s: &str) -> String {
    crate::util::norm_key(s)
}

/// Look up a biome by RPC hover text or any alias (case/space-insensitive).
pub fn lookup(raw: &str) -> Option<&'static BiomeInfo> {
    let k = key(raw);
    if k.is_empty() {
        return None;
    }
    BIOMES.iter().find(|b| key(b.name) == k || b.aliases.iter().any(|a| key(a) == k))
}

/// Canonical display name for a raw biome string. Unknown biomes are title-cased.
pub fn canonical_name(raw: &str) -> String {
    if let Some(b) = lookup(raw) {
        return b.name.to_string();
    }
    title_case(raw.trim())
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Limbo is a separate dimension, not a biome, although the wiki lists it as one: the island's
/// biome carries on while the character is in there.
pub fn is_limbo(name: &str) -> bool {
    matches!(key(name).as_str(), "limbo" | "thelimbo")
}

/// Same biome? (case/space-insensitive, alias-aware).
pub fn same_biome(a: &str, b: &str) -> bool {
    canonical_name(a) == canonical_name(b)
}

/// Embed color for a biome (None = let Discord use its default).
pub fn color_of(name: &str) -> Option<u32> {
    match lookup(name) {
        Some(b) => b.color,
        None => Some(FALLBACK_COLOR),
    }
}

/// Default icon URL (`biomes/<NAME IN CAPS>.png`, spaces as %20), before the existence check.
pub fn default_icon_url(name: &str) -> String {
    let canonical = canonical_name(name);
    format!("{ICON_BASE_URL}biomes/{}.png", canonical.to_uppercase().replace(' ', "%20"))
}

static ICON_OK: OnceLock<RwLock<HashMap<String, bool>>> = OnceLock::new();

fn icon_cache() -> &'static RwLock<HashMap<String, bool>> {
    ICON_OK.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Record whether a biome's default icon exists (filled by a startup HEAD check).
pub fn set_icon_exists(name: &str, exists: bool) {
    icon_cache().write().insert(canonical_name(name), exists);
}

/// Icon URL to use in embeds: the default URL unless the startup check found it missing.
pub fn icon_url(name: &str) -> String {
    let canonical = canonical_name(name);
    match icon_cache().read().get(&canonical) {
        Some(false) => UNKNOWN_ICON_URL.to_string(),
        _ => default_icon_url(&canonical),
    }
}

/// HEAD-check every known biome icon (blocking; run on a background thread at startup).
/// Network errors leave the default URL in place.
pub fn verify_icons(client: &reqwest::blocking::Client) {
    for b in BIOMES {
        let url = default_icon_url(b.name);
        match client.head(&url).timeout(std::time::Duration::from_secs(5)).send() {
            Ok(resp) => set_icon_exists(b.name, resp.status() != reqwest::StatusCode::NOT_FOUND),
            Err(e) => tracing::debug!("icon check failed for {}: {e}", b.name),
        }
    }
}

pub fn is_default_rare(name: &str) -> bool {
    DEFAULT_RARE.iter().any(|r| same_biome(r, name))
}

/// All biome display names (for GUI pickers).
pub fn all_names() -> Vec<&'static str> {
    BIOMES.iter().map(|b| b.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_rpc_names() {
        assert_eq!(canonical_name("SAND STORM"), "Sand Storm");
        assert_eq!(canonical_name("Sandstorm"), "Sand Storm");
        assert_eq!(canonical_name("LOST FOREST"), "Lost Forest");
        assert_eq!(canonical_name("THE RADIANT FOREST"), "The Radiant Forest");
        assert_eq!(canonical_name("RADIANT FOREST"), "The Radiant Forest");
        assert_eq!(canonical_name("PUMPKIN MOON"), "Pumpkin Moon");
        assert_eq!(canonical_name("SOME NEW BIOME"), "Some New Biome");
        assert!(lookup("GLITCHED").unwrap().rare);
        assert!(same_biome("glitched", "GLITCHED"));
    }

    #[test]
    fn limbo_is_not_a_biome() {
        assert!(!all_names().iter().any(|n| is_limbo(n)));
        assert!(lookup("Limbo").is_none() && lookup("The Limbo").is_none());
        assert!(is_limbo("LIMBO") && is_limbo("The Limbo") && !is_limbo("Normal") && !is_limbo(""));
    }

    #[test]
    fn icons_and_colors() {
        assert_eq!(default_icon_url("SAND STORM"), "https://keylens-website.web.app/biomes/SAND%20STORM.png");
        assert_eq!(color_of("WINDY"), Some(0x91f7ff));
        assert_eq!(color_of("Brand New"), Some(FALLBACK_COLOR));
        assert_eq!(color_of("NORMAL"), None);
    }
}
