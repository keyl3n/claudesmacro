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

/// Biome combo box.
pub fn biome_combo(ui: &mut Ui, id_salt: impl std::hash::Hash + std::fmt::Debug, value: &mut String) {
    egui::ComboBox::from_id_salt(id_salt).width(150.0).selected_text(value.as_str()).show_ui(ui, |ui| {
        for name in biomes::all_names() {
            ui.selectable_value(value, name.to_string(), name);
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

/// Comma-separated text editor for a Vec<String>.
pub fn csv_editor(ui: &mut Ui, list: &mut Vec<String>, hint: &str, width: f32) {
    let mut text = list.join(", ");
    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(width).hint_text(hint)).changed() {
        *list = text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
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
