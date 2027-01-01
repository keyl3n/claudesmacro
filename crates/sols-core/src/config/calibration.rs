//! Screen calibration: named points/regions stored as fractions (0..1) of the Roblox client area,
//! so they survive window moves and resizes (EndSol `coordinates.py` model).
//!
//! Presets are pixel coordinates measured on a 1920x1080 monitor, relative to that monitor's
//! top-left corner. Applying a preset adds the origin of the monitor that currently holds the
//! Roblox window and converts to client-normalized values using the live client rectangle.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalKind {
    Point,
    Region,
}

#[derive(Debug)]
pub struct CalKey {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: CalKind,
}

macro_rules! p {
    ($k:literal, $l:literal, $g:literal) => {
        CalKey { key: $k, label: $l, group: $g, kind: CalKind::Point }
    };
}
macro_rules! r {
    ($k:literal, $l:literal, $g:literal) => {
        CalKey { key: $k, label: $l, group: $g, kind: CalKind::Region }
    };
}

/// Every calibration key the macro uses.
pub const KEYS: &[CalKey] = &[
    // General UI
    p!("collections_button", "Collections button (left menu)", "General"),
    p!("exit_collections_button", "Collections close button", "General"),
    p!("menu_button", "Menu button (left menu, 6th)", "General"),
    p!("reconnect_start_button", "Start button (title screen)", "General"),
    p!("chat_hover_pos", "Chat hover point", "General"),
    r!("chat_tab_ocr_pos", "Chat tab text (OCR)", "General"),
    p!("chat_close_button", "Chat close button", "General"),
    r!("chat_box_ocr_pos", "Chat messages (OCR, merchant detection)", "General"),
    r!("autoroll_status_region", "Auto Roll ON/OFF text (OCR)", "General"),
    p!("autoroll_toggle_button", "Auto Roll button", "General"),
    r!("notifications_region", "Notifications, bottom right (OCR, redeemed codes)", "General"),
    // Redeeming codes
    p!("settings_open_button", "Settings button (in menu)", "Redeem Codes"),
    p!("settings_misc_tab", "Settings: Miscellaneous tab", "Redeem Codes"),
    p!("redeem_open_button", "Settings: Redeem Code \"Open\" button", "Redeem Codes"),
    p!("redeem_code_box", "Code box", "Redeem Codes"),
    p!("redeem_button", "Redeem button", "Redeem Codes"),
    p!("redeem_close_button", "Redeem window: close button (X)", "Redeem Codes"),
    // Inventory
    p!("inventory_menu", "Inventory button (left menu)", "Inventory"),
    p!("items_tab", "Items tab", "Inventory"),
    p!("search_bar", "Search box", "Inventory"),
    r!("inventory_tabs_ocr_region", "Gears / Items tab names (OCR, open check)", "Inventory"),
    r!("inventory_list_region", "Item list (scroll check for screenshots)", "Inventory"),
    p!("first_item_inventory_slot_pos", "First item slot", "Inventory"),
    r!("first_item_slot_ocr_pos", "First item slot (OCR check)", "Inventory"),
    p!("amount_box", "Amount box", "Inventory"),
    p!("use_button", "Use button", "Inventory"),
    r!("item_description_region", "Item description, below Use (OCR, ??? potions)", "Inventory"),
    p!("inventory_close_button", "Inventory close button", "Inventory"),
    // Aura storage
    p!("aura_menu", "Aura storage button (left menu)", "Auras"),
    p!("aura_search_bar", "Aura search box", "Auras"),
    p!("aura_regular_tab", "Regular tab", "Auras"),
    p!("aura_special_tab", "Special tab", "Auras"),
    r!("aura_tabs_ocr_region", "Regular / Special tab names (OCR, open check)", "Auras"),
    r!("aura_list_region", "Aura list (scroll check for screenshots)", "Auras"),
    p!("first_aura_slot_pos", "First aura slot", "Auras"),
    p!("equip_aura_button", "Equip / Unequip button", "Auras"),
    p!("aura_close_button", "Aura storage close button", "Auras"),
    r!("aura_upgrade_button", "Storage Upgrade button, with its price", "Auras"),
    r!("coins_region", "Your Coins, bottom left corner (only the number)", "Auras"),
    // Daily quests
    p!("quest_menu", "Quests button (left menu)", "Quests"),
    p!("quest1_button", "Daily quest 1", "Quests"),
    p!("quest2_button", "Daily quest 2", "Quests"),
    p!("quest3_button", "Daily quest 3", "Quests"),
    p!("claim_quest_button", "Daily quest Claim button", "Quests"),
    r!("daily_quest1_ocr_region", "Daily quest 1 text (OCR)", "Quests"),
    r!("daily_quest2_ocr_region", "Daily quest 2 text (OCR)", "Quests"),
    r!("daily_quest3_ocr_region", "Daily quest 3 text (OCR)", "Quests"),
    p!("daily_reroll_button", "Daily quest Reroll button", "Quests"),
    r!("daily_reroll_ocr_region", "Reroll button text (OCR: free vs Buy Reroll)", "Quests"),
    // Season pass
    p!("season_pass_open_button", "Season Pass button (in menu)", "Season Pass"),
    p!("season_pass_claim_all_button", "Season Pass Claim All", "Season Pass"),
    p!("season_pass_close_button", "Season Pass close button", "Season Pass"),
    r!("daily_rewards_title_region", "Daily Rewards window title (OCR)", "Season Pass"),
    p!("daily_rewards_claim_button", "Daily Rewards Claim button", "Season Pass"),
    p!("daily_rewards_close_button", "Daily Rewards close button (X)", "Season Pass"),
    // Quest board
    r!("quest_board_ocr_region", "Quest name (OCR)", "Quest Board"),
    r!("quest_board_claim_region", "Claim/Complete text (OCR)", "Quest Board"),
    p!("quest_board_accept_button", "Accept button", "Quest Board"),
    p!("quest_board_dismiss_button", "Dismiss button", "Quest Board"),
    p!("quest_board_claim_button", "Claim button", "Quest Board"),
    p!("quest_board_right_arrow", "Next quest arrow", "Quest Board"),
    p!("quest_board_close_button", "Close button (required)", "Quest Board"),
    // Stella's cauldron
    r!("cauldron_title_region", "Workshop title, top right (OCR, open check)", "Crafting"),
    p!("potion_items_tab", "Potions tab", "Crafting"),
    p!("potion_search_bar", "Potion search box", "Crafting"),
    p!("potion_first_potion_slot_pos", "First potion slot", "Crafting"),
    p!("potion_auto_add_button", "Auto Add button", "Crafting"),
    r!("potion_auto_state_region", "Auto Add button color (state)", "Crafting"),
    p!("potion_recipe_button", "Recipe button", "Crafting"),
    p!("potion_add_everything_button", "Add Everything button", "Crafting"),
    p!("potion_add_cancel_button", "Add Ingredients close (X)", "Crafting"),
    p!("potion_craft_button", "Craft button", "Crafting"),
    p!("potion_close_button", "Cauldron close button", "Crafting"),
    // Jake's Workshop
    r!("jake_title_region", "Workshop title (OCR, open check)", "Jake's Workshop"),
    p!("jake_gear_tab", "Gear tab", "Jake's Workshop"),
    p!("jake_aura_tab", "Aura tab", "Jake's Workshop"),
    p!("jake_item_tab", "Item tab", "Jake's Workshop"),
    p!("jake_search_bar", "Search box", "Jake's Workshop"),
    r!("jake_first_slot_region", "First recipe in the list (whole box, OCR)", "Jake's Workshop"),
    r!("jake_recipe_name_region", "Name of the selected recipe, top left (OCR)", "Jake's Workshop"),
    p!("jake_recipe_button", "Open Recipe button", "Jake's Workshop"),
    p!("jake_add_everything_button", "Add Everything button", "Jake's Workshop"),
    p!("jake_craft_button", "Craft button", "Jake's Workshop"),
    p!("jake_add_cancel_button", "Add Ingredients close (X)", "Jake's Workshop"),
    p!("jake_close_button", "Workshop close button (X)", "Jake's Workshop"),
    // Memory Match
    r!("memory_match_button_region", "Start Memory Match button, with its text (OCR)", "Memory Match"),
    p!("memory_match_cancel_button", "Start window: close button (X)", "Memory Match"),
    r!("memory_match_board_region", "The board (its whole frame, with the 20 cards)", "Memory Match"),
    p!("memory_match_close_button", "Close button under the finished board", "Memory Match"),
    // Fischl
    r!("fischl_title_region", "Window title \"Daily Shop\" (OCR)", "Fischl"),
    r!("fischl_cards_region", "The three cards (all of them together)", "Fischl"),
    r!("fischl_next_region", "Arrow on the right, to the next page", "Fischl"),
    r!("fischl_previous_region", "Arrow on the left, to the page before", "Fischl"),
    p!("fischl_close_button", "Close button (X)", "Fischl"),
    r!("points_region", "Your Points, bottom left corner (only the number)", "Fischl"),
    // Christmas Roulette
    r!("roulette_title_region", "Window title \"Christmas Roulette\" (OCR)", "Christmas"),
    r!("roulette_roll_button", "Roll button", "Christmas"),
    p!("roulette_close_button", "Close button (X)", "Christmas"),
    r!("roulette_reward_region", "Name of the prize, under its picture on the right (OCR)", "Christmas"),
    // Fishing
    p!("fishing_click_position", "Fish / cast button", "Fishing"),
    p!("fishing_detect_pixel", "Reel icon (diamond right of \"Click / Touch Screen to Reel\")", "Fishing"),
    r!("fishing_bar_region", "Reel bar (the bar with the moving zone)", "Fishing"),
    p!("fishing_park_pos", "Mouse park point while reeling", "Fishing"),
    p!("fishing_close_button_pos", "Catch result close button", "Fishing"),
    p!("fishing_flarg_dialogue_box", "Captain Flarg dialogue box", "Fishing"),
    p!("fishing_shop_open_button", "Flarg: open shop option", "Fishing"),
    p!("fishing_shop_sell_tab", "Shop: Sell tab", "Fishing"),
    p!("fishing_shop_first_fish", "Shop: first fish", "Fishing"),
    p!("fishing_shop_sell_all_button", "Shop: Sell All / Purchase (same place)", "Fishing"),
    p!("fishing_confirm_sell_all_button", "Shop: confirm sell", "Fishing"),
    r!("fishing_shop_fish_region", "Shop: fish list (empty check)", "Fishing"),
    p!("fishing_shop_close_button", "Shop: close", "Fishing"),
    p!("fishing_shop_buy_tab", "Shop: Buy tab", "Fishing"),
    r!("fishing_shop_title_region", "Shop: window title (OCR)", "Fishing"),
    r!("fishing_shop_points_region", "Shop: your Fish Points (OCR)", "Fishing"),
    r!("fishing_shop_items_region", "Shop: list of items for sale", "Fishing"),
    r!("fishing_shop_item_name_region", "Shop: name of the selected item (OCR)", "Fishing"),
    r!("fishing_purchase_title_region", "Confirm Purchase: title (OCR)", "Fishing"),
    p!("fishing_purchase_amount_box", "Confirm Purchase: amount box", "Fishing"),
    r!("fishing_purchase_limit_region", "Confirm Purchase: \"1 / 1,000\" (OCR)", "Fishing"),
    r!("fishing_purchase_button", "Confirm Purchase: buy button, with its price", "Fishing"),
    p!("fishing_purchase_close_button", "Confirm Purchase: close button (X)", "Fishing"),
    // Quest helpers (Resonance / Delivery)
    p!("grail_offer_button", "Grail: offer button", "Quest Helpers"),
    p!("npc_dialogue_box", "NPC dialogue box (click to skip)", "Quest Helpers"),
    r!("npc_dialogue_options_region", "NPC dialogue option buttons (whole row)", "Quest Helpers"),
    // Merchants (automatic purchasing; also uses the two NPC dialogue entries above)
    r!("npc_name_ocr_region", "NPC name in the dialogue box (OCR)", "Merchants"),
    r!("merchant_shop_title_region", "Shop window title (OCR)", "Merchants"),
    r!("merchant_item_name_region", "Item name, e.g. \"Fortune Spoid II | Epic\" (OCR)", "Merchants"),
    r!("merchant_stock_region", "Stock Left (OCR)", "Merchants"),
    r!("merchant_amount_box", "Amount box", "Merchants"),
    p!("merchant_set_max_button", "Set to Max button", "Merchants"),
    r!("merchant_purchase_button", "Purchase / Exchange button, with its text", "Merchants"),
    r!("merchant_item_tabs_region", "Row of item buttons (all 5)", "Merchants"),
    p!("merchant_shop_close_button", "Shop close button (X)", "Merchants"),
    p!("jester_exchange_set_max_button", "Item Exchanger: Set to Max", "Merchants"),
    r!("jester_exchange_points_region", "Item Exchanger: \"Points in Total\" (OCR)", "Merchants"),
];

