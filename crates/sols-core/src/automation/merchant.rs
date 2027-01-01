//! Automatic merchant visits: when a merchant arrives, use the Merchant Teleporter, talk to the
//! merchant, exchange biome items for points (Jester), open the shop and buy what the Merchants
//! page asks for.
//!
//! Every step is checked on screen before the next: the dialogue box has to name a merchant, the
//! shop window's title has to show, and each item's name, price and stock are read before buying
//! and the stock again after. An item whose name and price don't agree with what that merchant is
//! known to sell (wiki prices) is never bought. With no teleporter, no merchant (a false
//! detection, or it already left) or anything else unexpected, the visit ends and the macro
//! carries on with its other tasks.
//!
//! What the windows look like (1920x1080, Roblox windowed): Mari's shop and dialogue in
//! `tests/fixtures/merchant`. The shop window shows one item at a time: "Fortune Spoid II | Epic",
//! "Stock Left: 3", an amount box, Set to Max, "Purchase for (6,000 Coins)", and a row of 5 item
//! buttons. The Jester's Item Exchanger has the same frame: the item name, the amount box,
//! "x18 Points in Total", Set to Max (further right), an Exchange button and 5 item buttons.

use std::time::{Duration, Instant};

use crate::config::AutoBuyConfig;
use crate::config::calibration::Rect;
use crate::data::merchants::{self, Currency, ExchangeItem, MerchantInfo, ShopItem};
use crate::platform::capture::Frame;
use crate::platform::ocr::{OcrOptions, OcrService};
use crate::platform::{fuzzy, input};
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{dialogue, fishing, storage_upgrade, ui};

pub const TELEPORTER: &str = "Merchant Teleporter";

/// Merchants leave 3 minutes after they arrive; a visit has to start well before that.
pub const LATEST_START_S: i64 = 150;

/// Merchants spawn at least 15 minutes apart (the timer even pauses while one is there), so a
/// merchant that was visited this recently is the same one, reported again.
pub const REVISIT_AFTER: Duration = Duration::from_secs(15 * 60);

/// White UI text (names, titles, prices) over the see-through window. The mask drops what shows
/// through it (the leaderboard behind Mari's shop is ~64 gray).
const WHITE: OcrOptions = OcrOptions { scale: 2, color_mask: Some(([255, 255, 255], 55)) };
/// The NPC name, tried in this order (see [`read_npc_name`]).
const NAME_READS: [OcrOptions; 4] = [
    WHITE,
    OcrOptions { scale: 3, ..WHITE },
    OcrOptions { scale: 4, ..WHITE },
    OcrOptions { scale: 3, color_mask: None },
];
/// "Stock Left: 3" is green.
const STOCK: OcrOptions = OcrOptions { scale: 3, color_mask: Some(([150, 255, 140], 70)) };
const STOCK_READS: [OcrOptions; 3] =
    [STOCK, OcrOptions { scale: 4, ..STOCK }, OcrOptions { scale: 3, color_mask: None }];
/// "x18 Points in Total" (purple) and button labels (green, white, red): plain autocontrast.
const PLAIN: OcrOptions = OcrOptions { scale: 2, color_mask: None };
const PRICE_READS: [OcrOptions; 4] = [WHITE, PLAIN, OcrOptions { scale: 3, ..WHITE }, OcrOptions { scale: 3, ..PLAIN }];
const POINTS_READS: [OcrOptions; 3] = [PLAIN, OcrOptions { scale: 3, ..PLAIN }, OcrOptions { scale: 4, ..PLAIN }];

/// Mouse pixels that bring the camera from looking straight down to about level, at camera
/// sensitivity 1 (about half a degree per pixel).
const CAMERA_LEVEL_PX: i32 = 130;

/// Shop item buttons per row.
const TABS: i32 = 5;
/// Item button clicks per window, at most. Five items that all sell out take 34, looking again after each included.
const MAX_TAB_CLICKS: u32 = 40;

pub const REQUIRED: &[&str] = &[
    "npc_dialogue_box",
    "npc_dialogue_options_region",
    "npc_name_ocr_region",
    "merchant_shop_title_region",
    "merchant_item_name_region",
    "merchant_amount_box",
    "merchant_purchase_button",
    "merchant_item_tabs_region",
    "merchant_shop_close_button",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Shop,
    Exchanger,
}

/// Which merchant window a title belongs to ("Mori's Shop", "Item Exchonger").
pub fn window_kind(title: &str) -> Option<Window> {
    let t = title.to_lowercase().replace('a', "o");
    if fuzzy::partial_ratio(&t, "exchonger") >= 0.8 {
        Some(Window::Exchanger)
    } else if fuzzy::partial_ratio(&t, "shop") >= 0.75 {
        Some(Window::Shop)
    } else {
        None
    }
}

pub fn ocr_text(ocr: &OcrService, f: &Frame, opts: OcrOptions) -> String {
    ocr.read(f, opts).map(|t| t.replace('\n', " ").trim().to_string()).unwrap_or_default()
}

/// What happened on one visit, for the log and the webhook.
#[derive(Default)]
struct Report {
    bought: Vec<String>,
    exchanged: Vec<String>,
    screenshot: Option<Vec<u8>>,
}

