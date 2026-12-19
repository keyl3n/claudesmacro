//! In-game automation: the action context, shared UI flows, paths, and one module per feature.
//! Only the engine's actor thread runs these (it is the only thread that sends input).

pub mod aura_storage;
pub mod auto_roll;
pub mod control;
pub mod crafting;
pub mod ctx;
pub mod dailies;
pub mod dialogue;
pub mod fishing;
pub mod fishing_shop;
pub mod fishing_vision;
pub mod game_digits;
pub mod items;
pub mod limbo;
pub mod merchant;
pub mod merchant_ocr;
pub mod paths;
pub mod quest_board;
pub mod relaunch;
pub mod storage_upgrade;
pub mod storage_view;
pub mod tasks;
pub mod ui;

pub use control::{Control, RunState};
pub use ctx::{Abort, Ctx, Step};
pub use tasks::{TaskKind, TaskUpdate};
