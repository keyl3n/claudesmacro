//! Small reusable widgets.

use egui::Ui;
use sols_core::config::Ping;
use sols_core::data::{biomes, items};

/// Ping selector: none / @everyone / role id / user id.
pub fn ping_editor(ui: &mut Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, ping: &mut Ping) {
    let mut kind = match ping {
        Ping::None => 0,
        Ping::Everyone => 1,
        Ping::Role(_) => 2,
        Ping::User(_) => 3,
    };
    let before = kind;
    egui::ComboBox::from_id_salt(id_salt).width(100.0).selected_text(ping.label()).show_ui(ui, |ui| {
        ui.selectable_value(&mut kind, 0, "No ping");
        ui.selectable_value(&mut kind, 1, "@everyone");
        ui.selectable_value(&mut kind, 2, "Role");
        ui.selectable_value(&mut kind, 3, "User");
    });
    if kind != before {
        let id = match ping {
            Ping::Role(id) | Ping::User(id) => id.clone(),
            _ => String::new(),
        };
        *ping = match kind {
            1 => Ping::Everyone,
            2 => Ping::Role(id),
            3 => Ping::User(id),
            _ => Ping::None,
        };
    }
    if let Ping::Role(id) | Ping::User(id) = ping {
        ui.add(egui::TextEdit::singleline(id).desired_width(150.0).hint_text("Discord ID"));
    }
}

/// A button for something that can't be undone: the first click only asks. `asking` holds the `id` of the button that
/// asks at the moment. True once it's confirmed.
pub fn ask_first(ui: &mut Ui, asking: &mut Option<String>, id: &str, button: &str, question: &str) -> bool {
    if asking.as_deref() != Some(id) {
        if ui.button(button).clicked() {
            *asking = Some(id.to_string());
        }
        return false;
    }
    ui.label(question);
    let yes = ui.button(format!("Yes, {}", button.to_lowercase())).clicked();
    if yes || ui.button("No").clicked() {
        *asking = None;
    }
    yes
}

/// Checkbox list of every known biome, editing a Vec of names.
pub fn biome_checklist(ui: &mut Ui, list: &mut Vec<String>) {
    ui.horizontal_wrapped(|ui| {
        for name in biomes::all_names() {
            let mut on = list.iter().any(|b| biomes::same_biome(b, name));
            if ui.checkbox(&mut on, name).changed() {
                if on {
                    list.push(name.to_string());
                } else {
                    list.retain(|b| !biomes::same_biome(b, name));
                }
            }
        }
    });
}

/// Item name field with suggestions from the wiki item list.
pub fn item_field(ui: &mut Ui, value: &mut String, width: f32) {
    ui.vertical(|ui| {
        // Claim the width up front: inside a Grid the cell is only as wide as the column was last
        // frame, and a text box never grows past that, so the column would stay narrow forever.
        ui.set_min_width(width);
        ui.add(egui::TextEdit::singleline(value).desired_width(width).hint_text("Item name"));
        let exact = items::all().iter().any(|i| i.eq_ignore_ascii_case(value.trim()));
        if !exact && value.trim().len() >= 2 {
            let sugg = items::suggest(value, 4);
            if !sugg.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for s in sugg {
                        if ui.small_button(s).clicked() {
                            *value = s.to_string();
                        }
                    }
                });
            }
        }
    });
}

/// Comma-separated text editor for a Vec<String>. `key` names the list: every box for the same list
/// (the page can be open in several tabs) shows the same text.
pub fn csv_editor(
    ui: &mut Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    list: &mut Vec<String>,
    hint: &str,
    width: f32,
) {
    let parse = |text: &str| -> Vec<String> {
        text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    };
    // Keep the text as it was typed. Rebuilding it from the list would remove a comma at the end.
    let id = egui::Id::unique(("csv_text", key));
    let typed: Option<String> = ui.data(|d| d.get_temp(id));
    let mut text = typed.filter(|t| parse(t) == *list).unwrap_or_else(|| list.join(", "));
    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(width).hint_text(hint)).changed() {
        *list = parse(&text);
        ui.data_mut(|d| d.insert_temp(id, text));
    }
}

