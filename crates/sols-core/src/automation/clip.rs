//! When to press the recorder's hotkey after a rare roll. Only the actor thread presses it (see
//! [`Shared::press_due_clip`](crate::engine::Shared)).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::platform::keys::KeyCombo;

/// How long pressing the hotkey takes, from the first key down to the last one up.
pub const PRESS: Duration = Duration::from_millis(160);

/// Rolls this close together share a clip.
const SHARED: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Clips {
    /// When to press the hotkey, in order.
    due: VecDeque<Instant>,
    /// What's left of a hotkey that's being pressed: when to send which keys.
    steps: VecDeque<(Instant, Vec<(u16, bool)>)>,
}

/// What to do now.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// In the middle of pressing: the next keys are due after this.
    Wait(Duration),
    Send {
        keys: Vec<(u16, bool)>,
        done: bool,
    },
    NotAKey,
}

impl Clips {
    /// Press the hotkey at `at`. A roll soon after another one doesn't take away the earlier one's clip.
    pub fn add(&mut self, at: Instant) {
        if self.due.back().is_some_and(|last| at.saturating_duration_since(*last) < SHARED) {
            self.due.pop_back();
        }
        self.due.push_back(at);
    }

    /// Is the hotkey due, or being pressed?
    pub fn is_due(&self, now: Instant) -> bool {
        !self.steps.is_empty() || self.due.front().is_some_and(|at| *at <= now)
    }

    pub fn next(&mut self, now: Instant, hotkey: &str) -> Next {
        if self.steps.is_empty() {
            if !self.is_due(now) {
                return Next::Nothing;
            }
            self.due.pop_front();
            let Some(combo) = KeyCombo::parse(hotkey) else { return Next::NotAKey };
            let modifiers = |down| combo.modifiers.iter().map(move |vk| (*vk, down)).collect::<Vec<_>>();
            let after = |ms| now + Duration::from_millis(ms);
            self.steps.extend([
                (now, modifiers(true)),
                (after(40), vec![(combo.key, true)]),
                (after(120), vec![(combo.key, false)]),
                (now + PRESS, modifiers(false)),
            ]);
        }
        match self.steps.front() {
            Some((at, _)) if *at > now => Next::Wait(*at - now),
            Some(_) => {
                let keys = self.steps.pop_front().map(|(_, keys)| keys).unwrap_or_default();
                Next::Send { keys, done: self.steps.is_empty() }
            }
            None => Next::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hotkey_is_pressed_step_by_step() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut clips = Clips::default();
        clips.add(at(10_000));
        assert_eq!(clips.next(at(9_999), "Alt+F10"), Next::Nothing);
        let mut sent = Vec::new();
        let mut now = 10_000;
        loop {
            match clips.next(at(now), "Alt+F10") {
                Next::Send { keys, done } => {
                    sent.push((now, keys));
                    if done {
                        break;
                    }
                }
                Next::Wait(d) => now += d.as_millis() as u64,
                other => panic!("{other:?}"),
            }
        }
        let combo = KeyCombo::parse("Alt+F10").unwrap();
        let (alt, f10) = (combo.modifiers[0], combo.key);
        assert_eq!(
            sent,
            [
                (10_000, vec![(alt, true)]),
                (10_040, vec![(f10, true)]),
                (10_120, vec![(f10, false)]),
                (10_160, vec![(alt, false)]),
            ]
        );
        assert_eq!(clips.next(at(now), "Alt+F10"), Next::Nothing);
    }

    #[test]
    fn a_second_roll_keeps_the_first_ones_clip() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut clips = Clips::default();
        clips.add(at(10));
        clips.add(at(16));
        // This one is so close that both are in one clip.
        clips.add(at(18));
        assert_eq!(clips.due, [at(10), at(18)]);
        assert!(!clips.is_due(at(9)) && clips.is_due(at(10)));
        assert_eq!(clips.next(at(10), "nonsense"), Next::NotAKey);
        assert!(!clips.is_due(at(17)) && clips.is_due(at(18)));
    }
}
