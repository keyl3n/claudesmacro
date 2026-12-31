//! Merchants: how they are detected (log asset ids for the hosts-file trick, chat arrival text +
//! color for OCR), what they sell and what the Jester takes in exchange (Sol's RNG wiki, November
//! 2026), and parsers for what their shop window shows.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Currency {
    Coins,
    /// The Jester's "Dark Points", earned with his Item Exchanger.
    Points,
    /// The Jester sells the Oblivion Potion for Void Coins.
    VoidCoins,
}

impl Currency {
    /// "6,000 Coins", "1 Point", "5 Void Coins".
    pub fn amount(self, n: u64) -> String {
        let unit = match (self, n == 1) {
            (Currency::Coins, true) => "Coin",
            (Currency::Coins, false) => "Coins",
            (Currency::Points, true) => "Point",
            (Currency::Points, false) => "Points",
            (Currency::VoidCoins, true) => "Void Coin",
            (Currency::VoidCoins, false) => "Void Coins",
        };
        format!("{} {unit}", crate::util::group_thousands(n))
    }
}

/// Something a merchant can have in stock.
#[derive(Debug)]
pub struct ShopItem {
    pub name: &'static str,
    /// Price of one.
    pub price: u64,
    pub currency: Currency,
    /// Most the merchant ever stocks at once.
    pub max_stock: u32,
}

const fn coins(name: &'static str, price: u64, max_stock: u32) -> ShopItem {
    ShopItem { name, price, currency: Currency::Coins, max_stock }
}

const fn points(name: &'static str, price: u64, max_stock: u32) -> ShopItem {
    ShopItem { name, price, currency: Currency::Points, max_stock }
}

/// Something the Jester's Item Exchanger turns into points.
#[derive(Debug)]
pub struct ExchangeItem {
    pub name: &'static str,
    /// Points for one.
    pub points: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct MerchantInfo {
    pub name: &'static str,
    /// Animation asset ids that fail to load (and get logged) when the merchant spawns with the
    /// hosts-file block active (J.JARAM `multiscope.py`).
    pub asset_ids: &'static [&'static str],
    /// Chat line announcing the merchant.
    pub chat_text: &'static str,
    /// Chat text color (RGB) used as an OCR color mask.
    pub chat_rgb: [u8; 3],
    pub embed_color: u32,
    /// Everything the merchant can stock (each visit offers a few of these).
    pub shop: &'static [ShopItem],
}

/// Mari: potions and items for coins (wiki "Mari"; Rainbow Syrup is unobtainable and left out).
pub const MARI_SHOP: &[ShopItem] = &[
    coins("Lucky Potion", 1_000, 25),
    coins("Lucky Potion L", 2_000, 10),
    coins("Lucky Potion XL", 4_000, 5),
    coins("Speed Potion", 2_000, 25),
    coins("Speed Potion L", 4_000, 10),
    coins("Speed Potion XL", 8_000, 10),
    coins("Mixed Potion", 3_000, 25),
    coins("Fortune Spoid I", 4_000, 4),
    coins("Fortune Spoid II", 6_000, 4),
    coins("Fortune Spoid III", 8_000, 1),
    coins("Gear A", 10_000, 1),
    coins("Gear B", 10_000, 1),
    coins("Lucky Penny", 77_777, 3),
    coins("Void Coin", 500_000, 2),
];

/// Jester: runes, potions and rare items for Dark Points (wiki "Jester").
pub const JESTER_SHOP: &[ShopItem] = &[
    points("Lucky Potion", 1, 45),
    points("Speed Potion", 2, 45),
    points("Random Potion Sack", 10, 10),
    points("Stella's Star", 5, 1),
    points("Rune of Wind", 50, 1),
    points("Rune of Frost", 50, 1),
    points("Rune of Rainstorm", 50, 1),
    points("Rune of Hell", 300, 1),
    points("Rune of Galaxy", 375, 1),
    points("Rune of Corruption", 450, 1),
    points("Rune of Nothing", 650, 1),
    points("Rune of Everything", 3_000, 1),
    points("Strange Potion I", 15, 25),
    points("Strange Potion II", 25, 25),
    points("Stella's Candle", 50, 5),
    ShopItem { name: "Oblivion Potion", price: 5, currency: Currency::VoidCoins, max_stock: 1 },
    points("Potion of Bound", 500, 1),
    points("Merchant Tracker", 1_000, 1),
    points("Heavenly Potion", 1_000, 1),
];

