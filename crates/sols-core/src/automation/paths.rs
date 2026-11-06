//! Walking paths: JSON timelines of key presses, recorded with the low-level keyboard hook and
//! replayed on the wall clock (EndSol `_replay_walk_path`). Compatible with EndSol/Noteab files
//! (`{"events":[{"t","type":"key_down|key_up|mouse_*","key"|"button","x","y"}]}`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::platform::{input, keys};

use super::ctx::{Abort, Ctx, Step, fail};
use super::ui;

const BUNDLED: &[(&str, &str)] = &[
    ("fishing_sell", include_str!("../../../../assets/paths/fishing_sell.json")),
    ("fishing_return", include_str!("../../../../assets/paths/fishing_return.json")),
    ("fishing_spot", include_str!("../../../../assets/paths/fishing_spot.json")),
];

/// Keys a path may press (others in a recording are ignored on playback).
const ALLOWED: &[&str] = &["w", "a", "s", "d", "space", "e", "f", "shift"];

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
    pub events: Vec<PathEvent>,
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

fn file_for(name: &str) -> PathBuf {
    paths_dir().join(format!("{name}.json"))
}

/// User path from `data/paths`, else the bundled default.
pub fn load(name: &str) -> Option<PathFile> {
    if let Ok(text) = std::fs::read_to_string(file_for(name))
        && let Ok(p) = serde_json::from_str::<PathFile>(&text)
    {
        return Some(p);
    }
    BUNDLED.iter().find(|(n, _)| *n == name).and_then(|(_, json)| serde_json::from_str(json).ok())
}

pub fn exists(name: &str) -> bool {
    load(name).is_some_and(|p| !p.events.is_empty())
}

pub fn is_bundled_default(name: &str) -> bool {
    !file_for(name).exists() && BUNDLED.iter().any(|(n, _)| *n == name)
}

pub fn save(p: &PathFile) -> Result<()> {
    let json = serde_json::to_string_pretty(p)?;
    crate::util::atomic_write(&file_for(&p.name), json.as_bytes()).context("saving path")
}

pub fn delete(name: &str) -> Result<()> {
    std::fs::remove_file(file_for(name)).context("deleting path")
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
    let file = ctx.cfg.paths.slots.get(slot).cloned().unwrap_or_else(|| slot.to_string());
    let Some(path) = load(&file) else {
        return fail(format!("no path recorded for '{slot}' (Paths tab)"));
    };
    play(ctx, &path)
}

/// Replay key events on the wall clock. A pause in the middle aborts the walk (position unknown).
pub fn play(ctx: &mut Ctx, path: &PathFile) -> Step {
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
    if events.is_empty() {
        return fail(format!("path '{}' has no key events", path.name));
    }
    ui::turn_camera(ctx, path.camera_turn_px)?;
    ctx.status(format!("Walking path '{}' ({:.1}s)", path.name, path.duration_s() * mult));
    ctx.focus()?;
    let pauses_before = ctx.shared.control.pause_count();
    let base = events[0].t;
    let start = Instant::now();
    let mut held: HashSet<u16> = HashSet::new();
    let result = ctx.critical(|ctx| {
        for ev in &events {
            let due = start + Duration::from_secs_f64(((ev.t - base) * mult).max(0.0));
            loop {
                ctx.checkpoint()?;
                if ctx.shared.control.pause_count() != pauses_before {
                    return Err(Abort::Failed("paused during a walk; position unknown".into()));
                }
                let now = Instant::now();
                if now >= due {
                    break;
                }
                std::thread::sleep((due - now).min(Duration::from_millis(15)));
            }
            let Some(vk) = ev.key.as_deref().and_then(keys::vk_from_name) else { continue };
            if ev.kind == "key_down" {
                if held.insert(vk) {
                    input::key_down(vk);
                }
            } else {
                input::key_up(vk);
                held.remove(&vk);
            }
        }
        Ok(())
    });
    for vk in held {
        input::key_up(vk);
    }
    ctx.moved = true;
    result
}

/// Record a path: prelude (so recordings start from the same spot/camera) and the optional camera
/// turn, then capture physical key presses until the record-stop hotkey (F8) or Stop.
pub fn record(ctx: &mut Ctx, name: &str, camera_turn_px: i32) -> Step {
    use std::sync::atomic::Ordering;
    ctx.require_in_game()?;
    ui::prelude(ctx)?;
    ui::turn_camera(ctx, camera_turn_px)?;
    let shared = ctx.shared.clone();
    shared.record_stop.store(false, Ordering::SeqCst);
    shared.listener.set_recording(true);
    shared.state.write().recording = Some(name.to_string());
    ctx.status(format!("RECORDING '{name}': walk now, press {} to finish", ctx.cfg.hotkeys.record_stop));
    shared.notice(format!("Recording '{name}': walk the route in Roblox, then press {}.", ctx.cfg.hotkeys.record_stop));
    let mut events: Vec<PathEvent> = Vec::new();
    let mut first_ms: Option<u32> = None;
    let mut down: HashSet<u16> = HashSet::new();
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
            let t0 = *first_ms.get_or_insert(k.time_ms);
            events.push(PathEvent {
                t: k.time_ms.wrapping_sub(t0) as f64 / 1000.0,
                kind: if k.down { "key_down".into() } else { "key_up".into() },
                key: Some(name),
                button: None,
                x: None,
                y: None,
            });
        }
        if shared.record_stop.swap(false, Ordering::SeqCst) {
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
        events,
    };
    save(&p).map_err(|e| Abort::Failed(e.to_string()))?;
    let msg = format!("Saved path '{name}' ({} events, {:.1}s)", p.events.len(), p.duration_s());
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
