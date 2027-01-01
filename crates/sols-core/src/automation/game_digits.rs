//! Reads the game's numbers (your Fish Points and the total on the shop's buy button, your Coins and
//! the price of a storage upgrade) by the shapes of their digits.
//!
//! OCR doesn't know the game's font: it read 33,635 as 33,835 and 33,135 as "aana5", and took 11,825
//! for 25 once, which counted as proof of a purchase that never happened. The game always draws a digit
//! the same way, so comparing shapes is certain where OCR guesses. A number with anything unclear in
//! it isn't read at all.

use crate::platform::capture::Frame;

/// The digits as the game draws them, from the top row to the bottom one. Strokes that digits share are in
/// the same place in all of them, so two digits only differ where it matters. The 5 of the coin counter
/// has its middle bar a little lower than the one in the shop, and so does the 3 on Fischl's price buttons.
const DIGITS: [(char, &str); 12] = [
    (
        '0',
        ".###########. ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '1',
        "####### ...#### ...#### ...#### ...#### ...#### ...#### ...#### ...#### ...#### ...#### \
         ...#### ...#### ...####",
    ),
    (
        '2',
        ".###########. ####.....#### ####.....#### ####.....#### ####.....#### ........####. \
         .......#####. ......#####.. .....#####... ....#####.... ...####...... .#####....... \
         ######....... #############",
    ),
    (
        '3',
        ".###########. ####.....#### ####.....#### ####.....#### .........#### .........#### \
         .....#######. .........#### .........#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '3',
        ".###########. ####.....#### ####.....#### ####.....#### .........#### .........#### \
         .........#### .....######## .........#### .........#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '4',
        "......####..... .....####...... .....####...... ....####....... ...####........ \
         ...####........ ..####......... .####....###... .####....###... ####.....###... \
         ############### .........###... .........###... .........###...",
    ),
    (
        '5',
        "############# ####......... ####......... ####......... ####......... ############. \
         .........#### .........#### .........#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '5',
        "############# ####......... ####......... ####......... ####......... ####......... \
         ############. .........#### .........#### .........#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '6',
        ".###########. ####.....#### ####.....#### ####.....#### ####......... ####......... \
         ############. ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '7',
        "############ ........#### ........#### .......####. .......####. ......####.. \
         ......####.. .....####... .....####... ....####.... ....####.... ...####..... \
         ...####..... ..####......",
    ),
    (
        '8',
        ".###########. ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         .###########. ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
    (
        '9',
        ".###########. ####.....#### ####.....#### ####.....#### ####.....#### ####.....#### \
         ####.....#### .############ .........#### .........#### ####.....#### ####.....#### \
         ####.....#### .###########.",
    ),
];

/// The digits of small text, where a stroke is hardly wider than a pixel and the middle bars are in other
/// places than above. Drawn with the game's font (Sarpanch Bold) at three times the size of the tab names;
/// each row with how often it repeats.
const SMALL_DIGITS: [(char, &[(usize, &str)]); 10] = [
    (
        '0',
        &[
            (1, ".###################."),
            (1, "#####################"),
            (20, "######.........######"),
            (1, "#####################"),
            (1, ".###################."),
        ],
    ),
    ('1', &[(2, "###########"), (22, ".....######")]),
    (
        '2',
        &[
            (1, ".###################."),
            (1, "#####################"),
            (6, "######.........######"),
            (2, "..............#######"),
            (1, ".............#######."),
            (1, "...........#########."),
            (1, "..........#########.."),
            (1, ".........#########..."),
            (1, "........########....."),
            (1, ".......########......"),
            (1, "......########......."),
            (1, ".....########........"),
            (1, "....########........."),
            (1, "...########.........."),
            (1, "..########..........."),
            (1, ".########............"),
            (2, "#####################"),
        ],
    ),
    (
        '3',
        &[
            (1, ".###################."),
            (1, "#####################"),
            (5, "######.........######"),
            (1, "#####..........######"),
            (3, "...............######"),
            (2, "........############."),
            (4, "...............######"),
            (5, "######.........######"),
            (1, "#####################"),
            (1, ".###################."),
        ],
    ),
    (
        '4',
        &[
            (1, "...........######........"),
            (1, "..........#######........"),
            (1, "..........######........."),
            (1, ".........######.........."),
            (1, "........#######.........."),
            (1, "........######..........."),
            (1, ".......#######..........."),
            (1, "......#######............"),
            (1, "......######............."),
            (1, ".....#######............."),
            (1, ".....######.............."),
            (1, "....######.....######...."),
            (1, "...#######.....######...."),
            (1, "...######......######...."),
            (1, "..#######......######...."),
            (1, ".#######.......######...."),
            (1, ".######........######...."),
            (1, "#######........######...."),
            (2, "#########################"),
            (4, "...............######...."),
        ],
    ),
    (
        '5',
        &[
            (2, "####################."),
            (7, "######..............."),
            (1, "###################.."),
            (1, "####################."),
            (1, "..............#######"),
            (4, "...............######"),
            (5, "######.........######"),
            (1, "######........#######"),
            (1, "####################."),
            (1, ".##################.."),
        ],
    ),
    (
        '6',
        &[
            (1, ".##################.."),
            (1, "####################."),
            (5, "######........######."),
            (3, "######..............."),
            (1, "###################.."),
            (1, "####################."),
            (10, "######.........######"),
            (1, "####################."),
            (1, ".##################.."),
        ],
    ),
    (
        '7',
        &[
            (2, "####################"),
            (1, ".............#######"),
            (1, ".............######."),
            (1, "............#######."),
            (1, "............######.."),
            (1, "...........#######.."),
            (1, "...........######..."),
            (1, "..........#######..."),
            (1, "..........######...."),
            (1, ".........#######...."),
            (1, ".........######....."),
            (1, "........#######....."),
            (2, "........######......"),
            (1, ".......#######......"),
            (1, ".......######......."),
            (1, "......#######......."),
            (1, "......######........"),
            (1, ".....#######........"),
            (1, ".....######........."),
            (1, "....#######........."),
            (1, "....######.........."),
            (1, "...#######.........."),
        ],
    ),
    (
        '8',
        &[
            (1, ".##################.."),
            (1, "####################."),
            (1, "######........#######"),
            (7, "######.........######"),
            (1, "######........#######"),
            (2, ".###################."),
            (1, "######........#######"),
            (7, "######.........######"),
            (1, "######........#######"),
            (1, "####################."),
            (1, ".##################.."),
        ],
    ),
    (
        '9',
        &[
            (1, "..##################."),
            (1, ".####################"),
            (10, "######.........######"),
            (1, ".####################"),
            (1, "..###################"),
            (3, "...............######"),
            (5, ".######........######"),
            (1, ".####################"),
            (1, "..##################."),
        ],
    ),
];

/// Shapes are compared on a grid of this many columns and rows, whatever their size on screen.
const COLS: usize = 10;
const ROWS: usize = 12;
/// The most a shape may differ from a digit (0 = the same, 1 = the opposite).
const MAX_DIFFERENCE: f32 = 0.2;
/// How clearly it has to be that digit and no other, going only by where the two differ (1 = exactly
/// like the one, 0 = halfway between them). An 8 and a 6 differ in a single stroke.
const MIN_LEAD: f32 = 0.35;
/// The most that small text may differ from the digits it's read as, by pixel of their boxes.
const MAX_SMALL_DIFFERENCE: f32 = 0.24;
/// The most ink a row in the middle of a 0 may have. All an 8 has more is a thin bar there, which is faint
/// when it lies between two rows of pixels.
const MAX_IN_ZERO: f32 = 0.2;
/// Weaker ink than this isn't text, not even dimmed behind Confirm Purchase.
const MIN_INK: i32 = 60;

/// The color a number is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Fish Points
    Blue,
    /// Points
    Purple,
    /// Coins
    Gold,
    /// The names of tabs: white, or pale violet on the open one.
    White,
}

