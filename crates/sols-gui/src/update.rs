//! "Check for updates": the startup check, the prompt with what's new, the download and the restart.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use egui::{Ui, ViewportCommand};
use sols_core::APP_VERSION;
use sols_core::automation::RunState;
use sols_core::platform::open_web_page;
use sols_core::update::{Download, Installed, Update};

use crate::app::App;

const RELEASES_PAGE: &str = "https://github.com/keyl3n/claudesmacro/releases";

#[derive(Default)]
pub struct Updater {
    state: State,
    /// The startup check only says something when there is an update, and waits for the tutorial.
    quiet: bool,
    /// The app is closing to start the installed version.
    restart: bool,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking(Receiver<Result<Option<Update>, String>>),
    UpToDate,
    CheckFailed(String),
    Found(Update),
    Downloading(Update, Download),
    DownloadFailed(Update, String),
    /// Runs from the next start on.
    Installed(Installed),
}

impl Updater {
    /// The app is closing (or asking about unsaved changes) to restart into a new version.
    pub fn restarting(&self) -> bool {
        self.restart
    }
}

/// Look for an update. With `quiet`, only an update shows anything.
pub fn check(app: &mut App, quiet: bool) {
    app.update.state = State::Checking(app.engine.check_for_updates());
    app.update.quiet = quiet;
}

/// The menu's entry.
pub fn menu_item(app: &mut App, ui: &mut Ui) {
    if let State::Installed(new) = &app.update.state {
        let hint = format!("v{} is installed and starts when ClaudesMacro does", new.version);
        if ui.button("Restart to update").on_hover_text(hint).clicked() {
            restart(app, ui.ctx());
        }
    } else if ui
        .button("Check for updates")
        .on_hover_text(format!("See if there's a newer version than yours (v{APP_VERSION})"))
        .clicked()
    {
        check(app, false);
    }
}

/// Close the app like the window's X does (unsaved changes, Discord), then start the new version.
fn restart(app: &mut App, ctx: &egui::Context) {
    app.update.restart = true;
    ctx.send_viewport_cmd(ViewportCommand::Close);
}

/// The restart was called off at the question about unsaved changes. The new version stays installed.
pub fn cancel_restart(app: &mut App) {
    if std::mem::take(&mut app.update.restart)
        && let State::Installed(new) = &app.update.state
    {
        app.engine.shared().notice(format!(
            "v{} starts the next time you open ClaudesMacro. To use it now: menu > Restart to update",
            new.version
        ));
    }
}

/// The app has closed: let `main` start the new version if this was a restart.
pub fn on_exit(app: &mut App) {
    if app.update.restart
        && let State::Installed(new) = std::mem::take(&mut app.update.state)
    {
        *app.engine.shared().restart_with.lock() = Some(new);
    }
}

/// Collect finished checks and downloads. Not called anymore once the app is closing, so a program
/// file is never swapped while the process ends.
pub fn logic(app: &mut App, ctx: &egui::Context) {
    const STOPPED: &str = "It stopped unexpectedly";
    match &app.update.state {
        State::Checking(rx) => {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(STOPPED.to_string()),
            };
            app.update.state = match result {
                Ok(Some(update)) => State::Found(update),
                _ if app.update.quiet => State::Idle,
                Ok(None) => State::UpToDate,
                Err(e) => State::CheckFailed(e),
            };
        }
        State::Downloading(_, download) => {
            let result = match download.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return ctx.request_repaint_after(Duration::from_millis(100)),
                Err(TryRecvError::Disconnected) => Err(STOPPED.to_string()),
            };
            let installed = result.and_then(|new| new.install().map_err(|e| format!("{e:#}")));
            let State::Downloading(update, _) = std::mem::take(&mut app.update.state) else { return };
            match installed {
                Ok(new) => {
                    app.engine.shared().info(format!("Updated from v{APP_VERSION} to v{}. Restarting...", new.version));
                    app.update.state = State::Installed(new);
                    restart(app, ctx);
                }
                Err(e) => {
                    app.engine.shared().error(format!("The update couldn't be installed: {e}"));
                    app.update.state = State::DownloadFailed(update, e);
                }
            }
        }
        _ => {}
    }
}

enum Click {
    Close,
    Retry,
    Install,
    CancelDownload,
    OnStartup(bool),
}

