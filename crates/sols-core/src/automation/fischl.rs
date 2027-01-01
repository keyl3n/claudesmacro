//! Buying from Fischl, who always sits in the same place and has new items every day (see [`crate::data::fischl`]).
//!
//! Her shop has up to three pages with three cards each. A card is face down until it's clicked; then it shows an item
//! and two buttons, one with the price in Coins and one in Points. A click on a price buys the whole stack without
//! asking, and "Sold Out" takes the buttons' place. What it looks like (1920x1080, Roblox windowed):
//! `tests/fixtures/fischl`.
//!
//! All pages are read before anything is bought, so that the most important items come first. Right before the click,
//! the card is read again: name, amount and price have to belong together. What she had today is kept in
//! `data/fischl.json`, so the next trip is made when she has something new, or when there may be enough Coins or Points
//! for the rest.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config::calibration::{Rect, key_info};
use crate::config::{FischlConfig, PayWith};
use crate::data::fischl::{self as shop, Offer};
use crate::data::merchants::Currency;
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::{OcrOptions, OcrService};
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, load_saved};

use super::ctx::{Abort, Ctx, Step, fail};
use super::game_digits::{self, Ink};
use super::merchant::ocr_text;
use super::{dialogue, paths, storage_upgrade, ui};

const TITLE: &str = "fischl_title_region";
const CARDS: &str = "fischl_cards_region";
const CLOSE: &str = "fischl_close_button";
const NEXT: &str = "fischl_next_region";
const PREVIOUS: &str = "fischl_previous_region";
const POINTS: &str = "points_region";

/// Calibration entries buying can't run without.
pub const REQUIRED: &[&str] =
    &["npc_dialogue_box", "npc_dialogue_options_region", TITLE, CARDS, CLOSE, NEXT, PREVIOUS, "coins_region", POINTS];

/// Trips per day, at most: something that goes wrong every time shouldn't keep the macro walking there.
const MAX_TRIPS: u32 = 4;
/// Walks per trip, at most.
const WALKS: u32 = 3;
/// Cards on a page.
const ON_PAGE: usize = 3;
/// She has three pages at most. One more, in case that changes.
const MAX_PAGES: usize = 4;
/// Her shop counts as new this long after 00:00 UTC, in case the PC's clock is a little ahead: the old day's items
/// would otherwise pass for the new day's.
const RESET_MARGIN_MIN: i64 = 3;
/// When to come back for what there weren't enough Coins or Points for.
const SAVE_UP_S: i64 = 6 * 3600;
/// When to come back after something went wrong.
const RETRY_S: i64 = 3600;
/// Purple, like the Points in her shop.
const COLOR: u32 = 0x9169FF;

const fn read(scale: u32, color_mask: Option<([u8; 3], u8)>) -> OcrOptions {
    OcrOptions { scale, color_mask }
}

const WHITE: Option<([u8; 3], u8)> = Some(([255, 255, 255], 80));
const NAME_READS: &[OcrOptions] = &[read(4, None), read(3, WHITE), read(2, None), read(3, None), read(4, WHITE)];

// ---------------------------------------------------------------------------------------------
// What she had today

/// Today's shop (`data/fischl.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Day {
    /// The day this belongs to; a different one means that she has new items.
    day: String,
    /// What she had, once that's known.
    stock: Option<Vec<Stocked>>,
    /// Don't come back before this (unix seconds).
    not_before: i64,
    trips: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Stocked {
    item: String,
    amount: u32,
    sold_out: bool,
}

fn today() -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(RESET_MARGIN_MIN)).date_naive().to_string()
}

fn load() -> Day {
    let day: Day = load_saved(&data_dir().join("fischl.json")).or_default();
    if day.day == today() { day } else { Day { day: today(), ..Day::default() } }
}

fn update(change: impl FnOnce(&mut Day)) {
    let mut day = load();
    change(&mut day);
    if let Ok(json) = serde_json::to_string_pretty(&day)
        && let Err(e) = atomic_write(&data_dir().join("fischl.json"), json.as_bytes())
    {
        tracing::warn!("saving what Fischl had today failed: {e}");
    }
}

