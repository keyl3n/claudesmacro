//! Actions at a set time (the Schedule page): when each one is next, and which are due.

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use serde::{Deserialize, Serialize};

use crate::config::{ScheduleConfig, ScheduledAction, ScheduledWhat};
use crate::util::{atomic_write, data_dir};

use super::TaskKind;
use super::actions::{action_name, run_action};

/// The days in [`ScheduledAction::days`].
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "8:05" or "08:05".
pub fn parse_time(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()
}

/// "2026-12-26"
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

/// What keeps an action from ever running, to follow "action 3 ...".
pub fn problem(a: &ScheduledAction) -> Option<String> {
    if parse_time(&a.time).is_none() {
        return Some(format!("has the time '{}', which is not HH:MM", a.time));
    }
    if !a.date.is_empty() && parse_date(&a.date).is_none() {
        return Some(format!("has the date '{}', which is not YYYY-MM-DD", a.date));
    }
    if a.date.is_empty() && !DAYS.iter().any(|d| on_day(a, d)) {
        return Some("has no day ticked".into());
    }
    match a.what {
        ScheduledWhat::UseItem if a.item.trim().is_empty() => Some("has no item to use".into()),
        ScheduledWhat::RunTask if action_name(&a.task).is_none() => Some("has no task to run".into()),
        _ => None,
    }
}

fn on_day(a: &ScheduledAction, day: &str) -> bool {
    a.days.iter().any(|d| d.trim().eq_ignore_ascii_case(day))
}

fn runs_on(a: &ScheduledAction, date: NaiveDate) -> bool {
    // A blank date isn't the same as none: somebody emptied the field, and doesn't want it every week.
    match a.date.as_str() {
        "" => on_day(a, DAYS[date.weekday().days_since(Weekday::Mon) as usize]),
        only => parse_date(only) == Some(date),
    }
}

/// A clock time in time zone `tz`. One that the switch to summer time skips is taken an hour later, and
/// one that comes twice the first time.
fn at<Tz: TimeZone>(tz: &Tz, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
    let later = || tz.from_local_datetime(&(wall + chrono::Duration::hours(1))).earliest();
    tz.from_local_datetime(&wall).earliest().or_else(later).map(|t| t.with_timezone(&Utc))
}

fn next_in<Tz: TimeZone>(a: &ScheduledAction, tz: &Tz, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let time = parse_time(&a.time)?;
    let today = after.with_timezone(tz).date_naive();
    let on = |date: NaiveDate| {
        runs_on(a, date).then(|| at(tz, date.and_time(time))).flatten().filter(|moment| *moment > after)
    };
    match parse_date(&a.date) {
        Some(date) => on(date),
        None if !a.date.is_empty() => None,
        None => (0..=7).filter_map(|n| today.checked_add_days(Days::new(n))).find_map(on),
    }
}

/// When the action runs for the first time after `after`.
pub fn next_after(a: &ScheduledAction, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if a.utc { next_in(a, &Utc, after) } else { next_in(a, &Local, after) }
}

/// The task an action starts.
pub fn task_of(a: &ScheduledAction) -> Option<TaskKind> {
    match a.what {
        ScheduledWhat::UseItem => {
            let item = a.item.trim();
            (!item.is_empty()).then(|| TaskKind::UseItem { item: item.to_string(), amount: a.amount.max(1) })
        }
        ScheduledWhat::RunTask => run_action(&a.task, "the schedule"),
    }
}

/// Up to when the schedule has been worked off, so that nothing runs twice, also across a restart
/// (`data/schedule.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// Unix seconds.
    done_until: i64,
}

impl Progress {
    fn path() -> std::path::PathBuf {
        data_dir().join("schedule.json")
    }

    pub fn load() -> Progress {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string(self)
            && let Err(e) = atomic_write(&Self::path(), json.as_bytes())
        {
            tracing::warn!("saving the schedule's progress failed: {e}");
        }
    }

    /// The tasks whose time has come since the last call, in the order of the list. Times longer ago
    /// than the setting allows are left out.
    pub fn due(&mut self, cfg: &ScheduleConfig, now: DateTime<Utc>) -> Vec<TaskKind> {
        let tasks = self.due_at(cfg, now);
        if !tasks.is_empty() {
            self.save();
        }
        tasks
    }

