//! Daily quest types (the 3 quests in the left-menu Quests window) and what the macro does
//! about each. Quest text comes from OCR, so patterns tolerate spacing/OCR damage.
//!
//! List from the in-game quests as of 2026 (Roll N times, Play in <biome>, Play N minutes,
//! Roll <aura>, Craft <potion>, Complete obby N times, Use/Collect N <potion>, Catch N fish,
//! and the bonus "Complete all daily quests").

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::game_text::{digit, fix_k};

/// What to do with a daily quest of a given type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DailyAction {
    /// Keep it; the macro works on it when it can (passive ones finish through normal play).
    #[default]
    Do,
    /// Reroll it while a free reroll is left; otherwise leave it undone. Never pays Robux.
    Reroll,
    /// Leave it alone (no work, no reroll).
    Skip,
}

/// The work a daily quest needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DailyWork {
    /// Completes through normal play (rolling, playtime, biomes, aura luck, the bonus quest).
    Passive,
    /// Use `amount` of `item` from the inventory.
    UseItem { item: String, amount: u32 },
    /// Craft one `potion` at Stella's cauldron.
    Craft { potion: String },
    /// Catch `count` fish.
    Fish { count: u32 },
    /// Run the recorded 'obby' path `count` times.
    Obby { count: u32 },
    /// The macro can't do it (unknown text, unknown item/potion).
    Impossible,
}

#[derive(Debug)]
pub struct DailyType {
    pub id: &'static str,
    pub label: &'static str,
    pub patterns: &'static [&'static str],
    pub default_action: DailyAction,
    /// The macro can complete it (passively or with a helper).
    pub doable: bool,
}

