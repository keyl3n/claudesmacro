//! Reading the fishing UI from screen captures. Pure functions over [`Frame`]s, tested on real
//! captures in `tests/fixtures/fishing`.
//!
//! Measured on game version 5.052 (November 2026), Roblox windowed with a 1920x1017 client:
//! - Standing at the water shows the **Fishing** dialog above the Roll button. Its button reads
//!   **Fish** (blue outline and text) when a cast is possible and **Exit** (red outline and text)
//!   while the line is out. The dialog and the inside of the button are see-through, so the world
//!   behind tints them (a snowy island shows through clearly); the text and the outline are solid.
//! - A bite replaces the dialog with the reel minigame in the same place. The box slides down into
//!   place over about 0.4 s, so its position has to be found again on every frame. It holds a bar
//!   framed by a mid-grey outline (#808080), filled from the left in blue/cyan up to the tip, which
//!   a white arrow above the bar marks. A target zone in a random colour (about 64 px wide) drifts
//!   along it; where the fill covers the zone it is drawn in a lighter, sometimes dull colour (light
//!   red shows as beige). Each click lifts the tip about 40 px at once and it sinks about 120 px/s.
//!   A thinner bar below (light grey outline, #B3B3B3) fills white while the tip is inside the zone;
//!   a fish whose progress is at the red line when the minigame ends is caught ("You've got ...").
//!   The box, its frame lines and the empty bar are see-through too: a bright aura effect behind
//!   them turns the grey frame line pink (#B38080) and the box background red, so the frame is found
//!   by its contrast with the background next to it, not by its colour.
//! - Then a result window opens in the middle of the screen ("Fishing Failed" / the catch). It stays
//!   open, even through a character reset, until its X (top right) is clicked, and the Fishing dialog
//!   doesn't come back until then.
//! - A diamond icon with a solid white core sits right of "Click / Touch Screen to Reel" for exactly
//!   as long as the minigame runs. The waiting dialog has a similar diamond further left whose core
//!   pulses; it is outside the search area.

use crate::config::calibration::Rect;
use crate::platform::capture::{Frame, rgb_close};

/// "Fish" text and button outline (solid, the same over any background).
const FISH_TEXT: [u8; 3] = [0x78, 0x8D, 0xFF];
const FISH_OUTLINE: [u8; 3] = [0x40, 0x4D, 0x90];
/// "Exit" text and button outline.
const EXIT_TEXT: [u8; 3] = [0xFF, 0x75, 0x75];
const EXIT_OUTLINE: [u8; 3] = [0x88, 0x40, 0x42];

/// How far from the calibrated point the reel icon may be (calibration error, other window sizes).
pub const ICON_SEARCH: i32 = 16;
/// How far above/below the calibrated reel bar region the bar outline is searched for.
const BAR_SEARCH_Y: i32 = 30;

/// State of the fishing dialog's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// "Fish": ready to cast.
    Fish,
    /// "Exit": the line is out, waiting for a bite.
    Exit,
    /// No fishing dialog at the calibrated button (not at the water, or the minigame is open).
    Hidden,
}

impl Dialog {
    pub fn label(self) -> &'static str {
        match self {
            Dialog::Fish => "Fish button",
            Dialog::Exit => "Exit button (line out)",
            Dialog::Hidden => "no fishing dialog",
        }
    }
}

/// Outline of the reel bar (screen coordinates of the grey frame lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarGeom {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// One reading of the reel minigame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarRead {
    /// Tip of the fill (x of the white arrow above the bar).
    pub tip: Option<i32>,
    /// Target zone, inclusive x range.
    pub zone: Option<(i32, i32)>,
    /// Catch progress: 1.0 = the white bar reached the red line.
    pub progress: Option<f32>,
}

fn px(f: &Frame, x: i32, y: i32) -> Option<[u8; 3]> {
    f.pixel(x, y)
}

fn max3(p: [u8; 3]) -> u8 {
    p[0].max(p[1]).max(p[2])
}