    fn due_at(&mut self, cfg: &ScheduleConfig, now: DateTime<Utc>) -> Vec<TaskKind> {
        let oldest = now.timestamp() - i64::from(cfg.late_min.max(1)) * 60;
        // A clock that was set back leaves the last check in the future.
        let from = if self.done_until > now.timestamp() { oldest } else { self.done_until.max(oldest) };
        self.done_until = now.timestamp();
        let Some(from) = DateTime::from_timestamp(from, 0) else { return Vec::new() };
        if !cfg.enabled {
            return Vec::new();
        }
        let due = |a: &&ScheduledAction| a.enabled && next_after(a, from).is_some_and(|t| t <= now);
        cfg.actions.iter().filter(due).filter_map(task_of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> DateTime<Utc> {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap().and_utc()
    }

    fn potion(days: &[&str], time: &str) -> ScheduledAction {
        ScheduledAction {
            days: days.iter().map(|d| d.to_string()).collect(),
            time: time.into(),
            utc: true,
            item: "Heavenly Potion".into(),
            ..Default::default()
        }
    }

    #[test]
    fn next_time() {
        // 2026-12-22 is a Tuesday; updates come out on Saturdays at 08:00 UTC.
        let sat = potion(&["Sat"], "08:10");
        let now = utc("2026-12-22 04:00:00");
        assert_eq!(next_after(&sat, now), Some(utc("2026-12-26 08:10:00")));
        // Right at its time it's the next week's turn.
        assert_eq!(next_after(&sat, utc("2026-12-26 08:10:00")), Some(utc("2027-01-02 08:10:00")));
        let daily = ScheduledAction { utc: true, time: "4:05".into(), ..Default::default() };
        assert_eq!(next_after(&daily, now), Some(utc("2026-12-22 04:05:00")));
        let once = ScheduledAction { date: "2027-01-09".into(), ..potion(&[], "08:10") };
        assert_eq!(next_after(&once, now), Some(utc("2027-01-09 08:10:00")));
        assert_eq!(next_after(&once, utc("2027-01-09 08:10:00")), None);
        assert_eq!(next_after(&potion(&[], "08:10"), now), None);
        assert_eq!(next_after(&potion(&["Sat"], "25:00"), now), None);
    }

    #[test]
    fn next_time_on_the_pcs_clock() {
        let est = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        // 20:00 on Friday in New York is already Saturday in UTC.
        let fri = potion(&["Fri"], "20:00");
        assert_eq!(next_in(&fri, &est, utc("2026-12-22 04:00:00")), Some(utc("2026-12-26 01:00:00")));
    }

    #[test]
    fn each_time_counts_once() {
        let cfg = ScheduleConfig { actions: vec![potion(&["Sat"], "08:10")], ..Default::default() };
        let heavenly = vec![TaskKind::UseItem { item: "Heavenly Potion".into(), amount: 1 }];
        let mut p = Progress { done_until: utc("2026-12-26 08:09:59").timestamp() };
        assert_eq!(p.due_at(&cfg, utc("2026-12-26 08:10:01")), heavenly);
        assert!(p.due_at(&cfg, utc("2026-12-26 08:10:02")).is_empty());
        // Restarted: what was done is known.
        let mut again = p.clone();
        assert!(again.due_at(&cfg, utc("2026-12-26 08:12:00")).is_empty());
        // Started a little late, and too late.
        assert_eq!(Progress::default().due_at(&cfg, utc("2026-12-26 08:19:00")), heavenly);
        assert!(Progress::default().due_at(&cfg, utc("2026-12-26 08:21:00")).is_empty());
        // The clock was set back after the last check.
        let mut p = Progress { done_until: utc("2026-12-27 00:00:00").timestamp() };
        assert_eq!(p.due_at(&cfg, utc("2026-12-26 08:10:30")), heavenly);
        // An action added after its time waits for the next one.
        let mut p = Progress { done_until: utc("2026-12-26 08:12:00").timestamp() };
        assert!(p.due_at(&cfg, utc("2026-12-26 08:12:01")).is_empty());
    }

    #[test]
    fn switched_off() {
        let mut cfg = ScheduleConfig { actions: vec![potion(&["Sat"], "08:10")], ..Default::default() };
        let now = utc("2026-12-26 08:10:01");
        cfg.actions[0].enabled = false;
        assert!(Progress::default().due_at(&cfg, now).is_empty());
        cfg.actions[0].enabled = true;
        cfg.enabled = false;
        assert!(Progress::default().due_at(&cfg, now).is_empty());
    }

    #[test]
    fn problems() {
        assert_eq!(problem(&potion(&["Sat"], "08:10")), None);
        assert!(problem(&potion(&["Sat"], "8 am")).unwrap().contains("HH:MM"));
        assert!(problem(&potion(&["Someday"], "08:10")).unwrap().contains("no day"));
        assert!(problem(&ScheduledAction::default()).unwrap().contains("no item"));
        let bad_date = ScheduledAction { date: "26.12.2026".into(), ..potion(&[], "08:10") };
        assert!(problem(&bad_date).unwrap().contains("YYYY-MM-DD"));
        let blank = ScheduledAction { date: " ".into(), ..potion(&["Sat"], "08:10") };
        assert!(problem(&blank).unwrap().contains("YYYY-MM-DD"));
        assert_eq!(next_after(&blank, utc("2026-12-22 04:00:00")), None);
        let task = ScheduledAction { what: ScheduledWhat::RunTask, ..Default::default() };
        assert_eq!(problem(&task), None);
        assert_eq!(task_of(&task), Some(TaskKind::Crafting));
        assert!(problem(&ScheduledAction { task: "dance".into(), ..task }).unwrap().contains("no task"));
    }
}