pub fn key_info(key: &str) -> Option<&'static CalKey> {
    KEYS.iter().find(|k| k.key == key)
}

/// What the Calibration page calls this place.
pub fn label(key: &str) -> &str {
    key_info(key).map_or(key, |i| i.label)
}

/// For a task that needs this place.
pub fn not_set(key: &str) -> String {
    let group = key_info(key).map_or("?", |i| i.group);
    format!("'{}' isn't set yet (Calibration page, {group} group)", label(key))
}

pub fn groups() -> Vec<&'static str> {
    let mut out: Vec<&str> = Vec::new();
    for k in KEYS {
        if !out.contains(&k.group) {
            out.push(k.group);
        }
    }
    out
}

pub struct Preset {
    pub name: &'static str,
    pub monitor_w: i32,
    pub monitor_h: i32,
    /// Measured with Roblox in fullscreen. Otherwise in a maximized window.
    pub fullscreen: bool,
    /// `[x, y]` points or `[x, y, w, h]` regions, relative to the monitor's top-left corner.
    pub values: &'static [(&'static str, &'static [i32])],
}

/// How well a [`Preset`] suits the Roblox window. Its places are pixels on the monitor, so they're only right for a
/// window of the size it was measured with. In a smaller one they'd be saved as the wrong part of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Yes,
    /// The window fills its monitor, but isn't the size the preset was made for: near enough to start with.
    Roughly,
    /// What to do first.
    No(&'static str),
}

