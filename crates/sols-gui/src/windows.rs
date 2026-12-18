//! Tabs, and the separate windows that tabs can be moved into.
//!
//! Every page edits the same [`App`], so the same page in two tabs (or windows) always shows the
//! same values, and moving or closing a tab never loses unsaved settings.

use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, ViewportBuilder, ViewportId, pos2, vec2};
use sols_core::engine::SharedState;

use crate::app::{App, SECTIONS, Section};
use crate::tutorial::{self, Spot};
use crate::widgets::move_item;

/// A unique number for a tab or a window.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Which window something is in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowId {
    Main,
    Separate(u64),
}

impl WindowId {
    fn viewport(self) -> ViewportId {
        match self {
            WindowId::Main => ViewportId::ROOT,
            WindowId::Separate(id) => ViewportId::from_hash_of(("page_window", id)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tab {
    id: u64,
    pub section: Section,
}

impl Tab {
    pub fn new(section: Section) -> Self {
        Self { id: next_id(), section }
    }

    /// The egui id its page is drawn under. It doesn't depend on the window, so the page keeps its
    /// scroll position when the tab moves.
    pub fn scope(&self) -> egui::Id {
        egui::Id::unique(("tab", self.id, self.section))
    }
}

/// The tabs of one window.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TabGroup {
    tabs: Vec<Tab>,
    active: usize,
}

impl TabGroup {
    pub fn new(tab: Tab) -> Self {
        Self { tabs: vec![tab], active: 0 }
    }

    pub fn active(&self) -> Tab {
        self.tabs[self.active]
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Show a page: in its own tab if it has one here, otherwise in the current tab.
    pub fn open(&mut self, section: Section) {
        if self.active().section == section {
            return;
        }
        match self.tabs.iter().position(|t| t.section == section) {
            Some(i) => self.active = i,
            None => self.tabs[self.active].section = section,
        }
    }

    /// Put a tab right after the current one and show it.
    pub fn add(&mut self, tab: Tab) {
        self.active += 1;
        self.tabs.insert(self.active, tab);
    }

    /// Take a tab out. False when it's the only one left (the group is never empty).
    fn remove(&mut self, id: u64) -> bool {
        let Some(i) = self.position(id) else { return false };
        if self.tabs.len() == 1 {
            return false;
        }
        self.tabs.remove(i);
        if i < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        true
    }

    /// Move a tab so that it ends up just before what is now tab number `to`, and show it.
    fn reorder(&mut self, id: u64, to: usize) {
        if let Some(from) = self.position(id) {
            move_item(&mut self.tabs, from, to);
            self.active = self.position(id).unwrap_or(0);
        }
    }
}

/// A window besides the main one.
pub struct PageWindow {
    id: u64,
    pub tabs: TabGroup,
    /// Where it opens (top left corner); the system decides when it's None.
    pos: Option<Pos2>,
}

/// Where a dragged tab goes when the mouse button is released.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drop {
    /// Nowhere: it stays where it is.
    Nothing,
    /// In the same tab bar, before this tab number.
    Before(usize),
    Into(WindowId),
    /// A new window, with its top left corner here if the position is known.
    NewWindow(Option<Pos2>),
}

/// The tab being dragged.
#[derive(Clone, Copy)]
pub struct Drag {
    tab: Tab,
    drop: Drop,
}

/// Something to do with a tab. Done after every window is drawn, so a page is never drawn in two
/// places in one frame.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Show(Tab),
    Add(Section),
    Close(Tab),
    CloseOthers(Tab),
    Reorder(Tab, usize),
    MoveInto(Tab, WindowId),
    /// Move the tab into a new window, with its top left corner at the position if there is one.
    NewWindow(Tab, Option<Pos2>),
    /// Open a page in a new window without touching the tabs.
    OpenWindow(Section),
}

impl App {
    /// The tabs of a window, while it exists.
    pub fn tabs_of(&mut self, window: WindowId) -> Option<&mut TabGroup> {
        match window {
            WindowId::Main => Some(&mut self.tabs),
            WindowId::Separate(id) => self.windows.iter_mut().find(|w| w.id == id).map(|w| &mut w.tabs),
        }
    }

    /// Show a page in the main window.
    pub fn open(&mut self, section: Section) {
        self.tabs.open(section);
    }

    /// Do `action` to a tab of the window that is being drawn, once the frame is done.
    pub fn tab_action(&mut self, action: Action) {
        self.tab_actions.push((self.here, action));
    }

    /// Take a tab out of its window. A separate window without tabs closes; the main window shows
    /// Status instead.
    fn take_tab(&mut self, window: WindowId, tab: Tab) {
        let Some(group) = self.tabs_of(window) else { return };
        if group.remove(tab.id) || group.position(tab.id).is_none() {
            return;
        }
        match window {
            WindowId::Main => self.tabs = TabGroup::new(Tab::new(Section::Status)),
            WindowId::Separate(id) => self.close_window(id),
        }
    }

    fn close_window(&mut self, id: u64) {
        self.windows.retain(|w| w.id != id);
        self.tab_drag = None;
        // Small windows that were open in it continue in the main window.
        let gone = WindowId::Separate(id);
        for window in [&mut self.biome_window_in, &mut self.aura_window_in, &mut self.changes_window_in] {
            if *window == gone {
                *window = WindowId::Main;
            }
        }
    }

    fn do_tab_action(&mut self, ctx: &egui::Context, window: WindowId, action: Action) {
        match action {
            Action::Show(tab) => {
                if let Some(group) = self.tabs_of(window) {
                    group.active = group.position(tab.id).unwrap_or(group.active);
                }
            }
            Action::Add(section) => {
                if let Some(group) = self.tabs_of(window) {
                    group.add(Tab::new(section));
                }
            }
            Action::Close(tab) => self.take_tab(window, tab),
            Action::CloseOthers(tab) => {
                if let Some(group) = self.tabs_of(window) {
                    *group = TabGroup::new(tab);
                }
            }
            Action::Reorder(tab, to) => {
                if let Some(group) = self.tabs_of(window) {
                    group.reorder(tab.id, to);
                }
            }
            Action::MoveInto(tab, target) => {
                if target != window && self.tabs_of(target).is_some() {
                    self.take_tab(window, tab);
                    if let Some(group) = self.tabs_of(target) {
                        group.active = group.tabs.len() - 1;
                        group.add(tab);
                    }
                    ctx.send_viewport_cmd_to(target.viewport(), egui::ViewportCommand::Focus);
                }
            }
            Action::NewWindow(tab, pos) => {
                let alone = self.tabs_of(window).is_some_and(|g| g.tabs.len() == 1);
                if alone && window != WindowId::Main {
                    // It already has a window of its own: move that.
                    if let Some(pos) = pos {
                        ctx.send_viewport_cmd_to(window.viewport(), egui::ViewportCommand::OuterPosition(pos));
                    }
                    return;
                }
                self.take_tab(window, tab);
                self.windows.push(PageWindow { id: next_id(), tabs: TabGroup::new(tab), pos });
            }
            Action::OpenWindow(section) => {
                let tabs = TabGroup::new(Tab::new(section));
                self.windows.push(PageWindow { id: next_id(), tabs, pos: None });
            }
        }
    }

    /// Do what was clicked or dropped in this frame. Call after all windows are drawn.
    pub fn do_tab_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.tab_actions);
        if !actions.is_empty() {
            ctx.request_repaint();
        }
        for (window, action) in actions {
            self.do_tab_action(ctx, window, action);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The tab bar

const TAB_HEIGHT: f32 = 30.0;

/// Behind the tabs. The current tab has the color of the page below it instead.
pub const STRIP_FILL: Color32 = Color32::from_gray(19);
const HOVER_FILL: Color32 = Color32::from_gray(34);

/// A list of all pages, as the contents of a menu. Returns the one that was clicked.
fn page_list(ui: &mut Ui) -> Option<Section> {
    let mut picked = None;
    for (group, items) in SECTIONS {
        if !group.is_empty() {
            ui.weak(*group);
        }
        for (section, label) in *items {
            if ui.button(*label).clicked() {
                picked = Some(*section);
            }
        }
    }
    picked
}

/// The tabs of the window that is being drawn, and the + button. They fill the strip they are in:
/// no gaps, just lines between them.
pub fn tab_bar(app: &mut App, ui: &mut Ui) {
    let here = app.here;
    let Some(group) = app.tabs_of(here).cloned() else { return };
    // The main window always keeps a tab.
    let can_close = here != WindowId::Main || group.tabs.len() > 1;
    let mut rects = Vec::with_capacity(group.tabs.len());
    let mut dragged = None;
    let used = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, tab) in group.tabs.iter().enumerate() {
                let response = tab_button(app, ui, *tab, i == group.active, can_close, group.tabs.len());
                rects.push(response.rect);
                if response.dragged() || response.drag_stopped() {
                    dragged = Some((*tab, response.drag_stopped()));
                }
            }
            let (rect, plus) = ui.allocate_exact_size(vec2(TAB_HEIGHT, TAB_HEIGHT), Sense::click());
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&plus));
            if plus.hovered() || open {
                ui.painter().rect_filled(rect, 0.0, HOVER_FILL);
            }
            let (c, stroke) = (rect.center(), Stroke::new(1.2, ui.visuals().text_color()));
            ui.painter().hline(c.x - 5.0..=c.x + 5.0, c.y, stroke);
            ui.painter().vline(c.x, c.y - 5.0..=c.y + 5.0, stroke);
            plus.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New tab"));
            egui::Popup::menu(&plus).show(|ui| {
                // Popups are 400 points high at most by default, which cuts the list off.
                let height = ui.ctx().content_rect().height() - 110.0;
                ui.set_max_height(height);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    if let Some(section) = page_list(ui) {
                        app.tab_action(Action::Add(section));
                    }
                });
            });
            plus.on_hover_text("New tab");
        })
        .response
        .rect;
    let bar = Rect::from_x_y_ranges(ui.max_rect().x_range(), used.y_range());
    // Lines between the rows, when there are too many tabs for one.
    for row in 1..(used.height() / TAB_HEIGHT).round() as usize {
        ui.painter().hline(bar.x_range(), bar.top() + row as f32 * TAB_HEIGHT, line(ui));
    }
    if here == WindowId::Main {
        // The outline goes around what it marks, and there is no space around the tabs.
        tutorial::mark_rect(ui, Spot::Tabs, used.shrink2(vec2(5.0, 3.0)));
    }
    if let Some((tab, released)) = dragged {
        drag_tab(app, ui, tab, released, &group, &rects, bar);
    }
    if app.tab_drag.is_some_and(|d| d.drop == Drop::Into(here)) {
        let stroke = Stroke::new(1.5, Color32::WHITE);
        ui.painter().rect_stroke(bar, 0.0, stroke, egui::StrokeKind::Inside);
    }
}

