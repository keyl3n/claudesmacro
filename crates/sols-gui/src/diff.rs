//! Unsaved settings: saved state on the left, pending state on the right. Two views:
//! - Settings (default): one row per changed setting, grouped by page.
//! - Config file: side-by-side diff of config.json like the working tree in VS Code, with
//!   unchanged stretches folded away.

use egui::{Color32, RichText, TextWrapMode, Ui};
use serde_json::Value;
use sols_core::config::Config;

use crate::app::Section;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Settings,
    ConfigFile,
}

/// Unchanged lines shown around each change.
const CONTEXT: usize = 3;
/// Above this many cells the middle part is shown as one block instead of an exact line diff.
const MAX_LCS_CELLS: usize = 4_000_000;

enum Op {
    Same(usize, usize),
    Del(usize),
    Ins(usize),
}

/// One aligned row; the numbers are 0-based line indexes into the old / new text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Same(usize, usize),
    /// Removed line on the left and/or added line on the right (paired up like a modification).
    Changed(Option<usize>, Option<usize>),
}

fn ops(old: &[&str], new: &[&str]) -> Vec<Op> {
    let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let max_suf = old.len().min(new.len()) - pre;
    let suf = old.iter().rev().zip(new.iter().rev()).take(max_suf).take_while(|(a, b)| a == b).count();
    let a = &old[pre..old.len() - suf];
    let b = &new[pre..new.len() - suf];
    let mut out: Vec<Op> = (0..pre).map(|i| Op::Same(i, i)).collect();
    let (n, m) = (a.len(), b.len());
    let (mut i, mut j) = (0, 0);
    if (n + 1) * (m + 1) <= MAX_LCS_CELLS {
        // lcs[i][j] = length of the longest common subsequence of a[i..] and b[j..].
        let w = m + 1;
        let mut lcs = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i * w + j] = if a[i] == b[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        while i < n && j < m {
            if a[i] == b[j] {
                out.push(Op::Same(pre + i, pre + j));
                i += 1;
                j += 1;
            } else if lcs[(i + 1) * w + j] >= lcs[i * w + j + 1] {
                out.push(Op::Del(pre + i));
                i += 1;
            } else {
                out.push(Op::Ins(pre + j));
                j += 1;
            }
        }
    }
    out.extend((i..n).map(|i| Op::Del(pre + i)));
    out.extend((j..m).map(|j| Op::Ins(pre + j)));
    out.extend((0..suf).map(|k| Op::Same(old.len() - suf + k, new.len() - suf + k)));
    out
}

pub fn diff_rows(old: &[&str], new: &[&str]) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut dels, mut ins) = (Vec::new(), Vec::new());
    let flush = |rows: &mut Vec<Row>, dels: &mut Vec<usize>, ins: &mut Vec<usize>| {
        for k in 0..dels.len().max(ins.len()) {
            rows.push(Row::Changed(dels.get(k).copied(), ins.get(k).copied()));
        }
        dels.clear();
        ins.clear();
    };
    for op in ops(old, new) {
        match op {
            Op::Del(i) => dels.push(i),
            Op::Ins(j) => ins.push(j),
            Op::Same(i, j) => {
                flush(&mut rows, &mut dels, &mut ins);
                rows.push(Row::Same(i, j));
            }
        }
    }
    flush(&mut rows, &mut dels, &mut ins);
    rows
}

/// Pretty JSON of the settings the Save button covers (calibration is saved live, so both sides
/// get the same calibration and it never shows up as a change).
fn settings_json(cfg: &Config, calibration_from: &Config) -> String {
    let mut c = cfg.clone();
    c.calibration = calibration_from.calibration.clone();
    serde_json::to_string_pretty(&c).unwrap_or_else(|e| format!("(could not show the settings: {e})"))
}

// ---------------------------------------------------------------------------------------------
// Settings view
// ---------------------------------------------------------------------------------------------

/// Config sections (top-level JSON keys) in page order: heading, and the page "Open page" goes to.
const SECTION_PAGES: &[(&str, &str, Section)] = &[
    ("general", "General", Section::General),
    ("hotkeys", "General: Hotkeys", Section::General),
    ("webhook", "Webhook", Section::Webhook),
    ("biomes", "Biome notifications", Section::Biomes),
    ("merchants", "Merchants", Section::Merchants),
    ("auras", "Aura notifications", Section::Auras),
    ("items", "Items", Section::Items),
    ("limbo", "Limbo", Section::Limbo),
    ("fishing", "Fishing", Section::Fishing),
    ("dailies", "Quests: Daily quests", Section::Quests),
    ("season_pass", "Quests: Season pass", Section::Quests),
    ("quest_board", "Quests: Quest board", Section::Quests),
    ("auto_roll", "Quests: Auto Roll guard", Section::Quests),
    ("crafting", "Crafting", Section::Crafting),
    ("relaunch", "Relaunch", Section::Relaunch),
    ("paths", "Paths", Section::Paths),
];

