//! Playing the Memory Match stand: 20 cards, 10 chances (a chance is one pair of cards turned), and every
//! pair found pays its reward right away. The stand opens again 12 hours after a game was started.
//!
//! The macro remembers every card it has seen. A turn starts with a pair it knows, or else with a card it
//! hasn't seen, which is then paired with its twin if that one is known. Rewards the user doesn't want
//! aren't paired on purpose.
//!
//! When the chances are used up, the game shows all cards. Their pictures are kept in
//! `data/memory_match`, so the rewards to skip can be picked by their picture (the game doesn't name them).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::config::MemoryMatchConfig;
use crate::config::calibration::Rect;
use crate::discord::messages::STATUS_GREEN;
use crate::platform::capture::Frame;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;
use crate::util::{atomic_write, data_dir, data_subdir, fmt_duration, unix_now};

use super::ctx::{Abort, Ctx, Step, fail};
use super::memory_cards::{CARDS, Card, Side, card_rect};
use super::{paths, ui};

const BUTTON: &str = "memory_match_button_region";
const CANCEL: &str = "memory_match_cancel_button";
const BOARD: &str = "memory_match_board_region";
const CLOSE: &str = "memory_match_close_button";

/// Calibration entries it can't be played without.
pub const REQUIRED: &[&str] = &[BUTTON, CANCEL, BOARD, CLOSE];

const PAIRS: usize = CARDS / 2;
/// Turns the game gives.
const CHANCES: u32 = 10;
/// More turns than that mean the board isn't read right.
const MAX_TURNS: u32 = 2 * CHANCES;
const COOLDOWN_S: i64 = 12 * 60 * 60;
/// The next look when the time on the stand can't be read.
const UNREAD_COOLDOWN_S: i64 = 60 * 60;

// ---------------------------------------------------------------------------------------------
// When the stand opens again

/// Kept in `data/memory_match.json`, so it also counts after a restart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// When the stand opens again, in Unix seconds.
    next_at: i64,
    /// How often the game that was started last was worked on without getting to its end. 0: it's finished.
    unfinished: u32,
}

/// A board that can't be finished in this many tries is given up.
const MAX_TRIES: u32 = 3;

impl State {
    /// The macro is about to play: a new game, or one that's still on the screen.
    fn begin(&mut self, now: i64) {
        if self.can_go_on() {
            self.unfinished += 1;
        } else {
            *self = State { next_at: now + COOLDOWN_S, unfinished: 1 };
        }
    }

    /// Played to its end, or its board is gone.
    fn end(&mut self) {
        self.unfinished = 0;
    }

    /// The stand says that it opens again in `left` seconds, so no game can be going on.
    fn closed(&mut self, now: i64, left: Option<i64>) {
        // The stand counts in whole minutes.
        self.next_at = now + left.unwrap_or(UNREAD_COOLDOWN_S) + 60;
        self.unfinished = 0;
    }

    fn can_go_on(&self) -> bool {
        (1..MAX_TRIES).contains(&self.unfinished)
    }

    fn opens_in(&self, now: i64) -> Option<Duration> {
        // A time further away than the stand's own can only come from a clock that was wrong.
        let left = self.next_at - now;
        (1..=COOLDOWN_S + 600).contains(&left).then(|| Duration::from_secs(left.unsigned_abs()))
    }
}

fn state_path() -> PathBuf {
    data_dir().join("memory_match.json")
}

/// The saved state, read from the file once.
fn saved() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        let state = std::fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok());
        Mutex::new(state.unwrap_or_default())
    })
}

fn update(change: impl FnOnce(&mut State)) {
    let mut state = saved().lock();
    change(&mut state);
    if let Ok(json) = serde_json::to_string(&*state)
        && let Err(e) = atomic_write(&state_path(), json.as_bytes())
    {
        tracing::warn!("saving the next Memory Match failed: {e}");
    }
}

/// Is the stand open again, or a game waiting to be finished?
pub fn due_now(cfg: &MemoryMatchConfig) -> bool {
    cfg.enabled && (opens_in().is_none() || unfinished())
}

/// A game was started and stopped in the middle. Its board covers the screen until it's finished.
pub fn unfinished() -> bool {
    saved().lock().can_go_on()
}

/// How long until the stand opens again, as far as the macro knows.
pub fn opens_in() -> Option<Duration> {
    saved().lock().opens_in(unix_now())
}

