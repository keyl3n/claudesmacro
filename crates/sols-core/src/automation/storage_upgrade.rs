//! Buying Aura Storage upgrades with Coins. One upgrade adds one slot, and each costs more than the last.
//!
//! The price is on the Storage Upgrade button, and your Coins are always in the bottom left corner. Both
//! are read by the shapes of their digits (see [`game_digits`]), and nothing is clicked unless both are
//! clear. The button is never clicked for more than you have: in Captain Flarg's shop, one such click
//! stops the button from working until you rejoin, and this one may have the same bug.
//!
//! What it looks like (1920x1080, Roblox windowed): `tests/fixtures/aura/storage_upgrade.png`.

use std::time::{Duration, Instant};

use crate::config::StorageUpgradeConfig;
use crate::config::calibration::key_info;
use crate::discord::messages::STATUS_RED;
use crate::platform::input;
use crate::tracking::stats::Stat;
use crate::util::group_thousands;

use super::ctx::{Abort, Ctx, Step, fail};
use super::game_digits::{self, Ink};
use super::storage_count::{self, Count};
use super::{dailies, storage_view};

const BUTTON: &str = "aura_upgrade_button";
const COINS: &str = "coins_region";

/// Calibration entries buying can't run without.
pub const REQUIRED: &[&str] = &["aura_menu", "aura_tabs_ocr_region", "aura_close_button", BUTTON, COINS];

/// Orange, like the price.
const COLOR: u32 = 0xFFD07D;

/// "387,099 Coins"
fn coins(n: u64) -> String {
    format!("{} Coin{}", group_thousands(n), if n == 1 { "" } else { "s" })
}

/// Why the settings don't allow an upgrade at this price, if they don't. `have`: your Coins. `full`: the
/// storage has no free slot.
fn objection(cfg: &StorageUpgradeConfig, price: u64, have: u64, full: bool) -> Option<String> {
    let costs = format!("it costs {}", coins(price));
    if have < price {
        Some(format!("{costs} and you have {}", group_thousands(have)))
    } else if have < cfg.min_coins {
        Some(format!(
            "you have {}, less than the {} you set as the minimum",
            coins(have),
            group_thousands(cfg.min_coins)
        ))
    } else if cfg.max_price > 0 && price > cfg.max_price {
        Some(format!("{costs}, more than the {} you allow for one", group_thousands(cfg.max_price)))
    } else if have - price < cfg.keep_coins && !(full && cfg.spend_kept_when_full) {
        Some(format!(
            "{costs}, which would leave {} of the {} you want to keep",
            group_thousands(have - price),
            group_thousands(cfg.keep_coins)
        ))
    } else {
        None
    }
}

/// What came of clicking the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    Bought,
    /// The Coins were paid, but there's no new price. It may have been the last upgrade.
    Paid,
    Nothing,
}

/// `price` and `have`: before the click. `new_price` and `left`: after it (`None` = unreadable).
fn proof(price: u64, have: u64, new_price: Option<u64>, left: Option<u64>) -> Proof {
    // Coins can come in at the same moment, so there may be a few more left than expected.
    let paid = left.is_some_and(|n| n < have && n + price >= have);
    match paid {
        true if new_price.is_some_and(|n| n > price) => Proof::Bought,
        true => Proof::Paid,
        false => Proof::Nothing,
    }
}

/// The upgrades bought on this visit.
#[derive(Default)]
struct Report {
    prices: Vec<u64>,
    left: Option<u64>,
}

