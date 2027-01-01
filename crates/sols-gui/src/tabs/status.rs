use egui::Ui;
use sols_core::automation::TaskKind;
use sols_core::automation::actions::{RUN_ACTIONS, run_action};
use sols_core::engine::SharedState;

use crate::app::App;
use crate::tutorial::{self, Spot};
use crate::widgets::section_title;

/// What the "Run now" buttons here and in the menu do.
pub fn run_now_actions() -> impl Iterator<Item = (&'static str, TaskKind)> {
    // The Quests page has the button for closing the board.
    let shown = RUN_ACTIONS.iter().filter(|(id, _)| *id != "close_quest_board");
    shown.filter_map(|(id, label)| Some((*label, run_action(id, "the GUI")?)))
}

/// What's wrong with the places the preset filled in, if something is.
fn calibration_notice(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let config = app.engine.config();
    let cal = &config.calibration;
    let small = cal.filled_in_small();
    if !small && !cal.unchecked && st.preset_waits.is_none() {
        return;
    }
    section_title(ui, "Calibration");
    let wrapped = |ui: &mut Ui, text: &str| ui.add(egui::Label::new(text).wrap());
    if let Some(why) = st.preset_waits {
        wrapped(ui, &format!("The macro doesn't know where the game's buttons are yet. {why}"));
    } else if small {
        wrapped(
            ui,
            "Many places are at the very edge of the Roblox window, so clicks will miss. The preset was probably filled \
             in while the window was small. Maximize Roblox, then fill it in again. This also replaces places you \
             picked yourself.",
        );
        if ui.button("Fill in the preset again").clicked() {
            app.warnings = vec![match app.engine.apply_preset(&cal.preset) {
                Ok(n) => format!("Applied {n} preset entries."),
                Err(e) => e,
            }];
        }
    } else {
        wrapped(
            ui,
            "The built-in places were measured on a 1920x1080 monitor, and your Roblox window has another size. Check \
             them on the Calibration page with the Test buttons, and pick the ones that are off.",
        );
        if ui.button("They're right").clicked()
            && let Err(e) = app.engine.places_checked()
        {
            app.warnings = vec![e.to_string()];
        }
    }
}

pub fn ui(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let top = tutorial::top(ui);
    section_title(ui, "Status");
    egui::Grid::new("status_grid").num_columns(2).striped(true).show(ui, |ui| {
        ui.label("Roblox");
        ui.label(match st.roblox_pid {
            Some(pid) => format!("running (pid {pid}), {}", st.session.label()),
            None => "not running".into(),
        });
        ui.end_row();
        ui.label("Biome");
        ui.label(st.biome.as_ref().map(|(b, _)| b.clone()).unwrap_or_else(|| "-".into()));
        ui.end_row();
        ui.label("Equipped aura");
        ui.label(match (&st.aura, st.aura_known) {
            (_, false) => "unknown".to_string(),
            (None, true) => "none".to_string(),
            (Some(id), true) => sols_core::data::auras::db()
                .lookup(id)
                .map(|i| i.name.clone())
                .unwrap_or_else(|| sols_core::data::auras::pretty_id(id)),
        });
        ui.end_row();
        ui.label("Server");
        ui.label(st.job_id.clone().unwrap_or_else(|| "-".into()));
        ui.end_row();
        ui.label("Last merchant");
        ui.label(
            st.last_merchant
                .as_ref()
                .map(|(m, t)| format!("{m} at {}", t.format("%H:%M:%S")))
                .unwrap_or_else(|| "-".into()),
        );
        ui.end_row();
        ui.label("Dimension");
        ui.label(if st.in_limbo { "in Limbo" } else { "on Sol's Island" });
        ui.end_row();
        ui.label("Log file");
        ui.label(
            st.log_file
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "not found yet".into()),
        );
        ui.end_row();
        ui.label("OCR");
        ui.label(match &st.ocr_ok {
            Some(Ok(())) => "ready (en-US)".to_string(),
            Some(Err(e)) => e.clone(),
            None => "checking...".into(),
        });
        ui.end_row();
    });
    tutorial::mark(ui, Spot::StatusTable, top);

    let steps = app.engine.setup_steps();
    if !steps.is_empty() {
        section_title(ui, "Needed before the macro works");
        for step in &steps {
            ui.add(egui::Label::new(&step.text).wrap());
            if let Some(action) = step.action
                && ui.button(action.label()).clicked()
            {
                app.engine.run_setup(action);
            }
            ui.add_space(4.0);
        }
    }

    calibration_notice(app, ui, st);

    let hk_errors = app.engine.hotkey_errors();
    if !hk_errors.is_empty() || !st.fflag_warnings.is_empty() || !st.broken_files.is_empty() {
        section_title(ui, "Warnings");
        for e in st.broken_files.iter().chain(hk_errors.iter()).chain(st.fflag_warnings.iter()) {
            ui.add(egui::Label::new(e).wrap());
        }
    }

    let top = tutorial::top(ui);
    section_title(ui, "Run now");
    ui.horizontal_wrapped(|ui| {
        for (label, kind) in run_now_actions() {
            if ui.button(label).clicked() {
                app.engine.run_now(kind);
            }
        }
    });
    crate::widgets::help(ui, "Run-now actions work even while the macro is stopped. Press Stop to cancel one.");
    tutorial::mark(ui, Spot::RunNow, top);

    if !st.active_quests.is_empty() {
        section_title(
            ui,
            &format!("Accepted quests ({}/{})", st.active_quests.len(), sols_core::automation::quest_board::MAX_ACTIVE),
        );
        let now = sols_core::util::unix_now();
        for q in &st.active_quests {
            let left = (q.accepted_at + sols_core::automation::quest_board::QUEST_EXPIRE_S - now).max(0) as u64;
            ui.label(format!(
                "{} ({}){} - dismissed in {} if not done",
                q.name,
                q.type_id,
                q.biome.as_ref().map(|b| format!(" - {b}")).unwrap_or_default(),
                sols_core::util::fmt_duration(left)
            ));
        }
    }

    section_title(ui, "Recent events");
    let stats = app.engine.stats();
    if stats.history.is_empty() {
        ui.weak("Nothing yet.");
    }
    for h in stats.history.iter().take(20) {
        let t = chrono::DateTime::from_timestamp(h.at, 0)
            .map(|d| d.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
            .unwrap_or_default();
        ui.label(format!("{t}  {}", h.text));
    }
}