/// One changed setting. `None` = the setting does not exist on that side (added / removed entry).
#[derive(Debug, PartialEq)]
pub struct Change {
    pub label: String,
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// Field names whose generated label would read badly; worded like the settings pages.
const LABELS: &[(&str, &str)] = &[
    ("vip", "I own VIP"),
    ("verify_with_ocr", "Check the first slot with OCR"),
    ("anti_afk", "Anti-AFK"),
    ("biome_rules", "Biome rule"),
    ("interval_rules", "Interval rule"),
    ("jobs", "Craft"),
    ("pick", "Calibration pick"),
    ("record_stop", "Stop path recording"),
];

/// `every_min` -> "Every (min)", `unequip_before_paths` -> "Unequip before paths". Keys that are
/// data rather than field names (biome / merchant names) are kept as they are.
fn human(key: &str) -> String {
    if let Some((_, label)) = LABELS.iter().find(|(k, _)| *k == key) {
        return label.to_string();
    }
    if !key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return key.to_string();
    }
    let (stem, unit) = [("_ms", " (ms)"), ("_min", " (min)"), ("_secs", " (s)"), ("_s", " (s)")]
        .iter()
        .find_map(|(suffix, unit)| key.strip_suffix(suffix).map(|s| (s, *unit)))
        .unwrap_or((key, ""));
    let words: Vec<&str> = stem
        .split('_')
        .map(|w| match w {
            "ocr" => "OCR",
            "afk" => "AFK",
            "vip" => "VIP",
            "url" => "URL",
            "id" => "ID",
            "ids" => "IDs",
            _ => w,
        })
        .collect();
    let mut out = words.join(" ");
    if let Some(first) = out.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    out + unit
}

/// "Items" > "Biome rule" > "#1" > "Item" reads "Biome rule #1 > Item".
fn join_labels(labels: &[String]) -> String {
    let mut out = String::new();
    for l in labels {
        if !out.is_empty() {
            out.push_str(if l.starts_with('#') { " " } else { " > " });
        }
        out.push_str(l);
    }
    out
}

fn is_scalar_list(v: &[Value]) -> bool {
    v.iter().all(|x| !x.is_object() && !x.is_array())
}

fn fmt_value(v: &Value) -> String {
    match v {
        Value::Null => "(none)".into(),
        Value::Bool(true) => "On".into(),
        Value::Bool(false) => "Off".into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) if s.is_empty() => "(empty)".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.is_empty() => "(empty list)".into(),
        Value::Array(a) if is_scalar_list(a) => a.iter().map(fmt_value).collect::<Vec<_>>().join(", "),
        Value::Array(a) => format!("{} entries", a.len()),
        Value::Object(o) => {
            o.iter().map(|(k, v)| format!("{}: {}", human(k), fmt_value(v))).collect::<Vec<_>>().join(", ")
        }
    }
}

/// Collect the differences between `old` and `new` (either may be missing) as settings rows.
fn walk(
    old: Option<&Value>,
    new: Option<&Value>,
    labels: &mut Vec<String>,
    keys: &mut Vec<String>,
    out: &mut Vec<Change>,
) {
    if old == new {
        return;
    }
    let mut child = |old: Option<&Value>, new: Option<&Value>, label: String, key: String, out: &mut Vec<Change>| {
        labels.push(label);
        keys.push(key);
        walk(old, new, labels, keys, out);
        labels.pop();
        keys.pop();
    };
    match (old, new) {
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
            names.sort();
            names.dedup();
            for k in names {
                child(a.get(k), b.get(k), human(k), k.clone(), out);
            }
        }
        // Lists of rules etc. are compared entry by entry; lists of plain values stay one setting.
        (Some(Value::Array(a)), Some(Value::Array(b))) if !(is_scalar_list(a) && is_scalar_list(b)) => {
            for i in 0..a.len().max(b.len()) {
                child(a.get(i), b.get(i), format!("#{}", i + 1), i.to_string(), out);
            }
        }
        _ => out.push(Change {
            label: join_labels(labels),
            path: keys.join("."),
            old: old.map(fmt_value),
            new: new.map(fmt_value),
        }),
    }
}