impl Ink {
    /// How much more of this color a pixel has than the background.
    fn of(self, pixel: [u8; 3], background: [u8; 3]) -> i32 {
        let ([r, g, b], [back_r, back_g, back_b]) = (pixel.map(i32::from), background.map(i32::from));
        match self {
            Ink::Blue => (b - r) - (back_b - back_r).max(0),
            // Between violet and purple. Only the green stays away from the blue in both.
            Ink::Purple => (b - g) - (back_b - back_g).max(0),
            // From pale yellow at the top to orange at the bottom, and paler in some biomes: only the red
            // stays the same. Having less blue tells it from something white.
            Ink::Gold => (r - back_r).min(4 * (r - b)),
            // The violet gets darker towards the bottom, but keeps its blue.
            Ink::White => b - back_b,
        }
    }
}

/// A connected shape: its box in the frame.
#[derive(Clone, Copy, Debug)]
struct Shape {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Shape {
    fn surrounds(&self, o: &Shape) -> bool {
        self.x < o.x && self.y < o.y && self.x + self.w > o.x + o.w && self.y + self.h > o.y + o.h
    }

    /// Wider than any digit: a box or a line.
    fn is_wide(&self) -> bool {
        self.w * 2 > self.h * 3
    }

    /// An icon (a ring with something in it), going by one of the shapes inside. A speck inside a 0
    /// doesn't make it one.
    fn is_icon_around(&self, o: &Shape) -> bool {
        self.surrounds(o) && !self.is_wide() && o.h * 4 >= self.h
    }
}

/// The number written in `color` in `frame` (10 or more), with or without its icon before it.
pub fn read_number(frame: &Frame, color: Ink) -> Option<u64> {
    let (w, h) = (frame.width(), frame.height());
    let background = frame.median_rgb();
    let ink = |x: i32, y: i32| frame.local(x, y).map_or(0, |p| color.of(p, background));
    let full = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| ink(x, y)).max()?;
    if full < MIN_INK {
        return None;
    }
    // The edges are blurred; this makes them as sharp as the digits above.
    let coverage = |x: i32, y: i32| (ink(x, y) as f32 / full as f32 * 2.0 - 0.5).clamp(0.0, 1.0);
    let is_empty_inside = |s: &Shape| {
        let (from, to) = (s.x + s.w * 2 / 5, s.x + s.w - s.w * 2 / 5);
        (s.y + s.h / 4..s.y + s.h - s.h / 4)
            .all(|y| (from..to).map(|x| ink(x, y)).sum::<i32>() as f32 <= MAX_IN_ZERO * (full * (to - from)) as f32)
    };
    let mut shapes = shapes(w, h, |x, y| ink(x, y) * 2 >= full);
    // What isn't part of a number: specks, the button's box or a piece of it, and the icon with what's
    // inside it.
    let all = shapes.clone();
    shapes.retain(|s| {
        let is_box = s.is_wide() && all.iter().any(|o| s.surrounds(o));
        let is_icon = all.iter().any(|o| s.is_icon_around(o) || o.is_icon_around(s));
        s.h >= 3 && !is_box && !is_icon
    });
    shapes.sort_by_key(|s| s.x);

