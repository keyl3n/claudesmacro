//! In-game automation: the action context, shared UI flows, paths, and one module per feature.
//! Only the engine's actor thread runs these (it is the only thread that sends input).

pub mod actions;
pub mod anniversary;
pub mod aura_storage;
pub mod auto_roll;
pub mod chat;
pub mod clip;
pub mod control;
pub mod crafting;
pub mod ctx;
pub mod dailies;
pub mod dialogue;
pub mod eden;
pub mod fischl;
pub mod fishing;
pub mod fishing_shop;
pub mod fishing_vision;
pub mod game_digits;
pub mod items;
pub mod landmarks;
pub mod limbo;
pub mod memory_cards;
pub mod memory_match;
pub mod merchant;
pub mod merchant_ocr;
pub mod paths;
pub mod quest_board;
pub mod redeem;
pub mod relaunch;
pub mod roll_question;
pub mod roulette;
pub mod schedule;
pub mod spawn_pad;
pub mod storage_count;
pub mod storage_upgrade;
pub mod storage_view;
pub mod tasks;
pub mod ui;
pub mod workshop;

pub use control::{Control, RunState};
pub use ctx::{Abort, Ctx, Step};
pub use tasks::{TaskKind, TaskUpdate};
