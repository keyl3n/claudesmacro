//! Core logic for ClaudesMacro, a single-account Sol's RNG macro.
//!
//! Layout:
//! - [`config`]: user settings (`data/config.json`) and screen calibration.
//! - [`data`]: static game knowledge (biomes, merchants, auras, quests, items).
//! - [`roblox`]: Roblox log tailing/parsing, process + launch handling, hosts helper.
//! - [`discord`]: webhook delivery, message builders and the slash-command remote-control bot.
//! - [`platform`]: operating-system glue (window focus, input, capture, OCR, hotkeys), with a backend for
//!   Windows, Linux (X11 and Wayland, for the Sober client) and macOS.
//! - [`automation`]: in-game action flows and the task scheduler.
//! - [`tracking`]: persistent statistics.
//! - [`watchdog`]: decides when Roblox has to be relaunched.
//! - [`update`]: updating the program from its GitHub releases.
//! - [`engine`]: ties everything together behind [`engine::EngineHandle`] for the GUI.

pub mod automation;
pub mod config;
pub mod data;
pub mod discord;
pub mod engine;
pub mod events;
pub mod platform;
pub mod roblox;
pub mod tracking;
pub mod update;
pub mod util;
pub mod watchdog;

pub const APP_NAME: &str = "ClaudesMacro";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
