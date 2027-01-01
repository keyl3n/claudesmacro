//! Persistent statistics (`data/stats.json`).

pub mod cleanup;
pub mod stats;
pub mod summary;

pub use stats::{Counters, HistoryEntry, Stats};
