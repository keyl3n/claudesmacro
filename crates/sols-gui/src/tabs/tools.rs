use egui::Ui;
use sols_core::automation::{TaskKind, paths};
use sols_core::config::calibration::{self, CalKind};
use sols_core::config::{PATH_SLOTS, PathStart, path_start};
use sols_core::engine::{LogLevel, SharedState};
use sols_core::tracking::Counters;
use sols_core::util::{fmt_duration, group_thousands};

use crate::app::App;
use crate::tutorial::{self, Spot};
use crate::widgets::{ask_first, help, section_title};

pub fn paths(app: &mut App, ui: &mut Ui) {
    section_title(ui, "Paths");
    help(
        ui,
        "A path is a recording of the keys you press on the way to a place. The macro presses them again with the same \
         timing. Before every walk it takes off your aura, resets your character \
         and aligns the camera. It does the same before a recording, so stand still until the status says \
         RECORDING, then walk and press the stop hotkey.",
    );
    help(
        ui,
        "Paths with the status \"default\" come with the macro and were made at VIP speed. Two don't start at the \
         spawn: the one to Eden starts where you arrive in Limbo, and \"Captain Flarg -> fishing spot\" starts where \
         you stand, so play \"Spawn -> Captain Flarg\" before it.",
    );
    ui.horizontal(|ui| {
        ui.label("Playback speed multiplier");
        ui.add(egui::DragValue::new(&mut app.draft.paths.speed_multiplier).range(0.25..=4.0).speed(0.01));
        help(
            ui,
            "(1.0 = as recorded, more = keys are held longer. Without VIP, VIP paths are stretched by themselves.)",
        );
    });
    help(
        ui,
        "Camera turn spins the camera around your character after the alignment, for walks that need to face \
         another way (the Quest Board can only be opened facing the other way). It is saved into the recording, so \
         change it before recording. About 360 px = half a turn at Roblox camera sensitivity 1; use Test to check \
         (it resets your character and turns the camera without recording).",
    );
    ui.checkbox(&mut app.draft.paths.record_from_above, "Record from above");
    help(
        ui,
        "For long walks and walks with jumps. The camera looks straight down while you record, and the macro remembers \
         every place where you stand still for a second. When it walks, it stops there, corrects its position and repeats \
         a jump that failed. Not inside caves or buildings, where the ceiling is in the way.",
    );
    let top = tutorial::top(ui);
    egui::Grid::new("path_slots").num_columns(7).striped(true).show(ui, |ui| {
        ui.weak("Slot");
        ui.weak("File");
        ui.weak("Status");
        ui.weak("Camera turn (px)");
        ui.weak("");
        ui.weak("");
        ui.weak("");
        ui.end_row();
        for (slot, desc) in PATH_SLOTS {
            let file = app.draft.paths.slots.entry(slot.to_string()).or_insert_with(|| slot.to_string());
            ui.label(*desc).on_hover_text(*slot);
            // Claim the width first: a Grid column never grows past last frame's width otherwise.
            ui.scope(|ui| {
                ui.set_min_width(120.0);
                ui.add(egui::TextEdit::singleline(file).desired_width(120.0));
            });
            let status = match paths::load(file) {
                Some(p) if paths::is_bundled_default(file) => format!("default ({:.1}s)", p.duration_s()),
                Some(p) if p.camera_turn_px != 0 => {
                    format!("recorded ({:.1}s, turned {} px)", p.duration_s(), p.camera_turn_px)
                }
                Some(p) => format!("recorded ({:.1}s)", p.duration_s()),
                None => "missing".into(),
            };
            match paths::name_problem(file) {
                Some(why) => ui.label("can't be a file name").on_hover_text(why),
                None => ui.label(status),
            };
            // Only non-zero turns are stored, so just looking at the page never changes the config.
            let turns = &mut app.draft.paths.camera_turn_px;
            let mut turn = turns.get(*slot).copied().unwrap_or(0);
            ui.add(egui::DragValue::new(&mut turn).range(-2000..=2000).speed(1.0));
            if turn == 0 {
                turns.remove(*slot);
            } else {
                turns.insert(slot.to_string(), turn);
            }
            if ui.button("Test").on_hover_text("Reset + camera alignment + this turn, without recording").clicked() {
                app.engine.run_now(TaskKind::TestCamera { turn_px: turn });
            }
            if ui.button("Record").clicked() {
                app.engine.run_now(TaskKind::RecordPath {
                    name: file.clone(),
                    camera_turn_px: turn,
                    from_above: app.draft.paths.record_from_above,
                    start: path_start(slot),
                });
            }
            if ui.button("Play").clicked() {
                app.engine.run_now(TaskKind::PlayPath { name: slot.to_string() });
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Stop recording").clicked() {
            app.engine.stop_recording();
        }
        help(ui, &format!("or press {} in game", app.engine.config().hotkeys.record_stop));
    });
    tutorial::mark(ui, Spot::PathTable, top);

    let top = tutorial::top(ui);
    section_title(ui, "Saved paths");
    let saved = paths::list();
    if saved.is_empty() {
        ui.weak("No recorded paths yet.");
    }
    let mut delete = None;
    for name in &saved {
        ui.horizontal(|ui| {
            let path = paths::load(name);
            let with_aura = path.as_ref().is_some_and(|p| p.recorded_aura.as_deref().is_some_and(|a| a != paths::NO_AURA));
            let info = path.map(|p| {
                let aura = match p.recorded_aura.as_deref() {
                    Some(paths::NO_AURA) => ", no aura".to_string(),
                    Some(a) => format!(", aura \"{a}\""),
                    None => String::new(),
                };
                let stops = if p.stops.is_empty() { String::new() } else { format!(", from above with {} stops", p.stops.len()) };
                format!("{} events, {:.1}s, {}{aura}{stops}", p.events.len(), p.duration_s(), p.created)
            });
            ui.label(format!("{name}  ({})", info.unwrap_or_default()));
            if with_aura
                && ui
                    .small_button("Works without an aura")
                    .on_hover_text(
                        "The macro unequips your aura before a walk. Press this if the walk arrives anyway, and the log \
                         stops mentioning the aura it was recorded with.",
                    )
                    .clicked()
                && let Err(e) = paths::works_without_aura(name)
            {
                app.warnings = vec![format!("{e:#}")];
            }
            let question = "It can't be brought back.";
            if ask_first(ui, &mut app.asking, &format!("path {name}"), "Delete", question) {
                delete = Some(name.clone());
            }
        });
    }
    if let Some(n) = delete {
        let _ = paths::delete(&n);
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.new_path_name).desired_width(140.0).hint_text("new path name"));
        let name = app.new_path_name.trim();
        let problem = paths::name_problem(name);
        if ui.add_enabled(problem.is_none(), egui::Button::new("Record new")).clicked() {
            app.engine.run_now(TaskKind::RecordPath {
                name: name.to_string(),
                camera_turn_px: 0,
                from_above: app.draft.paths.record_from_above,
                start: PathStart::Spawn,
            });
        }
        if let Some(why) = problem.filter(|_| !name.is_empty()) {
            ui.weak(format!("The name doesn't work: {why}."));
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.import_path)
                .desired_width(300.0)
                .hint_text("path to an EndSol/Noteab .json"),
        );
        ui.add(egui::TextEdit::singleline(&mut app.import_name).desired_width(120.0).hint_text("save as"));
        if ui.button("Import").clicked() && !app.import_name.trim().is_empty() {
            match paths::import(std::path::Path::new(app.import_path.trim().trim_matches('"')), app.import_name.trim())
            {
                Ok(p) => app.warnings = vec![format!("Imported '{}' ({} events)", p.name, p.events.len())],
                Err(e) => app.warnings = vec![format!("Import failed: {e:#}")],
            }
        }
    });
    tutorial::mark(ui, Spot::SavedPaths, top);
}