// ---------------------------------------------------------------------------------------------
// The rewards seen so far

/// A reward's picture in `data/memory_match`.
pub struct Reward {
    /// The file's name without its ending; what the settings call it.
    pub name: String,
    card: Card,
}

impl Reward {
    /// (width, height, RGBA pixels)
    pub fn picture(&self) -> ([usize; 2], Vec<u8>) {
        self.card.to_rgba()
    }
}

fn rewards_dir() -> PathBuf {
    data_subdir("memory_match")
}

/// Every reward seen in a game so far.
pub fn rewards() -> Vec<Reward> {
    let mut out: Vec<Reward> = std::fs::read_dir(rewards_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .filter_map(|p| {
            let card = Card::from_png(&std::fs::read(&p).ok()?)?;
            Some(Reward { name: p.file_stem()?.to_str()?.to_string(), card })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Save the pictures of rewards that weren't seen before. Returns how many.
fn learn(cards: &[Card]) -> usize {
    let mut known = rewards();
    let before = known.len();
    for card in cards {
        if card.is_blank() || known.iter().any(|k| card.same_reward(&k.card)) {
            continue;
        }
        let name = (1..).map(|n| format!("reward-{n:02}")).find(|n| known.iter().all(|k| k.name != *n));
        let Some(name) = name else { break };
        if let Err(e) = atomic_write(&rewards_dir().join(format!("{name}.png")), &card.to_png()) {
            tracing::warn!("saving a Memory Match picture failed: {e}");
            break;
        }
        known.push(Reward { name, card: card.clone() });
    }
    known.len() - before
}

// ---------------------------------------------------------------------------------------------
// Choosing cards

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    Unseen,
    /// Turned once, but its picture didn't show.
    Unreadable,
    /// An index into [`Memory::rewards`].
    Reward(usize),
    Matched,
}

/// What the macro remembers of the board.
struct Memory<R> {
    cards: [Known; CARDS],
    /// The different rewards seen, and whether to skip each.
    rewards: Vec<(R, bool)>,
}

impl<R> Memory<R> {
    fn new() -> Self {
        Self { cards: [Known::Unseen; CARDS], rewards: Vec::new() }
    }

    /// Note what card `i` shows: a reward seen before (by `same`), or a new one.
    fn note(&mut self, i: usize, reward: R, same: impl Fn(&R, &R) -> bool, skip: impl Fn(&R) -> bool) {
        let index = match self.rewards.iter().position(|(r, _)| same(r, &reward)) {
            Some(index) => index,
            None => {
                let skip = skip(&reward);
                self.rewards.push((reward, skip));
                self.rewards.len() - 1
            }
        };
        self.cards[i] = Known::Reward(index);
    }

    fn wanted(&self, reward: usize) -> bool {
        self.rewards.get(reward).is_some_and(|(_, skip)| !skip)
    }

    /// Another card that is known to show the same as card `i`.
    fn twin(&self, i: usize) -> Option<usize> {
        let Known::Reward(reward) = self.cards[i] else { return None };
        (0..CARDS).find(|j| *j != i && self.cards[*j] == Known::Reward(reward))
    }

    /// The next card worth a look, other than `not`.
    fn unseen(&self, not: Option<usize>) -> Option<usize> {
        let find = |what| (0..CARDS).find(|i| Some(*i) != not && self.cards[*i] == what);
        find(Known::Unseen).or_else(|| find(Known::Unreadable))
    }

    fn unmatched(&self) -> impl Iterator<Item = usize> + '_ {
        (0..CARDS).filter(|i| self.cards[*i] != Known::Matched)
    }

    /// The card to turn first. `None` when all are matched.
    fn first(&self) -> Option<usize> {
        let wanted = |i: &usize| matches!(self.cards[*i], Known::Reward(r) if self.wanted(r));
        let pair = self.unmatched().filter(wanted).find(|i| self.twin(*i).is_some());
        pair.or_else(|| self.unseen(None)).or_else(|| self.unmatched().next())
    }

    /// The card to turn after `first`, whose reward is known by now.
    fn second(&self, first: usize) -> Option<usize> {
        let twin = self.twin(first);
        if matches!(self.cards[first], Known::Reward(r) if self.wanted(r)) && twin.is_some() {
            return twin;
        }
        // Nothing left to look at: use up the chance on two cards that don't match.
        let waste = || self.unmatched().find(|i| *i != first && self.cards[*i] != self.cards[first]);
        self.unseen(Some(first)).or_else(waste).or(twin)
    }

    /// The game says the two cards aren't the same after all.
    fn not_the_same(&mut self, first: usize, second: usize) {
        if self.cards[first] == self.cards[second] {
            self.cards[second] = Known::Unreadable;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The start window

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stand {
    Ready,
    /// Not open yet, for this many seconds if the time can be read.
    Closed(Option<i64>),
}

/// What the start window's button says: "Start Memory Match" or "Available after 11h 55m Left".
fn read_button(text: &str) -> Option<Stand> {
    // The game's "a" often reads as "o". The time is read from the text as it is: "33m" can come back as "aam",
    // which isn't 00m.
    let original = text.to_lowercase();
    let text = original.replace('a', "o");
    if fuzzy::contains_fuzzy(&text, "ovoiloble ofter", 0.75) {
        return Some(Stand::Closed(time_left(&original)));
    }
    fuzzy::contains_fuzzy(&text, "stort memory motch", 0.75).then_some(Stand::Ready)
}

/// "11h 55m left" in seconds, also with 1 read as "i" or "l" and 0 as "o".
fn time_left(text: &str) -> Option<i64> {
    let digits = "[0-9ilo|]{1,2}";
    let number = |s: &str| -> Option<i64> {
        s.chars()
            .map(|c| match c {
                'i' | 'l' | '|' => '1',
                'o' => '0',
                c => c,
            })
            .collect::<String>()
            .parse()
            .ok()
    };
    let part = |unit: &str| -> Option<i64> {
        let re = regex::Regex::new(&format!(r"(?:^|\s)({digits})\s?{unit}(?:\s|$)")).ok()?;
        number(re.captures(text)?.get(1)?.as_str())
    };
    let (h, m, s) = (part("h"), part("m"), part("s"));
    // Hours without the minutes that belong to them aren't the whole time.
    match (h, m, s) {
        (Some(h), Some(m), _) => Some(h * 3600 + m * 60),
        (None, Some(m), s) => Some(m * 60 + s.unwrap_or(0)),
        (None, None, Some(s)) => Some(s),
        _ => None,
    }
}

fn look_at_button(ctx: &mut Ctx) -> Step<Option<Stand>> {
    let mut seen = None;
    for scale in [3, 2, 4] {
        let text = ctx.ocr_key(BUTTON, OcrOptions { scale, color_mask: None })?;
        match read_button(&text) {
            // The same time can be readable at one scale and not at another.
            Some(Stand::Closed(None)) => {
                tracing::info!("the Memory Match's time wasn't readable: {text:?}");
                seen = Some(Stand::Closed(None));
            }
            Some(stand) => return Ok(Some(stand)),
            None => {}
        }
    }
    Ok(seen)
}

/// Press E until the start window is up.
fn open_stand(ctx: &mut Ctx) -> Step<Stand> {
    ctx.status("Opening the Memory Match");
    for _ in 0..3 {
        ctx.tap("e", 80)?;
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            ctx.sleep_ms(300)?;
            if let Some(stand) = look_at_button(ctx)? {
                return Ok(stand);
            }
        }
    }
    let shot = ctx.save_shot("memory-match", "not-open");
    fail(format!("the Memory Match window didn't open. Check that the 'memory_match' path ends at the stand.{shot}"))
}

/// Click Start until the board is there. The button takes no clicks for about a second after the
/// window opened.
fn start(ctx: &mut Ctx, board: Rect) -> Step {
    ctx.status("Starting the Memory Match");
    for _ in 0..4 {
        ctx.click_key_center(BUTTON)?;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            ctx.sleep_ms(400)?;
            if sides(ctx, board).is_some() {
                return Ok(());
            }
            if look_at_button(ctx)? == Some(Stand::Ready) {
                break;
            }
        }
    }
    let shot = ctx.save_shot("memory-match", "not-started");
    fail(format!("the Memory Match didn't start.{shot}"))
}

// ---------------------------------------------------------------------------------------------
// The game

/// Which side every card shows, once all of them are lying still. `None` when it isn't the board.
fn sides(ctx: &mut Ctx, board: Rect) -> Option<Vec<Side>> {
    read_sides(&ctx.grab(board)?)
}

fn read_sides(board: &Frame) -> Option<Vec<Side>> {
    (0..CARDS).map(|i| Card::cut(board, i)?.side()).collect()
}

/// Turn card `i` and read it. `None` when its picture didn't show.
fn turn(ctx: &mut Ctx, board: Rect, i: usize) -> Step<Option<Card>> {
    let place = card_rect(board, i);
    let grab = |ctx: &mut Ctx| ctx.grab(board).and_then(|f| Card::cut(&f, i));
    for _ in 0..3 {
        let (x, y) = place.center();
        ctx.click_xy(x, y)?;
        let clicked = Instant::now();
        let mut before: Option<Card> = None;
        loop {
            ctx.sleep_ms(90)?;
            let after = clicked.elapsed();
            let now = grab(ctx).filter(|c| c.side() == Some(Side::Open));
            if let (Some(now), Some(before)) = (&now, &before)
                && now.is_still(before)
            {
                // The game can take a moment to load a picture.
                if !now.is_blank() {
                    return Ok(Some(now.clone()));
                }
                if after > Duration::from_secs(4) {
                    return Ok(None);
                }
            }
            // The click was lost.
            if after > Duration::from_secs(2) && grab(ctx).and_then(|c| c.side()) == Some(Side::Covered) {
                break;
            }
            if after > Duration::from_secs(8) {
                return Ok(None);
            }
            before = now;
        }
    }
    let shot = ctx.save_shot("memory-match", "card");
    fail(format!("card {} of the Memory Match didn't turn.{shot}", i + 1))
}

/// Wait until the two cards are matched (true) or covered again (false).
fn outcome(ctx: &mut Ctx, board: Rect, a: usize, b: usize) -> Step<Option<bool>> {
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        ctx.sleep_ms(100)?;
        let Some(f) = ctx.grab(board) else { continue };
        let side = |i| Card::cut(&f, i).and_then(|c| c.side());
        match (side(a), side(b)) {
            (Some(Side::Matched), Some(Side::Matched)) => return Ok(Some(true)),
            (Some(Side::Covered), Some(Side::Covered)) => return Ok(Some(false)),
            _ => {}
        }
    }
    Ok(None)
}

/// Whether the game is over: it then turns every card up, one after the other.
fn is_over(ctx: &mut Ctx, board: Rect) -> Step<bool> {
    let end = Instant::now() + Duration::from_secs(12);
    while Instant::now() < end {
        ctx.sleep_ms(300)?;
        if sides(ctx, board).is_some_and(|s| !s.contains(&Side::Covered)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Play the open board to its end. Returns the finished board.
fn play_board(ctx: &mut Ctx, board: Rect) -> Step<Option<Frame>> {
    let skip: Vec<Card> =
        rewards().into_iter().filter(|r| ctx.cfg.memory_match.skip.contains(&r.name)).map(|r| r.card).collect();
    let mut memory: Memory<Card> = Memory::new();
    // The first card of a turn that was stopped halfway.
    let mut turned = None;
    if let Some(sides) = sides(ctx, board) {
        if !sides.contains(&Side::Covered) {
            return Ok(ctx.grab(board));
        }
        turned = sides.iter().position(|s| *s == Side::Open);
        for (i, _) in sides.iter().enumerate().filter(|(_, s)| **s == Side::Matched) {
            memory.cards[i] = Known::Matched;
        }
    }
    for turns in 1..=MAX_TURNS {
        let found = PAIRS - memory.unmatched().count() / 2;
        ctx.status(format!("Playing Memory Match: turn {turns}, {found} of {PAIRS} pairs"));
        let Some(first) = turned.take().or_else(|| memory.first()) else { break };
        look(ctx, board, first, &mut memory, &skip)?;
        let Some(second) = memory.second(first) else { break };
        look(ctx, board, second, &mut memory, &skip)?;
        match outcome(ctx, board, first, second)? {
            Some(true) => {
                memory.cards[first] = Known::Matched;
                memory.cards[second] = Known::Matched;
            }
            Some(false) => memory.not_the_same(first, second),
            // The last cards stay up when the game ends before they are covered.
            None => break,
        }
        if (turns >= CHANCES || memory.unmatched().next().is_none()) && is_over(ctx, board)? {
            break;
        }
    }
    is_over(ctx, board)?;
    Ok(ctx.grab(board))
}

/// Turn card `i` and remember what it shows.
fn look(ctx: &mut Ctx, board: Rect, i: usize, memory: &mut Memory<Card>, skip: &[Card]) -> Step {
    match turn(ctx, board, i)? {
        Some(card) => memory.note(i, card, Card::same_reward, |c| skip.iter().any(|s| c.same_reward(s))),
        None => {
            ctx.warn(format!("Memory Match: card {} didn't show its picture", i + 1));
            memory.cards[i] = Known::Unreadable;
        }
    }
    Ok(())
}

/// Click Close under the finished board until it's gone. Returns whether it is.
fn close_board(ctx: &mut Ctx, board: Rect) -> Step<bool> {
    for _ in 0..5 {
        ctx.click_key(CLOSE)?;
        ctx.sleep_ms(800)?;
        if sides(ctx, board).is_none() {
            return Ok(true);
        }
    }
    let shot = ctx.save_shot("memory-match", "not-closed");
    ctx.warn(format!("The Memory Match is still open.{shot}"));
    Ok(false)
}

/// Walk to the stand and play, if it's open.
pub fn play(ctx: &mut Ctx) -> Step {
    if let Some(key) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        return fail(format!("the Memory Match needs '{key}' calibrated (Calibration page)"));
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    let board = ctx.region(BOARD)?;
    // A game that was stopped in the middle is still on screen.
    let mut on_screen = sides(ctx, board).is_some();
    if unfinished() {
        for _ in 0..3 {
            if on_screen {
                break;
            }
            ctx.sleep_ms(500)?;
            on_screen = sides(ctx, board).is_some();
        }
        if !on_screen {
            update(State::end);
            if !ctx.manual && opens_in().is_some() {
                ctx.log("The Memory Match that was stopped isn't on the screen anymore");
                return Ok(());
            }
        }
    }
    if !on_screen {
        ui::prelude(ctx)?;
        paths::play_named(ctx, "memory_match")?;
        ctx.sleep_ms(400)?;
        if let Stand::Closed(left) = open_stand(ctx)? {
            let wait = left.unwrap_or(UNREAD_COOLDOWN_S);
            update(|st| st.closed(unix_now(), left));
            ctx.log(format!("The Memory Match opens again in {}", fmt_duration(wait.unsigned_abs())));
            ctx.click_key(CANCEL)?;
            return ctx.sleep_ms(400);
        }
    }
    // Leaving would lose the chances that are left.
    let finished = ctx.critical(|ctx| {
        if sides(ctx, board).is_none() {
            start(ctx, board)?;
        }
        update(|st| st.begin(unix_now()));
        let mut played = play_board(ctx, board);
        if let Err(Abort::Failed(e)) = &played {
            ctx.warn(format!("Memory Match: {e} Going on with the cards that are left"));
            played = play_board(ctx, board);
        }
        match played {
            // Still on the screen when the macro is started again.
            Err(Abort::Stopped) => {}
            // Another server: the board is gone.
            Err(Abort::Rejoined) => update(State::end),
            _ => {
                // An unfinished board may not close. Then it's tried again soon.
                if close_board(ctx, board)? || played.is_ok() {
                    update(State::end);
                }
            }
        }
        played
    })?;
    report(ctx, finished);
    Ok(())
}

fn report(ctx: &mut Ctx, finished: Option<Frame>) {
    let cards: Vec<Card> = finished.iter().flat_map(|f| (0..CARDS).filter_map(|i| Card::cut(f, i))).collect();
    let on = |side| cards.iter().filter(|c| c.side() == Some(side)).cloned().collect::<Vec<_>>();
    let pairs = on(Side::Matched).len() / 2;
    let new = learn(&on(Side::Open));
    if new > 0 {
        ctx.log(format!("Memory Match: {new} new rewards on the Memory Match page"));
    }
    ctx.stat(Stat::MemoryMatch(pairs as u64));
    let text = format!("{pairs} of {PAIRS} pairs found");
    ctx.log(format!("Memory Match: {text}"));
    ctx.shared.stats.lock().add_history("memory match", format!("Memory Match: {text}"));
    let cfg = &ctx.cfg.memory_match;
    if cfg.webhook_result {
        let png = finished.filter(|_| cfg.screenshot).map(|f| f.to_png());
        ctx.shared.send_status("Memory Match", &format!("{text}. It opens again in 12 hours."), STATUS_GREEN, png);
    }
}

#[cfg(test)]
mod tests {
    use super::super::memory_cards::tests as boards;
    use super::*;

    #[test]
    fn a_stopped_game_is_gone_on_with() {
        let mut st = State::default();
        assert!(st.opens_in(1000).is_none() && !st.can_go_on());
        st.begin(1000);
        assert_eq!(st.opens_in(1000), Some(Duration::from_secs(COOLDOWN_S as u64)));
        assert!(st.can_go_on());
        // Going on doesn't move the stand's time, and ends after three tries.
        st.begin(2000);
        assert!(st.can_go_on());
        st.begin(3000);
        assert_eq!(st, State { next_at: 1000 + COOLDOWN_S, unfinished: 3 });
        assert!(!st.can_go_on());
        // The next game.
        st.begin(1000 + COOLDOWN_S);
        assert_eq!(st, State { next_at: 1000 + 2 * COOLDOWN_S, unfinished: 1 });
        st.end();
        assert!(!st.can_go_on());
        st.begin(100_000);
        assert_eq!(st, State { next_at: 100_000 + COOLDOWN_S, unfinished: 1 });
        // The board was gone after all.
        st.closed(200_000, Some(3600));
        assert_eq!(st, State { next_at: 203_660, unfinished: 0 });
        // Set by a wrong clock.
        assert_eq!(State { next_at: 200_000 + 2 * COOLDOWN_S, unfinished: 0 }.opens_in(200_000), None);
        // The file of an older version.
        assert_eq!(serde_json::from_str::<State>(r#"{"next_at":5}"#).unwrap(), State { next_at: 5, unfinished: 0 });
    }

    /// Play a made-up board the way [`play_board`] does. Returns the rewards found and the turns used.
    fn simulate(board: &[u32; CARDS], skip: &[u32], chances: u32) -> (Vec<u32>, u32) {
        let mut memory: Memory<u32> = Memory::new();
        let mut found = Vec::new();
        for turn in 1..=chances {
            let Some(first) = memory.first() else { return (found, turn - 1) };
            memory.note(first, board[first], |a, b| a == b, |r| skip.contains(r));
            let second = memory.second(first).unwrap();
            assert_ne!(first, second);
            assert!(memory.cards[second] != Known::Matched);
            memory.note(second, board[second], |a, b| a == b, |r| skip.contains(r));
            if board[first] == board[second] {
                memory.cards[first] = Known::Matched;
                memory.cards[second] = Known::Matched;
                found.push(board[first]);
            }
        }
        (found, chances)
    }

    /// Boards in a fixed "random" order.
    fn shuffled(mut cards: [u32; CARDS], seed: &mut u64) -> [u32; CARDS] {
        for i in (1..CARDS).rev() {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            cards.swap(i, (*seed >> 33) as usize % (i + 1));
        }
        cards
    }

    const TEN_PAIRS: [u32; CARDS] = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9];

    #[test]
    fn the_real_board() {
        // The game of 2026-12-21, as its cards lay.
        let board = [5, 50, 10, 1, 2, 3, 200, 200, 10, 10, 5, 50, 10, 50, 4, 50, 1, 4, 3, 2];
        let (found, _) = simulate(&board, &[], CHANCES);
        assert_eq!(found, [200, 10, 5, 50, 10]);
    }

    #[test]
    fn finds_everything_with_enough_turns() {
        let mut seed = 7;
        for _ in 0..300 {
            let (found, turns) = simulate(&shuffled(TEN_PAIRS, &mut seed), &[], 40);
            assert_eq!(found.len(), PAIRS);
            assert!(turns <= 19, "{turns} turns");
        }
    }

    #[test]
    fn plays_well_with_ten_chances() {
        let mut seed = 42;
        let games = 2000;
        let found: usize = (0..games).map(|_| simulate(&shuffled(TEN_PAIRS, &mut seed), &[], CHANCES).0.len()).sum();
        let average = found as f64 / games as f64;
        // Turning cards at random finds about one pair in 19 tries.
        assert!(average > 3.5, "{average}");
    }

    #[test]
    fn skipped_rewards_are_not_paired_on_purpose() {
        let mut seed = 3;
        let skip = [0, 1, 2];
        let (mut skipped, mut wanted) = (0, 0);
        for _ in 0..500 {
            let (found, _) = simulate(&shuffled(TEN_PAIRS, &mut seed), &skip, CHANCES);
            skipped += found.iter().filter(|r| skip.contains(r)).count();
            wanted += found.iter().filter(|r| !skip.contains(r)).count();
        }
        // Two unseen cards can still turn out to be such a pair.
        assert!(skipped * 10 < wanted, "{skipped} skipped, {wanted} wanted");
    }

    #[test]
    fn chances_are_wasted_when_only_skipped_rewards_are_left() {
        let mut memory: Memory<u32> = Memory::new();
        for i in 0..CARDS {
            memory.note(i, TEN_PAIRS[i], |a, b| a == b, |r| *r < 2);
            if TEN_PAIRS[i] >= 2 {
                memory.cards[i] = Known::Matched;
            }
        }
        let first = memory.first().unwrap();
        let second = memory.second(first).unwrap();
        assert_ne!(TEN_PAIRS[first], TEN_PAIRS[second]);
        // With a single pair left there's no other choice.
        memory.cards[2] = Known::Matched;
        memory.cards[3] = Known::Matched;
        assert_eq!((memory.first(), memory.second(0)), (Some(0), Some(1)));
    }

    #[test]
    fn a_pair_that_did_not_match_is_not_tried_forever() {
        let mut memory: Memory<u32> = Memory::new();
        memory.note(0, 1, |a, b| a == b, |_| false);
        memory.note(1, 1, |a, b| a == b, |_| false);
        assert_eq!(memory.first(), Some(0));
        memory.not_the_same(0, 1);
        assert_eq!(memory.first(), Some(2));
    }

    /// The whole decision on real pictures: the finished board's cards, as if turned one by one.
    #[test]
    fn plays_the_real_pictures() {
        let cards = boards::cards(boards::FINISHED);
        let mut memory: Memory<Card> = Memory::new();
        for i in 0..CARDS {
            match cards[i].side() {
                Some(Side::Open) => memory.note(i, cards[i].clone(), Card::same_reward, |c| c.same_reward(&cards[14])),
                _ => memory.cards[i] = Known::Matched,
            }
        }
        assert_eq!(memory.rewards.len(), 5);
        let mut pairs = Vec::new();
        while let Some(first) = memory.first() {
            let second = memory.second(first).unwrap();
            pairs.push((first, second));
            memory.cards[first] = Known::Matched;
            memory.cards[second] = Known::Matched;
        }
        // The two crystals (14 and 17) are to be skipped, so they come last.
        assert_eq!(pairs, [(3, 16), (4, 19), (5, 18), (13, 15), (14, 17)]);
    }

    #[test]
    fn board_is_recognized() {
        let sides = |png| read_sides(&boards::board(png));
        assert!(sides(boards::COVERED).is_some_and(|s| s.iter().all(|s| *s == Side::Covered)));
        assert!(sides(boards::FINISHED).is_some_and(|s| !s.contains(&Side::Covered)));
        // A card is turning, and something that isn't the board.
        assert!(sides(boards::FLASH).is_none());
        let jester = include_bytes!("../../tests/fixtures/merchant/jester_dialogue.png");
        assert!(read_sides(&crate::platform::capture::frame_from_png(jester, (0, 0)).unwrap()).is_none());
    }

    #[test]
    fn start_button() {
        assert_eq!(read_button("Start Memory Match"), Some(Stand::Ready));
        assert_eq!(read_button("Stort Memory Motch"), Some(Stand::Ready));
        let closed = |h: i64, m: i64| Some(Stand::Closed(Some(h * 3600 + m * 60)));
        // As Windows reads it.
        assert_eq!(read_button("Avoiloble after Ilh 55m Left"), closed(11, 55));
        assert_eq!(read_button("Available after 05h 12m Left"), closed(5, 12));
        assert_eq!(read_button("Avoiloble ofter O5h Olm Left"), closed(5, 1));
        assert_eq!(read_button("Available after 12m Left"), closed(0, 12));
        assert_eq!(read_button("Available after IOh 33m Left"), closed(10, 33));
        for unreadable in ["Available after 3?h m Left", "Avoiloble after 10h aam Left"] {
            assert_eq!(read_button(unreadable), Some(Stand::Closed(None)), "{unreadable}");
        }
        assert_eq!(read_button("Player will automatically rejoin."), None);
        assert_eq!(read_button(""), None);
    }
}