impl Preset {
    /// `maximized` is what the system says, where it can.
    pub fn fit(&self, client: Rect, monitor: Rect, maximized: bool) -> Fit {
        let size = (client.w, client.h);
        // With a dock or the taskbar at the side, a maximized window isn't as wide as the monitor.
        let fills = maximized && client.w * 10 >= monitor.w * 9 && client.h * 10 > monitor.h * 8;
        let known = fullscreen(size, monitor);
        match known.or(fills.then_some(false)) {
            None if self.fullscreen => Fit::No("Put Roblox in fullscreen first (F11)."),
            None => Fit::No("Maximize the Roblox window first."),
            Some(false) if self.fullscreen => Fit::No("This preset is for fullscreen. Press F11 in Roblox first."),
            Some(true) if !self.fullscreen => Fit::No(
                "Roblox is in fullscreen. Press F11 in Roblox and maximize its window, or use the preset for fullscreen.",
            ),
            Some(_) if known.is_some() && (monitor.w, monitor.h) == (self.monitor_w, self.monitor_h) => Fit::Yes,
            Some(_) => Fit::Roughly,
        }
    }
}

pub const DEFAULT_PRESET: &str = "1920x1080 Windowed (maximized) 100%";

/// Noteab-Macro `assets/macro_calibs_preset.json`, "1920x1080 / 100% / Windowed" (+ aliases).
pub const PRESET_WINDOWED_1080: Preset = Preset {
    name: DEFAULT_PRESET,
    monitor_w: 1920,
    monitor_h: 1080,
    fullscreen: false,
    values: &[
        ("collections_button", &[34, 446]),
        ("exit_collections_button", &[376, 152]),
        ("menu_button", &[35, 659]),
        ("reconnect_start_button", &[265, 952]),
        ("chat_hover_pos", &[60, 209]),
        ("chat_tab_ocr_pos", &[247, 86, 231, 34]),
        ("chat_close_button", &[138, 59]),
        ("chat_box_ocr_pos", &[10, 124, 470, 255]),
        ("inventory_menu", &[33, 501]),
        ("items_tab", &[1271, 324]),
        ("search_bar", &[809, 353]),
        ("first_item_inventory_slot_pos", &[849, 467]),
        ("first_item_slot_ocr_pos", &[804, 418, 91, 91]),
        ("amount_box", &[568, 568]),
        ("use_button", &[678, 567]),
        // Measured on a screenshot of the inventory with a ??? potion selected (January 2027).
        ("item_description_region", &[486, 600, 277, 191]),
        ("inventory_close_button", &[1414, 285]),
        ("aura_menu", &[32, 395]),
        ("aura_search_bar", &[823, 353]),
        ("first_aura_slot_pos", &[819, 423]),
        ("equip_aura_button", &[622, 622]),
        ("aura_close_button", &[1414, 285]),
        // Measured on screenshots of the Aura Storage and the inventory (November 2026, game
        // version 5.103). Both windows share the frame: tabs, search box and list line up.
        ("aura_regular_tab", &[937, 327]),
        ("aura_special_tab", &[1270, 327]),
        ("aura_tabs_ocr_region", &[800, 317, 600, 23]),
        ("aura_list_region", &[782, 384, 650, 402]),
        // Measured on a screenshot of the Aura Storage (December 2026).
        ("aura_upgrade_button", &[497, 749, 256, 32]),
        ("coins_region", &[42, 1003, 150, 26]),
        ("inventory_tabs_ocr_region", &[800, 317, 600, 23]),
        ("inventory_list_region", &[782, 384, 650, 402]),
        ("quest_menu", &[32, 608]),
        ("quest1_button", &[1096, 521]),
        ("quest2_button", &[1101, 585]),
        ("quest3_button", &[1098, 664]),
        ("claim_quest_button", &[625, 757]),
        ("daily_quest1_ocr_region", &[795, 498, 575, 52]),
        ("daily_quest2_ocr_region", &[795, 572, 575, 52]),
        ("daily_quest3_ocr_region", &[795, 646, 575, 52]),
        ("daily_reroll_button", &[624, 561]),
        ("daily_reroll_ocr_region", &[494, 546, 260, 36]),
        // Measured on a webhook screenshot of the Daily Rewards window over the RNG Pass
        // (November 2026).
        ("daily_rewards_title_region", &[800, 373, 320, 32]),
        ("daily_rewards_claim_button", &[960, 660]),
        ("daily_rewards_close_button", &[1417, 387]),
        ("cauldron_title_region", &[1500, 177, 292, 34]),
        ("potion_items_tab", &[1527, 233]),
        ("potion_search_bar", &[1487, 273]),
        ("potion_first_potion_slot_pos", &[1622, 359]),
        ("potion_recipe_button", &[200, 792]),
        ("potion_auto_add_button", &[406, 789]),
        ("fishing_bar_region", &[759, 735, 404, 20]),
        ("fishing_detect_pixel", &[1177, 809]),
        ("fishing_click_position", &[846, 800]),
        ("fishing_close_button_pos", &[1108, 337]),
        ("fishing_flarg_dialogue_box", &[795, 809]),
        ("fishing_shop_open_button", &[685, 901]),
        ("fishing_shop_sell_tab", &[1311, 316]),
        ("fishing_shop_close_button", &[1461, 273]),
        ("fishing_shop_first_fish", &[834, 410]),
        ("fishing_shop_sell_all_button", &[668, 776]),
        ("fishing_confirm_sell_all_button", &[832, 595]),
        // Measured on screenshots of the Buy tab and its Confirm Purchase window (December 2026).
        ("fishing_shop_buy_tab", &[934, 315]),
        ("fishing_shop_title_region", &[436, 258, 240, 36]),
        ("fishing_shop_points_region", &[1242, 259, 165, 33]),
        ("fishing_shop_items_region", &[753, 336, 731, 470]),
        ("fishing_shop_item_name_region", &[445, 612, 292, 44]),
        ("fishing_purchase_title_region", &[830, 378, 260, 34]),
        ("fishing_purchase_amount_box", &[1116, 498]),
        ("fishing_purchase_limit_region", &[1030, 530, 173, 40]),
        ("fishing_purchase_button", &[989, 576, 256, 46]),
        ("fishing_purchase_close_button", &[1258, 394]),
        ("npc_dialogue_box", &[960, 760]),
        ("npc_dialogue_options_region", &[540, 880, 840, 48]),
        // Measured on Mari's dialogue and shop (November 2026). The Item Exchanger entries are
        // placed from the wiki's screenshot of it, on the same window frame as the shop.
        ("npc_name_ocr_region", &[745, 672, 420, 42]),
        ("merchant_shop_title_region", &[1150, 326, 390, 26]),
        ("merchant_item_name_region", &[1108, 364, 700, 32]),
        ("merchant_stock_region", &[898, 549, 172, 20]),
        ("merchant_amount_box", &[875, 589, 352, 31]),
        ("merchant_set_max_button", &[1339, 604]),
        ("merchant_purchase_button", &[876, 628, 606, 47]),
        ("merchant_item_tabs_region", &[869, 689, 950, 44]),
        ("merchant_shop_close_button", &[1808, 339]),
        ("jester_exchange_set_max_button", &[1596, 604]),
        ("jester_exchange_points_region", &[1240, 588, 245, 32]),
        // Measured in the game, version 5.119 (December 2026).
        ("jake_title_region", &[1500, 177, 292, 34]),
        ("jake_gear_tab", &[1495, 234]),
        ("jake_aura_tab", &[1646, 234]),
        ("jake_item_tab", &[1797, 234]),
        ("jake_search_bar", &[1646, 273]),
        ("jake_first_slot_region", &[1436, 301, 420, 116]),
        ("jake_recipe_name_region", &[70, 257, 400, 38]),
        ("jake_recipe_button", &[204, 797]),
        ("jake_add_everything_button", &[847, 669]),
        ("jake_craft_button", &[1073, 669]),
        ("jake_add_cancel_button", &[1174, 390]),
        ("jake_close_button", &[1851, 194]),
        ("memory_match_button_region", &[680, 583, 560, 45]),
        ("memory_match_cancel_button", &[1233, 448]),
        ("memory_match_board_region", &[604, 277, 712, 508]),
        ("memory_match_close_button", &[960, 814]),
        // Measured in the game, versions 5.148 and 5.149 (January 2027).
        ("fischl_title_region", &[850, 331, 220, 30]),
        ("fischl_cards_region", &[593, 365, 733, 365]),
        ("fischl_next_region", &[1375, 530, 32, 36]),
        ("fischl_previous_region", &[513, 530, 32, 36]),
        ("fischl_close_button", &[1315, 344]),
        ("points_region", &[42, 967, 150, 26]),
        ("roulette_title_region", &[840, 687, 240, 30]),
        ("roulette_roll_button", &[851, 777, 218, 43]),
        ("roulette_close_button", &[1163, 700]),
        ("roulette_reward_region", &[1350, 904, 172, 28]),
        ("autoroll_status_region", &[681, 924, 148, 50]),
        ("autoroll_toggle_button", &[758, 950]),
        ("season_pass_open_button", &[960, 438]),
        ("season_pass_claim_all_button", &[1258, 486]),
        ("season_pass_close_button", &[1326, 343]),
        ("quest_board_ocr_region", &[1505, 248, 368, 75]),
        ("quest_board_claim_region", &[1508, 774, 180, 59]),
        ("quest_board_accept_button", &[1601, 803]),
        ("quest_board_dismiss_button", &[1781, 803]),
        ("quest_board_claim_button", &[1601, 803]),
        ("quest_board_right_arrow", &[1361, 531]),
        ("quest_board_close_button", &[960, 900]),
        ("potion_auto_state_region", &[357, 784, 102, 22]),
        ("potion_add_everything_button", &[847, 669]),
        ("potion_add_cancel_button", &[1174, 390]),
        ("potion_craft_button", &[1073, 669]),
        ("potion_close_button", &[1851, 194]),
        ("settings_open_button", &[960, 575]),
        ("settings_misc_tab", &[1266, 374]),
        ("redeem_open_button", &[1240, 544]),
        ("redeem_code_box", &[960, 528]),
        ("redeem_button", &[960, 582]),
        ("redeem_close_button", &[1233, 474]),
        ("notifications_region", &[1523, 563, 390, 330]),
    ],
};

