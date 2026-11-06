//! Item names for GUI autocomplete (from the wiki's Category:Items, with tier names expanded).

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
}
