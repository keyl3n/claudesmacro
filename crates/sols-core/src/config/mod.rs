//! User configuration (`data/config.json`). Every struct is `#[serde(default)]`, so configs from
//! older versions load fine and new fields get their defaults.

pub mod calibration;
pub mod labels;
pub mod settings;

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub use calibration::Calibration;

use crate::automation::schedule;
use crate::data::{biomes, daily_quests, fischl, fishing_shop, merchants, quests};
use crate::platform::keys::{self, KeyCombo};
use crate::util::{Saved, load_saved};

/// Who to mention in a Discord message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", content = "id")]
pub enum Ping {
    #[default]
    None,
    Everyone,
    Role(String),
    User(String),
}

impl Ping {
    pub fn label(&self) -> &'static str {
        match self {
            Ping::None => "No ping",
            Ping::Everyone => "@everyone",
            Ping::Role(_) => "Role",
            Ping::User(_) => "User",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IdleActivity {
    /// Stay put (anti-AFK only).
    #[default]
    None,
    Fishing,
    Limbo,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AntiAfkConfig {
    pub enabled: bool,
    pub interval_s: u32,
    /// Key to tap: "space", "w", ...
    pub key: String,
}

impl Default for AntiAfkConfig {
    fn default() -> Self {
        Self { enabled: true, interval_s: 120, key: "space".into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralConfig {
    /// Private server link (share link or privateServerLinkCode link). Used for relaunching and
    /// included in webhooks.
    pub private_server_link: String,
    pub idle_activity: IdleActivity,
    /// VIP walk speed (paths recorded without VIP are stretched by 1.22).
    pub vip: bool,
    /// Unequip the aura before every recorded walk.
    pub unequip_before_paths: bool,
    /// Extra delay added after every UI click.
    pub click_delay_ms: u32,
    /// Wait until the user stops using mouse/keyboard before UI actions.
    pub pause_while_user_active: bool,
    /// Seconds of no physical input that count as "idle".
    pub user_idle_secs: f32,
    pub anti_afk: AntiAfkConfig,
    /// Launch Roblox into the private server when Start is pressed and Roblox is not running.
    pub launch_roblox_on_start: bool,
    /// Look for a newer version of ClaudesMacro on every startup.
    pub check_updates: bool,
    /// How many screenshots of problems and recordings of lost fish stay in the logs folder (0: all).
    pub keep_screenshots: u32,
    pub keep_reels: u32,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            private_server_link: String::new(),
            idle_activity: IdleActivity::None,
            vip: true,
            unequip_before_paths: true,
            click_delay_ms: 0,
            pause_while_user_active: true,
            user_idle_secs: 3.0,
            anti_afk: AntiAfkConfig::default(),
            launch_roblox_on_start: true,
            check_updates: true,
            keep_screenshots: 200,
            keep_reels: 20,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WebhookConfig {
    /// Every message is sent to each of these webhooks.
    pub urls: Vec<String>,
    /// The single URL of configs before v0.3.1; moved into `urls` by [`Config::normalize`].
    #[serde(rename = "url", skip_serializing_if = "String::is_empty")]
    pub legacy_url: String,
    /// Macro started/stopped, disconnects, relaunches, task results.
    pub status_messages: bool,
    /// Attach a screenshot of Roblox when a rare biome starts.
    pub screenshot_rare_biomes: bool,
    /// Periodic stats summary (minutes, 0 = off).
    pub stats_every_min: u32,
    /// Post what happened since the last summary, once a day (see `tracking::summary`).
    pub daily_summary: bool,
    /// When, as "HH:MM" on this PC's clock.
    pub daily_summary_time: String,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            urls: Vec::new(),
            legacy_url: String::new(),
            status_messages: true,
            screenshot_rare_biomes: false,
            stats_every_min: 0,
            daily_summary: false,
            daily_summary_time: "09:00".into(),
        }
    }
}

/// Discord bot remote control (slash commands, see [`crate::discord::bot`]).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BotConfig {
    pub enabled: bool,
    /// Bot token from the Discord Developer Portal (Bot > Reset Token).
    pub token: String,
    /// Discord user IDs that may use the commands, besides the bot's owner.
    pub allowed_users: Vec<String>,
    /// Discord role IDs whose members may use the commands (in servers).
    pub allowed_roles: Vec<String>,
    /// Replies only the person who used the command can see.
    pub private_replies: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BiomeRule {
    pub notify_start: bool,
    pub notify_end: bool,
    pub ping: Ping,
}

impl Default for BiomeRule {
    fn default() -> Self {
        Self { notify_start: true, notify_end: false, ping: Ping::None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BiomeNotifyConfig {
    pub enabled: bool,
    /// Rare biomes: always notified, ping @everyone (if `rare_ping_everyone`).
    pub rare_biomes: Vec<String>,
    pub rare_ping_everyone: bool,
    /// Add the private server link to biome messages.
    pub include_link: bool,
    /// Also announce the biome that was already active when joining a server.
    pub announce_present_at_join: bool,
    /// Per-biome settings, keyed by canonical biome name.
    pub per_biome: BTreeMap<String, BiomeRule>,
}

impl Default for BiomeNotifyConfig {
    fn default() -> Self {
        let per_biome = biomes::BIOMES
            .iter()
            .filter(|b| !b.rare)
            .map(|b| {
                let rule = BiomeRule { notify_start: b.name != "Normal", ..BiomeRule::default() };
                (b.name.to_string(), rule)
            })
            .collect();
        Self {
            enabled: true,
            rare_biomes: biomes::DEFAULT_RARE.iter().map(|s| s.to_string()).collect(),
            rare_ping_everyone: true,
            include_link: true,
            announce_present_at_join: false,
            per_biome,
        }
    }
}

impl BiomeNotifyConfig {
    pub fn is_rare(&self, biome: &str) -> bool {
        self.rare_biomes.iter().any(|r| biomes::same_biome(r, biome))
    }

    pub fn rule_for(&self, biome: &str) -> BiomeRule {
        let canonical = biomes::canonical_name(biome);
        self.per_biome.get(&canonical).cloned().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MerchantSource {
    /// Hosts-file trick: merchant asset ids in the Roblox log.
    #[default]
    Logs,
    /// OCR of the chat box.
    ChatOcr,
    Both,
}

impl MerchantSource {
    /// Whether arrivals noticed that way count.
    pub fn accepts(self, seen_in: crate::events::MerchantSource) -> bool {
        use crate::events::MerchantSource as Seen;
        match self {
            Self::Both => true,
            Self::Logs => seen_in == Seen::Logs,
            Self::ChatOcr => seen_in == Seen::ChatOcr,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MerchantRule {
    pub notify: bool,
    pub ping: Ping,
    pub screenshot: bool,
}

impl Default for MerchantRule {
    fn default() -> Self {
        Self { notify: true, ping: Ping::None, screenshot: false }
    }
}

/// What to buy of one item when its merchant has it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BuyRule {
    pub buy: bool,
    /// How many to buy per visit; 0 = as many as the shop sells ("Set to Max").
    pub amount: u32,
}

/// What to give the Jester's Item Exchanger of one item.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ExchangeRule {
    pub exchange: bool,
    /// How many to keep; the rest is exchanged.
    pub keep: u32,
}

/// Automatic merchant visits: teleport to a merchant that just arrived and buy (see
/// `automation::merchant`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AutoBuyConfig {
    pub enabled: bool,
    /// Post what was bought / exchanged to the webhook.
    pub webhook_summary: bool,
    /// Attach a screenshot of the shop to that message.
    pub screenshot: bool,
    /// Merchant -> item -> rule (every item each merchant can stock).
    pub items: BTreeMap<String, BTreeMap<String, BuyRule>>,
    /// Merchant -> everything they can stock, the most important first: what to buy first when they have several
    /// ticked items.
    pub order: BTreeMap<String, Vec<String>>,
    /// Item -> what to exchange at the Jester for points, before buying from him.
    pub jester_exchange: BTreeMap<String, ExchangeRule>,
}

impl Default for AutoBuyConfig {
    fn default() -> Self {
        let mut c = Self {
            enabled: false,
            webhook_summary: true,
            screenshot: false,
            items: BTreeMap::new(),
            order: BTreeMap::new(),
            jester_exchange: BTreeMap::new(),
        };
        c.normalize();
        c
    }
}

impl AutoBuyConfig {
    /// One rule and one place in the order per item the merchants can stock (and nothing else).
    fn normalize(&mut self) {
        let known = |m: &str| merchants::lookup(m).is_some_and(|i| i.name == m);
        self.items.retain(|m, _| known(m));
        self.order.retain(|m, _| known(m));
        for m in merchants::MERCHANTS {
            let rules = self.items.entry(m.name.to_string()).or_default();
            rules.retain(|item, _| m.shop.iter().any(|i| i.name == item.as_str()));
            for i in m.shop {
                rules.entry(i.name.to_string()).or_default();
            }
            // Until the user changes it, and for items a later version adds: the most expensive first. Those come
            // less often, and cheap ones bought first could leave too little for them.
            let mut by_price: Vec<&merchants::ShopItem> = m.shop.iter().collect();
            by_price.sort_by_key(|i| std::cmp::Reverse(i.price));
            let order = self.order.entry(m.name.to_string()).or_default();
            let mut names: Vec<&str> = Vec::new();
            let chosen = order.iter().filter_map(|n| m.shop.iter().find(|i| i.name.eq_ignore_ascii_case(n.trim())));
            for i in chosen.chain(by_price) {
                if !names.contains(&i.name) {
                    names.push(i.name);
                }
            }
            *order = names.into_iter().map(String::from).collect();
        }
        self.jester_exchange.retain(|item, _| merchants::exchange_item(item).is_some());
        for i in merchants::JESTER_EXCHANGE {
            self.jester_exchange.entry(i.name.to_string()).or_default();
        }
    }

    pub fn buy_rule(&self, merchant: &str, item: &str) -> Option<&BuyRule> {
        self.items.get(merchant)?.get(item).filter(|r| r.buy)
    }

    /// The ticked items of a merchant, the most important first.
    pub fn wanted(&self, merchant: &str) -> Vec<&str> {
        let order = self.order.get(merchant).into_iter().flatten();
        order.map(String::as_str).filter(|item| self.buy_rule(merchant, item).is_some()).collect()
    }

    pub fn wants_to_buy(&self, merchant: &str) -> bool {
        self.items.get(merchant).is_some_and(|rules| rules.values().any(|r| r.buy))
    }

    pub fn wants_to_exchange(&self) -> bool {
        self.jester_exchange.values().any(|r| r.exchange)
    }

    /// Is there anything to do at this merchant?
    pub fn wants_visit(&self, merchant: &str) -> bool {
        self.wants_to_buy(merchant) || (merchant == "Jester" && self.wants_to_exchange())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MerchantConfig {
    /// Send merchant notifications to the webhook.
    pub enabled: bool,
    pub source: MerchantSource,
    /// Asset id -> merchant name (log mode).
    pub asset_ids: BTreeMap<String, String>,
    pub rules: BTreeMap<String, MerchantRule>,
    pub include_link: bool,
    /// Chat OCR: seconds between checks while idle.
    pub ocr_interval_s: u32,
    /// Chat OCR: fuzzy match threshold (0..1).
    pub ocr_threshold: f32,
    /// Ignore repeat detections of the same merchant within this many seconds. Merchants come at least 15
    /// minutes apart.
    pub repeat_after_s: u32,
    /// The same setting up to v1.4.0, when its default of 600 was too short; moved by [`Config::normalize`].
    #[serde(rename = "dedupe_s", skip_serializing)]
    pub legacy_dedupe_s: Option<u32>,
    pub auto_buy: AutoBuyConfig,
}

impl MerchantConfig {
    /// Should merchants be detected at all (for notifications or for visits)?
    pub fn detect(&self) -> bool {
        self.enabled || self.auto_buy.enabled
    }
}

impl Default for MerchantConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            source: MerchantSource::Logs,
            asset_ids: merchants::default_asset_map(),
            rules: merchants::MERCHANTS.iter().map(|m| (m.name.to_string(), MerchantRule::default())).collect(),
            include_link: true,
            ocr_interval_s: 10,
            ocr_threshold: 0.80,
            repeat_after_s: 900,
            legacy_dedupe_s: None,
            auto_buy: AutoBuyConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AuraConfig {
    pub enabled: bool,
    /// Only notify auras at least this rare (1 in N). Unknown rarities are notified.
    pub min_rarity_notify: u64,
    /// Ping for auras at least this rare.
    pub min_rarity_ping: u64,
    pub ping: Ping,
    pub screenshot: bool,
    /// Ignore equip changes within this many seconds of physical user input (manual equips).
    pub ignore_after_user_input_s: u32,
    /// Ignore equip changes this long after joining a server.
    pub seed_window_s: u32,
    pub clip: ClipConfig,
}

impl Default for AuraConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_rarity_notify: 0,
            min_rarity_ping: 100_000_000,
            ping: Ping::None,
            screenshot: false,
            ignore_after_user_input_s: 10,
            seed_window_s: 15,
            clip: ClipConfig::default(),
        }
    }
}

/// Pressing the recorder's "save the last seconds" hotkey (Medal, ShadowPlay...) after a rare roll.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClipConfig {
    pub enabled: bool,
    /// The recorder's hotkey: a key, or a combination such as "Alt+F10".
    pub hotkey: String,
    /// Only for auras at least this rare (1 in N).
    pub min_rarity: u64,
    /// Wait this long after the roll, so its cutscene is in the clip.
    pub delay_s: u32,
}

impl Default for ClipConfig {
    fn default() -> Self {
        Self { enabled: false, hotkey: String::new(), min_rarity: 100_000_000, delay_s: 10 }
    }
}

/// One rule of configs before v0.5.4 (biome + item + amount); moved into [`BiomeItems`] by
/// [`Config::normalize`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BiomeItemRule {
    pub enabled: bool,
    pub biome: String,
    pub item: String,
    pub amount: u32,
}

impl Default for BiomeItemRule {
    fn default() -> Self {
        Self { enabled: true, biome: "Glitched".into(), item: String::new(), amount: 1 }
    }
}

/// An item to use, and how many.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ItemUse {
    pub enabled: bool,
    pub item: String,
    pub amount: u32,
}

impl Default for ItemUse {
    fn default() -> Self {
        Self { enabled: true, item: String::new(), amount: 1 }
    }
}

/// The items to use when one biome starts, in the order they are used.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BiomeItems {
    pub enabled: bool,
    pub biome: String,
    pub items: Vec<ItemUse>,
}

impl Default for BiomeItems {
    fn default() -> Self {
        Self { enabled: true, biome: "Glitched".into(), items: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct IntervalItemRule {
    pub enabled: bool,
    pub item: String,
    pub amount: u32,
    pub every_min: f32,
    /// Only use while one of these biomes is active (empty = any biome).
    pub only_in_biomes: Vec<String>,
}

impl Default for IntervalItemRule {
    fn default() -> Self {
        Self { enabled: true, item: String::new(), amount: 1, every_min: 30.0, only_in_biomes: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ItemsConfig {
    /// One entry per biome (the GUI never adds a biome twice).
    pub biome_items: Vec<BiomeItems>,
    /// The flat rule list of configs before v0.5.4; moved into `biome_items` by
    /// [`Config::normalize`].
    #[serde(rename = "biome_rules", skip_serializing_if = "Vec::is_empty")]
    pub legacy_biome_rules: Vec<BiomeItemRule>,
    pub interval_rules: Vec<IntervalItemRule>,
    /// OCR the first inventory slot to verify the searched item before using it.
    pub verify_with_ocr: bool,
}

impl Default for ItemsConfig {
    fn default() -> Self {
        Self {
            biome_items: Vec::new(),
            legacy_biome_rules: Vec::new(),
            interval_rules: Vec::new(),
            verify_with_ocr: true,
        }
    }
}

impl ItemsConfig {
    /// The enabled items to use when `biome` starts, in order (empty = nothing to do).
    pub fn for_biome(&self, biome: &str) -> Vec<ItemUse> {
        self.biome_items
            .iter()
            .filter(|s| s.enabled && biomes::same_biome(&s.biome, biome))
            .flat_map(|s| s.items.iter())
            .filter(|i| i.enabled && !i.item.trim().is_empty() && i.amount > 0)
            .cloned()
            .collect()
    }

    /// (item, how many earlier interval rules use the same item): names a rule independently of
    /// its place in the list, so reordering the list keeps each rule's timer.
    pub fn interval_ref(&self, index: usize) -> Option<(String, usize)> {
        let r = self.interval_rules.get(index)?;
        Some((r.item.trim().to_string(), nth_same(self.interval_rules.iter().map(|r| r.item.as_str()), index)))
    }

    /// The interval rule named by [`ItemsConfig::interval_ref`].
    pub fn interval_rule(&self, item: &str, nth: usize) -> Option<&IntervalItemRule> {
        find_nth(self.interval_rules.iter().map(|r| r.item.as_str()), item, nth).map(|i| &self.interval_rules[i])
    }
}

/// How many entries before `index` have the same name (case and punctuation ignored).
fn nth_same<'a>(names: impl Iterator<Item = &'a str>, index: usize) -> usize {
    let names: Vec<String> = names.map(crate::util::norm_key).collect();
    let Some(key) = names.get(index) else { return 0 };
    names[..index].iter().filter(|n| *n == key).count()
}

/// Index of the `nth` entry (0-based) named `name` (case and punctuation ignored).
fn find_nth<'a>(names: impl Iterator<Item = &'a str>, name: &str, nth: usize) -> Option<usize> {
    let key = crate::util::norm_key(name);
    names.enumerate().filter(|(_, n)| crate::util::norm_key(n) == key).nth(nth).map(|(i, _)| i)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LimboConfig {
    /// Leave Limbo (reset character) when one of these biomes starts.
    pub exit_biomes: Vec<String>,
    /// Run that biome's item rules after leaving.
    pub run_biome_items_on_exit: bool,
    /// Seconds to wait after the biome ends before re-entering Limbo.
    pub reenter_delay_s: u32,
    pub eden: EdenConfig,
}

impl Default for LimboConfig {
    fn default() -> Self {
        Self {
            exit_biomes: biomes::DEFAULT_RARE.iter().map(|s| s.to_string()).collect(),
            run_biome_items_on_exit: true,
            reenter_delay_s: 3,
            eden: EdenConfig::default(),
        }
    }
}

/// Watching the chat for Eden while in Limbo (see `automation::eden`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EdenConfig {
    /// Post to the webhook when Eden appears.
    pub enabled: bool,
    pub ping: Ping,
    pub screenshot: bool,
    /// Walk to Eden and pick the contract. It uses up items.
    pub sign_contract: bool,
}

impl Default for EdenConfig {
    fn default() -> Self {
        Self { enabled: true, ping: Ping::None, screenshot: true, sign_contract: false }
    }
}

/// Playing the Memory Match stand (see `automation::memory_match`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MemoryMatchConfig {
    pub enabled: bool,
    /// Rewards not worth a chance, by the names of their pictures in `data/memory_match`.
    pub skip: Vec<String>,
    /// Post the result to the webhook.
    pub webhook_result: bool,
    /// Attach a picture of the finished board to that message.
    pub screenshot: bool,
}

impl Default for MemoryMatchConfig {
    fn default() -> Self {
        Self { enabled: false, skip: Vec::new(), webhook_result: true, screenshot: true }
    }
}

/// Spinning the Christmas Roulette for Snowflakes (see `automation::roulette`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RouletteConfig {
    pub enabled: bool,
    pub every_min: f32,
    /// Spins per visit, 0 = until the Snowflakes are used up.
    pub max_spins: u32,
    /// Post what was won to the webhook.
    pub webhook_result: bool,
}

impl Default for RouletteConfig {
    fn default() -> Self {
        // Snowflakes for about three spins come in within two hours.
        Self { enabled: false, every_min: 120.0, max_spins: 0, webhook_result: true }
    }
}

/// Offering biome items at the Grail of Resonance (see `quest_board::resonance`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GrailConfig {
    pub enabled: bool,
    /// Offer when one of these biomes starts. Each one takes its own item (`quests::GRAIL_ITEMS`).
    pub biomes: Vec<String>,
    /// Shortest time between two offers.
    pub every_min: u32,
}

impl Default for GrailConfig {
    fn default() -> Self {
        Self { enabled: false, biomes: Vec::new(), every_min: 60 }
    }
}

impl GrailConfig {
    /// Whether to go to the Grail when `biome` starts.
    pub fn wants(&self, biome: &str) -> bool {
        self.enabled && self.biomes.iter().any(|b| biomes::same_biome(b, biome))
    }
}

/// The tabs of Jake's Workshop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorkshopTab {
    #[default]
    Gear,
    Aura,
    Item,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorkshopJob {
    pub enabled: bool,
    pub tab: WorkshopTab,
    pub recipe: String,
    /// Press Craft after adding the materials (it does nothing until the recipe is complete).
    pub craft: bool,
    pub every_min: f32,
}

impl Default for WorkshopJob {
    fn default() -> Self {
        Self { enabled: true, tab: WorkshopTab::Gear, recipe: String::new(), craft: true, every_min: 120.0 }
    }
}

/// Adding materials to recipes at Jake's Workshop (see `automation::workshop`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct WorkshopConfig {
    pub enabled: bool,
    pub jobs: Vec<WorkshopJob>,
}

impl WorkshopConfig {
    /// (recipe, how many earlier jobs have the same one), see [`ItemsConfig::interval_ref`].
    pub fn job_ref(&self, index: usize) -> Option<(String, usize)> {
        let j = self.jobs.get(index)?;
        Some((j.recipe.trim().to_string(), nth_same(self.jobs.iter().map(|j| j.recipe.as_str()), index)))
    }

    /// The job named by [`WorkshopConfig::job_ref`].
    pub fn job(&self, recipe: &str, nth: usize) -> Option<&WorkshopJob> {
        find_nth(self.jobs.iter().map(|j| j.recipe.as_str()), recipe, nth).map(|i| &self.jobs[i])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScheduledWhat {
    #[default]
    UseItem,
    RunTask,
}

/// Something to do at a set time, every week or on one day (see `automation::schedule`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScheduledAction {
    pub enabled: bool,
    /// The days it runs on, from `automation::schedule::DAYS`.
    pub days: Vec<String>,
    /// "2026-12-26": only on that day, instead of every week.
    pub date: String,
    /// "HH:MM"
    pub time: String,
    /// The day and time are in UTC (as the game announces events), not on this PC's clock.
    pub utc: bool,
    pub what: ScheduledWhat,
    pub item: String,
    pub amount: u32,
    /// An id from `automation::actions::RUN_ACTIONS`.
    pub task: String,
}

impl Default for ScheduledAction {
    fn default() -> Self {
        Self {
            enabled: true,
            days: crate::automation::schedule::DAYS.iter().map(|d| d.to_string()).collect(),
            date: String::new(),
            time: "12:00".into(),
            utc: false,
            what: ScheduledWhat::UseItem,
            item: String::new(),
            amount: 1,
            task: "crafting".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScheduleConfig {
    pub enabled: bool,
    /// An action is still started this long after its time (the macro was paused, busy or closed).
    pub late_min: u32,
    pub actions: Vec<ScheduledAction>,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self { enabled: true, late_min: 10, actions: Vec::new() }
    }
}

/// What to pay with at Fischl's, who takes Coins as well as Points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PayWith {
    /// The better deal, by [`FischlConfig::coins_per_point`]. The other one if there isn't enough for that.
    #[default]
    Cheaper,
    Coins,
    Points,
    /// Points only if there aren't enough Coins.
    CoinsFirst,
    /// Coins only if there aren't enough Points.
    PointsFirst,
}

impl PayWith {
    pub const ALL: [Self; 5] = [Self::Cheaper, Self::Coins, Self::Points, Self::CoinsFirst, Self::PointsFirst];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cheaper => "The better deal",
            Self::Coins => "Only Coins",
            Self::Points => "Only Points",
            Self::CoinsFirst => "Coins, or else Points",
            Self::PointsFirst => "Points, or else Coins",
        }
    }
}

/// Whether to buy one of Fischl's items.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct FischlRule {
    pub buy: bool,
    pub pay_with: PayWith,
}

/// Buying from Fischl once a day (see `automation::fischl`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FischlConfig {
    pub enabled: bool,
    /// How many Coins a Point is worth to you, for [`PayWith::Cheaper`].
    pub coins_per_point: u64,
    /// Never go below these.
    pub keep_coins: u64,
    pub keep_points: u64,
    /// Post what was bought to the webhook.
    pub webhook_summary: bool,
    /// Attach a screenshot of the shop to that message.
    pub screenshot: bool,
    /// Item -> rule (everything she can have).
    pub items: BTreeMap<String, FischlRule>,
    /// Everything she can have, the most important first: what to buy first.
    pub order: Vec<String>,
}

impl Default for FischlConfig {
    fn default() -> Self {
        let mut c = Self {
            enabled: false,
            coins_per_point: 250,
            keep_coins: 0,
            keep_points: 0,
            webhook_summary: true,
            screenshot: false,
            items: BTreeMap::new(),
            order: Vec::new(),
        };
        c.normalize();
        c
    }
}

impl FischlConfig {
    /// One rule and one place in the order per item she can have (and nothing else).
    fn normalize(&mut self) {
        self.items.retain(|name, _| fischl::lookup(name).is_some());
        for i in fischl::ITEMS {
            self.items.entry(i.name.to_string()).or_default();
        }
        // Like the merchants': until the user changes it, the most expensive ones come first.
        let mut by_price: Vec<&fischl::FischlItem> = fischl::ITEMS.iter().collect();
        by_price.sort_by_key(|i| std::cmp::Reverse(i.coins));
        let chosen = self.order.iter().filter_map(|n| fischl::lookup(n.trim()));
        let mut names: Vec<&str> = Vec::new();
        for i in chosen.chain(by_price) {
            if !names.contains(&i.name) {
                names.push(i.name);
            }
        }
        self.order = names.into_iter().map(String::from).collect();
    }

    /// The rule for an item that's ticked.
    pub fn rule(&self, item: &str) -> Option<FischlRule> {
        self.items.get(item).copied().filter(|r| r.buy)
    }

    /// The ticked items, the most important first.
    pub fn wanted(&self) -> Vec<&str> {
        self.order.iter().map(String::as_str).filter(|i| self.rule(i).is_some()).collect()
    }

    pub fn wants_to_buy(&self) -> bool {
        self.items.values().any(|r| r.buy)
    }
}

/// What to buy of one item at Captain Flarg's Fishing Shop.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct DailyBuyRule {
    pub buy: bool,
    pub per_day: u32,
}

/// Buying at Captain Flarg's Fishing Shop with Fish Points, once a day (see
/// `automation::fishing_shop`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FishingShopConfig {
    pub enabled: bool,
    /// Post what was bought to the webhook.
    pub webhook_summary: bool,
    /// Attach a screenshot of the shop to that message.
    pub screenshot: bool,
    /// Rejoin the private server when his buy button stops taking clicks (a bug in the game that lasts
    /// until Roblox joins a server again), then buy the rest.
    pub rejoin_when_stuck: bool,
    /// Item -> rule (every item the shop sells).
    pub items: BTreeMap<String, DailyBuyRule>,
}

impl Default for FishingShopConfig {
    fn default() -> Self {
        let mut c = Self {
            enabled: false,
            webhook_summary: true,
            screenshot: false,
            rejoin_when_stuck: false,
            items: BTreeMap::new(),
        };
        c.normalize();
        c
    }
}

impl FishingShopConfig {
    /// One rule per item the shop sells (and nothing else), with an amount the shop can sell.
    fn normalize(&mut self) {
        self.items.retain(|name, _| fishing_shop::lookup(name).is_some());
        for i in fishing_shop::ITEMS {
            let rule = self.items.entry(i.name.to_string()).or_default();
            rule.per_day = if rule.per_day == 0 { i.default_per_day() } else { rule.per_day.min(i.max_per_day()) };
        }
    }