/// Noteab "1920x1080 / 100% / Fullscreen" (+ EndSol auto-roll defaults).
pub const PRESET_FULLSCREEN_1080: Preset = Preset {
    name: "1920x1080 Fullscreen 100%",
    monitor_w: 1920,
    monitor_h: 1080,
    fullscreen: true,
    values: &[
        ("collections_button", &[35, 463]),
        ("exit_collections_button", &[386, 126]),
        ("menu_button", &[36, 678]),
        ("reconnect_start_button", &[244, 1003]),
        ("chat_hover_pos", &[70, 192]),
        ("chat_tab_ocr_pos", &[242, 62, 241, 40]),
        ("chat_close_button", &[140, 35]),
        ("chat_box_ocr_pos", &[8, 101, 474, 269]),
        ("autoroll_status_region", &[689, 976, 133, 29]),
        ("autoroll_toggle_button", &[761, 986]),
        ("inventory_menu", &[32, 515]),
        ("items_tab", &[1272, 337]),
        ("search_bar", &[828, 369]),
        ("first_item_inventory_slot_pos", &[846, 480]),
        ("first_item_slot_ocr_pos", &[805, 433, 87, 89]),
        ("amount_box", &[566, 577]),
        ("use_button", &[687, 581]),
        // Calculated from the windowed place above: the inventory has the same size, in the middle of the screen.
        ("item_description_region", &[486, 608, 277, 191]),
        ("inventory_close_button", &[1413, 301]),
        ("aura_menu", &[28, 401]),
        ("aura_search_bar", &[809, 361]),
        ("first_aura_slot_pos", &[821, 437]),
        ("equip_aura_button", &[623, 637]),
        ("aura_close_button", &[1413, 301]),
        ("quest_menu", &[38, 624]),
        ("quest1_button", &[1100, 524]),
        ("quest2_button", &[1104, 595]),
        ("quest3_button", &[1101, 677]),
        ("claim_quest_button", &[618, 770]),
        // Calculated from the windowed place above, like Jake's.
        ("cauldron_title_region", &[1474, 164, 310, 36]),
        ("potion_items_tab", &[1507, 227]),
        ("potion_search_bar", &[1448, 264]),
        ("potion_first_potion_slot_pos", &[1624, 353]),
        ("potion_recipe_button", &[212, 822]),
        ("potion_auto_add_button", &[430, 821]),
        ("fishing_bar_region", &[759, 762, 404, 20]),
        ("fishing_detect_pixel", &[1177, 836]),
        ("fishing_click_position", &[850, 835]),
        ("fishing_close_button_pos", &[1112, 342]),
        ("fishing_flarg_dialogue_box", &[764, 824]),
        ("fishing_shop_open_button", &[629, 942]),
        ("fishing_shop_sell_tab", &[1301, 314]),
        ("fishing_shop_close_button", &[1461, 273]),
        ("fishing_shop_first_fish", &[835, 408]),
        ("fishing_shop_sell_all_button", &[665, 804]),
        ("fishing_confirm_sell_all_button", &[795, 619]),
        ("fishing_shop_fish_region", &[770, 440, 413, 164]),
        // Calculated from the windowed places above: the game scales its windows with the height.
        ("jake_title_region", &[1474, 164, 310, 36]),
        ("jake_gear_tab", &[1469, 224]),
        ("jake_aura_tab", &[1629, 224]),
        ("jake_item_tab", &[1789, 224]),
        ("jake_search_bar", &[1629, 265]),
        ("jake_first_slot_region", &[1406, 295, 446, 123]),
        ("jake_recipe_name_region", &[74, 248, 425, 40]),
        ("jake_recipe_button", &[217, 822]),
        ("jake_add_everything_button", &[840, 686]),
        ("jake_craft_button", &[1080, 686]),
        ("jake_add_cancel_button", &[1187, 390]),
        ("jake_close_button", &[1847, 182]),
        ("memory_match_button_region", &[663, 595, 595, 48]),
        ("memory_match_cancel_button", &[1250, 451]),
        ("memory_match_board_region", &[582, 270, 756, 539]),
        ("memory_match_close_button", &[960, 840]),
        // Measured in the game, version 5.149 (January 2027).
        ("npc_dialogue_box", &[960, 783]),
        ("npc_dialogue_options_region", &[514, 910, 892, 51]),
        ("fischl_title_region", &[846, 333, 228, 31]),
        ("fischl_cards_region", &[580, 367, 758, 379]),
        ("fischl_next_region", &[1391, 537, 33, 38]),
        ("fischl_previous_region", &[496, 537, 33, 38]),
        ("fischl_close_button", &[1327, 346]),
        ("coins_region", &[42, 1041, 150, 26]),
        ("points_region", &[42, 1004, 150, 26]),
        ("roulette_title_region", &[840, 714, 240, 30]),
        ("roulette_roll_button", &[851, 804, 218, 43]),
        ("roulette_close_button", &[1163, 728]),
        // Calculated: the window above keeps its size in fullscreen.
        ("roulette_reward_region", &[1350, 939, 172, 28]),
        ("settings_open_button", &[960, 586]),
        ("settings_misc_tab", &[1285, 373]),
        ("redeem_open_button", &[1257, 553]),
        ("redeem_code_box", &[960, 536]),
        ("redeem_button", &[960, 594]),
        ("redeem_close_button", &[1250, 479]),
        ("notifications_region", &[1498, 573, 414, 350]),
    ],
};