/// Changed settings per config section, in page order: (heading, page, changes).
pub fn setting_changes(saved: &Config, pending: &Config) -> Vec<(&'static str, Section, Vec<Change>)> {
    // Calibration is saved live, so it is never a pending change.
    let to_value = |c: &Config| {
        let mut c = c.clone();
        c.calibration = saved.calibration.clone();
        serde_json::to_value(&c).unwrap_or(Value::Null)
    };
    let (old, new) = (to_value(saved), to_value(pending));
    let mut out = Vec::new();
    for (key, title, page) in SECTION_PAGES {
        let mut changes = Vec::new();
        walk(old.get(key), new.get(key), &mut Vec::new(), &mut vec![key.to_string()], &mut changes);
        if !changes.is_empty() {
            out.push((*title, *page, changes));
        }
    }
    // Sections added to the config later and missing from SECTION_PAGES still show up.
    let mut other = Vec::new();
    if let (Value::Object(a), Value::Object(b)) = (&old, &new) {
        for (k, v) in a.iter().filter(|(k, _)| !SECTION_PAGES.iter().any(|(s, ..)| s == k)) {
            walk(Some(v), b.get(k), &mut vec![human(k)], &mut vec![k.clone()], &mut other);
        }
    }
    if !other.is_empty() {
        out.push(("Other", Section::General, other));
    }
    out
}

/// Number of changed settings (for the "Show changes (N)" button).
pub fn change_count(saved: &Config, pending: &Config) -> usize {
    setting_changes(saved, pending).iter().map(|(_, _, c)| c.len()).sum()
}

/// Returns the page to open when one of the "Open page" buttons was clicked.
fn settings_view(ui: &mut Ui, saved: &Config, pending: &Config) -> Option<Section> {
    let sections = setting_changes(saved, pending);
    if sections.is_empty() {
        ui.weak("No unsaved changes.");
        return None;
    }
    let g = Color32::from_gray;
    let value = |v: &Option<String>, unsaved: bool| match v {
        Some(v) if unsaved => RichText::new(v).color(g(245)).background_color(g(58)),
        Some(v) => RichText::new(v).color(g(185)),
        None => RichText::new("(not there)").italics().color(g(110)),
    };
    let mut goto = None;
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        for (title, page, changes) in &sections {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.strong(*title);
                if ui.small_button("Open page").clicked() {
                    goto = Some(*page);
                }
            });
            egui::Grid::new(("setting_changes", *title)).num_columns(3).striped(true).spacing([24.0, 4.0]).show(
                ui,
                |ui| {
                    ui.weak("Setting");
                    ui.weak("Saved");
                    ui.weak("Unsaved");
                    ui.end_row();
                    for c in changes {
                        let label = if c.label.is_empty() { "(whole section)" } else { c.label.as_str() };
                        ui.label(label).on_hover_text(&c.path);
                        ui.add(egui::Label::new(value(&c.old, false)).wrap_mode(TextWrapMode::Extend));
                        ui.add(egui::Label::new(value(&c.new, true)).wrap_mode(TextWrapMode::Extend));
                        ui.end_row();
                    }
                },
            );
            ui.add_space(4.0);
            ui.separator();
        }
    });
    goto
}