fn due(cfg: &FischlConfig, day: &Day, now: i64) -> bool {
    let something_to_buy = match &day.stock {
        Some(stock) => stock.iter().any(|s| !s.sold_out && cfg.rule(&s.item).is_some()),
        None => cfg.wants_to_buy(),
    };
    cfg.enabled && something_to_buy && day.trips < MAX_TRIPS && now >= day.not_before
}

/// Is a trip to her worth making now?
pub fn due_now(cfg: &FischlConfig) -> bool {
    cfg.enabled && due(cfg, &load(), chrono::Utc::now().timestamp())
}

// ---------------------------------------------------------------------------------------------
// The trip

/// What happened on this visit, for the log and the webhook.
#[derive(Default)]
struct Report {
    bought: Vec<(Offer, Currency, u64)>,
    /// Something on the list that there wasn't enough for.
    too_expensive: Vec<String>,
    /// Something on the list that couldn't be bought for another reason (the log says which).
    failed: bool,
}

/// Walk to Fischl and buy what's on the list.
pub fn visit(ctx: &mut Ctx) -> Step {
    // Not being in the game (a rejoin) says nothing about her shop, so that isn't one of the day's trips.
    ctx.require_in_game()?;
    let cfg = ctx.cfg.fischl.clone();
    if !cfg.wants_to_buy() {
        return fail("no item is ticked to buy from Fischl (Merchants page)");
    }
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        let label = key_info(k).map_or(*k, |i| i.label);
        return fail(format!("'{label}' isn't calibrated (Calibration page)"));
    }
    if let Err(e) = ctx.shared.ocr.status() {
        return fail(format!("her items are read with OCR, which isn't working ({e})"));
    }
    let mut report = Report::default();
    let result = trip(ctx, &cfg, &mut report);
    if matches!(result, Ok(()) | Err(Abort::Failed(_))) {
        let wait = match () {
            () if result.is_err() || report.failed => RETRY_S,
            () if !report.too_expensive.is_empty() => SAVE_UP_S,
            () => 0,
        };
        update(|d| {
            d.trips += u32::from(!ctx.manual);
            d.not_before = chrono::Utc::now().timestamp() + wait;
        });
    }
    result
}

fn trip(ctx: &mut Ctx, cfg: &FischlConfig, report: &mut Report) -> Step {
    close_leftover(ctx)?;
    walk_until_open(ctx)?;
    let result = buy_all(ctx, cfg, report);
    finish(ctx, cfg, report, result.is_ok());
    // Whatever happened, don't leave the window in front of the next task.
    if !matches!(result, Err(Abort::Stopped | Abort::Rejoined)) {
        ctx.critical(close)?;
    }
    result
}

/// Walk to Fischl and open her shop. If it doesn't open, reset and walk there again.
fn walk_until_open(ctx: &mut Ctx) -> Step {
    for walk in 1.. {
        ctx.status("Walking to Fischl");
        ui::prelude(ctx)?;
        paths::play_named(ctx, "fischl")?;
        ctx.sleep_ms(500)?;
        if ctx.critical(open)? {
            break;
        }
        if walk == WALKS {
            let shot = ctx.save_shot("fischl", "not-open");
            return fail(format!(
                "Fischl's shop didn't open after {WALKS} walks to her. Check the 'fischl' path (Paths page).{shot}"
            ));
        }
        let shot = if walk == 1 { ctx.save_shot("fischl", "missed") } else { String::new() };
        ctx.log(format!("Fischl's shop didn't open; walking to her again.{shot}"));
    }
    Ok(())
}

/// "Who are you?", "[ Shop ]", "[ Quests ]", "Nothing". The colored ones don't always read.
fn shop_option(labels: &[String]) -> Option<usize> {
    dialogue::pick_option(labels, &["Shop"]).or((labels.len() == 4).then_some(1))
}

