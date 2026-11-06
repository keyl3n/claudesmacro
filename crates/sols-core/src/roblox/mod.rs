//! Everything that talks to Roblox: logs, processes, launching, hosts-file merchant trick, FFlags.

pub mod fflags;
pub mod hosts;
pub mod interpreter;
pub mod launcher;
pub mod links;
pub mod logs;
pub mod parser;
pub mod process;
pub mod replay;

pub const ROBLOX_EXE: &str = "RobloxPlayerBeta.exe";