/// Open the Aura Storage and buy what the settings allow.
pub fn visit(ctx: &mut Ctx) -> Step {
    let cfg = ctx.cfg.storage_upgrade.clone();
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        return fail(format!("'{}' isn't calibrated (Calibration page, Auras group)", label(k)));
    }
    if !ctx.manual && ctx.shared.state.read().storage_upgrade_stuck {
        ctx.log("Not trying a storage upgrade: the last click on it bought nothing. Run now tries it anyway");
        return Ok(());
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Looking at the next storage upgrade");
    storage_view::open_auras(ctx)?;
    let mut report = Report::default();
    let result = buy(ctx, &cfg, &mut report);
    finish(ctx, &cfg, &report);
    // Whatever happened, don't leave the window in front of the next task.
    if !matches!(result, Err(Abort::Stopped | Abort::Rejoined)) {
        ctx.critical(storage_view::close_auras)?;
    }
    match result {
        // It would start over soon after, and buy more than "Most upgrades at a time".
        Err(Abort::Preempted | Abort::Rejoined) if !report.prices.is_empty() => Ok(()),
        other => other,
    }
}

fn label(key: &str) -> &str {
    key_info(key).map_or(key, |i| i.label)
}

fn buy(ctx: &mut Ctx, cfg: &StorageUpgradeConfig, report: &mut Report) -> Step {
    for _ in 0..cfg.max_per_visit.max(1) {
        // Other tasks can take over between two upgrades, but not during one.
        ctx.checkpoint()?;
        if !ctx.critical(|ctx| buy_one(ctx, cfg, report))? {
            break;
        }
    }
    Ok(())
}

/// Buy the next upgrade if the settings allow it. False when there's no point in trying another one.
fn buy_one(ctx: &mut Ctx, cfg: &StorageUpgradeConfig, report: &mut Report) -> Step<bool> {
    // Now and not at the click, so there's no wait between reading the price and clicking it.
    ctx.ensure_focus()?;
    let price = read(ctx, BUTTON)?;
    let have = read(ctx, COINS)?;
    let (Some(price), Some(have)) = (price, have) else {
        let shot = ctx.save_shot("storage-upgrade", "unreadable");
        let key = if price.is_none() { BUTTON } else { COINS };
        return fail(format!(
            "couldn't read '{}', so no storage upgrade is bought. Check it on the Calibration page (Auras group).{shot}",
            label(key)
        ));
    };
    let full = storage_count::look(ctx)?.is_some_and(Count::full);
    if let Some(why) = objection(cfg, price, have, full) {
        let text = format!("Not buying a storage upgrade: {why}");
        ctx.log(text.as_str());
        if ctx.manual && report.prices.is_empty() {
            ctx.shared.notice(text);
        }
        return Ok(false);
    }
    ctx.status(format!("Buying a storage upgrade for {}", coins(price)));
    let (x, y) = ctx.region(BUTTON)?.center();
    ctx.click_xy(x, y)?;
    // Off the button, so nothing covers the new price.
    let c = ctx.client()?;
    input::smooth_move_to(c.x + c.w * 92 / 100, c.y + c.h / 2, 6, Duration::from_millis(100));
    let end = Instant::now() + Duration::from_secs(5);
    let mut seen = Proof::Nothing;
    while seen != Proof::Bought && Instant::now() < end {
        ctx.sleep_ms(300)?;
        let left = look(ctx, COINS, Ink::Gold)?;
        seen = proof(price, have, look(ctx, BUTTON, Ink::Gold)?, left);
        if seen != Proof::Nothing {
            report.left = left;
        }
    }
    if seen == Proof::Nothing {
        return not_bought(ctx, cfg, price, have);
    }
    report.prices.push(price);
    ctx.stat(Stat::StorageUpgrade);
    Ok(seen == Proof::Bought)
}

/// The click bought nothing. Clicking again and again won't help, so leave it until the next join.
fn not_bought(ctx: &mut Ctx, cfg: &StorageUpgradeConfig, price: u64, have: u64) -> Step<bool> {
    ctx.shared.state.write().storage_upgrade_stuck = true;
    let shot = ctx.save_shot("storage-upgrade", "not-bought");
    let text = format!(
        "a click on the storage upgrade for {} didn't buy it (you had {}). It isn't clicked again until you rejoin or \
         use Run now.",
        coins(price),
        group_thousands(have)
    );
    if cfg.webhook_summary {
        ctx.webhook_status("Storage upgrade not bought", &text, STATUS_RED, true);
    }
    dailies::guard(ctx)?;
    fail(format!("{text}{shot}"))
}