/// The line around panels.
fn line(ui: &Ui) -> Stroke {
    ui.visuals().widgets.noninteractive.bg_stroke
}

fn tab_button(app: &mut App, ui: &mut Ui, tab: Tab, active: bool, can_close: bool, count: usize) -> Response {
    let label = tab.section.label();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let width = galley.size().x + if can_close { 44.0 } else { 28.0 };
    let (_, rect) = ui.allocate_space(vec2(width.ceil(), TAB_HEIGHT));
    // Its own id, so a drag survives when tabs before it open or close.
    let id = egui::Id::unique(("tab_button", tab.id));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));

    let being_dragged = app.tab_drag.is_some_and(|d| d.tab.id == tab.id);
    // Also true over the close button.
    let pointed_at = response.contains_pointer() && app.tab_drag.is_none();
    let visuals = ui.visuals();
    let (fill, text) = match (active, pointed_at) {
        (true, _) => (visuals.panel_fill, visuals.strong_text_color()),
        (false, true) => (HOVER_FILL, visuals.text_color()),
        (false, false) => (STRIP_FILL, visuals.weak_text_color()),
    };
    let text = if being_dragged { visuals.weak_text_color() } else { text };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), line(ui));
    if active {
        let underline = rect.with_min_y(rect.bottom() - 2.0).with_max_x(rect.right() - 1.0);
        ui.painter().rect_filled(underline, 0.0, ui.visuals().selection.stroke.color);
    }
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(rect.left() + 14.0, y), galley, text);

    let mut closing = can_close && response.middle_clicked();
    if can_close {
        let x = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(18.0, 18.0));
        let close = ui.interact(x, id.with("close"), Sense::click());
        close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close tab {label}")));
        if close.hovered() {
            ui.painter().rect_filled(x, 3.0, ui.visuals().widgets.hovered.bg_fill);
        }
        // Other tabs show it when the mouse is on them.
        if active || pointed_at {
            let (c, stroke) = (x.center(), Stroke::new(1.2, text));
            ui.painter().line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], stroke);
            ui.painter().line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], stroke);
        }
        closing |= close.clicked();
    }
    if closing {
        app.tab_action(Action::Close(tab));
    } else if response.clicked() || response.drag_started() {
        app.tab_action(Action::Show(tab));
    }
    let separate = app.here != WindowId::Main;
    response.context_menu(|ui| {
        // A tab that is alone in a separate window has one already.
        if ui.add_enabled(!separate || count > 1, egui::Button::new("Open in new window")).clicked() {
            app.tab_action(Action::NewWindow(tab, None));
        }
        if separate && ui.button("Move to main window").clicked() {
            app.tab_action(Action::MoveInto(tab, WindowId::Main));
        }
        ui.separator();
        if ui.add_enabled(can_close, egui::Button::new("Close")).clicked() {
            app.tab_action(Action::Close(tab));
        }
        if ui.add_enabled(count > 1, egui::Button::new("Close other tabs")).clicked() {
            app.tab_action(Action::CloseOthers(tab));
        }
    });
    response
}

