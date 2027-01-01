//! The anniversary potions. The game names all of them "???"; only the colour of the name and the description tell
//! them apart (wiki "???", January 2027).
//!
//! | Potion | Name | Effect |
//! |---|---|---|
//! | 1st Anniversary (winter 2024/25) | blue | [Dorcelessness] for a week: x2 final luck |
//! | 2nd Anniversary (winter 2025/26) | white | none anymore, since January 31 2026 |
//! | 3rd Anniversary (winter 2026/27) | gold | [EQUALITY.] for 24 hours: x2 total luck |
//!
//! Two of them can't be active at the same time.

use std::time::Duration;

use crate::platform::fuzzy;

/// What the game calls all of them.
pub const GAME_NAME: &str = "???";

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// One that still does something. The white one isn't here: nothing may use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anniversary {
    First,
    Third,
}

impl Anniversary {
    pub const ALL: [Self; 2] = [Self::First, Self::Third];

    /// The name to choose it by in the macro.
    pub fn name(self) -> &'static str {
        match self {
            Self::First => "??? (1st Anniversary, blue)",
            Self::Third => "??? (3rd Anniversary, gold)",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    /// How long one works.
    pub fn lasts(self) -> Duration {
        match self {
            Self::First => 7 * DAY,
            Self::Third => DAY,
        }
    }

    /// Is this pixel the colour of its name (#2F56D6 or #DCA210)? Slots have a blue border with more green in it, or
    /// an orange one with more blue.
    pub fn is_label_colour(self, [r, g, b]: [u8; 3]) -> bool {
        let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
        match self {
            Self::First => r <= 75 && (65..=105).contains(&g) && b >= 185 && b - g >= 112,
            Self::Third => r >= 190 && b <= 28 && (r * 65 / 100..=r * 82 / 100).contains(&g),
        }
    }

    /// What only its description says: the anniversary, the effect and how long it works.
    fn marks(self) -> [&'static str; 3] {
        match self {
            Self::First => ["1st", "Dorcelessness", "1 week"],
            Self::Third => ["3rd", "EQUALITY", "24 hours"],
        }
    }

    /// Does an OCR read of the description belong to this one? One of its marks may be misread, but none of the
    /// other potion's may be there. The white one has none of them.
    pub fn is_described_by(self, text: &str) -> bool {
        let marks = |p: Self| p.marks().iter().filter(|m| says(text, m)).count();
        marks(self) >= 2 && Self::ALL.into_iter().all(|p| p == self || marks(p) == 0)
    }
}

/// Does an OCR read of the description say that the selected item is one of the three, though it should be `item`?
pub fn is_one_instead_of(item: &str, text: &str) -> bool {
    // The one other item that has an anniversary in its description.
    let may_say_it = item.trim().eq_ignore_ascii_case("Axis Potion?");
    !may_say_it && ["Anniversary", "Dorcelessness", "EQUALITY"].iter().any(|w| says(text, w))
}

/// The plain name, which could mean any of them.
pub fn is_ambiguous(name: &str) -> bool {
    name.trim() == GAME_NAME
}

/// Is `what` in the text? Short words have to be exact: "2nd" is nearly "3rd". The game's font draws "a" like "o".
fn says(text: &str, what: &str) -> bool {
    let norm = |s: &str| fuzzy::normalize(&s.to_lowercase().replace('a', "o"));
    let (text, what) = (norm(text), norm(what));
    if what.chars().count() < 9 { text.contains(&what) } else { fuzzy::partial_ratio(&text, &what) >= 0.75 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "[1st Anniversary]\n\"STELLA COULD NEVER MAKE THIS.\"\nGives you 1 week of [Dorcelessness]\n\
                         [Dorcelessness]: x2 FINAL LUCK";
    const SECOND: &str = "[2nd Anniversary]\nWith the power from the God of Time, this potion was formed. It provides you \
                          the capability of pausing time, and replicating your fortune...\nThis potion cannot be used \
                          with other [???] potions.";
    const THIRD: &str = "[3rd Anniversary]\n\"Three years, and you're still here.\"\nGives you 24 hours of \
                         [EQUALITY.]\n[EQUALITY.]: x2 TOTAL LUCK";

    #[test]
    fn the_descriptions_are_told_apart() {
        assert!(Anniversary::First.is_described_by(FIRST) && !Anniversary::Third.is_described_by(FIRST));
        assert!(Anniversary::Third.is_described_by(THIRD) && !Anniversary::First.is_described_by(THIRD));
        for p in Anniversary::ALL {
            assert!(!p.is_described_by(SECOND) && !p.is_described_by("") && !p.is_described_by("Gives you luck"));
            assert!(!p.is_described_by(&format!("{FIRST}\n{THIRD}")));
        }
        for text in [FIRST, SECOND, THIRD] {
            assert!(is_one_instead_of("Lucky Potion", text));
        }
        // One mark misread.
        assert!(Anniversary::Third.is_described_by("(3rd Annivermry)\nGives you 24 hours of (EQUAUTYJ"));
        assert!(Anniversary::First.is_described_by("[Ist Anniversary]\nGives you 1 week of [Dorcelessness]"));
    }

    /// Descriptions of other items the macro uses (wiki).
    #[test]
    fn other_items_are_not_taken_for_one() {
        for text in [
            "Gives you 20 minutes of +100% Luck",
            "Gives you +30% Roll Speed for 30 minutes",
            "Teleports you to the merchant",
            "Changes the biome to a random one. Can be used every 35 minutes.",
            "Increases your luck by 400,000% for one roll",
            "Heavenly Potion\nIncreases luck for the next roll",
        ] {
            assert!(!is_one_instead_of("Lucky Potion", text), "{text}");
        }
        assert!(!is_one_instead_of("Axis Potion?", SECOND));
    }

    #[test]
    fn names() {
        for p in Anniversary::ALL {
            assert_eq!(Anniversary::from_name(&format!(" {} ", p.name().to_lowercase())), Some(p));
            assert!(crate::data::items::all().iter().any(|i| i == p.name()), "{} isn't in the item list", p.name());
            assert!(!is_ambiguous(p.name()));
        }
        assert!(is_ambiguous(" ??? ") && !is_ambiguous("??? Potion Egg"));
        assert_eq!(Anniversary::from_name("???"), None);
    }
}