/// Rin: talismans for coins (wiki "Rin"; most unlock through her trials).
pub const RIN_SHOP: &[ShopItem] = &[
    coins("Sunstone Talisman", 100_000, 1),
    coins("Moonstone Talisman", 100_000, 1),
    coins("Day and Night Talisman", 250_000, 1),
    coins("Overtime Talisman", 500_000, 1),
    coins("Soul Collector's Talisman", 1_000_000, 1),
    coins("Soul Master's Talisman", 1_500_000, 1),
];

/// Biome items (and Void Coins) the Jester takes for Dark Points (wiki "Jester", Sellable Items).
pub const JESTER_EXCHANGE: &[ExchangeItem] = &[
    ExchangeItem { name: "Icicle", points: 1 },
    ExchangeItem { name: "Wind Essence", points: 1 },
    ExchangeItem { name: "Rainy Bottle", points: 1 },
    ExchangeItem { name: "Stella's Star", points: 3 },
    ExchangeItem { name: "Hour Glass", points: 7 },
    ExchangeItem { name: "Eternal Flame", points: 13 },
    ExchangeItem { name: "Piece of Star", points: 15 },
    ExchangeItem { name: "Feather Vial", points: 16 },
    ExchangeItem { name: "Curruptaine", points: 18 },
    ExchangeItem { name: "NULL?", points: 27 },
    ExchangeItem { name: "Void Coin", points: 250 },
];

pub const MERCHANTS: &[MerchantInfo] = &[
    MerchantInfo {
        name: "Mari",
        asset_ids: &["18247165978"],
        chat_text: "[Merchant]: Mari has arrived on the island...",
        chat_rgb: [255, 255, 255],
        embed_color: 0xFF82AB,
        shop: MARI_SHOP,
    },
    MerchantInfo {
        name: "Jester",
        asset_ids: &["18247420806"],
        chat_text: "[Merchant]: Jester has arrived on the island!!",
        chat_rgb: [145, 67, 255],
        embed_color: 0xA352FF,
        shop: JESTER_SHOP,
    },
    MerchantInfo {
        name: "Rin",
        asset_ids: &["97148159887178"],
        chat_text: "[Merchant]: Rin has arrived on the island!!",
        chat_rgb: [255, 138, 68],
        embed_color: 0xFF9F1C,
        shop: RIN_SHOP,
    },
];

pub fn lookup(name: &str) -> Option<&'static MerchantInfo> {
    MERCHANTS.iter().find(|m| m.name.eq_ignore_ascii_case(name.trim()))
}

pub fn embed_color(name: &str) -> u32 {
    lookup(name).map(|m| m.embed_color).unwrap_or(0x7289DA)
}

/// Default asset-id -> merchant map (editable in the config).
pub fn default_asset_map() -> std::collections::BTreeMap<String, String> {
    MERCHANTS.iter().flat_map(|m| m.asset_ids.iter().map(move |id| (id.to_string(), m.name.to_string()))).collect()
}

pub fn shop_item(merchant: &str, item: &str) -> Option<&'static ShopItem> {
    lookup(merchant)?.shop.iter().find(|i| i.name == item)
}

pub fn exchange_item(item: &str) -> Option<&'static ExchangeItem> {
    JESTER_EXCHANGE.iter().find(|i| i.name == item)
}

// ---------------------------------------------------------------------------------------------
// Reading the merchant windows. The game's UI font draws a lowercase "a" like an "o" (OCR reads
// "Mari" as "Mori" and "Gear A" as "Geor A"), so names are compared with every a turned into o.

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    /// "|" between the item name and its rarity, or other stray punctuation.
    Sep,
}

/// Roman numerals and size letters ("II", "L", "XL") are where OCR mixes up I, l, 1 and |; those
/// short tokens are compared with all of them turned into i.
fn numeral_like(w: &str) -> bool {
    w.len() <= 3 && w.chars().all(|c| matches!(c, 'i' | 'l' | '1' | '|' | '!' | 'x'))
}

fn tokens(text: &str) -> Vec<Token> {
    let spaced = text.replace('|', " | ").to_lowercase().replace('a', "o");
    spaced
        .split_whitespace()
        .map(|raw| {
            if numeral_like(raw) && raw.chars().any(|c| c != '|' && c != '!') {
                return Token::Word(raw.chars().map(|c| if c == 'x' { 'x' } else { 'i' }).collect());
            }
            let w: String = raw.chars().filter(|c| c.is_alphanumeric()).collect();
            if w.is_empty() {
                Token::Sep
            } else {
                Token::Word(if numeral_like(&w) { w.replace(['l', '1'], "i") } else { w })
            }
        })
        .collect()
}

