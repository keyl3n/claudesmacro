//! Main window: top status bar, page list, tabs with the settings pages, save bar.

use std::sync::Arc;
use std::time::Duration;

use egui::Ui;
use sols_core::automation::RunState;
use sols_core::config::Config;
use sols_core::engine::{Engine, SharedState};
use sols_core::util::fmt_duration;

use crate::tutorial::{self, Spot, Tutorial};
use crate::windows::{self, Action, Drag, PageWindow, Tab, TabGroup, WindowId};
use crate::{menu, tabs, update};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
    MemoryMatch,
    Christmas,
    Crafting,
    Schedule,
    Relaunch,
    Paths,
    Calibration,
    Stats,
    Logs,
    About,
}

/// Every page with its name, in groups.
pub const SECTIONS: &[(&str, &[(Section, &str)])] = &[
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
            (Section::MemoryMatch, "Memory Match"),
            (Section::Christmas, "Christmas"),
            (Section::Crafting, "Crafting"),
            (Section::Schedule, "Schedule"),
            (Section::Relaunch, "Relaunch"),
        ],
    ),
    ("Setup", &[(Section::Calibration, "Calibration"), (Section::Paths, "Paths")]),
    ("Info", &[(Section::Stats, "Stats"), (Section::Logs, "Logs"), (Section::About, "About")]),
];

impl Section {
    /// The page's name in the list on the left.
    pub fn label(self) -> &'static str {
        SECTIONS.iter().flat_map(|(_, items)| items.iter()).find(|(s, _)| *s == self).map_or("", |(_, label)| label)
    }
}

/// What a button says, whether it can be pressed, and what it does.
pub type RunControl = (String, bool, fn(&mut App));

pub struct App {
    pub engine: Engine,
    pub draft: Config,
    /// The saved config the draft was last synced with (see [`App::sync_draft`]).
    base: Arc<Config>,
    /// The main window's tabs.
    pub tabs: TabGroup,
    /// Windows with tabs that were moved out of the main window.
    pub windows: Vec<PageWindow>,
    /// The window that is being drawn.
    pub here: WindowId,
    /// The tab that is being dragged.
    pub tab_drag: Option<Drag>,
    /// What was clicked in the tab bars of this frame, and in which window.
    pub tab_actions: Vec<(WindowId, Action)>,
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
    pub changes_window_in: WindowId,
    /// Which view the "Show changes" window uses (Settings or Config file).
    pub changes_view: crate::diff::View,
    /// Biome whose "items" window is open (Items page).
    pub biome_window: Option<String>,
    pub biome_window_in: WindowId,
    /// What's typed into the Items page's code box.
    pub codes: String,
    /// The Memory Match page's pictures.
    pub rewards: tabs::planned::RewardPictures,
    /// Biome picked in the Items page's "Add biome" list.
    pub new_biome: String,
    /// A wiki aura download that hasn't finished yet.
    pub aura_fetch: Option<std::sync::mpsc::Receiver<Result<Vec<sols_core::data::auras::AuraChange>, String>>>,
    /// A finished aura download waiting for approval.
    pub aura_review: Option<tabs::notify::AuraReview>,
    pub aura_window_in: WindowId,
    /// The tutorial panel, while it is open.
    pub tutorial: Option<Tutorial>,
    /// The first startup's "take the tutorial?" question is open.
    pub offer_tutorial: bool,
    /// The update check, its prompt, and an update in progress.
    pub update: update::Updater,
    /// The button that asks whether to go on (see `widgets::ask_first`).
    pub asking: Option<String>,
    /// The "unsaved changes, exit anyway?" dialog is open.
    confirm_exit: bool,
    /// The user confirmed exiting; let the next close request through.
    allow_close: bool,
    /// The app is closing and waits for the Discord bot to disconnect (popup with a spinner).
    disconnecting: bool,
}

