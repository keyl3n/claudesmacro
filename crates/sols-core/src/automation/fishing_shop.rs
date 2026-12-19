//! Buying items with Fish Points at Captain Flarg's Fishing Shop (the Buy tab of the window fish are
//! sold in), up to a number per item and day.
//!
//! The shop's stock resets once a day, so a trip is made after the daily reset (or after the macro
//! starts), and [`fishing::sell_trip`] buys what's still missing while it's at the shop anyway. What
//! was bought is kept in `data/fishing_shop.json`, so a restart doesn't buy it twice.
//!
//! Everything is checked on screen before points are spent: the left side has to name the item, the
//! Confirm Purchase window has to show its known price for one, and then the right total for the
//! amount. Afterwards the points have to have gone down by that total.
//!
//! What it looks like (1920x1080, Roblox windowed): `tests/fixtures/fishing/shop_*.png`. The items
//! are cards in rows of 4, two rows at a time. Clicking one shows it on the left, with a Purchase
//! button that opens Confirm Purchase: an amount box, "1 / 1,000" (the amount, and the most one
//! purchase can buy or what's left of the daily stock) and a button with the total.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config::FishingShopConfig;
use crate::config::calibration::{Rect, key_info};
use crate::data::fishing_shop::{self as shop, COLUMNS, FishingShopItem, ITEMS, MAX_PER_PURCHASE};
use crate::data::merchants::first_number;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, data_subdir, group_thousands};

use super::ctx::{Abort, Ctx, Step, fail};
use super::merchant::ocr_text;
use super::{dialogue, fishing, storage_view, ui};

/// Calibration entries buying can't run without.
pub const REQUIRED: &[&str] = &[
    "fishing_flarg_dialogue_box",
    "fishing_shop_open_button",
    "fishing_shop_close_button",
    "fishing_shop_buy_tab",
    "fishing_shop_title_region",
    "fishing_shop_points_region",
    "fishing_shop_items_region",
    "fishing_shop_item_name_region",
    PURCHASE,
    "fishing_purchase_title_region",
    "fishing_purchase_amount_box",
    "fishing_purchase_limit_region",
    "fishing_purchase_button",
    "fishing_purchase_close_button",
];

/// The Buy tab's Purchase button is where the Sell tab has Sell All.
const PURCHASE: &str = "fishing_shop_sell_all_button";

/// Trips made for shopping alone per day, at most: something that goes wrong every time shouldn't
/// keep the macro walking to Captain Flarg.
const MAX_TRIPS: u32 = 4;
/// Walks per trip, at most: the walk to Captain Flarg sometimes gets stuck below his platform.
const WALKS: u32 = 3;
/// The shop counts as reset this long after 00:00 UTC, in case the PC's clock is a little ahead: the
/// old day's empty stock would otherwise pass for the new day's.
const RESET_MARGIN_MIN: i64 = 3;

/// The Fish Points blue (#50DAFF), also matching its dimmed version behind Confirm Purchase.
const BLUE: Option<([u8; 3], u8)> = Some(([80, 218, 255], 110));
const WHITE: Option<([u8; 3], u8)> = Some(([255, 255, 255], 55));

const fn read(scale: u32, color_mask: Option<([u8; 3], u8)>) -> OcrOptions {
    OcrOptions { scale, color_mask }
}

const TITLE_READS: &[OcrOptions] = &[read(2, WHITE), read(2, None)];
const NAME_READS: &[OcrOptions] = &[read(2, None), read(3, None), read(3, WHITE), read(4, None), read(4, WHITE)];
const LIMIT_READS: &[OcrOptions] = &[read(2, None), read(3, None), read(4, None), read(1, None)];
/// Prices and points. A single read can be wrong ("goo" for 900, "4000" for 2,000).
const NUMBER_READS: &[OcrOptions] =
    &[read(2, None), read(3, None), read(4, None), read(2, BLUE), read(3, BLUE), read(4, BLUE)];

// ---------------------------------------------------------------------------------------------
// What was bought today

/// Today's purchases (`data/fishing_shop.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Day {
    /// The shop's day this belongs to; a different one means it has new stock.
    day: String,
    bought: BTreeMap<String, u32>,
    /// Items whose daily stock was found empty.
    sold_out: Vec<String>,
    /// The points didn't reach for everything. Only selling fish changes that, so no trip is made
    /// for it: [`buy_while_open`] carries on after the next sale.
    out_of_points: bool,
    /// Trips made for shopping alone.
    trips: u32,
}

fn today() -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(RESET_MARGIN_MIN)).date_naive().to_string()
}

