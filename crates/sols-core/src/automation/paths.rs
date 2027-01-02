//! Walking paths: JSON timelines of key presses, recorded with the low-level keyboard hook and
//! replayed on the wall clock (EndSol `_replay_walk_path`). Compatible with EndSol/Noteab files
//! (`{"events":[{"t","type":"key_down|key_up|mouse_*","key"|"button","x","y"}]}`).
//!
//! Between two [`Stop`]s nothing checks where the character is, so every key has to change at the
//! moment it changed while recording. Recording timestamps keys to the microsecond in the hook;
//! playback runs at time-critical priority, spins the last 2 ms before each key and sends keys
//! that change together in one `SendInput`. The equipped aura is saved too, since movement auras
//! change walk speed and a walk only retraces its recording with the same one.
//!
//! Where the character stood still while recording, the walk has a stop: a map of what it looks like there
//! ([`landmarks`]). Playback steps exactly onto that place before it walks on. When the character is at
//! another stop instead, because a jump failed or went too far, it goes on from that one.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::PathStart;
use crate::platform::{input, keys, timing};
use crate::util::{Saved, load_saved};

use super::ctx::{Abort, Ctx, Step, fail};
use super::landmarks::{self, At, Map};
use super::{clip, ui};

const BUNDLED: &[(&str, &str)] = &[
    ("fishing_sell", include_str!("../../../../assets/paths/fishing_sell.json")),
    ("fishing_return", include_str!("../../../../assets/paths/fishing_return.json")),
    ("fishing_spot", include_str!("../../../../assets/paths/fishing_spot.json")),
    ("memory_match", include_str!("../../../../assets/paths/memory_match.json")),
    ("christmas_roulette", include_str!("../../../../assets/paths/christmas_roulette.json")),
    ("fischl", include_str!("../../../../assets/paths/fischl.json")),
    ("eden", include_str!("../../../../assets/paths/eden.json")),
    ("quest_board", include_str!("../../../../assets/paths/quest_board.json")),
    ("stella_cauldron", include_str!("../../../../assets/paths/stella_cauldron.json")),
    ("grail", include_str!("../../../../assets/paths/grail.json")),
];

/// Keys a path may press (others in a recording are ignored on playback).
const ALLOWED: &[&str] = &["w", "a", "s", "d", "space", "e", "f", "shift"];

/// `recorded_aura` when no aura was equipped (the game's own wording in its presence).
pub const NO_AURA: &str = "_None_";

/// Standing still for so long while recording makes a [`Stop`].
const STOP: Duration = Duration::from_millis(500);

/// Playback sleeps until this long before each key, then spins.
const SPIN: Duration = Duration::from_millis(2);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PathEvent {
    pub t: f64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
}

/// A place on the way where the character stands still, with all keys up.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stop {
    /// When the map was made.
    pub t: f64,
    /// What it looks like there, see [`Map::encode`].
    pub map: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct PathFile {
    pub version: u32,
    pub name: String,
    pub vip: bool,
    pub created: String,
    pub note: String,
    /// Camera turn (mouse px, see `ui::turn_camera`) applied after the camera alignment when this
    /// path was recorded; playback applies the same turn so the keys walk the same way.
    #[serde(skip_serializing_if = "is_zero")]
    pub camera_turn_px: i32,
    /// Aura equipped while recording ([`NO_AURA`] for none); absent when unknown (older files).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_aura: Option<String>,
    pub events: Vec<PathEvent>,
    /// With any of these, the camera looks straight down during the walk.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<Stop>,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

impl PathFile {
    pub fn duration_s(&self) -> f64 {
        self.events.iter().map(|e| e.t).fold(0.0, f64::max)
    }
}

pub fn paths_dir() -> PathBuf {
    crate::util::data_subdir("paths")
}

/// Why a path can't have this name, which is also its file's. What one system doesn't allow is refused on all of them,
/// so that recordings can be shared.
pub fn name_problem(name: &str) -> Option<&'static str> {
    const RESERVED: &[&str] = &["con", "prn", "aux", "nul"];
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let is_port =
        |s: &str| (s.starts_with("com") || s.starts_with("lpt")) && s.len() == 4 && s.as_bytes()[3].is_ascii_digit();
    if name.trim().is_empty() {
        Some("it's empty")
    } else if name.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)) {
        Some(r#"it can't contain \ / : * ? " < > |"#)
    } else if name.starts_with([' ', '.']) || name.ends_with([' ', '.']) {
        Some("it can't start or end with a space or a dot")
    } else if RESERVED.contains(&stem.as_str()) || is_port(&stem) {
        Some("the system uses it for something else")
    } else if name.len() > 100 {
        Some("it's too long")
    } else {
        None
    }
}