/// Talk to her and pick the shop. False when nobody is there (the walk ended somewhere else).
fn open(ctx: &mut Ctx) -> Step<bool> {
    for _ in 0..2 {
        ctx.tap("e", 80)?;
        ctx.sleep_ms(1000)?;
        if !dialogue::is_open(ctx) {
            continue;
        }
        let Some(buttons) = dialogue::wait_options(ctx, 24)? else { continue };
        let labels = dialogue::option_labels(ctx, &buttons)?;
        let Some(option) = shop_option(&labels) else {
            ctx.log(format!("That isn't Fischl: her options would include Shop, and these are {labels:?}"));
            return Ok(false);
        };
        ctx.shared.state.write().fischl_shop_open = true;
        dialogue::click_option(ctx, buttons[option])?;
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end {
            ctx.sleep_ms(300)?;
            if is_open(ctx)? {
                // The cards slide in.
                ctx.sleep_ms(500)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn is_open(ctx: &mut Ctx) -> Step<bool> {
    let text = ctx.ocr_key(TITLE, read(2, None))?;
    Ok(is_title(&text))
}

/// The game's font draws "a" like "o".
fn is_title(text: &str) -> bool {
    fuzzy::partial_ratio(&text.to_lowercase().replace('a', "o"), "doily shop") >= 0.8
}

/// Click the X until the window is gone. That ends the conversation too.
fn close(ctx: &mut Ctx) -> Step {
    for _ in 0..4 {
        if !is_open(ctx)? {
            ctx.shared.state.write().fischl_shop_open = false;
            dialogue::close_if_open(ctx, "Fischl")?;
            return Ok(());
        }
        ctx.click_key(CLOSE)?;
        ctx.sleep_ms(600)?;
    }
    let shot = ctx.save_shot("fischl", "not-closed");
    fail(format!("Fischl's shop didn't close.{shot}"))
}

/// Close her shop if something that was stopped left it open.
pub fn close_leftover(ctx: &mut Ctx) -> Step {
    if !ctx.shared.state.read().fischl_shop_open {
        return Ok(());
    }
    ctx.focus()?;
    if is_open(ctx)? {
        ctx.log("Fischl's shop was left open; closing it first");
        ctx.critical(close)?;
    }
    ctx.shared.state.write().fischl_shop_open = false;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The cards

/// What a card shows.
#[derive(Clone, Debug, PartialEq)]
enum Card {
    /// Face down, or nothing that looks like a card.
    Closed,
    Offer(Offer),
    /// The item, if its name can be read.
    SoldOut(Option<&'static shop::FischlItem>),
    /// It has prices, but they don't fit the name: what was read.
    Unclear(String),
}

/// A part of card `i`, measured on all three cards as 733x365.
fn on_card(cards: Rect, i: usize, x: i32, y: i32, w: i32, h: i32) -> Rect {
    let (x0, x1) = (x + 248 * i as i32, x + 248 * i as i32 + w);
    let (sx, sy) = (|x: i32| cards.x + x * cards.w / 733, |y: i32| cards.y + y * cards.h / 365);
    Rect::new(sx(x0), sy(y), sx(x1) - sx(x0), sy(y + h) - sy(y))
}

fn name_area(cards: Rect, i: usize) -> Rect {
    on_card(cards, i, 22, 148, 192, 26)
}

/// Inside the button, beside the corners of its frame.
fn price_area(cards: Rect, i: usize, currency: Currency) -> Rect {
    on_card(cards, i, if currency == Currency::Coins { 8 } else { 124 }, 326, 105, 30)
}

/// The picture of the item, where a click opens a closed card and does nothing on an open one.
fn picture_area(cards: Rect, i: usize) -> Rect {
    on_card(cards, i, 70, 30, 97, 50)
}

fn read_card(ocr: &OcrService, all: &Frame, i: usize) -> Card {
    let cards = all.rect;
    let price = |currency, ink| all.crop(price_area(cards, i, currency)).and_then(|f| game_digits::read_price(&f, ink));
    let (coins, points) = (price(Currency::Coins, Ink::Gold), price(Currency::Points, Ink::Purple));
    let names = || -> Vec<String> {
        let Some(f) = all.crop(name_area(cards, i)) else { return Vec::new() };
        NAME_READS.iter().map(|o| ocr_text(ocr, &f, *o)).collect()
    };
    if coins.is_some() || points.is_some() {
        let names = names();
        return match shop::offer(&names, coins, points) {
            Some(offer) => Card::Offer(offer),
            None => Card::Unclear(format!("{names:?} for {coins:?} Coins or {points:?} Points")),
        };
    }
    let button = all.crop(on_card(cards, i, 8, 326, 221, 30));
    let sold_out = button.is_some_and(|f| {
        [read(2, None), read(3, None)].into_iter().any(|o| fuzzy::ratio(&ocr_text(ocr, &f, o), "sold out") >= 0.7)
    });
    if sold_out {
        Card::SoldOut(names().iter().find_map(|n| shop::parse_name(n)).map(|(item, _)| item))
    } else {
        Card::Closed
    }
}

fn look_at_cards(ctx: &mut Ctx) -> Step<[Card; ON_PAGE]> {
    let r = ctx.region(CARDS)?;
    let Some(all) = ctx.grab(r) else { return fail("screen capture failed") };
    Ok(std::array::from_fn(|i| read_card(&ctx.shared.ocr, &all, i)))
}

/// Turn over the cards of this page and read them.
fn read_page(ctx: &mut Ctx) -> Step<[Card; ON_PAGE]> {
    let mut cards = look_at_cards(ctx)?;
    for _ in 0..3 {
        let closed: Vec<usize> = (0..ON_PAGE).filter(|i| cards[*i] == Card::Closed).collect();
        let unclear = cards.iter().any(|c| matches!(c, Card::Unclear(_)));
        if closed.is_empty() && !unclear {
            break;
        }
        let all = ctx.region(CARDS)?;
        for i in &closed {
            let (x, y) = picture_area(all, *i).center();
            ctx.click_xy(x, y)?;
            ctx.sleep_ms(250)?;
        }
        // They take a second to turn.
        ctx.sleep_ms(if closed.is_empty() { 300 } else { 1500 })?;
        cards = look_at_cards(ctx)?;
    }
    Ok(cards)
}

/// Is there a white arrow on its dark button? It's only there when there's a page on that side.
fn is_arrow(f: &Frame) -> bool {
    let all = f.width() * f.height();
    let count = |like: &dyn Fn([u8; 3]) -> bool| {
        (0..f.height())
            .flat_map(|y| (0..f.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| f.local(x, y).is_some_and(like))
            .count() as i32
    };
    let white = count(&|p| p.iter().all(|c| *c >= 215));
    let dark = count(&|p| p.iter().all(|c| *c <= 110));
    white * 100 >= all * 5 && white * 100 <= all * 45 && dark * 100 >= all * 45
}

fn has_arrow(ctx: &mut Ctx, key: &str) -> Step<bool> {
    let r = ctx.region(key)?;
    Ok(ctx.grab(r).is_some_and(|f| is_arrow(&f)))
}

/// One page further or back.
fn turn(ctx: &mut Ctx, key: &str) -> Step {
    ctx.click_key_center(key)?;
    ctx.sleep_ms(700)
}

/// Every page, from the first one. The last one is open afterwards.
fn read_pages(ctx: &mut Ctx) -> Step<Vec<[Card; ON_PAGE]>> {
    ctx.status("Looking at what Fischl has today");
    for _ in 0..MAX_PAGES {
        if !has_arrow(ctx, PREVIOUS)? {
            break;
        }
        turn(ctx, PREVIOUS)?;
    }
    let mut pages: Vec<[Card; ON_PAGE]> = Vec::new();
    let mut lost = 0;
    loop {
        ctx.checkpoint()?;
        let page = read_page(ctx)?;
        // A click on the arrow that did nothing leaves the same page there.
        if pages.last() == Some(&page) {
            lost += 1;
        } else {
            pages.push(page);
        }
        if lost > 1 || pages.len() >= MAX_PAGES || !has_arrow(ctx, NEXT)? {
            return Ok(pages);
        }
        turn(ctx, NEXT)?;
    }
}

// ---------------------------------------------------------------------------------------------
// Buying

/// What can be spent, apart from what should be kept. `None` when it couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Budget {
    coins: Option<u64>,
    points: Option<u64>,
}

impl Budget {
    fn of(self, currency: Currency) -> Option<u64> {
        if currency == Currency::Coins { self.coins } else { self.points }
    }
}

/// What to pay with, if there's enough for it.
fn choose(pay: PayWith, coins_per_point: u64, offer: &Offer, budget: Budget) -> Option<Currency> {
    use Currency::{Coins, Points};
    let in_order: &[Currency] = match pay {
        PayWith::Coins => &[Coins],
        PayWith::Points => &[Points],
        PayWith::CoinsFirst => &[Coins, Points],
        PayWith::PointsFirst => &[Points, Coins],
        PayWith::Cheaper => {
            // From the list, because one of the two may not have been read.
            let n = u64::from(offer.amount);
            if n * offer.item.coins <= (n * offer.item.points).saturating_mul(coins_per_point) {
                &[Coins, Points]
            } else {
                &[Points, Coins]
            }
        }
    };
    let enough = |c: &Currency| offer.price(*c).is_some_and(|p| budget.of(*c).is_some_and(|b| p <= b));
    in_order.iter().copied().find(enough)
}

/// The number in the bottom left corner, once two looks in a row agree on it.
fn your_points(ctx: &mut Ctx) -> Step<Option<u64>> {
    storage_upgrade::read_number(ctx, POINTS, Ink::Purple)
}

fn budget(ctx: &mut Ctx, cfg: &FischlConfig) -> Step<Budget> {
    let coins = storage_upgrade::your_coins(ctx)?.map(|n| n.saturating_sub(cfg.keep_coins));
    let points = your_points(ctx)?.map(|n| n.saturating_sub(cfg.keep_points));
    Ok(Budget { coins, points })
}

fn buy_all(ctx: &mut Ctx, cfg: &FischlConfig, report: &mut Report) -> Step {
    let pages = read_pages(ctx)?;
    let mut at = pages.len() - 1;
    let mut offers: Vec<(usize, usize, Offer)> = Vec::new();
    let mut stock: Vec<Stocked> = Vec::new();
    let mut all_read = true;
    for (page, cards) in pages.iter().enumerate() {
        for (i, card) in cards.iter().enumerate() {
            match card {
                Card::Offer(o) => {
                    offers.push((page, i, *o));
                    stock.push(Stocked { item: o.item.name.into(), amount: o.amount, sold_out: false });
                }
                Card::SoldOut(item) => stock.push(Stocked {
                    item: item.map(|i| i.name.to_string()).unwrap_or_default(),
                    amount: 0,
                    sold_out: true,
                }),
                Card::Unclear(what) => {
                    all_read = false;
                    let shot = if page == at { ctx.save_shot("fischl", "unclear") } else { String::new() };
                    ctx.warn(format!(
                        "Fischl: an item's name and price don't fit together: {what}. Skipping it.{shot}"
                    ));
                }
                Card::Closed => {
                    all_read = false;
                    ctx.warn(format!("Fischl: card {} on page {} didn't open", i + 1, page + 1));
                }
            }
        }
    }
    report.failed |= !all_read;
    if stock.is_empty() {
        let shot = ctx.save_shot("fischl", "nothing-read");
        return fail(format!("none of Fischl's cards could be read.{shot}"));
    }
    let list: Vec<String> = offers.iter().map(|(_, _, o)| o.label()).collect();
    ctx.log(format!("Fischl has today: {}", if list.is_empty() { "nothing left".into() } else { list.join(", ") }));
    // What couldn't be read may be something on the list, so that needs another look.
    update(|d| d.stock = all_read.then_some(stock));

    let wanted = cfg.wanted();
    offers.retain(|(_, _, o)| wanted.contains(&o.item.name));
    offers.sort_by_key(|(_, _, o)| wanted.iter().position(|n| *n == o.item.name));
    for (page, i, offer) in offers {
        let Some(rule) = cfg.rule(offer.item.name) else { continue };
        // Other tasks can take over between two purchases, but not during one.
        ctx.checkpoint()?;
        let have = budget(ctx, cfg)?;
        let Some(currency) = choose(rule.pay_with, cfg.coins_per_point, &offer, have) else {
            let costs = |c: Currency| offer.price(c).map(|p| c.amount(p));
            let costs: Vec<String> = [Currency::Coins, Currency::Points].into_iter().filter_map(costs).collect();
            let spend = |c: Currency| have.of(c).map_or("an unreadable amount".into(), |n| c.amount(n));
            ctx.log(format!(
                "Fischl: not buying {} for {}: you have {} and {} to spend, and it's set to \"{}\"",
                offer.label(),
                costs.join(" or "),
                spend(Currency::Coins),
                spend(Currency::Points),
                rule.pay_with.label()
            ));
            report.too_expensive.push(offer.label());
            continue;
        };
        ctx.status(format!("Fischl: buying {}", offer.label()));
        ctx.critical(|ctx| {
            while at != page {
                turn(ctx, if at < page { NEXT } else { PREVIOUS })?;
                at = if at < page { at + 1 } else { at - 1 };
            }
            buy(ctx, i, offer, currency, report)
        })?;
    }
    Ok(())
}

/// One purchase from the open page.
fn buy(ctx: &mut Ctx, i: usize, offer: Offer, currency: Currency, report: &mut Report) -> Step {
    let price = offer.price(currency).unwrap_or_default();
    let now = &read_page(ctx)?[i];
    if !matches!(now, Card::Offer(o) if o.item == offer.item && o.amount == offer.amount && o.price(currency) == Some(price))
    {
        report.failed = true;
        let shot = ctx.save_shot("fischl", "changed");
        ctx.warn(format!("Fischl: {} isn't where it was before; not buying it.{shot}", offer.label()));
        return Ok(());
    }
    let cards = ctx.region(CARDS)?;
    let (x, y) = price_area(cards, i, currency).center();
    ctx.click_xy(x, y)?;
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        ctx.sleep_ms(400)?;
        if matches!(look_at_cards(ctx)?[i], Card::SoldOut(_)) {
            ctx.stat(Stat::FischlBought(offer.item.name, offer.amount.into()));
            ctx.log(format!("Bought {} from Fischl for {}", offer.label(), currency.amount(price)));
            update(|d| {
                let stock = d.stock.iter_mut().flatten();
                stock.filter(|s| s.item == offer.item.name).for_each(|s| s.sold_out = true);
            });
            report.bought.push((offer, currency, price));
            return Ok(());
        }
    }
    report.failed = true;
    let shot = ctx.save_shot("fischl", "not-bought");
    ctx.warn(format!(
        "Fischl: {} didn't show as sold out after clicking on {}.{shot}",
        offer.label(),
        currency.amount(price)
    ));
    Ok(())
}

/// Log what was bought and post it to the webhook. The shop is still open.
fn finish(ctx: &mut Ctx, cfg: &FischlConfig, report: &Report, complete: bool) {
    if report.bought.is_empty() {
        if complete && ctx.manual {
            ctx.shared.notice(match report.too_expensive.as_slice() {
                [] => "Fischl has nothing from your list, or you already bought it".to_string(),
                items => format!("There isn't enough to buy {} from Fischl", items.join(", ")),
            });
        }
        return;
    }
    let lines: Vec<String> = report
        .bought
        .iter()
        .map(|(o, currency, price)| format!("{} ({})", o.label(), currency.amount(*price)))
        .collect();
    ctx.shared.stats.lock().add_history("merchant", format!("Bought from Fischl: {}", lines.join(", ")));
    if ctx.manual {
        ctx.shared.notice(format!("Bought from Fischl: {}", lines.join(", ")));
    }
    if cfg.webhook_summary {
        ctx.webhook_status("Bought from Fischl", &lines.join("\n"), COLOR, cfg.screenshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FischlRule;
    use crate::config::calibration::PRESET_WINDOWED_1080;
    use crate::platform::capture::frame_from_png;

    fn place(key: &str) -> Rect {
        let v = PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == key).unwrap().1;
        Rect::new(v[0], v[1], v[2], v[3])
    }

    /// The three cards of a page.
    fn page(png: &[u8]) -> Frame {
        let r = place(CARDS);
        let f = frame_from_png(png, (r.x, r.y)).unwrap();
        assert_eq!((f.width(), f.height()), (r.w, r.h));
        f
    }

    const PAGES: [&[u8]; 4] = [
        include_bytes!("../../tests/fixtures/fischl/page1.png"),
        include_bytes!("../../tests/fixtures/fischl/page1_sold_out.png"),
        include_bytes!("../../tests/fixtures/fischl/page2.png"),
        include_bytes!("../../tests/fixtures/fischl/page3.png"),
    ];

    fn offer(name: &str, amount: u32) -> Offer {
        let item = shop::lookup(name).unwrap();
        let price = |each: u64| Some(each * u64::from(amount));
        Offer { item, amount, coins: price(item.coins), points: price(item.points) }
    }

    /// The whole window face down, by night with both arrows and by day on the first page.
    fn closed(png: &[u8]) -> Frame {
        frame_from_png(png, (500, 323)).unwrap()
    }

    #[test]
    fn reads_the_prices() {
        let prices: Vec<Vec<(Option<u64>, Option<u64>)>> = PAGES
            .iter()
            .map(|png| {
                let f = page(png);
                let read = |i, c, ink| game_digits::read_price(&f.crop(price_area(f.rect, i, c)).unwrap(), ink);
                (0..ON_PAGE)
                    .map(|i| (read(i, Currency::Coins, Ink::Gold), read(i, Currency::Points, Ink::Purple)))
                    .collect()
            })
            .collect();
        assert_eq!(
            prices,
            [
                [(Some(18_750), Some(25)), (Some(1_000), Some(2)), (Some(10_500), Some(21))],
                [(Some(18_750), Some(25)), (None, None), (Some(10_500), Some(21))],
                [(Some(5_500), Some(11)), (Some(5_000), Some(10)), (Some(6_000), Some(60))],
                [(Some(2_250), Some(25)), (Some(2_500), Some(25)), (Some(75_000), Some(350))],
            ]
        );
        for png in [
            &include_bytes!("../../tests/fixtures/fischl/closed.png")[..],
            include_bytes!("../../tests/fixtures/fischl/closed_day.png"),
        ] {
            let f = closed(png);
            for i in 0..ON_PAGE {
                for (c, ink) in [(Currency::Coins, Ink::Gold), (Currency::Points, Ink::Purple)] {
                    let button = f.crop(price_area(place(CARDS), i, c)).unwrap();
                    assert_eq!(game_digits::read_price(&button, ink), None);
                }
            }
        }
    }

    /// Needs the system's OCR, so it isn't part of the normal test run.
    #[test]
    #[ignore]
    fn reads_the_cards() {
        let ocr = OcrService::start();
        std::thread::sleep(Duration::from_secs(2));
        let read = |png: &[u8]| -> Vec<Card> {
            let f = page(png);
            (0..ON_PAGE).map(|i| read_card(&ocr, &f, i)).collect()
        };
        let [lucky_l, mixed, lucky] =
            [offer("Lucky Potion L", 1), offer("Mixed Potion", 25), offer("Lucky Potion", 21)].map(Card::Offer);
        assert_eq!(read(PAGES[0]), [mixed.clone(), lucky_l, lucky.clone()]);
        assert_eq!(read(PAGES[1]), [mixed, Card::SoldOut(shop::lookup("Lucky Potion L")), lucky]);
        let second = [offer("Speed Potion", 11), offer("Speed Potion L", 5), offer("Jewelry Potion", 3)];
        assert_eq!(read(PAGES[2]), second.map(Card::Offer));
        let third = [offer("Zombie Potion", 1), offer("Stella's Candle", 1), offer("Potion of Bound", 1)];
        assert_eq!(read(PAGES[3]), third.map(Card::Offer));
        for png in [
            &include_bytes!("../../tests/fixtures/fischl/closed.png")[..],
            include_bytes!("../../tests/fixtures/fischl/closed_day.png"),
        ] {
            let f = closed(png);
            let cards = f.crop(place(CARDS)).unwrap();
            assert!((0..ON_PAGE).all(|i| read_card(&ocr, &cards, i) == Card::Closed));
            let title = ocr_text(&ocr, &f.crop(place(TITLE)).unwrap(), read_options());
            assert!(is_title(&title), "{title}");
        }
    }

    fn read_options() -> OcrOptions {
        super::read(2, None)
    }

    #[test]
    fn titles() {
        assert!(is_title("Doily Shop") && is_title("Daily Shop") && is_title("X Doily shop"));
        assert!(!is_title("") && !is_title("Fishing Shop") && !is_title("Daily Quests"));
    }

    #[test]
    fn arrows_are_only_there_when_there_is_a_page() {
        let night = closed(include_bytes!("../../tests/fixtures/fischl/closed.png"));
        let day = closed(include_bytes!("../../tests/fixtures/fischl/closed_day.png"));
        let arrow = |f: &Frame, key| is_arrow(&f.crop(place(key)).unwrap());
        assert!(arrow(&night, NEXT) && arrow(&night, PREVIOUS));
        assert!(arrow(&day, NEXT) && !arrow(&day, PREVIOUS));
        // Snow where it would be.
        let snow = frame_from_png(include_bytes!("../../tests/fixtures/roulette/prize1.png"), (0, 0)).unwrap();
        assert!(!is_arrow(&snow));
    }

    #[test]
    fn what_to_pay_with() {
        use PayWith::*;
        let budget = |coins, points| Budget { coins: Some(coins), points: Some(points) };
        let rich = budget(10_000_000, 1_000_000);
        // 350 Points for 75,000 Coins: a Point is worth 214 Coins here.
        let bound = offer("Potion of Bound", 1);
        assert_eq!(choose(Coins, 0, &bound, rich), Some(Currency::Coins));
        assert_eq!(choose(Points, 0, &bound, rich), Some(Currency::Points));
        assert_eq!(choose(Cheaper, 250, &bound, rich), Some(Currency::Coins));
        assert_eq!(choose(Cheaper, 200, &bound, rich), Some(Currency::Points));
        // The other one if there isn't enough.
        let few_coins = budget(74_999, 350);
        assert_eq!(choose(Coins, 0, &bound, few_coins), None);
        assert_eq!(choose(CoinsFirst, 0, &bound, few_coins), Some(Currency::Points));
        assert_eq!(choose(Cheaper, 250, &bound, few_coins), Some(Currency::Points));
        assert_eq!(choose(PointsFirst, 0, &bound, budget(75_000, 349)), Some(Currency::Coins));
        assert_eq!(choose(PointsFirst, 0, &bound, budget(74_999, 349)), None);
        // Nothing is spent that can't be read.
        let unread = Budget { coins: None, points: Some(350) };
        assert_eq!(choose(Coins, 0, &bound, unread), None);
        assert_eq!(choose(CoinsFirst, 0, &bound, unread), Some(Currency::Points));
        assert_eq!(choose(Coins, 0, &Offer { coins: None, ..bound }, rich), None);
    }

    #[test]
    fn when_to_go() {
        let mut cfg = FischlConfig { enabled: true, ..Default::default() };
        let day = Day { day: today(), ..Default::default() };
        assert!(!due(&cfg, &day, 100), "nothing is ticked");
        cfg.items.insert("Rage Potion".into(), FischlRule { buy: true, ..Default::default() });
        assert!(due(&cfg, &day, 100), "a new day");
        assert!(!due(&FischlConfig { enabled: false, ..cfg.clone() }, &day, 100));
        assert!(!due(&cfg, &Day { trips: MAX_TRIPS, ..day.clone() }, 100));

        let stocked = |item: &str, sold_out| Stocked { item: item.into(), amount: 1, sold_out };
        let has = |stock: &[Stocked]| Day { stock: Some(stock.to_vec()), not_before: 200, ..day.clone() };
        // She doesn't have it today, or it's already bought.
        assert!(!due(&cfg, &has(&[stocked("Lucky Potion", false)]), 300));
        assert!(!due(&cfg, &has(&[stocked("Rage Potion", true)]), 300));
        // It's there, but there wasn't enough for it.
        assert!(!due(&cfg, &has(&[stocked("Rage Potion", false)]), 199));
        assert!(due(&cfg, &has(&[stocked("Rage Potion", false)]), 200));
    }

    #[test]
    fn finds_the_shop_option() {
        let labels = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(shop_option(&labels(&["Who ore you?", "[ Shop ]", "[ Quests ]", ""])), Some(1));
        assert_eq!(shop_option(&labels(&["Who ore you?", "T Shoo)", "", ""])), Some(1));
        assert_eq!(shop_option(&labels(&["Open", "Who are you?", "Leave"])), None);
    }
}
