//! Fischl's Daily Shop: what she can have, and how her cards read.
//!
//! Every day at 00:00 UTC she gets six to nine new items (one more with VIP, two more with VIP+), three to a page.
//! Each can be bought once a day, for Coins or for Points, and always the whole stack. Prices are from the wiki; nine
//! of them were checked in the game (January 2027).

use std::sync::OnceLock;

use super::game_text;
use super::merchants::{self, Currency};

#[derive(Debug, PartialEq, Eq)]
pub struct FischlItem {
    pub name: &'static str,
    /// The biggest stack she has of it.
    pub max_stack: u32,
    /// The price of one.
    pub coins: u64,
    pub points: u64,
    /// Only during Halloween.
    pub halloween: bool,
}

const fn item(name: &'static str, max_stack: u32, coins: u64, points: u64) -> FischlItem {
    FischlItem { name, max_stack, coins, points, halloween: false }
}

const fn halloween(name: &'static str, max_stack: u32, coins: u64, points: u64) -> FischlItem {
    FischlItem { halloween: true, ..item(name, max_stack, coins, points) }
}

pub const ITEMS: &[FischlItem] = &[
    item("Lucky Potion", 25, 500, 1),
    item("Lucky Potion L", 5, 1_000, 2),
    item("Lucky Potion XL", 5, 1_250, 2),
    item("Speed Potion", 25, 500, 1),
    item("Speed Potion L", 5, 1_000, 2),
    item("Speed Potion XL", 5, 1_250, 2),
    item("Mixed Potion", 25, 750, 1),
    item("Fortune Potion I", 10, 1_000, 2),
    item("Fortune Potion II", 10, 1_250, 5),
    item("Fortune Potion III", 10, 1_500, 10),
    item("Haste Potion I", 10, 1_000, 2),
    item("Haste Potion II", 10, 1_250, 5),
    item("Haste Potion III", 10, 1_500, 10),
    item("Strange Potion I", 25, 1_500, 10),
    item("Strange Potion II", 25, 2_000, 20),
    item("Rage Potion", 5, 2_000, 20),
    item("Jewelry Potion", 5, 2_000, 20),
    item("Diver Potion", 5, 2_250, 25),
    item("Zombie Potion", 5, 2_250, 25),
    item("Rune of Eclipse", 10, 2_000, 20),
    item("Stella's Candle", 5, 2_500, 25),
    item("Portable Device", 5, 10_000, 100),
    item("Godly Potion (Zeus)", 1, 10_000, 100),
    item("Godly Potion (Hades)", 1, 10_000, 100),
    item("Godly Potion (Poseidon)", 1, 10_000, 100),
    item("Potion of Bound", 1, 75_000, 350),
    item("Warp Potion", 1, 100_000, 500),
    item("Heavenly Potion", 1, 200_000, 750),
    item("Godlike Potion", 1, 350_000, 1_350),
    item("Oblivion Potion", 1, 3_500_000, 70_000),
    halloween("Bounty Medal", 1_000, 100, 1),
    halloween("Blood Pack", 5, 5_000, 50),
    halloween("Cursed Rune Fragment", 1, 10_000, 100),
    halloween("Pump King's Blood", 1, 5_000_000, 100_000),
];

pub fn lookup(name: &str) -> Option<&'static FischlItem> {
    ITEMS.iter().find(|i| i.name == name)
}

/// What one reading of a card's name says: "Lucky Potion [x21]" is 21 Lucky Potions, a name alone is one. The
/// closing bracket can read as a 1, so "[x251" could be 25 as well as 251: these are all the amounts it can mean, and
/// none when that part can't be read.
pub fn parse_name(text: &str) -> Option<(&'static FischlItem, Vec<u32>)> {
    static AMOUNT: OnceLock<regex::Regex> = OnceLock::new();
    let amount =
        AMOUNT.get_or_init(|| regex::Regex::new(r"(?i)\s*[\[({|lI1]\s?[x×]\s?(\S*)\s*$").expect("static regex"));
    let text = game_text::fix_k(text.trim());
    let (name, n) = match amount.captures(&text) {
        Some(c) => (&text[..c.get(0)?.start()], Some(c[1].to_string())),
        None => (text.as_str(), None),
    };
    let names: Vec<&'static str> = ITEMS.iter().map(|i| i.name).collect();
    let item = lookup(merchants::find_names(name, &names).first()?)?;
    Some((item, n.map_or(vec![1], |n| amounts(&n).into_iter().filter(|n| *n <= item.max_stack).collect())))
}

/// What "25]", "251" or "XI" (11) can mean. The two strokes of an 11 also read as "XI" or "n".
fn amounts(text: &str) -> Vec<u32> {
    let number = |s: &str| -> Option<u32> {
        let digits: Option<String> =
            s.chars().map(|c| if c == '|' { Some('1') } else { game_text::digit(c) }).collect();
        digits?.parse().ok().filter(|n| *n > 0)
    };
    let closed = text.trim_end_matches([']', ')', '}']);
    let mut found: Vec<u32> = number(closed).into_iter().collect();
    if closed == text
        && let Some(shorter) = text.strip_suffix(['1', 'l', 'I', 'i', '|', 'J', 'j'])
    {
        found.extend(number(shorter));
    }
    found
}

/// What a card offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub item: &'static FischlItem,
    pub amount: u32,
    /// What the whole stack costs, as the buttons say. `None` when that couldn't be read.
    pub coins: Option<u64>,
    pub points: Option<u64>,
}