    /// How many of `item` to buy per day (0 = not ticked).
    pub fn per_day(&self, item: &fishing_shop::FishingShopItem) -> u32 {
        self.items.get(item.name).filter(|r| r.buy).map_or(0, |r| r.per_day.min(item.max_per_day()))
    }

    pub fn wants_to_buy(&self) -> bool {
        fishing_shop::ITEMS.iter().any(|i| self.per_day(i) > 0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FishingConfig {
    /// Walk to the spot with the `fishing_spot` path when fishing starts (else fish in place).
    pub walk_to_spot: bool,
    pub sell_enabled: bool,
    pub casts_before_sell: u32,
    /// How many times to select the first fish and click Sell All, at most: once per kind of fish.
    pub sell_all_rounds: u32,
    /// The same setting up to v1.4.0, when its default of 15 left fish unsold; moved by [`Config::normalize`].
    #[serde(rename = "sells_per_visit", skip_serializing)]
    pub legacy_sells_per_visit: Option<u32>,
    /// Shortest time between two clicks while reeling. Each click pushes the bar's tip right, so
    /// clicking faster than the game shows the result overshoots the target zone.
    pub reel_click_gap_ms: u32,
    /// Stop reeling after this long even if the minigame still seems open (it normally closes by
    /// itself after about 7 s).
    pub reel_max_s: f32,
    /// Seconds without a bite before reeling in and casting again.
    pub bite_timeout_s: u32,
    /// Seconds without a bite before resetting and walking back.
    pub pathing_failsafe_s: u32,
    /// Buy items from Captain Flarg with the Fish Points from selling.
    pub auto_buy: FishingShopConfig,
}

impl Default for FishingConfig {
    fn default() -> Self {
        Self {
            walk_to_spot: true,
            sell_enabled: true,
            casts_before_sell: 15,
            sell_all_rounds: fishing_shop::KINDS_OF_FISH,
            legacy_sells_per_visit: None,
            reel_click_gap_ms: 70,
            reel_max_s: 20.0,
            bite_timeout_s: 31,
            pathing_failsafe_s: 61,
            auto_buy: FishingShopConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct IntervalTask {
    pub enabled: bool,
    pub every_min: f32,
    /// Send a screenshot to the webhook after running.
    pub screenshot: bool,
}

impl IntervalTask {
    fn every(min: f32) -> Self {
        Self { enabled: false, every_min: min, screenshot: false }
    }
}

impl Default for IntervalTask {
    fn default() -> Self {
        Self::every(30.0)
    }
}

/// Buying Aura Storage upgrades (one more slot each) with Coins, see `automation::storage_upgrade`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StorageUpgradeConfig {
    pub enabled: bool,
    pub every_min: f32,
    /// Upgrades bought per visit, at most. Each one costs more than the last.
    pub max_per_visit: u32,
    /// Buy only with at least this many Coins.
    pub min_coins: u64,
    /// Never go below this many Coins.
    pub keep_coins: u64,
    /// Go below it when the storage is full.
    pub spend_kept_when_full: bool,
    /// The most one upgrade may cost (0 = any price).
    pub max_price: u64,
    /// Post what was bought to the webhook.
    pub webhook_summary: bool,
    /// Attach a screenshot of the Aura Storage to that message.
    pub screenshot: bool,
}

impl Default for StorageUpgradeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            every_min: 60.0,
            max_per_visit: 1,
            min_coins: 0,
            keep_coins: 0,
            spend_kept_when_full: false,
            max_price: 0,
            webhook_summary: true,
            screenshot: false,
        }
    }
}

/// The Daily Rewards (login reward) window, claimed and closed when it opens after the daily reset.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DailyRewardConfig {
    pub enabled: bool,
    /// Send a screenshot to the webhook after claiming.
    pub screenshot: bool,
}

impl Default for DailyRewardConfig {
    fn default() -> Self {
        Self { enabled: true, screenshot: false }
    }
}

/// Daily quests: claim on an interval, and work on / reroll the 3 quests.
/// The first three fields match the older plain interval setting, so old configs still load.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DailiesConfig {
    pub enabled: bool,
    pub every_min: f32,
    /// Send a screenshot to the webhook after running.
    pub screenshot: bool,
    /// Read the quests and work on them (use potions, craft, fish), not only claim.
    pub do_quests: bool,
    /// Daily quest type id -> Do / Reroll / Skip.
    pub actions: BTreeMap<String, daily_quests::DailyAction>,
    /// Most rerolls the macro uses per day. The game's own count ("Reroll Quest (1/1)") decides
    /// whether one is left; this only lets you keep some for yourself. Never paid with Robux.
    pub free_rerolls: u32,
}

impl Default for DailiesConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            every_min: 30.0,
            screenshot: false,
            do_quests: true,
            actions: daily_quests::DAILY_TYPES.iter().map(|t| (t.id.to_string(), t.default_action)).collect(),
            free_rerolls: 3,
        }
    }
}