/// Follow the drag of `tab` and do what it ends with.
fn drag_tab(app: &mut App, ui: &Ui, tab: Tab, released: bool, group: &TabGroup, rects: &[Rect], bar: Rect) {
    app.tab_drag = None;
    let ctx = ui.ctx();
    // Esc also ends a drag, without doing anything.
    let dropped = released && ui.input(|i| i.pointer.any_released());
    if released && !dropped {
        return;
    }
    let Some(pos) = ctx.pointer_interact_pos() else { return };
    let inside = ctx.content_rect().contains(pos);
    let drop = if bar.expand2(vec2(4.0, 10.0)).contains(pos) {
        Drop::Before(insert_position(rects, pos))
    } else if inside {
        Drop::Nothing
    } else {
        drop_outside(app, ctx, pos)
    };
    if dropped {
        match drop {
            Drop::Nothing => {}
            Drop::Before(to) => app.tab_action(Action::Reorder(tab, to)),
            Drop::Into(window) => app.tab_action(Action::MoveInto(tab, window)),
            Drop::NewWindow(pos) => app.tab_action(Action::NewWindow(tab, pos)),
        }
        return;
    }
    app.tab_drag = Some(Drag { tab, drop });
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    // The other windows show where the tab would go.
    ctx.request_repaint_of(ViewportId::ROOT);

    let from = group.position(tab.id);
    if let Drop::Before(to) = drop
        && Some(to) != from
        && Some(to) != from.map(|f| f + 1)
    {
        // A line between the two tabs it would land between.
        let (x, row) = match rects.get(to) {
            Some(r) => (r.left(), r),
            None => (rects[rects.len() - 1].right(), &rects[rects.len() - 1]),
        };
        ui.painter().vline(x.max(bar.left() + 1.0), row.y_range(), Stroke::new(2.0, Color32::WHITE));
    }
    let hint = match drop {
        Drop::Into(_) => "Release to move it to this window",
        Drop::NewWindow(_) if group.tabs.len() == 1 && app.here != WindowId::Main => "Release to move the window here",
        Drop::NewWindow(_) => "Release to open it in a new window",
        Drop::Nothing => "Drag it out of the window to open it in a new one",
        Drop::Before(_) => "",
    };
    // Outside the window nothing can be drawn at the pointer, so the label stays at the edge.
    let area = ctx.content_rect().shrink(8.0);
    let at = area.clamp(pos);
    let align = |near_start: bool| if near_start { egui::Align::Min } else { egui::Align::Max };
    let pivot = Align2([align(at.x < area.center().x), align(at.y < area.center().y)]);
    let offset = if inside { vec2(14.0, 14.0) } else { vec2(0.0, 0.0) };
    egui::Area::new(egui::Id::unique("dragged_tab"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(pivot)
        .fixed_pos(at + offset * pivot.to_sign() * -1.0)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.strong(tab.section.label());
                if !hint.is_empty() {
                    ui.label(hint);
                }
            });
        });
}

