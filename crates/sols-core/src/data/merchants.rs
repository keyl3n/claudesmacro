//! Merchant table: log asset ids (hosts-file trick), chat arrival text + color (OCR), embed color.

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
}

pub const MERCHANTS: &[MerchantInfo] = &[
    MerchantInfo {
        name: "Mari",
        asset_ids: &["18247165978"],
        chat_text: "[Merchant]: Mari has arrived on the island...",
        chat_rgb: [255, 255, 255],
        embed_color: 0xFF82AB,
    },
    MerchantInfo {
        name: "Jester",
        asset_ids: &["18247420806"],
        chat_text: "[Merchant]: Jester has arrived on the island!!",
        chat_rgb: [145, 67, 255],
        embed_color: 0xA352FF,
    },
    MerchantInfo {
        name: "Rin",
        asset_ids: &["97148159887178"],
        chat_text: "[Merchant]: Rin has arrived on the island!!",
        chat_rgb: [255, 138, 68],
        embed_color: 0xFF9F1C,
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