impl DailiesConfig {
    pub fn action_for(&self, type_id: &str) -> daily_quests::DailyAction {
        if type_id == "bonus" {
            // The "complete all" bonus can't be rerolled and finishes by itself.
            return daily_quests::DailyAction::Do;
        }
        if type_id == daily_quests::UNKNOWN.id {
            return daily_quests::DailyAction::Skip;
        }
        self.actions.get(type_id).copied().unwrap_or(daily_quests::DailyAction::Skip)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuestBoardConfig {
    pub enabled: bool,
    pub every_min: f32,
    /// Quest type id -> Accept / Dismiss (dismissed = blacklisted).
    pub actions: BTreeMap<String, quests::QuestAction>,
    /// Quest type id -> allowed tiers ("I", "II", ...); empty = any tier.
    pub allowed_tiers: BTreeMap<String, Vec<String>>,
}

impl Default for QuestBoardConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            every_min: 15.0,
            actions: quests::QUEST_TYPES.iter().map(|q| (q.id.to_string(), q.default_action)).collect(),
            allowed_tiers: BTreeMap::new(),
        }
    }
}

impl QuestBoardConfig {
    pub fn action_for(&self, type_id: &str) -> quests::QuestAction {
        if type_id == "player_hunt" || type_id == "unknown" {
            return quests::QuestAction::Dismiss;
        }
        self.actions.get(type_id).copied().unwrap_or(quests::QuestAction::Dismiss)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AutoAddState {
    Off,
    #[default]
    On,
    OnCraft,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CraftJob {
    pub enabled: bool,
    pub potion: String,
    /// "Add Everything + Craft" cycles per session.
    pub cycles: u32,
    /// Craft this every N minutes. Missing in configs before v0.5.4 (they had one interval for
    /// every job): it loads as 0 and [`Config::normalize`] fills in the old shared interval.
    #[serde(default)]
    pub every_min: f32,
}

impl Default for CraftJob {
    fn default() -> Self {
        Self { enabled: true, potion: "Fortune Potion I".into(), cycles: 5, every_min: 60.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CraftingConfig {
    /// Craft on a schedule (each job on its own interval).
    pub enabled: bool,
    /// The shared interval of configs before v0.5.4; moved into each job by [`Config::normalize`].
    #[serde(rename = "every_min", skip_serializing)]
    pub legacy_every_min: Option<f32>,
    pub jobs: Vec<CraftJob>,
    pub auto_state: AutoAddState,
    pub add_wait_s: f32,
    pub craft_wait_s: f32,
}

impl Default for CraftingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            legacy_every_min: None,
            jobs: vec![CraftJob::default()],
            auto_state: AutoAddState::On,
            add_wait_s: 1.0,
            craft_wait_s: 4.0,
        }
    }
}

impl CraftingConfig {
    /// (potion, how many earlier jobs craft the same potion): names a job independently of its
    /// place in the list (see [`ItemsConfig::interval_ref`]).
    pub fn job_ref(&self, index: usize) -> Option<(String, usize)> {
        let j = self.jobs.get(index)?;
        Some((j.potion.trim().to_string(), nth_same(self.jobs.iter().map(|j| j.potion.as_str()), index)))
    }

    /// The job named by [`CraftingConfig::job_ref`].
    pub fn job(&self, potion: &str, nth: usize) -> Option<&CraftJob> {
        find_nth(self.jobs.iter().map(|j| j.potion.as_str()), potion, nth).map(|i| &self.jobs[i])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RelaunchConfig {
    pub enabled: bool,
    /// After a disconnect line, wait this long for the client to rejoin by itself.
    pub recovery_window_s: u32,
    /// After the main menu appears, wait this long for the game to start by itself.
    pub start_wait_s: u32,
    /// Give up on the Start loop after this many seconds and relaunch.
    pub start_timeout_s: u32,
    /// Wait this long for a new RobloxPlayerBeta.exe after launching the link.
    pub process_timeout_s: u32,
    /// Wait this long after a relaunch failed. Longer after each further one (see `watchdog::pause_after`).
    pub cooldown_s: u32,
    /// Seconds in the main menu before the Start button is pressed for us.
    pub menu_stuck_s: u32,
}

impl Default for RelaunchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            recovery_window_s: 180,
            start_wait_s: 30,
            start_timeout_s: 180,
            process_timeout_s: 60,
            cooldown_s: 30,
            menu_stuck_s: 40,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AutoRollConfig {
    pub enabled: bool,
    pub check_every_min: f32,
    /// Turn Auto Roll OFF while one of these biomes is active (empty = always on).
    pub off_in_biomes: Vec<String>,
}

impl Default for AutoRollConfig {
    fn default() -> Self {
        Self { enabled: false, check_every_min: 5.0, off_in_biomes: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HotkeyConfig {
    pub start: String,
    pub pause: String,
    pub stop: String,
    /// Captures the cursor position while calibrating.
    pub pick: String,
    /// Stops a path recording.
    pub record_stop: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self { start: "F1".into(), pause: "F2".into(), stop: "F3".into(), pick: "F6".into(), record_stop: "F8".into() }
    }
}

impl HotkeyConfig {
    /// Whether `combo` would also set off one of these.
    pub fn uses(&self, combo: &KeyCombo) -> bool {
        [&self.start, &self.pause, &self.stop, &self.pick, &self.record_stop]
            .iter()
            .any(|k| keys::vk_from_name(k).is_some_and(|vk| vk == combo.key))
    }
}

/// Named path slots used by features.
pub const PATH_SLOTS: &[(&str, &str)] = &[
    ("fishing_spot", "Spawn -> fishing spot"),
    ("fishing_sell", "Spawn -> Captain Flarg (ends next to him)"),
    ("fishing_return", "Captain Flarg -> fishing spot"),
    ("quest_board", "Spawn -> Quest Board"),
    ("stella_cauldron", "Spawn -> Stella's cauldron"),
    ("grail", "Spawn -> Grail of Resonance"),
    ("lime", "Spawn -> Lime"),
    ("stella", "Spawn -> Stella"),
    ("jake", "Spawn -> Jake"),
    ("obby", "Spawn -> through the obby to the finish (daily quest)"),
    ("memory_match", "Spawn -> Memory Match stand"),
    ("christmas_roulette", "Spawn -> Christmas Roulette"),
    ("fischl", "Spawn -> Fischl"),
    ("eden", "Limbo: where you arrive -> Eden"),
];

/// Where a walk starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStart {
    /// Spawn, after a character reset.
    Spawn,
    /// Where "Spawn -> Captain Flarg" ended.
    Flarg,
    /// Where you arrive in Limbo.
    Limbo,
}

/// Where the walk in `slot` starts.
pub fn path_start(slot: &str) -> PathStart {
    match slot {
        "fishing_return" => PathStart::Flarg,
        EDEN_PATH => PathStart::Limbo,
        _ => PathStart::Spawn,
    }
}

/// The walk in Limbo.
pub const EDEN_PATH: &str = "eden";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PathsConfig {
    /// Slot -> path file name in `data/paths` (without extension).
    pub slots: BTreeMap<String, String>,
    pub speed_multiplier: f32,
    /// Slot -> camera turn (mouse px, see `automation::ui::turn_camera`) applied after the camera
    /// alignment when that slot is recorded. Missing = no turn. The turn is stored in the path
    /// file, so changing this only affects new recordings.
    pub camera_turn_px: BTreeMap<String, i32>,
    /// New recordings are made with the camera looking straight down, so that the macro can check its position on
    /// the way.
    pub record_from_above: bool,
}

/// At the default alignment the Quest Board cannot be opened; facing the other way it can.
/// 360 px is about 180° at Roblox camera sensitivity 1.
pub const QUEST_BOARD_DEFAULT_TURN_PX: i32 = 360;

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            slots: PATH_SLOTS.iter().map(|(s, _)| (s.to_string(), s.to_string())).collect(),
            speed_multiplier: 1.0,
            camera_turn_px: [("quest_board".to_string(), QUEST_BOARD_DEFAULT_TURN_PX)].into(),
            record_from_above: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub webhook: WebhookConfig,
    pub bot: BotConfig,
    pub biomes: BiomeNotifyConfig,
    pub merchants: MerchantConfig,
    pub auras: AuraConfig,
    pub storage_upgrade: StorageUpgradeConfig,
    pub items: ItemsConfig,
    pub limbo: LimboConfig,
    pub fishing: FishingConfig,
    pub dailies: DailiesConfig,
    pub season_pass: IntervalTask,
    pub daily_reward: DailyRewardConfig,
    pub quest_board: QuestBoardConfig,
    pub grail: GrailConfig,
    pub memory_match: MemoryMatchConfig,
    pub roulette: RouletteConfig,
    pub fischl: FischlConfig,
    pub crafting: CraftingConfig,
    pub workshop: WorkshopConfig,
    pub schedule: ScheduleConfig,
    pub relaunch: RelaunchConfig,
    pub auto_roll: AutoRollConfig,
    pub hotkeys: HotkeyConfig,
    pub paths: PathsConfig,
    pub calibration: Calibration,
    /// Ask about the tutorial at startup: only set on a brand-new install, until it's answered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub offer_tutorial: bool,
}

impl Config {
    pub fn path() -> PathBuf {
        crate::util::data_dir().join("config.json")
    }

    /// Load `data/config.json`, or defaults (first run) with the default calibration preset queued.
    pub fn load() -> Config {
        match load_saved::<Config>(&Self::path()) {
            Saved::Read(mut cfg) => {
                cfg.normalize();
                cfg
            }
            Saved::Missing => Self::first_run(),
            // Not a new install, so don't ask about the tutorial.
            Saved::Broken => Config { offer_tutorial: false, ..Self::first_run() },
        }
    }

    /// Defaults for a brand-new install.
    pub fn first_run() -> Config {
        let mut cfg = Config { season_pass: IntervalTask::every(60.0), offer_tutorial: true, ..Default::default() };
        cfg.calibration.pending_preset = Some(calibration::DEFAULT_PRESET.to_string());
        cfg.normalize();
        cfg
    }

    /// Make sure every biome / merchant / quest type / path slot has an entry, so editing UIs never
    /// have to insert defaults (which would look like unsaved changes).
    pub fn normalize(&mut self) {
        // Configs before v0.3.1 had one webhook URL.
        let legacy = std::mem::take(&mut self.webhook.legacy_url);
        if !legacy.trim().is_empty() && !self.webhook.urls.iter().any(|u| u.trim() == legacy.trim()) {
            self.webhook.urls.insert(0, legacy.trim().to_string());
        }
        // Configs before v0.5.4 had one flat list of biome + item rules; group them per biome.
        for r in std::mem::take(&mut self.items.legacy_biome_rules) {
            let i = match self.items.biome_items.iter().position(|s| biomes::same_biome(&s.biome, &r.biome)) {
                Some(i) => i,
                None => {
                    self.items.biome_items.push(BiomeItems { biome: r.biome.clone(), ..BiomeItems::default() });
                    self.items.biome_items.len() - 1
                }
            };
            self.items.biome_items[i].items.push(ItemUse { enabled: r.enabled, item: r.item, amount: r.amount });
        }
        // ...and one crafting interval shared by every job.
        let shared_interval = self.crafting.legacy_every_min.take().unwrap_or(60.0);
        for j in &mut self.crafting.jobs {
            if j.every_min.is_nan() || j.every_min <= 0.0 {
                j.every_min = shared_interval;
            }
        }
        // Drop settings for biomes that are no longer in the table (e.g. removed entries).
        self.biomes.per_biome.retain(|name, _| biomes::BIOMES.iter().any(|b| b.name == name.as_str()));
        self.drop_limbo_biome();
        for b in biomes::BIOMES {
            self.biomes
                .per_biome
                .entry(b.name.to_string())
                .or_insert_with(|| BiomeRule { notify_start: b.name != "Normal", ..BiomeRule::default() });
        }
        for m in merchants::MERCHANTS {
            self.merchants.rules.entry(m.name.to_string()).or_default();
        }
        if let Some(s) = self.merchants.legacy_dedupe_s.take().filter(|s| *s != 600) {
            self.merchants.repeat_after_s = s;
        }
        self.merchants.auto_buy.normalize();
        self.fischl.normalize();
        if let Some(n) = self.fishing.legacy_sells_per_visit.take().filter(|n| *n != 15) {
            self.fishing.sell_all_rounds = n;
        }
        self.fishing.auto_buy.normalize();
        for q in quests::QUEST_TYPES {
            self.quest_board.actions.entry(q.id.to_string()).or_insert(q.default_action);
            self.quest_board.allowed_tiers.entry(q.id.to_string()).or_default();
        }
        for t in daily_quests::DAILY_TYPES {
            self.dailies.actions.entry(t.id.to_string()).or_insert(t.default_action);
        }
        for (slot, _) in PATH_SLOTS {
            self.paths.slots.entry(slot.to_string()).or_insert_with(|| slot.to_string());
        }
    }

    /// Up to v1.0.2 Limbo could be picked wherever a biome is chosen. It's never the biome, so those
    /// entries did nothing; take them out of the lists.
    fn drop_limbo_biome(&mut self) {
        for list in [&mut self.biomes.rare_biomes, &mut self.limbo.exit_biomes, &mut self.auto_roll.off_in_biomes] {
            list.retain(|b| !biomes::is_limbo(b));
        }
        self.items.biome_items.retain(|s| !biomes::is_limbo(&s.biome));
        for r in &mut self.items.interval_rules {
            let before = r.only_in_biomes.len();
            r.only_in_biomes.retain(|b| !biomes::is_limbo(b));
            if before > 0 && r.only_in_biomes.is_empty() {
                // An empty list means any biome: switch the rule off instead of letting it start.
                r.enabled = false;
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        crate::util::atomic_write(&Self::path(), json.as_bytes())
            .with_context(|| format!("writing {}", Self::path().display()))
    }

    /// Problems that should be shown to the user (not fatal).
    pub fn validate(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, url) in self.webhook.urls.iter().map(|u| u.trim()).enumerate() {
            if !url.is_empty()
                && !(url.starts_with("https://discord.com/api/webhooks/")
                    || url.starts_with("https://discordapp.com/api/webhooks/")
                    || url.starts_with("https://ptb.discord.com/api/webhooks/")
                    || url.starts_with("https://canary.discord.com/api/webhooks/"))
            {
                out.push(format!("Webhook #{} does not look like a Discord webhook URL.", i + 1));
            }
        }
        let link = self.general.private_server_link.trim();
        if !link.is_empty() && crate::roblox::links::parse_link(link).is_none() {
            out.push(
                "Private server link is not recognized (expected a share link or privateServerLinkCode link).".into(),
            );
        }
        let check_ping = |p: &Ping, what: &str, out: &mut Vec<String>| {
            if let Ping::Role(id) | Ping::User(id) = p
                && (id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()))
            {
                out.push(format!("{what}: ping id must be a numeric Discord id."));
            }
        };
        for (biome, rule) in &self.biomes.per_biome {
            check_ping(&rule.ping, &format!("Biome {biome}"), &mut out);
        }
        for (m, rule) in &self.merchants.rules {
            check_ping(&rule.ping, &format!("Merchant {m}"), &mut out);
        }
        check_ping(&self.auras.ping, "Aura", &mut out);
        let ab = &self.merchants.auto_buy;
        if ab.enabled && !merchants::MERCHANTS.iter().any(|m| ab.wants_visit(m.name)) {
            out.push("Merchants: automatic purchasing is on, but no item is ticked to buy or exchange.".into());
        }
        if self.fishing.auto_buy.enabled && !self.fishing.auto_buy.wants_to_buy() {
            out.push("Fishing: buying from Captain Flarg is on, but no item is ticked.".into());
        }
        if self.fishing.auto_buy.enabled && self.fishing.auto_buy.rejoin_when_stuck && link.is_empty() {
            out.push(
                "Fishing: rejoining when Captain Flarg's buy button is stuck needs a private server link (General page)."
                    .into(),
            );
        }
        check_ping(&self.limbo.eden.ping, "Eden", &mut out);
        if self.webhook.daily_summary && schedule::parse_time(&self.webhook.daily_summary_time).is_none() {
            out.push(format!("Webhook: the daily summary's time '{}' is not HH:MM.", self.webhook.daily_summary_time));
        }
        if self.auras.clip.enabled {
            match KeyCombo::parse(&self.auras.clip.hotkey) {
                None => out.push("Auras: the clip hotkey is not a key (write it like F8 or Alt+F10).".into()),
                Some(combo) if self.hotkeys.uses(&combo) => {
                    out.push("Auras: the clip hotkey is one of the macro's own hotkeys (General page).".into())
                }
                Some(combo) => {
                    if let Some(what) = combo.in_roblox() {
                        let key = self.auras.clip.hotkey.trim();
                        out.push(format!(
                            "Auras: the clip hotkey {key} also {what}. Choose another one here and in the recorder, \
                             for example Alt+F10."
                        ));
                    }
                }
            }
        }
        if self.grail.enabled && self.grail.biomes.is_empty() {
            out.push("Items: offering at the Grail is on, but no item is ticked.".into());
        }
        if self.workshop.enabled && !self.workshop.jobs.iter().any(|j| j.enabled && !j.recipe.trim().is_empty()) {
            out.push("Crafting: Jake's Workshop is on, but no recipe is switched on.".into());
        }
        if self.schedule.enabled {
            for (i, a) in self.schedule.actions.iter().enumerate().filter(|(_, a)| a.enabled) {
                if let Some(problem) = schedule::problem(a) {
                    out.push(format!("Schedule: action {} {problem}.", i + 1));
                }
            }
        }
        if self.bot.enabled && self.bot.token.trim().is_empty() {
            out.push("Discord bot: paste the bot token (or turn the bot off).".into());
        }
        for id in self.bot.allowed_users.iter().chain(&self.bot.allowed_roles) {
            if !id.trim().chars().all(|c| c.is_ascii_digit()) {
                out.push(format!("Discord bot: '{id}' is not a Discord ID (numbers only)."));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_missing_fields() {
        let cfg = Config::first_run();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);
        // Old/partial configs load with defaults.
        let partial: Config = serde_json::from_str(r#"{"webhook":{"status_messages":true}}"#).unwrap();
        assert!(partial.webhook.urls.is_empty());
        // Only a brand-new install asks about the tutorial, and the answer is remembered.
        assert!(back.offer_tutorial && !partial.offer_tutorial);
        let answered = serde_json::to_string(&Config { offer_tutorial: false, ..cfg }).unwrap();
        assert!(!serde_json::from_str::<Config>(&answered).unwrap().offer_tutorial);
        assert!(partial.webhook.status_messages);
        assert_eq!(partial.fishing.casts_before_sell, 15);
    }

    #[test]
    fn single_webhook_url_migrates() {
        let mut cfg: Config = serde_json::from_str(r#"{"webhook":{"url":" https://a "}}"#).unwrap();
        cfg.normalize();
        assert_eq!(cfg.webhook.urls, vec!["https://a"]);
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains(r#""url":"#), "old field is not written back");
        // Loading the migrated config again does not duplicate it.
        let mut again: Config = serde_json::from_str(&json).unwrap();
        again.normalize();
        assert_eq!(again.webhook.urls, vec!["https://a"]);
    }

    #[test]
    fn auto_buy_has_one_rule_per_item() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"merchants":{"auto_buy":{"enabled":true,"items":{"Mari":{"Void Coin":{"buy":true,"amount":1},
            "Rainbow Syrup":{"buy":true}},"Nobody":{}},"jester_exchange":{"Icicle":{"exchange":true,"keep":5}}}}}"#,
        )
        .unwrap();
        cfg.normalize();
        let ab = &cfg.merchants.auto_buy;
        assert_eq!(ab.buy_rule("Mari", "Void Coin"), Some(&BuyRule { buy: true, amount: 1 }));
        assert!(!ab.items["Mari"].contains_key("Rainbow Syrup"), "unobtainable / unknown items are dropped");
        assert!(!ab.items.contains_key("Nobody"));
        assert_eq!(ab.items["Jester"].len(), merchants::JESTER_SHOP.len());
        assert_eq!(ab.jester_exchange["Icicle"], ExchangeRule { exchange: true, keep: 5 });
        assert_eq!(ab.jester_exchange.len(), merchants::JESTER_EXCHANGE.len());
        assert!(ab.wants_visit("Mari") && ab.wants_visit("Jester") && !ab.wants_visit("Rin"));
        // Defaults: off, nothing ticked, and a fresh config already has every entry.
        let d = Config::first_run().merchants.auto_buy;
        assert!(!d.enabled && !d.wants_visit("Mari") && !d.wants_visit("Jester"));
        let mut again = d.clone();
        again.normalize();
        assert_eq!(again, d);
    }

    #[test]
    fn merchant_items_have_an_order() {
        let load = |json: &str| {
            let mut cfg: Config = serde_json::from_str(json).unwrap();
            cfg.normalize();
            cfg.merchants.auto_buy
        };
        // The most expensive first until the user changes it.
        let d = load("{}");
        assert_eq!(d.order["Mari"][..3], ["Void Coin", "Lucky Penny", "Gear A"]);
        for m in merchants::MERCHANTS {
            assert_eq!(d.order[m.name].len(), m.shop.len());
        }
        // What the user put first stays first, unknown and repeated names go, and the rest follows.
        let ab = load(
            r#"{"merchants":{"auto_buy":{
            "items":{"Mari":{"Gear B":{"buy":true},"Void Coin":{"buy":true},"Lucky Potion":{"buy":true}}},
            "order":{"Mari":["Gear B","Rainbow Syrup"," lucky potion","Gear B"],"Nobody":["Gear A"]}}}}"#,
        );
        assert_eq!(ab.order["Mari"][..3], ["Gear B", "Lucky Potion", "Void Coin"]);
        assert_eq!(ab.order["Mari"].len(), merchants::MARI_SHOP.len());
        assert!(!ab.order.contains_key("Nobody"));
        assert_eq!(ab.wanted("Mari"), ["Gear B", "Lucky Potion", "Void Coin"]);
        assert!(ab.wanted("Rin").is_empty() && ab.wanted("Nobody").is_empty());
    }

    #[test]
    fn fischl_has_one_rule_and_place_per_item() {
        let json = r#"{"fischl":{"order":["Rage Potion","Gone Potion","Rage Potion"],"items":{
            "Rage Potion":{"buy":true,"pay_with":"Points"},"Mixed Potion":{"buy":true},"Gone Potion":{"buy":true}}}}"#;
        let mut cfg: Config = serde_json::from_str(json).unwrap();
        cfg.normalize();
        let f = &cfg.fischl;
        assert_eq!((f.items.len(), f.order.len()), (fischl::ITEMS.len(), fischl::ITEMS.len()));
        // The user's own order first, then the most expensive ones.
        assert_eq!(f.order[..3], ["Rage Potion", "Pump King's Blood", "Oblivion Potion"]);
        assert_eq!(f.wanted(), ["Rage Potion", "Mixed Potion"]);
        assert_eq!(f.rule("Rage Potion").map(|r| r.pay_with), Some(PayWith::Points));
        assert_eq!(f.rule("Mixed Potion").map(|r| r.pay_with), Some(PayWith::Cheaper));
        assert!(f.rule("Lucky Potion").is_none() && f.rule("Gone Potion").is_none());
        assert!(f.wants_to_buy() && !FischlConfig::default().wants_to_buy());
    }

    #[test]
    fn fishing_shop_has_one_rule_per_item() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"fishing":{"casts_before_sell":180,"auto_buy":{"enabled":true,"items":{
            "Potion of Bound":{"buy":true,"per_day":9},"Lucky Potion":{"buy":true,"per_day":2500},
            "Warp Potion":{"buy":true},"Old Boot":{"buy":true}}}}}"#,
        )
        .unwrap();
        cfg.normalize();
        assert_eq!(cfg.fishing.casts_before_sell, 180);
        let shop = &cfg.fishing.auto_buy;
        assert_eq!(shop.items.len(), fishing_shop::ITEMS.len());
        assert!(!shop.items.contains_key("Old Boot"));
        let per_day = |name: &str| shop.per_day(fishing_shop::lookup(name).unwrap());
        // Never more than the daily stock; items without one take any amount.
        assert_eq!((per_day("Potion of Bound"), per_day("Lucky Potion"), per_day("Warp Potion")), (2, 2500, 1));
        assert_eq!(per_day("Heavenly Potion"), 0);
        // Off with nothing ticked by default, and saying so when it's turned on that way.
        let mut d = Config::first_run();
        assert!(!d.fishing.auto_buy.enabled && !d.fishing.auto_buy.wants_to_buy());
        d.fishing.auto_buy.enabled = true;
        assert!(d.validate().iter().any(|w| w.contains("Captain Flarg")));
        d.fishing.auto_buy.items.get_mut("Icicle").unwrap().buy = true;
        assert!(d.validate().is_empty(), "{:?}", d.validate());
        // Rejoining is only possible with a link to rejoin.
        assert!(!d.fishing.auto_buy.rejoin_when_stuck);
        d.fishing.auto_buy.rejoin_when_stuck = true;
        assert!(d.validate().iter().any(|w| w.contains("private server link")));
        d.general.private_server_link = "https://www.roblox.com/share?code=0123456789abcdef&type=Server".into();
        assert!(d.validate().is_empty(), "{:?}", d.validate());
    }

    #[test]
    fn ping_serialization() {
        let p = Ping::Role("123".into());
        assert_eq!(serde_json::to_string(&p).unwrap(), r#"{"type":"Role","id":"123"}"#);
        assert_eq!(serde_json::to_string(&Ping::Everyone).unwrap(), r#"{"type":"Everyone"}"#);
    }

    #[test]
    fn flat_biome_rules_migrate_per_biome() {
        let old = r#"{"items":{"biome_rules":[
            {"enabled":true,"biome":"Glitched","item":"Heavenly Potion","amount":2},
            {"enabled":true,"biome":"Dreamspace","item":"Lucky Potion","amount":5},
            {"enabled":false,"biome":"glitched","item":"Oblivion Potion","amount":1}
        ]}}"#;
        let mut cfg: Config = serde_json::from_str(old).unwrap();
        cfg.normalize();
        let sets = &cfg.items.biome_items;
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].biome, "Glitched");
        let names: Vec<_> = sets[0].items.iter().map(|i| (i.item.as_str(), i.amount, i.enabled)).collect();
        assert_eq!(names, vec![("Heavenly Potion", 2, true), ("Oblivion Potion", 1, false)]);
        assert_eq!(sets[1].items[0].item, "Lucky Potion");
        // Disabled items are left out; the old list is not written back.
        let used: Vec<_> = cfg.items.for_biome("GLITCHED").into_iter().map(|i| i.item).collect();
        assert_eq!(used, vec!["Heavenly Potion"]);
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains("biome_rules"));
        let mut again: Config = serde_json::from_str(&json).unwrap();
        again.normalize();
        assert_eq!(again, cfg);
    }

    #[test]
    fn merchants_count_only_from_the_chosen_source() {
        use crate::events::MerchantSource as Seen;
        let accepted = |s: MerchantSource| [Seen::Logs, Seen::ChatOcr].map(|seen| s.accepts(seen));
        assert_eq!(accepted(MerchantSource::Logs), [true, false]);
        assert_eq!(accepted(MerchantSource::ChatOcr), [false, true]);
        assert_eq!(accepted(MerchantSource::Both), [true, true]);
    }

    #[test]
    fn the_old_repeat_filter_is_replaced_unless_it_was_changed() {
        let load = |json: &str| {
            let mut cfg: Config = serde_json::from_str(json).unwrap();
            cfg.normalize();
            cfg
        };
        assert_eq!(load(r#"{"merchants":{"dedupe_s":600}}"#).merchants.repeat_after_s, 900);
        assert_eq!(load(r#"{"merchants":{"dedupe_s":120}}"#).merchants.repeat_after_s, 120);
        assert_eq!(load("{}").merchants.repeat_after_s, 900);
        // 600 can still be chosen.
        let json = serde_json::to_string(&load(r#"{"merchants":{"repeat_after_s":600}}"#)).unwrap();
        assert!(!json.contains("dedupe_s"));
        assert_eq!(load(&json).merchants.repeat_after_s, 600);
    }

    #[test]
    fn the_old_sell_limit_is_replaced_unless_it_was_changed() {
        let load = |json: &str| {
            let mut cfg: Config = serde_json::from_str(json).unwrap();
            cfg.normalize();
            cfg
        };
        let rounds = |json: &str| load(json).fishing.sell_all_rounds;
        assert_eq!(rounds("{}"), fishing_shop::KINDS_OF_FISH);
        // "Use Sell All" is gone; a file that still has it loads.
        assert_eq!(rounds(r#"{"fishing":{"sells_per_visit":15,"sell_all":true}}"#), fishing_shop::KINDS_OF_FISH);
        assert_eq!(rounds(r#"{"fishing":{"sells_per_visit":30}}"#), 30);
        // 15 can still be chosen.
        let json = serde_json::to_string(&load(r#"{"fishing":{"sell_all_rounds":15}}"#)).unwrap();
        assert!(!json.contains("sells_per_visit"));
        assert_eq!(rounds(&json), 15);
    }

    #[test]
    fn shared_crafting_interval_moves_into_jobs() {
        let old = r#"{"crafting":{"enabled":true,"every_min":45.0,"jobs":[
            {"enabled":true,"potion":"Fortune Potion I","cycles":3},
            {"enabled":true,"potion":"Haste Potion I","cycles":2,"every_min":10.0}
        ]}}"#;
        let mut cfg: Config = serde_json::from_str(old).unwrap();
        cfg.normalize();
        let every: Vec<f32> = cfg.crafting.jobs.iter().map(|j| j.every_min).collect();
        assert_eq!(every, vec![45.0, 10.0]);
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains(r#""every_min":45.0,"jobs""#), "shared interval is not written back");
        let mut again: Config = serde_json::from_str(&json).unwrap();
        again.normalize();
        assert_eq!(again, cfg);
        // Without an old shared interval, jobs get the old default (60).
        let mut cfg: Config = serde_json::from_str(r#"{"crafting":{"jobs":[{"potion":"X"}]}}"#).unwrap();
        cfg.normalize();
        assert_eq!(cfg.crafting.jobs[0].every_min, 60.0);
    }

    #[test]
    fn rule_refs_survive_reordering() {
        let mut items = ItemsConfig::default();
        for name in ["Strange Controller", "Biome Randomizer", "strange controller"] {
            items.interval_rules.push(IntervalItemRule { item: name.into(), ..Default::default() });
        }
        assert_eq!(items.interval_ref(0), Some(("Strange Controller".into(), 0)));
        assert_eq!(items.interval_ref(2), Some(("strange controller".into(), 1)));
        items.interval_rules[2].every_min = 5.0;
        items.interval_rules.swap(0, 2);
        // The rule that was 2nd "Strange Controller" is now first, so it is ("...", 0).
        assert_eq!(items.interval_rule("Strange Controller", 0).unwrap().every_min, 5.0);
        assert_eq!(items.interval_rule("Biome Randomizer", 0).unwrap().item, "Biome Randomizer");
        assert!(items.interval_rule("Biome Randomizer", 1).is_none());
        assert!(items.interval_ref(9).is_none());

        let mut c = CraftingConfig::default();
        c.jobs.push(CraftJob { potion: "Fortune Potion I".into(), every_min: 7.0, ..Default::default() });
        assert_eq!(c.job_ref(1), Some(("Fortune Potion I".into(), 1)));
        assert_eq!(c.job("fortune potion i", 1).unwrap().every_min, 7.0);
    }

    #[test]
    fn normalize_prunes_removed_biomes() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"biomes":{"per_biome":{"The Truth":{"notify_start":true}}}}"#).unwrap();
        cfg.normalize();
        assert!(!cfg.biomes.per_biome.contains_key("The Truth"));
        assert!(cfg.biomes.per_biome.contains_key("Windy"));
        assert!(crate::data::biomes::lookup("The Truth").is_none());
    }

    #[test]
    fn limbo_is_dropped_from_the_biome_lists() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"biomes":{"rare_biomes":["Glitched","Limbo"],"per_biome":{"Limbo":{"notify_start":true}}},
            "limbo":{"exit_biomes":["Limbo","Glitched"]},"auto_roll":{"off_in_biomes":["Limbo"]},
            "items":{"biome_items":[{"biome":"Limbo"},{"biome":"Hell"}],"interval_rules":[
                {"item":"A","only_in_biomes":["Limbo"]},{"item":"B","only_in_biomes":["Limbo","Hell"]},{"item":"C"}]}}"#,
        )
        .unwrap();
        cfg.normalize();
        assert!(!cfg.biomes.per_biome.contains_key("Limbo"));
        assert_eq!(cfg.biomes.rare_biomes, ["Glitched"]);
        assert_eq!(cfg.limbo.exit_biomes, ["Glitched"]);
        assert!(cfg.auto_roll.off_in_biomes.is_empty());
        assert_eq!(cfg.items.biome_items.iter().map(|s| s.biome.as_str()).collect::<Vec<_>>(), ["Hell"]);
        let rules: Vec<_> = cfg.items.interval_rules.iter().map(|r| (r.enabled, r.only_in_biomes.len())).collect();
        // "Only in Limbo" never ran, and must not turn into "in any biome".
        assert_eq!(rules, [(false, 0), (true, 1), (true, 0)]);
        // Limbo mode isn't touched.
        assert_eq!(cfg.limbo.reenter_delay_s, 3);
    }

    #[test]
    fn defaults_are_sane() {
        let cfg = Config::first_run();
        assert!(cfg.biomes.is_rare("GLITCHED"));
        assert!(cfg.biomes.is_rare("the radiant forest"));
        assert!(!cfg.biomes.rule_for("NORMAL").notify_start);
        assert!(cfg.biomes.rule_for("WINDY").notify_start);
        assert_eq!(cfg.quest_board.action_for("player_hunt"), quests::QuestAction::Dismiss);
        assert_eq!(cfg.merchants.asset_ids.get("18247420806").map(String::as_str), Some("Jester"));
    }

    #[test]
    fn a_clip_hotkey_that_roblox_uses() {
        let mut cfg = Config::default();
        cfg.auras.clip.enabled = true;
        for (hotkey, warns) in [("F9", true), ("F11", true), ("F10", false), ("Alt+F10", false), ("Alt+F9", false)] {
            cfg.auras.clip.hotkey = hotkey.into();
            assert_eq!(cfg.validate().iter().any(|w| w.contains("clip hotkey")), warns, "{hotkey}");
        }
    }
}
