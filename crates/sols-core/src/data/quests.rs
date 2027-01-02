//! Quest Board quest types (patterns adapted from EndSol `mixin_quest_board.py`).
//! Names come from OCR, so patterns tolerate common OCR damage.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::game_text::fix_k;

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
    /// Talk to Jester, which every visit to him does.
    Jester,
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
        id: "find_jester",
        label: "Finding a person (talk to Jester)",
        patterns: &[r"\bfinding\s*[ao]\s*person\b"],
        handler: QuestHandler::Jester,
        default_action: QuestAction::Accept,
    },
    QuestType {
        id: "npc_visit",
        label: "NPC / location visits (Hidden cave, To the temple...)",
        patterns: &[r"\bto\s*the\s*temple\b", r"\bhidden\s*cave\b", r"\brumors?\s*about\s*a\s*witch\b"],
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
    let text = fix_k(name).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    for (i, res) in compiled() {
        if res.iter().any(|r| r.is_match(&text)) {
            return &QUEST_TYPES[*i];
        }
    }
    &UNKNOWN
}

/// Lowercase letters/digits only ("Hell Breol<through" -> "hellbreokthrough").
fn compact(s: &str) -> String {
    fix_k(s).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Board quest names the macro knows, used to snap OCR-damaged names back to the real one.
/// Player Hunt / NPC / tutorial names vary or aren't listed; those keep their OCR text.
pub fn known_names() -> &'static Vec<String> {
    static N: OnceLock<Vec<String>> = OnceLock::new();
    N.get_or_init(|| {
        let mut v: Vec<String> = [
            "Basic Hunt",
            "Epic Hunt",
            "Unique Hunt",
            "Legendary Hunt",
            "Mythic Hunt",
            "Meditation I",
            "Meditation II",
            "River Angler",
            "Minnow Rookie",
            "Deep-Sea Hunter",
            "Legendary Fisher",
            "Delivery I",
            "Delivery II",
            "Delivery III",
            "Delivery IV",
            "Delivery V",
            "A symbol of luck #1",
            "A symbol of luck #2",
            "Finding a person",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for w in ["Wind", "Frost", "Sea", "Sand", "Flame", "Star", "Corruption", "Darkness"] {
            v.push(format!("Resonance of {w}"));
        }
        for b in crate::data::biomes::BIOMES {
            if b.name != "Normal" {
                v.push(format!("{} Breakthrough", b.name));
            }
        }
        v
    })
}

/// The real quest name for an OCR read, when it is clearly one known name
/// ("Hell Breol<through" -> "Hell Breakthrough"). `None` when nothing is close enough or two
/// names are equally close (e.g. "Meditation Il": I or II?), so the caller keeps the raw text.
pub fn canonical_name(ocr: &str) -> Option<&'static str> {
    const MIN_SCORE: f64 = 0.8;
    const MIN_MARGIN: f64 = 0.05;
    let text = compact(ocr);
    if text.is_empty() {
        return None;
    }
    let (mut best, mut best_score, mut second) = (None, 0.0f64, 0.0f64);
    for name in known_names() {
        let s = strsim::normalized_levenshtein(&text, &compact(name));
        if s > best_score {
            second = best_score;
            best_score = s;
            best = Some(name.as_str());
        } else if s > second {
            second = s;
        }
    }
    if best_score >= 0.999 || (best_score >= MIN_SCORE && best_score - second >= MIN_MARGIN) {
        return best;
    }
    // A message such as "Potion Auto Added" lies over the title. OCR often reads the game's "a" as "o".
    let blurred = |s: &str| compact(s).replace('a', "o");
    let text = blurred(text.as_str());
    known_names()
        .iter()
        .filter(|n| text.len() >= blurred(n).len() + 8 && text.contains(&blurred(n)))
        .max_by_key(|n| n.len())
        .map(String::as_str)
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
    // Use the classifier (not a plain "break" check) so OCR-damaged names like
    // "Hell Breol<through" still give their biome.
    if classify(name).id != "breakthrough" {
        return None;
    }
    for b in crate::data::biomes::BIOMES {
        let k = b.name.to_lowercase().replace(' ', "");
        if lower.replace(' ', "").contains(&k) {
            return Some(b.name.to_string());
        }
    }
    None
}

/// What the Grail of Resonance takes in each biome (biome, item).
pub const GRAIL_ITEMS: &[(&str, &str)] = &[
    ("Windy", "Wind Essence"),
    ("Snowy", "Icicle"),
    ("Rainy", "Rainy Bottle"),
    ("Sand Storm", "Hour Glass"),
    ("Hell", "Eternal Flame"),
    ("Starfall", "Piece of Star"),
    ("Heaven", "Feather Vial"),
    ("Corruption", "Curruptaine"),
    ("Null", "NULL?"),
];

/// The item offered at the Grail during a biome.
pub fn resonance_item(biome: &str) -> Option<&'static str> {
    GRAIL_ITEMS.iter().find(|(b, _)| crate::data::biomes::same_biome(b, biome)).map(|(_, item)| *item)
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

    /// Names from 13 days of logs that weren't recognized.
    #[test]
    fn names_from_the_live_logs() {
        for (read, name, id) in [
            ("Finding o person", "Finding a person", "find_jester"),
            ("A symbol of lucl< #2", "A symbol of luck #2", "lucky_clover"),
            ("A symbol of luck #1", "A symbol of luck #1", "lucky_clover"),
            ("Gond5torm Breol<through", "Sand Storm Breakthrough", "breakthrough"),
            ("nurrq Alito Added A symbol of lucl< #2 wus outornutict111V added", "A symbol of luck #2", "lucky_clover"),
            ("Aljrn Alito Arlrlerl Finding o person", "Finding a person", "find_jester"),
        ] {
            assert_eq!(canonical_name(read), Some(name));
            assert_eq!(classify(read).id, id);
            assert_eq!(classify(name).id, id);
        }
        assert_eq!(canonical_name("A symbol"), None);
        assert_eq!(classify("Rumors about a witch").id, "npc_visit");
    }

    #[test]
    fn tiers_and_biomes() {
        assert_eq!(tier("Delivery IV").as_deref(), Some("IV"));
        assert_eq!(tier("Basic Hunt"), None);
        assert_eq!(quest_biome("Resonance of Frost").as_deref(), Some("Snowy"));
        assert_eq!(quest_biome("SandStorm Breakthrough").as_deref(), Some("Sand Storm"));
        assert_eq!(resonance_item("Hell"), Some("Eternal Flame"));
        assert_eq!(quest_biome("Hell Breol<through").as_deref(), Some("Hell"));
    }

    #[test]
    fn canonical_names() {
        assert_eq!(canonical_name("Hell Breol<through"), Some("Hell Breakthrough"));
        assert_eq!(canonical_name("Snowy Breol<through"), Some("Snowy Breakthrough"));
        assert_eq!(canonical_name("Hell\nBreakthrough"), Some("Hell Breakthrough"));
        assert_eq!(canonical_name("Rlver Angler"), Some("River Angler"));
        assert_eq!(canonical_name("Meditation II"), Some("Meditation II"));
        assert_eq!(canonical_name("Meditation I"), Some("Meditation I"));
        assert_eq!(canonical_name("Delivery IV"), Some("Delivery IV"));
        // Ambiguous between I and II: keep the raw OCR text.
        assert_eq!(canonical_name("Meditation Il"), None);
        assert_eq!(canonical_name("Player Hunt #2"), None);
        assert_eq!(canonical_name("???"), None);
        assert_eq!(canonical_name(""), None);
    }
}
