//! Things Stella's cauldron can craft (wiki "Stella's Cauldron").

pub const STELLA_CRAFTABLES: &[&str] = &[
    "Fortune Potion I",
    "Fortune Potion II",
    "Fortune Potion III",
    "Haste Potion I",
    "Haste Potion II",
    "Haste Potion III",
    "Jewelry Potion",
    "Zombie Potion",
    "Rage Potion",
    "Diver Potion",
    "Potion of Bound",
    "Heavenly Potion",
    "Godly Potion (Zeus)",
    "Godly Potion (Poseidon)",
    "Godly Potion (Hades)",
    "Warp Potion",
    "Godlike Potion",
    "Wind Fairy Lantern",
    "Frozen Lantern",
    "Abyssal Lantern",
    "Gilded Dust Lantern",
    "Eternal Flaming Lantern",
    "Starlight Lantern",
    "Angel's Feather Lantern",
    "Corruption Cell Lantern",
    "Dark Light Lantern",
];

/// The three Godly Potions are all named "Godly Potion" in the game, both in the cauldron's list and
/// in the inventory.
pub const GODLY_NAME: &str = "Godly Potion";
/// In the cauldron's on-screen order; only the description ("Lord of the Sky / Sea / Hell") tells
/// them apart there.
const GODLY_ORDER: [&str; 3] = ["Godly Potion (Zeus)", "Godly Potion (Poseidon)", "Godly Potion (Hades)"];

/// What to type in the cauldron's search box for `name`, and which result (0 = first) to click.
/// Most potions are unique; the Godly Potions share a name, so they search "Godly Potion" and pick
/// by position.
pub fn cauldron_lookup(name: &str) -> (String, usize) {
    let name = name.trim();
    match GODLY_ORDER.iter().position(|g| g.eq_ignore_ascii_case(name)) {
        Some(slot) => (GODLY_NAME.to_string(), slot),
        None => (name.to_string(), 0),
    }
}

/// A Godly Potion in the inventory, where the colour of the slot's name tells the three apart. Their
/// order there is not fixed, so the slot has to be found by that colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GodlyPotion {
    Zeus,
    Poseidon,
    Hades,
}

impl GodlyPotion {
    /// From the macro's item name, e.g. "Godly Potion (Zeus)".
    pub fn from_name(name: &str) -> Option<Self> {
        let slot = GODLY_ORDER.iter().position(|g| g.eq_ignore_ascii_case(name.trim()))?;
        Some([Self::Zeus, Self::Poseidon, Self::Hades][slot])
    }

    /// Is this pixel the colour of this potion's name (yellow / cyan / red)? Strict enough that the
    /// slots' orange borders and the green "Potion" header match none of them.
    pub fn is_label_colour(self, [r, g, b]: [u8; 3]) -> bool {
        match self {
            Self::Zeus => r >= 190 && g >= 195 && b <= 80,
            Self::Poseidon => r <= 80 && g >= 180 && b >= 180,
            Self::Hades => r >= 170 && g <= 60 && b <= 60,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cauldron_lookup;

    #[test]
    fn godly_potions_search_the_shared_name() {
        assert_eq!(cauldron_lookup("Godly Potion (Zeus)"), ("Godly Potion".into(), 0));
        assert_eq!(cauldron_lookup(" Godly Potion (Poseidon) "), ("Godly Potion".into(), 1));
        assert_eq!(cauldron_lookup("godly potion (hades)"), ("Godly Potion".into(), 2));
        assert_eq!(cauldron_lookup("Warp Potion"), ("Warp Potion".into(), 0));
    }
}
