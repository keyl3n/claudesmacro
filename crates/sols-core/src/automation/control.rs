//! Run state + cancellation shared by every thread.
//!
//! - `epoch` is bumped on Stop and before a forced relaunch: any task started under an older epoch
//!   aborts at its next checkpoint.
//! - `pending` holds the highest queued task priority; preemptible tasks yield to higher ones.
//! - `pause_count` lets path playback notice that a pause happened mid-walk.
//! - The condvar wakes sleepers on any change (stop/pause/resume/new task).

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Stopped,
    Running,
    Paused,
}

impl RunState {
    pub fn label(self) -> &'static str {
        match self {
            RunState::Stopped => "Stopped",
            RunState::Running => "Running",
            RunState::Paused => "Paused",
        }
    }
}

pub struct Control {
    state: AtomicU8,
    epoch: AtomicU64,
    pending: AtomicU8,
    pause_count: AtomicU64,
    lock: Mutex<()>,
    cv: Condvar,
}

impl Default for Control {
    fn default() -> Self {
        Self::new()
    }
}

impl Control {
    pub fn new() -> Self {
        Self {
            state: AtomicU8::new(0),
            epoch: AtomicU64::new(1),
            pending: AtomicU8::new(0),
            pause_count: AtomicU64::new(0),
            lock: Mutex::new(()),
            cv: Condvar::new(),
        }
    }

    pub fn state(&self) -> RunState {
        match self.state.load(Ordering::SeqCst) {
            1 => RunState::Running,
            2 => RunState::Paused,
            _ => RunState::Stopped,
        }
    }

    pub fn set_state(&self, s: RunState) {
        let v = match s {
            RunState::Stopped => 0,
            RunState::Running => 1,
            RunState::Paused => 2,
        };
        let old = self.state.swap(v, Ordering::SeqCst);
        if s == RunState::Paused && old != 2 {
            self.pause_count.fetch_add(1, Ordering::SeqCst);
        }
        self.notify();
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn bump_epoch(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.notify();
    }

    pub fn pending(&self) -> u8 {
        self.pending.load(Ordering::SeqCst)
    }

    pub fn raise_pending(&self, prio: u8) {
        self.pending.fetch_max(prio, Ordering::SeqCst);
        self.notify();
    }

    pub fn set_pending(&self, prio: u8) {
        self.pending.store(prio, Ordering::SeqCst);
    }

    pub fn pause_count(&self) -> u64 {
        self.pause_count.load(Ordering::SeqCst)
    }

    /// Sleep up to `d`, waking early on any state change or new task.
    pub fn sleep(&self, d: Duration) {
        let mut g = self.lock.lock();
        let _ = self.cv.wait_for(&mut g, d);
    }

    pub fn notify(&self) {
        let _g = self.lock.lock();
        self.cv.notify_all();
    }
}