/// What the macro is doing.
fn task_text(ui: &Ui, st: &SharedState) -> egui::text::LayoutJob {
    let (normal, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let font = egui::TextStyle::Body.resolve(ui.style());
    let part = |color| egui::TextFormat::simple(font.clone(), color);
    let mut text = egui::text::LayoutJob::default();
    if let Some(r) = &st.recording {
        text.append(&format!("RECORDING '{r}'  "), 0.0, part(ui.visuals().strong_text_color()));
    }
    match &st.current_task {
        Some(t) => text.append(&format!("Task: {t}"), 0.0, part(normal)),
        None => text.append("Task: idle", 0.0, part(weak)),
    }
    if !st.detail.is_empty() {
        text.append(&format!(" - {}", st.detail), 0.0, part(weak));
    }
    text
}

impl App {
    pub fn new(engine: Engine) -> Self {
        let base = engine.config();
        let draft = (*base).clone();
        let offer_tutorial = base.offer_tutorial;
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
        let check_updates = base.general.check_updates;
        let mut app = Self {
            engine,
            draft,
            base,
            tabs: TabGroup::new(Tab::new(section)),
            windows: Vec::new(),
            here: WindowId::Main,
            tab_drag: None,
            tab_actions: Vec::new(),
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
            changes_window_in: WindowId::Main,
            changes_view: Default::default(),
            biome_window: None,
            biome_window_in: WindowId::Main,
            codes: String::new(),
            rewards: Default::default(),
            new_biome: String::new(),
            aura_fetch: None,
            aura_review: None,
            aura_window_in: WindowId::Main,
            tutorial: None,
            offer_tutorial,
            update: Default::default(),
            asking: None,
            confirm_exit: false,
            allow_close: false,
            disconnecting: false,
        };
        if check_updates {
            update::check(&mut app, true);
        }
        app
    }

    /// Whether the draft differs from the saved config (calibration is managed live).
    pub fn dirty(&self) -> bool {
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
    pub fn save(&mut self) -> bool {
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

    /// Get the wiki's auras; the changes are shown for review in the window being drawn.
    pub fn download_auras(&mut self) {
        self.aura_fetch = Some(self.engine.fetch_aura_update());
        self.aura_window_in = self.here;
    }

    /// The Start, Pause and Stop buttons.
    pub fn run_controls(&self) -> [RunControl; 3] {
        let rs = self.engine.run_state();
        let hk = &self.engine.config().hotkeys;
        let paused = rs == RunState::Paused;
        let running = rs != RunState::Stopped;
        [
            (format!("{} ({})", if paused { "Resume" } else { "Start" }, hk.start), rs != RunState::Running, |app| {
                if app.dirty() {
                    app.save();
                }
                app.engine.start_macro();
            }),
            (format!("{} ({})", if paused { "Resume" } else { "Pause" }, hk.pause), running, |app| {
                app.engine.toggle_pause();
            }),
            (format!("Stop ({})", hk.stop), running, |app| app.engine.stop_macro()),
        ]
    }

    fn top_bar(&mut self, ui: &mut Ui, st: &SharedState) {
        let rs = self.engine.run_state();
        let row = ui.horizontal(|ui| {
            menu::button(self, ui);
            for (label, enabled, act) in self.run_controls() {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    act(self);
                }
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
            // At the end of the row, unless a narrow window has no room left there. Long texts are cut
            // off; hovering them shows all of it.
            let text = task_text(ui, st);
            let needed = ui.painter().layout_job(text.clone()).size().x.min(110.0);
            if ui.available_width() < needed + 20.0 {
                return Some(text);
            }
            ui.separator();
            ui.add(egui::Label::new(text).truncate());
            None
        });
        if let Some(text) = row.inner {
            ui.add(egui::Label::new(text).truncate());
        }
    }

    fn nav(&mut self, ui: &mut Ui) {
        for (group, items) in SECTIONS {
            if !group.is_empty() {
                ui.add_space(6.0);
                ui.weak(*group);
            }
            for (sec, label) in *items {
                let item = ui.selectable_label(self.tabs.active().section == *sec, *label);
                if item.middle_clicked() || (item.clicked() && ui.input(|i| i.modifiers.command)) {
                    self.tab_action(Action::Add(*sec));
                } else if item.clicked() {
                    self.open(*sec);
                }
                item.context_menu(|ui| {
                    if ui.button("Open in new tab").clicked() {
                        self.tab_action(Action::Add(*sec));
                    }
                    if ui.button("Open in new window").clicked() {
                        self.tab_action(Action::OpenWindow(*sec));
                    }
                });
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
            let shown = self.show_changes && self.changes_window_in == self.here;
            if ui
                .add_enabled(dirty, egui::Button::new(changes_label).selected(shown && dirty))
                .on_hover_text("Saved settings on the left, unsaved ones on the right")
                .clicked()
            {
                self.show_changes = !shown;
                self.changes_window_in = self.here;
            }
            // The Start button saves first, but the hotkey and the Discord bot start with what was saved.
            if dirty && self.engine.run_state() != RunState::Stopped {
                ui.strong("The macro doesn't use your unsaved changes yet");
            } else if dirty {
                ui.weak("Unsaved changes");
            }
            if self.here == WindowId::Main {
                tutorial::mark_rect(ui, Spot::SaveBar, ui.min_rect());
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
        if !self.show_changes || self.changes_window_in != self.here {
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
        if let Some(section) = goto
            && let Some(tabs) = self.tabs_of(self.here)
        {
            tabs.open(section);
        }
        self.show_changes = open;
    }

    /// The tabs, over the whole width of the window.
    fn tab_strip(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new().fill(windows::STRIP_FILL);
        egui::Panel::top("tabs").frame(frame).show(ui, |ui| windows::tab_bar(self, ui));
    }

    /// The current tab's page, in the space that is left.
    fn current_page(&mut self, ui: &mut Ui, st: &SharedState, sideways: bool) {
        let Some(tab) = self.tabs_of(self.here).map(|tabs| tabs.active()) else { return };
        egui::CentralPanel::default().show(ui, |ui| {
            ui.scope_builder(egui::UiBuilder::new().scope_id(tab.scope()), |ui| {
                let scroll = egui::ScrollArea::new([sideways, true]).auto_shrink([false, false]);
                scroll.show(ui, |ui| self.page(ui, tab.section, st));
            });
        });
    }

    fn page(&mut self, ui: &mut Ui, section: Section, st: &SharedState) {
        match section {
            Section::Status => tabs::status::ui(self, ui, st),
            Section::General => tabs::automation::general(self, ui),
            Section::Webhook => tabs::notify::webhook(self, ui),
            Section::Bot => tabs::notify::bot(self, ui, st),
            Section::Biomes => tabs::notify::biomes(self, ui),
            Section::Merchants => tabs::notify::merchants(self, ui, st),
            Section::Auras => tabs::notify::auras(self, ui),
            Section::Items => tabs::automation::items(self, ui),
            Section::Limbo => tabs::automation::limbo(self, ui),
            Section::Fishing => tabs::automation::fishing(self, ui),
            Section::Quests => tabs::automation::quests(self, ui, st),
            Section::MemoryMatch => tabs::planned::memory_match(self, ui),
            Section::Christmas => tabs::planned::christmas(self, ui),
            Section::Crafting => tabs::automation::crafting(self, ui),
            Section::Schedule => tabs::planned::schedule(self, ui),
            Section::Relaunch => tabs::automation::relaunch(self, ui, st),
            Section::Paths => tabs::tools::paths(self, ui),
            Section::Calibration => tabs::tools::calibration(self, ui, st),
            Section::Stats => tabs::tools::stats(self, ui),
            Section::Logs => tabs::tools::logs(self, ui),
            Section::About => tabs::tools::about(self, ui),
        }
    }

    /// The small windows inside the window being drawn. Each one belongs to the window it was opened in.
    fn small_windows(&mut self, ctx: &egui::Context) {
        tabs::automation::biome_items_window(self, ctx);
        tabs::notify::aura_update_window(self, ctx);
        self.changes_window(ctx);
    }

    /// What a separate window shows: its tabs, the page and the save bar.
    pub fn separate_window(&mut self, ui: &mut Ui, st: &SharedState) {
        self.tab_strip(ui);
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(3.0);
            self.bottom_bar(ui, st);
            ui.add_space(2.0);
        });
        self.current_page(ui, st, true);
        self.small_windows(ui.ctx());
    }

    /// Closing the window while the Discord bot is connected keeps it open, with a popup, until the
    /// bot has disconnected or the engine stops waiting for it.
    fn disconnect_before_close(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        // With unsaved settings, `exit_guard` asks first.
        if close_requested && !self.disconnecting && self.engine.bot_connected() && (self.allow_close || !self.dirty())
        {
            self.engine.begin_shutdown();
            self.disconnecting = true;
            self.allow_close = true;
        }
        if !self.disconnecting {
            return;
        }
        if self.engine.bot_disconnecting() {
            if close_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if !close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn disconnecting_popup(&self, ctx: &egui::Context) {
        if !self.disconnecting {
            return;
        }
        egui::Modal::new(egui::Id::unique("disconnecting")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Disconnecting from Discord...");
            });
        });
    }
    /// Keep the window open when it's closed with unsaved changes; [`App::exit_guard`] asks about them.
    fn catch_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // The question can't be seen in a minimized window.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.confirm_exit = true;
        }
    }

    /// Closing the window with unsaved settings asks first.
    fn exit_guard(&mut self, ctx: &egui::Context) {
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
        let (question, save, discard) = if self.update.restarting() {
            (
                "The update is installed. ClaudesMacro restarts to use it, but you have unsaved changes.",
                "Save and restart",
                "Restart without saving",
            )
        } else {
            ("You have unsaved changes. Are you sure you want to exit?", "Save and exit", "Exit without saving")
        };
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm_exit")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading("Unsaved changes");
            ui.label(question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(save).clicked() {
                    choice = Some(Choice::Save);
                }
                if ui.button(discard).clicked() {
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
                self.changes_window_in = WindowId::Main;
                false
            }
            Choice::Cancel => false,
        };
        if exit {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            update::cancel_restart(self);
        }
    }
}

impl eframe::App for App {
    /// Unlike `ui`, this also runs while the window is minimized. So closing it from the taskbar then
    /// still asks about unsaved changes, and minimizing it during the disconnect doesn't keep the app
    /// from closing.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_draft();
        self.catch_close(ctx);
        self.disconnect_before_close(ctx);
        if !self.allow_close {
            update::logic(self, ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        tutorial::begin_frame(self, ui.ctx());
        let st = self.engine.state();
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(3.0);
            self.top_bar(ui, &st);
            tutorial::mark_rect(ui, Spot::TopBar, ui.min_rect());
            ui.add_space(2.0);
        });
        self.tab_strip(ui);
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(3.0);
            self.bottom_bar(ui, &st);
            ui.add_space(2.0);
        });
        egui::Panel::left("nav").resizable(false).exact_size(140.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.nav(ui));
            tutorial::mark_rect(ui, Spot::Pages, ui.min_rect());
        });
        tutorial::panel(self, ui, &st);
        // The tutorial takes some of the width, so wide pages can also scroll sideways then.
        self.current_page(ui, &st, self.tutorial.is_some());
        // The tutorial is about the main window, so it outlines nothing in the others.
        tutorial::end_main_window(ui.ctx());
        let ctx = ui.ctx().clone();
        self.small_windows(&ctx);
        tutorial::offer(self, &ctx);
        if !self.confirm_exit && !self.disconnecting {
            update::window(self, &ctx);
        }
        self.exit_guard(&ctx);
        self.disconnecting_popup(&ctx);
        windows::show(self, &ctx, &st);
        self.do_tab_actions(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
        update::on_exit(self);
    }
}