/// Which tab number a tab dropped at `pos` goes before. The bar can have several rows.
fn insert_position(rects: &[Rect], pos: Pos2) -> usize {
    let before = |r: &Rect| r.bottom() < pos.y || (r.top() <= pos.y && r.center().x < pos.x);
    rects.iter().rposition(before).map_or(0, |i| i + 1)
}

/// Where a tab goes that is dropped at `pos`, which is outside the window being drawn.
fn drop_outside(app: &App, ctx: &egui::Context, pos: Pos2) -> Drop {
    // Screen positions in pixels, because windows on different screens can have different scales.
    let scale = ctx.pixels_per_point();
    let Some(origin) = ctx.input(|i| i.viewport().inner_rect).map(|r| r.min) else {
        // The system doesn't tell where windows are (Wayland).
        return Drop::NewWindow(None);
    };
    let screen = (origin + pos.to_vec2()) * scale;
    let zoom = ctx.zoom_factor();
    let contains = |window: WindowId| {
        ctx.input(|i| {
            let Some(info) = i.raw.viewports.get(&window.viewport()) else { return false };
            let scale = info.native_pixels_per_point.unwrap_or(1.0) * zoom;
            info.minimized != Some(true)
                && info.outer_rect.or(info.inner_rect).is_some_and(|r| (r * scale).contains(screen))
        })
    };
    // The window used last is on top, and it is last in the list (see `show`).
    let separate = app.windows.iter().rev().map(|w| WindowId::Separate(w.id));
    match separate.chain([WindowId::Main]).find(|w| *w != app.here && contains(*w)) {
        Some(window) => Drop::Into(window),
        // Put the new window's tab under the pointer.
        None => Drop::NewWindow(Some(origin + pos.to_vec2() - vec2(40.0, 45.0))),
    }
}