/// The prompt, in the middle of the main window.
pub fn window(app: &mut App, ctx: &egui::Context) {
    let wait = app.update.quiet && (app.offer_tutorial || app.tutorial.is_some());
    if wait || matches!(app.update.state, State::Idle | State::Installed(_)) {
        return;
    }
    if app.update.quiet && matches!(app.update.state, State::Checking(_)) {
        return;
    }
    let running = app.engine.run_state() != RunState::Stopped;
    let dirty = app.dirty();
    let mut on_startup = app.draft.general.check_updates;
    let mut click = None;
    egui::Modal::new(egui::Id::unique("update")).show(ctx, |ui| {
        ui.set_width(460.0);
        match &app.update.state {
            State::Checking(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking for updates...");
                });
            }
            State::UpToDate => {
                ui.heading("You have the newest version");
                ui.label(format!("This is ClaudesMacro v{APP_VERSION}."));
            }
            State::CheckFailed(e) => {
                ui.heading("The update check failed");
                ui.label(format!("{e}."));
                page_link(ui, "Open the releases page", RELEASES_PAGE);
            }
            State::Found(update) | State::DownloadFailed(update, _) | State::Downloading(update, _) => {
                ui.heading("A new version is available");
                versions(ui, update);
                ui.separator();
                whats_new(ui, update);
                ui.separator();
            }
            State::Idle | State::Installed(_) => {}
        }
        match &app.update.state {
            State::Found(update) if update.file.is_none() => {
                ui.label("This release has no download for your system.");
            }
            State::Found(_) => {
                ui.label(
                    "ClaudesMacro downloads it and then restarts. Your settings, paths and stats stay as they are.",
                );
                if running {
                    ui.strong("The macro is running. It stops for the restart, and you have to start it again.");
                }
                if dirty {
                    ui.strong("You have unsaved changes. You'll be asked about them before the restart.");
                }
                if cfg!(target_os = "macos") {
                    ui.label(
                        "macOS may ask for the Screen Recording, Accessibility and Input Monitoring permissions again.",
                    );
                }
            }
            State::Downloading(update, download) => {
                let size = update.file.as_ref().map_or(0, |f| f.size).max(1);
                let done = download.progress.done();
                let mb = |bytes: u64| bytes as f64 / 1_000_000.0;
                let text = if done >= size {
                    "Installing...".to_string()
                } else {
                    format!("Downloading: {:.1} of {:.1} MB", mb(done), mb(size))
                };
                ui.label(text);
                ui.add(egui::ProgressBar::new(done as f32 / size as f32).desired_height(8.0).corner_radius(0.0));
            }
            State::DownloadFailed(_, e) => {
                ui.strong("The update didn't work. You still have your current version.");
                ui.label(format!("{e}."));
                ui.label(
                    "You can also download the new version from the release page and replace the program yourself.",
                );
            }
            _ => {}
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut button = |text: &str, does: Click| {
                if ui.button(text).clicked() {
                    click = Some(does);
                }
            };
            match &app.update.state {
                State::Checking(_) => button("Cancel", Click::Close),
                State::UpToDate => button("Close", Click::Close),
                State::CheckFailed(_) => {
                    button("Try again", Click::Retry);
                    button("Close", Click::Close);
                }
                State::Found(update) if update.file.is_none() => button("Close", Click::Close),
                State::Found(_) => {
                    button("Download and install", Click::Install);
                    button("Not now", Click::Close);
                }
                State::Downloading(..) => button("Cancel", Click::CancelDownload),
                State::DownloadFailed(..) => {
                    button("Try again", Click::Install);
                    button("Close", Click::Close);
                }
                State::Idle | State::Installed(_) => {}
            }
            if !matches!(app.update.state, State::Checking(_) | State::Downloading(..)) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.checkbox(&mut on_startup, "Check for updates on startup").changed() {
                        click = Some(Click::OnStartup(on_startup));
                    }
                });
            }
        });
    });
    match click {
        None => {}
        Some(Click::Close) => app.update.state = State::Idle,
        Some(Click::Retry) => check(app, false),
        Some(Click::Install) => {
            if let State::Found(update) | State::DownloadFailed(update, _) = std::mem::take(&mut app.update.state) {
                let download = app.engine.download_update(&update);
                app.update.quiet = false;
                app.update.state = State::Downloading(update, download);
            }
        }
        Some(Click::CancelDownload) => {
            if let State::Downloading(update, download) = std::mem::take(&mut app.update.state) {
                download.progress.cancel();
                app.update.state = State::Found(update);
            }
        }
        Some(Click::OnStartup(on)) => {
            app.draft.general.check_updates = on;
            app.engine.set_check_updates(on);
        }
    }
}

fn page_link(ui: &mut Ui, text: &str, url: &str) {
    if ui.link(egui::RichText::new(text).underline()).on_hover_text(url).clicked() {
        open_web_page(url);
    }
}

fn versions(ui: &mut Ui, update: &Update) {
    ui.add_space(4.0);
    egui::Grid::new("versions").num_columns(2).striped(false).show(ui, |ui| {
        ui.label("Your version");
        ui.label(format!("v{APP_VERSION}"));
        ui.end_row();
        ui.label("New version");
        ui.horizontal(|ui| {
            ui.strong(format!("v{}", update.version));
            if let Some(at) = update.published {
                ui.weak(format!("released {}", at.with_timezone(&chrono::Local).format("%B %-d, %Y")));
            }
        });
        ui.end_row();
    });
    page_link(ui, "Open the release page on GitHub", &update.url);
}

fn whats_new(ui: &mut Ui, update: &Update) {
    ui.label("What's new since your version");
    ui.add_space(4.0);
    // The rest of the prompt takes up to 340 points, with a long error message.
    let height = (ui.ctx().content_rect().height() - 340.0).clamp(120.0, 320.0);
    egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        for (i, news) in update.news.iter().enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            ui.strong(format!("v{}", news.version));
            if news.highlights.is_empty() {
                ui.weak("No notes for this version.");
            }
            for highlight in &news.highlights {
                ui.horizontal_top(|ui| {
                    ui.label("•");
                    ui.add(egui::Label::new(highlight).wrap());
                });
            }
        }
    });
}
