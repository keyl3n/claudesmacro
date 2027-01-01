//! The Memory Match, Christmas and Schedule pages.

use std::time::{Duration, Instant};

use chrono::{Datelike, Local, Utc};
use egui::Ui;
use sols_core::automation::actions::{RUN_ACTIONS, action_name};
use sols_core::automation::{TaskKind, memory_match, schedule};
use sols_core::config::{ScheduledAction, ScheduledWhat};

use crate::app::App;
use crate::tutorial::{self, Spot};
use crate::widgets::{drag_list, help, item_field, section_title};

/// The rewards' pictures, read from their folder again every few seconds.
#[derive(Default)]
pub struct RewardPictures {
    read_at: Option<Instant>,
    shown: Vec<(String, egui::TextureHandle)>,
}

impl RewardPictures {
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.read_at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.shown = memory_match::rewards()
            .into_iter()
            .map(|r| {
                // A picture never changes under the same name, so it's only uploaded once.
                let known = self.shown.iter().find(|(name, _)| *name == r.name).map(|(_, t)| t.clone());
                let texture = known.unwrap_or_else(|| {
                    let (size, rgba) = r.picture();
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                    ctx.load_texture(&r.name, image, egui::TextureOptions::LINEAR)
                });
                (r.name, texture)
            })
            .collect();
    }
}

pub fn memory_match(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.memory_match;
    let top = tutorial::top(ui);
    section_title(ui, "Memory Match");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Play whenever it's open (every 12 hours)");
        if ui.button("Run now").on_hover_text("Uses the saved settings").clicked() {
            app.engine.run_now(TaskKind::MemoryMatch);
        }
    });
    match memory_match::opens_in() {
        Some(left) => ui.label(format!("Opens again in {}", time_left(left.as_secs() as i64))),
        None => ui.label("Open now, as far as the macro knows"),
    };
    help(
        ui,
        "Walks to the stand, turns the cards and remembers all of them. You have 10 chances to find the 10 pairs, and \
         each pair pays its reward right away. While a game is on, other tasks wait for up to two minutes. The walk is \
         built in (recorded with VIP); if it doesn't end at the stand, record 'Spawn -> Memory Match stand' on the \
         Paths page.",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.webhook_result, "Post the result to the webhook");
        ui.checkbox(&mut c.screenshot, "with a picture of the board");
    });
    ui.add_space(6.0);
    ui.strong("Rewards to skip");
    app.rewards.refresh(ui.ctx());
    if app.rewards.shown.is_empty() {
        ui.weak(
            "None seen yet. The game shows all cards when it ends, and the macro keeps their pictures for this list.",
        );
    } else {
        help(
            ui,
            "Ticked rewards aren't paired on purpose, which leaves more chances for the others. Two cards the macro \
             hasn't seen can still turn out to be such a pair.",
        );
        ui.horizontal_wrapped(|ui| {
            for (name, texture) in &app.rewards.shown {
                ui.group(|ui| {
                    ui.vertical(|ui| {
                        ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(66.0, 71.0)));
                        let mut skip = c.skip.contains(name);
                        if ui.checkbox(&mut skip, "Skip").changed() {
                            c.skip.retain(|s| s != name);
                            if skip {
                                c.skip.push(name.clone());
                            }
                        }
                    });
                });
            }
        });
    }
    tutorial::mark(ui, Spot::MemoryMatch, top);
}

pub fn christmas(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.roulette;
    let top = tutorial::top(ui);
    section_title(ui, "Christmas Roulette");
    help(
        ui,
        "Only while the Christmas event is on. Snowflakes come in by themselves when it snows, and much faster in an \
         Aurora. The wheel takes 500 of them for a spin and gives gift boxes, candy, Pole Light Catalysts, gear and \
         auras.",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Spin the wheel every");
        ui.add(egui::DragValue::new(&mut c.every_min).range(5.0..=1440.0).suffix(" min"));
        if ui.button("Run now").on_hover_text("Uses the saved settings").clicked() {
            app.engine.run_now(TaskKind::Roulette);
        }
    });
    ui.horizontal(|ui| {
        let mut limited = c.max_spins > 0;
        if ui.checkbox(&mut limited, "At most").changed() {
            c.max_spins = if limited { 3 } else { 0 };
        }
        ui.add_enabled(limited, egui::DragValue::new(&mut c.max_spins).range(u32::from(limited)..=100));
        ui.label("spins per visit");
    });
    help(
        ui,
        "Without a limit, the macro spins until the Snowflakes are used up. Set one or leave this off if you save them \
         for something else, like Pole Light Packages.",
    );
    ui.checkbox(&mut c.webhook_result, "Post what was won to the webhook");
    help(
        ui,
        "The walk is built in (recorded with VIP); if it doesn't end at the wheel, record 'Spawn -> Christmas Roulette' \
         on the Paths page. The wheel is left of the Memory Match stand.",
    );
    tutorial::mark(ui, Spot::Christmas, top);
    ui.add_space(6.0);
    help(
        ui,
        "During the event the island is snowy whenever there's no other biome, so Snowy starts again after every biome. \
         If that's too many messages, untick Snowy on the Biomes page. Items you set for Snowy are used each time too.",
    );
}

