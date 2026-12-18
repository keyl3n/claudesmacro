//! The menu button in the main window's top left corner: start and stop, tutorial, Run now, quick tools, updates.

use egui::Ui;

use crate::app::App;
use crate::tabs;
use crate::tutorial::{self, Spot};
use crate::update;

/// The button with the three lines, and its menu.
pub fn button(app: &mut App, ui: &mut Ui) {
    let height = ui.spacing().interact_size.y;
    let button = ui.add(egui::Button::new("").min_size(egui::vec2(26.0, height)));
    let stroke = egui::Stroke::new(1.5, ui.style().interact(&button).text_color());
    let c = button.rect.center();
    for dy in [-4.0, 0.0, 4.0] {
        ui.painter().hline(c.x - 6.0..=c.x + 6.0, c.y + dy, stroke);
    }
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menu"));
    tutorial::mark_rect(ui, Spot::Menu, button.rect);
    egui::Popup::menu(&button).show(|ui| contents(app, ui));
    button.on_hover_text("Menu");
}

fn contents(app: &mut App, ui: &mut Ui) {
    ui.set_min_width(190.0);
    for (label, enabled, act) in app.run_controls() {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            act(app);
        }
    }
    ui.separator();
    if ui.button("Tutorial").on_hover_text("Every main feature and how to set it up").clicked() {
        tutorial::start(app);
    }
    ui.separator();
    ui.menu_button("Run now", |ui| {
        for (label, kind) in tabs::status::run_now_actions() {
            if ui.button(label).clicked() {
                app.engine.run_now(kind);
            }
        }
    });
    if ui.button("Test webhooks").on_hover_text("Send a test message to every saved webhook").clicked() {
        app.engine.test_webhook();
    }
    let bot = app.engine.config().bot.clone();
    let bot_on = bot.enabled && !bot.token.trim().is_empty();
    if ui
        .add_enabled(bot_on, egui::Button::new("Reconnect to Discord"))
        .on_hover_text("Log the Discord bot out and back in")
        .on_disabled_hover_text("The Discord bot is off. Set it up on the Discord bot page.")
        .clicked()
    {
        app.engine.reconnect_bot();
    }
    if ui
        .add_enabled(app.aura_fetch.is_none(), egui::Button::new("Download aura data"))
        .on_hover_text("Get the wiki's aura list and review what changes before anything is saved")
        .clicked()
    {
        app.download_auras();
    }
    ui.separator();
    update::menu_item(app, ui);
    ui.separator();
    if ui.button("Exit").clicked() {
        // The same as closing the window: asks about unsaved changes first.
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
