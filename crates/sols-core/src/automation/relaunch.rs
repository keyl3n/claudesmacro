//! Relaunching Roblox into the private server and getting past the title screen.
//!
//! From the user's logs: after "In Main Menu" the game starts by itself ~19-20 s later (176 joins,
//! p90 20.2 s), so we wait first and only then click Start (EndSol `reconnect_check_start_button`),
//! with the UI-navigation keys `\ a s Enter \` as a last resort (J.JARAM).

use std::time::{Duration, Instant, SystemTime};

use chrono::Utc;
use parking_lot::Mutex;

use crate::config::calibration::Rect;
use crate::discord::messages::{STATUS_GREEN, STATUS_RED};
use crate::events::SessionState;
use crate::platform::{capture, listener};
use crate::roblox::{launcher, links, process};
use crate::tracking::stats::Stat;
use crate::watchdog::{Failed, pause_after};

use super::control::RunState;
use super::ctx::{Abort, Ctx, Step, fail};

fn internet_ok(ctx: &Ctx) -> bool {
    ctx.shared
        .http
        .head("https://www.roblox.com/")
        .timeout(Duration::from_secs(8))
        .send()
        .map(|r| r.status().as_u16() < 500)
        .unwrap_or(false)
}

/// In the game, after a join that came later than the `before`th one (`None`: any join will do).
///
/// Right after Roblox was closed and started again, the session can still be the old client's: the log thread only
/// notices every 5 seconds whether Roblox runs.
fn joined(before: Option<u32>, joins: u32, session: SessionState) -> bool {
    session == SessionState::InGame && before.is_none_or(|n| joins != n)
}

fn in_game(ctx: &Ctx, before: Option<u32>) -> bool {
    let st = ctx.shared.state.read();
    joined(before, st.joins, st.session)
}

/// Is the green Start button visible near its calibrated point (FishSol probes ~0x82FF95)?
fn start_button_visible(ctx: &mut Ctx) -> Option<bool> {
    let (x, y) = ctx.point_opt("reconnect_start_button")?;
    let f = capture::grab(Rect::new(x - 60, y - 20, 120, 40))?;
    Some(f.count_color([0x82, 0xFF, 0x95], 40) > 30)
}

/// Roblox can come back in fullscreen after it was windowed, or the other way round, and then every
/// calibrated place is a little off. Switch to the mode the calibration was made in.
fn match_window_mode(ctx: &mut Ctx) -> Step {
    // On macOS, F11 belongs to the system.
    if cfg!(target_os = "macos") {
        return Ok(());
    }
    for attempt in 0..4 {
        let w = ctx.window()?;
        let (Some(client), Some(monitor)) = (w.client_rect(), w.monitor_rect()) else { return Ok(()) };
        let fullscreen = client == monitor;
        let Some(wanted) = ctx.cfg.calibration.made_in_fullscreen(monitor) else { return Ok(()) };
        if fullscreen == wanted {
            if attempt > 0 && !fullscreen && !w.is_maximized() {
                w.maximize();
                ctx.sleep_ms(500)?;
            }
            return Ok(());
        }
        let mode = |fullscreen| if fullscreen { "fullscreen" } else { "windowed" };
        let what = format!("Roblox is {}, but the calibration was made {}", mode(fullscreen), mode(wanted));
        if listener::hotkey_slots(&ctx.cfg.hotkeys).iter().any(|(_, key)| key.trim().eq_ignore_ascii_case("f11")) {
            ctx.warn(format!("{what}. The macro can't switch it, because F11 is one of its hotkeys"));
            return Ok(());
        }
        if attempt == 3 {
            ctx.warn(format!("{what}, and F11 doesn't switch it. Clicks may miss their buttons"));
            return Ok(());
        }
        ctx.log(format!("{what}. Pressing F11"));
        ctx.tap("f11", 80)?;
        ctx.sleep_ms(1500)?;
    }
    Ok(())
}

/// [`match_window_mode`], where a failure is no reason to give up on getting into the game.
fn try_window_mode(ctx: &mut Ctx) -> Step {
    match match_window_mode(ctx) {
        Err(Abort::Failed(e)) => {
            ctx.warn(format!("Couldn't check whether Roblox is fullscreen: {e}"));
            Ok(())
        }
        other => other,
    }
}

