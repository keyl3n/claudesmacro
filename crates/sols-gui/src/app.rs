//! Main window: top status bar, section list, settings area, save bar.

use std::time::Duration;

use egui::Ui;
use sols_core::automation::RunState;
use sols_core::config::Config;
use sols_core::engine::{Engine, SharedState};
use sols_core::util::fmt_duration;

use crate::tabs;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Status,
    General,
    Webhook,
    Biomes,
    Merchants,
    Auras,
    Items,
    Limbo,
    Fishing,
    Quests,
    Crafting,
    Relaunch,
    Paths,
    Calibration,
    Stats,
    Logs,
    About,
}

const SECTIONS: &[(&str, &[(Section, &str)])] = &[
    ("", &[(Section::Status, "Status")]),
    (
        "Notifications",
        &[
            (Section::Webhook, "Webhook"),
            (Section::Biomes, "Biomes"),
            (Section::Merchants, "Merchants"),
            (Section::Auras, "Auras"),
        ],
    ),
    (
        "Automation",
        &[
            (Section::General, "General"),
            (Section::Items, "Items"),
            (Section::Limbo, "Limbo"),
            (Section::Fishing, "Fishing"),
            (Section::Quests, "Quests"),
            (Section::Crafting, "Crafting"),
            (Section::Relaunch, "Relaunch"),
        ],
    ),
    ("Setup", &[(Section::Calibration, "Calibration"), (Section::Paths, "Paths")]),
    ("Info", &[(Section::Stats, "Stats"), (Section::Logs, "Logs"), (Section::About, "About")]),
];

pub struct App {
    pub engine: Engine,
    pub draft: Config,
    pub section: Section,
    pub warnings: Vec<String>,
    // Per-section scratch state.
    pub new_path_name: String,
    pub import_path: String,
    pub import_name: String,
    pub replay_path: String,
    pub log_filter: String,
    pub stats_lifetime: bool,
    pub test_item: String,
    pub test_amount: u32,
    pub preset: String,
    pub new_asset_id: String,
    pub new_asset_merchant: String,
}

impl App {
    pub fn new(engine: Engine) -> Self {
        let draft = (*engine.config()).clone();
        // Dev aid: CLAUDESMACRO_SECTION=calibration opens that page first.
        let section = std::env::var("CLAUDESMACRO_SECTION")
            .ok()
            .and_then(|want| {
                SECTIONS
                    .iter()
                    .flat_map(|(_, items)| items.iter())
                    .find(|(_, label)| label.eq_ignore_ascii_case(want.trim()))
                    .map(|(s, _)| *s)
            })
            .unwrap_or(Section::Status);
        Self {
            engine,
            draft,
            section,
            warnings: Vec::new(),
            new_path_name: String::new(),
            import_path: String::new(),
            import_name: String::new(),
            replay_path: String::new(),
            log_filter: String::new(),
            stats_lifetime: false,
            test_item: "Lucky Potion".into(),
            test_amount: 1,
            preset: sols_core::config::calibration::DEFAULT_PRESET.to_string(),
            new_asset_id: String::new(),
            new_asset_merchant: "Mari".into(),
        }
    }

    /// Whether the draft differs from the saved config (calibration is managed live).
    fn dirty(&self) -> bool {
        let live = self.engine.config();
        let mut d = self.draft.clone();
        d.calibration = live.calibration.clone();
        d != *live
    }

    fn save(&mut self) {
        match self.engine.apply_config(self.draft.clone()) {
            Ok(w) => self.warnings = w,
            Err(e) => self.warnings = vec![format!("Saving failed: {e:#}")],
        }
        self.draft = (*self.engine.config()).clone();
    }

