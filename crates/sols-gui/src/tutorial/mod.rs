//! The tutorial: a panel next to the real settings pages. Each step opens its page, outlines the
//! part it explains and shows what is already set up. What it says is in [`steps`].

mod checks;
mod steps;

use egui::text::LayoutJob;
use egui::{Align, Color32, FontId, Rect, Stroke, TextFormat, Ui, pos2, vec2};
use sols_core::config::HotkeyConfig;
use sols_core::engine::SharedState;

use crate::app::{App, Section};
use checks::Checks;

/// Parts of the window that steps can outline. The pages report where they are with [`mark`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Menu,
    TopBar,
    Pages,
    Tabs,
    SaveBar,
    StatusTable,
    RunNow,
    ServerLink,
    Idle,
    Behaviour,
    Hotkeys,
    Webhooks,
    WebhookOptions,
    BotLogin,
    BotAccess,
    BotCommands,
    RareBiomes,
    BiomeRules,
    MerchantAlerts,
    AutoBuy,
    Fischl,
    HostsTrick,
    AuraAlerts,
    AuraData,
    Clips,
    StorageUpgrades,
    Preset,
    Positions,
    BiomeItems,
    TimedItems,
    Anniversary,
    TestItem,
    Grail,
    Codes,
    Limbo,
    Eden,
    Fishing,
    FishingShop,
    Dailies,
    SeasonPass,
    LoginReward,
    QuestBoard,
    AutoRoll,
    MemoryMatch,
    Christmas,
    Crafting,
    Workshop,
    Schedule,
    PathTable,
    SavedPaths,
    Relaunch,
    Logs,
}

enum Block {
    Text(&'static str),
    Numbered(&'static str),
    Bullet(&'static str),
    Tip(&'static str),
}

struct Step {
    title: &'static str,
    section: Section,
    /// Outlined on the page; it scrolls to the first one.
    spots: &'static [Spot],
    body: &'static [Block],
    checks: Checks,
}

struct Chapter {
    title: &'static str,
    steps: &'static [Step],
}

/// Where the user is in the tutorial.
#[derive(Clone, Copy)]
pub struct Tutorial {
    /// Counted through all chapters.
    step: usize,
    /// Frames left in which the page scrolls to the step's first spot. More than one, because a
    /// page shown for the first time still moves around while its tables find their size.
    scroll: u8,
    /// The outlined part was wider than the page's visible area in the last frame.
    cut_off: bool,
}

const SCROLL_FRAMES: u8 = 3;

/// Every step, with its chapter's index.
fn all_steps() -> impl Iterator<Item = (usize, &'static Step)> {
    steps::CHAPTERS.iter().enumerate().flat_map(|(i, c)| c.steps.iter().map(move |s| (i, s)))
}

/// The number of a chapter's first step.
fn chapter_start(chapter: usize) -> usize {
    steps::CHAPTERS[..chapter].iter().map(|c| c.steps.len()).sum()
}

pub fn start(app: &mut App) {
    go_to(app, 0);
}

fn go_to(app: &mut App, step: usize) {
    if let Some((_, s)) = all_steps().nth(step) {
        app.open(s.section);
        app.tutorial = Some(Tutorial { step, scroll: SCROLL_FRAMES, cut_off: false });
    }
}

// ---------------------------------------------------------------------------------------------
// Outlines

/// What [`mark`] needs to know, kept in egui's memory so the pages don't have to pass it around.
#[derive(Clone, Copy, Default)]
struct Active {
    spots: &'static [Spot],
    scroll: bool,
    cut_off: bool,
}

fn active_id() -> egui::Id {
    egui::Id::unique("tutorial_active")
}

/// Call once per frame, before the pages are drawn.
pub fn begin_frame(app: &mut App, ctx: &egui::Context) {
    let mut active = Active::default();
    if let Some(t) = &mut app.tutorial {
        active.spots = all_steps().nth(t.step).map_or(&[], |(_, s)| s.spots);
        active.scroll = t.scroll > 0;
        t.cut_off = ctx.data(|d| d.get_temp::<Active>(active_id())).is_some_and(|a| a.cut_off);
        if t.scroll > 0 {
            t.scroll -= 1;
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.insert_temp(active_id(), active));
}

/// Call when the main window's page is drawn: pages in other windows don't get outlines.
pub fn end_main_window(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let active: Active = d.get_temp(active_id()).unwrap_or_default();
        d.insert_temp(active_id(), Active { spots: &[], ..active });
    });
}

/// Where the part of a page that starts here begins, for [`mark`].
pub fn top(ui: &Ui) -> f32 {
    ui.cursor().top()
}

/// The part of a page from `top` down to here is `spot`.
pub fn mark(ui: &Ui, spot: Spot, top: f32) {
    let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.min_rect().bottom());
    if let Some(active) = outline(ui, spot, rect)
        && active.scroll
        && active.spots.first() == Some(&spot)
    {
        ui.scroll_to_rect(rect.expand(6.0), Some(Align::Min));
    }
}

/// Like [`mark`], for something outside the pages (it never scrolls the page).
pub fn mark_rect(ui: &Ui, spot: Spot, rect: Rect) {
    outline(ui, spot, rect);
}

/// Outline `rect` if the current step is about `spot`.
fn outline(ui: &Ui, spot: Spot, rect: Rect) -> Option<Active> {
    let active: Active = ui.data(|d| d.get_temp(active_id()))?;
    if !active.spots.contains(&spot) {
        return None;
    }
    if rect.right() > ui.clip_rect().right() + 8.0 {
        ui.data_mut(|d| d.insert_temp(active_id(), Active { cut_off: true, ..active }));
    }
    // Pages fill their scroll area, so the outline goes into the margin around it.
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(ui.clip_rect().expand2(vec2(6.0, 3.0)));
    let stroke = Stroke::new(1.5, Color32::WHITE);
    painter.rect_stroke(rect.expand2(vec2(4.0, 2.0)), 4.0, stroke, egui::StrokeKind::Inside);
    Some(active)
}

// ---------------------------------------------------------------------------------------------
// The panel

const TEXT_SIZE: f32 = 14.0;

/// Fill in the user's hotkeys and show `**bold**` parts in white.
fn rich(text: &str, hotkeys: &HotkeyConfig) -> LayoutJob {
    let text = text
        .replace("{start}", &hotkeys.start)
        .replace("{pause}", &hotkeys.pause)
        .replace("{stop}", &hotkeys.stop)
        .replace("{pick}", &hotkeys.pick)
        .replace("{record_stop}", &hotkeys.record_stop);
    let mut job = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        let color = if i % 2 == 1 { Color32::WHITE } else { Color32::from_gray(190) };
        job.append(part, 0.0, TextFormat::simple(FontId::proportional(TEXT_SIZE), color));
    }
    job
}

/// What stands in front of a line of text.
enum Marker {
    Number(usize),
    Dot,
    Done(bool),
}

/// A line of text with a marker in front, and all its rows indented the same.
fn marked_line(ui: &mut Ui, marker: &Marker, text: LayoutJob) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, TEXT_SIZE + 4.0), egui::Sense::hover());
        let (p, c) = (ui.painter(), rect.center());
        match marker {
            Marker::Number(n) => {
                let font = FontId::proportional(TEXT_SIZE);
                p.text(rect.left_top(), egui::Align2::LEFT_TOP, format!("{n}."), font, Color32::WHITE);
            }
            Marker::Dot => {
                p.circle_filled(c, 2.0, Color32::from_gray(190));
            }
            Marker::Done(true) => {
                let stroke = Stroke::new(2.0, Color32::WHITE);
                p.line_segment([pos2(c.x - 5.0, c.y), pos2(c.x - 1.5, c.y + 3.5)], stroke);
                p.line_segment([pos2(c.x - 1.5, c.y + 3.5), pos2(c.x + 5.0, c.y - 4.0)], stroke);
            }
            Marker::Done(false) => {
                p.circle_stroke(c, 4.0, Stroke::new(1.0, Color32::from_gray(130)));
            }
        }
        ui.add(egui::Label::new(text).wrap());
    });
}