fn min3(p: [u8; 3]) -> u8 {
    p[0].min(p[1]).min(p[2])
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
}

/// Area around the calibrated Fish button point that [`button_state`] looks at (the whole button
/// when the point is anywhere on it).
pub fn button_rect(cast: (i32, i32)) -> Rect {
    Rect::new(cast.0 - 90, cast.1 - 16, 181, 33)
}

/// Which button the fishing dialog shows at the calibrated Fish button point: its text colour and
/// its outline colour both have to be there, but only as thin lines. Snow at dusk is the outline colour all over.
pub fn button_state(f: &Frame, cast: (i32, i32)) -> Dialog {
    let r = button_rect(cast);
    let mut n = [0u32; 4]; // fish text, fish outline, exit text, exit outline
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            let Some(p) = px(f, x, y) else { continue };
            for (i, (c, tol)) in
                [(FISH_TEXT, 24), (FISH_OUTLINE, 16), (EXIT_TEXT, 24), (EXIT_OUTLINE, 16)].into_iter().enumerate()
            {
                if rgb_close(p, c, tol) {
                    n[i] += 1;
                }
            }
        }
    }
    let few = (r.w * r.h / 8) as u32;
    let fish = (15..few).contains(&n[0]) && (10..few).contains(&n[1]);
    let exit = (15..few).contains(&n[2]) && (10..few).contains(&n[3]);
    match (fish, exit) {
        (true, false) => Dialog::Fish,
        (false, true) => Dialog::Exit,
        _ => Dialog::Hidden,
    }
}

/// Area [`reel_icon`] needs around the calibrated reel icon point.
pub fn icon_rect(probe: (i32, i32)) -> Rect {
    let m = ICON_SEARCH + 8;
    Rect::new(probe.0 - m, probe.1 - m, 2 * m + 1, 2 * m + 1)
}

/// Screen position of the reel icon's white core near `probe`, if the minigame is open.
/// The core is a solid white blob with the icon's hollow (not light; dark unless a glow shows
/// through) on all four sides, which thin white lines (window frames, text) and big white areas
/// (snow, sky) don't have.
pub fn reel_icon(f: &Frame, probe: (i32, i32)) -> Option<(i32, i32)> {
    let white = |x: i32, y: i32| px(f, x, y).is_some_and(|p| min3(p) >= 245);
    let dark = |x: i32, y: i32| px(f, x, y).is_some_and(|p| min3(p) < 0x80);
    // At least 2 of the pixels 3..=6 steps away in a direction aren't light.
    let hollow = |x: i32, y: i32, dx: i32, dy: i32| (3..=6).filter(|d| dark(x + dx * d, y + dy * d)).count() >= 2;
    for y in probe.1 - ICON_SEARCH..=probe.1 + ICON_SEARCH {
        for x in probe.0 - ICON_SEARCH..=probe.0 + ICON_SEARCH {
            if white(x, y)
                && white(x + 1, y)
                && white(x, y + 1)
                && white(x + 1, y + 1)
                && hollow(x - 1, y, -1, 0)
                && hollow(x + 2, y, 1, 0)
                && hollow(x, y - 1, 0, -1)
                && hollow(x, y + 2, 0, 1)
            {
                return Some((x, y));
            }
        }
    }
    None
}

/// Area to capture for [`locate_bar`] / [`read_bar`] around the calibrated reel bar region (the
/// arrow above it and the progress bar below included).
pub fn bar_rect(region: Rect) -> Rect {
    Rect::new(region.x - 24, region.y - BAR_SEARCH_Y - 16, region.w + 48, region.h + 2 * BAR_SEARCH_Y + 16 + 50)
}

/// One capture that covers both the reel icon and the reel bar.
pub fn reel_rect(probe: (i32, i32), region: Rect) -> Rect {
    union(icon_rect(probe), bar_rect(region))
}

