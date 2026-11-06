//! Quest Board quest types (patterns adapted from EndSol `mixin_quest_board.py`).
//! Names come from OCR, so patterns tolerate common OCR damage.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// What the macro does with a quest of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum QuestAction {
    #[default]
    Accept,
    Dismiss,
}

/// How a quest gets completed once accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestHandler {
    /// Completes through normal play (rolling, playtime, biomes).
    Passive,
    /// Needs fishing.
    Fishing,
    /// Offer a biome item at the Grail of Resonance while that biome is active.
    Resonance,
    /// Deliver items to an NPC.
    Delivery,
    /// Cannot be automated (kill players, story/NPC visits).
    Never,
}

#[derive(Debug)]
pub struct QuestType {
    pub id: &'static str,
    pub label: &'static str,
    pub patterns: &'static [&'static str],
    pub handler: QuestHandler,
    pub default_action: QuestAction,
}

pub const QUEST_TYPES: &[QuestType] = &[
    QuestType {
        id: "player_hunt",
        label: "Player Hunt (kill players)",
        patterns: &[r"\bplayer\s*hunt\b", r"\bkill\s*\d+\s*players?\b"],
        handler: QuestHandler::Never,
        default_action: QuestAction::Dismiss,
    },
    QuestType {
        id: "meditation",
        label: "Meditation I/II (play time)",
        patterns: &[r"\bmeditation\b", r"\bplay\s+the\s+game\s+for\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "basic_hunt",
        label: "Basic Hunt",
        patterns: &[r"\bbasic\s*hunt\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "epic_hunt",
        label: "Epic Hunt",
        patterns: &[r"\bepic\s*hunt\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "unique_hunt",
        label: "Unique Hunt",
        patterns: &[r"\bunique\s*hunt\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "legendary_hunt",
        label: "Legendary Hunt",
        patterns: &[r"\blegendary\s*hunt\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "mythic_hunt",
        label: "Mythic Hunt",
        patterns: &[r"\bmythic\s*hunt\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "breakthrough",
        label: "Biome Breakthrough",
        patterns: &[r"\bbreak\s*through\b", r"\bbreakth\w*", r"\bbrea?[a-z0-9<>|!.\[\]()_\-]{0,4}through\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "fishing",
        label: "Fishing (River Angler / Minnow Rookie / Deep-Sea Hunter / Legendary Fisher)",
        patterns: &[
            r"\bcatch\s*\d+\b",
            r"\briver\s*angler\b",
            r"\bminnow\s*rookie\b",
            r"\bdeep[\s\-]?sea\s*hunter\b",
            r"\blegendary\s*fisher\b",
        ],
        handler: QuestHandler::Fishing,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "resonance",
        label: "Resonance of X (Grail offering)",
        patterns: &[r"\bresonance\s*of\b"],
        handler: QuestHandler::Resonance,
        default_action: QuestAction::Dismiss,
    },
    QuestType {
        id: "delivery",
        label: "Delivery I-V (give items to an NPC)",
        patterns: &[r"\bdelivery\b"],
        handler: QuestHandler::Delivery,
        default_action: QuestAction::Dismiss,
    },
    QuestType {
        id: "lucky_clover",
        label: "A symbol of luck (collect Lucky Clovers)",
        patterns: &[r"\bsymbol\s*of\s*luck\b", r"\blucky\s*clover\b"],
        handler: QuestHandler::Passive,
        default_action: QuestAction::Dismiss,
    },
    QuestType {
        id: "npc_visit",
        label: "NPC / location visits (Finding a person, Hidden cave...)",
        patterns: &[
            r"\bfinding\s*a\s*person\b",
            r"\bto\s*the\s*temple\b",
            r"\bhidden\s*cave\b",
            r"\brumors?\s*about\s*a\s*witch\b",
        ],
        handler: QuestHandler::Never,
        default_action: QuestAction::Dismiss,
    },
    QuestType {
        id: "tutorial",
        label: "Tutorial / first-time quests",
        patterns: &[
            r"\btutorial\b",
            r"\byour\s*(first|second)\b",
            r"\byou.?re\s*rollin\b",
            r"\brare\s*auras\b",
            r"\bpotion\s*craft\b",
            r"\baura\s*filters\b",
            r"\brolling\s*in\s*the\s*deep\b",
        ],
        handler: QuestHandler::Never,
        default_action: QuestAction::Dismiss,
    },
];

/// Fallback for names that match nothing.
pub const UNKNOWN: QuestType = QuestType {
    id: "unknown",
    label: "Unrecognized quest",
    patterns: &[],
    handler: QuestHandler::Never,
    default_action: QuestAction::Dismiss,
};

fn compiled() -> &'static Vec<(usize, Vec<Regex>)> {
    static C: OnceLock<Vec<(usize, Vec<Regex>)>> = OnceLock::new();
    C.get_or_init(|| {
        QUEST_TYPES
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let res = q.patterns.iter().filter_map(|p| Regex::new(&format!("(?i){p}")).ok()).collect();
                (i, res)
            })
            .collect()
    })
}

/// Classify an OCR'd quest name (whitespace is collapsed first).
pub fn classify(name: &str) -> &'static QuestType {
    let text = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    for (i, res) in compiled() {
        if res.iter().any(|r| r.is_match(&text)) {
            return &QUEST_TYPES[*i];
        }
    }
    &UNKNOWN
}

/// Roman-numeral tier from a quest name ("Delivery IV" -> "IV").
pub fn tier(name: &str) -> Option<String> {
    let last = name.split_whitespace().last()?.trim_matches(|c: char| !c.is_alphanumeric());
    let up = last.to_uppercase();
    match up.as_str() {
        "I" | "II" | "III" | "IV" | "V" | "1" | "2" | "3" | "4" | "5" => Some(up),
        _ => None,
    }
}

/// The biome a "<Biome> Breakthrough" / "Resonance of X" quest refers to.
pub fn quest_biome(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    const RESONANCE: &[(&str, &str)] = &[
        ("wind", "Windy"),
        ("frost", "Snowy"),
        ("sea", "Rainy"),
        ("sand", "Sand Storm"),
        ("flame", "Hell"),
        ("star", "Starfall"),
        ("corruption", "Corruption"),
        ("darkness", "Null"),
    ];
    if let Some(idx) = lower.find("resonance of") {
        let rest = &lower[idx + "resonance of".len()..];
        for (word, biome) in RESONANCE {
            if rest.contains(word) {
                return Some((*biome).to_string());
            }
        }
    }
    for b in crate::data::biomes::BIOMES {
        let k = b.name.to_lowercase().replace(' ', "");
        if lower.replace(' ', "").contains(&k) && lower.contains("break") {
            return Some(b.name.to_string());
        }
    }
    None
}

/// The item offered for a Resonance quest's biome.
pub fn resonance_item(biome: &str) -> Option<&'static str> {
    Some(match crate::data::biomes::canonical_name(biome).as_str() {
        "Windy" => "Wind Essence",
        "Snowy" => "Icicle",
        "Rainy" => "Rainy Bottle",
        "Sand Storm" => "Hour Glass",
        "Hell" => "Eternal Flame",
        "Starfall" => "Piece of Star",
        "Corruption" => "Curruptaine",
        "Null" => "NULL?",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_names() {
        assert_eq!(classify("Player Hunt #2").id, "player_hunt");
        assert_eq!(classify("Meditation II").id, "meditation");
        assert_eq!(classify("Windy\nBreakthrough").id, "breakthrough");
        assert_eq!(classify("Snowy Breol<through").id, "breakthrough");
        assert_eq!(classify("River Angler").id, "fishing");
        assert_eq!(classify("Delivery IV").id, "delivery");
        assert_eq!(classify("Resonance of Wind").id, "resonance");
        assert_eq!(classify("Legendary Hunt").id, "legendary_hunt");
        assert_eq!(classify("Legendary Fisher").id, "fishing");
        assert_eq!(classify("???").id, "unknown");
    }

    #[test]
    fn tiers_and_biomes() {
        assert_eq!(tier("Delivery IV").as_deref(), Some("IV"));
        assert_eq!(tier("Basic Hunt"), None);
        assert_eq!(quest_biome("Resonance of Frost").as_deref(), Some("Snowy"));
        assert_eq!(quest_biome("SandStorm Breakthrough").as_deref(), Some("Sand Storm"));
        assert_eq!(resonance_item("Hell"), Some("Eternal Flame"));
    }
}