fn body(ui: &mut Ui, step: &Step, hotkeys: &HotkeyConfig) {
    let mut number = 0;
    for block in step.body {
        match block {
            Block::Text(t) => {
                ui.add(egui::Label::new(rich(t, hotkeys)).wrap());
            }
            Block::Numbered(t) => {
                number += 1;
                marked_line(ui, &Marker::Number(number), rich(t, hotkeys));
            }
            Block::Bullet(t) => marked_line(ui, &Marker::Dot, rich(t, hotkeys)),
            Block::Tip(t) => {
                egui::Frame::new().fill(ui.visuals().code_bg_color).corner_radius(4.0).inner_margin(8.0).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(rich(&format!("**Tip:** {t}"), hotkeys)).wrap());
                    },
                );
            }
        }
        ui.add_space(5.0);
    }
}

/// The panel on the right, while the tutorial is open.
pub fn panel(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let Some(Tutorial { step: index, cut_off, .. }) = app.tutorial else { return };
    let Some((chapter, step)) = all_steps().nth(index) else { return };
    let total = all_steps().count();
    egui::Panel::right("tutorial").resizable(true).default_size(340.0).size_range(280.0..=520.0).show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Tutorial");
            ui.weak(format!("step {} of {total}", index + 1));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Close").on_hover_text("Start it again from the menu in the top left").clicked() {
                    app.tutorial = None;
                }
            });
        });
        let mut picked = chapter;
        egui::ComboBox::from_id_salt("tutorial_chapter")
            .width(ui.available_width())
            .selected_text(steps::CHAPTERS[chapter].title)
            .show_ui(ui, |ui| {
                for (i, c) in steps::CHAPTERS.iter().enumerate() {
                    ui.selectable_value(&mut picked, i, format!("{}. {}", i + 1, c.title));
                }
            });
        if picked != chapter {
            go_to(app, chapter_start(picked));
        }
        egui::Panel::bottom("tutorial_buttons").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(index > 0, egui::Button::new("Back")).clicked() {
                    go_to(app, index - 1);
                }
                if index + 1 == total {
                    if ui.button("Finish").clicked() {
                        app.tutorial = None;
                    }
                } else if ui.button("Next").clicked() {
                    go_to(app, index + 1);
                }
                if chapter + 1 < steps::CHAPTERS.len() {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Skip chapter").clicked() {
                            go_to(app, chapter_start(chapter + 1));
                        }
                    });
                }
            });
            ui.add_space(4.0);
        });
        // A new scroll area per step, so each one starts at the top.
        egui::ScrollArea::vertical().id_salt(("tutorial_text", index)).auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(step.title);
            ui.add_space(4.0);
            if app.tabs.active().section != step.section {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("This step is about the {} page.", step.section.label()));
                    if ui.small_button("Go there").clicked() {
                        go_to(app, index);
                    }
                });
                ui.add_space(4.0);
            }
            if cut_off {
                ui.weak("Part of the page is cut off. Make the window wider, or hold Shift and turn the mouse wheel.");
                ui.add_space(4.0);
            }
            let hotkeys = app.engine.config().hotkeys.clone();
            body(ui, step, &hotkeys);
            let checks = (step.checks)(app, st);
            if !checks.is_empty() {
                ui.separator();
                ui.strong("Your setup");
                for c in &checks {
                    marked_line(ui, &Marker::Done(c.ok), rich(&c.text, &hotkeys));
                }
            }
            if app.dirty() {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label("You have unsaved changes.");
                    if ui.small_button("Save settings").clicked() {
                        app.save();
                    }
                });
            }
        });
    });
}