/// A frame line pixel at (x, y): light, and brighter in every channel than the box background
/// `side` rows away (above the top line, below the bottom line). The lines are see-through, so a
/// lit background tints them (#808080 reads #B38080 over a red glow); the contrast stays.
fn frame_px(f: &Frame, x: i32, y: i32, side: i32) -> bool {
    match (px(f, x, y), px(f, x, y + side)) {
        (Some(p), Some(b)) => min3(p) >= 0x60 && (0..3).all(|c| p[c] as i32 >= b[c] as i32 + 0x30),
        _ => false,
    }
}

/// Most of row `y` between `x0` and `x1` is a frame line (see [`frame_px`]).
fn frame_row(f: &Frame, y: i32, x0: i32, x1: i32, side: i32) -> bool {
    let (mut n, mut hit) = (0, 0);
    for x in (x0..=x1).step_by(3) {
        if px(f, x, y).is_some() {
            n += 1;
            if frame_px(f, x, y, side) {
                hit += 1;
            }
        }
    }
    n > 10 && hit * 100 >= n * 85
}

/// Ends of the frame line on row `y` that passes through `x` (gaps of up to 2 px allowed).
fn line_ends(f: &Frame, y: i32, x: i32, side: i32) -> (i32, i32) {
    let hit = |x: i32| frame_px(f, x, y, side);
    let (mut l, mut r) = (x, x);
    while let Some(d) = (1..=3).find(|d| hit(l - d)) {
        l -= d;
    }
    while let Some(d) = (1..=3).find(|d| hit(r + d)) {
        r += d;
    }
    (l, r)
}

/// Find the reel bar's frame near the calibrated region: a top line standing out from the box
/// background above it and, 15-35 px lower, a bottom line standing out from the background below
/// it. Rows inside the bar (fill, zone, empty) are never light and brighter than both neighbours.
pub fn locate_bar(f: &Frame, region: Rect) -> Option<BarGeom> {
    let (x0, x1) = (region.x + 8, region.x + region.w - 9);
    let mut y = region.y - BAR_SEARCH_Y;
    while y <= region.y + region.h + BAR_SEARCH_Y {
        if frame_row(f, y, x0, x1, -2) {
            let top = y;
            if let Some(bottom) = (top + 15..=top + 35).find(|&b| frame_row(f, b, x0, x1, 2)) {
                let (left, right) = line_ends(f, top, (x0 + x1) / 2, -2);
                if right - left >= region.w / 2 {
                    return Some(BarGeom { left, right, top, bottom });
                }
            }
        }
        y += 1;
    }
    None
}

/// Longest run of `hit` columns in `xs`, merging gaps of up to `gap` pixels.
fn longest_run(xs: &[i32], gap: i32) -> Option<(i32, i32)> {
    let mut best: Option<(i32, i32)> = None;
    let mut cur: Option<(i32, i32)> = None;
    for &x in xs {
        cur = match cur {
            Some((s, e)) if x - e <= gap + 1 => Some((s, x)),
            Some(run) => {
                if best.is_none_or(|b| run.1 - run.0 > b.1 - b.0) {
                    best = Some(run);
                }
                Some((x, x))
            }
            None => Some((x, x)),
        };
    }
    if let Some(run) = cur
        && best.is_none_or(|b| run.1 - run.0 > b.1 - b.0)
    {
        best = Some(run);
    }
    best
}

/// Read the tip, the target zone and the catch progress.
pub fn read_bar(f: &Frame, g: &BarGeom) -> BarRead {
    // Tip: the white arrow in the rows above the bar.
    let cols: Vec<i32> = (g.left - 6..=g.right + 6)
        .filter(|&x| (g.top - 14..=g.top - 2).any(|y| px(f, x, y).is_some_and(|p| min3(p) >= 200)))
        .collect();
    let tip = (!cols.is_empty()).then(|| cols.iter().sum::<i32>() / cols.len() as i32);

    // Zone, on two rows near the top of the bar: the timer digits and "Ready!" cover the rows
    // from 6 px below the top line down to the bottom line.
    let zone_row = |y: i32| tip.and_then(|t| zone_on_row(f, g, y, t));
    let zone = match (zone_row(g.top + 2), zone_row(g.top + 4)) {
        (Some(a), Some(b)) if a.0 <= b.1 && b.0 <= a.1 => Some((a.0.min(b.0), a.1.max(b.1))),
        (Some(a), Some(b)) => Some(if a.1 - a.0 >= b.1 - b.0 { a } else { b }),
        (a, b) => a.or(b),
    };

    BarRead { tip, zone, progress: read_progress(f, g) }
}

