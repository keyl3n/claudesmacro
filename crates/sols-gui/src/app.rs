//! Main window: top status bar, section list, settings area, save bar.

use std::sync::Arc;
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
    Bot,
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
            (Section::Bot, "Discord bot"),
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
    /// The saved config the draft was last synced with (see [`App::sync_draft`]).
    base: Arc<Config>,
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
    /// The bot token is shown in plain text on the Discord bot page.
    pub show_token: bool,
    /// The "Show changes" window is open.
    pub show_changes: bool,
    /// Which view the "Show changes" window uses (Settings or Config file).
    pub changes_view: crate::diff::View,
    /// Biome whose "items" window is open (Items page).
    pub biome_window: Option<String>,
    /// Biome picked in the Items page's "Add biome" list.
    pub new_biome: String,
    /// A wiki aura download that hasn't finished yet.
    pub aura_fetch: Option<std::sync::mpsc::Receiver<Result<Vec<sols_core::data::auras::AuraChange>, String>>>,
    /// A finished aura download waiting for approval.
    pub aura_review: Option<tabs::notify::AuraReview>,
    /// The "unsaved changes, exit anyway?" dialog is open.
    confirm_exit: bool,
    /// The user confirmed exiting; let the next close request through.
    allow_close: bool,
}

impl App {
    pub fn new(engine: Engine) -> Self {
        let base = engine.config();
        let draft = (*base).clone();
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
            base,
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
            show_token: false,
            show_changes: false,
            changes_view: Default::default(),
            biome_window: None,
            new_biome: String::new(),
            aura_fetch: None,
            aura_review: None,
            confirm_exit: false,
            allow_close: false,
        }
    }

    /// Whether the draft differs from the saved config (calibration is managed live).
    fn dirty(&self) -> bool {
        let live = self.engine.config();
        let mut d = self.draft.clone();
        d.calibration = live.calibration.clone();
        d != *live
    }

    /// Settings can change behind the GUI's back (Discord `/settings set`, calibration picks). Pull
    /// those changes into the draft so they are neither lost on Save nor shown as unsaved edits.
    fn sync_draft(&mut self) {
        let live = self.engine.config();
        if Arc::ptr_eq(&live, &self.base) {
            return;
        }
        let base = std::mem::replace(&mut self.base, live.clone());
        self.draft = if self.draft == *base {
            (*live).clone()
        } else {
            sols_core::config::settings::rebase(&self.draft, &base, &live)
        };
    }

    /// Save the draft; false when writing the settings failed.
    fn save(&mut self) -> bool {
        let ok = match self.engine.apply_config(self.draft.clone()) {
            Ok(w) => {
                self.warnings = w;
                true
            }
            Err(e) => {
                self.warnings = vec![format!("Saving failed: {e:#}")];
                false
            }
        };
        if ok {
            self.base = self.engine.config();
            self.draft = (*self.base).clone();
        }
        ok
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
            let changes_label = if dirty {
                format!("Show changes ({})", crate::diff::change_count(&self.engine.config(), &self.draft))
            } else {
                "Show changes".to_string()
            };
            if ui
                .add_enabled(dirty, egui::Button::new(changes_label).selected(self.show_changes && dirty))
                .on_hover_text("Saved settings on the left, unsaved ones on the right")
                .clicked()
            {
                self.show_changes = !self.show_changes;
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

    fn changes_window(&mut self, ctx: &egui::Context) {
        if !self.show_changes {
            return;
        }
        let live = self.engine.config();
        let mut open = true;
        let goto = egui::Window::new("Unsaved changes")
            .open(&mut open)
            .collapsible(false)
            .default_size([900.0, 520.0])
            .show(ctx, |ui| crate::diff::show(ui, &mut self.changes_view, &live, &self.draft))
            .and_then(|r| r.inner.flatten());
        if let Some(section) = goto {
            self.section = section;
        }
        self.show_changes = open;
    }

    /// Closing the window with unsaved settings asks first.
    fn exit_guard(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_exit = true;
        }
        if !self.confirm_exit {
            return;
        }
        #[derive(PartialEq)]
        enum Choice {
            Save,
            Discard,
            Review,
            Cancel,
        }
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm_exit")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading("Unsaved changes");
            ui.label("You have unsaved changes. Are you sure you want to exit?");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save and exit").clicked() {
                    choice = Some(Choice::Save);
                }
                if ui.button("Exit without saving").clicked() {
                    choice = Some(Choice::Discard);
                }
                if ui.button("Show changes").clicked() {
                    choice = Some(Choice::Review);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(Choice::Cancel);
        }
        let Some(choice) = choice else { return };
        self.confirm_exit = false;
        let exit = match choice {
            // A failed save keeps the window open; the error shows in the bottom bar.
            Choice::Save => self.save(),
            Choice::Discard => true,
            Choice::Review => {
                self.show_changes = true;
                false
            }
            Choice::Cancel => false,
        };
        if exit {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        self.sync_draft();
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
                Section::Bot => tabs::notify::bot(self, ui, &st),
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
        let ctx = ui.ctx().clone();
        tabs::automation::biome_items_window(self, &ctx);
        tabs::notify::aura_update_window(self, &ctx);
        self.changes_window(&ctx);
        self.exit_guard(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
    }
}