impl Offer {
    pub fn price(&self, currency: Currency) -> Option<u64> {
        match currency {
            Currency::Coins => self.coins,
            Currency::Points => self.points,
            Currency::VoidCoins => None,
        }
    }

    /// "25x Mixed Potion"
    pub fn label(&self) -> String {
        match self.amount {
            1 => self.item.name.to_string(),
            n => format!("{}x {}", crate::util::group_thousands(n.into()), self.item.name),
        }
    }
}

/// Is `price` right for `amount` at `each`? Lime's second Halloween quest takes 20% off the first page for good.
fn is_price(price: u64, amount: u32, each: u64) -> bool {
    let full = u64::from(amount) * each;
    price == full || (full * 4 / 5..=(full * 4).div_ceil(5)).contains(&price)
}

/// The offer that the readings of a name (there are several, because each can be wrong) and the prices on the
/// buttons agree on. All that could be read has to fit together: an amount and a price that don't belong to each
/// other mean that something was misread, or that the price changed.
pub fn offer(names: &[String], coins: Option<u64>, points: Option<u64>) -> Option<Offer> {
    if coins.is_none() && points.is_none() {
        return None;
    }
    names.iter().filter_map(|n| parse_name(n)).find_map(|(item, amounts)| {
        let fits = |n: &u32| {
            coins.is_none_or(|p| is_price(p, *n, item.coins)) && points.is_none_or(|p| is_price(p, *n, item.points))
        };
        amounts.into_iter().find(fits).map(|amount| Offer { item, amount, coins, points })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_is_told_apart_and_usable() {
        for i in ITEMS {
            assert_eq!(parse_name(i.name), Some((i, vec![1])));
            assert!(crate::data::items::all().iter().any(|n| n == i.name), "{} isn't in the item list", i.name);
            let (most, each) = (i.max_stack, format!("{} [x{}]", i.name, i.max_stack));
            assert_eq!(parse_name(&each), Some((i, vec![most])), "{each}");
        }
    }

    /// What Windows OCR made of the names in the live game.
    #[test]
    fn misread_names() {
        let read = |text: &str| parse_name(text).map(|(i, n)| (i.name, n));
        for (text, name, n) in [
            ("Mixed Potion [x25]", "Mixed Potion", vec![25]),
            ("Mixed Potion [x251", "Mixed Potion", vec![25]),
            ("Lucl<Y Potion L", "Lucky Potion L", vec![1]),
            ("Lucky Potion [x211", "Lucky Potion", vec![21]),
            ("Speed Potion [XIII", "Speed Potion", vec![11]),
            ("Speed Potion L [x51", "Speed Potion L", vec![5]),
            ("Speed Potion L [xSl", "Speed Potion L", vec![5]),
            ("Speed Potion L [xal", "Speed Potion L", vec![3]),
            ("Jewelry Potion [x3]", "Jewelry Potion", vec![3]),
            ("Stello•g Candle", "Stella's Candle", vec![1]),
            ("Potion af Bound", "Potion of Bound", vec![1]),
            // Could be either, which the price decides.
            ("Lucky Potion [x11", "Lucky Potion", vec![11, 1]),
            // The amount is there, but it can't be read.
            ("Lucky Potion [xn]", "Lucky Potion", vec![]),
        ] {
            assert_eq!(read(text), Some((name, n)), "{text}");
        }
        for text in ["", "Sold Out", "BASIC", "Potion", "[x25]"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn everything_has_to_fit_together() {
        let read = |names: &[&str], coins, points| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            offer(&names, coins, points).map(|o| (o.item.name, o.amount))
        };
        assert_eq!(read(&["Mixed Potion [x251"], Some(18_750), Some(25)), Some(("Mixed Potion", 25)));
        assert_eq!(read(&["Lucky Potion [x11"], Some(5_500), Some(11)), Some(("Lucky Potion", 11)));
        assert_eq!(read(&["Lucky Potion [x11"], Some(500), Some(1)), Some(("Lucky Potion", 1)));
        // One price is enough if it fits.
        assert_eq!(read(&["Potion of Bound"], Some(75_000), None), Some(("Potion of Bound", 1)));
        assert_eq!(read(&["Potion of Bound"], None, None), None);
        // The first reading lost the amount.
        assert_eq!(read(&["Speed Potion", "Speed Potion [XIII"], Some(5_500), Some(11)), Some(("Speed Potion", 11)));
        assert_eq!(read(&["Speed Potion"], Some(5_500), Some(11)), None);
        // Two Lucky Potions cost as much as one Lucky Potion L.
        assert_eq!(read(&["Lucky Potion [x2]"], Some(1_000), Some(2)), Some(("Lucky Potion", 2)));
        assert_eq!(read(&["Lucky Potion L"], Some(1_000), Some(2)), Some(("Lucky Potion L", 1)));
        // Another price than the one that's known.
        assert_eq!(read(&["Lucky Potion L"], Some(10_000), Some(2)), None);
        assert_eq!(read(&["Lucky Potion L"], Some(1_000), Some(20)), None);
        // With 20% off: 1.6 Points can only be 1 or 2.
        assert_eq!(read(&["Lucky Potion L"], Some(800), Some(2)), Some(("Lucky Potion L", 1)));
        assert_eq!(read(&["Lucky Potion [x21]"], Some(8_400), Some(17)), Some(("Lucky Potion", 21)));
        assert_eq!(read(&["Lucky Potion [x21]"], Some(8_401), Some(17)), None);
    }
}