/// A pixel's colour if it's part of the fill or the zone; `None` for the empty bar and the timer
/// digits (white with grey edges). The empty bar is see-through and shows a dimmed copy of what's
/// behind the box, so a pixel only counts when it is clearly brighter than `bg` (the box background
/// just below the bar, in the same column) would leave it.
fn bar_colour(p: [u8; 3], bg: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let bg = bg.unwrap_or([0, 0, 0]);
    let stands_out = (0..3).any(|c| p[c] as i32 - bg[c] as i32 * 3 / 5 >= 0x28);
    (max3(p) >= 0x40 && min3(p) < 0xC0 && max3(p) - min3(p) >= 20 && stands_out).then_some(p)
}

/// The target zone on bar row `y`, given the tip. The fill runs from the bar's left end to the tip,
/// and where it covers the zone the zone is drawn in a lighter (sometimes dull) colour instead:
/// - colour right after the tip: the tip is inside the zone; it reaches left over the covered
///   colour (the colour just behind the tip) and right until the bar is empty;
/// - empty right after the tip: the colour just behind the tip is the fill, and the zone is the
///   longest coloured stretch that isn't the fill (ahead of the tip, or covered behind it).
fn zone_on_row(f: &Frame, g: &BarGeom, y: i32, tip: i32) -> Option<(i32, i32)> {
    let (lo, hi) = (g.left + 2, g.right - 2);
    let col = |x: i32| px(f, x, y).and_then(|p| bar_colour(p, px(f, x, g.bottom + 3)));
    // The fill ends where the arrow points (within a pixel). Take one pixel, not an average: a zone
    // edge right behind the tip would blend two colours into one that matches neither.
    let behind = (tip - 4..tip).rev().filter(|&x| x >= lo).find_map(col);
    let ahead = (tip + 2..=(tip + 6).min(hi)).filter(|&x| col(x).is_some()).count() >= 3;
    if ahead {
        let mut zr = tip;
        let mut miss = 0;
        for x in tip + 1..=hi {
            if col(x).is_some() {
                zr = x;
                miss = 0;
            } else {
                miss += 1;
                if miss > 6 {
                    break;
                }
            }
        }
        let mut zl = tip;
        if let Some(covered) = behind {
            let mut miss = 0;
            for x in (lo..tip).rev() {
                if col(x).is_some_and(|c| rgb_close(c, covered, 36)) {
                    zl = x;
                    miss = 0;
                } else {
                    miss += 1;
                    if miss > 3 {
                        break;
                    }
                }
            }
        }
        // The tip sitting just below the zone looks the same, except that the "covered" colour
        // then is the fill and reaches much further left than any zone is wide.
        if zr - zl > (hi - lo) * 3 / 10 {
            zl = (tip + 2..=zr).find(|&x| col(x).is_some()).unwrap_or(tip);
        }
        return (zr - zl >= 10).then_some((zl, zr));
    }
    let xs: Vec<i32> =
        (lo..=hi).filter(|&x| col(x).is_some_and(|c| !behind.is_some_and(|b| rgb_close(c, b, 36)))).collect();
    longest_run(&xs, 6).filter(|(s, e)| e - s >= 10)
}

/// Area around the calibrated close point that [`result_close`] looks at.
pub fn close_rect(close: (i32, i32)) -> Rect {
    Rect::new(close.0 - 20, close.1 - 20, 41, 41)
}