fn word_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let longest = a.chars().count().max(b.chars().count());
    if longest <= 4 || numeral_like(a) || numeral_like(b) {
        return false;
    }
    let allowed = if longest >= 9 { 2 } else { 1 };
    strsim::levenshtein(a, b) <= allowed
}

const RARITIES: &[&str] = &[
    "common",
    "uncommon",
    "rare",
    "epic",
    "unique",
    "legendary",
    "mythic",
    "exalted",
    "glorious",
    "exotic",
    "divine",
    "special",
    "limited",
    "event",
    "celestial",
    "transcendent",
];

fn is_rarity(w: &str) -> bool {
    RARITIES.iter().any(|r| word_eq(w, &r.replace('a', "o")))
}

fn words(tokens: &[Token]) -> impl Iterator<Item = &str> {
    tokens.iter().filter_map(|t| match t {
        Token::Word(w) => Some(w.as_str()),
        Token::Sep => None,
    })
}

/// How many OCR tokens `name` covers at the start of `title`, if the title is that item: every word
/// of the name in order, followed by nothing, the "|" before the rarity (or something OCR made of
/// it), or the rarity itself. "Lucky Potion" does not match "Lucky Potion XL | Rare".
fn match_len(title: &[Token], name: &[Token]) -> Option<usize> {
    let name_words: Vec<&str> = words(name).collect();
    let start = title.iter().position(|t| matches!(t, Token::Word(_)))?;
    let t = &title[start..];
    let rest_ok = |rest: &[Token]| match rest.first() {
        None | Some(Token::Sep) => true,
        Some(Token::Word(w)) => w == "i" || is_rarity(w),
    };
    // Word by word.
    if t.len() >= name_words.len()
        && t.iter().zip(&name_words).all(|(a, b)| matches!(a, Token::Word(w) if word_eq(w, b)))
        && rest_ok(&t[name_words.len()..])
    {
        return Some(name_words.len());
    }
    // Spacing read differently ("Hourglass" for "Hour Glass"). Exact only: a fuzzy compare of the
    // joined letters would let "Fortune Spoid II" pass for "Fortune Spoid I".
    let want: String = name_words.concat();
    let mut joined = String::new();
    for (k, tok) in t.iter().enumerate() {
        let Token::Word(w) = tok else { break };
        joined.push_str(w);
        if joined.len() >= want.len() {
            return (joined == want && rest_ok(&t[k + 1..])).then_some(name_words.len());
        }
    }
    None
}

