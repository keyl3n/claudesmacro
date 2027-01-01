//! Spinning the Christmas Roulette next to the Memory Match stand. A spin costs 500 Snowflakes, which come in by
//! themselves while it snows. The game doesn't show how many you have, so the macro spins until the Roll button
//! does nothing anymore.
//!
//! The window stays open between spins. "Roll" is white while the button can be used and grey during a spin,
//! which takes about 8 seconds. What was won then shows to the right of the window for a few seconds.
//!
//! What it looks like (1920x1080, Roblox windowed): `tests/fixtures/roulette/*.png`.

use std::time::{Duration, Instant};

use crate::config::calibration::Rect;
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::input;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{paths, ui};

const TITLE: &str = "roulette_title_region";
const ROLL: &str = "roulette_roll_button";
const CLOSE: &str = "roulette_close_button";
const REWARD: &str = "roulette_reward_region";

/// Calibration entries it can't be used without. Without the reward's place, the result isn't read.
pub const REQUIRED: &[&str] = &[TITLE, ROLL, CLOSE];

/// A spin that takes longer than this while the window is on the screen isn't one.
const SPIN_TIME: Duration = Duration::from_secs(25);
/// The same while something covers the window, like the cutscene of an aura.
const COVERED_TIME: Duration = Duration::from_secs(100);
/// Far more spins than anyone has Snowflakes for: the button isn't read right.
const MAX_SPINS: u32 = 200;

/// Light blue, like the Snowflakes in the window.
const COLOR: u32 = 0x6CC8FF;

/// Everything the wheel can give, as the game writes it, and how many at once. The candies are in the item list.
const PRIZES: &[(&str, &[u64])] = &[
    ("Potion Gift Box", &[1, 3, 5]),
    ("Rare Potion Gift Box", &[1, 3]),
    ("Mega Potion Gift Box", &[1, 2]),
    ("Present Giver", &[1]),
    ("Snow Rider", &[1]),
    ("Xmas Champion", &[1]),
    ("Pole Light Catalyst", &[1]),
    ("Random Candy Giver", &[1]),
    ("Berry Candy", &[1]),
    ("Herb Candy", &[1]),
    ("Mint Candy", &[1]),
    ("Peppermint Candy", &[1]),
    ("Rainbow Candy", &[1]),
    ("Gummy Candy", &[1]),
    ("Mellow", &[1]),
    ("Krampus", &[1]),
    ("Carillon", &[1]),
];

/// The name is small and thin, and often in front of snow, so each look reads it in several ways.
const NAME_READS: &[OcrOptions] = &[
    OcrOptions { scale: 4, color_mask: Some(([255, 255, 255], 80)) },
    OcrOptions { scale: 3, color_mask: Some(([255, 255, 255], 80)) },
    OcrOptions { scale: 3, color_mask: None },
    OcrOptions { scale: 4, color_mask: None },
];
/// So many readings have to agree on a name to stop looking before it's gone, and half as many on the amount.
const ENOUGH: u32 = 4;

/// What the Roll button looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Ready,
    /// A spin is going on.
    Grey,
}

/// `None` when this isn't the button. Only its middle counts, where the text is: the flash at the end of a spin
/// can cross the rest of it.
fn read_button(f: &Frame) -> Option<Button> {
    let r = f.rect;
    let f = &f.crop(Rect::new(r.x + r.w * 35 / 100, r.y, r.w * 30 / 100, r.h))?;
    let (mut white, mut grey, mut dark) = (0, 0, 0);
    for (x, y) in (0..f.height()).flat_map(|y| (0..f.width()).map(move |x| (x, y))) {
        let Some(p) = f.local(x, y) else { continue };
        let (low, high) = (p.iter().min().copied().unwrap_or(0), p.iter().max().copied().unwrap_or(0));
        match low {
            225.. => white += 1,
            56..=140 if high - low <= 24 => grey += 1,
            _ if high < 72 => dark += 1,
            _ => {}
        }
    }
    let all = f.width() * f.height();
    // The button is nearly black, and its text is a few percent of its middle.
    if dark * 2 < all {
        None
    } else if white * 200 >= all {
        Some(Button::Ready)
    } else {
        (grey * 200 >= all).then_some(Button::Grey)
    }
}

