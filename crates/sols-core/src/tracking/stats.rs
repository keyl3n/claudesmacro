//! Session + lifetime counters and a short event history.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::util::{atomic_write, data_dir, load_saved, unix_now};

const HISTORY_MAX: usize = 200;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Counters {
    pub biomes: BTreeMap<String, u64>,
    pub merchants: BTreeMap<String, u64>,
    pub auras: u64,
    pub auras_by_name: BTreeMap<String, u64>,
    pub fish_caught: u64,
    pub fish_sell_trips: u64,
    /// Items bought with Fish Points at Captain Flarg's Fishing Shop.
    pub fishing_shop_bought: BTreeMap<String, u64>,
    pub fischl_bought: BTreeMap<String, u64>,
    /// Aura Storage upgrades bought with Coins.
    pub storage_upgrades: u64,
    pub items_used: BTreeMap<String, u64>,
    pub quests_accepted: u64,
    pub quests_dismissed: u64,
    pub quests_claimed: u64,
    pub dailies_runs: u64,
    pub season_pass_runs: u64,
    pub daily_rewards_claimed: u64,
    pub craft_sessions: u64,
    pub relaunches: u64,
    pub disconnects: u64,
    pub limbo_exits: u64,
    /// Merchants the macro teleported to and talked to.
    pub merchant_visits: u64,
    pub merchant_bought: BTreeMap<String, u64>,
    pub merchant_exchanged: BTreeMap<String, u64>,
    /// Crafting cycles at Stella's cauldron.
    pub crafted: BTreeMap<String, u64>,
    /// Recipes at Jake's Workshop that materials were added to.
    pub workshop: BTreeMap<String, u64>,
    pub memory_games: u64,
    pub memory_pairs: u64,
    pub roulette_spins: u64,
    /// What the Christmas Roulette gave.
    pub roulette_won: BTreeMap<String, u64>,
    pub grail_offers: u64,
    pub codes_redeemed: u64,
    pub eden_seen: u64,
    pub clips: u64,
    pub uptime_s: u64,
}

impl Counters {
    fn bump(map: &mut BTreeMap<String, u64>, key: &str, n: u64) {
        *map.entry(key.to_string()).or_default() += n;
    }