/// A list whose rows can be put in a different order by dragging their handle (the dots on the
/// left). `row` draws the rest of row `i` in a horizontal layout. A drag only moves rows within
/// this list, and is dropped where the line shows; Esc cancels it.
pub fn drag_list<T>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    items: &mut Vec<T>,
    mut row: impl FnMut(&mut Ui, usize, &mut T),
) {
    /// The payload: which list, and which row is being dragged.
    struct DragRow {
        list: egui::Id,
        from: usize,
    }
    let list_id = ui.make_persistent_id(id_salt);
    let ctx = ui.ctx().clone();
    let dragging = egui::DragAndDrop::payload::<DragRow>(&ctx).filter(|d| d.list == list_id).map(|d| d.from);
    let mut rects = Vec::with_capacity(items.len());
    for (i, item) in items.iter_mut().enumerate() {
        let r = ui
            .horizontal(|ui| {
                ui.dnd_drag_source(list_id.with(i), DragRow { list: list_id, from: i }, drag_handle)
                    .response
                    .on_hover_text("Drag to change the order");
                row(ui, i, item);
            })
            .response;
        rects.push(r.rect);
    }
    let Some(from) = dragging else { return };
    let (Some(first), Some(last)) = (rects.first(), rects.last()) else { return };
    let visuals = ui.visuals().clone();
    // Mark the row being moved.
    if let Some(r) = rects.get(from) {
        ui.painter().rect_stroke(
            r.expand(2.0),
            3.0,
            egui::Stroke::new(1.0, visuals.selection.stroke.color.gamma_multiply(0.5)),
            egui::StrokeKind::Outside,
        );
    }
    let Some(pos) = ctx.pointer_interact_pos() else { return };
    let area = first.union(*last).expand2(egui::vec2(24.0, 14.0));
    if !area.contains(pos) {
        return;
    }
    // Drop before the first row whose middle is below the pointer.
    let to = rects.iter().position(|r| pos.y < r.center().y).unwrap_or(rects.len());
    let gap = ui.spacing().item_spacing.y / 2.0;
    let y = match rects.get(to) {
        Some(r) => r.top() - gap,
        None => last.bottom() + gap,
    };
    let unchanged = to == from || to == from + 1;
    if !unchanged {
        ui.painter().hline(area.x_range().shrink(20.0), y, egui::Stroke::new(2.0, visuals.selection.stroke.color));
    }
    if ui.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(&ctx);
        if !unchanged {
            move_item(items, from, to);
        }
    }
}

/// Move `items[from]` so that it ends up just before what is now `items[to]` (`to` may be
/// `items.len()`: the end).
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from >= items.len() || to > items.len() {
        return;
    }
    let item = items.remove(from);
    let to = if to > from { to - 1 } else { to };
    items.insert(to, item);
}

/// A table cell in a [`drag_list`] row, whose columns don't line up by themselves.
pub fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        add(ui);
    });
}

pub const DRAG_HANDLE_WIDTH: f32 = 10.0;

/// Six dots to grab a row by.
fn drag_handle(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(DRAG_HANDLE_WIDTH, 18.0), egui::Sense::hover());
    let color =
        if ui.rect_contains_pointer(rect) { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
    for col in [-1.0, 1.0] {
        for line in [-1.0, 0.0, 1.0] {
            ui.painter().circle_filled(rect.center() + egui::vec2(col * 2.5, line * 4.5), 1.3, color);
        }
    }
}

pub fn help(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).small().weak()).wrap());
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.heading(text);
    ui.separator();
}

#[cfg(test)]
mod tests {
    use super::{ask_first, csv_editor, drag_list, move_item};