/// What one reading of "Rare Potion Gift Box [x1]" says: the prize (an index in [`PRIZES`]), and how many if that's
/// a number this prize comes in.
fn read_reward(text: &str) -> Option<(usize, Option<u64>)> {
    let (name, n) = split_amount(text.trim());
    // The font's "on" reads as "cr" or "or", and its G as an S.
    let name = fuzzy::normalize(name).replace("ticr", "tion").replace("tior", "tion").replace("sift", "gift");
    let mut scores: Vec<(f64, usize)> =
        PRIZES.iter().enumerate().map(|(i, p)| (fuzzy::ratio(&name, &fuzzy::normalize(p.0)), i)).collect();
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (score, i) = scores[0];
    (score >= 0.7 && score - scores[1].0 >= 0.1).then(|| (i, n.filter(|n| PRIZES[i].1.contains(n))))
}

/// "Potion Gift Box [x3]" as its name and amount. The brackets and the number often read as other characters.
fn split_amount(line: &str) -> (&str, Option<u64>) {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re =
        RE.get_or_init(|| regex::Regex::new(r"(?i)(?:\s*[^\pL\d\s]|\s+)[lI1]?[x×]\s?(\d|[lI|])?\S{0,3}$").unwrap());
    let Some(c) = re.captures(line) else { return (line, None) };
    let n = c.get(1).map(|n| n.as_str().parse().unwrap_or(1));
    (&line[..c.get(0).map_or(line.len(), |m| m.start())], n)
}

/// What several readings of the same prize agree on.
#[derive(Default)]
struct Votes {
    names: std::collections::BTreeMap<usize, u32>,
    amounts: std::collections::BTreeMap<(usize, u64), u32>,
}

impl Votes {
    fn add(&mut self, text: &str) {
        let Some((prize, n)) = read_reward(text) else { return };
        *self.names.entry(prize).or_default() += 1;
        if let Some(n) = n {
            *self.amounts.entry((prize, n)).or_default() += 1;
        }
    }

    /// The prize and how many, and whether enough readings say so. An amount that couldn't be read counts as one.
    fn result(&self) -> Option<(String, u64, bool)> {
        let (&prize, &votes) = self.names.iter().max_by_key(|(_, votes)| **votes)?;
        let (name, possible) = PRIZES[prize];
        let amounts = self.amounts.iter().filter(|((p, _), _)| *p == prize);
        let (n, agree) = amounts.max_by_key(|(_, votes)| **votes).map_or((1, 0), |((_, n), votes)| (*n, *votes));
        let sure = votes >= ENOUGH && (possible.len() == 1 || agree >= ENOUGH / 2);
        Some((name.to_string(), n, sure))
    }
}

fn button(ctx: &mut Ctx) -> Step<Option<Button>> {
    let r = ctx.region(ROLL)?;
    Ok(ctx.grab(r).and_then(|f| read_button(&f)))
}

fn is_open(ctx: &mut Ctx) -> Step<bool> {
    let text = ctx.ocr_key(TITLE, OcrOptions::default())?;
    Ok(fuzzy::contains_fuzzy(&text, "christmas roulette", 0.7))
}

/// Press E until the window is up and its button can be clicked.
fn open(ctx: &mut Ctx) -> Step {
    ctx.status("Opening the Christmas Roulette");
    for _ in 0..3 {
        ctx.shared.state.write().roulette_open = true;
        ctx.tap("e", 80)?;
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            ctx.sleep_ms(300)?;
            if button(ctx)? == Some(Button::Ready) && is_open(ctx)? {
                return Ok(());
            }
        }
    }
    ctx.shared.state.write().roulette_open = false;
    let shot = ctx.save_shot("roulette", "not-open");
    fail(format!(
        "the Christmas Roulette didn't open. It's only there during the Christmas event; if it is, check that the \
         'christmas_roulette' path ends at the wheel.{shot}"
    ))
}

/// Click the X until the window is gone.
fn close(ctx: &mut Ctx) -> Step {
    for _ in 0..4 {
        ctx.click_key(CLOSE)?;
        ctx.sleep_ms(500)?;
        if !is_open(ctx)? {
            ctx.shared.state.write().roulette_open = false;
            return Ok(());
        }
    }
    let shot = ctx.save_shot("roulette", "not-closed");
    fail(format!("the Christmas Roulette's window didn't close.{shot}"))
}