    // Only one group of shapes next to each other may be a number, and all of its shapes have to make
    // sense: of two digits that touch, the rest would be a number the shop never showed. Going from the
    // right, a group starts with a digit; the gap to the icon is wider than any between digits.
    let mut groups: Vec<Vec<Shape>> = Vec::new();
    for s in shapes.into_iter().rev() {
        match groups.last_mut() {
            Some(g) if g[g.len() - 1].x - (s.x + s.w) <= g[0].h * 9 / 20 => g.push(s),
            _ => groups.push(vec![s]),
        }
    }
    groups.iter_mut().for_each(|g| g.reverse());
    let templates = templates();
    let numbers: Vec<(usize, u64)> = groups
        .iter()
        .enumerate()
        .filter_map(|(i, g)| Some((i, number(g, w, &templates, &coverage, &is_empty_inside)?)))
        .collect();
    let &[(i, n)] = numbers.as_slice() else { return None };
    // More of the same size right next to it could be the rest of the number. The icon is taller.
    let (left, right) = (groups[i][0].x, groups[i].iter().map(|s| s.x + s.w).max()?);
    let tall = groups[i].iter().map(|s| s.h).max()?;
    let near = |s: &Shape| s.h * 4 <= tall * 5 && s.x + s.w >= left - tall * 3 / 4 && s.x <= right + tall * 3 / 4;
    let alone = groups.iter().enumerate().all(|(j, g)| j == i || !g.iter().any(near));
    // One digit alone could be anything, such as the edge of a box taken for a 1.
    (alone && n >= 10).then_some(n)
}