/// Visit the merchant that was detected (`detected` is empty for a manual run, which also skips
/// the "is it still there / already visited" checks). `arrived_at`: unix seconds.
pub fn visit(ctx: &mut Ctx, detected: &str, arrived_at: i64) -> Step {
    let ab = ctx.cfg.merchants.auto_buy.clone();
    let who = if detected.is_empty() { "the merchant" } else { detected };
    if !ctx.manual {
        if !ab.enabled {
            return Ok(());
        }
        let last = ctx.shared.state.read().merchant_visits.get(detected).copied();
        if last.is_some_and(|t| t.elapsed() < REVISIT_AFTER) {
            ctx.log(format!("{who} was already visited a few minutes ago; not teleporting again"));
            return Ok(());
        }
    }
    if let Err(e) = ctx.shared.ocr.status() {
        ctx.warn(format!(
            "Merchant visit skipped: it reads the merchant's windows with OCR, which isn't working ({e})"
        ));
        return Ok(());
    }
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        let label = crate::config::calibration::key_info(k).map_or(*k, |i| i.label);
        return fail(format!("merchant visits need '{label}' calibrated (Calibration page)"));
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    if !ctx.manual {
        let age = crate::util::unix_now() - arrived_at;
        if age > LATEST_START_S {
            ctx.log(format!(
                "{who} arrived {} ago and leaves after 3 minutes; not teleporting",
                crate::util::fmt_duration(age.max(0) as u64)
            ));
            return Ok(());
        }
    }
    ctx.status(format!("Merchant visit: getting ready ({who})"));
    get_ready(ctx)?;
    ctx.status(format!("Merchant visit: using the {TELEPORTER}"));
    let mut teleported = ui::use_item_checked(ctx, TELEPORTER, 1, true)?;
    if !teleported {
        // The merchant is gone in 3 minutes, so one bad look at the inventory shouldn't be the end of it.
        ctx.log(format!("The {TELEPORTER} wasn't found; looking once more"));
        teleported = ui::use_item_checked(ctx, TELEPORTER, 1, true)?;
    }
    if !teleported {
        let why = format!("No {TELEPORTER} in the inventory, so no visit to {who}");
        ctx.log(format!("{why}; carrying on"));
        post_no_purchase(ctx, &ab, who, &why, None);
        return Ok(());
    }
    // The teleporter's "There's no merchant spawned." popup slides in, and only shows for a moment.
    let mut no_merchant = false;
    for wait in [700, 500, 500] {
        ctx.sleep_ms(wait)?;
        no_merchant = game_says_no_merchant(ctx);
        if no_merchant {
            break;
        }
    }
    if no_merchant {
        let why = format!(
            "The game says there's no merchant spawned ({})",
            if detected.is_empty() { "none is here" } else { "a false detection, or the merchant already left" }
        );
        ctx.log(format!("{why}; carrying on"));
        post_no_purchase(ctx, &ab, who, &why, None);
        return Ok(());
    }
    let after_teleport = ctx.screenshot_png();
    let Some(m) = start_talking(ctx)? else {
        no_answer(ctx, &ab, who, after_teleport);
        return Ok(());
    };
    if !detected.is_empty() && detected != m.name {
        ctx.log(format!("The merchant here is {}, not {detected} as detected", m.name));
    }
    {
        let mut st = ctx.shared.state.write();
        for name in [m.name, detected].into_iter().filter(|n| !n.is_empty()) {
            st.merchant_visits.insert(name.to_string(), Instant::now());
        }
    }
    {
        let mut st = ctx.shared.stats.lock();
        st.record(Stat::MerchantVisit);
        st.add_history("merchant", format!("Visited {}", m.name));
    }
    let mut report = Report::default();
    let result = trade(ctx, m, &ab, &mut report);
    // Whatever happened, don't leave the conversation or a window open: they swallow the clicks
    // and keys of every task after this one.
    if !matches!(result, Err(Abort::Stopped | Abort::Rejoined)) {
        close_leftover_window(ctx)?;
        dialogue::close_if_open(ctx, m.name)?;
    }
    if !report.bought.is_empty() || !report.exchanged.is_empty() {
        ctx.log(format!(
            "{}: bought {}{}",
            m.name,
            if report.bought.is_empty() { "nothing".into() } else { report.bought.join(", ") },
            if report.exchanged.is_empty() {
                String::new()
            } else {
                format!("; exchanged {}", report.exchanged.join(", "))
            }
        ));
        if ab.webhook_summary {
            send_summary(ctx, m, report);
        }
    } else {
        post_no_purchase(
            ctx,
            &ab,
            m.name,
            &format!("Talked to {} but bought nothing; the macro's log says why", m.name),
            None,
        );
    }
    result
}

/// Tell Discord why a visit ended without a purchase. A detection message followed by silence
/// doesn't say whether the macro tried.
fn post_no_purchase(ctx: &Ctx, ab: &AutoBuyConfig, who: &str, why: &str, shot: Option<Vec<u8>>) {
    if ab.webhook_summary {
        ctx.shared.send_status(&format!("Didn't buy from {who}"), why, crate::discord::messages::STATUS_GREY, shot);
    }
}

/// Write screenshots to the logs folder as `merchant-<time>-<why>.png`; returns the file pattern
/// for the log.
fn save_shots(shots: &[(&str, &Option<Vec<u8>>)]) -> String {
    let time = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dir = crate::util::data_subdir("logs");
    for (why, png) in shots {
        if let Some(png) = png {
            let _ = std::fs::write(dir.join(format!("merchant-{time}-{why}.png")), png);
        }
    }
    dir.join(format!("merchant-{time}-*.png")).display().to_string()
}

/// Nobody answered E. Keep what the screen showed right after the teleport and after the last E,
/// which is the only way to tell afterwards whether the teleport happened and what was in the way.
fn no_answer(ctx: &mut Ctx, ab: &AutoBuyConfig, who: &str, after_teleport: Option<Vec<u8>>) {
    let last = ctx.screenshot_png();
    let files = save_shots(&[("after-teleport", &after_teleport), ("no-answer", &last)]);
    // E may have opened a conversation whose name couldn't be read; don't leave it open.
    let _ = dialogue::sweep(ctx);
    let why = format!("Nobody answered E after the teleport ({who} isn't here, or already left)");
    ctx.log(format!("{why}; carrying on. Screenshots: {files}"));
    post_no_purchase(ctx, ab, who, &why, last.filter(|_| ab.screenshot));
}

/// A clean start: no fishing result window over the middle of the screen, the character reset
/// (which also reels in a fishing line and leaves Limbo), the camera behind it and tilted down,
/// so the merchant is on screen wherever it stands after the teleport.
fn get_ready(ctx: &mut Ctx) -> Step {
    // A conversation left open (an earlier visit) would swallow E and every click.
    close_leftover_window(ctx)?;
    dialogue::sweep(ctx)?;
    if ctx.has_key("fishing_close_button_pos") && fishing::close_leftover_result(ctx)? {
        ctx.log("Closed a fishing result window first");
    }
    ui::reset_character(ctx)?;
    ctx.shared.state.write().in_limbo = false;
    ui::reset_camera(ctx)?;
    let (cx, cy) = ctx.client()?.center();
    input::right_drag(cx, cy, 0, 250, 10);
    ctx.sleep_ms(250)
}

/// Where the game's warnings pop up: the lower right corner.
fn popup_rect(client: Rect) -> Rect {
    let at = |n: i32, percent: i32| n * percent / 100;
    Rect::new(client.x + at(client.w, 78), client.y + at(client.h, 60), at(client.w, 22), at(client.h, 32))
}

/// The popup's text is red.
const POPUP_READS: [OcrOptions; 3] = [
    OcrOptions { scale: 2, color_mask: Some(([255, 97, 97], 100)) },
    OcrOptions { scale: 3, color_mask: Some(([255, 97, 97], 100)) },
    OcrOptions { scale: 3, color_mask: None },
];

/// The "There's no merchant spawned." popup the teleporter shows when there is none.
fn game_says_no_merchant(ctx: &mut Ctx) -> bool {
    let Ok(client) = ctx.client() else { return false };
    let Some(f) = ctx.grab(popup_rect(client)) else { return false };
    POPUP_READS.iter().any(|&opts| no_merchant_score(&ocr_text(&ctx.shared.ocr, &f, opts)) >= 0.75)
}

/// How much `text` reads like "There's no merchant spawned. (Event merchant is not counted)". Something bright
/// behind the popup often hides a part of one sentence, and hardly ever of both.
fn no_merchant_score(text: &str) -> f64 {
    let text = text.replace('\n', " ");
    ["no merchant spawned", "event merchant is not counted"]
        .iter()
        .map(|part| fuzzy::partial_ratio(&text, part))
        .fold(0.0, f64::max)
}

/// The NPC name in the dialogue box ("Jester"). Windows OCR reads the game's font at one scale
/// and not another ("Jester" reads only at 3x and up, "Jake" only at 2x), so several are tried.
/// Returns the merchant, or the text read (for an NPC that isn't one).
fn read_npc_name(ctx: &mut Ctx, name_box: Rect) -> (Option<&'static MerchantInfo>, String) {
    let Some(frame) = ctx.grab(name_box) else { return (None, String::new()) };
    let letters = |t: &str| t.chars().filter(|c| c.is_alphabetic()).count();
    let mut best = String::new();
    for opts in NAME_READS {
        let text = ocr_text(&ctx.shared.ocr, &frame, opts);
        if let Some(m) = merchants::merchant_from_name(&text) {
            return (Some(m), text);
        }
        if letters(&text) > letters(&best) {
            best = text;
        }
    }
    (None, best)
}

