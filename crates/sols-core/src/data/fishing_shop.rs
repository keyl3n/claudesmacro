//! What Captain Flarg's Fishing Shop sells on its Buy tab, read off the shop itself (December 2026;
//! the wiki lists the same items and prices), and how its numbers are read.

use super::game_text::digit;
use super::merchants::first_number;

/// How many kinds of fish there are, which is also the most Sell All has to be clicked to sell everything: it
/// sells all fish of one kind. Common 15, uncommon 17, rare 12, legendary 12 (wiki "Fishing", January 2027).
/// Trash isn't a fish to sell: the game pays Coins for it right away.
pub const KINDS_OF_FISH: u32 = 56;

/// Most units one purchase can buy. Larger amounts take several.
pub const MAX_PER_PURCHASE: u32 = 1_000;

#[derive(Debug, PartialEq, Eq)]
pub struct FishingShopItem {
    pub name: &'static str,
    /// Fish Points for one.
    pub price: u64,
    /// How many the shop sells per day (`None` = no limit). The stock comes back at the daily reset.
    pub daily_stock: Option<u32>,
}

impl FishingShopItem {
    /// How many to buy per day until the user picks a number.
    pub fn default_per_day(&self) -> u32 {
        self.daily_stock.unwrap_or(1)
    }

    /// The highest number to buy per day that makes sense.
    pub fn max_per_day(&self) -> u32 {
        self.daily_stock.unwrap_or(99_999)
    }
}

const fn item(name: &'static str, price: u64, daily_stock: Option<u32>) -> FishingShopItem {
    FishingShopItem { name, price, daily_stock }
}

/// Cards per row in the shop.
pub const COLUMNS: usize = 4;

/// In the shop's order, which is also from cheap to expensive.
pub const ITEMS: &[FishingShopItem] = &[
    item("Lucky Potion", 25, None),
    item("Speed Potion", 25, None),
    item("Wind Essence", 70, None),
    item("Icicle", 70, None),
    item("Rainy Bottle", 70, None),
    item("Haste Potion III", 100, None),
    item("Fortune Potion III", 100, None),
    item("Gladiator Potion", 300, None),
    item("Eternal Flame", 900, None),
    item("Curruptaine", 1_200, None),
    item("Hour Glass", 1_500, None),
    item("NULL?", 1_500, None),
    item("Potion of Bound", 2_000, Some(2)),
    item("Warp Potion", 4_500, Some(1)),
    item("Heavenly Potion", 5_500, Some(1)),
];

pub fn lookup(name: &str) -> Option<&'static FishingShopItem> {
    ITEMS.iter().find(|i| i.name == name)
}

/// The item an OCR read of its name means ("Eternol Flome" -> Eternal Flame).
pub fn match_item(text: &str) -> Option<&'static FishingShopItem> {
    let names: Vec<&'static str> = ITEMS.iter().map(|i| i.name).collect();
    super::merchants::match_names(text, &names).first().and_then(|n| lookup(n))
}

/// "9,292 Fish Points"
pub fn points(n: u64) -> String {
    format!("{} Fish Point{}", crate::util::group_thousands(n), if n == 1 { "" } else { "s" })
}

/// "1 / 1,000" below the amount box: the amount entered, and the most one purchase can buy (for an
/// item with a daily stock, what's left of it).
pub fn parse_limit(text: &str) -> Option<(u64, u64)> {
    let number =
        |s: &str| first_number(s).or_else(|| matches!(s.trim(), "l" | "I" | "i" | "|" | "]" | "[" | "!").then_some(1));
    let (amount, most) = text.split_once('/')?;
    Some((number(amount)?, number(most)?))
}

/// The points or a price in an OCR read, with or without the icon before it ("@ 4,000"). The game's
/// digits often pass for letters ("aa,B35" is 33,835), always the same ones. `None` unless every
/// character makes sense: of "29,71+9", the 2,971 would be a number the shop never showed.
pub fn parse_points(text: &str) -> Option<u64> {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    let number = words.pop()?.trim_start_matches(|c: char| !c.is_alphanumeric() && c != ',' && c != '.');
    let is_icon = |w: &str| w.chars().count() <= 2 && !w.contains(|c: char| c.is_ascii_digit() || c == ',' || c == '.');
    if !words.into_iter().all(is_icon) {
        return None;
    }
    let groups: Vec<String> = number
        .split([',', '.'])
        .map(|g| {
            g.chars()
                .map(|c| match c {
                    'u' => Some("11".into()),
                    'n' => Some("71".into()),
                    c => digit(c).map(String::from),
                })
                .collect::<Option<String>>()
        })
        .collect::<Option<_>>()?;
    let grouped = groups.len() == 1 || ((1..=3).contains(&groups[0].len()) && groups[1..].iter().all(|g| g.len() == 3));
    grouped.then(|| groups.concat().parse().ok())?
}

