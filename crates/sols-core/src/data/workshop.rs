//! What Jake's Workshop makes, tab by tab in its order (game version 5.119, December 2026).

use crate::automation::ui::exact_search;
use crate::config::WorkshopTab;
use crate::util::norm_key;

pub const GEAR: &[&str] = &[
    "Luck Glove",
    "Desire Glove",
    "Lunar Device",
    "Gemstone Gauntlet",
    "Frozen Gauntlet",
    "Solar Device",
    "Dark Matter Device",
    "Aqua Device",
    "Shining Star",
    "Eclipse Device",
    "Jackpot Gauntlet",
    "Exo Gauntlet",
    "Windstorm Device",
    "Flesh Device",
    "Subzero Device",
    "Galactic Device",
    "Volcanic Device",
    "Exoflex Device",
    "Hologrammer",
    "Ragnaröker",
    "Gravitational Device",
    "Darkshader",
    "Starshaper",
    "Neuralyzer",
    "Pole Light Core Device",
    "Genesis Drive",
    "The Thing",
    "Heavenly Device",
    "Unfathomable Ruins",
    "Singularity Gauntlet",
];

pub const AURAS: &[&str] = &[
    "Eclipse",
    "Chromatic : Hyper",
    "Atlas : A.T.L.A.S.",
    "MasterHand",
    "Matrix : Steampunk",
    "Cell Asteroides",
    "Abyssal Hunter : Awakened",
    "Calamity of the Crimson Moon",
];

pub const ITEMS: &[&str] = &[
    "Strange Controller",
    "Biome Randomizer",
    "Item Collector",
    "Singularity Catalyst",
    "Condensed Memory",
    "Combinator",
];

pub fn recipes(tab: WorkshopTab) -> &'static [&'static str] {
    match tab {
        WorkshopTab::Gear => GEAR,
        WorkshopTab::Aura => AURAS,
        WorkshopTab::Item => ITEMS,
    }
}

/// The recipe's name as the game writes it, or `name` itself for one added after this version.
pub fn canonical(tab: WorkshopTab, name: &str) -> String {
    let key = norm_key(name);
    recipes(tab).iter().find(|r| norm_key(r) == key).map_or_else(|| name.trim().to_string(), |r| r.to_string())
}

/// What to type into the search box so that only this recipe is listed.
pub fn search(name: &str) -> String {
    match name {
        // The search sees these names in another form than the list shows.
        "Chromatic : Hyper" => "Hyper".into(),
        "Atlas : A.T.L.A.S." => "Atlas".into(),
        "Matrix : Steampunk" => "Steampunk".into(),
        "Abyssal Hunter : Awakened" => "Awakened".into(),
        // The list has its Japanese title.
        "Calamity of the Crimson Moon" => "紅月".into(),
        // Without the letter that isn't in every font or keyboard.
        "Ragnaröker" => "Ragnar".into(),
        _ => exact_search(name),
    }
}

/// Whether the name at the top left (read by OCR) can be compared with the recipe's. The Crimson Moon's isn't
/// in Latin letters, and "Ragnaröker" and the auras' names are in fonts of their own.
pub fn name_is_readable(tab: WorkshopTab, name: &str) -> bool {
    tab != WorkshopTab::Aura && recipes(tab).contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_searches() {
        assert_eq!(canonical(WorkshopTab::Gear, " luck glove"), "Luck Glove");
        assert_eq!(canonical(WorkshopTab::Item, "Something New"), "Something New");
        assert_eq!(search("Eclipse"), "^Eclipse$");
        assert_eq!(search("Chromatic : Hyper"), "Hyper");
        assert!(name_is_readable(WorkshopTab::Gear, "Luck Glove"));
        assert!(!name_is_readable(WorkshopTab::Aura, "Eclipse"));
    }
}