// ---------------------------------------------------------------------------------------------
// Separate windows

/// Draw the separate windows. Call after the main window is drawn.
pub fn show(app: &mut App, ctx: &egui::Context, st: &SharedState) {
    let mut focused = None;
    for id in app.windows.iter().map(|w| w.id).collect::<Vec<_>>() {
        let Some(window) = app.windows.iter().find(|w| w.id == id) else { continue };
        let mut builder = ViewportBuilder::default()
            .with_title(format!("ClaudesMacro - {}", window.tabs.active().section.label()))
            .with_inner_size([760.0, 560.0])
            .with_min_inner_size([320.0, 200.0])
            .with_icon(egui::IconData::default());
        if let Some(pos) = window.pos {
            builder = builder.with_position(pos);
        }
        app.here = WindowId::Separate(id);
        let close = ctx.show_viewport_immediate(app.here.viewport(), builder, |ui, _| {
            app.separate_window(ui, st);
            let (in_front, used, close) = ui.input(|i| {
                let moved = |e: &egui::Event| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_));
                let used = i.pointer.any_down() || i.events.iter().any(|e| !moved(e));
                (i.viewport().focused == Some(true), used, i.viewport().close_requested())
            });
            if in_front {
                focused = Some(id);
            }
            if used {
                // Whatever was changed here has to show in the windows that are already drawn.
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            close
        });
        app.here = WindowId::Main;
        if close {
            app.close_window(id);
        }
    }
    // Keep the window used last at the end of the list.
    if let Some(i) = focused.and_then(|id| app.windows.iter().position(|w| w.id == id)) {
        let window = app.windows.remove(i);
        app.windows.push(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(sections: &[Section]) -> TabGroup {
        let mut g = TabGroup::new(Tab::new(sections[0]));
        sections[1..].iter().for_each(|s| g.add(Tab::new(*s)));
        g
    }

    fn sections(g: &TabGroup) -> Vec<Section> {
        g.tabs.iter().map(|t| t.section).collect()
    }

    use Section::{Fishing, General, Logs, Status};

    #[test]
    fn opening_a_page() {
        let mut g = group(&[Status, Logs]);
        // It has a tab: show that one.
        g.open(Status);
        assert_eq!((sections(&g), g.active), (vec![Status, Logs], 0));
        // It has none: the current tab shows it.
        g.open(General);
        assert_eq!((sections(&g), g.active), (vec![General, Logs], 0));
        // With two tabs of one page, the current one stays.
        let mut g = group(&[Logs, Logs]);
        g.open(Logs);
        assert_eq!(g.active, 1);
    }

    #[test]
    fn closing_a_tab() {
        let closed = |active: usize, close: usize| {
            let mut g = group(&[Status, Logs, General]);
            g.active = active;
            assert!(g.remove(g.tabs[close].id));
            (g.active().section, g.tabs.len())
        };
        // Another tab closes: the current one stays.
        assert_eq!(closed(2, 0), (General, 2));
        assert_eq!(closed(0, 2), (Status, 2));
        // The current one closes: the next one shows, or the last one.
        assert_eq!(closed(1, 1), (General, 2));
        assert_eq!(closed(2, 2), (Logs, 2));
        let mut g = group(&[Status]);
        assert!(!g.remove(g.tabs[0].id), "the only tab was removed");
    }

    #[test]
    fn reordering_tabs() {
        let mut g = group(&[Status, Logs, General]);
        let tab = g.tabs[0];
        g.reorder(tab.id, 3);
        assert_eq!((sections(&g), g.active()), (vec![Logs, General, Status], tab));
        g.reorder(tab.id, 1);
        assert_eq!((sections(&g), g.active()), (vec![Logs, Status, General], tab));
        // Before or after itself: nothing changes.
        for to in [1, 2] {
            g.reorder(tab.id, to);
            assert_eq!(sections(&g), [Logs, Status, General]);
        }
    }

    #[test]
    fn scope_follows_the_tab() {
        let (a, b) = (Tab::new(Fishing), Tab::new(Fishing));
        assert_ne!(a.scope(), b.scope());
        assert_eq!(TabGroup::new(a).active().scope(), a.scope());
    }

    #[test]
    fn drop_position_in_the_bar() {
        // Two rows: three tabs, then one.
        let tab = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(40.0, 20.0));
        let rects = [tab(0.0, 0.0), tab(43.0, 0.0), tab(86.0, 0.0), tab(0.0, 23.0)];
        let at = |x, y| insert_position(&rects, pos2(x, y));
        assert_eq!(at(5.0, 10.0), 0);
        assert_eq!(at(30.0, 10.0), 1);
        assert_eq!(at(60.0, 10.0), 1);
        assert_eq!(at(300.0, 10.0), 3);
        assert_eq!(at(5.0, 30.0), 3);
        assert_eq!(at(35.0, 30.0), 4);
    }
}