/// Close the window if a Stop left it open.
pub fn close_leftover(ctx: &mut Ctx) -> Step {
    if !ctx.shared.state.read().roulette_open {
        return Ok(());
    }
    ctx.focus()?;
    if is_open(ctx)? {
        ctx.log("The Christmas Roulette was left open; closing it first");
        ctx.critical(close)?;
    }
    ctx.shared.state.write().roulette_open = false;
    Ok(())
}

/// What a click on Roll did.
enum Spin {
    /// The prize, if it could be read.
    Done(Option<(String, u64)>),
    /// Nothing: there aren't enough Snowflakes left.
    Nothing,
}

/// Click Roll and wait for what comes of it. The window is open and the button white.
fn spin(ctx: &mut Ctx) -> Step<Spin> {
    let (x, y) = ctx.region(ROLL)?.center();
    // A click can get lost, so one that did nothing is repeated once.
    let mut spinning = false;
    for _ in 0..2 {
        ctx.click_xy(x, y)?;
        // Off the button, so the mouse doesn't change how it looks.
        let c = ctx.client()?;
        input::smooth_move_to(c.x + c.w * 92 / 100, c.y + c.h / 2, 4, Duration::from_millis(60));
        let end = Instant::now() + Duration::from_secs(3);
        while !spinning && Instant::now() < end {
            ctx.sleep_ms(100)?;
            spinning = button(ctx)? != Some(Button::Ready);
        }
        if spinning {
            break;
        }
    }
    if !spinning {
        return Ok(Spin::Nothing);
    }
    let start = Instant::now();
    let mut covered = false;
    loop {
        ctx.sleep_ms(150)?;
        match button(ctx)? {
            Some(Button::Ready) => break,
            Some(Button::Grey) => {}
            None => covered = true,
        }
        if start.elapsed() > if covered { COVERED_TIME } else { SPIN_TIME } {
            let shot = ctx.save_shot("roulette", "spin");
            return fail(format!("a spin of the Christmas Roulette didn't end.{shot}"));
        }
    }
    Ok(Spin::Done(prize(ctx)?))
}

/// Read what was won. It fades in half a second after the spin and is gone three seconds later.
fn prize(ctx: &mut Ctx) -> Step<Option<(String, u64)>> {
    if !ctx.has_key(REWARD) {
        return Ok(None);
    }
    let end = Instant::now() + Duration::from_secs(4);
    let (mut votes, mut text, mut picture) = (Votes::default(), String::new(), None);
    while Instant::now() < end {
        for opts in NAME_READS {
            let read = ctx.ocr_key(REWARD, *opts)?.trim().to_string();
            votes.add(&read);
            if read.len() > text.len() {
                text = read;
                picture = None;
            }
        }
        if votes.result().is_some_and(|(_, _, sure)| sure) {
            break;
        }
        // While it still shows what couldn't be read.
        if picture.is_none() && !text.is_empty() {
            picture = ctx.screenshot_png();
        }
        ctx.sleep_ms(150)?;
    }
    if let Some((name, n, _)) = votes.result() {
        return Ok(Some((name, n)));
    }
    let shot = picture.map(|png| ctx.save_png(&png, "roulette", "prize")).unwrap_or_default();
    ctx.log(format!("Christmas Roulette: couldn't read the prize ({text:?}).{shot}"));
    Ok(None)
}

fn spin_all(ctx: &mut Ctx, won: &mut Vec<Option<(String, u64)>>) -> Step {
    let limit = match ctx.cfg.roulette.max_spins {
        0 => MAX_SPINS,
        n => n.min(MAX_SPINS),
    };
    for i in 1..=limit {
        // Other tasks can take over between two spins, but not during one.
        ctx.checkpoint()?;
        ctx.status(format!("Spinning the Christmas Roulette (spin {i})"));
        match ctx.critical(spin)? {
            Spin::Nothing => {
                ctx.log("The Christmas Roulette doesn't spin anymore: not enough Snowflakes");
                break;
            }
            Spin::Done(prize) => {
                let what = prize.as_ref().map(|(name, n)| (name.as_str(), *n));
                ctx.stat(Stat::RouletteSpin(what));
                ctx.log(format!("Christmas Roulette: {}", describe(prize.as_ref())));
                won.push(prize);
            }
        }
    }
    Ok(())
}