pub const PRESETS: &[&Preset] = &[&PRESET_WINDOWED_1080, &PRESET_FULLSCREEN_1080];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().copied().find(|p| p.name == name)
}

/// A rectangle in screen (virtual-desktop) pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn is_valid(&self) -> bool {
        self.w > 0 && self.h > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NRegion {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Calibration {
    /// Name of the last applied preset.
    pub preset: String,
    /// Preset to apply as soon as a Roblox window is found (first run).
    pub pending_preset: Option<String>,
    /// The preset was filled in for a window it only roughly suits ([`Fit::Roughly`]), and the user hasn't said that
    /// the places are right.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchecked: bool,
    /// Client size the calibration was made on (to warn on size changes).
    pub reference_client: Option<(i32, i32)>,
    pub points: BTreeMap<String, NPoint>,
    pub regions: BTreeMap<String, NRegion>,
    /// Keys of `preset` this calibration has already been given (applied or topped up). A later
    /// version that adds keys to the preset fills in only the keys missing here, so it never
    /// overwrites a key the user moved and never brings back one the user cleared.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub preset_keys: BTreeSet<String>,
}

/// Whether a client area of this size is fullscreen (true) or a maximized window (false) on a monitor. `None`
/// for any other size.
fn fullscreen((w, h): (i32, i32), monitor: Rect) -> Option<bool> {
    // A maximized window is as wide as the monitor and misses only its title bar and the taskbar.
    let maximized = h < monitor.h && h * 10 > monitor.h * 8;
    (w == monitor.w && (h == monitor.h || maximized)).then_some(h == monitor.h)
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

impl Calibration {
    pub fn is_set(&self, key: &str) -> bool {
        self.points.contains_key(key) || self.regions.contains_key(key)
    }

    /// Whether the calibration was made with Roblox in fullscreen, going by the size it was made at. `None` when
    /// that doesn't say.
    pub fn made_in_fullscreen(&self, monitor: Rect) -> Option<bool> {
        fullscreen(self.reference_client?, monitor)
    }

    /// Whether Roblox is in the window mode the calibration was made in, so that a preset's places are right
    /// for it. Also true when the calibration doesn't say which one that was.
    pub fn fits(&self, client: Rect, monitor: Rect) -> bool {
        let made_in = self.made_in_fullscreen(monitor);
        made_in.is_none() || made_in == fullscreen((client.w, client.h), monitor)
    }

    /// Screen position of a calibrated point inside `client`.
    pub fn point(&self, key: &str, client: Rect) -> Option<(i32, i32)> {
        let p = self.points.get(key)?;
        Some((client.x + (p.x * client.w as f64).round() as i32, client.y + (p.y * client.h as f64).round() as i32))
    }

    /// Screen rectangle of a calibrated region inside `client`.
    pub fn region(&self, key: &str, client: Rect) -> Option<Rect> {
        let r = self.regions.get(key)?;
        Some(Rect {
            x: client.x + (r.x * client.w as f64).round() as i32,
            y: client.y + (r.y * client.h as f64).round() as i32,
            w: ((r.w * client.w as f64).round() as i32).max(1),
            h: ((r.h * client.h as f64).round() as i32).max(1),
        })
    }

    pub fn set_point_screen(&mut self, key: &str, sx: i32, sy: i32, client: Rect) {
        if !client.is_valid() {
            return;
        }
        self.points.insert(
            key.to_string(),
            NPoint {
                x: clamp01((sx - client.x) as f64 / client.w as f64),
                y: clamp01((sy - client.y) as f64 / client.h as f64),
            },
        );
        self.reference_client = Some((client.w, client.h));
    }

    pub fn set_region_screen(&mut self, key: &str, r: Rect, client: Rect) {
        if !client.is_valid() || !r.is_valid() {
            return;
        }
        self.regions.insert(
            key.to_string(),
            NRegion {
                x: clamp01((r.x - client.x) as f64 / client.w as f64),
                y: clamp01((r.y - client.y) as f64 / client.h as f64),
                w: clamp01(r.w as f64 / client.w as f64),
                h: clamp01(r.h as f64 / client.h as f64),
            },
        );
        self.reference_client = Some((client.w, client.h));
    }

    pub fn clear(&mut self, key: &str) {
        self.points.remove(key);
        self.regions.remove(key);
    }

    /// Set one preset value (`[x, y]` point or `[x, y, w, h]` region, monitor-relative).
    fn set_from_preset(&mut self, key: &str, v: &[i32], monitor_origin: (i32, i32), client: Rect) -> bool {
        match v.len() {
            2 => self.set_point_screen(key, monitor_origin.0 + v[0], monitor_origin.1 + v[1], client),
            4 => self.set_region_screen(
                key,
                Rect::new(monitor_origin.0 + v[0], monitor_origin.1 + v[1], v[2], v[3]),
                client,
            ),
            _ => return false,
        }
        self.is_set(key)
    }

    /// Apply a monitor-relative preset. `monitor_origin` is the top-left of the monitor holding the
    /// Roblox window; `client` is the live client rectangle. Returns how many keys were set.
    pub fn apply_preset(&mut self, preset: &Preset, monitor_origin: (i32, i32), client: Rect) -> usize {
        let mut n = 0;
        for (key, v) in preset.values {
            if self.set_from_preset(key, v, monitor_origin, client) {
                n += 1;
            }
        }
        self.preset = preset.name.to_string();
        self.pending_preset = None;
        self.unchecked = false;
        self.preset_keys = preset.values.iter().map(|(k, _)| k.to_string()).collect();
        n
    }

    /// Was the preset filled in while Roblox was a small window? Up to v1.4.0 that could happen. It moved every place
    /// that lay outside the window to its edge, where the game has nothing to click.
    pub fn filled_in_small(&self) -> bool {
        let at_edge = |v: f64| v <= 0.0 || v >= 1.0;
        let points = self.points.values().filter(|p| at_edge(p.x) || at_edge(p.y)).count();
        !self.preset.is_empty() && points >= 5
    }

    /// The applied preset, if it has keys this calibration hasn't been given yet (keys a newer
    /// version added to it). Nothing to do while a full preset apply is still pending.
    pub fn preset_with_new_keys(&self) -> Option<&'static Preset> {
        if self.pending_preset.is_some() {
            return None;
        }
        let preset = preset(&self.preset)?;
        preset.values.iter().any(|(k, _)| !self.preset_keys.contains(*k)).then_some(preset)
    }

    /// Fill in the keys `preset` has gained since it was applied, leaving every key that is already
    /// calibrated as it is. Returns the keys that were added.
    pub fn top_up_preset(&mut self, preset: &Preset, monitor_origin: (i32, i32), client: Rect) -> Vec<&'static str> {
        let mut added = Vec::new();
        if !client.is_valid() {
            return added;
        }
        for (key, v) in preset.values {
            if !self.preset_keys.insert(key.to_string()) || self.is_set(key) {
                continue;
            }
            if self.set_from_preset(key, v, monitor_origin, client) {
                added.push(*key);
            }
        }
        added
    }

    /// Human-readable value for the GUI ("x 0.4417, y 0.7612").
    pub fn describe(&self, key: &str) -> String {
        if let Some(p) = self.points.get(key) {
            format!("x {:.4}, y {:.4}", p.x, p.y)
        } else if let Some(r) = self.regions.get(key) {
            format!("x {:.4}, y {:.4}, w {:.4}, h {:.4}", r.x, r.y, r.w, r.h)
        } else {
            "not set".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_needs_the_window_it_was_made_for() {
        let monitor = Rect::new(1920, 0, 1920, 1080);
        let fit = |p: &Preset, (w, h), max| p.fit(Rect::new(1920, 1080 - h, w, h), monitor, max);
        for h in [1017, 1009, 1057] {
            assert_eq!(fit(&PRESET_WINDOWED_1080, (1920, h), true), Fit::Yes);
            assert!(matches!(fit(&PRESET_FULLSCREEN_1080, (1920, h), true), Fit::No(_)));
        }
        // macOS can't tell, and says "maximized" for every window.
        for (size, max) in [((800, 600), false), ((1280, 720), false), ((800, 600), true), ((1280, 720), true)] {
            assert!(matches!(fit(&PRESET_WINDOWED_1080, size, max), Fit::No(why) if why.contains("aximize")));
            assert!(matches!(fit(&PRESET_FULLSCREEN_1080, size, max), Fit::No(why) if why.contains("fullscreen")));
        }
        assert!(matches!(fit(&PRESET_WINDOWED_1080, (1850, 950), false), Fit::No(_)));
        assert!(matches!(fit(&PRESET_WINDOWED_1080, (1920, 1080), true), Fit::No(why) if why.contains("F11")));
        assert_eq!(fit(&PRESET_FULLSCREEN_1080, (1920, 1080), true), Fit::Yes);
        // Ubuntu's dock at the side, and other monitors.
        assert_eq!(fit(&PRESET_WINDOWED_1080, (1854, 1010), true), Fit::Roughly);
        let big = Rect::new(0, 0, 2560, 1440);
        assert_eq!(PRESET_WINDOWED_1080.fit(Rect::new(0, 23, 2560, 1377), big, true), Fit::Roughly);
        assert!(matches!(PRESET_WINDOWED_1080.fit(Rect::new(0, 23, 1920, 1017), big, false), Fit::No(_)));
    }

    #[test]
    fn a_preset_filled_in_while_roblox_was_small_is_noticed() {
        let at = |preset, client| {
            let mut cal = Calibration::default();
            cal.apply_preset(preset, (0, 0), client);
            cal.filled_in_small()
        };
        for (w, h) in [(800, 600), (1280, 720), (1600, 900)] {
            let client = Rect::new((1920 - w) / 2, (1080 - h) / 2, w, h);
            assert!(at(&PRESET_WINDOWED_1080, client), "{w}x{h}");
        }
        for h in [1017, 1009, 1057] {
            assert!(!at(&PRESET_WINDOWED_1080, Rect::new(0, 1057 - h, 1920, h)), "{h}");
        }
        assert!(!at(&PRESET_FULLSCREEN_1080, Rect::new(0, 0, 1920, 1080)));
        assert!(!Calibration::default().filled_in_small());
    }

    #[test]
    fn preset_on_second_monitor_roundtrips() {
        // Roblox maximized on DISPLAY2 at x=1920; client area 1920x1009 starting at y=31.
        let client = Rect::new(1920, 31, 1920, 1009);
        let mut cal = Calibration::default();
        let n = cal.apply_preset(&PRESET_WINDOWED_1080, (1920, 0), client);
        assert_eq!(n, PRESET_WINDOWED_1080.values.len());
        // Point lands where the preset says, on the second monitor.
        assert_eq!(cal.point("inventory_menu", client), Some((1920 + 33, 501)));
        let r = cal.region("fishing_bar_region", client).unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (1920 + 759, 735, 404, 20));
        // Moving the window keeps relative positions.
        let moved = Rect::new(0, 31, 1920, 1009);
        assert_eq!(cal.point("inventory_menu", moved), Some((33, 501)));
    }

    /// A calibration made before a version added keys to its preset gets only the new keys; keys
    /// the user moved stay where they are, and a key cleared after the top-up stays cleared.
    #[test]
    fn top_up_adds_only_new_preset_keys() {
        let client = Rect::new(1920, 31, 1920, 1009);
        let mut cal = Calibration::default();
        cal.apply_preset(&PRESET_WINDOWED_1080, (1920, 0), client);
        // Simulate a config saved by an older version: no new keys, no record of preset keys.
        for k in ["daily_quest1_ocr_region", "npc_dialogue_box"] {
            cal.clear(k);
        }
        cal.preset_keys.clear();
        cal.set_point_screen("inventory_menu", 1920 + 40, 510, client);
        let moved = cal.points["inventory_menu"];
        assert!(cal.preset_with_new_keys().is_some());

        let mut added = cal.top_up_preset(&PRESET_WINDOWED_1080, (1920, 0), client);
        added.sort();
        assert_eq!(added, ["daily_quest1_ocr_region", "npc_dialogue_box"]);
        assert_eq!(cal.region("daily_quest1_ocr_region", client), Some(Rect::new(1920 + 795, 498, 575, 52)));
        assert_eq!(cal.points["inventory_menu"], moved);
        assert!(cal.preset_with_new_keys().is_none());

        cal.clear("npc_dialogue_box");
        assert!(cal.preset_with_new_keys().is_none());
        assert!(cal.top_up_preset(&PRESET_WINDOWED_1080, (1920, 0), client).is_empty());
        assert!(!cal.is_set("npc_dialogue_box"));
    }

    #[test]
    fn the_window_mode_it_was_made_in() {
        let monitor = Rect::new(1920, 0, 1920, 1080);
        let made_at = |size| Calibration { reference_client: size, ..Default::default() };
        assert_eq!(made_at(Some((1920, 1080))).made_in_fullscreen(monitor), Some(true));
        // Maximized, with the taskbar and with a hidden one.
        assert_eq!(made_at(Some((1920, 1017))).made_in_fullscreen(monitor), Some(false));
        assert_eq!(made_at(Some((1920, 1057))).made_in_fullscreen(monitor), Some(false));
        // Another monitor, a smaller window, or never calibrated.
        for size in [Some((2560, 1440)), Some((1280, 720)), Some((1920, 600)), None] {
            assert_eq!(made_at(size).made_in_fullscreen(monitor), None, "{size:?}");
        }

        let windowed = made_at(Some((1920, 1017)));
        assert!(windowed.fits(Rect::new(1920, 23, 1920, 1017), monitor));
        assert!(windowed.fits(Rect::new(1920, 31, 1920, 1009), monitor));
        // Fullscreen, or still the small window Roblox starts with.
        assert!(!windowed.fits(monitor, monitor));
        assert!(!windowed.fits(Rect::new(2200, 200, 1280, 720), monitor));
        assert!(made_at(Some((1920, 1080))).fits(monitor, monitor));
        assert!(made_at(None).fits(monitor, monitor));
    }

    #[test]
    fn nothing_to_top_up_before_the_first_apply_or_without_a_preset() {
        let mut cal = Calibration { pending_preset: Some(DEFAULT_PRESET.into()), ..Default::default() };
        assert!(cal.preset_with_new_keys().is_none());
        cal.pending_preset = None;
        assert!(cal.preset_with_new_keys().is_none());
    }

    #[test]
    fn every_preset_key_is_registered() {
        for p in PRESETS {
            for (k, v) in p.values {
                let info = key_info(k).unwrap_or_else(|| panic!("{k} not in KEYS"));
                match info.kind {
                    CalKind::Point => assert_eq!(v.len(), 2, "{k}"),
                    CalKind::Region => assert_eq!(v.len(), 4, "{k}"),
                }
            }
        }
    }
}