pub fn calibration(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let live = app.engine.config();
    let cal = &live.calibration;
    let top = tutorial::top(ui);
    section_title(ui, "Calibration");
    help(
        ui,
        "Where the game's buttons and texts are in the Roblox window. Moving the window is fine, another size isn't. \
         Test: shows you the place with the mouse. Pick: point at the right spot in Roblox and press the pick hotkey \
         (areas: top left corner, then bottom right). OCR: shows what the macro reads there. Changes are saved right \
         away.",
    );
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("preset").width(260.0).selected_text(app.preset.as_str()).show_ui(ui, |ui| {
            for p in calibration::PRESETS {
                ui.selectable_value(&mut app.preset, p.name.to_string(), p.name);
            }
        });
        if ui.button("Apply preset to the Roblox window").clicked() {
            match app.engine.apply_preset(&app.preset) {
                Ok(n) => app.warnings = vec![format!("Applied {n} preset entries.")],
                Err(e) => app.warnings = vec![e],
            }
        }
    });
    if !cal.preset.is_empty() {
        help(ui, &format!("Last preset: {}", cal.preset));
    }
    tutorial::mark(ui, Spot::Preset, top);
    if let Some(p) = &st.pick {
        ui.horizontal(|ui| {
            ui.strong(format!("Picking '{}' - press {} in Roblox", calibration::label(&p.key), live.hotkeys.pick));
            if ui.button("Cancel").clicked() {
                app.engine.cancel_pick();
            }
        });
    }
    let top = tutorial::top(ui);
    for group in calibration::groups() {
        let keys: Vec<_> = calibration::KEYS.iter().filter(|k| k.group == group).collect();
        let set = keys.iter().filter(|k| cal.is_set(k.key)).count();
        // Stable id: the "(set/total)" count in the title changes when a pick finishes, and a
        // title-derived id would forget the open/closed state and collapse the section.
        egui::CollapsingHeader::new(format!("{group} ({set}/{})", keys.len()))
            .id_salt(("cal_group", group))
            .default_open(group == "General")
            .show(ui, |ui| {
                egui::Grid::new(("cal", group)).num_columns(3).striped(true).show(ui, |ui| {
                    for k in keys {
                        ui.label(k.label).on_hover_text(k.key);
                        ui.weak(cal.describe(k.key));
                        ui.horizontal(|ui| {
                            if ui.small_button("Pick").clicked() {
                                app.engine.begin_pick(k.key);
                            }
                            if ui.add_enabled(cal.is_set(k.key), egui::Button::new("Test").small()).clicked() {
                                app.engine.run_now(TaskKind::TestPoint { key: k.key.to_string() });
                            }
                            if k.kind == CalKind::Region
                                && ui.add_enabled(cal.is_set(k.key), egui::Button::new("OCR").small()).clicked()
                            {
                                app.engine.run_now(TaskKind::OcrTest { key: k.key.to_string() });
                            }
                            if ui.add_enabled(cal.is_set(k.key), egui::Button::new("Clear").small()).clicked() {
                                let _ = app.engine.clear_calibration(k.key);
                            }
                        });
                        ui.end_row();
                    }
                });
            });
    }
    tutorial::mark(ui, Spot::Positions, top);
}