/// Log what was bought and post it to the webhook. The Aura Storage is still open.
fn finish(ctx: &mut Ctx, cfg: &StorageUpgradeConfig, report: &Report) {
    let n = report.prices.len();
    if n == 0 {
        return;
    }
    let upgrades = if n == 1 { "1 storage upgrade".into() } else { format!("{n} storage upgrades") };
    let what = format!("{upgrades} for {}", coins(report.prices.iter().sum()));
    ctx.log(format!("Bought {what}"));
    if ctx.manual {
        ctx.shared.notice(format!("Bought {what}"));
    }
    if cfg.webhook_summary {
        let left = report.left.map(|n| format!("\n\n{} left", coins(n))).unwrap_or_default();
        ctx.webhook_status("Aura Storage upgraded", &format!("{what}{left}"), COLOR, cfg.screenshot);
    }
}

/// Your Coins, read in the bottom left corner. `None` when that isn't calibrated or can't be read.
pub(super) fn your_coins(ctx: &mut Ctx) -> Step<Option<u64>> {
    if ctx.has_key(COINS) { read(ctx, COINS) } else { Ok(None) }
}

/// The number in a calibrated area right now.
fn look(ctx: &mut Ctx, key: &str, color: Ink) -> Step<Option<u64>> {
    let r = ctx.region(key)?;
    let Some(f) = ctx.grab(r) else { return fail("screen capture failed") };
    Ok(game_digits::read_number(&f, color))
}

/// A number of Coins in a calibrated area.
fn read(ctx: &mut Ctx, key: &str) -> Step<Option<u64>> {
    read_number(ctx, key, Ink::Gold)
}

