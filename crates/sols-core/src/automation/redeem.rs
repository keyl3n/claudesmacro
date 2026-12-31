//! Redeeming codes: Menu > Settings > Miscellaneous > Redeem Code. The game answers with a notification at
//! the bottom right, which is read with OCR.

use std::time::{Duration, Instant};

use crate::config::calibration::key_info;
use crate::platform::fuzzy;
use crate::platform::ocr::OcrOptions;
use crate::tracking::stats::Stat;

use super::ctx::{Abort, Ctx, Step, fail};

const NOTIFICATIONS: &str = "notifications_region";
const BOX: &str = "redeem_code_box";
const REDEEM: &str = "redeem_button";
const CLOSE: &str = "redeem_close_button";

/// Calibration entries it can't run without.
pub const REQUIRED: &[&str] = &[
    "menu_button",
    "settings_open_button",
    "settings_misc_tab",
    "redeem_open_button",
    BOX,
    REDEEM,
    CLOSE,
    NOTIFICATIONS,
];

/// The most codes in one go.
pub const MAX_CODES: usize = 10;
const ANSWER_WAIT: Duration = Duration::from_secs(6);

/// The codes in what a user typed: separated by spaces, commas or line breaks, each one once.
pub fn parse_codes(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|c| !c.is_empty()) {
        if !out.iter().any(|o| o == code) && out.len() < MAX_CODES {
            out.push(code.chars().take(60).collect());
        }
    }
    out
}

/// What the game said about a code.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    Redeemed,
    AlreadyRedeemed,
    Invalid,
    Expired,
    /// Refused for a reason the macro doesn't know; the text as read.
    Refused(String),
}

impl Answer {
    fn describe(&self) -> String {
        match self {
            Answer::Redeemed => "redeemed".into(),
            Answer::AlreadyRedeemed => "you already redeemed it".into(),
            Answer::Invalid => "not a valid code".into(),
            Answer::Expired => "expired".into(),
            Answer::Refused(text) => format!("refused (\"{text}\")"),
        }
    }
}

/// The answers among the notifications, top to bottom: the newest is the last one.
fn answers(text: &str) -> Vec<Answer> {
    // The game's font reads "a" as "o", and "l" and "i" as each other.
    let plain = |s: &str| s.to_lowercase().replace('a', "o");
    let has = |line: &str, words: &str| fuzzy::contains_fuzzy(&plain(line), words, 0.8);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        // Each notification is a title ("Redeem Failed") with a sentence under it.
        let title = has(line, "redeem") && line.split_whitespace().count() <= 3;
        if !title {
            continue;
        }
        let body = lines.get(i + 1).copied().unwrap_or_default();
        let failed = has(line, "foiled") || has(body, "foiled");
        out.push(if has(body, "olreody redeemed") {
            Answer::AlreadyRedeemed
        } else if has(body, "expired") {
            Answer::Expired
        } else if has(body, "invoild code") || has(body, "invuild code") || has(body, "involid code") {
            Answer::Invalid
        } else if failed {
            Answer::Refused(body.to_string())
        } else {
            Answer::Redeemed
        });
    }
    out
}

fn read_answers(ctx: &mut Ctx) -> Step<Vec<Answer>> {
    Ok(answers(&ctx.ocr_key(NOTIFICATIONS, OcrOptions { scale: 2, color_mask: None })?))
}

