//! Item names for GUI autocomplete (from the wiki's Category:Items, with group pages such as
//! "Runes" or "Candies" expanded into the individual items they list).

use std::sync::OnceLock;

const ITEMS_JSON: &str = include_str!("../../../../assets/items.json");

pub fn all() -> &'static [String] {
    static ITEMS: OnceLock<Vec<String>> = OnceLock::new();
    ITEMS.get_or_init(|| serde_json::from_str(ITEMS_JSON).unwrap_or_default())
}

/// Case-insensitive prefix/substring suggestions.
pub fn suggest(query: &str, limit: usize) -> Vec<&'static str> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut starts: Vec<&str> = Vec::new();
    let mut contains: Vec<&str> = Vec::new();
    for name in all() {
        let lower = name.to_lowercase();
        if lower.starts_with(&q) {
            starts.push(name);
        } else if lower.contains(&q) {
            contains.push(name);
        }
    }
    starts.into_iter().chain(contains).take(limit).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn has_key_items() {
        let all = super::all();
        for name in ["Portable Crack", "Strange Controller", "Biome Randomizer", "Fortune Potion II"] {
            assert!(all.iter().any(|n| n == name), "missing {name}");
        }
        assert_eq!(super::suggest("portable c", 3), vec!["Portable Crack"]);
    }

    /// Items the wiki's Category:Items leaves out or only has on a group page.
    #[test]
    fn has_event_and_group_items() {
        let all = super::all();
        for name in [
            "Miracle Rose",
            "Ado's Concert Box",
            "VIP Concert Ticket (Ado)",
            "Conductor Pumpkin",
            "Raging Gale Drive",
            "Fish?",
        ] {
            assert!(all.iter().any(|n| n == name), "missing {name}");
        }
    }

    /// Whatever the macro can buy or exchange can be picked as an item to use.
    #[test]
    fn has_everything_the_shops_sell() {
        use crate::data::{fischl, fishing_shop, merchants};
        let shops = merchants::MERCHANTS.iter().flat_map(|m| m.shop).map(|i| i.name);
        let exchange = merchants::JESTER_EXCHANGE.iter().map(|i| i.name);
        let fischl = fischl::ITEMS.iter().map(|i| i.name);
        for name in shops.chain(exchange).chain(fischl).chain(fishing_shop::ITEMS.iter().map(|i| i.name)) {
            assert!(super::all().iter().any(|n| n == name), "missing {name}");
        }
    }

    #[test]
    fn no_duplicates() {
        let mut names: Vec<String> = super::all().iter().map(|n| n.to_lowercase()).collect();
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    /// Wiki group pages (one page for several items) and non-items must not be offered as names.
    #[test]
    fn no_group_pages() {
        let all = super::all();
        for name in
            ["Runes", "Candies", "Boost Modules", "Potion Gift Boxes", "Easter Eggs", "Quest Board", "Lime", "Items"]
        {
            assert!(!all.iter().any(|n| n == name), "{name} is not a single item");
        }
        for name in ["Heavenly Potion", "Rune of Wind", "Berry Candy", "Boost Module - V1", "Potion Gift Box"] {
            assert!(all.iter().any(|n| n == name), "missing {name}");
        }
        assert!(!all.iter().any(|n| n.starts_with("Heavenly Potion I")), "Heavenly Potion I/II were removed");
    }
}
