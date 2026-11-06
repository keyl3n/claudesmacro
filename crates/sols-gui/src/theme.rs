//! Plain dark theme: greys only (no accent colors), no animations.

use egui::{Color32, Stroke};

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.animation_time = 0.0;
        style.scroll_animation = egui::style::ScrollAnimation::none();
        let g = Color32::from_gray;
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(g(214));
        v.hyperlink_color = g(230);
        v.warn_fg_color = g(235);
        v.error_fg_color = g(245);
        v.selection.bg_fill = g(78);
        v.selection.stroke = Stroke::new(1.0, g(235));
        v.text_cursor.stroke = Stroke::new(2.0, g(230));
        v.text_cursor.blink = false;
        v.ime_composition.active_underline_stroke = Stroke::new(1.0, g(210));
        v.ime_composition.inactive_underline_stroke = Stroke::new(1.0, g(140));
        v.window_fill = g(26);
        v.panel_fill = g(26);
        v.faint_bg_color = g(31);
        v.extreme_bg_color = g(16);
        v.code_bg_color = g(36);
        v.window_stroke = Stroke::new(1.0, g(62));
        v.striped = true;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = g(26);
        w.noninteractive.weak_bg_fill = g(26);
        w.noninteractive.bg_stroke = Stroke::new(1.0, g(58));
        w.noninteractive.fg_stroke = Stroke::new(1.0, g(200));
        w.inactive.bg_fill = g(46);
        w.inactive.weak_bg_fill = g(46);
        w.inactive.bg_stroke = Stroke::new(1.0, g(62));
        w.inactive.fg_stroke = Stroke::new(1.0, g(214));
        w.hovered.bg_fill = g(62);
        w.hovered.weak_bg_fill = g(62);
        w.hovered.bg_stroke = Stroke::new(1.0, g(130));
        w.hovered.fg_stroke = Stroke::new(1.5, g(238));
        w.active.bg_fill = g(80);
        w.active.weak_bg_fill = g(80);
        w.active.bg_stroke = Stroke::new(1.0, g(170));
        w.active.fg_stroke = Stroke::new(2.0, g(255));
        w.open.bg_fill = g(40);
        w.open.weak_bg_fill = g(40);
        w.open.bg_stroke = Stroke::new(1.0, g(85));
        w.open.fg_stroke = Stroke::new(1.0, g(220));
    });
}