/// On the first startup: ask whether to take the tutorial.
pub fn offer(app: &mut App, ctx: &egui::Context) {
    if !app.offer_tutorial {
        return;
    }
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("offer_tutorial")).show(ctx, |ui| {
        ui.set_max_width(400.0);
        ui.heading("Welcome to ClaudesMacro");
        ui.add_space(4.0);
        ui.label("Do you want to take the tutorial? It shows you what the macro can do and helps you set it up.");
        ui.add_space(4.0);
        ui.label(
            "You can skip parts or stop at any time, and start it again later from the menu in the top left corner.",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Start the tutorial").clicked() {
                answer = Some(true);
            }
            if ui.button("No thanks").clicked() {
                answer = Some(false);
            }
        });
    });
    let Some(yes) = answer else { return };
    app.offer_tutorial = false;
    app.engine.tutorial_answered();
    if yes {
        start(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages' source, to check the texts against.
    const PAGES: &[&str] = &[
        include_str!("../app.rs"),
        include_str!("../menu.rs"),
        include_str!("../windows.rs"),
        include_str!("../tabs/status.rs"),
        include_str!("../tabs/notify.rs"),
        include_str!("../tabs/automation.rs"),
        include_str!("../tabs/planned.rs"),
        include_str!("../tabs/tools.rs"),
        include_str!("mod.rs"),
    ];

    fn texts() -> impl Iterator<Item = (&'static str, &'static str)> {
        all_steps().flat_map(|(_, s)| {
            s.body.iter().map(move |b| match b {
                Block::Text(t) | Block::Numbered(t) | Block::Bullet(t) | Block::Tip(t) => (s.title, *t),
            })
        })
    }

    #[test]
    fn names_match_the_pages() {
        for (step, text) in texts() {
            let parts: Vec<&str> = text.split("**").collect();
            assert!(parts.len() % 2 == 1, "{step}: unclosed ** in {text:?}");
            for name in parts.iter().skip(1).step_by(2) {
                assert!(PAGES.iter().any(|p| p.contains(name)), "{step}: no page has {name:?}");
            }
        }
    }

    #[test]
    fn every_outline_exists() {
        for (_, s) in all_steps() {
            assert!(!s.spots.is_empty(), "{}: nothing outlined", s.title);
            for spot in s.spots {
                let name = format!("Spot::{spot:?},");
                assert!(PAGES.iter().any(|p| p.contains(&name)), "{}: no page marks {spot:?}", s.title);
            }
        }
    }

    #[test]
    fn hotkeys_are_filled_in() {
        let hk = HotkeyConfig { start: "F9".into(), ..Default::default() };
        let job = rich("Press **Start** or {start}.", &hk);
        assert_eq!(job.text, "Press Start or F9.");
        assert_eq!(job.sections.len(), 3);
        for (step, text) in texts() {
            assert!(!rich(text, &hk).text.contains(['{', '}']), "{step}: unknown placeholder in {text:?}");
        }
    }

    #[test]
    fn chapters_start_at_their_first_step() {
        for (i, c) in steps::CHAPTERS.iter().enumerate() {
            let (chapter, step) = all_steps().nth(chapter_start(i)).unwrap();
            assert_eq!((chapter, step.title), (i, c.steps[0].title));
        }
    }
}