    /// Drag row `from`'s handle to `to_y` with simulated mouse input; returns the new order.
    fn drag(from: usize, to_y: impl Fn(&[egui::Rect]) -> f32) -> String {
        let ctx = egui::Context::default();
        let mut items = vec!['a', 'b', 'c', 'd'];
        let mut handles = Vec::new();
        let frame = |events: Vec<egui::Event>, items: &mut Vec<char>, handles: &mut Vec<egui::Rect>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))),
                events,
                ..Default::default()
            };
            handles.clear();
            let mut out = ctx.run_ui(input, |ui| {
                drag_list(ui, "test", items, |ui, _, it| {
                    // The handle is already placed when the row's own widgets start.
                    handles.push(ui.min_rect());
                    ui.label(it.to_string());
                });
            });
            out.textures_delta.clear();
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![], &mut items, &mut handles);
        let start = handles[from].left_center() + egui::vec2(5.0, 0.0);
        let end = egui::pos2(start.x, to_y(&handles));
        frame(vec![egui::Event::PointerMoved(start)], &mut items, &mut handles);
        frame(vec![press(start, true)], &mut items, &mut handles);
        for step in 1..=10 {
            let p = start + (end - start) * (step as f32 / 10.0);
            frame(vec![egui::Event::PointerMoved(p)], &mut items, &mut handles);
        }
        frame(vec![press(end, false)], &mut items, &mut handles);
        frame(vec![], &mut items, &mut handles);
        items.into_iter().collect()
    }

    #[test]
    fn dragging_a_handle_reorders_rows() {
        // Below the middle of the last row: to the end.
        assert_eq!(drag(0, |h| h[3].center().y + 4.0), "bcda");
        // Just above the middle of the 2nd row: before it.
        assert_eq!(drag(3, |h| h[1].center().y - 2.0), "adbc");
        // Dropped where it already is: no change.
        assert_eq!(drag(1, |h| h[1].center().y + 2.0), "abcd");
        // Released far away from the list: cancelled.
        assert_eq!(drag(0, |_| 390.0), "abcd");
    }

    /// Click into the box and type one key at a time; returns the list after each key.
    fn type_list(start: &[&str], text: &str) -> Vec<Vec<String>> {
        let ctx = egui::Context::default();
        let mut list: Vec<String> = start.iter().map(|s| s.to_string()).collect();
        let mut end = egui::Pos2::ZERO;
        let mut frame = |events: Vec<egui::Event>, list: &mut Vec<String>| {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| {
                csv_editor(ui, "test", list, "", 300.0);
                end = ui.min_rect().right_center() - egui::vec2(10.0, 0.0);
            });
            out.textures_delta.clear();
            end
        };
        let pos = frame(vec![], &mut list);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
            frame(vec![egui::Event::PointerMoved(pos), click], &mut list);
        }
        text.chars()
            .map(|c| {
                frame(vec![egui::Event::Text(c.to_string())], &mut list);
                list.clone()
            })
            .collect()
    }

    #[test]
    fn typing_a_comma_separated_list() {
        let typed = type_list(&[], "Hell, Null");
        assert_eq!(typed.last().unwrap(), &["Hell", "Null"], "{typed:?}");
        // A comma at the end isn't an entry yet.
        assert_eq!(typed[4], ["Hell"]);
        assert_eq!(type_list(&["Hell"], ",Null,").last().unwrap(), &["Hell", "Null"]);
    }

    /// Click these places one after another (from the left edge of the row); returns whether the last one confirmed.
    fn click_asking_button(places: &[f32]) -> (bool, Option<String>) {
        let ctx = egui::Context::default();
        let (mut asking, mut confirmed) = (None, false);
        let mut frame = |events: Vec<egui::Event>| {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| {
                ui.horizontal(|ui| confirmed = ask_first(ui, &mut asking, "a", "Delete", "Really?"));
            });
            out.textures_delta.clear();
            confirmed
        };
        frame(vec![]);
        let mut last = false;
        for &x in places {
            let pos = egui::pos2(x, 12.0);
            last = false;
            for pressed in [true, false] {
                let button = egui::PointerButton::Primary;
                let click = egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
                last |= frame(vec![egui::Event::PointerMoved(pos), click]);
            }
            frame(vec![]);
        }
        (last, asking)
    }

    #[test]
    fn a_button_asks_before_it_deletes() {
        // "Delete", which becomes "Really? [Yes, delete] [No]".
        let (delete, yes, no) = (20.0, 90.0, 158.0);
        assert_eq!(click_asking_button(&[delete]), (false, Some("a".into())));
        // A double click isn't an answer.
        assert_eq!(click_asking_button(&[delete, delete]), (false, Some("a".into())));
        assert_eq!(click_asking_button(&[delete, yes]), (true, None));
        assert_eq!(click_asking_button(&[delete, no]), (false, None));
        assert_eq!(click_asking_button(&[yes]), (false, None));
    }

    #[test]
    fn move_item_positions() {
        let moved = |from, to| {
            let mut v = vec!['a', 'b', 'c', 'd'];
            move_item(&mut v, from, to);
            v.into_iter().collect::<String>()
        };
        assert_eq!(moved(0, 2), "bacd");
        assert_eq!(moved(0, 4), "bcda");
        assert_eq!(moved(3, 0), "dabc");
        assert_eq!(moved(2, 1), "acbd");
        assert_eq!(moved(1, 1), "abcd");
        assert_eq!(moved(1, 2), "abcd");
        assert_eq!(moved(9, 0), "abcd");
    }
}