fn counters_grid(ui: &mut Ui, c: &Counters) {
    egui::Grid::new("counters").num_columns(2).striped(true).show(ui, |ui| {
        let rows = c.totals();
        for (k, v) in rows {
            ui.label(k);
            ui.label(group_thousands(v));
            ui.end_row();
        }
        ui.label("Uptime");
        ui.label(fmt_duration(c.uptime_s));
        ui.end_row();
    });
}

fn map_list(ui: &mut Ui, title: &str, map: &std::collections::BTreeMap<String, u64>) {
    if map.is_empty() {
        return;
    }
    ui.collapsing(title, |ui| {
        let mut v: Vec<_> = map.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        for (k, n) in v {
            ui.label(format!("{k}: {n}"));
        }
    });
}

pub fn stats(app: &mut App, ui: &mut Ui) {
    let stats = app.engine.stats();
    section_title(ui, "Stats");
    ui.horizontal(|ui| {
        ui.radio_value(&mut app.stats_lifetime, false, "This session");
        ui.radio_value(&mut app.stats_lifetime, true, "Lifetime");
    });
    let c = if app.stats_lifetime { &stats.lifetime } else { &stats.session };
    counters_grid(ui, c);
    map_list(ui, "Biomes", &c.biomes);
    map_list(ui, "Merchants", &c.merchants);
    map_list(ui, "Auras", &c.auras_by_name);
    map_list(ui, "Items used", &c.items_used);
    map_list(ui, "Bought from Captain Flarg", &c.fishing_shop_bought);
    map_list(ui, "Bought from Fischl", &c.fischl_bought);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let question = "Every counter and the history are cleared for good.";
        if ask_first(ui, &mut app.asking, "stats", "Reset lifetime stats", question) {
            app.engine.reset_stats();
        }
    });
}

pub fn logs(app: &mut App, ui: &mut Ui) {
    let top = tutorial::top(ui);
    section_title(ui, "Logs");
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.log_filter).desired_width(200.0).hint_text("filter"));
        if ui.button("Copy").clicked() {
            let text: Vec<String> = app
                .engine
                .shared()
                .log_lines()
                .iter()
                .map(|l| format!("{} {}", l.at.format("%H:%M:%S"), l.text))
                .collect();
            ui.ctx().copy_text(text.join("\n"));
        }
        if ui.button("Clear").clicked() {
            app.engine.shared().clear_log();
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.replay_path)
                .desired_width(360.0)
                .hint_text("Roblox log file to replay"),
        );
        if ui.button("Latest").clicked()
            && let Some(p) = sols_core::roblox::logs::find_latest_log(&sols_core::roblox::logs::logs_dir())
        {
            app.replay_path = p.display().to_string();
        }
        if ui.button("Replay").clicked() && !app.replay_path.trim().is_empty() {
            app.engine.replay(app.replay_path.trim().trim_matches('"').into());
        }
    });
    help(ui, "Replay runs a log file through the detectors (no webhooks) to check what would be detected.");
    tutorial::mark(ui, Spot::Logs, top);
    ui.separator();
    let filter = app.log_filter.to_lowercase();
    let lines = app.engine.shared().log_lines();
    egui::ScrollArea::vertical().id_salt("log_scroll").stick_to_bottom(true).auto_shrink([false, false]).show(
        ui,
        |ui| {
            for l in lines.iter().filter(|l| filter.is_empty() || l.text.to_lowercase().contains(&filter)) {
                let prefix = match l.level {
                    LogLevel::Info => "",
                    LogLevel::Warn => "WARN ",
                    LogLevel::Error => "ERROR ",
                };
                ui.monospace(format!("{} {prefix}{}", l.at.format("%H:%M:%S"), l.text));
            }
        },
    );
}

pub fn about(_app: &mut App, ui: &mut Ui) {
    section_title(ui, "About");
    ui.heading("Credits");
    ui.label("Claude - Programming");
    ui.label("keyl3n - Ideas, vibe coder");
    ui.label("Bigmancozmo - Goons");
    ui.label("Lilac - Goatedness");
    ui.separator();
    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
}
