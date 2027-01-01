//! The tutorial's "Your setup" list: what is already set up for the feature a step explains. Uses
//! the saved settings, because unsaved ones don't do anything yet.

use sols_core::automation::{
    auto_roll, crafting, dailies, fischl, fishing, fishing_shop, memory_match, merchant, paths, quest_board, redeem,
    roulette, schedule, storage_upgrade, ui, workshop,
};
use sols_core::config::{Config, IdleActivity, MerchantSource, ScheduledAction};
use sols_core::data::anniversary::Anniversary;
use sols_core::discord::bot::BotStatus;
use sols_core::engine::SharedState;
use sols_core::events::SessionState;
use sols_core::platform::keys::KeyCombo;
use sols_core::roblox::links;

use crate::app::App;

pub struct Check {
    pub ok: bool,
    pub text: String,
}

pub type Checks = fn(&App, &SharedState) -> Vec<Check>;

/// `yes` or `no`, depending on `ok`.
fn check(ok: bool, yes: &str, no: &str) -> Check {
    Check { ok, text: if ok { yes } else { no }.to_string() }
}

/// Are the places a feature needs calibrated?
fn places(cfg: &Config, what: &str, keys: &[&str]) -> Check {
    let missing = keys.iter().filter(|k| !cfg.calibration.is_set(k)).count();
    let text = match missing {
        0 => format!("{what}: all places are set"),
        1 => format!("{what}: 1 place is missing"),
        n => format!("{what}: {n} places are missing"),
    };
    Check { ok: missing == 0, text }
}

fn path(cfg: &Config, slot: &str, what: &str) -> Check {
    let file = cfg.paths.slots.get(slot).map_or(slot, String::as_str);
    let text = match (paths::exists(file), paths::is_bundled_default(file)) {
        (true, true) => format!("Walk to {what}: using the built-in one (recorded with VIP)"),
        (true, false) => format!("Walk to {what}: recorded"),
        (false, _) => format!("Walk to {what}: not recorded yet"),
    };
    Check { ok: paths::exists(file), text }
}

fn has_webhook(cfg: &Config) -> Check {
    let ok = cfg.webhook.urls.iter().any(|u| !u.trim().is_empty());
    check(ok, "A webhook is saved", "No webhook saved yet")
}

fn has_link(cfg: &Config) -> Check {
    let ok = links::parse_link(&cfg.general.private_server_link).is_some();
    check(ok, "Private server link is saved", "No private server link saved yet")
}

fn in_game(st: &SharedState) -> Check {
    check(st.session == SessionState::InGame, "You're in the game", "You're not in the game")
}

/// Can the macro notice merchants with the chosen way of detecting them?
fn detects_merchants(cfg: &Config, st: &SharedState) -> Check {
    let blocked = st.hosts.ours || st.hosts.other;
    let chat = cfg.calibration.is_set("chat_box_ocr_pos") && matches!(st.ocr_ok, Some(Ok(())));
    match cfg.merchants.source {
        MerchantSource::Logs => {
            check(blocked, "Roblox logs: the hosts block is applied", "Roblox logs: the hosts block isn't applied")
        }
        MerchantSource::ChatOcr => check(chat, "Chat OCR is ready", "Chat OCR: can't read the chat yet"),
        MerchantSource::Both => check(
            blocked || chat,
            if blocked && chat { "Both ways are ready" } else { "One of the two ways is ready" },
            "Neither way is ready yet",
        ),
    }
}

fn idle(cfg: &Config, want: IdleActivity, name: &str) -> Check {
    let ok = cfg.general.idle_activity == want;
    check(ok, &format!("{name} is your idle activity"), &format!("{name} isn't your idle activity (General page)"))
}

pub fn roblox(_: &App, st: &SharedState) -> Vec<Check> {
    vec![
        check(st.roblox_pid.is_some(), "Roblox is running", "Roblox isn't running"),
        in_game(st),
        match &st.ocr_ok {
            Some(Err(e)) => Check { ok: false, text: format!("Reading text: {e}") },
            ok => check(ok.is_some(), "Reading text from the screen works", "Checking if reading text works..."),
        },
    ]
}

pub fn server_link(app: &App, _: &SharedState) -> Vec<Check> {
    vec![has_link(&app.engine.config())]
}

pub fn webhook(app: &App, _: &SharedState) -> Vec<Check> {
    vec![has_webhook(&app.engine.config())]
}

pub fn biome_alerts(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![check(cfg.biomes.enabled, "Biome alerts are on", "Biome alerts are off"), has_webhook(&cfg)]
}

pub fn merchant_alerts(app: &App, st: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.merchants.enabled, "Merchant alerts are on", "Merchant alerts are off"),
        detects_merchants(&cfg, st),
        has_webhook(&cfg),
    ]
}

pub fn hosts(app: &App, st: &SharedState) -> Vec<Check> {
    if app.engine.config().merchants.source == MerchantSource::ChatOcr {
        return vec![check(true, "Not needed, because you use Chat OCR", "")];
    }
    vec![check(st.hosts.ours || st.hosts.other, "The hosts block is applied", "The hosts block isn't applied")]
}