/// The number at least two of several OCR reads agree on. One read alone can be wrong ("4000" for
/// 2,000); a tie between two numbers settles nothing.
pub fn agreed(reads: impl IntoIterator<Item = u64>) -> Option<u64> {
    let mut counts: Vec<(u64, u32)> = Vec::new();
    for n in reads {
        match counts.iter_mut().find(|c| c.0 == n) {
            Some(c) => c.1 += 1,
            None => counts.push((n, 1)),
        }
    }
    let &(best, votes) = counts.iter().max_by_key(|c| c.1)?;
    (votes >= 2 && counts.iter().filter(|c| c.1 == votes).count() == 1).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_is_told_apart_and_usable() {
        for i in ITEMS {
            assert_eq!(match_item(i.name), Some(i));
            assert!(crate::data::items::all().iter().any(|n| n == i.name), "{} isn't in the item list", i.name);
        }
        assert!(ITEMS.is_sorted_by_key(|i| i.price));
    }

    /// What Windows OCR made of the names in the shop.
    #[test]
    fn misread_names() {
        for (read, name) in [
            ("LucI<Y Potion", "Lucky Potion"),
            ("Wind essence", "Wind Essence"),
            ("Roinv Bottle", "Rainy Bottle"),
            ("Hoste Potion Ill", "Haste Potion III"),
            ("Fortune Potion Ill", "Fortune Potion III"),
            ("Eternol Flome", "Eternal Flame"),
            ("curruptuine", "Curruptaine"),
            ("Hour Gloss", "Hour Glass"),
            ("NULL?", "NULL?"),
            ("Heovenly Potion", "Heavenly Potion"),
        ] {
            assert_eq!(match_item(read).map(|i| i.name), Some(name), "{read}");
        }
        for read in ["", "...", "øøø", "Coming Soon", "Potion", "Haste Potion"] {
            assert_eq!(match_item(read), None, "{read}");
        }
    }

    #[test]
    fn limits() {
        assert_eq!(parse_limit("1 / 1,000"), Some((1, 1000)));
        assert_eq!(parse_limit("I / 2"), Some((1, 2)));
        assert_eq!(parse_limit("2/2"), Some((2, 2)));
        assert_eq!(parse_limit("1 / 0"), Some((1, 0)));
        assert_eq!(parse_limit("/ 1,000"), None);
        assert_eq!(parse_limit("1,000"), None);
        assert_eq!(parse_limit(""), None);
    }

    #[test]
    fn a_number_needs_two_reads() {
        assert_eq!(agreed([2000, 4000, 2000]), Some(2000));
        assert_eq!(agreed([9292]), None);
        assert_eq!(agreed([9292, 929]), None);
        assert_eq!(agreed([1, 1, 2, 2]), None);
        assert_eq!(agreed([]), None);
    }

    /// What Windows OCR made of the points and the buy button in the live game.
    #[test]
    fn misread_numbers() {
        for (read, n) in [
            ("11,825", 11825),
            ("@ 4,000", 4000),
            ("@4,000", 4000),
            ("9.767", 9767),
            ("4000", 4000),
            ("25", 25),
            ("u,B25", 11825),
            ("20,n2", 20712),
            ("aa,B35", 33835),
            ("a5,øa5", 35835),
            ("@ a7,goo", 37900),
            ("@ Too", 100),
        ] {
            assert_eq!(parse_points(read), Some(n), "{read}");
        }
        for read in ["29,71+9", "aa,nas", "11, 825", "11 825", "u, 825", ",825", "11,82", "B25,", "Buy", "@", ""] {
            assert_eq!(parse_points(read), None, "{read}");
        }
    }

    #[test]
    fn point_labels() {
        assert_eq!(points(9292), "9,292 Fish Points");
        assert_eq!(points(1), "1 Fish Point");
    }
}