fn load() -> Day {
    let day: Day = std::fs::read_to_string(data_dir().join("fishing_shop.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if day.day == today() { day } else { Day { day: today(), ..Day::default() } }
}

fn update(change: impl FnOnce(&mut Day)) {
    let mut day = load();
    change(&mut day);
    if let Ok(json) = serde_json::to_string_pretty(&day)
        && let Err(e) = atomic_write(&data_dir().join("fishing_shop.json"), json.as_bytes())
    {
        tracing::warn!("saving today's Fishing Shop purchases failed: {e}");
    }
}

/// What is still to buy today, in buying order. Items with a daily stock come first, because a day's
/// stock that wasn't bought is lost. Both groups keep the shop's order, from cheap to expensive.
/// `recheck`: include items that were sold out earlier today.
fn wanted(cfg: &FishingShopConfig, day: &Day, recheck: bool) -> Vec<(&'static FishingShopItem, u32)> {
    let (limited, unlimited): (Vec<_>, Vec<_>) = ITEMS.iter().partition(|i| i.daily_stock.is_some());
    limited
        .into_iter()
        .chain(unlimited)
        .filter(|i| recheck || !day.sold_out.iter().any(|s| s == i.name))
        .map(|i| (i, cfg.per_day(i).saturating_sub(day.bought.get(i.name).copied().unwrap_or(0))))
        .filter(|(_, left)| *left > 0)
        .collect()
}

fn due(cfg: &FishingShopConfig, day: &Day) -> bool {
    cfg.enabled && !day.out_of_points && day.trips < MAX_TRIPS && !wanted(cfg, day, false).is_empty()
}

/// Is a trip to the shop worth making now?
pub fn due_now(cfg: &FishingShopConfig) -> bool {
    cfg.enabled && due(cfg, &load())
}

// ---------------------------------------------------------------------------------------------
// The trip

/// What was bought on this visit, for the log and the webhook.
#[derive(Default)]
struct Report {
    bought: Vec<(&'static FishingShopItem, u32)>,
    points_left: Option<u64>,
}

/// Walk to Captain Flarg and buy what's still missing today.
pub fn visit(ctx: &mut Ctx) -> Step {
    let result = trip(ctx);
    if !ctx.manual && matches!(result, Ok(()) | Err(Abort::Failed(_))) {
        update(|d| d.trips += 1);
    }
    result
}

fn trip(ctx: &mut Ctx) -> Step {
    let cfg = ctx.cfg.fishing.auto_buy.clone();
    if !cfg.wants_to_buy() {
        return fail("no item is ticked to buy (Fishing page)");
    }
    if wanted(&cfg, &load(), ctx.manual).is_empty() {
        let text = "Everything on your Fishing Shop list was already bought today";
        ctx.log(text);
        if ctx.manual {
            ctx.shared.notice(text);
        }
        return Ok(());
    }
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        let label = key_info(k).map_or(*k, |i| i.label);
        return fail(format!("'{label}' isn't calibrated (Calibration page, Fishing group)"));
    }
    if let Err(e) = ctx.shared.ocr.status() {
        return fail(format!("the prices are read with OCR, which isn't working ({e})"));
    }
    for walk in 1.. {
        ctx.status("Walking to Captain Flarg's shop");
        fishing::walk_to_shop(ctx)?;
        if wait_open(ctx)? {
            break;
        }
        if walk == WALKS {
            let shot = save_shot(ctx, "not-open");
            return fail(format!(
                "the Fishing Shop didn't open after {WALKS} walks to Captain Flarg. Check the 'fishing_sell' path \
                 (Paths page).{shot}"
            ));
        }
        ctx.log("The Fishing Shop didn't open; walking to Captain Flarg again");
    }
    let mut report = Report::default();
    let result = buy_all(ctx, &cfg, &mut report);
    finish(ctx, &cfg, report);
    // Whatever happened, don't leave the window in front of the next task.
    if !matches!(result, Err(Abort::Stopped)) {
        ctx.critical(close)?;
    }
    result
}

/// Buy what's still missing today in the shop that's already open (after selling fish).
pub fn buy_while_open(ctx: &mut Ctx) -> Step {
    let cfg = ctx.cfg.fishing.auto_buy.clone();
    if !cfg.enabled
        || wanted(&cfg, &load(), false).is_empty()
        || !REQUIRED.iter().all(|k| ctx.has_key(k))
        || ctx.shared.ocr.status().is_err()
    {
        return Ok(());
    }
    if !is_open(ctx)? {
        ctx.log("Not buying anything: the Fishing Shop isn't open");
        return Ok(());
    }
    let mut report = Report::default();
    let result = buy_all(ctx, &cfg, &mut report);
    finish(ctx, &cfg, report);
    match result {
        Err(Abort::Failed(m)) => {
            ctx.warn(format!("Buying from Captain Flarg: {m}"));
            Ok(())
        }
        Err(Abort::Preempted) => {
            ctx.critical(close)?;
            Err(Abort::Preempted)
        }
        other => other,
    }
}

/// Log what was bought and post it to the webhook. The shop is still open.
fn finish(ctx: &mut Ctx, cfg: &FishingShopConfig, report: Report) {
    if report.bought.is_empty() {
        return;
    }
    let lines: Vec<String> = report
        .bought
        .iter()
        .map(|(i, n)| format!("{}x {} ({})", group_thousands(*n as u64), i.name, shop::points(*n as u64 * i.price)))
        .collect();
    ctx.log(format!("Captain Flarg: bought {}", lines.join(", ")));
    if cfg.webhook_summary {
        let left = report.points_left.map(|p| format!("\n\n{} left", shop::points(p))).unwrap_or_default();
        let png = if cfg.screenshot { ctx.screenshot_png() } else { None };
        ctx.shared.send_status("Bought from Captain Flarg", &format!("{}{left}", lines.join("\n")), 0x50DAFF, png);
    }
}

// ---------------------------------------------------------------------------------------------
// The shop window

fn reads(ctx: &mut Ctx, key: &str, options: &[OcrOptions]) -> Step<Vec<String>> {
    let r = ctx.region(key)?;
    let Some(f) = ctx.grab(r) else { return fail("screen capture failed") };
    Ok(options.iter().map(|o| ocr_text(&ctx.shared.ocr, &f, *o)).collect())
}

/// Does one of `reads` say `title`? The game's font draws "a" like "o".
fn says(reads: &[String], title: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().replace('a', "o");
    reads.iter().any(|r| fuzzy::partial_ratio(&norm(r), &norm(title)) >= 0.8)
}

fn numbers(reads: &[String]) -> impl Iterator<Item = u64> {
    reads.iter().filter_map(|r| first_number(r))
}

/// Is the shop's window open (also behind Confirm Purchase)?
fn is_open(ctx: &mut Ctx) -> Step<bool> {
    Ok(says(&reads(ctx, "fishing_shop_title_region", TITLE_READS)?, "Fishing Shop"))
}

fn confirm_is_open(ctx: &mut Ctx) -> Step<bool> {
    Ok(says(&reads(ctx, "fishing_purchase_title_region", TITLE_READS)?, "Confirm Purchase"))
}

/// Your Fish Points. `None` when they can't be read, which includes anything below 10: OCR doesn't see
/// a single digit.
fn read_points(ctx: &mut Ctx) -> Step<Option<u64>> {
    for attempt in 0..3 {
        if attempt > 0 {
            ctx.sleep_ms(300)?;
        }
        let points = shop::agreed(numbers(&reads(ctx, "fishing_shop_points_region", NUMBER_READS)?));
        if points.is_some() {
            return Ok(points);
        }
    }
    Ok(None)
}

/// The option that opens the shop. He offers it first, like every shopkeeper in the game.
fn shop_option(labels: &[String]) -> usize {
    dialogue::pick_option(labels, &["Open", "Shop"]).unwrap_or(0)
}

/// Wait for the shop after the walk. If Captain Flarg is still talking, pick the option that opens
/// it; if nobody is, press E again. False when it doesn't open (the walk ended somewhere else).
fn wait_open(ctx: &mut Ctx) -> Step<bool> {
    for attempt in 0..3 {
        let end = Instant::now() + Duration::from_millis(2000);
        while Instant::now() < end {
            if is_open(ctx)? {
                return Ok(true);
            }
            ctx.sleep_ms(250)?;
        }
        if attempt == 2 {
            break;
        }
        if dialogue::is_open(ctx) {
            if let Some(buttons) = dialogue::wait_options(ctx, 24)? {
                let labels = dialogue::option_labels(ctx, &buttons)?;
                ctx.log(format!("Captain Flarg: options {labels:?}"));
                dialogue::click_option(ctx, buttons[shop_option(&labels)])?;
            }
        } else {
            ctx.tap("e", 80)?;
            ctx.sleep_ms(1000)?;
            fishing::pick_shop_option(ctx)?;
        }
    }
    Ok(false)
}

/// Close the shop, and Confirm Purchase in front of it.
fn close(ctx: &mut Ctx) -> Step {
    let readable = ctx.shared.ocr.status().is_ok() && ctx.has_key("fishing_shop_title_region");
    for _ in 0..3 {
        if readable && ctx.has_key("fishing_purchase_title_region") && ctx.has_key("fishing_purchase_close_button") {
            close_confirm(ctx)?;
        }
        ctx.click_key("fishing_shop_close_button")?;
        ctx.sleep_ms(500)?;
        if !readable || !is_open(ctx)? {
            break;
        }
    }
    ctx.shared.state.write().fishing_shop_open = false;
    // Closing the shop ends the conversation, but if the shop never opened he is still talking.
    dialogue::close_if_open(ctx, "Captain Flarg")?;
    Ok(())
}

/// Close a shop left open by something that was stopped or had to make way for another task.
pub fn close_leftover(ctx: &mut Ctx) -> Step {
    if !ctx.shared.state.read().fishing_shop_open {
        return Ok(());
    }
    if !ctx.has_key("fishing_shop_close_button") {
        ctx.shared.state.write().fishing_shop_open = false;
        return Ok(());
    }
    ctx.log("The Fishing Shop may have been left open; closing it");
    ctx.focus()?;
    ctx.critical(close)
}

/// Save a screenshot of Roblox to the logs folder; returns a note for the log line.
fn save_shot(ctx: &mut Ctx, why: &str) -> String {
    let Some(png) = ctx.screenshot_png() else { return String::new() };
    let name = format!("fishing-shop-{}-{why}.png", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let path = data_subdir("logs").join(name);
    match std::fs::write(&path, png) {
        Ok(()) => format!(" Screenshot: {}", path.display()),
        Err(_) => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// The list of items

/// A card's place: the list scrolled to its top (rows 1 and 2) or its bottom (the last two rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Slot {
    bottom: bool,
    row: usize,
    col: usize,
}

const ROWS: usize = ITEMS.len().div_ceil(COLUMNS);

/// Every card, starting with where the item at `index` in [`ITEMS`] should be. The others are for
/// when the game added or moved something.
fn slots_from(index: usize) -> Vec<Slot> {
    let (row, col) = (index / COLUMNS, index % COLUMNS);
    let bottom = row >= 2;
    let expected = Slot { bottom, row: if bottom { row + 2 - ROWS } else { row }, col };
    let mut out = vec![expected];
    for bottom in [bottom, !bottom] {
        let page = (0..2).flat_map(|row| (0..COLUMNS).map(move |col| Slot { bottom, row, col }));
        out.extend(page.filter(|s| *s != expected));
    }
    out
}

impl Slot {
    /// The middle of the card, given the visible part of the list (measured on it as 731x470).
    fn center(&self, list: Rect) -> (i32, i32) {
        // Scrolled to the bottom, the third row's top is cut off and "Coming Soon" is below the fourth.
        let y = match (self.bottom, self.row) {
            (false, 0) => 109,
            (false, _) => 324,
            (true, 0) => 79,
            (true, _) => 267,
        };
        (list.x + (93 + 182 * self.col as i32) * list.w / 731, list.y + y * list.h / 470)
    }
}

/// What is known about the list on this visit.
#[derive(Default)]
struct List {
    /// Scrolled to the bottom (true) or the top; `None` = unknown.
    at_bottom: Option<bool>,
    /// What each clicked card turned out to be.
    seen: HashMap<Slot, Option<&'static FishingShopItem>>,
}

impl List {
    fn scroll(&mut self, ctx: &mut Ctx, bottom: bool) -> Step {
        if self.at_bottom == Some(bottom) {
            return Ok(());
        }
        if !bottom {
            // Wheel-up that the list can't use zooms the camera in.
            ui::leave_first_person(ctx)?;
        }
        let r = ctx.region("fishing_shop_items_region")?;
        storage_view::scroll_to_end(ctx, r, !bottom, "Fishing Shop")?;
        self.at_bottom = Some(bottom);
        Ok(())
    }

    /// Click `item`'s card, so the left side shows it.
    fn select(&mut self, ctx: &mut Ctx, item: &'static FishingShopItem) -> Step<bool> {
        if selected(ctx)? == Some(item) {
            return Ok(true);
        }
        let index = ITEMS.iter().position(|i| i == item).unwrap_or(0);
        for slot in slots_from(index) {
            if self.seen.get(&slot).is_some_and(|s| *s != Some(item)) {
                continue;
            }
            self.scroll(ctx, slot.bottom)?;
            let list = ctx.region("fishing_shop_items_region")?;
            let (x, y) = slot.center(list);
            ctx.click_xy(x, y)?;
            let end = Instant::now() + Duration::from_millis(1200);
            let mut shown = None;
            while shown != Some(item) && Instant::now() < end {
                ctx.sleep_ms(150)?;
                shown = selected(ctx)?;
            }
            self.seen.insert(slot, shown);
            if shown == Some(item) {
                return Ok(true);
            }
        }
        // Look again from the start next time: a card may have been missed.
        self.seen.clear();
        Ok(false)
    }
}

/// The item the left side of the shop shows.
fn selected(ctx: &mut Ctx) -> Step<Option<&'static FishingShopItem>> {
    Ok(reads(ctx, "fishing_shop_item_name_region", NAME_READS)?.iter().find_map(|t| shop::match_item(t)))
}

// ---------------------------------------------------------------------------------------------
// Buying

/// How one purchase went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Bought(u32),
    SoldOut,
    OutOfPoints,
    /// Something didn't look right (the log says what); leave this item for now.
    Skipped,
}

/// Buy everything that's still missing today, until the points run out.
fn buy_all(ctx: &mut Ctx, cfg: &FishingShopConfig, report: &mut Report) -> Step {
    ctx.click_key("fishing_shop_buy_tab")?;
    ctx.sleep_ms(600)?;
    let mut list = List::default();
    let mut out_of_points = false;
    'items: for (item, mut left) in wanted(cfg, &load(), ctx.manual) {
        while left > 0 {
            // Other tasks can take over between two purchases, but not during one.
            ctx.checkpoint()?;
            match ctx.critical(|ctx| buy_once(ctx, &mut list, item, left, report))? {
                Outcome::Bought(n) => left = left.saturating_sub(n),
                Outcome::SoldOut => {
                    ctx.log(format!("Captain Flarg: {} is sold out for today", item.name));
                    update(|d| {
                        if !d.sold_out.iter().any(|s| s == item.name) {
                            d.sold_out.push(item.name.to_string());
                        }
                    });
                    break;
                }
                // The rest costs at least as much, or has to wait until this is bought.
                Outcome::OutOfPoints => {
                    out_of_points = true;
                    break 'items;
                }
                Outcome::Skipped => break,
            }
        }
    }
    update(|d| d.out_of_points = out_of_points);
    Ok(())
}

/// One purchase of up to `left` of `item`.
fn buy_once(
    ctx: &mut Ctx,
    list: &mut List,
    item: &'static FishingShopItem,
    left: u32,
    report: &mut Report,
) -> Step<Outcome> {
    ctx.status(format!("Fishing Shop: buying {}", item.name));
    // After a purchase, what's left is known even if it can't be read.
    let Some(points) = read_points(ctx)?.or(report.points_left) else {
        let shot = save_shot(ctx, "no-points");
        ctx.warn(format!(
            "Captain Flarg: couldn't read your Fish Points, so nothing is bought. That's normal with less than 10 \
             points.{shot}"
        ));
        return Ok(Outcome::OutOfPoints);
    };
    report.points_left = Some(points);
    let affordable = u32::try_from(points / item.price).unwrap_or(u32::MAX);
    if affordable == 0 {
        ctx.log(format!(
            "Captain Flarg: {} costs {} and you have {}. Buying it once there are enough",
            item.name,
            shop::points(item.price),
            group_thousands(points)
        ));
        return Ok(Outcome::OutOfPoints);
    }
    if !list.select(ctx, item)? {
        let shot = save_shot(ctx, "not-found");
        ctx.warn(format!("Captain Flarg: couldn't find {} in the shop; skipping it.{shot}", item.name));
        return Ok(Outcome::Skipped);
    }
    if !open_confirm(ctx)? {
        let shot = save_shot(ctx, "no-confirm");
        if item.daily_stock.is_some() {
            ctx.log(format!("Captain Flarg: {} can't be purchased.{shot}", item.name));
            return Ok(Outcome::SoldOut);
        }
        ctx.warn(format!("Captain Flarg: Purchase didn't open Confirm Purchase for {}; skipping it.{shot}", item.name));
        return Ok(Outcome::Skipped);
    }
    let outcome = confirm(ctx, item, left.min(affordable).min(MAX_PER_PURCHASE), points);
    if let Ok(Outcome::Bought(n)) = outcome {
        record(ctx, item, n);
        report.points_left = Some(points.saturating_sub(n as u64 * item.price));
        match report.bought.last_mut() {
            Some((last, total)) if *last == item => *total += n,
            _ => report.bought.push((item, n)),
        }
    }
    if !matches!(outcome, Err(Abort::Stopped)) {
        close_confirm(ctx)?;
    }
    outcome
}

/// Keep a purchase, so it isn't made again today.
fn record(ctx: &Ctx, item: &FishingShopItem, n: u32) {
    update(|d| *d.bought.entry(item.name.to_string()).or_default() += n);
    ctx.stat(Stat::FishingShopBought(item.name, n as u64));
}

/// Press Purchase and wait for the Confirm Purchase window.
fn open_confirm(ctx: &mut Ctx) -> Step<bool> {
    for _ in 0..2 {
        ctx.click_key(PURCHASE)?;
        let end = Instant::now() + Duration::from_millis(2000);
        while Instant::now() < end {
            ctx.sleep_ms(150)?;
            if confirm_is_open(ctx)? {
                ctx.sleep_ms(300)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn close_confirm(ctx: &mut Ctx) -> Step {
    for _ in 0..3 {
        if !confirm_is_open(ctx)? {
            return Ok(());
        }
        ctx.click_key("fishing_purchase_close_button")?;
        ctx.sleep_ms(400)?;
    }
    Ok(())
}

/// Whether the total on the buy button is `points`; if not, what was read instead (for the log).
fn costs(ctx: &mut Ctx, points: u64) -> Step<Result<(), String>> {
    let mut seen = Vec::new();
    // The number may still be changing after the amount was typed.
    for _ in 0..3 {
        seen = reads(ctx, "fishing_purchase_button", NUMBER_READS)?;
        if numbers(&seen).any(|n| n == points) {
            return Ok(Ok(()));
        }
        ctx.sleep_ms(250)?;
    }
    Ok(Err(format!("{seen:?}")))
}

fn set_amount(ctx: &mut Ctx, n: u32) -> Step {
    ctx.click_key("fishing_purchase_amount_box")?;
    ctx.sleep_ms(150)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.sleep_ms(100)?;
    ctx.type_text(&n.to_string())?;
    ctx.sleep_ms(150)?;
    // Click the window's title (only a label) so the box lets go and the game takes the number.
    ctx.click_key_center("fishing_purchase_title_region")?;
    ctx.sleep_ms(400)
}

/// Buy up to `want` in the open Confirm Purchase window. `points`: what there is to spend.
fn confirm(ctx: &mut Ctx, item: &FishingShopItem, want: u32, points: u64) -> Step<Outcome> {
    let limits: Vec<(u64, u64)> =
        reads(ctx, "fishing_purchase_limit_region", LIMIT_READS)?.iter().filter_map(|t| shop::parse_limit(t)).collect();
    if shop::agreed(limits.iter().map(|l| l.0)) != Some(1) {
        set_amount(ctx, 1)?;
    }
    // The price of one tells a misread name or a changed price apart from the real thing.
    if let Err(seen) = costs(ctx, item.price)? {
        let shot = save_shot(ctx, "price");
        ctx.warn(format!(
            "Captain Flarg: one {} should cost {}, but the shop says {seen}; not buying it. The game may have \
             changed the price.{shot}",
            item.name,
            shop::points(item.price)
        ));
        return Ok(Outcome::Skipped);
    }
    let most = shop::agreed(limits.iter().map(|l| l.1));
    let n = want.min(most.map_or(u32::MAX, |m| u32::try_from(m).unwrap_or(u32::MAX)));
    if n == 0 {
        return Ok(Outcome::SoldOut);
    }
    let total = n as u64 * item.price;
    if n > 1 {
        set_amount(ctx, n)?;
        if let Err(seen) = costs(ctx, total)? {
            let shot = save_shot(ctx, "total");
            ctx.warn(format!(
                "Captain Flarg: {n}x {} should cost {}, but the shop says {seen}; not buying.{shot}",
                item.name,
                shop::points(total)
            ));
            return Ok(Outcome::Skipped);
        }
    }
    // Whatever can stop this without buying comes first: from the click on, it counts as bought.
    let button = ctx.region("fishing_purchase_button")?.center();
    ctx.ensure_focus()?;
    ctx.checkpoint()?;
    let expected = points.saturating_sub(total);
    let last = match press_buy(ctx, button, expected) {
        Ok(last) => last,
        Err(e) => {
            record(ctx, item, n);
            return Err(e);
        }
    };
    // A single digit can't be read, but it isn't the number from before either.
    if last == Some(expected) || (last.is_none() && expected < 10) {
        return Ok(Outcome::Bought(n));
    }
    if last == Some(points) {
        let shot = save_shot(ctx, "not-bought");
        ctx.warn(format!(
            "Captain Flarg: pressed the buy button for {n}x {}, but you still have {}.{shot}",
            item.name,
            shop::points(points)
        ));
        return Ok(Outcome::Skipped);
    }
    // Counted as bought: the other mistake would spend the points a second time.
    let shot = save_shot(ctx, "unclear");
    ctx.warn(format!(
        "Captain Flarg: pressed the buy button for {n}x {}, but your points ({}) aren't the expected {}. Counting it \
         as bought.{shot}",
        item.name,
        last.map_or("unreadable".into(), group_thousands),
        group_thousands(expected)
    ));
    Ok(Outcome::Bought(n))
}

/// Press the buy button and wait for the proof that it worked: the points going down to `expected`.
/// Returns the last points that could be read.
fn press_buy(ctx: &mut Ctx, button: (i32, i32), expected: u64) -> Step<Option<u64>> {
    ctx.click_xy(button.0, button.1)?;
    let end = Instant::now() + Duration::from_secs(5);
    let mut last = None;
    while Instant::now() < end {
        ctx.sleep_ms(300)?;
        let seen = reads(ctx, "fishing_shop_points_region", NUMBER_READS)?;
        if numbers(&seen).any(|p| p == expected) {
            return Ok(Some(expected));
        }
        last = shop::agreed(numbers(&seen)).or(last);
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::capture::{Frame, frame_from_png};
    use crate::platform::ocr::OcrService;

    fn config(rules: &[(&str, u32)]) -> FishingShopConfig {
        let mut c = FishingShopConfig { enabled: true, ..Default::default() };
        for (name, per_day) in rules {
            let r = c.items.get_mut(*name).unwrap();
            (r.buy, r.per_day) = (true, *per_day);
        }
        c
    }

    fn names(w: &[(&'static FishingShopItem, u32)]) -> Vec<(&'static str, u32)> {
        w.iter().map(|(i, n)| (i.name, *n)).collect()
    }

    #[test]
    fn daily_stock_is_bought_first() {
        let cfg = config(&[("Lucky Potion", 2500), ("Heavenly Potion", 1), ("Potion of Bound", 2)]);
        let all = [("Potion of Bound", 2), ("Heavenly Potion", 1), ("Lucky Potion", 2500)];
        assert_eq!(names(&wanted(&cfg, &Day::default(), false)), all);
        // What was bought or sold out today is left out.
        let day = Day {
            bought: [("Potion of Bound".into(), 1), ("Lucky Potion".into(), 2500)].into(),
            sold_out: vec!["Heavenly Potion".into()],
            ..Day::default()
        };
        assert_eq!(names(&wanted(&cfg, &day, false)), [("Potion of Bound", 1)]);
        // A manual run looks at the sold-out ones again.
        assert_eq!(names(&wanted(&cfg, &day, true)), [("Potion of Bound", 1), ("Heavenly Potion", 1)]);
    }

    #[test]
    fn trips_stop_when_there_is_nothing_to_gain() {
        let cfg = config(&[("Warp Potion", 1)]);
        assert!(due(&cfg, &Day::default()));
        assert!(!due(&FishingShopConfig { enabled: false, ..cfg.clone() }, &Day::default()));
        assert!(!due(&config(&[]), &Day::default()));
        assert!(!due(&cfg, &Day { bought: [("Warp Potion".into(), 1)].into(), ..Day::default() }));
        assert!(!due(&cfg, &Day { sold_out: vec!["Warp Potion".into()], ..Day::default() }));
        assert!(!due(&cfg, &Day { out_of_points: true, ..Day::default() }));
        assert!(!due(&cfg, &Day { trips: MAX_TRIPS, ..Day::default() }));
    }

    #[test]
    fn opens_the_shop_from_the_conversation() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(shop_option(&l(&["Ooen", "Who ore you?", "Leove"])), 0);
        assert_eq!(shop_option(&l(&["Who ore you?", "Open Shop", "Leove"])), 1);
        assert_eq!(shop_option(&l(&["", "", ""])), 0);
    }

    fn preset(key: &str) -> Rect {
        let v = crate::config::calibration::PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == key).unwrap().1;
        Rect::new(v[0], v[1], v[2], v[3])
    }

    /// Screenshots of the shop, in the preset's coordinates: the Buy tab scrolled to the top and to the
    /// bottom, and Confirm Purchase for an Eternal Flame (1 / 1,000) and a Potion of Bound (1 / 2).
    fn shot(name: &str) -> Frame {
        let png: &[u8] = match name {
            "top" => include_bytes!("../../tests/fixtures/fishing/shop_top.png"),
            "bottom" => include_bytes!("../../tests/fixtures/fishing/shop_bottom.png"),
            "confirm_flame" => include_bytes!("../../tests/fixtures/fishing/shop_confirm_flame.png"),
            "confirm_bound" => include_bytes!("../../tests/fixtures/fishing/shop_confirm_bound.png"),
            _ => panic!("no such screenshot"),
        };
        frame_from_png(png, (420, 240)).unwrap()
    }

    /// The card of every item, as (item index, its slot).
    fn cards() -> impl Iterator<Item = (usize, Slot)> {
        (0..ITEMS.len()).map(|i| (i, slots_from(i)[0]))
    }

    #[test]
    fn every_card_is_tried_once() {
        for i in 0..ITEMS.len() {
            let slots = slots_from(i);
            assert_eq!(slots.len(), 16);
            assert_eq!(slots.iter().collect::<std::collections::HashSet<_>>().len(), 16);
        }
    }

    /// Every item's click point is in the middle of its card: the card's bright sides are half a card
    /// away on both sides.
    #[test]
    fn click_points_are_inside_the_cards() {
        let list = preset("fishing_shop_items_region");
        for (i, slot) in cards() {
            let f = shot(if slot.bottom { "bottom" } else { "top" });
            let (x, y) = slot.center(list);
            assert!(list.contains(x, y), "{}", ITEMS[i].name);
            let side = |from: i32, to: i32| {
                (from..to).any(|x| (y - 20..y + 20).all(|y| f.pixel(x, y).is_some_and(|p| p.iter().all(|c| *c >= 70))))
            };
            assert!(side(x - 92, x - 80) && side(x + 80, x + 92), "{} at {x},{y}", ITEMS[i].name);
        }
    }

    /// The preset's regions read on the screenshots with Windows OCR (needs the English OCR language,
    /// so it isn't part of the normal test run): `cargo test -- --ignored reads_the_fishing_shop`.
    #[test]
    #[ignore]
    fn reads_the_fishing_shop() {
        let ocr = OcrService::start();
        let t0 = Instant::now();
        while ocr.status().is_err() && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        ocr.status().unwrap();
        let read_rect = |f: &Frame, r: Rect, options: &[OcrOptions]| -> Vec<String> {
            let f = f.crop(r).unwrap();
            options.iter().map(|o| ocr_text(&ocr, &f, *o)).collect()
        };
        let read = |f: &Frame, key: &str, options: &[OcrOptions]| {
            let texts = read_rect(f, preset(key), options);
            println!("{key}: {texts:?}");
            texts
        };
        for name in ["top", "bottom", "confirm_flame", "confirm_bound"] {
            let f = shot(name);
            println!("-- {name}");
            assert!(says(&read(&f, "fishing_shop_title_region", TITLE_READS), "Fishing Shop"));
            let points = read(&f, "fishing_shop_points_region", NUMBER_READS);
            assert_eq!(shop::agreed(numbers(&points)), Some(9292));
            let confirm = says(&read(&f, "fishing_purchase_title_region", TITLE_READS), "Confirm Purchase");
            assert_eq!(confirm, name.starts_with("confirm"));
        }
        for (name, price, most) in [("confirm_flame", 900, 1000), ("confirm_bound", 2000, 2)] {
            let f = shot(name);
            assert!(numbers(&read(&f, "fishing_purchase_button", NUMBER_READS)).any(|n| n == price));
            let limits: Vec<_> = read(&f, "fishing_purchase_limit_region", LIMIT_READS)
                .iter()
                .filter_map(|t| shop::parse_limit(t))
                .collect();
            assert_eq!(shop::agreed(limits.iter().map(|l| l.0)), Some(1));
            assert_eq!(shop::agreed(limits.iter().map(|l| l.1)), Some(most));
        }
        // The names are only readable on the cards here: the screenshots with an item selected have
        // Confirm Purchase over part of it.
        let list = preset("fishing_shop_items_region");
        for (i, slot) in cards() {
            let f = shot(if slot.bottom { "bottom" } else { "top" });
            let (x, _) = slot.center(list);
            let name_y = list.y + [[142, 356], [86, 300]][slot.bottom as usize][slot.row];
            let texts = read_rect(&f, Rect::new(x - 82, name_y - 20, 165, 40), NAME_READS);
            println!("{}: {texts:?}", ITEMS[i].name);
            assert_eq!(texts.iter().find_map(|t| shop::match_item(t)), Some(&ITEMS[i]));
        }
    }
}