/// Press E next to the merchant and read the name in the dialogue box. `None` when nobody
/// answered, or another NPC did (that conversation is closed again). A merchant stays 3 minutes,
/// so it's worth a few seconds to try from other angles: other macros reach it with the camera
/// tilted down as well as level.
fn start_talking(ctx: &mut Ctx) -> Step<Option<&'static MerchantInfo>> {
    let name_box = ctx.region("npc_name_ocr_region")?;
    for round in 0..4 {
        match round {
            0 => {}
            2 => {
                ctx.log("Nobody answered E; levelling the camera and trying again");
                ctx.focus()?;
                let (cx, cy) = ctx.client()?.center();
                input::right_drag(cx, cy, 0, -CAMERA_LEVEL_PX, 8);
                ctx.sleep_ms(250)?;
            }
            _ => {
                ctx.log("Nobody answered E; turning the camera around and trying again");
                ui::turn_camera(ctx, 360)?;
            }
        }
        // Another macro found that the inventory can come back by itself once the teleport lands,
        // and closes it a second time before talking. Harmless when it's already closed.
        ctx.click_key("inventory_close_button")?;
        ctx.sleep_ms(300)?;
        for _ in 0..3 {
            ctx.tap("e", 80)?;
            ctx.sleep_ms(700)?;
            let (merchant, name) = read_npc_name(ctx, name_box);
            if let Some(m) = merchant {
                ctx.log(format!("Talking to {}", m.name));
                return Ok(Some(m));
            }
            if name.chars().filter(|c| c.is_alphabetic()).count() >= 3 && dialogue::wait_options(ctx, 4)?.is_some() {
                let name = name.trim().to_string();
                ctx.log(format!("E opened a conversation with '{name}', not a merchant"));
                dialogue::leave(ctx, &name)?;
                return Ok(None);
            }
        }
    }
    Ok(None)
}

fn trade(ctx: &mut Ctx, m: &'static MerchantInfo, ab: &AutoBuyConfig, report: &mut Report) -> Step {
    let exchange = m.name == "Jester" && ab.wants_to_exchange();
    let buy = ab.wants_to_buy(m.name);
    if !exchange && !buy {
        ctx.log(format!("Nothing is ticked to buy from {}; leaving", m.name));
        return dialogue::leave(ctx, m.name);
    }
    if exchange {
        match open_window(ctx, m, Window::Exchanger)? {
            true => {
                let r = in_window(ctx, |ctx| exchange_items(ctx, ab, report));
                close_window(ctx, m)?;
                r?;
            }
            false => ctx.warn("The Jester's Item Exchanger didn't open; buying without exchanging first"),
        }
        if !buy {
            return Ok(());
        }
        // Picking an option ends the conversation; talk again for the shop.
        if !talk_again(ctx, m)? {
            return fail(format!(
                "{} didn't answer E again after the Item Exchanger, so the shop wasn't tried",
                m.name
            ));
        }
    }
    if !open_window(ctx, m, Window::Shop)? {
        return fail(format!(
            "{}'s shop didn't open (check 'Shop window title (OCR)' on the Calibration page, Merchants group)",
            m.name
        ));
    }
    let r = in_window(ctx, |ctx| buy_items(ctx, m, ab, report));
    if ab.screenshot && !report.bought.is_empty() {
        report.screenshot = ctx.screenshot_png();
    }
    close_window(ctx, m)?;
    r
}

/// Run `f` with a merchant window open; a failure inside still leaves the window to be closed.
fn in_window(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx) -> Step) -> Step {
    match f(ctx) {
        Err(Abort::Failed(m)) => {
            ctx.warn(format!("Merchant visit: {m}"));
            Ok(())
        }
        other => other,
    }
}

/// Talk to `m` again after one of its windows (picking an option ends the conversation). Checks
/// that the dialogue box names `m`. A window still open swallows E, and one whose title the OCR
/// doesn't recognize isn't closed by [`close_leftover_window`], so after two unanswered E's its X
/// is clicked anyway.
fn talk_again(ctx: &mut Ctx, m: &MerchantInfo) -> Step<bool> {
    let name_box = ctx.region("npc_name_ocr_region")?;
    close_leftover_window(ctx)?;
    for attempt in 0..4 {
        if attempt == 2 {
            ctx.log(format!("{} didn't answer E; clicking the window X in case one is still open", m.name));
            ctx.click_key("merchant_shop_close_button")?;
            ctx.sleep_ms(700)?;
        }
        ctx.tap("e", 80)?;
        ctx.sleep_ms(800)?;
        if read_npc_name(ctx, name_box).0.is_some_and(|n| n.name == m.name) || dialogue::is_open(ctx) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_text(ctx: &mut Ctx, key: &str, opts: OcrOptions) -> String {
    let Ok(r) = ctx.region(key) else { return String::new() };
    ctx.ocr_rect(r, opts).unwrap_or_default().replace('\n', " ").trim().to_string()
}

fn read_window(ctx: &mut Ctx) -> Option<Window> {
    see_window(ctx).0
}

/// Which merchant window is open, and what was read (for the log). By its title first; a title
/// the OCR can't place (the Item Exchanger's was never measured in the live game) falls back on
/// the window's main button and the Exchanger's points line.
fn see_window(ctx: &mut Ctx) -> (Option<Window>, String) {
    let title = read_text(ctx, "merchant_shop_title_region", WHITE);
    if let Some(w) = window_kind(&title) {
        return (Some(w), format!("title '{title}'"));
    }
    let button = read_text(ctx, "merchant_purchase_button", PLAIN);
    let points = if ctx.has_key("jester_exchange_points_region") {
        read_text(ctx, "jester_exchange_points_region", PLAIN)
    } else {
        String::new()
    };
    (window_from_contents(&button, &points), format!("title '{title}', button '{button}', points '{points}'"))
}

/// The window from its main button ("Purchase for (6,000 Coins)" in a shop, "Exchange" in the
/// Item Exchanger) and the Exchanger's "x18 Points in Total" line.
pub fn window_from_contents(button: &str, points: &str) -> Option<Window> {
    let norm = |s: &str| s.to_lowercase().replace('a', "o");
    let (button, points) = (norm(button), norm(points));
    if fuzzy::partial_ratio(&button, "purchose") >= 0.8 {
        Some(Window::Shop)
    } else if fuzzy::partial_ratio(&button, "exchonge") >= 0.8
        || fuzzy::partial_ratio(&points, "points in totol") >= 0.75
    {
        Some(Window::Exchanger)
    } else {
        None
    }
}

/// Click through the conversation, pick the option that opens `want` ("Open"/"Shop", or the
/// Jester's "Exchange"), and wait for that window's title. False when it can't be opened.
fn open_window(ctx: &mut Ctx, m: &MerchantInfo, want: Window) -> Step<bool> {
    let wanted = match want {
        Window::Shop => "Open",
        Window::Exchanger => "Exchange",
    };
    let mut pages = 1;
    let (buttons, pick) = loop {
        let Some(buttons) = dialogue::wait_options(ctx, 24)? else {
            ctx.warn(format!("{}'s dialogue options never showed up", m.name));
            return Ok(false);
        };
        let labels = dialogue::option_labels(ctx, &buttons)?;
        match menu_choice(&labels, want) {
            Choice::Pick(pick) => {
                ctx.log(format!("{}: options {labels:?} -> {wanted}", m.name));
                break (buttons, pick);
            }
            Choice::GoOn if pages < 4 => {
                ctx.log(format!("{}: only {labels:?} to click, so the menu is still to come", m.name));
                dialogue::click_option(ctx, buttons[0])?;
                ctx.sleep_ms(600)?;
                pages += 1;
            }
            _ => {
                let shot = ctx.save_shot("merchant", "no-option");
                ctx.warn(format!("{}: no '{wanted}' option among {labels:?}.{shot}", m.name));
                dialogue::leave(ctx, m.name)?;
                return Ok(false);
            }
        }
    };
    dialogue::click_option(ctx, buttons[pick])?;
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        ctx.sleep_ms(500)?;
        if read_window(ctx) == Some(want) {
            ctx.shared.state.write().merchant_window_open = true;
            ctx.sleep_ms(300)?;
            return Ok(true);
        }
    }
    // The window didn't come, or came looking unlike what the macro expects: keep the screen, the
    // only way to tell afterwards.
    let (_, seen) = see_window(ctx);
    let shot = ctx.screenshot_png();
    let files = save_shots(&[(if want == Window::Shop { "no-shop" } else { "no-exchanger" }, &shot)]);
    ctx.log(format!(
        "{}: picked '{wanted}' but no {want:?} window was recognized ({seen}). Screenshot: {files}",
        m.name
    ));
    // The conversation may still be there (a misclick, more dialogue).
    dialogue::close_if_open(ctx, m.name)?;
    Ok(false)
}

/// What to click on a page of a merchant's conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// The option that opens the window.
    Pick(usize),
    /// The page's only button, which leads to the next page.
    GoOn,
    /// The menu is there, without the option.
    Missing,
}