/// Wait for the game to start by itself, then click Start until in game (see [`joined`] for `before`).
fn get_into_game(ctx: &mut Ctx, before: Option<u32>, timeout: Duration) -> Step<bool> {
    let start = Instant::now();
    let auto_wait = Duration::from_secs(ctx.cfg.relaunch.start_wait_s as u64);
    ctx.status("Waiting for the game to start");
    while start.elapsed() < auto_wait {
        if in_game(ctx, before) {
            return Ok(true);
        }
        ctx.sleep_ms(500)?;
    }
    // The Start button is a calibrated place too.
    try_window_mode(ctx)?;
    let mut clicks = 0;
    while start.elapsed() < timeout {
        if in_game(ctx, before) {
            return Ok(true);
        }
        if ctx.has_key("reconnect_start_button") {
            let visible = start_button_visible(ctx);
            if visible != Some(false) || clicks % 3 == 2 {
                ctx.status("Clicking Start");
                if let Ok((x, y)) = ctx.point("reconnect_start_button") {
                    let _ = ctx.focus();
                    ctx.click_xy(x, y)?;
                }
            }
            clicks += 1;
        } else if clicks == 0 {
            ctx.warn("'reconnect_start_button' is not calibrated; using UI navigation keys instead");
            clicks += 1;
        }
        // Last resort every ~40 s: UI navigation (backslash) to the Play button.
        if clicks % 10 == 9 {
            let _ = ctx.focus();
            for k in ["\\", "a", "s", "enter", "\\"] {
                ctx.tap(k, 60)?;
                ctx.sleep_ms(400)?;
            }
        }
        for _ in 0..8 {
            if in_game(ctx, before) {
                return Ok(true);
            }
            ctx.sleep_ms(500)?;
        }
    }
    Ok(in_game(ctx, before))
}

/// Sober handles the link it was started with right after it finishes starting, and joins within a
/// second or two (1.2 s in the log on vinegarhq/sober#2625), or longer while the server starts up.
const SOBER_JOIN_GRACE: Duration = Duration::from_secs(45);

/// The link form the last relaunch got into the game with, tried first the next time.
static LAST_GOOD: Mutex<Option<String>> = Mutex::new(None);

/// What Sober did with the link it was started with. Sober runs Roblox's whole app, so a link it
/// doesn't take leaves it on its home screen, where a desktop client wouldn't start at all.
enum SoberLink {
    Joined,
    Ignored,
    Closed,
    /// It didn't say it had started (still updating, or a Sober that doesn't log it).
    Unknown,
}

fn sober_link(ctx: &mut Ctx, before: (u32, u32), timeout: Duration) -> Step<SoberLink> {
    let start = Instant::now();
    let mut started: Option<Instant> = None;
    loop {
        let (starts, joins) = {
            let st = ctx.shared.state.read();
            (st.client_starts, st.joins)
        };
        if joins != before.1 {
            return Ok(SoberLink::Joined);
        }
        if starts != before.0 && started.is_none() {
            started = Some(Instant::now());
        }
        if started.is_some_and(|t| t.elapsed() >= SOBER_JOIN_GRACE) {
            return Ok(SoberLink::Ignored);
        }
        if !process::roblox_running() {
            return Ok(SoberLink::Closed);
        }
        if start.elapsed() >= timeout {
            return Ok(SoberLink::Unknown);
        }
        ctx.sleep_ms(500)?;
    }
}

/// Close every Roblox client and wait until it's gone, for at most 10 s.
fn close_roblox(ctx: &mut Ctx) -> Step {
    if process::kill_roblox() == 0 && process::roblox_closed() {
        return Ok(());
    }
    ctx.sleep_ms(2500)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !process::roblox_closed() && Instant::now() < deadline {
        ctx.sleep_ms(250)?;
    }
    Ok(())
}

/// A link's form without its code, for the log.
fn form(url: &str) -> &str {
    url.split(['?', '&']).next().unwrap_or(url)
}

/// The client is alive but stuck on the title screen.
pub fn press_start_in_place(ctx: &mut Ctx) -> Step {
    if in_game(ctx, None) {
        return Ok(());
    }
    if ctx.window().is_err() {
        return fail("Roblox window not found");
    }
    if get_into_game(ctx, None, Duration::from_secs(60))? {
        ctx.log("Back in game after pressing Start");
        ctx.moved = true;
        Ok(())
    } else {
        ctx.shared.queue_task(super::TaskKind::Relaunch { reason: "stuck in the main menu".into() }, false);
        fail("still in the main menu after 60 s; relaunching")
    }
}