pub fn aura_alerts(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![check(cfg.auras.enabled, "Aura alerts are on", "Aura alerts are off"), has_webhook(&cfg)]
}

pub fn clips(app: &App, _: &SharedState) -> Vec<Check> {
    let c = &app.engine.config().auras.clip;
    vec![
        check(c.enabled, "Clips are turned on", "Clips are turned off"),
        check(KeyCombo::parse(&c.hotkey).is_some(), "A hotkey is set", "No hotkey that the macro can press"),
    ]
}

pub fn bot(app: &App, st: &SharedState) -> Vec<Check> {
    let c = &app.engine.config().bot;
    vec![
        check(!c.token.trim().is_empty(), "A token is saved", "No token saved yet"),
        check(c.enabled, "The bot is turned on", "The bot is turned off"),
        Check { ok: matches!(st.bot, BotStatus::Online { .. }), text: format!("Status: {}", st.bot.label()) },
    ]
}

pub fn preset(app: &App, st: &SharedState) -> Vec<Check> {
    let cal = &app.engine.config().calibration;
    vec![Check {
        ok: !cal.preset.is_empty(),
        text: if !cal.preset.is_empty() {
            format!("Filled in with: {}", cal.preset)
        } else if let Some(why) = st.preset_waits {
            why.into()
        } else if cal.pending_preset.is_some() {
            "Waiting for the Roblox window to fill in the places".into()
        } else {
            "No preset used".into()
        },
    }]
}

pub fn positions(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    [
        ("Using items", ui::ITEM_REQUIRED),
        ("Fishing", fishing::REQUIRED),
        ("Selling fish", fishing::SELL_REQUIRED),
        ("Buying from Captain Flarg", fishing_shop::REQUIRED),
        ("Buying from merchants", merchant::REQUIRED),
        ("Buying from Fischl", fischl::REQUIRED),
        ("Storage upgrades", storage_upgrade::REQUIRED),
        ("Daily quests", dailies::CLAIM_REQUIRED),
        ("Daily login reward", dailies::DAILY_REWARD_REQUIRED),
        ("Season pass", dailies::SEASON_PASS_REQUIRED),
        ("Quest Board", quest_board::REQUIRED),
        ("Crafting", crafting::REQUIRED),
        ("Jake's Workshop", workshop::REQUIRED),
        ("Memory Match", memory_match::REQUIRED),
        ("Christmas Roulette", roulette::REQUIRED),
        ("Redeeming codes", redeem::REQUIRED),
        ("Auto Roll guard", auto_roll::REQUIRED),
    ]
    .into_iter()
    .map(|(what, keys)| places(&cfg, what, keys))
    .collect()
}

pub fn fishing(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let mut out = vec![idle(&cfg, IdleActivity::Fishing, "Fishing"), places(&cfg, "Fishing", fishing::REQUIRED)];
    if cfg.fishing.walk_to_spot {
        out.push(path(&cfg, "fishing_spot", "the water"));
    }
    if cfg.fishing.sell_enabled {
        out.push(places(&cfg, "Selling fish", fishing::SELL_REQUIRED));
        out.push(path(&cfg, "fishing_sell", "Captain Flarg"));
    }
    out
}

pub fn fishing_shop(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let shop = &cfg.fishing.auto_buy;
    vec![
        check(shop.enabled, "Buying is turned on", "Buying is turned off"),
        check(shop.wants_to_buy(), "You ticked something to buy", "Nothing is ticked yet"),
        places(&cfg, "Buying", fishing_shop::REQUIRED),
        path(&cfg, "fishing_sell", "Captain Flarg"),
    ]
}

pub fn limbo(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![idle(&cfg, IdleActivity::Limbo, "Limbo"), places(&cfg, "Using the Portable Crack", ui::ITEM_REQUIRED)]
}

pub fn eden(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.limbo.eden.enabled, "Looking for Eden is turned on", "Looking for Eden is turned off"),
        idle(&cfg, IdleActivity::Limbo, "Limbo"),
        places(&cfg, "Reading the chat", &["chat_box_ocr_pos"]),
        has_webhook(&cfg),
        path(&cfg, "eden", "Eden"),
    ]
}

pub fn grail(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.grail.enabled, "Offering is turned on", "Offering is turned off"),
        check(!cfg.grail.biomes.is_empty(), "You ticked something to offer", "Nothing is ticked yet"),
        path(&cfg, "grail", "the Grail"),
    ]
}

pub fn codes(app: &App, _: &SharedState) -> Vec<Check> {
    vec![places(&app.engine.config(), "Redeeming codes", redeem::REQUIRED)]
}

pub fn schedule(app: &App, _: &SharedState) -> Vec<Check> {
    let c = &app.engine.config().schedule;
    let now = chrono::Utc::now();
    let ready =
        |a: &ScheduledAction| a.enabled && schedule::problem(a).is_none() && schedule::next_after(a, now).is_some();
    vec![
        check(c.enabled, "The schedule is turned on", "The schedule is turned off"),
        check(c.actions.iter().any(ready), "An action is waiting for its time", "No action is waiting for its time"),
    ]
}