fn file_for(name: &str) -> Result<PathBuf> {
    match name_problem(name) {
        Some(why) => bail!("'{name}' can't be the name of a path: {why}"),
        None => Ok(paths_dir().join(format!("{name}.json"))),
    }
}

/// User path from `data/paths`, else the bundled default.
pub fn load(name: &str) -> Option<PathFile> {
    if let Saved::Read(p) = load_saved::<PathFile>(&file_for(name).ok()?) {
        return Some(p);
    }
    BUNDLED.iter().find(|(n, _)| *n == name).and_then(|(_, json)| serde_json::from_str(json).ok())
}

pub fn exists(name: &str) -> bool {
    load(name).is_some_and(|p| !p.events.is_empty())
}

pub fn is_bundled_default(name: &str) -> bool {
    file_for(name).is_ok_and(|f| !f.exists()) && BUNDLED.iter().any(|(n, _)| *n == name)
}

pub fn save(p: &PathFile) -> Result<()> {
    let json = serde_json::to_string_pretty(p)?;
    crate::util::atomic_write(&file_for(&p.name)?, json.as_bytes()).context("saving path")
}

pub fn delete(name: &str) -> Result<()> {
    std::fs::remove_file(file_for(name)?).context("deleting path")
}

/// Saved path names (user files only).
pub fn list() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(paths_dir())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().and_then(|x| x.to_str()) == Some("json"))
                        .then(|| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Import an EndSol/Noteab/ClaudesMacro path file under `name`.
pub fn import(src: &std::path::Path, name: &str) -> Result<PathFile> {
    let text = std::fs::read_to_string(src).context("reading the path file")?;
    let mut p: PathFile = serde_json::from_str(&text).context("not a path file")?;
    p.name = name.to_string();
    if p.version == 0 {
        p.version = 1;
    }
    save(&p)?;
    Ok(p)
}

/// Play a saved/bundled path by slot name (slot -> file mapping from the config).
pub fn play_named(ctx: &mut Ctx, slot: &str) -> Step {
    play_named_unless(ctx, slot, &|| false).map(|_| ())
}

/// The same, but the walk ends as soon as `gone` says that the character isn't on its way anymore. Returns
/// whether it was walked to the end.
pub fn play_named_unless(ctx: &mut Ctx, slot: &str, gone: &dyn Fn() -> bool) -> Step<bool> {
    let file = ctx.cfg.paths.slots.get(slot).cloned().unwrap_or_else(|| slot.to_string());
    let Some(path) = load(&file) else {
        return fail(format!("no path recorded for '{slot}' (Paths page)"));
    };
    // Only what starts at the spawn can be started again.
    let tries = if crate::config::path_start(slot) == PathStart::Spawn { WALKS } else { 1 };
    for walk in 1..=tries {
        match play(ctx, &path, walk == tries, gone)? {
            Walk::Done => return Ok(true),
            Walk::Gone => return Ok(false),
            Walk::Lost if gone() => return Ok(false),
            Walk::Lost => {
                ctx.log(format!("The walk '{}' went wrong on the way; starting again ({walk} of {tries})", path.name));
                ui::prelude(ctx)?;
            }
        }
    }
    Ok(true)
}

/// How often a walk is started at most when the macro sees that it goes wrong.
const WALKS: u32 = 3;

/// A way that is shorter than this, in seconds, is walked again when the character only got next to its end.
const AGAIN: f64 = 1.5;

enum Walk {
    Done,
    /// The caller said that the character isn't on its way anymore.
    Gone,
    /// The character isn't at any place of the walk.
    Lost,
}

/// Replay key events on the wall clock, from stop to stop. A pause in the middle aborts the walk (position
/// unknown). On the `last` try, the walk goes on also when the macro doesn't know where the character is.
fn play(ctx: &mut Ctx, path: &PathFile, last: bool, gone: &dyn Fn() -> bool) -> Step<Walk> {
    let mut mult = ctx.cfg.paths.speed_multiplier.clamp(0.25, 4.0) as f64;
    if path.vip && !ctx.cfg.general.vip {
        mult *= 1.22;
    }
    let mut events: Vec<&PathEvent> = path
        .events
        .iter()
        .filter(|e| {
            (e.kind == "key_down" || e.kind == "key_up")
                && e.key.as_deref().is_some_and(|k| ALLOWED.contains(&k.to_lowercase().as_str()))
        })
        .collect();
    events.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let steps = batches(&events);
    if steps.is_empty() {
        return fail(format!("path '{}' has no key events", path.name));
    }
    if let Some(m) = aura_mismatch(&path.name, path.recorded_aura.as_deref(), current_aura(ctx).as_deref()) {
        // Once is enough: the same walk would say so each time.
        let new = ctx.shared.state.write().aura_mismatches.insert(m.text().to_string());
        match m {
            _ if !new => {}
            Mismatch::Unequipped(text) => ctx.log(text),
            Mismatch::Other(text) => ctx.warn(text),
        }
    }
    ui::turn_camera(ctx, path.camera_turn_px)?;
    if !path.stops.is_empty() {
        ui::look_down(ctx)?;
    }
    ctx.status(format!("Walking path '{}' ({:.1}s)", path.name, path.duration_s() * mult));
    ctx.focus()?;
    let pauses_before = ctx.shared.control.pause_count();
    let ways = ways(steps, &path.stops);
    let places: Vec<Option<Map>> = path.stops.iter().map(|s| Map::decode(&s.map)).collect();
    let result = ctx.critical(|ctx| {
        let (mut next, mut walked, mut unknown) = (0, 0, 0);
        loop {
            if next == places.len() && next > 0 {
                // An E at the end needs the prompt.
                ui::look_ahead(ctx)?;
            }
            if !walk(ctx, &ways[next], mult, pauses_before, gone)? {
                return Ok(Walk::Gone);
            }
            walked += 1;
            if next == places.len() {
                return Ok(Walk::Done);
            }
            let t = path.stops[next].t;
            // The map was made a moment after the last key, maybe when the character had landed.
            let still = ways[next].last().map_or(0.0, |l| t - l.0);
            ctx.sleep_ms((still * 1000.0) as u64)?;
            let at = landmarks::settle(ctx, &places, next)?;
            let (At::Place(i) | At::NextTo(i)) = at else {
                unknown += 1;
                ctx.log(format!("Walk '{}': stop {} isn't where the character is", path.name, next + 1));
                // One can be a cloud or something that wasn't there before.
                if unknown == 2 && !last {
                    return Ok(Walk::Lost);
                }
                next += 1;
                // Nobody knows if it's still falling, so wait for as long as the recording does.
                let pause = ways[next].first().map_or(0.0, |f| f.0 - t);
                ctx.sleep_ms((pause * 1000.0) as u64)?;
                continue;
            };
            unknown = 0;
            if at != At::Place(next) {
                let next_to = if matches!(at, At::NextTo(_)) { "next to " } else { "" };
                ctx.log(format!("Walk '{}': {next_to}stop {} instead of {}", path.name, i + 1, next + 1));
            }
            if walked > 2 * ways.len() + 6 {
                // A jump that never works would be tried forever.
                if !last {
                    return Ok(Walk::Lost);
                }
                next = next.max(i) + 1;
            } else {
                // A ledge that the last jump didn't reach. A longer way can't be walked again from its end.
                let again = at == At::NextTo(i) && length(&ways[i]) < AGAIN;
                next = if again { i } else { i + 1 };
            }
        }
    });
    ctx.moved = true;
    result
}

/// Press the keys of one way at their times. Returns false when `gone` says to stop.
fn walk(ctx: &mut Ctx, steps: &[Keys], mult: f64, pauses_before: u64, gone: &dyn Fn() -> bool) -> Step<bool> {
    let Some(base) = steps.first().map(|(t, _)| *t) else { return Ok(true) };
    let mut held: HashSet<u16> = HashSet::new();
    let priority = timing::TimeCritical::enter();
    let start = Instant::now();
    let mut press = || {
        for (t, step) in steps {
            let due = start + Duration::from_secs_f64(((t - base) * mult).max(0.0));
            loop {
                ctx.checkpoint()?;
                if ctx.shared.control.pause_count() != pauses_before {
                    return Err(Abort::Failed("paused during a walk; position unknown".into()));
                }
                if gone() {
                    return Ok(false);
                }
                let now = Instant::now();
                // Only between two steps of the walk, so that it stays on time.
                if now + clip::PRESS * 2 < due && ctx.shared.clip_due() {
                    ctx.shared.press_due_clip();
                    continue;
                }
                if now + SPIN >= due {
                    break;
                }
                std::thread::sleep((due - now - SPIN).min(Duration::from_millis(15)));
            }
            timing::spin_until(due);
            let mut send = Vec::with_capacity(step.len());
            for &(vk, down) in step {
                if !down {
                    held.remove(&vk);
                    send.push((vk, false));
                } else if held.insert(vk) {
                    send.push((vk, true));
                }
            }
            input::key_events(&send);
        }
        Ok(true)
    };
    let result = press();
    drop(priority);
    for vk in held {
        input::key_up(vk);
    }
    result
}

/// The ways between the `stops`, and the rest after the last one.
fn ways(mut steps: Vec<Keys>, stops: &[Stop]) -> Vec<Vec<Keys>> {
    let mut ways = Vec::new();
    for stop in stops {
        let rest = steps.split_off(steps.partition_point(|(t, _)| *t <= stop.t));
        ways.push(std::mem::replace(&mut steps, rest));
    }
    ways.push(steps);
    ways
}

/// How many seconds a way takes.
fn length(way: &[Keys]) -> f64 {
    way.last().map_or(0.0, |l| l.0 - way[0].0)
}

/// Keys (and whether they go down) that change at the same moment.
type Keys = (f64, Vec<(u16, bool)>);

/// Playable key events grouped by time: keys that change at the same moment go out together.
fn batches(events: &[&PathEvent]) -> Vec<Keys> {
    let mut out: Vec<Keys> = Vec::new();
    for ev in events {
        let Some(vk) = ev.key.as_deref().and_then(keys::vk_from_name) else { continue };
        let key = (vk, ev.kind == "key_down");
        match out.last_mut() {
            Some((t, step)) if *t == ev.t => step.push(key),
            _ => out.push((ev.t, vec![key])),
        }
    }
    out
}

/// The equipped aura from the game's presence ([`NO_AURA`] for none), if known.
fn current_aura(ctx: &Ctx) -> Option<String> {
    let st = ctx.shared.state.read();
    st.aura_known.then(|| st.aura.clone().unwrap_or_else(|| NO_AURA.to_string()))
}

fn aura_label(aura: &str) -> String {
    if aura == NO_AURA { "no aura".into() } else { format!("\"{aura}\"") }
}

/// What to say about an aura that isn't the one a walk was recorded with.
#[derive(Debug, PartialEq)]
enum Mismatch {
    /// None is equipped, which is how the macro walks. Recordings from before it unequipped auras say something else.
    Unequipped(String),
    Other(String),
}

impl Mismatch {
    fn text(&self) -> &str {
        let (Self::Unequipped(text) | Self::Other(text)) = self;
        text
    }
}

/// Compare the auras, if both are known.
fn aura_mismatch(path: &str, recorded: Option<&str>, now: Option<&str>) -> Option<Mismatch> {
    let (recorded, now) = (recorded?, now?);
    if recorded == now {
        return None;
    }
    if now == NO_AURA {
        return Some(Mismatch::Unequipped(format!(
            "Path '{path}' was recorded with {} equipped, and the macro walks without one. If it arrives, press \
             \"Works without an aura\" next to it on the Paths page. If it doesn't, record it again.",
            aura_label(recorded)
        )));
    }
    Some(Mismatch::Other(format!(
        "Path '{path}' was recorded with {} equipped, but {} is equipped now. Auras that change walk \
             speed make the walk end up somewhere else. Check that Run now > Unequip aura really unequips, \
             or record the path again.",
        aura_label(recorded),
        aura_label(now)
    )))
}

/// Note in a saved path that it arrives with no aura equipped, whatever was equipped while it was recorded.
pub fn works_without_aura(name: &str) -> Result<()> {
    let mut path = load(name).context("the path can't be read")?;
    path.recorded_aura = Some(NO_AURA.into());
    save(&path)
}

/// Get the character to where a walk starts, with the camera aligned (see [`ui::prelude`]). For a walk that
/// carries on from another one's end, that's right where it stands.
pub fn go_to_start(ctx: &mut Ctx, start: PathStart) -> Step {
    match start {
        PathStart::Spawn => ui::prelude(ctx),
        PathStart::Limbo => super::eden::go_to_start(ctx),
        PathStart::Flarg => {
            ctx.require_in_game()?;
            ctx.focus()?;
            super::dialogue::sweep(ctx)?;
            ctx.log("This walk starts where Spawn -> Captain Flarg ends, so the character isn't reset");
            Ok(())
        }
    }
}

/// Record a path: [`go_to_start`] (so recordings start from the same spot/camera) and the optional
/// camera turn, then capture physical key presses until the record-stop hotkey (F8) or Stop. `from_above`, each place
/// where the user stands still becomes a [`Stop`].
pub fn record(ctx: &mut Ctx, name: &str, camera_turn_px: i32, from_above: bool, start: PathStart) -> Step {
    use std::sync::atomic::Ordering;
    // Better now than after the walk.
    if let Err(e) = file_for(name) {
        return fail(e.to_string());
    }
    ctx.require_in_game()?;
    go_to_start(ctx, start)?;
    ui::turn_camera(ctx, camera_turn_px)?;
    if from_above {
        ui::look_down(ctx)?;
    }
    let recorded_aura = current_aura(ctx);
    let shared = ctx.shared.clone();
    shared.record_stop.store(false, Ordering::SeqCst);
    shared.listener.set_recording(true);
    shared.state.write().recording = Some(name.to_string());
    ctx.status(format!("RECORDING '{name}': walk now, press {} to finish", ctx.cfg.hotkeys.record_stop));
    shared.notice(format!("Recording '{name}': walk the route in Roblox, then press {}.", ctx.cfg.hotkeys.record_stop));
    let mut events: Vec<PathEvent> = Vec::new();
    let mut first: Option<Instant> = None;
    let mut down: HashSet<u16> = HashSet::new();
    let mut stops: Vec<Stop> = Vec::new();
    // When the last key went up, until a map was made of the place.
    let mut still: Option<Instant> = None;
    let outcome = loop {
        if let Err(e) = ctx.checkpoint() {
            break Err(e);
        }
        while let Ok(k) = shared.listener.keys.try_recv() {
            let Some(name) = keys::name_from_vk(k.vk) else { continue };
            if !ALLOWED.contains(&name.as_str()) {
                continue;
            }
            // Drop auto-repeat key-downs.
            if k.down && !down.insert(k.vk) {
                continue;
            }
            if !k.down {
                down.remove(&k.vk);
            }
            still = down.is_empty().then_some(k.at);
            let t0 = *first.get_or_insert(k.at);
            events.push(PathEvent {
                t: k.at.saturating_duration_since(t0).as_micros() as f64 / 1e6,
                kind: if k.down { "key_down".into() } else { "key_up".into() },
                key: Some(name),
                button: None,
                x: None,
                y: None,
            });
        }
        let finish = shared.record_stop.swap(false, Ordering::SeqCst);
        if let (Some(since), Some(t0)) = (still, first)
            && from_above
            && (since.elapsed() >= STOP || finish)
        {
            still = None;
            let t = t0.elapsed().as_secs_f64();
            let map = ctx.client().ok().and_then(landmarks::look);
            // Not when the user walked on in the meantime.
            if shared.listener.keys.is_empty()
                && let Some(map) = map
            {
                stops.push(Stop { t, map: map.encode() });
            }
        }
        if finish {
            break Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    shared.listener.set_recording(false);
    shared.state.write().recording = None;
    outcome?;
    // Close any keys still held at the end.
    let end_t = events.last().map(|e| e.t).unwrap_or(0.0);
    for vk in down {
        if let Some(k) = keys::name_from_vk(vk) {
            events.push(PathEvent { t: end_t, kind: "key_up".into(), key: Some(k), button: None, x: None, y: None });
        }
    }
    if events.is_empty() {
        return fail("nothing was recorded");
    }
    let p = PathFile {
        version: 1,
        name: name.to_string(),
        vip: ctx.cfg.general.vip,
        created: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        note: String::new(),
        camera_turn_px,
        recorded_aura,
        events,
        stops,
    };
    save(&p).map_err(|e| Abort::Failed(e.to_string()))?;
    let stops = match p.stops.len() {
        _ if !from_above => String::new(),
        0 => ". It has no place where the macro can check its position: stand still for a second now and then".into(),
        n => format!(". The macro checks its position at {n} places"),
    };
    let msg = format!("Saved path '{name}' ({} events, {:.1}s){stops}", p.events.len(), p.duration_s());
    ctx.log(msg.clone());
    shared.notice(msg);
    ctx.moved = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_paths_parse() {
        for (name, json) in BUNDLED {
            let p: PathFile = serde_json::from_str(json).unwrap();
            assert_eq!(&p.name, name);
            assert!(!p.events.is_empty());
            assert!(p.vip);
        }
        let sell: PathFile = serde_json::from_str(BUNDLED[0].1).unwrap();
        assert_eq!(sell.events.last().unwrap().key.as_deref(), Some("e"));
    }

    #[test]
    fn camera_turn_round_trip() {
        // Older files (and EndSol/Noteab ones) have no turn.
        let old: PathFile = serde_json::from_str(r#"{"events":[]}"#).unwrap();
        assert_eq!(old.camera_turn_px, 0);
        assert!(!serde_json::to_string(&old).unwrap().contains("camera_turn_px"));
        let turned = PathFile { camera_turn_px: 360, ..Default::default() };
        let back: PathFile = serde_json::from_str(&serde_json::to_string(&turned).unwrap()).unwrap();
        assert_eq!(back.camera_turn_px, 360);
    }

    fn key(t: f64, kind: &str, k: &str) -> PathEvent {
        PathEvent { t, kind: kind.into(), key: Some(k.into()), button: None, x: None, y: None }
    }

    #[test]
    fn simultaneous_keys_go_out_together_in_order() {
        let evs =
            [key(0.0, "key_down", "w"), key(1.25, "key_up", "w"), key(1.25, "key_down", "a"), key(2.0, "key_up", "a")];
        let refs: Vec<&PathEvent> = evs.iter().collect();
        let (w, a) = (keys::vk_from_name("w").unwrap(), keys::vk_from_name("a").unwrap());
        let b = batches(&refs);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1], (1.25, vec![(w, false), (a, true)]));
        assert_eq!(b[2], (2.0, vec![(a, false)]));
    }

    #[test]
    fn a_walk_is_split_at_its_stops() {
        let evs =
            [key(0.0, "key_down", "w"), key(1.0, "key_up", "w"), key(2.0, "key_down", "a"), key(2.5, "key_up", "a")];
        let steps = batches(&evs.iter().collect::<Vec<_>>());
        let stop = |t: f64| Stop { t, map: String::new() };
        assert_eq!(ways(steps.clone(), &[]), std::slice::from_ref(&steps));
        assert_eq!(ways(steps.clone(), &[stop(1.5)]), [steps[..2].to_vec(), steps[2..].to_vec()]);
        // Nothing comes after a stop at the end, or between two.
        assert_eq!(
            ways(steps.clone(), &[stop(1.5), stop(1.6), stop(3.0)]),
            [steps[..2].to_vec(), vec![], steps[2..].to_vec(), vec![]]
        );
        assert_eq!(length(&steps[2..]), 0.5);
        assert_eq!(length(&[]), 0.0);
    }

    #[test]
    fn the_keys_are_up_at_every_stop() {
        for (name, json) in BUNDLED {
            let p: PathFile = serde_json::from_str(json).unwrap();
            let events: Vec<&PathEvent> = p.events.iter().collect();
            for (i, way) in ways(batches(&events), &p.stops).iter().enumerate() {
                let mut down = HashSet::new();
                for (vk, press) in way.iter().flat_map(|(_, keys)| keys) {
                    assert!(if *press { down.insert(*vk) } else { down.remove(vk) }, "{name}, way {}", i + 1);
                }
                assert!(down.is_empty(), "{name}, way {}", i + 1);
            }
            for (i, stop) in p.stops.iter().enumerate() {
                assert!(Map::decode(&stop.map).is_some(), "{name}, stop {}", i + 1);
            }
        }
    }

    #[test]
    fn aura_mismatch_needs_both_sides_known() {
        assert_eq!(aura_mismatch("stella", None, Some("Memory")), None);
        assert_eq!(aura_mismatch("stella", Some(NO_AURA), None), None);
        assert_eq!(aura_mismatch("stella", Some(NO_AURA), Some(NO_AURA)), None);
        assert_eq!(aura_mismatch("stella", Some("Memory"), Some("Memory")), None);
        let Some(Mismatch::Other(msg)) = aura_mismatch("stella", Some(NO_AURA), Some("Memory")) else { panic!() };
        assert!(msg.contains("'stella' was recorded with no aura equipped, but \"Memory\" is equipped now"), "{msg}");
        // The macro unequips auras before a walk, so this is nothing to warn about.
        let Some(Mismatch::Unequipped(msg)) = aura_mismatch("stella", Some("Memory"), Some(NO_AURA)) else { panic!() };
        assert!(msg.contains("'stella' was recorded with \"Memory\" equipped"), "{msg}");
    }

    #[test]
    fn path_names_stay_in_their_folder() {
        for bad in
            ["", "  ", r"..\x", "../x", "a:b", "a/b", "what?", "nul", "COM1", "aux.old", ".hidden", "end.", " a", "a\n"]
        {
            assert!(name_problem(bad).is_some(), "{bad:?}");
            assert!(file_for(bad).is_err() && load(bad).is_none(), "{bad:?}");
        }
        for good in ["quest_board", "Jake 2", "to the grail (new)", "común", "v1.2", "null", "com", "company"] {
            assert_eq!(name_problem(good), None, "{good:?}");
            assert_eq!(file_for(good).unwrap().parent(), Some(paths_dir().as_path()));
        }
        // What the macro comes with and uses.
        assert!(BUNDLED.iter().all(|(n, _)| name_problem(n).is_none()));
        assert!(crate::config::PATH_SLOTS.iter().all(|(slot, _)| name_problem(slot).is_none()));
    }

    #[test]
    fn recorded_aura_round_trip() {
        let old: PathFile = serde_json::from_str(r#"{"events":[]}"#).unwrap();
        assert_eq!(old.recorded_aura, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("recorded_aura"));
        let p = PathFile { recorded_aura: Some(NO_AURA.into()), ..Default::default() };
        let back: PathFile = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.recorded_aura.as_deref(), Some(NO_AURA));
    }

    #[test]
    fn quest_board_turn_reaches_existing_configs() {
        let cfg: crate::config::PathsConfig = serde_json::from_str(r#"{"speed_multiplier":1.0}"#).unwrap();
        assert_eq!(cfg.camera_turn_px.get("quest_board"), Some(&crate::config::QUEST_BOARD_DEFAULT_TURN_PX));
        assert_eq!(cfg.camera_turn_px.get("fishing_spot"), None);
    }

    #[test]
    fn noteab_schema_compatible() {
        let json = r#"{"created":"x","screen":[1920,1080],"events":[{"t":0.28,"type":"mouse_down","button":"left","x":836,"y":707},{"t":1.04,"type":"key_down","key":"s"}]}"#;
        let p: PathFile = serde_json::from_str(json).unwrap();
        assert_eq!(p.events.len(), 2);
        assert_eq!(p.events[1].key.as_deref(), Some("s"));
    }
}