pub fn relaunch(ctx: &mut Ctx, reason: &str) -> Step {
    let link = ctx.cfg.general.private_server_link.clone();
    let deep = links::deep_links(&link);
    if deep.is_empty() {
        return fail("cannot relaunch: set a valid private server link (General page)");
    }
    ctx.shared.state.write().relaunching = true;
    let result = (|| -> Step {
        ctx.status(format!("Relaunching Roblox: {reason}"));
        ctx.log(format!("Relaunch: {reason}"));
        if ctx.cfg.webhook.status_messages {
            ctx.webhook_status(
                "Roblox disconnected",
                &format!("{reason}\nRelaunching into the private server..."),
                STATUS_RED,
                false,
            );
        }
        let mut waited = 0;
        while !internet_ok(ctx) {
            if waited == 0 {
                ctx.warn("No internet connection; waiting before relaunching");
            }
            ctx.status("Waiting for the internet connection");
            waited += 1;
            ctx.sleep_ms(15_000)?;
        }
        close_roblox(ctx)?;
        {
            let mut st = ctx.shared.state.write();
            st.in_limbo = false;
            st.fishing_shop_open = false;
        }
        let mut forms = deep.clone();
        if let Some(i) = LAST_GOOD.lock().as_ref().and_then(|good| forms.iter().position(|u| u == good)) {
            let good = forms.remove(i);
            forms.insert(0, good);
        }
        let timeout = Duration::from_secs(ctx.cfg.relaunch.process_timeout_s.max(20) as u64);
        let total = Duration::from_secs(ctx.cfg.relaunch.start_timeout_s.max(60) as u64);
        let mut launch_time = SystemTime::now() - Duration::from_secs(1);
        let mut started = false;
        let mut launched = None;
        for url in &forms {
            let before = {
                let st = ctx.shared.state.read();
                (st.client_starts, st.joins)
            };
            ctx.status("Launching Roblox");
            match launcher::open_roblox_link(url) {
                Ok(via) => ctx.log(format!("Opened the private server link ({}) with {via}", form(url))),
                Err(e) => {
                    ctx.warn(format!("launch failed: {e:#}"));
                    continue;
                }
            }
            let shared = ctx.shared.clone();
            let epoch = shared.control.epoch();
            let cancelled = move || shared.control.epoch() != epoch;
            let pid = launcher::wait_for_new_roblox(launch_time, timeout, Duration::from_secs(3), &cancelled);
            ctx.checkpoint()?;
            let Some(pid) = pid else {
                ctx.warn(format!("Roblox did not start from {}; trying the next link form", form(url)));
                continue;
            };
            started = true;
            ctx.log(format!("Roblox started (pid {pid})"));
            // Wait for the window, then maximize it (the calibration expects a maximized window).
            let deadline = Instant::now() + Duration::from_secs(45);
            loop {
                if let Ok(w) = ctx.window() {
                    if !w.is_maximized() {
                        w.maximize();
                    }
                    break;
                }
                if Instant::now() > deadline {
                    return fail("the Roblox window did not appear");
                }
                ctx.sleep_ms(1000)?;
            }
            if cfg!(target_os = "linux") {
                ctx.status("Waiting for Sober to join the server");
                match sober_link(ctx, before, total)? {
                    SoberLink::Joined | SoberLink::Unknown => {}
                    SoberLink::Ignored => {
                        ctx.warn(format!(
                            "Sober started but didn't join the server from {}; trying the next link form",
                            form(url)
                        ));
                        close_roblox(ctx)?;
                        launch_time = SystemTime::now() - Duration::from_secs(1);
                        continue;
                    }
                    SoberLink::Closed => return fail("Sober closed before it joined the server"),
                }
            }
            launched = Some((url.clone(), before.1));
            break;
        }
        let Some((url, joins)) = launched else {
            // A Sober that ignored its link was closed, so the watchdog starts it again later.
            return fail(if started {
                "Sober started but didn't join the server from any form of the private server link"
            } else {
                "Roblox did not start after launching the private server link"
            });
        };
        if !get_into_game(ctx, Some(joins), total)? {
            return fail("could not get past the title screen");
        }
        *LAST_GOOD.lock() = Some(url);
        try_window_mode(ctx)
    })();
    let shop = {
        let mut st = ctx.shared.state.write();
        st.relaunching = false;
        st.shop_after_rejoin.take()
    };
    match &result {
        Ok(()) => {
            ctx.shared.state.write().relaunch_failed = None;
            ctx.stat(Stat::Relaunch);
            ctx.moved = true;
            ctx.log("Rejoined the private server");
            if ctx.cfg.webhook.status_messages {
                ctx.webhook_status("Rejoined", "Back in the private server.", STATUS_GREEN, false);
            }
            if ctx.cfg.auto_roll.enabled {
                ctx.shared.queue_task(super::TaskKind::AutoRollCheck, false);
            }
            if let Some(manual) = shop {
                ctx.shared.queue_task(super::TaskKind::FishingShop, manual);
            }
        }
        Err(Abort::Failed(e)) => {
            let times = {
                let mut st = ctx.shared.state.write();
                let times = st.relaunch_failed.map_or(0, |f| f.times) + 1;
                st.relaunch_failed = Some(Failed { times, last: Utc::now() });
                times
            };
            let mut text = e.clone();
            if ctx.cfg.relaunch.enabled && ctx.shared.control.state() == RunState::Running {
                let pause = pause_after(times, &ctx.cfg.relaunch).num_seconds().max(0) as u64;
                let next = format!("Next try in {}", crate::util::fmt_duration(pause));
                ctx.log(&next);
                text = format!("{text}\n{next}.");
            }
            if ctx.cfg.webhook.status_messages {
                ctx.webhook_status("Relaunch failed", &text, STATUS_RED, false);
            }
        }
        Err(_) => {}
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_clients_session_is_no_join() {
        assert!(!joined(Some(3), 3, SessionState::InGame));
        assert!(!joined(Some(3), 4, SessionState::Joining));
        assert!(joined(Some(3), 4, SessionState::InGame));
        // Pressing Start in a client that's already on the server.
        assert!(joined(None, 3, SessionState::InGame));
        assert!(!joined(None, 3, SessionState::Menu));
    }
}