pub fn workshop(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        path(&cfg, "jake", "Jake"),
        places(&cfg, "Jake's Workshop", workshop::REQUIRED),
        check(
            cfg.workshop.jobs.iter().any(|j| j.enabled && !j.recipe.is_empty()),
            "You chose a recipe",
            "No recipe chosen yet",
        ),
        check(cfg.workshop.enabled, "Adding materials is turned on", "Adding materials is turned off"),
    ]
}

pub fn memory_match(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.memory_match.enabled, "Playing is turned on", "Playing is turned off"),
        path(&cfg, "memory_match", "the stand"),
        places(&cfg, "Memory Match", memory_match::REQUIRED),
    ]
}

pub fn christmas(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.roulette.enabled, "Spinning is turned on", "Spinning is turned off"),
        path(&cfg, "christmas_roulette", "the wheel"),
        places(&cfg, "Christmas Roulette", roulette::REQUIRED),
    ]
}

pub fn biome_items(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let n = cfg.items.biome_items.iter().filter(|b| !cfg.items.for_biome(&b.biome).is_empty()).count();
    let yes = format!("{n} {} items", if n == 1 { "biome has" } else { "biomes have" });
    vec![check(n > 0, &yes, "No biome has items yet"), places(&cfg, "Using items", ui::ITEM_REQUIRED)]
}

pub fn timed_items(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let n = cfg.items.interval_rules.iter().filter(|r| r.enabled && !r.item.trim().is_empty()).count();
    let yes = format!("{n} {} on a timer", if n == 1 { "item is" } else { "items are" });
    vec![check(n > 0, &yes, "No item is on a timer yet"), places(&cfg, "Using items", ui::ITEM_REQUIRED)]
}

pub fn anniversary(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let timed = cfg.items.interval_rules.iter().filter(|r| r.enabled).map(|r| &r.item);
    let sets = cfg.items.biome_items.iter().filter(|b| b.enabled).flat_map(|b| &b.items);
    let n = timed
        .chain(sets.filter(|i| i.enabled).map(|i| &i.item))
        .filter(|i| Anniversary::from_name(i).is_some())
        .count();
    vec![
        check(n > 0, "A ??? potion is set up to be used", "No ??? potion is set up to be used"),
        places(&cfg, "Checking which potion it is", &["item_description_region"]),
    ]
}

pub fn auto_buy(app: &App, st: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    let ab = &cfg.merchants.auto_buy;
    let ticked = sols_core::data::merchants::MERCHANTS.iter().any(|m| ab.wants_visit(m.name));
    vec![
        check(ab.enabled, "Buying is turned on", "Buying is turned off"),
        check(ticked, "You ticked something to buy", "Nothing is ticked yet"),
        detects_merchants(&cfg, st),
        places(&cfg, "Buying", merchant::REQUIRED),
    ]
}

pub fn buy_from_fischl(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.fischl.enabled, "Buying is turned on", "Buying is turned off"),
        check(cfg.fischl.wants_to_buy(), "You ticked something to buy", "Nothing is ticked yet"),
        path(&cfg, "fischl", "Fischl"),
        places(&cfg, "Buying", fischl::REQUIRED),
    ]
}

pub fn storage_upgrades(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.storage_upgrade.enabled, "Buying upgrades is turned on", "Buying upgrades is turned off"),
        places(&cfg, "Storage upgrades", storage_upgrade::REQUIRED),
    ]
}

pub fn dailies(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.dailies.enabled, "Daily quests are turned on", "Daily quests are turned off"),
        places(&cfg, "Daily quests", dailies::CLAIM_REQUIRED),
    ]
}

pub fn season_pass(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        places(&cfg, "Season pass", dailies::SEASON_PASS_REQUIRED),
        places(&cfg, "Daily login reward", dailies::DAILY_REWARD_REQUIRED),
    ]
}

pub fn paths(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![path(&cfg, "quest_board", "the Quest Board"), path(&cfg, "stella_cauldron", "Stella's cauldron")]
}

pub fn quest_board(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        path(&cfg, "quest_board", "the Quest Board"),
        places(&cfg, "Quest Board", quest_board::REQUIRED),
        check(cfg.quest_board.enabled, "Visits are turned on", "Visits are turned off"),
    ]
}

pub fn auto_roll(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        check(cfg.auto_roll.enabled, "The guard is turned on", "The guard is turned off"),
        places(&cfg, "Auto Roll", auto_roll::REQUIRED),
    ]
}

pub fn crafting(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![
        path(&cfg, "stella_cauldron", "Stella's cauldron"),
        places(&cfg, "Crafting", crafting::REQUIRED),
        check(cfg.crafting.enabled, "Crafting is turned on", "Crafting is turned off"),
    ]
}

pub fn relaunch(app: &App, _: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![check(cfg.relaunch.enabled, "Auto-relaunch is on", "Auto-relaunch is off"), has_link(&cfg)]
}

pub fn ready(app: &App, st: &SharedState) -> Vec<Check> {
    let cfg = app.engine.config();
    vec![has_webhook(&cfg), has_link(&cfg), in_game(st)]
}