/// "4d 3h", "3h 20m", "5m"
fn time_left(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// "Saturday, Dec 26, 03:10 (in 4d 3h)" on this PC's clock, or what's wrong with the action.
fn next_run(a: &ScheduledAction) -> Result<String, String> {
    if let Some(problem) = schedule::problem(a) {
        return Err(format!("This action {problem}."));
    }
    let now = Utc::now();
    let Some(next) = schedule::next_after(a, now) else {
        return Err("That time is over.".into());
    };
    let local = next.with_timezone(&Local);
    let year = if local.year() == Local::now().year() { "" } else { " %Y" };
    let left = time_left((next - now).num_seconds());
    Ok(format!("Next: {} (in {left})", local.format(&format!("%A, %b %-d{year}, %H:%M"))))
}

pub fn schedule(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.schedule;
    let top = tutorial::top(ui);
    section_title(ui, "Schedule");
    ui.checkbox(&mut c.enabled, "Run the actions below at their times");
    ui.horizontal(|ui| {
        ui.label("Still run one that is up to");
        ui.add(egui::DragValue::new(&mut c.late_min).range(1..=1440));
        ui.label("min late (the macro was stopped or closed)");
    });
    help(
        ui,
        "The macro has to be running. Actions for the same time run from top to bottom; drag the dots to change the \
         order. An action waits for a walk or a game that is going on.",
    );
    ui.add_space(4.0);
    if c.actions.is_empty() {
        ui.weak("No actions yet.");
    }
    let mut remove = None;
    drag_list(ui, "scheduled_actions", &mut c.actions, |ui, i, a| {
        ui.group(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut a.enabled, "");
                    what(ui, i, a);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
                when(ui, i, a);
                match next_run(a) {
                    Ok(text) => ui.weak(text),
                    Err(text) => ui.colored_label(ui.visuals().warn_fg_color, text),
                };
            });
        });
    });
    if let Some(i) = remove {
        c.actions.remove(i);
    }
    ui.horizontal(|ui| {
        if ui.button("Add action").clicked() {
            c.actions.push(ScheduledAction::default());
        }
        if ui.button("Add item for the Saturday event").on_hover_text("Saturdays at 08:10 UTC").clicked() {
            c.actions.push(ScheduledAction {
                days: vec!["Sat".into()],
                time: "08:10".into(),
                utc: true,
                ..Default::default()
            });
        }
    });
    help(
        ui,
        "The game usually updates on Saturdays at 08:00 UTC, and the admin event starts about 10 minutes later. Check the \
         game's announcements, because the time can change.",
    );
    tutorial::mark(ui, Spot::Schedule, top);
}

/// What the action does.
fn what(ui: &mut Ui, i: usize, a: &mut ScheduledAction) {
    let name = |w: ScheduledWhat| if w == ScheduledWhat::UseItem { "Use item" } else { "Run" };
    egui::ComboBox::from_id_salt(("scheduled_what", i)).width(80.0).selected_text(name(a.what)).show_ui(ui, |ui| {
        for w in [ScheduledWhat::UseItem, ScheduledWhat::RunTask] {
            ui.selectable_value(&mut a.what, w, name(w));
        }
    });
    match a.what {
        ScheduledWhat::UseItem => {
            item_field(ui, &mut a.item, 200.0);
            ui.label("x");
            ui.add(egui::DragValue::new(&mut a.amount).range(1..=10000));
        }
        ScheduledWhat::RunTask => {
            let shown = action_name(&a.task).unwrap_or("Choose a task");
            egui::ComboBox::from_id_salt(("scheduled_task", i)).width(200.0).selected_text(shown).show_ui(ui, |ui| {
                for (id, label) in RUN_ACTIONS {
                    ui.selectable_value(&mut a.task, id.to_string(), *label);
                }
            });
        }
    }
}

/// The days (or the date) and the time.
fn when(ui: &mut Ui, i: usize, a: &mut ScheduledAction) {
    ui.horizontal(|ui| {
        let mut once = !a.date.is_empty();
        if ui.checkbox(&mut once, "Only once").changed() {
            a.date = if once { Local::now().format("%Y-%m-%d").to_string() } else { String::new() };
        }
        ui.weak(if once { "on" } else { "every" });
        if once {
            // Emptied while typing, it would turn into an action for every week.
            let mut date = a.date.trim().to_string();
            if ui.add(egui::TextEdit::singleline(&mut date).desired_width(90.0).hint_text("YYYY-MM-DD")).changed() {
                a.date = if date.is_empty() { " ".into() } else { date };
            }
        } else {
            for day in schedule::DAYS {
                let mut on = a.days.iter().any(|d| d == day);
                if ui.checkbox(&mut on, day).changed() {
                    a.days.retain(|d| d != day);
                    if on {
                        a.days.push(day.to_string());
                    }
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("at");
        ui.add(egui::TextEdit::singleline(&mut a.time).desired_width(50.0).hint_text("HH:MM"));
        let zone = |utc: bool| if utc { "UTC" } else { "this PC's time" };
        egui::ComboBox::from_id_salt(("scheduled_zone", i)).width(110.0).selected_text(zone(a.utc)).show_ui(ui, |ui| {
            for utc in [false, true] {
                ui.selectable_value(&mut a.utc, utc, zone(utc));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_left() {
        assert_eq!(time_left(59), "0m");
        assert_eq!(time_left(3 * 3600 + 20 * 60), "3h 20m");
        assert_eq!(time_left(4 * 86400 + 3 * 3600 + 60), "4d 3h");
    }

    #[test]
    fn next_runs() {
        let mut a = ScheduledAction { item: "Lucky Potion".into(), ..Default::default() };
        assert!(next_run(&a).unwrap().starts_with("Next: "));
        a.date = "2020-01-01".into();
        assert_eq!(next_run(&a), Err("That time is over.".into()));
        a.time = "noon".into();
        assert!(next_run(&a).unwrap_err().contains("HH:MM"));
    }
}