/// The menu has two options at least. A lone button is a "..." before it, or the text box still sliding in,
/// whose sides look like one.
fn menu_choice(labels: &[String], want: Window) -> Choice {
    match merchant_option(labels, want) {
        Some(i) => Choice::Pick(i),
        None if labels.len() == 1 && dialogue::pick_option(labels, &["Leave"]).is_none() => Choice::GoOn,
        None => Choice::Missing,
    }
}

/// Which option opens `want`. Merchants always show Open first; the Jester shows Open, Exchange,
/// Who are you?, Leave. Labels are read by OCR ("Ooen", "Exchonae", "LeOVß"), so a label that
/// reads like none of the options is still picked by its place, but never one that reads like a
/// different option (clicking "Who are you?" starts more dialogue instead of opening the shop).
pub fn merchant_option(labels: &[String], want: Window) -> Option<usize> {
    let (wanted, others): (&[&str], &[&str]) = match want {
        Window::Shop => (&["Open", "Shop"], &["Exchange", "Who are you?", "Leave"]),
        Window::Exchanger => (&["Exchange"], &["Open", "Who are you?", "Leave"]),
    };
    if let Some(i) = dialogue::pick_option(labels, wanted) {
        return Some(i);
    }
    let place = match (want, labels.len()) {
        (Window::Shop, n) if n >= 2 => 0,
        (Window::Exchanger, 4) => 1,
        _ => return None,
    };
    dialogue::pick_option(std::slice::from_ref(&labels[place]), others).is_none().then_some(place)
}

/// Close the shop / exchanger with its X and check that it went away.
fn close_window(ctx: &mut Ctx, m: &MerchantInfo) -> Step {
    for _ in 0..3 {
        ctx.click_key("merchant_shop_close_button")?;
        ctx.sleep_ms(700)?;
        if read_window(ctx).is_none() {
            ctx.shared.state.write().merchant_window_open = false;
            return Ok(());
        }
    }
    ctx.warn(format!("{}'s window didn't close with its X (check 'Shop close button (X)')", m.name));
    Ok(())
}