/// "Potion Gift Box x3"
fn describe(prize: Option<&(String, u64)>) -> String {
    match prize {
        Some((name, 1)) => name.clone(),
        Some((name, n)) => format!("{name} x{n}"),
        None => "a prize that couldn't be read".into(),
    }
}

/// The prizes of a visit, one per line, the same ones together.
fn list(won: &[Option<(String, u64)>]) -> String {
    let mut lines: Vec<(String, u64)> = Vec::new();
    for prize in won {
        let (name, n) = prize.clone().unwrap_or_else(|| (describe(None), 1));
        match lines.iter_mut().find(|(known, _)| *known == name) {
            Some((_, all)) => *all += n,
            None => lines.push((name, n)),
        }
    }
    lines.iter().map(|l| describe(Some(l))).collect::<Vec<_>>().join("\n")
}

/// Walk to the wheel and spin it as often as the settings and the Snowflakes allow.
pub fn visit(ctx: &mut Ctx) -> Step {
    if let Some(key) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        return fail(format!("the Christmas Roulette needs '{key}' calibrated (Calibration page)"));
    }
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    paths::play_named(ctx, "christmas_roulette")?;
    ctx.sleep_ms(400)?;
    ctx.critical(open)?;
    let mut won = Vec::new();
    let result = spin_all(ctx, &mut won);
    // Before the next task needs the screen. After a Stop nothing can be clicked, and the next task closes it.
    let closed = match result {
        Err(Abort::Stopped | Abort::Rejoined) => Ok(()),
        _ => ctx.critical(close),
    };
    report(ctx, &won);
    match result {
        // It would start over soon after, and spin more often than it should.
        Err(Abort::Preempted | Abort::Rejoined) if ctx.cfg.roulette.max_spins > 0 && !won.is_empty() => Ok(()),
        Ok(()) => closed,
        other => other,
    }
}