/// The number in front of a word, such as "18750 Coins" on a button. The word has to be there: without it, the
/// rest of the number could be missing too.
pub fn read_price(frame: &Frame, color: Ink) -> Option<u64> {
    let (w, h) = (frame.width(), frame.height());
    let background = frame.median_rgb();
    let ink = |x: i32, y: i32| frame.local(x, y).map_or(0, |p| color.of(p, background));
    let full = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| ink(x, y)).max()?;
    if full < MIN_INK {
        return None;
    }
    let coverage = |x: i32, y: i32| (ink(x, y) as f32 / full as f32 * 2.0 - 0.5).clamp(0.0, 1.0);
    // The digits and the word's capital. Everything else is lower: small letters and the corners of the button.
    let mut tall = shapes(w, h, |x, y| ink(x, y) * 2 >= full);
    let height = tall.iter().map(|s| s.h).max()?;
    tall.retain(|s| s.h * 20 >= height * 17 && !s.is_wide());
    tall.sort_by_key(|s| s.x);
    let templates = templates();
    let digits: Vec<(Shape, char)> = tall.iter().map_while(|s| Some((*s, digit(&templates, s, &coverage)?))).collect();
    let (first, last, word) = (digits.first()?.0, digits.last()?.0, tall.get(digits.len())?);
    let apart = digits.windows(2).all(|d| {
        let gap = d[1].0.x - (d[0].0.x + d[0].0.w);
        (0..word.x - (last.x + last.w)).contains(&gap)
    });
    let number: String = digits.iter().map(|d| d.1).collect();
    (first.x > 0 && apart && !number.starts_with('0')).then(|| number.parse().ok())?
}

/// The two numbers in small text such as "Regular [ 531 / 537 ]", which may have other text around it.
pub fn read_fraction(frame: &Frame, color: Ink) -> Option<(u64, u64)> {
    let (w, h) = (frame.width(), frame.height());
    let background = frame.median_rgb();
    let ink = |x: i32, y: i32| frame.local(x, y).map_or(0, |p| color.of(p, background));
    let brightest =
        |s: &Shape| (s.y..s.y + s.h).flat_map(|y| (s.x..s.x + s.w).map(move |x| (x, y))).map(|(x, y)| ink(x, y)).max();
    let full = brightest(&Shape { x: 0, y: 0, w, h }).filter(|full| *full >= MIN_INK)?;
    let mut marks = shapes(w, h, |x, y| ink(x, y) * 2 >= full);
    // The brackets and the slash are taller than everything else.
    let tall = marks.iter().map(|s| s.h).max()?;
    marks.retain(|s| s.h * 5 >= tall * 4);
    marks.sort_by_key(|s| s.x);
    let &[open, slash, close] = marks.as_slice() else { return None };
    let read = |from: &Shape, to: &Shape| -> Option<u64> {
        let (x, y) = (from.x + from.w + 1, open.y);
        // The brackets can be brighter than the digits, and at this size a stroke can be spread over two pixels.
        let full = brightest(&Shape { x, y, w: to.x - 1 - x, h: open.h })?;
        let coverage = |x: i32, y: i32| (ink(x, y).max(0) as f32 / full as f32).min(1.0);
        let mut digits = shapes(to.x - 1 - x, open.h, |dx, dy| ink(x + dx, y + dy) * 3 >= full);
        digits.retain(|s| s.h >= 3);
        digits.sort_by_key(|s| s.x);
        let tall = digits.iter().map(|s| s.h).max()?;
        let mut text = String::new();
        for s in &digits {
            let s = Shape { x: x + s.x, y: y + s.y, ..*s };
            let (read, off) = small_digits(&s, &coverage);
            if off > MAX_SMALL_DIFFERENCE * (s.w * s.h) as f32 || s.h * 20 < tall * 17 {
                return None;
            }
            text += &read;
        }
        text.parse().ok().filter(|_| text.len() <= 4)
    };
    Some((read(&open, &slash)?, read(&slash, &close)?))
}