    fn top_bar(&mut self, ui: &mut Ui, st: &SharedState) {
        let rs = self.engine.run_state();
        let hk = self.engine.config().hotkeys.clone();
        ui.horizontal(|ui| {
            let start_label =
                if rs == RunState::Paused { format!("Resume ({})", hk.start) } else { format!("Start ({})", hk.start) };
            if ui.add_enabled(rs != RunState::Running, egui::Button::new(start_label)).clicked() {
                if self.dirty() {
                    self.save();
                }
                self.engine.start_macro();
            }
            let pause_label =
                if rs == RunState::Paused { format!("Resume ({})", hk.pause) } else { format!("Pause ({})", hk.pause) };
            if ui.add_enabled(rs != RunState::Stopped, egui::Button::new(pause_label)).clicked() {
                self.engine.toggle_pause();
            }
            if ui.add_enabled(rs != RunState::Stopped, egui::Button::new(format!("Stop ({})", hk.stop))).clicked() {
                self.engine.stop_macro();
            }
            ui.separator();
            ui.strong(rs.label());
            if let Some(t) = st.started_at {
                ui.label(fmt_duration(t.elapsed().as_secs()));
            }
            ui.separator();
            match &st.biome {
                Some((b, since)) => {
                    let secs = (chrono::Utc::now() - *since).num_seconds().max(0) as u64;
                    ui.label(format!("Biome: {b} ({})", fmt_duration(secs)));
                }
                None => {
                    ui.label("Biome: -");
                }
            }
            ui.separator();
            let roblox = match st.roblox_pid {
                Some(_) => st.session.label(),
                None => "Roblox not running",
            };
            ui.label(roblox);
            if st.in_limbo {
                ui.label("| In Limbo");
            }
        });
        ui.horizontal(|ui| {
            match &st.current_task {
                Some(t) => ui.label(format!("Task: {t}")),
                None => ui.weak("Task: idle"),
            };
            if !st.detail.is_empty() {
                ui.weak(format!("- {}", st.detail));
            }
            if let Some(r) = &st.recording {
                ui.strong(format!("RECORDING '{r}'"));
            }
        });
    }

    fn nav(&mut self, ui: &mut Ui) {
        for (group, items) in SECTIONS {
            if !group.is_empty() {
                ui.add_space(6.0);
                ui.weak(*group);
            }
            for (sec, label) in *items {
                if ui.selectable_label(self.section == *sec, *label).clicked() {
                    self.section = *sec;
                }
            }
        }
    }

    fn bottom_bar(&mut self, ui: &mut Ui, st: &SharedState) {
        ui.horizontal(|ui| {
            let dirty = self.dirty();
            if ui.add_enabled(dirty, egui::Button::new("Save settings")).clicked() {
                self.save();
            }
            if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                self.draft = (*self.engine.config()).clone();
                self.warnings.clear();
            }
            if dirty {
                ui.weak("Unsaved changes");
            }
            ui.separator();
            if let Some(n) = &st.notice {
                ui.label(n);
            }
        });
        for w in &self.warnings {
            ui.label(format!("Warning: {w}"));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        let st = self.engine.state();
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(3.0);
            self.top_bar(ui, &st);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(3.0);
            self.bottom_bar(ui, &st);
            ui.add_space(2.0);
        });
        egui::Panel::left("nav").resizable(false).exact_size(140.0).show(ui, |ui| {
            self.nav(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.section {
                Section::Status => tabs::status::ui(self, ui, &st),
                Section::General => tabs::automation::general(self, ui),
                Section::Webhook => tabs::notify::webhook(self, ui),
                Section::Biomes => tabs::notify::biomes(self, ui),
                Section::Merchants => tabs::notify::merchants(self, ui, &st),
                Section::Auras => tabs::notify::auras(self, ui),
                Section::Items => tabs::automation::items(self, ui),
                Section::Limbo => tabs::automation::limbo(self, ui),
                Section::Fishing => tabs::automation::fishing(self, ui),
                Section::Quests => tabs::automation::quests(self, ui, &st),
                Section::Crafting => tabs::automation::crafting(self, ui),
                Section::Relaunch => tabs::automation::relaunch(self, ui, &st),
                Section::Paths => tabs::tools::paths(self, ui),
                Section::Calibration => tabs::tools::calibration(self, ui, &st),
                Section::Stats => tabs::tools::stats(self, ui),
                Section::Logs => tabs::tools::logs(self, ui),
                Section::About => tabs::tools::about(self, ui),
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
    }
}
