//! Persistent statistics (`data/stats.json`).

pub mod stats;
pub mod summary;

pub use stats::{Counters, HistoryEntry, Stats};