fn report(ctx: &mut Ctx, won: &[Option<(String, u64)>]) {
    let spins = match won.len() {
        0 => {
            if ctx.manual {
                ctx.shared.notice("The Christmas Roulette didn't spin. Are there 500 Snowflakes?");
            }
            return;
        }
        1 => "1 spin".to_string(),
        n => format!("{n} spins"),
    };
    let text = list(won);
    ctx.shared
        .stats
        .lock()
        .add_history("roulette", format!("Christmas Roulette, {spins}: {}", text.replace('\n', ", ")));
    if ctx.manual {
        ctx.shared.notice(format!("Christmas Roulette, {spins}: {}", text.replace('\n', ", ")));
    }
    if ctx.cfg.roulette.webhook_result {
        ctx.webhook_status("Christmas Roulette", &format!("{spins}\n\n{text}"), COLOR, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::calibration::PRESET_WINDOWED_1080;
    use crate::platform::capture::frame_from_png;

    fn place(key: &str) -> Rect {
        let v = PRESET_WINDOWED_1080.values.iter().find(|(k, _)| *k == key).unwrap().1;
        Rect::new(v[0], v[1], v[2], v[3])
    }

    /// The window before and during a spin, in another biome, and with the flash at the end of a spin over it. Each
    /// picture is the window cut out at the same place.
    #[test]
    fn the_button_during_a_spin() {
        let look = |png: &[u8]| read_button(&frame_from_png(png, (780, 680)).unwrap().crop(place(ROLL)).unwrap());
        let window = |name: &str| -> &[u8] {
            match name {
                "ready" => include_bytes!("../../tests/fixtures/roulette/ready.png"),
                "windy" => include_bytes!("../../tests/fixtures/roulette/windy.png"),
                "spinning" => include_bytes!("../../tests/fixtures/roulette/spinning.png"),
                _ => include_bytes!("../../tests/fixtures/roulette/flash.png"),
            }
        };
        assert_eq!(look(window("ready")), Some(Button::Ready));
        assert_eq!(look(window("windy")), Some(Button::Ready));
        assert_eq!(look(window("spinning")), Some(Button::Grey));
        assert_eq!(look(window("flash")), Some(Button::Grey));
        // The snow where the button would be.
        let ground = frame_from_png(include_bytes!("../../tests/fixtures/roulette/prize1.png"), (1350, 904)).unwrap();
        assert_eq!(read_button(&ground), None);
    }

    #[test]
    fn reads_the_prize() {
        let read = |text: &str| read_reward(text).map(|(i, n)| (PRIZES[i].0, n));
        assert_eq!(read("Rare Potion Gift Box [x1]"), Some(("Rare Potion Gift Box", Some(1))));
        assert_eq!(read("Potion Gift Box [x3]"), Some(("Potion Gift Box", Some(3))));
        for (name, _) in PRIZES {
            assert_eq!(read(name), Some((*name, None)));
        }
        // As OCR reads it.
        assert_eq!(read("Rare Potion Gift Box (xl)"), Some(("Rare Potion Gift Box", Some(1))));
        assert_eq!(read("Potion Gift Box Ix51"), Some(("Potion Gift Box", Some(5))));
        assert_eq!(read(",P3ticr Sift Box [x 3.-"), Some(("Potion Gift Box", Some(3))));
        // It doesn't come in twos.
        assert_eq!(read(",P3ticr Gift Box [x 2.:"), Some(("Potion Gift Box", None)));
        assert_eq!(read(",P3ticr 3ift Box [xä.:"), Some(("Potion Gift Box", None)));
        assert_eq!(read("Krompus"), Some(("Krampus", None)));
        for nothing in ["", "Gift", "Gift Box", "You've rolled...", "Antic Gift ox ["] {
            assert_eq!(read(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn several_readings_decide() {
        let mut votes = Votes::default();
        assert_eq!(votes.result(), None);
        for text in [
            "Gift",
            "Potion Gift Box [x",
            "Potion Gift Box [x5]",
            "Rare Potion Gift Box [x1]",
            "P3ticr Sift Box [x 3.-",
        ] {
            votes.add(text);
        }
        assert!(!votes.result().unwrap().2);
        votes.add("Potion Gift Box [x3]");
        assert_eq!(votes.result(), Some(("Potion Gift Box".into(), 3, true)));

        // There's never more than one of these, so its name is enough.
        let mut votes = Votes::default();
        (0..ENOUGH).for_each(|_| votes.add("Krampus"));
        assert_eq!(votes.result(), Some(("Krampus".into(), 1, true)));
    }

    /// The prize at three moments of a real spin (saved as JPEG before, so a little worse than in the game). Needs
    /// the system's OCR, so it isn't part of the normal test run.
    #[test]
    #[ignore]
    fn reads_the_prize_from_a_picture() {
        let ocr = crate::platform::ocr::OcrService::start();
        std::thread::sleep(Duration::from_secs(2));
        for png in [
            &include_bytes!("../../tests/fixtures/roulette/prize1.png")[..],
            include_bytes!("../../tests/fixtures/roulette/prize2.png"),
            include_bytes!("../../tests/fixtures/roulette/prize3.png"),
        ] {
            let f = frame_from_png(png, (1350, 904)).unwrap();
            let mut votes = Votes::default();
            for opts in NAME_READS {
                let text = ocr.read(&f, *opts).unwrap_or_default();
                println!("{opts:?} {text:?}");
                votes.add(&text);
            }
            println!("{:?}", votes.result());
            assert_eq!(votes.result().unwrap().0, "Potion Gift Box");
        }
    }

    #[test]
    fn lists_the_prizes() {
        let won = [
            Some(("Potion Gift Box".to_string(), 3)),
            None,
            Some(("Krampus".into(), 1)),
            Some(("Potion Gift Box".into(), 1)),
        ];
        assert_eq!(list(&won), "Potion Gift Box x4\na prize that couldn't be read\nKrampus");
        assert_eq!(list(&[None, None]), "a prize that couldn't be read x2");
    }

    #[test]
    fn the_candies_are_items() {
        let items = crate::data::items::all();
        for (candy, _) in PRIZES.iter().filter(|p| p.0.ends_with("Candy") && p.0 != "Gummy Candy") {
            assert!(items.iter().any(|i| i == candy), "{candy}");
        }
    }
}