/// Where the X that closes the fishing result window is, if that window is open near the
/// calibrated close point: a light centre with light arms on the four diagonals and nothing light
/// straight left, right, above or below it.
pub fn result_close(f: &Frame, close: (i32, i32)) -> Option<(i32, i32)> {
    let light = |x: i32, y: i32| px(f, x, y).is_some_and(|p| min3(p) >= 180);
    let arm = |x: i32, y: i32, dx: i32, dy: i32| (3..=5).any(|d| light(x + dx * d, y + dy * d));
    for y in close.1 - 12..=close.1 + 12 {
        for x in close.0 - 12..=close.0 + 12 {
            if light(x, y)
                && light(x + 1, y)
                && light(x, y + 1)
                && light(x + 1, y + 1)
                && arm(x, y, -1, -1)
                && arm(x + 1, y, 1, -1)
                && arm(x, y + 1, -1, 1)
                && arm(x + 1, y + 1, 1, 1)
                && !light(x - 5, y)
                && !light(x + 6, y)
                && !light(x, y - 5)
                && !light(x, y + 6)
            {
                return Some((x, y));
            }
        }
    }
    None
}

/// White fill of the progress bar below, relative to its red line.
fn read_progress(f: &Frame, g: &BarGeom) -> Option<f32> {
    let (x0, x1) = (g.left + 30, g.right - 30);
    // The line covers two rows, a faint one and the real one below it. On a bright background enough of the faint one
    // stands out to pass for the line, but it has gaps.
    let hits = |y: i32| (x0..=x1).step_by(3).filter(|&x| frame_px(f, x, y, -2)).count();
    let first = (g.bottom + 12..=g.bottom + 40).find(|&y| frame_row(f, y, x0, x1, -2))?;
    let top = if hits(first + 1) > hits(first) { first + 1 } else { first };
    let bottom = (top + 6..=top + 20).find(|&y| frame_row(f, y, x0, x1, 2))?;
    let y = (top + bottom) / 2;
    let (left, right) = line_ends(f, top, (x0 + x1) / 2, -2);
    let red = (left..=right).find(|&x| px(f, x, y).is_some_and(|p| p[0] >= 150 && p[1] < 90 && p[2] < 90))?;
    let white = (left + 1..red).take_while(|&x| px(f, x, y).is_some_and(|p| min3(p) >= 235)).count();
    let span = (red - left - 1).max(1);
    Some(white as f32 / span as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Most fixtures are client x 740..1200, y 690..800 of a 1920x1017 windowed client; the
    /// `result_*` / `close_*` ones are x 1060..1160, y 280..360 (around the result window's X).
    fn fixture(name: &str) -> Frame {
        let origin = if name.starts_with("result_") || name.starts_with("close_") { (1060, 280) } else { (740, 690) };
        let bytes = match name {
            "fish" => &include_bytes!("../../tests/fixtures/fishing/fish.png")[..],
            "exit" => &include_bytes!("../../tests/fixtures/fishing/exit.png")[..],
            "exit_dim" => &include_bytes!("../../tests/fixtures/fishing/exit_dim.png")[..],
            "ready" => &include_bytes!("../../tests/fixtures/fishing/ready.png")[..],
            "reel_below" => &include_bytes!("../../tests/fixtures/fishing/reel_below.png")[..],
            "reel_inside" => &include_bytes!("../../tests/fixtures/fishing/reel_inside.png")[..],
            "reel_above" => &include_bytes!("../../tests/fixtures/fishing/reel_above.png")[..],
            "reel_red" => &include_bytes!("../../tests/fixtures/fishing/reel_red.png")[..],
            "reel_empty" => &include_bytes!("../../tests/fixtures/fishing/reel_empty.png")[..],
            "gone" => &include_bytes!("../../tests/fixtures/fishing/gone.png")[..],
            "world" => &include_bytes!("../../tests/fixtures/fishing/world.png")[..],
            "fish_bright" => &include_bytes!("../../tests/fixtures/fishing/fish_bright.png")[..],
            "exit_red" => &include_bytes!("../../tests/fixtures/fishing/exit_red.png")[..],
            "ready_beige" => &include_bytes!("../../tests/fixtures/fishing/ready_beige.png")[..],
            "reel_full" => &include_bytes!("../../tests/fixtures/fishing/reel_full.png")[..],
            "reel_glow" => &include_bytes!("../../tests/fixtures/fishing/reel_glow.png")[..],
            "result_failed" => &include_bytes!("../../tests/fixtures/fishing/result_failed.png")[..],
            "close_snow" => &include_bytes!("../../tests/fixtures/fishing/close_snow.png")[..],
            "close_aura" => &include_bytes!("../../tests/fixtures/fishing/close_aura.png")[..],
            "snow_dawn" => &include_bytes!("../../tests/fixtures/fishing/snow_dawn.png")[..],
            "snow_dusk" => &include_bytes!("../../tests/fixtures/fishing/snow_dusk.png")[..],
            _ => panic!("no fixture {name}"),
        };
        let img = image::load_from_memory(bytes).unwrap().to_rgb8();
        let mut bgra = Vec::with_capacity((img.width() * img.height() * 4) as usize);
        for p in img.pixels() {
            bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        Frame { rect: Rect::new(origin.0, origin.1, img.width() as i32, img.height() as i32), bgra }
    }

    /// `fish_bright` is the Fish button over a snowy island showing through the dialog; `exit_red`,
    /// `ready_beige` (light red zone drawn beige) and `reel_full` (caught) are from another day.
    const ALL: [&str; 16] = [
        "fish",
        "fish_bright",
        "exit",
        "exit_dim",
        "exit_red",
        "ready",
        "ready_beige",
        "reel_below",
        "reel_inside",
        "reel_above",
        "reel_red",
        "reel_empty",
        "reel_full",
        "reel_glow",
        "gone",
        "world",
    ];
    /// `reel_glow` has a bright red aura effect right behind the see-through box.
    const REEL: [&str; 9] = [
        "ready",
        "ready_beige",
        "reel_below",
        "reel_inside",
        "reel_above",
        "reel_red",
        "reel_empty",
        "reel_full",
        "reel_glow",
    ];

    /// The 1920x1080 windowed preset before v0.4.2 (client coordinates on this window), which is
    /// what calibrations made with it still hold: the icon point and the bar region are 6-12 px
    /// too high.
    const OLD_PROBE: (i32, i32) = (1175, 780);
    const OLD_BAR: Rect = Rect { x: 759, y: 700, w: 407, h: 28 };
    /// The corrected values.
    const NEW_PROBE: (i32, i32) = (1177, 786);
    const NEW_BAR: Rect = Rect { x: 759, y: 712, w: 404, h: 20 };
    const CAST: (i32, i32) = (846, 777);

    #[test]
    fn button_state_tells_fish_exit_and_nothing_apart() {
        for name in ALL {
            let want = match name {
                "fish" | "fish_bright" => Dialog::Fish,
                "exit" | "exit_dim" | "exit_red" => Dialog::Exit,
                _ => Dialog::Hidden,
            };
            assert_eq!(button_state(&fixture(name), CAST), want, "{name}");
        }
    }

    #[test]
    fn reel_icon_only_while_the_minigame_runs() {
        for probe in [OLD_PROBE, NEW_PROBE] {
            for name in ALL {
                let found = reel_icon(&fixture(name), probe);
                assert_eq!(found.is_some(), REEL.contains(&name), "{name} at {probe:?}: {found:?}");
                if let Some((x, y)) = found {
                    assert!((1174..=1178).contains(&x) && (783..=788).contains(&y), "{name}: {x},{y}");
                }
            }
        }
    }

    #[test]
    fn bar_is_found_from_old_and_new_calibration() {
        let want = BarGeom { left: 757, right: 1162, top: 711, bottom: 732 };
        for region in [OLD_BAR, NEW_BAR] {
            for name in REEL {
                let g = locate_bar(&fixture(name), region).unwrap_or_else(|| panic!("{name} {region:?}"));
                // `ready_beige` was taken while the box was still sliding into place.
                if name != "ready_beige" {
                    assert_eq!(g, want, "{name} {region:?}");
                }
            }
            for name in ["fish", "fish_bright", "exit", "exit_dim", "exit_red", "gone", "world"] {
                assert_eq!(locate_bar(&fixture(name), region), None, "{name}");
            }
        }
    }

    fn read(name: &str) -> BarRead {
        let f = fixture(name);
        let g = locate_bar(&f, NEW_BAR).unwrap();
        read_bar(&f, &g)
    }

    fn near(a: i32, b: i32, tol: i32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn reads_tip_zone_and_progress() {
        // (fixture, tip, zone start, zone end, progress) measured by hand on the captures.
        let cases = [
            ("ready", 960, 927, 993, 0.0),
            ("reel_below", 787, 877, 940, 0.0),
            ("reel_inside", 880, 860, 924, 52.0 / 305.0),
            ("reel_above", 860, 781, 845, 114.0 / 305.0),
            ("reel_red", 892, 997, 1061, 8.0 / 305.0),
            ("reel_empty", 758, 891, 954, 0.0),
            ("ready_beige", 959, 930, 993, 0.0),
            ("reel_glow", 887, 944, 1006, 0.0),
        ];
        for (name, tip, zl, zr, progress) in cases {
            let r = read(name);
            let t = r.tip.unwrap_or_else(|| panic!("{name}: no tip"));
            assert!(near(t, tip, 3), "{name}: tip {t} want {tip}");
            let (a, b) = r.zone.unwrap_or_else(|| panic!("{name}: no zone"));
            assert!(near(a, zl, 4) && near(b, zr, 4), "{name}: zone {a}..{b} want {zl}..{zr}");
            let p = r.progress.unwrap_or_else(|| panic!("{name}: no progress"));
            assert!((p - progress).abs() < 0.03, "{name}: progress {p} want {progress}");
        }
    }

    /// Run the readers over a folder of screen captures and print one line per change of state:
    /// `FISHING_FRAMES=<folder> cargo test -p sols-core scan_capture_folder -- --ignored --nocapture`.
    /// Optional: `FISHING_PREFIX` (file name prefix, default `crop_`), `FISHING_ORIGIN` (client
    /// position of the captures' top-left corner, default `560,560`), `FISHING_FROM` / `FISHING_TO`
    /// (file name range).
    #[test]
    #[ignore]
    fn scan_capture_folder() {
        let dir = std::env::var("FISHING_FRAMES").expect("set FISHING_FRAMES");
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        let prefix = env("FISHING_PREFIX", "crop_");
        let (from, to) = (env("FISHING_FROM", ""), env("FISHING_TO", "~"));
        let origin: Vec<i32> = env("FISHING_ORIGIN", "560,560").split(',').map(|v| v.parse().unwrap()).collect();
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy();
                    n.starts_with(&prefix) && *n >= *from && *n <= *to
                })
            })
            .collect();
        files.sort();
        let mut last = String::new();
        for path in files {
            let img = image::open(&path).unwrap().to_rgb8();
            let mut bgra = Vec::new();
            for p in img.pixels() {
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
            let f = Frame { rect: Rect::new(origin[0], origin[1], img.width() as i32, img.height() as i32), bgra };
            let icon = reel_icon(&f, OLD_PROBE).is_some();
            let bar = locate_bar(&f, OLD_BAR);
            let state = format!("{:?} icon={icon} bar={}", button_state(&f, CAST), bar.is_some());
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            if let Some(g) = bar {
                let r = read_bar(&f, &g);
                println!("{name} {state} {g:?} tip={:?} zone={:?} progress={:?}", r.tip, r.zone, r.progress);
            } else if state != last {
                println!("{name} {state}");
            }
            last = state;
        }
    }

    /// Prints every full screenshot of a folder (the game window or the monitor, 1920 px wide) that
    /// shows a result window, the Fishing dialog or the minigame:
    /// `FISHING_SHOTS=<folder> cargo test -p sols-core scan_screenshots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn scan_screenshots() {
        let dir = std::env::var("FISHING_SHOTS").expect("set FISHING_SHOTS");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "png")) {
            let Ok(img) = image::open(path) else { continue };
            let img = img.to_rgb8();
            if img.width() != 1920 {
                continue;
            }
            let mut bgra = Vec::new();
            for p in img.pixels() {
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
            let top = if img.height() >= 1080 { -23 } else { 0 };
            let f = Frame { rect: Rect::new(0, top, img.width() as i32, img.height() as i32), bgra };
            let (x, button) = (result_close(&f, (1108, 314)), button_state(&f, CAST));
            let reel = reel_icon(&f, NEW_PROBE).is_some() && locate_bar(&f, NEW_BAR).is_some();
            println!("{} x={x:?} button={button:?} reel={reel}", path.file_name().unwrap().to_string_lossy());
        }
    }

    #[test]
    fn result_window_close_button() {
        // Calibrated close point from the windowed preset (client coordinates); the X is at 1109,315.
        let close = (1108, 314);
        let (x, y) = result_close(&fixture("result_failed"), close).expect("Fishing Failed window");
        assert!((1108..=1110).contains(&x) && (314..=316).contains(&y), "{x},{y}");
        for name in ["close_snow", "close_aura"] {
            assert_eq!(result_close(&fixture(name), close), None, "{name}");
        }
    }

    /// The last frame of a reel that caught a fish ("You've got Rusty Can..." followed).
    #[test]
    fn full_progress_bar_reads_as_caught() {
        let p = read("reel_full").progress.unwrap();
        assert!(p >= 0.99, "{p}");
    }

    #[test]
    fn longest_run_merges_small_gaps() {
        assert_eq!(longest_run(&[1, 2, 3, 10, 11, 12, 13, 14, 30], 2), Some((10, 14)));
        assert_eq!(longest_run(&[1, 2, 4, 5, 7], 1), Some((1, 7)));
        assert_eq!(longest_run(&[], 3), None);
    }

    /// Reels in front of sunny grass and snow, from the client of another monitor.
    #[test]
    fn progress_in_front_of_a_bright_background() {
        let bar = BarGeom { left: 2677, right: 3082, top: 734, bottom: 755 };
        for (png, expected) in [
            (&include_bytes!("../../tests/fixtures/fishing/reel_grass_full.png")[..], 1.0),
            (&include_bytes!("../../tests/fixtures/fishing/reel_snow_empty.png")[..], 0.0),
            (&include_bytes!("../../tests/fixtures/fishing/reel_snow_full.png")[..], 1.0),
        ] {
            let f = crate::platform::capture::frame_from_png(png, (2655, 677)).unwrap();
            let p = read_progress(&f, &bar).unwrap();
            assert!((p - expected).abs() < 0.03, "{p} instead of {expected}");
        }
    }

    /// Snow has the colour of the Fish button's outline at dusk, and nearly that of its text in other light.
    #[test]
    fn snow_is_not_a_fish_button() {
        for name in ["snow_dawn", "snow_dusk"] {
            let mut f = fixture(name);
            assert_eq!(button_state(&f, CAST), Dialog::Hidden, "{name}");
            // With a patch of it in the text's colour.
            for y in 75..100 {
                for x in 60..120 {
                    let i = ((y * f.rect.w + x) * 4) as usize;
                    f.bgra[i..i + 3].copy_from_slice(&[FISH_TEXT[2], FISH_TEXT[1], FISH_TEXT[0]]);
                }
            }
            assert_eq!(button_state(&f, CAST), Dialog::Hidden, "{name}");
        }
    }
}