pub const DAILY_TYPES: &[DailyType] = &[
    DailyType {
        id: "bonus",
        label: "Complete all daily quests (bonus)",
        patterns: &[r"\bcomplete\s*all\b", r"\bgood\s*job\s*today\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "fishing",
        label: "Catch N fish",
        patterns: &[r"\bcatch\s*\d+\s*fish", r"\bfish(es|ing)?\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "obby",
        label: "Complete the obby N times (needs the 'obby' path)",
        patterns: &[r"\bobby\b", r"\bobbies\b", r"\bparkour\b"],
        default_action: DailyAction::Reroll,
        doable: true,
    },
    DailyType {
        id: "craft",
        label: "Craft a potion (Fortune II, Haste I...)",
        patterns: &[r"\bcraft\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "use_potion",
        label: "Use N Lucky / Speed Potions",
        patterns: &[r"\buse\s*\d+"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "collect",
        label: "Collect N potions (auto-collect: VIP+ or Item Collector)",
        patterns: &[r"\bcollect\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "playtime",
        label: "Play N minutes",
        patterns: &[r"\bplay\s*(for\s*)?\d+\s*min", r"\b\d+\s*minutes?\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "biome",
        label: "Play in a biome (Windy, Null, Hell...)",
        patterns: &[r"\bbiome\b", r"\bplay\s*(in|during)\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "roll",
        label: "Roll N times",
        patterns: &[r"\broll\s*[\d,.]+\s*times?\b"],
        default_action: DailyAction::Do,
        doable: true,
    },
    DailyType {
        id: "aura",
        label: "Roll a specific aura (Glock, Undead...)",
        patterns: &[r"\broll\s+[a-z]"],
        default_action: DailyAction::Reroll,
        doable: true,
    },
];

pub const UNKNOWN: DailyType = DailyType {
    id: "unknown",
    label: "Unrecognized quest",
    patterns: &[],
    default_action: DailyAction::Skip,
    doable: false,
};

fn compiled() -> &'static Vec<Vec<Regex>> {
    static C: OnceLock<Vec<Vec<Regex>>> = OnceLock::new();
    C.get_or_init(|| {
        DAILY_TYPES
            .iter()
            .map(|t| t.patterns.iter().filter_map(|p| Regex::new(&format!("(?i){p}")).ok()).collect())
            .collect()
    })
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Classify OCR'd daily quest text.
pub fn classify(text: &str) -> &'static DailyType {
    let t = squash(text).to_lowercase();
    if t.is_empty() {
        return &UNKNOWN;
    }
    for (i, res) in compiled().iter().enumerate() {
        if res.iter().any(|r| r.is_match(&t)) {
            return &DAILY_TYPES[i];
        }
    }
    &UNKNOWN
}

/// First number in the text ("Roll 1,000 times" -> 1000). Progress text like "3/5" is ignored
/// by taking the number right after the quest verb when there is one.
fn number_after(text: &str, verb: &str) -> Option<u32> {
    let re = Regex::new(&format!(r"(?i)\b{verb}\s*([\d,.]+)")).ok()?;
    let digits: String = re.captures(text)?.get(1)?.as_str().chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| *n > 0)
}

/// "Complete obby 3 times" -> 3. The last word is often cut off ("3 tin-").
fn times(text: &str) -> Option<u32> {
    let re = Regex::new(r"(?i)(\d+)\s*(?:times?\b|ti\S{0,3}$)").ok()?;
    re.captures(text)?.get(1)?.as_str().parse().ok().filter(|n| *n > 0)
}

fn progress_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)\s*/\s*(\d+)").expect("progress regex"))
}

/// Progress text under a quest ("0/5" -> (0, 5)); the last "a/b" in the text.
pub fn progress(text: &str) -> Option<(u32, u32)> {
    let c = progress_re().captures_iter(text).last()?;
    let (cur, total) = (c.get(1)?.as_str().parse().ok()?, c.get(2)?.as_str().parse().ok()?);
    (total > 0).then_some((cur, total))
}

/// The quest shows as finished ("5/5").
pub fn is_complete(text: &str) -> bool {
    progress(text).is_some_and(|(cur, total)| cur >= total)
}

/// The quest text without its progress numbers, so "Use 5 Speed Potion 0/5" and
/// "Use 5 Speed Potion 2/5" count as the same quest.
pub fn quest_key(text: &str) -> String {
    squash(&progress_re().replace_all(text, " "))
}

/// Words daily quests are made of. With the potion and biome names they make up the vocabulary
/// [`fix_font`] checks repaired words against.
const QUEST_WORDS: &[&str] = &[
    "all", "and", "aura", "auras", "biome", "catch", "collect", "complete", "craft", "daily", "during", "fish", "for",
    "good", "in", "job", "lucky", "minutes", "obby", "parkour", "play", "potion", "potions", "quest", "quests", "roll",
    "speed", "times", "today", "use",
];

fn letters(word: &str) -> String {
    word.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect()
}

fn vocabulary() -> &'static HashSet<String> {
    static V: OnceLock<HashSet<String>> = OnceLock::new();
    V.get_or_init(|| {
        let biomes =
            crate::data::biomes::BIOMES.iter().flat_map(|b| std::iter::once(b.name).chain(b.aliases.iter().copied()));
        QUEST_WORDS
            .iter()
            .copied()
            .chain(crate::data::recipes::STELLA_CRAFTABLES.iter().copied())
            .chain(biomes)
            .flat_map(str::split_whitespace)
            .map(letters)
            .filter(|w| !w.is_empty())
            .collect()
    })
}

/// `word` with the a's the quest font turned into o's put back, if exactly that makes it a
/// known word ("Croft" -> "Craft", "Hoste" -> "Haste"). Case and punctuation are kept.
fn fix_word(word: &str) -> Option<String> {
    let core = letters(word);
    let vocab = vocabulary();
    if core.chars().count() < 2 || vocab.contains(&core) {
        return None;
    }
    let os: Vec<usize> = core.chars().enumerate().filter(|(_, c)| *c == 'o').map(|(i, _)| i).collect();
    if os.is_empty() || os.len() > 8 {
        return None;
    }
    let mut found: Option<u32> = None;
    for mask in 1u32..(1 << os.len()) {
        let cand: String = core
            .chars()
            .enumerate()
            .map(|(i, c)| match os.iter().position(|&o| o == i) {
                Some(bit) if mask & (1 << bit) != 0 => 'a',
                _ => c,
            })
            .collect();
        if vocab.contains(&cand) {
            if found.is_some() {
                return None; // ambiguous: leave it as read
            }
            found = Some(mask);
        }
    }
    let mask = found?;
    let mut letter = 0;
    Some(
        word.chars()
            .map(|c| {
                if !c.is_alphabetic() {
                    return c;
                }
                let i = letter;
                letter += 1;
                match os.iter().position(|&o| o == i) {
                    Some(bit) if mask & (1 << bit) != 0 => {
                        if c.is_uppercase() {
                            'A'
                        } else {
                            'a'
                        }
                    }
                    _ => c,
                }
            })
            .collect(),
    )
}

/// "LuckY" -> "Lucky", when it's a word that quests use.
fn fix_case(word: &str) -> String {
    let Some(at) = word.find(char::is_alphabetic) else { return word.to_string() };
    let split = at + word[at..].chars().next().map_or(0, char::len_utf8);
    let (start, rest) = word.split_at(split);
    let mixed = rest.chars().any(char::is_uppercase) && rest.chars().any(char::is_lowercase);
    if mixed && vocabulary().contains(&letters(word)) { format!("{start}{}", rest.to_lowercase()) } else { word.into() }
}

/// The number that `word` stands for, if all of it can be one ("IO" -> "10", "I,ooo" -> "1,000"). The font's
/// zero also reads as an n ("ano" is 300).
fn fix_number(word: &str) -> Option<String> {
    if vocabulary().contains(&letters(word)) || !word.contains(char::is_alphanumeric) {
        return None;
    }
    let digit = |c| match c {
        ',' | '.' => Some(c),
        'n' => Some('0'),
        c => digit(c),
    };
    word.chars().map(digit).collect()
}

/// Turn letters into digits where a number has to be: after "use", "catch" and "collect", and before "times" and
/// "minutes". (Not simply after "roll": an aura may follow.)
fn fix_numbers(words: &mut [String]) {
    for i in 1..words.len() {
        let after = matches!(words[i - 1].to_lowercase().as_str(), "use" | "catch" | "collect");
        // Cut off at the edge: "tin-", "tiff".
        let before =
            words.get(i + 1).map(|w| w.to_lowercase()).is_some_and(|w| w.starts_with("ti") || w.starts_with("min"));
        if (after || before)
            && let Some(number) = fix_number(&words[i])
        {
            words[i] = number;
        }
    }
}

/// The game's quest font draws a lowercase "a" like an "o", so OCR reads "Craft Haste Potion I"
/// as "Croft Hoste Potion I" and "Play in Windy Biome" as "Ploy in Windy Biome". Put the a's
/// back in words that only make sense with them, and repair "I<" (k) and the digits that come out as letters.
/// Everything else stays as read.
pub fn fix_font(text: &str) -> String {
    fix_k(text)
        .lines()
        .map(|line| {
            let mut words: Vec<String> =
                line.split_whitespace().map(|w| fix_case(&fix_word(w).unwrap_or_else(|| w.to_string()))).collect();
            fix_numbers(&mut words);
            words.join(" ")
        })
        .collect::<Vec<_>>()
        .join(
            "
",
        )
}

/// Split the OCR of one quest row into its title (first line, font-fixed, without progress
/// numbers, see [`title`]) and its progress ("0/5" under the title) when that could be read. The progress text
/// is tiny and often comes out as junk ("07Æ"), so it never becomes part of the title.
pub fn split_row(raw: &str) -> (String, Option<(u32, u32)>) {
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let title = lines.next().map(title).unwrap_or_default();
    (title, progress(raw))
}

/// What a quest is called in the macro, from the OCR of its title.
pub fn title(line: &str) -> String {
    quest_key(&fix_font(line))
}

/// What's still to do of `amount` when the game counts `done` already ("7/10").
pub fn left(amount: u32, done: Option<(u32, u32)>) -> u32 {
    match done {
        // Another total means that the small text was misread.
        Some((done, total)) if total == amount => amount.saturating_sub(done),
        _ => amount,
    }
}

/// "Lucky Potions" / "lucky potion" -> "Lucky Potion".
fn potion_item(text: &str) -> Option<String> {
    let t = text.to_lowercase();
    for (word, item) in [("lucky", "Lucky Potion"), ("speed", "Speed Potion")] {
        if t.contains(word) {
            return Some(item.to_string());
        }
    }
    None
}

/// Snap OCR'd craft text to a Stella craftable ("Craft Fortune Potion Il" -> "Fortune Potion II").
/// `None` when nothing is clearly closest.
pub fn craft_target(text: &str) -> Option<&'static str> {
    let lower = squash(text).to_lowercase();
    let idx = lower.find("craft")?;
    // The name is the words after "craft", up to the progress/reward text ("0/1", "x2"...).
    // Roman numerals often come out of OCR as "Il" / "l1" / "|": read those as I's.
    let mut rest = String::new();
    for word in lower[idx + 5..].split_whitespace() {
        let w: String = word.chars().filter(|c| c.is_alphanumeric() || *c == '|').collect();
        if w.is_empty() {
            continue;
        }
        // ...but "1/1" progress text (all digits) is not a numeral.
        if w.chars().all(|c| matches!(c, 'i' | 'l' | '1' | '|')) && !w.chars().all(|c| c.is_ascii_digit()) {
            rest.push_str(&"i".repeat(w.chars().count()));
        } else if w.chars().all(char::is_alphabetic) {
            rest.push_str(&w);
        } else {
            break;
        }
    }
    if rest.is_empty() {
        return None;
    }
    let (mut best, mut best_s, mut second) = (None, 0.0f64, 0.0f64);
    for name in crate::data::recipes::STELLA_CRAFTABLES {
        let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        let s = strsim::normalized_levenshtein(&rest, &n);
        if s > best_s {
            second = best_s;
            best_s = s;
            best = Some(*name);
        } else if s > second {
            second = s;
        }
    }
    (best_s >= 0.999 || (best_s >= 0.8 && best_s - second >= 0.05)).then_some(best?)
}

/// What a quest needs, from its type and text.
pub fn work_for(text: &str) -> DailyWork {
    let t = squash(text);
    match classify(&t).id {
        // Collect quests finish through auto-collection (VIP+ or the Item Collector).
        "bonus" | "roll" | "playtime" | "biome" | "aura" | "collect" => DailyWork::Passive,
        "obby" => DailyWork::Obby { count: times(&t).unwrap_or(1) },
        "fishing" => DailyWork::Fish { count: number_after(&t, "catch").unwrap_or(1) },
        "craft" => match craft_target(&t) {
            Some(p) => DailyWork::Craft { potion: p.to_string() },
            None => DailyWork::Impossible,
        },
        "use_potion" => match (potion_item(&t), number_after(&t, "use")) {
            (Some(item), Some(amount)) => DailyWork::UseItem { item, amount },
            _ => DailyWork::Impossible,
        },
        _ => DailyWork::Impossible,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_back_the_as_the_font_draws_as_os() {
        // Real OCR of the user's Daily Quests window (2026-11-07).
        assert_eq!(fix_font("Croft Hoste Potion I"), "Craft Haste Potion I");
        assert_eq!(fix_font("Ploy in Windy Biome"), "Play in Windy Biome");
        assert_eq!(fix_font("use 5 Speed Potion"), "use 5 Speed Potion");
        assert_eq!(fix_font("Roiny Biome, Sond Storm"), "Rainy Biome, Sand Storm");
        assert_eq!(fix_font("Croft Dork Light Lontern"), "Craft Dark Light Lantern");
        // Real o's and unknown words stay as they are.
        assert_eq!(fix_font("Godly Potion (Poseidon) to on 07Æ"), "Godly Potion (Poseidon) to on 07Æ");
        assert_eq!(classify(&fix_font("Croft Hoste Potion I")).id, "craft");
        assert_eq!(work_for(&fix_font("Croft Hoste Potion I")), DailyWork::Craft { potion: "Haste Potion I".into() });
    }

    /// Every kind of misread text from 13 days of logs.
    #[test]
    fn numbers_and_ks_from_the_live_logs() {
        for (read, means, id) in [
            ("use IO LucI<Y Potion", "use 10 Lucky Potion", "use_potion"),
            ("use 10 LucI<Y Potion", "use 10 Lucky Potion", "use_potion"),
            ("Collect IO Lucl<Y Potions", "Collect 10 Lucky Potions", "collect"),
            ("Roll ano times", "Roll 300 times", "roll"),
            ("Roll Glocl< 2 times", "Roll Glock 2 times", "aura"),
            ("Ploy Gol's RNG for IO minutes", "Play Gol's RNG for 10 minutes", "playtime"),
            ("Play Gol's RNG for ao minutes", "Play Gol's RNG for 30 minutes", "playtime"),
            ("Play Gol's RNG for an minutes", "Play Gol's RNG for 30 minutes", "playtime"),
            ("Catch a fishes.", "Catch 3 fishes.", "fishing"),
            ("Roll I,ooo times", "Roll 1,000 times", "roll"),
        ] {
            assert_eq!(title(read), means);
            assert_eq!(classify(means).id, id, "{means}");
        }
        assert_eq!(
            work_for(&title("use IO LucI<Y Potion")),
            DailyWork::UseItem { item: "Lucky Potion".into(), amount: 10 }
        );
        assert_eq!(work_for(&title("Catch a fishes.")), DailyWork::Fish { count: 3 });
        let obby = |read| work_for(&title(read));
        assert_eq!(obby("Complete the obby for the Bosic Blessing a tin-"), DailyWork::Obby { count: 3 });
        assert_eq!(obby("Complete the obby for the Bosic Blessing 5 tiff"), DailyWork::Obby { count: 5 });
    }

    #[test]
    fn words_dont_become_numbers() {
        for text in ["Complete all daily quests", "Roll Solis", "Play in Hell Biome", "Craft Haste Potion I"] {
            assert_eq!(fix_font(text), text);
        }
        for name in crate::data::auras::db().entries().keys() {
            let text = format!("Roll {name} 2 times");
            assert_eq!(fix_numbers_in(&text), text);
        }
    }

    fn fix_numbers_in(text: &str) -> String {
        let mut words: Vec<String> = text.split(' ').map(String::from).collect();
        fix_numbers(&mut words);
        words.join(" ")
    }

    #[test]
    fn what_is_left() {
        assert_eq!(left(10, None), 10);
        assert_eq!(left(10, Some((7, 10))), 3);
        assert_eq!(left(10, Some((12, 10))), 0);
        // "7/10" read as "7/70".
        assert_eq!(left(10, Some((7, 70))), 10);
    }

    #[test]
    fn row_title_and_progress_are_kept_apart() {
        assert_eq!(split_row("Croft Hoste Potion I"), ("Craft Haste Potion I".into(), None));
        assert_eq!(
            split_row(
                "use 5 Speed Potion
07Æ"
            ),
            ("use 5 Speed Potion".into(), None)
        );
        assert_eq!(
            split_row(
                "use 5 Speed Potion
2/5"
            ),
            ("use 5 Speed Potion".into(), Some((2, 5)))
        );
        assert_eq!(split_row("Use 5 Speed Potion 5/5"), ("Use 5 Speed Potion".into(), Some((5, 5))));
        assert_eq!(
            split_row(
                "  
"
            ),
            (String::new(), None)
        );
    }

    #[test]
    fn classifies_known_quests() {
        for (text, id) in [
            ("Roll 300 times", "roll"),
            ("Roll 1,000 times", "roll"),
            ("Play in Windy Biome", "biome"),
            ("Play 30 minutes", "playtime"),
            ("Roll Glock 2 times", "aura"),
            ("Roll Undead", "aura"),
            ("Craft Fortune Potion II", "craft"),
            ("Complete obby 3 times", "obby"),
            ("Use 10 Lucky Potions", "use_potion"),
            ("Collect 5 Speed Potions", "collect"),
            ("Catch 3 fish", "fishing"),
            ("Good Job Today\nComplete all daily quests", "bonus"),
            ("", "unknown"),
            ("???", "unknown"),
        ] {
            assert_eq!(classify(text).id, id, "{text}");
        }
    }

    #[test]
    fn works_out_the_job() {
        assert_eq!(
            work_for("Use 10 Lucky Potions 3/10"),
            DailyWork::UseItem { item: "Lucky Potion".into(), amount: 10 }
        );
        assert_eq!(work_for("Use 5 Speed\nPotions"), DailyWork::UseItem { item: "Speed Potion".into(), amount: 5 });
        assert_eq!(work_for("Catch 5 fish 0/5"), DailyWork::Fish { count: 5 });
        assert_eq!(work_for("Craft Fortune Potion Il"), DailyWork::Craft { potion: "Fortune Potion II".into() });
        assert_eq!(work_for("Craft Haste Potion I 0/1"), DailyWork::Craft { potion: "Haste Potion I".into() });
        assert_eq!(work_for("Roll 500 times"), DailyWork::Passive);
        assert_eq!(work_for("Complete obby 5 times"), DailyWork::Obby { count: 5 });
        assert_eq!(work_for("Collect 10 Lucky Potions"), DailyWork::Passive);
        // Real quest text from the game (singular "Potion", progress under the name).
        assert_eq!(work_for("Use 5 Speed Potion\n0/5"), DailyWork::UseItem { item: "Speed Potion".into(), amount: 5 });
        assert_eq!(work_for("Craft Haste Potion I\n1/1"), DailyWork::Craft { potion: "Haste Potion I".into() });
        assert_eq!(work_for("Play in Windy Biome 1/1"), DailyWork::Passive);
    }

    #[test]
    fn reads_progress() {
        assert_eq!(progress("Use 5 Speed Potion 0/5"), Some((0, 5)));
        assert_eq!(progress("Good job today 1 / 3"), Some((1, 3)));
        assert!(is_complete("Play in Windy Biome 1/1"));
        assert!(!is_complete("Craft Haste Potion I 0/1"));
        assert!(!is_complete("Roll 300 times"));
        assert_eq!(quest_key("Use 5 Speed Potion\n2 / 5"), "Use 5 Speed Potion");
    }
}