pub fn run(ctx: &mut Ctx, codes: &[String]) -> Step {
    if codes.is_empty() {
        return fail("no code to redeem");
    }
    if let Some(k) = REQUIRED.iter().find(|k| !ctx.has_key(k)) {
        let label = key_info(k).map_or(*k, |i| i.label);
        return fail(format!("redeeming codes needs '{label}' calibrated (Calibration page)"));
    }
    ctx.require_in_game()?;
    ctx.focus()?;
    ctx.status("Opening the code box");
    for (key, wait) in
        [("menu_button", 900), ("settings_open_button", 900), ("settings_misc_tab", 700), ("redeem_open_button", 900)]
    {
        ctx.click_key(key)?;
        ctx.sleep_ms(wait)?;
    }
    let mut results = Vec::new();
    let done = codes.iter().try_for_each(|code| {
        let answer = redeem(ctx, code)?;
        if answer == Some(Answer::Redeemed) {
            ctx.stat(Stat::CodeRedeemed);
        }
        let text = answer.map_or_else(|| "no answer from the game".into(), |a| a.describe());
        ctx.log(format!("Code {code}: {text}"));
        results.push(format!("{code}: {text}"));
        Ok(())
    });
    if !matches!(done, Err(Abort::Stopped | Abort::Rejoined)) {
        ctx.click_key(CLOSE)?;
        ctx.sleep_ms(400)?;
    }
    if !results.is_empty() {
        ctx.answer = Some(results.join("\n"));
        if ctx.manual {
            ctx.shared.notice(format!("Codes: {}", results.join("; ")));
        }
    }
    done
}

/// Type one code and wait for the answer.
fn redeem(ctx: &mut Ctx, code: &str) -> Step<Option<Answer>> {
    ctx.status(format!("Redeeming {code}"));
    ctx.click_key(BOX)?;
    ctx.sleep_ms(300)?;
    ctx.ctrl_a()?;
    ctx.tap("backspace", 40)?;
    ctx.type_text(code)?;
    ctx.sleep_ms(300)?;
    // Answers to earlier codes stay up for a while, so a new one is one more than there were.
    let mut shown = read_answers(ctx)?.len();
    ctx.click_key(REDEEM)?;
    let end = Instant::now() + ANSWER_WAIT;
    while Instant::now() < end {
        ctx.sleep_ms(400)?;
        let mut now = read_answers(ctx)?;
        if now.len() > shown {
            // It slides in, so its text is only whole a moment later.
            ctx.sleep_ms(500)?;
            let settled = read_answers(ctx)?;
            if settled.len() > shown {
                now = settled;
            }
            return Ok(now.pop());
        }
        shown = now.len();
    }
    let shot = ctx.save_shot("redeem", "no-answer");
    ctx.warn(format!("The game didn't answer the code {code}.{shot}"));
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_from_text() {
        assert_eq!(parse_codes(" ONE, TWO\nTHREE  ONE "), ["ONE", "TWO", "THREE"]);
        assert!(parse_codes(" , ").is_empty());
        let many: Vec<String> = (0..30).map(|i| format!("CODE{i}")).collect();
        assert_eq!(parse_codes(&many.join(" ")).len(), MAX_CODES);
    }

    /// As Windows read the notifications in the game.
    #[test]
    fn reads_the_answers() {
        let invalid = "Redeem Foiled\nCode redeem foiled - Invoild code.";
        let used = "Redeem Failed\nCode redeem foiled - You olreody redeemed this code.";
        assert_eq!(answers(invalid), [Answer::Invalid]);
        assert_eq!(answers("Redeem Foiled\ncode redeem foiled • Invuild code."), [Answer::Invalid]);
        assert_eq!(answers(used), [Answer::AlreadyRedeemed]);
        let both = format!("Item Collected\nYou've collected 1 of \"Lucky Potion\".\n{invalid}\n{used}");
        assert_eq!(answers(&both), [Answer::Invalid, Answer::AlreadyRedeemed]);
        assert_eq!(answers("Redeem Failed\nCode redeem failed - This code has expired."), [Answer::Expired]);
        let other = "Redeem Failed\nCode redeem failed - Try again later.";
        assert_eq!(answers(other), [Answer::Refused("Code redeem failed - Try again later.".into())]);
        assert_eq!(answers("Redeem Success\nYou got 5 Lucky Potions!"), [Answer::Redeemed]);
        assert!(answers("Potion Auto Added\nYour 1 Lucky Potion(s) was automatically added").is_empty());
        assert!(answers("").is_empty());
    }
}