/// The number in a calibrated area, once two looks in a row agree on it: it may still be changing, or the
/// window fading in.
pub(super) fn read_number(ctx: &mut Ctx, key: &str, color: Ink) -> Step<Option<u64>> {
    let mut last = None;
    for _ in 0..10 {
        let now = look(ctx, key, color)?;
        if now.is_some() && now == last {
            return Ok(now);
        }
        last = now;
        ctx.sleep_ms(250)?;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::{PRESET_WINDOWED_1080, Rect};
    use crate::platform::capture::{Frame, frame_from_png};

    fn cfg() -> StorageUpgradeConfig {
        StorageUpgradeConfig { enabled: true, ..Default::default() }
    }

    #[test]
    fn the_coin_conditions() {
        // Without conditions, it only has to be affordable.
        assert_eq!(objection(&cfg(), 387_099, 387_099, false), None);
        assert_eq!(
            objection(&cfg(), 387_099, 118_334, false).as_deref(),
            Some("it costs 387,099 Coins and you have 118,334")
        );
        // No condition makes up for missing Coins.
        let any = StorageUpgradeConfig { min_coins: 1, keep_coins: 0, max_price: u64::MAX, ..cfg() };
        assert!(objection(&any, 387_099, 387_098, false).is_some());

        let min = StorageUpgradeConfig { min_coins: 1_000_000, ..cfg() };
        assert!(objection(&min, 387_099, 999_999, false).unwrap().contains("the 1,000,000 you set as the minimum"));
        assert_eq!(objection(&min, 387_099, 1_000_000, false), None);

        let keep = StorageUpgradeConfig { keep_coins: 500_000, ..cfg() };
        assert!(objection(&keep, 387_099, 887_098, false).unwrap().contains("would leave 499,999 of the 500,000"));
        assert_eq!(objection(&keep, 387_099, 887_099, false), None);

        // A full storage can be worth the Coins to keep, but nothing else changes.
        assert!(objection(&keep, 387_099, 500_000, true).is_some());
        let when_full = StorageUpgradeConfig { spend_kept_when_full: true, ..keep };
        assert_eq!(objection(&when_full, 387_099, 500_000, true), None);
        assert!(objection(&when_full, 387_099, 500_000, false).is_some());
        assert!(objection(&when_full, 387_099, 387_098, true).is_some());
        assert!(objection(&StorageUpgradeConfig { max_price: 387_098, ..when_full }, 387_099, 500_000, true).is_some());

        let max = StorageUpgradeConfig { max_price: 387_098, ..cfg() };
        assert!(objection(&max, 387_099, 5_000_000, false).unwrap().contains("more than the 387,098 you allow"));
        assert_eq!(objection(&StorageUpgradeConfig { max_price: 387_099, ..cfg() }, 387_099, 5_000_000, false), None);
    }

    #[test]
    fn only_paid_coins_prove_an_upgrade() {
        let after = |new_price, left| proof(387_099, 500_000, new_price, left);
        assert_eq!(after(Some(388_500), Some(112_901)), Proof::Bought);
        // 50 Coins came in at the same time.
        assert_eq!(after(Some(388_500), Some(112_951)), Proof::Bought);
        // The last upgrade, or the new price can't be read.
        assert_eq!(after(None, Some(112_901)), Proof::Paid);
        assert_eq!(after(Some(387_099), Some(112_901)), Proof::Paid);
        // Nothing happened, the Coins can't be read, or they went down by too much for this.
        assert_eq!(after(Some(387_099), Some(500_000)), Proof::Nothing);
        assert_eq!(after(Some(387_099), Some(500_050)), Proof::Nothing);
        assert_eq!(after(Some(388_500), None), Proof::Nothing);
        assert_eq!(after(Some(388_500), Some(112_900)), Proof::Nothing);
    }

    fn preset(key: &str) -> Rect {
        let v = PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == key).unwrap().1;
        Rect::new(v[0], v[1], v[2], v[3])
    }

    /// The preset's areas on a screenshot of the Aura Storage, cut to the lower left part of its window
    /// and to the bottom left corner of the game.
    #[test]
    fn reads_the_price_and_the_coins() {
        let read = |png: &[u8], origin, key| {
            let f = frame_from_png(png, origin).unwrap().crop(preset(key)).unwrap();
            assert_eq!((f.width(), f.height()), (preset(key).w, preset(key).h), "{key} isn't all in the picture");
            game_digits::read_number(&f, Ink::Gold)
        };
        let window = include_bytes!("../../tests/fixtures/aura/storage_upgrade.png");
        assert_eq!(read(window, (480, 600), BUTTON), Some(387_099));
        let corner = include_bytes!("../../tests/fixtures/aura/coins_corner.png");
        assert_eq!(read(corner, (0, 925), COINS), Some(118_334));
        // Neither place has a number when the Aura Storage isn't open or something covers the corner.
        assert_eq!(read(window, (480, 720), BUTTON), None);
    }

    /// The coin counter in different biomes, with and without its icon: bright, colored and dark
    /// backgrounds, and paler text.
    #[test]
    fn reads_the_coins_in_every_biome() {
        let all = frame_from_png(include_bytes!("../../tests/fixtures/aura/coins.png"), (0, 0)).unwrap();
        let counters = [4_518_125, 4_582_334, 4_194_925, 557_472, 245_222, 610_522, 4_208_038];
        assert_eq!(all.height(), 33 * counters.len() as i32);
        for (i, n) in counters.into_iter().enumerate() {
            let row = Rect::new(0, 33 * i as i32, 197, 33);
            let number = Rect::new(34, row.y + 4, 150, 26);
            for area in [row, number] {
                let f: Frame = all.crop(area).unwrap();
                assert_eq!(game_digits::read_number(&f, Ink::Gold), Some(n), "{area:?}");
            }
        }
    }
}