/// The "Unsaved changes" window body: the view switch on top, then that view. Returns a page to
/// open when the user asked for one.
pub fn show(ui: &mut Ui, view: &mut View, saved: &Config, pending: &Config) -> Option<Section> {
    ui.horizontal(|ui| {
        ui.selectable_value(view, View::Settings, "Settings");
        ui.selectable_value(view, View::ConfigFile, "Config file");
        ui.separator();
        ui.weak("Saved on the left, unsaved on the right");
    });
    ui.separator();
    match view {
        View::Settings => settings_view(ui, saved, pending),
        View::ConfigFile => {
            file_view(ui, saved, pending);
            None
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Config file view
// ---------------------------------------------------------------------------------------------

fn file_view(ui: &mut Ui, saved: &Config, pending: &Config) {
    let (old, new) = (settings_json(saved, saved), settings_json(pending, saved));
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let rows = diff_rows(&old, &new);
    let changed: Vec<bool> = rows.iter().map(|r| matches!(r, Row::Changed(..))).collect();
    if !changed.iter().any(|c| *c) {
        ui.weak("No unsaved changes.");
        return;
    }
    // Rows within CONTEXT of a change are shown; the rest fold into "N unchanged lines".
    let mut visible = vec![false; rows.len()];
    for (k, _) in changed.iter().enumerate().filter(|(_, c)| **c) {
        for v in &mut visible[k.saturating_sub(CONTEXT)..(k + CONTEXT + 1).min(rows.len())] {
            *v = true;
        }
    }

    let g = Color32::from_gray;
    let num = |n: usize, mark: &str| RichText::new(format!("{:>4} {mark}", n + 1)).monospace().color(g(120));
    let same = |s: &str| RichText::new(s).monospace().color(g(150));
    let changed_text = |s: &str| RichText::new(s).monospace().color(g(245)).background_color(g(58));
    let label = |ui: &mut Ui, t: RichText| {
        ui.add(egui::Label::new(t).wrap_mode(TextWrapMode::Extend));
    };

    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("settings_diff").num_columns(4).striped(false).spacing([10.0, 0.0]).show(ui, |ui| {
            let mut k = 0;
            while k < rows.len() {
                if !visible[k] {
                    let start = k;
                    while k < rows.len() && !visible[k] {
                        k += 1;
                    }
                    let fold =
                        RichText::new(format!("... {} unchanged lines ...", k - start)).monospace().color(g(100));
                    ui.label("");
                    label(ui, fold.clone());
                    ui.label("");
                    label(ui, fold);
                    ui.end_row();
                    continue;
                }
                match rows[k] {
                    Row::Same(i, j) => {
                        label(ui, num(i, " "));
                        label(ui, same(old[i]));
                        label(ui, num(j, " "));
                        label(ui, same(new[j]));
                    }
                    Row::Changed(i, j) => {
                        match i {
                            Some(i) => {
                                label(ui, num(i, "-"));
                                label(ui, changed_text(old[i]));
                            }
                            None => {
                                ui.label("");
                                ui.label("");
                            }
                        }
                        match j {
                            Some(j) => {
                                label(ui, num(j, "+"));
                                label(ui, changed_text(new[j]));
                            }
                            None => {
                                ui.label("");
                                ui.label("");
                            }
                        }
                    }
                }
                ui.end_row();
                k += 1;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(a: &str, b: &str) -> Vec<Row> {
        let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
        diff_rows(&a, &b)
    }

    #[test]
    fn identical() {
        assert_eq!(rows("a\nb", "a\nb"), vec![Row::Same(0, 0), Row::Same(1, 1)]);
    }

    #[test]
    fn modified_line_pairs_up() {
        assert_eq!(rows("a\nb\nc", "a\nB\nc"), vec![Row::Same(0, 0), Row::Changed(Some(1), Some(1)), Row::Same(2, 2)]);
    }

    #[test]
    fn insert_and_delete() {
        assert_eq!(rows("a\nc", "a\nb\nc"), vec![Row::Same(0, 0), Row::Changed(None, Some(1)), Row::Same(1, 2)]);
        assert_eq!(rows("a\nb\nc", "a\nc"), vec![Row::Same(0, 0), Row::Changed(Some(1), None), Row::Same(2, 1)]);
    }

    #[test]
    fn labels() {
        assert_eq!(human("every_min"), "Every (min)");
        assert_eq!(human("unequip_before_paths"), "Unequip before paths");
        assert_eq!(human("reenter_delay_s"), "Reenter delay (s)");
        assert_eq!(human("Glitched"), "Glitched");
        assert_eq!(human("asset_ids"), "Asset IDs");
        assert_eq!(human("ignore_after_user_input_s"), "Ignore after user input (s)");
    }

    #[test]
    fn setting_changes_per_page() {
        let saved = Config::default();
        let mut pending = saved.clone();
        assert_eq!(change_count(&saved, &pending), 0);

        pending.general.vip = !saved.general.vip;
        let s = setting_changes(&saved, &pending);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "General");
        assert_eq!(s[0].2[0].label, "I own VIP");
        assert_eq!(s[0].2[0].path, "general.vip");

        // A new rule is one row ("not there" -> its fields), not one row per field.
        pending.items.biome_rules.push(Default::default());
        let s = setting_changes(&saved, &pending);
        let items = &s.iter().find(|(t, ..)| *t == "Items").unwrap().2;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Biome rule #1");
        assert_eq!(items[0].old, None);
        assert!(items[0].new.as_deref().unwrap().contains("Amount: 1"));
    }
}