/// The number these shapes make, in a frame `width` wide.
fn number(
    shapes: &[Shape],
    width: i32,
    templates: &[Template],
    coverage: &impl Fn(i32, i32) -> f32,
    is_empty_inside: &impl Fn(&Shape) -> bool,
) -> Option<u64> {
    let tall = shapes.iter().map(|s| s.h).max()?;
    let base = shapes.iter().filter(|s| s.h == tall).map(|s| s.y + s.h).max()?;
    let mut thousands = vec![String::new()];
    for (i, s) in shapes.iter().enumerate() {
        if s.x == 0 || s.x + s.w == width || (i > 0 && s.x < shapes[i - 1].x + shapes[i - 1].w) {
            return None; // cut off, or not side by side like digits
        }
        if s.h * 20 >= tall * 17 {
            let digit = digit(templates, s, coverage)?;
            if digit == '0' && !is_empty_inside(s) {
                return None; // could be an 8
            }
            thousands.last_mut()?.push(digit);
        } else if s.h * 10 <= tall * 6 && s.w * 2 <= tall && s.y + s.h > base {
            thousands.push(String::new());
        } else {
            return None;
        }
    }
    let grouped = (1..=3).contains(&thousands[0].len()) && thousands[1..].iter().all(|g| g.len() == 3);
    // A 0 in front means that there's more to the left.
    (grouped && !thousands[0].starts_with('0')).then(|| thousands.concat().parse().ok())?
}

/// The connected areas of `on`, diagonals included.
fn shapes(w: i32, h: i32, on: impl Fn(i32, i32) -> bool) -> Vec<Shape> {
    let mut left: Vec<bool> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| on(x, y)).collect();
    let mut found = Vec::new();
    for start in 0..left.len() {
        if !std::mem::take(&mut left[start]) {
            continue;
        }
        let (x, y) = (start as i32 % w, start as i32 / w);
        let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
        let mut open = vec![(x, y)];
        while let Some((x, y)) = open.pop() {
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            for (nx, ny) in (y - 1..=y + 1).flat_map(|ny| (x - 1..=x + 1).map(move |nx| (nx, ny))) {
                if (0..w).contains(&nx) && (0..h).contains(&ny) && std::mem::take(&mut left[(ny * w + nx) as usize]) {
                    open.push((nx, ny));
                }
            }
        }
        found.push(Shape { x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 });
    }
    found
}

type Cells = [f32; COLS * ROWS];

/// What a shape looks like: its cells, and its width by height.
type Look = (Cells, f32);

struct Template {
    digit: char,
    look: Look,
}

/// The area from (`x`, `y`) on, `w` x `h` pixels, scaled to the grid: how much of each cell is covered.
fn grid(x: f32, y: f32, w: f32, h: f32, ink: impl Fn(i32, i32) -> f32) -> Cells {
    let mut cells = [0.0; COLS * ROWS];
    let (cw, ch) = (w / COLS as f32, h / ROWS as f32);
    // How much of pixel `i` lies between `from` and `from + size`.
    let overlap = |i: i32, from: f32, size: f32| (((i + 1) as f32).min(from + size) - (i as f32).max(from)).max(0.0);
    for (i, cell) in cells.iter_mut().enumerate() {
        let (cx, cy) = (x + (i % COLS) as f32 * cw, y + (i / COLS) as f32 * ch);
        for py in cy.floor() as i32..(cy + ch).ceil() as i32 {
            for px in cx.floor() as i32..(cx + cw).ceil() as i32 {
                *cell += ink(px, py) * overlap(px, cx, cw) * overlap(py, cy, ch);
            }
        }
        *cell /= cw * ch;
    }
    cells
}

fn templates() -> Vec<Template> {
    DIGITS
        .iter()
        .map(|(digit, art)| {
            let rows: Vec<&[u8]> = art.split_whitespace().map(str::as_bytes).collect();
            let (w, h) = (rows[0].len(), rows.len());
            let on = |x: i32, y: i32| rows.get(y as usize).and_then(|r| r.get(x as usize)) == Some(&b'#');
            let cells = grid(0.0, 0.0, w as f32, h as f32, |x, y| on(x, y) as u8 as f32);
            Template { digit: *digit, look: (cells, w as f32 / h as f32) }
        })
        .collect()
}

/// How different two shapes are, from 0 to 1.
fn difference(a: &Look, b: &Look) -> f32 {
    let cells = a.0.iter().zip(&b.0).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.0.len() as f32;
    // Stretched to the grid, a 1 could pass for something wider. A pixel more or less is normal.
    cells + ((a.1 - b.1).abs() - 0.1).max(0.0)
}