    /// The totals shown on the Stats page and by the Discord bot's `/stats` (uptime is separate).
    pub fn totals(&self) -> [(&'static str, u64); 31] {
        [
            ("Biomes seen", self.biomes.values().sum()),
            ("Merchants", self.merchants.values().sum()),
            ("Auras rolled", self.auras),
            ("Fish caught", self.fish_caught),
            ("Sell trips", self.fish_sell_trips),
            ("Bought from Captain Flarg", self.fishing_shop_bought.values().sum()),
            ("Bought from Fischl", self.fischl_bought.values().sum()),
            ("Storage upgrades", self.storage_upgrades),
            ("Items used", self.items_used.values().sum()),
            ("Quests accepted", self.quests_accepted),
            ("Quests dismissed", self.quests_dismissed),
            ("Quests claimed", self.quests_claimed),
            ("Daily quest runs", self.dailies_runs),
            ("Season pass runs", self.season_pass_runs),
            ("Daily login rewards claimed", self.daily_rewards_claimed),
            ("Craft sessions", self.craft_sessions),
            ("Relaunches", self.relaunches),
            ("Disconnects", self.disconnects),
            ("Limbo exits", self.limbo_exits),
            ("Merchant visits", self.merchant_visits),
            ("Bought from merchants", self.merchant_bought.values().sum()),
            ("Exchanged at the Jester", self.merchant_exchanged.values().sum()),
            ("Potion crafting cycles", self.crafted.values().sum()),
            ("Recipes worked on at Jake's", self.workshop.values().sum()),
            ("Memory Match games", self.memory_games),
            ("Memory Match pairs", self.memory_pairs),
            ("Christmas Roulette spins", self.roulette_spins),
            ("Grail offerings", self.grail_offers),
            ("Codes redeemed", self.codes_redeemed),
            ("Eden seen", self.eden_seen),
            ("Clips saved", self.clips),
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub at: i64,
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub lifetime: Counters,
    #[serde(skip)]
    pub session: Counters,
    /// Since the last daily summary (see [`super::summary`]).
    pub day: Counters,
    /// Unix seconds when `day` started, 0 before the first one.
    pub day_since: i64,
    pub history: VecDeque<HistoryEntry>,
}

/// Something worth counting.
#[derive(Clone, Debug)]
pub enum Stat<'a> {
    Biome(&'a str),
    Merchant(&'a str),
    Aura(&'a str),
    FishCaught(u64),
    FishSellTrip,
    FishingShopBought(&'a str, u64),
    FischlBought(&'a str, u64),
    StorageUpgrade,
    ItemUsed(&'a str, u64),
    QuestAccepted,
    QuestDismissed,
    QuestClaimed,
    DailiesRun,
    SeasonPassRun,
    DailyRewardClaimed,
    CraftSession,
    Relaunch,
    Disconnect,
    LimboExit,
    MerchantVisit,
    MerchantBought(&'a str, u64),
    MerchantExchanged(&'a str, u64),
    Crafted(&'a str, u64),
    WorkshopRecipe(&'a str),
    /// A finished game and the pairs found in it.
    MemoryMatch(u64),
    /// A spin and what came of it, if that could be read.
    RouletteSpin(Option<(&'a str, u64)>),
    GrailOffer,
    CodeRedeemed,
    EdenSeen,
    Clip,
    Uptime(u64),
}

impl Stats {
    pub fn path() -> std::path::PathBuf {
        data_dir().join("stats.json")
    }

    pub fn load() -> Stats {
        load_saved(&Self::path()).or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self)
            && let Err(e) = atomic_write(&Self::path(), json.as_bytes())
        {
            tracing::warn!("saving stats failed: {e}");
        }
    }

    pub fn record(&mut self, stat: Stat<'_>) {
        for c in [&mut self.lifetime, &mut self.session, &mut self.day] {
            match &stat {
                Stat::Biome(b) => Counters::bump(&mut c.biomes, b, 1),
                Stat::Merchant(m) => Counters::bump(&mut c.merchants, m, 1),
                Stat::Aura(a) => {
                    c.auras += 1;
                    Counters::bump(&mut c.auras_by_name, a, 1);
                }
                Stat::FishCaught(n) => c.fish_caught += n,
                Stat::FishSellTrip => c.fish_sell_trips += 1,
                Stat::FishingShopBought(i, n) => Counters::bump(&mut c.fishing_shop_bought, i, *n),
                Stat::FischlBought(i, n) => Counters::bump(&mut c.fischl_bought, i, *n),
                Stat::StorageUpgrade => c.storage_upgrades += 1,
                Stat::ItemUsed(i, n) => Counters::bump(&mut c.items_used, i, *n),
                Stat::QuestAccepted => c.quests_accepted += 1,
                Stat::QuestDismissed => c.quests_dismissed += 1,
                Stat::QuestClaimed => c.quests_claimed += 1,
                Stat::DailiesRun => c.dailies_runs += 1,
                Stat::SeasonPassRun => c.season_pass_runs += 1,
                Stat::DailyRewardClaimed => c.daily_rewards_claimed += 1,
                Stat::CraftSession => c.craft_sessions += 1,
                Stat::Relaunch => c.relaunches += 1,
                Stat::Disconnect => c.disconnects += 1,
                Stat::LimboExit => c.limbo_exits += 1,
                Stat::MerchantVisit => c.merchant_visits += 1,
                Stat::MerchantBought(i, n) => Counters::bump(&mut c.merchant_bought, i, *n),
                Stat::MerchantExchanged(i, n) => Counters::bump(&mut c.merchant_exchanged, i, *n),
                Stat::Crafted(i, n) => Counters::bump(&mut c.crafted, i, *n),
                Stat::WorkshopRecipe(r) => Counters::bump(&mut c.workshop, r, 1),
                Stat::MemoryMatch(pairs) => {
                    c.memory_games += 1;
                    c.memory_pairs += pairs;
                }
                Stat::RouletteSpin(won) => {
                    c.roulette_spins += 1;
                    if let Some((what, n)) = won {
                        Counters::bump(&mut c.roulette_won, what, *n);
                    }
                }
                Stat::GrailOffer => c.grail_offers += 1,
                Stat::CodeRedeemed => c.codes_redeemed += 1,
                Stat::EdenSeen => c.eden_seen += 1,
                Stat::Clip => c.clips += 1,
                Stat::Uptime(s) => c.uptime_s += s,
            }
        }
    }

    pub fn add_history(&mut self, kind: &str, text: impl Into<String>) {
        self.history.push_front(HistoryEntry { at: unix_now(), kind: kind.to_string(), text: text.into() });
        while self.history.len() > HISTORY_MAX {
            self.history.pop_back();
        }
    }

    pub fn reset_lifetime(&mut self) {
        self.lifetime = Counters::default();
        self.history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_both_scopes() {
        let mut s = Stats::default();
        s.record(Stat::Biome("Glitched"));
        s.record(Stat::ItemUsed("Lucky Potion", 3));
        s.add_history("biome", "Glitched started");
        assert_eq!(s.lifetime.biomes["Glitched"], 1);
        assert_eq!(s.session.items_used["Lucky Potion"], 3);
        let json = serde_json::to_string(&s).unwrap();
        let back: Stats = serde_json::from_str(&json).unwrap();
        assert_eq!(back.lifetime, s.lifetime);
        assert_eq!(back.session, Counters::default()); // session is not persisted
        assert_eq!(back.day, s.day);
        assert_eq!(back.history.len(), 1);
    }
}