/// The catalog names an OCR'd item title ("Fortune Spoid II | Epic") can be, the most specific
/// first. Usually one; when OCR blurs the end of the name (the "|" read as "I" or "l") a shorter
/// or longer name can match too, and the price shown tells them apart.
pub fn match_names(title: &str, names: &[&'static str]) -> Vec<&'static str> {
    let t = tokens(title);
    let mut found: Vec<(usize, &'static str)> =
        names.iter().filter_map(|n| match_len(&t, &tokens(n)).map(|len| (len, *n))).collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, n)| n).collect()
}

/// Like [`match_names`], but also finds the item when a word was misread so badly that no word-by-word compare
/// recognizes it ("5pee[I Potion", "Rune nf Galaxy"): the name that's the most like the whole title, if none
/// of the others comes close.
pub fn find_names(title: &str, names: &[&'static str]) -> Vec<&'static str> {
    let found = match_names(title, names);
    if found.is_empty() { closest_name(title, names).into_iter().collect() } else { found }
}

/// The 34 titles that the macro had skipped by December 2026 scored 0.64 to 0.94 for the right item, at least
/// 0.16 more than for any other one.
const MIN_LIKENESS: f64 = 0.6;
const MIN_LIKENESS_LEAD: f64 = 0.12;

fn closest_name(title: &str, names: &[&'static str]) -> Option<&'static str> {
    // The ending says which size or number it is, so it has to be exactly right.
    let ending = |w: &str| numeral_like(w).then(|| w.replace(['l', '1', '|', '!'], "i"));
    let split = |words: &[&str]| -> (String, String) {
        let mut words: Vec<String> = words.iter().map(|w| w.to_lowercase().replace('a', "o")).collect();
        let end = words.last().filter(|_| words.len() > 1).and_then(|w| ending(w));
        if end.is_some() {
            words.pop();
        }
        (words.concat(), end.unwrap_or_default())
    };
    let words: Vec<&str> = title.split_whitespace().collect();
    // Without the rarity and the "|" before it, which can be an "I" by now.
    let name = match words.as_slice() {
        [name @ .., sep, _] if !name.is_empty() && matches!(*sep, "|" | "I" | "l" | "1") => name,
        [name @ .., last] if !name.is_empty() && is_rarity(&last.to_lowercase().replace('a', "o")) => name,
        all => all,
    };
    let (body, end) = split(name);
    let mut likeness: Vec<(f64, &'static str)> = names
        .iter()
        .map(|n| (split(&n.split_whitespace().collect::<Vec<_>>()), *n))
        .filter(|((_, e), _)| *e == end)
        .map(|((b, _), n)| (strsim::normalized_levenshtein(&b, &body), n))
        .collect();
    likeness.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, name) = *likeness.first()?;
    let next = likeness.get(1).map_or(0.0, |l| l.0);
    (best >= MIN_LIKENESS && best - next >= MIN_LIKENESS_LEAD).then_some(name)
}

/// Which merchant an NPC name read from the dialogue box is ("Mori" -> Mari).
pub fn merchant_from_name(text: &str) -> Option<&'static MerchantInfo> {
    let norm = |s: &str| -> String {
        s.to_lowercase()
            .replace('a', "o")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .map(|c| if matches!(c, 'l' | '1') { 'i' } else { c })
            .collect()
    };
    let words: Vec<String> = text.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    MERCHANTS.iter().find(|m| {
        let want = norm(m.name);
        words.iter().any(|w| *w == want || (want.len() >= 5 && strsim::levenshtein(w, &want) <= 1))
    })
}

/// Turn OCR's look-alikes of 0 inside a number back into digits.
fn digit(c: char) -> Option<u32> {
    match c {
        'o' | 'O' => Some(0),
        _ => c.to_digit(10),
    }
}

/// The first number in `text`, with thousands separators ("6,000" or "6.000") dropped.
pub fn first_number(text: &str) -> Option<u64> {
    let chars: Vec<char> = text.chars().collect();
    let start = chars.iter().position(|c| c.is_ascii_digit())?;
    let mut n: u64 = 0;
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        if let Some(d) = digit(c).filter(|_| c.is_ascii_digit() || i > start) {
            n = n.checked_mul(10)?.checked_add(d as u64)?;
        } else if (c == ',' || c == '.') && chars.get(i + 1).and_then(|&c| digit(c)).is_some() {
            // a thousands separator
        } else {
            break;
        }
        i += 1;
    }
    Some(n)
}

/// What the Purchase button says: "Purchase for (6,000 Coins)" -> 6000 Coins. The currency is
/// `None` when it can't be read.
pub fn parse_price(text: &str) -> Option<(u64, Option<Currency>)> {
    let amount = first_number(text)?;
    let after = text[text.find(|c: char| c.is_ascii_digit())?..].to_lowercase();
    let fuzzy = |word: &str| crate::platform::fuzzy::partial_ratio(&after, word);
    let currency = if fuzzy("void") >= 0.75 {
        Some(Currency::VoidCoins)
    } else {
        let (p, c) = (fuzzy("point"), fuzzy("coin"));
        if p >= 0.75 && p > c {
            Some(Currency::Points)
        } else if c >= 0.75 && c > p {
            Some(Currency::Coins)
        } else {
            None
        }
    };
    Some((amount, currency))
}

/// "Stock Left: 3" -> 3. The shop font's 1 often comes out as "l", "I" or "]".
pub fn parse_stock(text: &str) -> Option<u32> {
    let lower = text.to_lowercase();
    let after = match lower.rfind(':') {
        Some(i) => &lower[i + 1..],
        None => &lower[lower.rfind("left").map(|i| i + 4)?..],
    };
    let t = after.trim();
    if matches!(t, "l" | "i" | "|" | "]" | "!" | "[") {
        return Some(1);
    }
    first_number(t).and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &'static [ShopItem]) -> Vec<&'static str> {
        list.iter().map(|i| i.name).collect()
    }

    #[test]
    fn titles_match_one_item() {
        let mari = names(MARI_SHOP);
        assert_eq!(match_names("Fortune Spoid II | Epic", &mari), ["Fortune Spoid II"]);
        assert_eq!(match_names("Fortune Spoid Il | Epic", &mari), ["Fortune Spoid II"]);
        assert_eq!(match_names("Lucky Potion XL | Legendory", &mari), ["Lucky Potion XL"]);
        assert_eq!(match_names("Lucky Potion | Rore", &mari), ["Lucky Potion"]);
        assert_eq!(match_names("Mixed Potion", &mari), ["Mixed Potion"]);
        assert_eq!(match_names("Geor B | Epic", &mari), ["Gear B"]);
        assert_eq!(match_names("Void Coin | Mythic", &mari), ["Void Coin"]);
        let jester = names(JESTER_SHOP);
        assert_eq!(match_names("Heovenly Potion | Legendory", &jester), ["Heavenly Potion"]);
        assert_eq!(match_names("Rune of Roinstorm", &jester), ["Rune of Rainstorm"]);
        assert_eq!(match_names("Stello's Condle | Rare", &jester), ["Stella's Candle"]);
        assert_eq!(match_names("Strange Potion II", &jester), ["Strange Potion II"]);
        let ex: Vec<&str> = JESTER_EXCHANGE.iter().map(|i| i.name).collect();
        assert_eq!(match_names("Curruptoine", &ex), ["Curruptaine"]);
        assert_eq!(match_names("Hourgloss", &ex), ["Hour Glass"]);
        assert_eq!(match_names("NULL?", &ex), ["NULL?"]);
        assert_eq!(match_names("Eternol Flome", &ex), ["Eternal Flame"]);
    }

    /// When the "|" is read as part of the name, both readings are offered; the price decides.
    #[test]
    fn ambiguous_titles_list_every_reading() {
        let mari = names(MARI_SHOP);
        assert_eq!(match_names("Lucky Potion l Rore", &mari), ["Lucky Potion L", "Lucky Potion"]);
        assert_eq!(match_names("Fortune Spoid II I Epic", &mari), ["Fortune Spoid II", "Fortune Spoid III"]);
        assert!(match_names("Lucky Penny", &mari) == ["Lucky Penny"]);
        assert!(match_names("Something else | Epic", &mari).is_empty());
        assert!(match_names("", &mari).is_empty());
        assert!(match_names("Fortune", &mari).is_empty());
    }

    /// Titles as OCR read them in the live game, which used to be skipped.
    #[test]
    fn badly_misread_titles_find_their_item() {
        let mari = names(MARI_SHOP);
        for (title, item) in [
            ("5pee[I Potinn I Common", "Speed Potion"),
            ("5pee[I Potion I Common", "Speed Potion"),
            ("5pee[I Potion I Uncommon", "Speed Potion"),
            ("5pee[I Potion I Uncornnujn", "Speed Potion"),
            ("5pee[l Potion I Uncornnujn", "Speed Potion"),
            ("Speed Pntinn I Uncommon", "Speed Potion"),
            ("Speerl Potion I Common", "Speed Potion"),
            ("Speerl Potion I Uncommon", "Speed Potion"),
            ("Speerl Potion I Uncornnujn", "Speed Potion"),
            ("5pee[I Potion L I Rare", "Speed Potion L"),
            ("Speed Pntinn L I Rare", "Speed Potion L"),
            ("Speed Pntinn L I Rore", "Speed Potion L"),
            ("Speerl Pntinn L I Rare", "Speed Potion L"),
            ("Speerl Potion L I Rare", "Speed Potion L"),
            ("5pee[I Potion XL I Rare", "Speed Potion XL"),
            ("Speed Pntinn XL I Rare", "Speed Potion XL"),
            ("Speerl Potion XL I Rare", "Speed Potion XL"),
            ("Fortune Gpnid I I Rare", "Fortune Spoid I"),
            ("Fortune Gpnid I I Uncommon", "Fortune Spoid I"),
            ("Fortune Gpnid II I Epic", "Fortune Spoid II"),
            ("Fortune Gpnid II I Rare", "Fortune Spoid II"),
            ("For tune Gpoid II I Rare", "Fortune Spoid II"),
            ("Fortune Gpnid III I Epic", "Fortune Spoid III"),
        ] {
            assert_eq!(find_names(title, &mari), [item], "{title}");
        }
        let jester = names(JESTER_SHOP);
        for (title, item) in [
            ("Speerl Potion I Common", "Speed Potion"),
            ("Merchant Trncl<er I Epic", "Merchant Tracker"),
            ("Random Potion 5ncI< I Epic", "Random Potion Sack"),
            ("Rundnm Potion 5ncI< I Epic", "Random Potion Sack"),
            ("Rune nf Everything I Legendary", "Rune of Everything"),
            ("Rune nf Everything I Leoen[lary", "Rune of Everything"),
            ("Rune nf Everything I Leoenclary", "Rune of Everything"),
            ("Rune nf Frost I Common", "Rune of Frost"),
            ("Rune nf Galaxy I Rore", "Rune of Galaxy"),
            ("Rune nf Hell I Rare", "Rune of Hell"),
            ("Rune nf Nothing I Epic", "Rune of Nothing"),
            ("Rune nf Wind I Conuuon", "Rune of Wind"),
        ] {
            assert_eq!(find_names(title, &jester), [item], "{title}");
        }
        // Another size, another item, or nothing to go by.
        assert!(find_names("5pee[I Potion II I Rare", &mari).is_empty());
        assert!(find_names("Something else | Epic", &mari).is_empty());
        assert!(find_names("Set to Max", &mari).is_empty());
        assert!(find_names("Rune nf I Rare", &jester).is_empty());
        assert!(find_names("I Rare", &jester).is_empty());
        assert!(find_names("", &jester).is_empty());
    }

    #[test]
    fn catalog_names_stay_distinct_when_read_with_the_game_font() {
        for list in [MARI_SHOP, JESTER_SHOP, RIN_SHOP] {
            let all = names(list);
            for n in &all {
                assert_eq!(match_names(n, &all)[0], *n, "{n}");
                let alike = closest_name(&format!("{n} | Rare"), &all);
                assert!(alike.is_none_or(|a| a == *n), "{n} passes for {alike:?}");
            }
        }
        let ex: Vec<&str> = JESTER_EXCHANGE.iter().map(|i| i.name).collect();
        for n in &ex {
            assert_eq!(match_names(n, &ex), [*n], "{n}");
        }
    }

    #[test]
    fn merchant_names() {
        assert_eq!(merchant_from_name("Mori").map(|m| m.name), Some("Mari"));
        assert_eq!(merchant_from_name("Jester").map(|m| m.name), Some("Jester"));
        assert_eq!(merchant_from_name("Jestor").map(|m| m.name), Some("Jester"));
        assert_eq!(merchant_from_name("Rin").map(|m| m.name), Some("Rin"));
        assert_eq!(merchant_from_name("Rln").map(|m| m.name), Some("Rin"));
        assert!(merchant_from_name("Jake").is_none());
        assert!(merchant_from_name("Stello").is_none());
        assert!(merchant_from_name("").is_none());
    }

    #[test]
    fn prices() {
        assert_eq!(parse_price("Purchose for (6,000 Coins)"), Some((6000, Some(Currency::Coins))));
        assert_eq!(parse_price("Purchase for (1,000 Points)"), Some((1000, Some(Currency::Points))));
        assert_eq!(parse_price("Purchase for (5 Void Coins)"), Some((5, Some(Currency::VoidCoins))));
        assert_eq!(parse_price("Purchase for (77,777 Coins)"), Some((77777, Some(Currency::Coins))));
        assert_eq!(parse_price("Purchase for (6.0O0 Coins)"), Some((6000, Some(Currency::Coins))));
        assert_eq!(parse_price("Purchase for (500,000 Coins)"), Some((500_000, Some(Currency::Coins))));
        assert_eq!(parse_price("Purchase for (12 ????)").map(|p| p.1), Some(None));
        assert_eq!(parse_price("Purchase for"), None);
        assert_eq!(first_number("x18 Points in Total"), Some(18));
        assert_eq!(first_number("x1,250 Points in Total"), Some(1250));
    }

    #[test]
    fn stock() {
        assert_eq!(parse_stock("Stock Left: 3"), Some(3));
        assert_eq!(parse_stock("Stock Left: 25"), Some(25));
        assert_eq!(parse_stock("Stock Left: l"), Some(1));
        assert_eq!(parse_stock("Stock Left: ]"), Some(1));
        assert_eq!(parse_stock("Stock Left 0"), Some(0));
        assert_eq!(parse_stock("Stock"), None);
    }

    #[test]
    fn currency_labels() {
        assert_eq!(Currency::Coins.amount(6000), "6,000 Coins");
        assert_eq!(Currency::Points.amount(1), "1 Point");
        assert_eq!(Currency::VoidCoins.amount(5), "5 Void Coins");
    }
}