/// Close a merchant window left open by a stopped visit (before a character reset).
pub fn close_leftover_window(ctx: &mut Ctx) -> Step {
    if ctx.has_key("merchant_shop_close_button") && ctx.has_key("merchant_shop_title_region") {
        for _ in 0..3 {
            if read_window(ctx).is_none() {
                break;
            }
            ctx.click_key("merchant_shop_close_button")?;
            ctx.sleep_ms(700)?;
        }
    }
    ctx.shared.state.write().merchant_window_open = false;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The shop and exchanger windows

fn click_tab(ctx: &mut Ctx, slot: i32) -> Step {
    let r = ctx.region("merchant_item_tabs_region")?;
    let w = r.w / TABS;
    ctx.click_xy(r.x + w * slot + w / 2, r.y + r.h / 2)?;
    ctx.sleep_ms(350)
}

/// The item name the window shows, and which of `names` it can be.
fn read_title(ctx: &mut Ctx, names: &[&'static str]) -> Step<(String, Vec<&'static str>)> {
    let r = ctx.region("merchant_item_name_region")?;
    let mut first = None;
    // The same reads as for the NPC's name: what one of them gets wrong, another one may not.
    for opts in NAME_READS {
        let title = ctx.ocr_rect(r, opts)?.replace('\n', " ").trim().to_string();
        let found = merchants::find_names(&title, names);
        if !found.is_empty() {
            return Ok((title, found));
        }
        let empty = title.is_empty();
        first.get_or_insert(title);
        if empty {
            break; // an empty slot
        }
    }
    Ok((first.unwrap_or_default(), Vec::new()))
}

/// The price on the Purchase button. `fits`: whether it's an amount that can be right.
fn read_price(ctx: &mut Ctx, fits: impl Fn(u64) -> bool) -> Step<Option<(u64, Option<Currency>)>> {
    read_until(ctx, "merchant_purchase_button", &PRICE_READS, merchants::parse_price, |p| fits(p.0))
}

/// The points in the Item Exchanger. `fits`: whether it's a number that can be right.
fn read_points(ctx: &mut Ctx, fits: impl Fn(u64) -> bool) -> Step<Option<u64>> {
    read_until(ctx, "jester_exchange_points_region", &POINTS_READS, merchants::first_number, |n| fits(*n))
}

fn read_stock(ctx: &mut Ctx) -> Step<Option<u32>> {
    if !ctx.has_key("merchant_stock_region") {
        return Ok(None);
    }
    read_until(ctx, "merchant_stock_region", &STOCK_READS, merchants::parse_stock, |_| true)
}

/// Read a number in a calibrated area with one OCR setting after the other until it's one that can be right:
/// OCR can miss a price or its first digit with one setting and read it with the next. Without such a number
/// it's the first one that was read.
fn read_until<T>(
    ctx: &mut Ctx,
    key: &str,
    reads: &[OcrOptions],
    parse: impl Fn(&str) -> Option<T>,
    fits: impl Fn(&T) -> bool,
) -> Step<Option<T>> {
    let r = ctx.region(key)?;
    let mut first = None;
    for (i, &opts) in reads.iter().enumerate() {
        if i > 0 {
            ctx.sleep_ms(150)?;
        }
        if let Some(n) = parse(&ctx.ocr_rect(r, opts)?) {
            if fits(&n) {
                return Ok(Some(n));
            }
            first.get_or_insert(n);
        }
    }
    Ok(first)
}

/// Type `n` into the amount box, then click the item name (only a label) so the box lets go and
/// the game takes the number.
fn set_amount(ctx: &mut Ctx, n: u64) -> Step {
    let (x, y) = ctx.region("merchant_amount_box")?.center();
    ctx.click_xy(x, y)?;
    ctx.sleep_ms(150)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.sleep_ms(100)?;
    ctx.type_text(&n.to_string())?;
    ctx.sleep_ms(150)?;
    let (x, y) = ctx.region("merchant_item_name_region")?.center();
    ctx.click_xy(x, y)?;
    ctx.sleep_ms(400)
}

/// Walk the Item Exchanger's buttons, calling `handle` for each item not seen yet; `handle` returns true
/// when it exchanged something, which restarts the walk from the first button, since an item that's all gone
/// may drop off the row. The row may hold more than 5 items: look past the first 5 with the mouse wheel.
fn walk_items(
    ctx: &mut Ctx,
    names: &[&'static str],
    mut handle: impl FnMut(&mut Ctx, &str, Vec<&'static str>) -> Step<bool>,
) -> Step {
    let mut seen: Vec<&'static str> = Vec::new();
    let mut clicks = 0;
    for page in 0..4 {
        if page > 0 {
            let (x, y) = ctx.region("merchant_item_tabs_region")?.center();
            input::smooth_move_to(x, y, 4, Duration::from_millis(40));
            // Wheel down: a row that can't scroll hands it to the camera, which only zooms out.
            ctx.scroll(-3, 30)?;
            ctx.sleep_ms(400)?;
        }
        let mut new_items = 0;
        let mut last_title = String::new();
        let mut slot = 0;
        while slot < TABS && clicks < MAX_TAB_CLICKS {
            clicks += 1;
            click_tab(ctx, slot)?;
            slot += 1;
            let (title, cands) = read_title(ctx, names)?;
            if title.is_empty() || title == last_title {
                continue; // an empty slot, or the click didn't change the item
            }
            last_title = title.clone();
            if cands.is_empty() {
                ctx.log(format!("Merchant window: '{title}' isn't in the item list; skipping it"));
                continue;
            }
            if cands.iter().all(|c| seen.contains(c)) {
                continue;
            }
            new_items += 1;
            seen.extend(&cands);
            if handle(ctx, &title, cands)? {
                slot = 0;
                last_title.clear();
            }
        }
        if new_items < TABS as usize {
            break;
        }
    }
    Ok(())
}

/// Does the window show another item from `names` than `item` now (`item` sold out / was all
/// exchanged and left the row)? An unreadable name doesn't count.
fn shows_other_item(ctx: &mut Ctx, item: &str, names: &[&'static str]) -> Step<bool> {
    let (_, found) = read_title(ctx, names)?;
    Ok(!found.is_empty() && !found.contains(&item))
}

/// The candidate (see [`merchants::find_names`]) whose catalog price is what the window shows
/// for one.
fn by_price<'a>(
    items: impl Iterator<Item = &'a ShopItem>,
    unit: u64,
    currency: Option<Currency>,
) -> Option<&'a ShopItem> {
    items.into_iter().find(|i| i.price == unit && currency.is_none_or(|c| c == i.currency))
}

/// One of the shop's item buttons.
#[derive(Debug)]
struct Offer {
    slot: i32,
    title: String,
    /// The items the title can be; none when it isn't in the item list.
    cands: Vec<&'static str>,
}

/// An open shop, as far as choosing what to buy next needs it.
trait ShopRow {
    /// Click an item button; the item's title and what it can be.
    fn look(&mut self, slot: i32) -> Step<(String, Vec<&'static str>)>;
    /// Buy the item that was clicked last.
    fn buy(&mut self, title: &str, cands: &[&'static str]) -> Step;
}

/// Look at every item the shop has.
fn read_row(shop: &mut impl ShopRow) -> Step<Vec<Offer>> {
    let mut row: Vec<Offer> = Vec::new();
    for slot in 0..TABS {
        let (title, cands) = shop.look(slot)?;
        // An empty slot, or the click didn't change the item.
        if !title.is_empty() && row.last().is_none_or(|o| o.title != title) {
            row.push(Offer { slot, title, cands });
        }
    }
    Ok(row)
}

/// What to buy next: the most important item that wasn't tried yet. `wanted`: the ticked items, the most
/// important first.
fn next_offer<'a>(row: &'a [Offer], wanted: &[&str], tried: &[&str]) -> Option<&'a Offer> {
    let place = |o: &Offer| wanted.iter().position(|w| !tried.contains(w) && o.cands.contains(w));
    row.iter().filter_map(|o| Some((place(o)?, o))).min_by_key(|(place, _)| *place).map(|(_, o)| o)
}

/// Buy the `wanted` items of the `row`, the most important first.
fn buy_in_order(shop: &mut impl ShopRow, mut row: Vec<Offer>, wanted: &[&str]) -> Step {
    let mut clicks = TABS as u32;
    let mut tried: Vec<&'static str> = Vec::new();
    while clicks < MAX_TAB_CLICKS
        && let Some(offer) = next_offer(&row, wanted, &tried)
    {
        clicks += 1;
        let (title, cands) = shop.look(offer.slot)?;
        if cands == offer.cands {
            tried.extend(&cands);
            shop.buy(&title, &cands)?;
        } else {
            // An item that sold out can leave the row, and the ones after it move up.
            row = read_row(shop)?;
            clicks += TABS as u32;
        }
    }
    Ok(())
}

struct OpenShop<'a> {
    ctx: &'a mut Ctx,
    m: &'static MerchantInfo,
    ab: &'a AutoBuyConfig,
    names: Vec<&'static str>,
    report: &'a mut Report,
}

impl ShopRow for OpenShop<'_> {
    fn look(&mut self, slot: i32) -> Step<(String, Vec<&'static str>)> {
        click_tab(self.ctx, slot)?;
        read_title(self.ctx, &self.names)
    }

    fn buy(&mut self, title: &str, cands: &[&'static str]) -> Step {
        buy_one(self.ctx, self.m, self.ab, title, cands, self.report)
    }
}

fn buy_items(ctx: &mut Ctx, m: &'static MerchantInfo, ab: &AutoBuyConfig, report: &mut Report) -> Step {
    let wanted = ab.wanted(m.name);
    let mut shop = OpenShop { ctx, m, ab, names: m.shop.iter().map(|i| i.name).collect(), report };
    let row = read_row(&mut shop)?;
    let has: Vec<String> = row
        .iter()
        .map(|o| match o.cands.first() {
            None => format!("'{}' (not in the item list)", o.title),
            Some(name) if o.cands.iter().any(|c| wanted.contains(c)) => name.to_string(),
            Some(name) => format!("{name} (not ticked)"),
        })
        .collect();
    let has = if has.is_empty() { "nothing that could be read".to_string() } else { has.join(", ") };
    shop.ctx.log(format!("{} has {has}", m.name));
    buy_in_order(&mut shop, row, &wanted)
}

/// Why the price can't be paid, if that's certain. `have`: what you have of its currency (`None`: unknown).
fn too_expensive(item: &ShopItem, price: u64, have: Option<u64>) -> Option<String> {
    let have = have.filter(|have| *have < price)?;
    Some(format!("it costs {} and you have {}", item.currency.amount(price), crate::util::group_thousands(have)))
}

/// Buy the item the shop shows (one of `cands`).
fn buy_one(
    ctx: &mut Ctx,
    m: &'static MerchantInfo,
    ab: &AutoBuyConfig,
    title: &str,
    cands: &[&'static str],
    report: &mut Report,
) -> Step {
    // The price of one tells the item apart from a misread name (e.g. Lucky Potion vs. L).
    set_amount(ctx, 1)?;
    let known: Vec<&ShopItem> = cands.iter().filter_map(|c| merchants::shop_item(m.name, c)).collect();
    let Some((unit, currency)) = read_price(ctx, |n| known.iter().any(|i| i.price == n))? else {
        let shot = ctx.save_shot("merchant", "price");
        ctx.warn(format!("{}: couldn't read the price of '{title}'; not buying it.{shot}", m.name));
        return Ok(());
    };
    let Some(item) = by_price(known.iter().copied(), unit, currency) else {
        let expected: Vec<String> =
            known.iter().map(|i| format!("{} {}", i.name, i.currency.amount(i.price))).collect();
        ctx.warn(format!(
            "{}: '{title}' costs {} here, which doesn't match {} (from the wiki); not buying it. The game may have \
             changed the price",
            m.name,
            currency.map_or_else(|| crate::util::group_thousands(unit), |c| c.amount(unit)),
            expected.join(" / ")
        ));
        return Ok(());
    };
    let Some(rule) = ab.buy_rule(m.name, item.name) else {
        ctx.log(format!("{} has {}: not ticked", m.name, item.name));
        return Ok(());
    };
    let stock = read_stock(ctx)?;
    if stock == Some(0) {
        ctx.log(format!("{} has {}, but it's sold out", m.name, item.name));
        return Ok(());
    }
    // How many: the rule's amount (at most the stock), or Set to Max.
    let units = if rule.amount == 0 && ctx.has_key("merchant_set_max_button") {
        ctx.click_key("merchant_set_max_button")?;
        ctx.sleep_ms(400)?;
        let whole = |total: u64| total >= unit && total.is_multiple_of(unit);
        match read_price(ctx, whole)? {
            Some((total, _)) if whole(total) => total / unit,
            other => {
                let shot = ctx.save_shot("merchant", "price");
                ctx.warn(format!(
                    "{}: after Set to Max the price reads {:?}, which isn't a whole number of {}; not buying.{shot}",
                    m.name,
                    other.map(|p| p.0),
                    item.name
                ));
                return Ok(());
            }
        }
    } else {
        let want = if rule.amount == 0 { stock.unwrap_or(1) } else { rule.amount };
        want.min(stock.unwrap_or(u32::MAX)) as u64
    };
    if stock.is_some_and(|s| units > s as u64) {
        ctx.warn(format!(
            "{}: the shop wants to sell {units} {} but only {stock:?} are left; not buying",
            m.name, item.name
        ));
        return Ok(());
    }
    if units == 0 {
        return Ok(());
    }
    if !(rule.amount == 0 && ctx.has_key("merchant_set_max_button")) && units > 1 {
        set_amount(ctx, units)?;
        match read_price(ctx, |total| total == units * unit)? {
            Some((total, _)) if total == units * unit => {}
            other => {
                ctx.warn(format!(
                    "{}: typed {units} {} but the price reads {:?} instead of {}; not buying",
                    m.name,
                    item.name,
                    other.map(|p| p.0),
                    units * unit
                ));
                return Ok(());
            }
        }
    }
    // Void Coins aren't shown anywhere, and the Points have no place on the Calibration page.
    let have = if item.currency == Currency::Coins { storage_upgrade::your_coins(ctx)? } else { None };
    if let Some(why) = too_expensive(item, units * unit, have) {
        ctx.log(format!("{}: not buying {units}x {}: {why}", m.name, item.name));
        return Ok(());
    }
    ctx.status(format!("Buying {units}x {} from {}", item.name, m.name));
    ctx.click_key_center("merchant_purchase_button")?;
    // Proof it was bought: the stock went down, or the item sold out and left the window.
    let currency_word = match item.currency {
        Currency::Coins => "coins",
        Currency::Points => "points",
        Currency::VoidCoins => "Void Coins",
    };
    let mut bought = None;
    let mut last_stock = None;
    if let Some(before) = stock {
        let end = Instant::now() + Duration::from_secs(3);
        while bought.is_none() && Instant::now() < end {
            ctx.sleep_ms(400)?;
            let names: Vec<&'static str> = m.shop.iter().map(|i| i.name).collect();
            if shows_other_item(ctx, item.name, &names)? {
                bought = Some(units);
            } else if let Some(now) = read_stock(ctx)? {
                last_stock = Some(now);
                if now < before {
                    bought = Some((before - now) as u64);
                }
            }
        }
        if bought.is_none() && last_stock == Some(before) {
            ctx.warn(format!(
                "{}: clicked Purchase for {units}x {}, but the stock stayed at {before} (not enough {currency_word}?)",
                m.name, item.name
            ));
            return Ok(());
        }
    } else {
        ctx.sleep_ms(1500)?;
    }
    let bought = match bought {
        Some(n) => {
            if n != units {
                ctx.warn(format!("{}: asked for {units}x {} and the stock went down by {n}", m.name, item.name));
            }
            n
        }
        None => {
            ctx.log(format!("{}: the stock couldn't be read to confirm the purchase of {}", m.name, item.name));
            units
        }
    };
    ctx.log(format!("{}: bought {bought}x {} for {}", m.name, item.name, item.currency.amount(bought * unit)));
    report.bought.push(format!("{bought}x {} ({})", item.name, item.currency.amount(bought * unit)));
    ctx.stat(Stat::MerchantBought(item.name, bought));
    Ok(())
}

fn exchange_items(ctx: &mut Ctx, ab: &AutoBuyConfig, report: &mut Report) -> Step {
    if !ctx.has_key("jester_exchange_points_region") || !ctx.has_key("jester_exchange_set_max_button") {
        return fail("exchanging needs the Item Exchanger entries calibrated (Calibration page, Merchants group)");
    }
    let names: Vec<&'static str> = merchants::JESTER_EXCHANGE.iter().map(|i| i.name).collect();
    walk_items(ctx, &names, |ctx, title, cands| {
        if !cands.iter().any(|c| ab.jester_exchange.get(*c).is_some_and(|r| r.exchange)) {
            ctx.log(format!("Item Exchanger: {} is not ticked", cands[0]));
            return Ok(false);
        }
        exchange_one(ctx, ab, title, &cands, report)
    })
}

/// How many the Item Exchanger says you have: Set to Max, then the points shown / points each.
fn owned(ctx: &mut Ctx, per: u64) -> Step<Option<u64>> {
    ctx.click_key("jester_exchange_set_max_button")?;
    ctx.sleep_ms(400)?;
    let whole = |total: u64| total.is_multiple_of(per);
    Ok(read_points(ctx, whole)?.filter(|total| whole(*total)).map(|total| total / per))
}

fn exchange_one(
    ctx: &mut Ctx,
    ab: &AutoBuyConfig,
    title: &str,
    cands: &[&'static str],
    report: &mut Report,
) -> Step<bool> {
    set_amount(ctx, 1)?;
    let known: Vec<&ExchangeItem> = cands.iter().filter_map(|c| merchants::exchange_item(c)).collect();
    let Some(per) = read_points(ctx, |n| known.iter().any(|i| i.points == n))? else {
        ctx.warn(format!("Item Exchanger: couldn't read the points for '{title}'; not exchanging it"));
        return Ok(false);
    };
    let Some(item) = known.iter().copied().find(|i| i.points == per) else {
        ctx.warn(format!(
            "Item Exchanger: '{title}' gives {per} points each, which doesn't match the wiki's {}; not exchanging it",
            known.iter().map(|i| format!("{} {}", i.name, i.points)).collect::<Vec<_>>().join(" / ")
        ));
        return Ok(false);
    };
    let Some(rule) = ab.jester_exchange.get(item.name).filter(|r| r.exchange) else { return Ok(false) };
    let Some(have) = owned(ctx, per)? else {
        ctx.warn(format!("Item Exchanger: couldn't read how many {} you have; not exchanging it", item.name));
        return Ok(false);
    };
    if have <= rule.keep as u64 {
        ctx.log(format!("Item Exchanger: {have}x {}, keeping {}", item.name, rule.keep));
        return Ok(false);
    }
    let units = have - rule.keep as u64;
    if units != have {
        set_amount(ctx, units)?;
        if read_points(ctx, |n| n == units * per)? != Some(units * per) {
            ctx.warn(format!(
                "Item Exchanger: typed {units} {} but the points didn't follow; not exchanging",
                item.name
            ));
            return Ok(false);
        }
    }
    ctx.status(format!("Exchanging {units}x {}", item.name));
    ctx.click_key_center("merchant_purchase_button")?; // Exchange, in the same place
    ctx.sleep_ms(1500)?;
    // Check: the item left the window (all exchanged), or fewer are left.
    let names: Vec<&'static str> = merchants::JESTER_EXCHANGE.iter().map(|i| i.name).collect();
    let left = if shows_other_item(ctx, item.name, &names)? { Some(0) } else { owned(ctx, per)? };
    if left == Some(have) {
        ctx.warn(format!("Item Exchanger: clicked Exchange for {units}x {}, but you still have {have}", item.name));
        return Ok(false);
    }
    ctx.log(format!("Item Exchanger: exchanged {units}x {} for {} points", item.name, units * per));
    report.exchanged.push(format!("{units}x {} ({} points)", item.name, units * per));
    ctx.stat(Stat::MerchantExchanged(item.name, units));
    Ok(true)
}

fn send_summary(ctx: &mut Ctx, m: &MerchantInfo, report: Report) {
    let mut desc = String::new();
    if !report.bought.is_empty() {
        desc.push_str(&format!("**Bought**\n{}\n", report.bought.join("\n")));
    }
    if !report.exchanged.is_empty() {
        desc.push_str(&format!("**Exchanged**\n{}\n", report.exchanged.join("\n")));
    }
    ctx.shared.send_status(&format!("Visited {}", m.name), desc.trim_end(), m.embed_color, report.screenshot);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shop whose sold-out items leave the row, like the game's.
    struct FakeShop {
        row: Vec<&'static str>,
        shown: usize,
        coins: u64,
        bought: Vec<&'static str>,
        looks: u32,
    }

    impl ShopRow for FakeShop {
        fn look(&mut self, slot: i32) -> Step<(String, Vec<&'static str>)> {
            self.looks += 1;
            self.shown = slot as usize;
            let title = self.row.get(self.shown).copied().unwrap_or_default();
            let names: Vec<&'static str> = merchants::MARI_SHOP.iter().map(|i| i.name).collect();
            Ok((title.to_string(), merchants::find_names(title, &names)))
        }

        fn buy(&mut self, title: &str, _: &[&'static str]) -> Step {
            let price = merchants::shop_item("Mari", title).unwrap().price;
            if price <= self.coins {
                self.coins -= price;
                self.bought.push(self.row.remove(self.shown));
            }
            Ok(())
        }
    }

    #[test]
    fn the_most_important_items_are_bought_first() {
        let buy = |row: &[&'static str], coins: u64, wanted: &[&str]| {
            let mut shop = FakeShop { row: row.to_vec(), shown: 0, coins, bought: Vec::new(), looks: 0 };
            let row = read_row(&mut shop).unwrap();
            buy_in_order(&mut shop, row, wanted).unwrap();
            assert!(shop.looks <= MAX_TAB_CLICKS, "{} clicks", shop.looks);
            shop.bought
        };
        let row = ["Lucky Potion", "Gear A", "Fortune Spoid I", "Void Coin", "Mixed Potion"];
        let all = ["Void Coin", "Mixed Potion", "Gear A", "Lucky Potion", "Fortune Spoid I"];
        // In the user's order, although each one that sells out moves the others.
        assert_eq!(buy(&row, 1_000_000, &all), all);
        // The Coins go to what matters most, and what can't be paid doesn't stop the rest.
        assert_eq!(buy(&row, 505_000, &all), ["Void Coin", "Mixed Potion", "Lucky Potion"]);
        assert_eq!(buy(&row, 20_000, &all), ["Mixed Potion", "Gear A", "Lucky Potion", "Fortune Spoid I"]);
        // Only what's ticked and there.
        assert_eq!(buy(&row, 1_000_000, &["Gear B", "Gear A"]), ["Gear A"]);
        assert!(buy(&row, 1_000_000, &[]).is_empty());
        assert!(buy(&[], 1_000_000, &all).is_empty());
    }

    #[test]
    fn window_titles() {
        assert_eq!(window_kind("Mori's Shop"), Some(Window::Shop));
        assert_eq!(window_kind("Jester's Shop"), Some(Window::Shop));
        assert_eq!(window_kind("Item Exchonger"), Some(Window::Exchanger));
        assert_eq!(window_kind("Item Exchanger"), Some(Window::Exchanger));
        assert_eq!(window_kind(""), None);
        assert_eq!(window_kind("#8 someone"), None);
    }

    /// A window whose title can't be read is still told apart by its button and points line.
    #[test]
    fn window_from_its_contents() {
        assert_eq!(window_from_contents("Purchase for (6,000 Coins)", "Set to Max"), Some(Window::Shop));
        assert_eq!(window_from_contents("Purchose for (1,000 Coins)", ""), Some(Window::Shop));
        assert_eq!(window_from_contents("Exchonae", ""), Some(Window::Exchanger));
        assert_eq!(window_from_contents("", "x18 Points in Totol"), Some(Window::Exchanger));
        assert_eq!(window_from_contents("", "Set to Max"), None);
        assert_eq!(window_from_contents("", ""), None);
        assert_eq!(window_from_contents("Jester", "ex"), None);
    }

    /// Option labels as Windows OCR read them in the live game (2026-11).
    #[test]
    fn picks_open_and_exchange_from_misread_labels() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let jester = [
            l(&["Ooen", "Exchonae", "Nho ore yout", "LeOVß"]),
            l(&["noen", "Exchønae", "Nho ore you:", "- Leave"]),
            l(&["", "-vxchønue", "Who ore you", "Leave"]),
            l(&[",noen", "Fxchu_ngg", "Who ore you:", ""]),
            l(&["Onen", "-Fxchun.g.e", "Nho ore you%", "Leuve"]),
        ];
        for labels in &jester {
            assert_eq!(merchant_option(labels, Window::Shop), Some(0), "{labels:?}");
            assert_eq!(merchant_option(labels, Window::Exchanger), Some(1), "{labels:?}");
        }
        for labels in
            [l(&["Ooen", "Who ore Vvu.,", "LeOVß"]), l(&["", "", ""]), l(&["T Onen", "ho ore vOu.-", "T Leuve"])]
        {
            assert_eq!(merchant_option(&labels, Window::Shop), Some(0), "{labels:?}");
            assert_eq!(merchant_option(&labels, Window::Exchanger), None, "{labels:?}");
        }
        // Never "Who are you?" or Leave, whatever their place.
        assert_eq!(merchant_option(&l(&["Who ore you?", "Leave"]), Window::Shop), None);
        assert_eq!(merchant_option(&l(&["Open", "Who ore you?", "Leave", "x"]), Window::Exchanger), None);
    }

    #[test]
    fn unaffordable_items_are_left_alone() {
        let item = merchants::shop_item("Mari", "Void Coin").unwrap();
        assert_eq!(
            too_expensive(item, 500_000, Some(295_992)).as_deref(),
            Some("it costs 500,000 Coins and you have 295,992")
        );
        assert_eq!(too_expensive(item, 500_000, Some(500_000)), None);
        // Without knowing, it's worth a try.
        assert_eq!(too_expensive(item, 500_000, None), None);
    }

    /// The first label is what OCR read four times in December 2026, when the visit ended there.
    #[test]
    fn a_lone_button_leads_to_the_menu() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for want in [Window::Shop, Window::Exchanger] {
            assert_eq!(menu_choice(&l(&["Plover will outomoticollv reioinu•"]), want), Choice::GoOn);
            assert_eq!(menu_choice(&l(&["..."]), want), Choice::GoOn);
            assert_eq!(menu_choice(&l(&["rLeove"]), want), Choice::Missing);
            assert_eq!(menu_choice(&l(&["Who ore you?", "Leave"]), want), Choice::Missing);
        }
        assert_eq!(menu_choice(&l(&["Open"]), Window::Shop), Choice::Pick(0));
        assert_eq!(menu_choice(&l(&["Open", "Who ore you?", "Leave"]), Window::Shop), Choice::Pick(0));
    }

    #[test]
    fn price_picks_the_item() {
        let cands = merchants::match_names(
            "Lucky Potion l Rore",
            &merchants::MARI_SHOP.iter().map(|i| i.name).collect::<Vec<_>>(),
        );
        let items = || cands.iter().filter_map(|c| merchants::shop_item("Mari", c));
        assert_eq!(by_price(items(), 1000, Some(Currency::Coins)).map(|i| i.name), Some("Lucky Potion"));
        assert_eq!(by_price(items(), 2000, None).map(|i| i.name), Some("Lucky Potion L"));
        assert!(by_price(items(), 1500, Some(Currency::Coins)).is_none());
        assert!(by_price(items(), 1000, Some(Currency::Points)).is_none());
    }

    fn shop() -> Frame {
        crate::platform::capture::frame_from_png(
            include_bytes!("../../tests/fixtures/merchant/mari_shop.png"),
            (860, 315),
        )
        .unwrap()
    }

    fn dialogue_shot() -> Frame {
        crate::platform::capture::frame_from_png(
            include_bytes!("../../tests/fixtures/merchant/mari_dialogue.png"),
            (540, 655),
        )
        .unwrap()
    }

    /// The popup as OCR read it on live screenshots, and what else can stand in that corner.
    #[test]
    fn recognizes_the_no_merchant_popup() {
        for text in [
            "Wnrning There's no merchant spawned. (Event merchant is not counted)",
            "Warning There's no spawned.\n(Event merchant is not counted)",
            "Worninq Therr•s no merchant (Evenl Inerchtlnt i5 not counted) There's no rnerchont spawned.",
        ] {
            assert!(no_merchant_score(text) >= 0.75, "{text}");
        }
        for text in [
            "",
            "Warning",
            "Potion Auto Added Your 1 Speed Potion(s) was automatically added to Godly Potion",
            "Warning Ravage Crimson Sky Precision Strike",
            "Total 12 buffs 8:46:58 x5000 VIP+ 35d 19:53",
        ] {
            assert!(no_merchant_score(text) < 0.5, "{text}");
        }
    }

    /// How well the "no merchant" popup is read in each screenshot of a folder (1920x1080, Roblox windowed):
    /// `POPUP_SHOTS=folder cargo test -- --ignored popup_folder --nocapture`.
    #[test]
    #[ignore]
    fn popup_folder() {
        let Ok(dir) = std::env::var("POPUP_SHOTS") else { return };
        let ocr = OcrService::start();
        std::thread::sleep(Duration::from_secs(2));
        for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.starts_with("merchant") {
                continue;
            }
            let Some(f) = crate::platform::capture::frame_from_png(&std::fs::read(&path).unwrap(), (0, 0)) else {
                continue;
            };
            let corner = f.crop(popup_rect(f.rect)).unwrap();
            let scores = POPUP_READS.map(|opts| no_merchant_score(&ocr_text(&ocr, &corner, opts)));
            println!("{scores:.2?} {name}");
        }
    }

    /// The preset's Merchants regions read on real screenshots with Windows OCR (needs the English
    /// OCR language, so it isn't part of the normal test run): `cargo test -- --ignored merchant`.
    #[test]
    #[ignore]
    fn reads_maris_windows() {
        let ocr = OcrService::start();
        let t0 = Instant::now();
        while ocr.status().is_err() && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        ocr.status().unwrap();
        let preset = |key: &str| -> Rect {
            let v = crate::config::calibration::PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == key).unwrap().1;
            Rect::new(v[0], v[1], v[2], v[3])
        };
        let read = |f: &Frame, key: &str, opts: OcrOptions| {
            let text = ocr_text(&ocr, &f.crop(preset(key)).unwrap(), opts);
            println!("{key}: {text:?}");
            text
        };
        let (shop, dlg) = (shop(), dialogue_shot());
        let name = read(&dlg, "npc_name_ocr_region", WHITE);
        assert_eq!(merchants::merchant_from_name(&name).map(|m| m.name), Some("Mari"));
        assert_eq!(window_kind(&read(&shop, "merchant_shop_title_region", WHITE)), Some(Window::Shop));
        let title = read(&shop, "merchant_item_name_region", WHITE);
        let names: Vec<&str> = merchants::MARI_SHOP.iter().map(|i| i.name).collect();
        assert_eq!(merchants::match_names(&title, &names)[0], "Fortune Spoid II");
        // Every setting that's tried has to be able to read them.
        for opts in STOCK_READS {
            assert_eq!(merchants::parse_stock(&read(&shop, "merchant_stock_region", opts)), Some(3), "{opts:?}");
        }
        for opts in PRICE_READS {
            let price = merchants::parse_price(&read(&shop, "merchant_purchase_button", opts));
            assert_eq!(price, Some((6000, Some(Currency::Coins))), "{opts:?}");
        }
        let row = dlg.crop(preset("npc_dialogue_options_region")).unwrap();
        let buttons = dialogue::option_buttons(&row);
        let labels: Vec<String> = buttons
            .iter()
            .map(|&(s, e)| {
                ocr_text(&ocr, &row.crop(Rect::new(s + 8, row.rect.y + 3, e - s - 16, row.rect.h - 6)).unwrap(), PLAIN)
            })
            .collect();
        println!("options: {labels:?}");
        assert_eq!(dialogue::pick_option(&labels, &["Open", "Shop"]), Some(0));
        assert_eq!(dialogue::pick_option(&labels, &["Leave"]), Some(2));

        // The Jester's name in the live game, which the first (2x) read misses.
        let jester = crate::platform::capture::frame_from_png(
            include_bytes!("../../tests/fixtures/merchant/jester_dialogue.png"),
            (540, 653),
        )
        .unwrap();
        let name_box = jester.crop(preset("npc_name_ocr_region")).unwrap();
        let found = NAME_READS.iter().find_map(|&o| merchants::merchant_from_name(&ocr_text(&ocr, &name_box, o)));
        assert_eq!(found.map(|m| m.name), Some("Jester"));
    }
}
