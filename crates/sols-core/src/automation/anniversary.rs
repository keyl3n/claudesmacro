//! Keeps rules from using a second "???" potion ([`Anniversary`]) while one is active. They're rare and work for a
//! day or a week, much longer than the time between two rules that name one.
//!
//! What the macro used is kept in `data/anniversary_potions.json`, so a restart doesn't use another one. A potion
//! you used yourself isn't in it.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::data::anniversary::Anniversary;
use crate::util::{atomic_write, data_dir, load_saved};

const FILE: &str = "anniversary_potions.json";

/// Until when each potion works, by its name in the macro.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Used {
    until: BTreeMap<String, DateTime<Utc>>,
}

impl Used {
    /// The potion that is active, and how long it still works. Any of them is in the way of any other.
    fn active(&self, now: DateTime<Utc>) -> Option<(Anniversary, Duration)> {
        Anniversary::ALL
            .into_iter()
            .filter_map(|p| Some((p, *self.until.get(p.name())? - now)))
            .filter(|(_, left)| *left > Duration::zero())
            .max_by_key(|(_, left)| *left)
    }

    fn add(&mut self, potion: Anniversary, amount: u32, now: DateTime<Utc>) {
        let time = Duration::seconds(potion.lasts().as_secs() as i64 * i64::from(amount.max(1)));
        let until = self.until.entry(potion.name().to_string()).or_insert(now);
        *until = (*until).max(now) + time;
    }
}

fn load() -> Used {
    load_saved(&data_dir().join(FILE)).or_default()
}

/// Why a rule shouldn't use `item` now. `None` for every other item.
pub fn objection(item: &str) -> Option<String> {
    Anniversary::from_name(item)?;
    let (active, left) = load().active(Utc::now())?;
    Some(format!("{} is still active for {}", active.name(), time_left(left)))
}

/// "5 h 20 min", "6 days"
fn time_left(left: Duration) -> String {
    match left.num_hours() {
        h @ 48.. => format!("{} days", h / 24),
        h @ 1.. => format!("{h} h {} min", left.num_minutes() % 60),
        _ => format!("{} min", left.num_minutes().max(1)),
    }
}

/// `amount` of `potion` were used just now.
pub fn record(potion: Anniversary, amount: u32) {
    let mut used = load();
    used.add(potion, amount, Utc::now());
    if let Ok(json) = serde_json::to_string_pretty(&used)
        && let Err(e) = atomic_write(&data_dir().join(FILE), json.as_bytes())
    {
        tracing::warn!("saving that {} was used failed: {e}", potion.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_at_a_time() {
        let now = Utc::now();
        let mut used = Used::default();
        assert_eq!(used.active(now), None);
        used.add(Anniversary::Third, 1, now);
        assert_eq!(used.active(now), Some((Anniversary::Third, Duration::days(1))));
        assert_eq!(used.active(now + Duration::hours(25)), None);
        // Two at once work twice as long, and one more adds to what's left.
        used.add(Anniversary::Third, 2, now + Duration::hours(25));
        used.add(Anniversary::Third, 1, now + Duration::hours(26));
        assert_eq!(used.active(now + Duration::hours(26)).unwrap().1, Duration::hours(71));
        used.add(Anniversary::First, 1, now);
        assert_eq!(used.active(now).unwrap().0, Anniversary::First);
    }

    #[test]
    fn the_time_left_in_words() {
        assert_eq!(time_left(Duration::seconds(20)), "1 min");
        assert_eq!(time_left(Duration::minutes(320)), "5 h 20 min");
        assert_eq!(time_left(Duration::hours(167)), "6 days");
    }

    #[test]
    fn other_items_are_never_held_back() {
        assert_eq!(objection("Heavenly Potion"), None);
    }
}