/// The digit this shape shows, if it's clear.
fn digit(templates: &[Template], s: &Shape, coverage: &impl Fn(i32, i32) -> f32) -> Option<char> {
    let mut differences = vec![f32::MAX; templates.len()];
    // The game doesn't line digits up with the pixels: each side may be off by half a pixel.
    let sides = [-0.5, 0.0, 0.5];
    for (left, right) in sides.iter().flat_map(|l| sides.map(|r| (l, r))) {
        for (top, bottom) in sides.iter().flat_map(|t| sides.map(|b| (t, b))) {
            let (w, h) = (s.w as f32 + right - left, s.h as f32 + bottom - top);
            let cells = grid(s.x as f32 + left, s.y as f32 + top, w, h, coverage);
            let shape = (cells, s.w as f32 / s.h as f32);
            for (d, t) in differences.iter_mut().zip(templates) {
                *d = d.min(difference(&t.look, &shape));
            }
        }
    }
    let best = (0..templates.len()).min_by(|a, b| differences[*a].total_cmp(&differences[*b]))?;
    let clear = |other: usize| {
        templates[other].digit == templates[best].digit
            || (differences[other] - differences[best]) / difference(&templates[other].look, &templates[best].look)
                >= MIN_LEAD
    };
    (differences[best] <= MAX_DIFFERENCE && (0..templates.len()).all(clear)).then_some(templates[best].digit)
}

/// The digits in this box of small text, where they can touch (such as 44), and by how many pixels they're off.
fn small_digits(s: &Shape, coverage: &impl Fn(i32, i32) -> f32) -> (String, f32) {
    let mut best = (String::new(), f32::MAX);
    if s.w * 4 <= s.h * 5 {
        let (digit, off) = small_digit(s, coverage);
        best = (digit.to_string(), off);
    }
    // Only the 4 is as wide as it's high.
    if s.w >= s.h {
        for w in 3..(s.w - 2).min(s.h + 2) {
            let (first, off) = small_digit(&Shape { w, ..*s }, coverage);
            if off < best.1 {
                let (rest, rest_off) = small_digits(&Shape { x: s.x + w, w: s.w - w, ..*s }, coverage);
                if off + rest_off < best.1 {
                    best = (format!("{first}{rest}"), off + rest_off);
                }
            }
        }
    }
    best
}

/// The digit in this box of small text that fits it best, and by how many pixels it's off. Squeezing such a
/// digit into the grid would blur it too much, so the digit is drawn at the size and at every position it can
/// have instead.
fn small_digit(s: &Shape, coverage: &impl Fn(i32, i32) -> f32) -> (char, f32) {
    let mut best = ('?', f32::MAX);
    for (digit, art) in &SMALL_DIGITS {
        let rows: Vec<&[u8]> = art.iter().flat_map(|&(n, row)| std::iter::repeat_n(row.as_bytes(), n)).collect();
        // Pixels that are only partly covered make the box larger than the digit.
        for size in [-2.0, -1.5, -1.0, -0.5, 0.0, 0.5] {
            let scale = rows.len() as f32 / (s.h as f32 + size);
            let (w, h) = (rows[0].len() as f32 / scale, rows.len() as f32 / scale);
            for (left, top) in
                (0..7).flat_map(|l| (0..7).map(move |t| (l as f32 * 0.25 - 0.75, t as f32 * 0.25 - 0.75)))
            {
                let (left, top) = (left + (s.w as f32 - w) / 2.0, top + (s.h as f32 - h) / 2.0);
                // What the digit has beyond the sides of the box.
                let mut off = (w - s.w as f32).max(0.0) * h / 2.0;
                for (x, y) in (-1..=s.h).flat_map(|y| (0..s.w).map(move |x| (x, y))) {
                    off += (drawn(&rows, scale, x as f32 - left, y as f32 - top) - coverage(s.x + x, s.y + y)).abs();
                    if off >= best.1 {
                        break;
                    }
                }
                if off < best.1 {
                    best = (*digit, off);
                }
            }
        }
    }
    best
}

/// How much of a pixel is covered by the digit in `rows`, `scale` of whose cells are a pixel wide.
fn drawn(rows: &[&[u8]], scale: f32, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x * scale, y * scale);
    let overlap = |i: usize, from: f32| (((i + 1) as f32).min(from + scale) - (i as f32).max(from)).max(0.0);
    let cells = |from: f32, len: usize| from.max(0.0) as usize..((from + scale).ceil().max(0.0) as usize).min(len);
    let mut on = 0.0;
    for row in cells(y0, rows.len()) {
        for col in cells(x0, rows[row].len()) {
            if rows[row][col] == b'#' {
                on += overlap(row, y0) * overlap(col, x0);
            }
        }
    }
    on / (scale * scale)
}
