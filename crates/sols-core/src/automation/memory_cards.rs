//! Reading the Memory Match board: where the cards are, which side they show, and whether two of them
//! show the same reward.
//!
//! What it looks like (1920x1080, Roblox windowed): `tests/fixtures/memory_match/*.png`. 20 cards in 4
//! rows of 5. A covered card shows a white star. An open one shows the reward's picture with the amount
//! under it ("x1,000"), and a matched one the same under a green tint. The same reward can fill two pairs,
//! and the same item comes in different amounts, which are different rewards.
//!
//! The game draws each card at a rounded place, so equal cards can be a pixel apart. Compared with the
//! best alignment, equal ones differ by less than 2 (of 255) and different ones by more than 35.

use crate::config::calibration::Rect;
use crate::platform::capture::{Frame, frame_from_png};

pub const COLUMNS: usize = 5;
pub const ROWS: usize = 4;
pub const CARDS: usize = COLUMNS * ROWS;

/// A card's size, as fractions of the board window's.
const CARD: (f64, f64) = (0.1236, 0.1868);
/// Cards this different (0-255, in the block that differs most) show something else.
const PICTURE_DIFFERS: f32 = 10.0;
const AMOUNT_DIFFERS: f32 = 20.0;
/// The same for cards drawn at another size (the window was resized), which never match exactly.
const SCALED: f32 = 2.5;

/// Where card `i` (0-based, row by row) is on the board.
pub fn card_rect(board: Rect, i: usize) -> Rect {
    let (col, row) = ((i % COLUMNS) as f64 + 0.5, (i / COLUMNS) as f64 + 0.5);
    let (bw, bh) = (board.w as f64, board.h as f64);
    let (cx, cy) = (board.x as f64 + (0.245 + 0.14925 * col) * bw, board.y as f64 + (0.09 + 0.225 * row) * bh);
    let (w, h) = ((CARD.0 * bw).round(), (CARD.1 * bh).round());
    Rect::new((cx - w / 2.0).round() as i32, (cy - h / 2.0).round() as i32, w as i32, h as i32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Covered,
    Open,
    Matched,
}

/// One card's picture, cut out of a grab of the board.
#[derive(Clone, Debug)]
pub struct Card(Frame);

impl Card {
    pub fn cut(board: &Frame, i: usize) -> Option<Card> {
        let r = card_rect(board.rect, i);
        board.crop(r).filter(|f| (f.rect.w, f.rect.h) == (r.w, r.h)).map(Card)
    }

    pub fn from_png(png: &[u8]) -> Option<Card> {
        frame_from_png(png, (0, 0)).filter(|f| f.rect.w >= 20 && f.rect.h >= 20).map(Card)
    }

    pub fn to_png(&self) -> Vec<u8> {
        self.0.to_png()
    }

    /// (width, height, RGBA pixels)
    pub fn to_rgba(&self) -> ([usize; 2], Vec<u8>) {
        ([self.0.rect.w as usize, self.0.rect.h as usize], self.0.to_rgba_image().into_raw())
    }

    /// The pixels of a part of the card, given in fractions of it.
    fn part(&self, x: (f64, f64), y: (f64, f64)) -> (std::ops::Range<i32>, std::ops::Range<i32>) {
        let (w, h) = (self.0.rect.w as f64, self.0.rect.h as f64);
        ((x.0 * w) as i32..(x.1 * w) as i32, (y.0 * h) as i32..(y.1 * h) as i32)
    }

    fn at(&self, x: i32, y: i32) -> [i32; 3] {
        let p = self.0.local(x, y).unwrap_or_default();
        [p[0] as i32, p[1] as i32, p[2] as i32]
    }

    /// The share of a part's pixels for which `f` holds.
    fn share(&self, x: (f64, f64), y: (f64, f64), f: impl Fn([i32; 3]) -> bool) -> f64 {
        let (xs, ys) = self.part(x, y);
        let n = xs.len() * ys.len();
        let hits = xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter(|&(x, y)| f(self.at(x, y))).count();
        hits as f64 / n.max(1) as f64
    }

    /// Which side is up. `None` while the card is turning, or when there's no card here.
    pub fn side(&self) -> Option<Side> {
        // Halfway down the left edge, where neither the star nor a picture reaches.
        const EDGE: ((f64, f64), (f64, f64)) = ((0.05, 0.1), (0.3, 0.7));
        if self.share(EDGE.0, EDGE.1, |[r, g, b]| g > r + 40 && g > b + 40) > 0.9 {
            return Some(Side::Matched);
        }
        let dark = |[r, g, b]: [i32; 3]| r.max(g).max(b) < 80 && (r - g).abs() < 8 && (g - b).abs() < 8;
        if self.share(EDGE.0, EDGE.1, dark) < 0.9 {
            return None;
        }
        let white = |p: [i32; 3]| p.iter().all(|c| *c > 170);
        // Only an open card has the amount written under the picture.
        if self.share((0.08, 0.92), (0.8, 0.95), white) > 0.008 {
            return Some(Side::Open);
        }
        (self.share((0.46, 0.54), (0.46, 0.54), white) > 0.9).then_some(Side::Covered)
    }

    /// An open card without a picture (the game is still loading it).
    pub fn is_blank(&self) -> bool {
        let (xs, ys) = self.part((0.3, 0.7), (0.25, 0.7));
        ys.clone().all(|y| {
            // The background only gets darker from top to bottom.
            let row: Vec<i32> = xs.clone().map(|x| self.at(x, y).iter().sum()).collect();
            row.iter().max().zip(row.iter().min()).is_none_or(|(a, b)| a - b < 24)
        })
    }

    /// How different two cards are in a part of them: the most different block, with the best alignment.
    fn difference(&self, other: &Card, x: (f64, f64), y: (f64, f64), block: (i32, i32)) -> f32 {
        let (xs, ys) = self.part(x, y);
        let block = (block.0.min(xs.len() as i32), block.1.min(ys.len() as i32));
        let mut best = f32::MAX;
        for (dx, dy) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))) {
            let mut worst: f32 = 0.0;
            for by in ys.clone().step_by(block.1 as usize) {
                for bx in xs.clone().step_by((block.0 as usize / 2).max(1)) {
                    let (bw, bh) = (bx..(bx + block.0).min(xs.end), by..(by + block.1).min(ys.end));
                    // The rest of a block at the edge would weigh too much.
                    if bw.len() * 2 < block.0 as usize || bh.len() * 2 < block.1 as usize {
                        continue;
                    }
                    let n = (bw.len() * bh.len()) as f32;
                    let sum: i32 = bh
                        .flat_map(|py| bw.clone().map(move |px| (px, py)))
                        .map(|(px, py)| {
                            let (a, b) = (self.at(px, py), other.at(px + dx, py + dy));
                            (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap_or(0)
                        })
                        .sum();
                    worst = worst.max(sum as f32 / n);
                }
                if worst >= best {
                    break;
                }
            }
            best = best.min(worst);
        }
        best
    }

    /// (picture, amount) differences between two open cards of the same size.
    fn differences(&self, other: &Card) -> (f32, f32) {
        let (w, h) = (self.0.rect.w, self.0.rect.h);
        (
            self.difference(other, (0.1, 0.9), (0.08, 0.77), ((w / 5).max(3), (h / 6).max(3))),
            self.difference(other, (0.07, 0.93), (0.8, 0.96), ((w / 12).max(3), h)),
        )
    }

    /// Whether both show the same reward: the same item, and the same amount.
    pub fn same_reward(&self, other: &Card) -> bool {
        let size = |c: &Card| (c.0.rect.w, c.0.rect.h);
        let (diff, slack) = if size(self) == size(other) {
            (self.differences(other), 1.0)
        } else {
            (self.differences(&other.resized(size(self))), SCALED)
        };
        diff.0 < PICTURE_DIFFERS * slack && diff.1 < AMOUNT_DIFFERS * slack
    }

    /// Whether nothing on the card moved between two grabs of it.
    pub fn is_still(&self, before: &Card) -> bool {
        self.0.bgra.len() == before.0.bgra.len()
            && self.0.bgra.iter().zip(&before.0.bgra).all(|(a, b)| a.abs_diff(*b) < 12)
    }

    fn resized(&self, (w, h): (i32, i32)) -> Card {
        let img =
            image::imageops::resize(&self.0.to_rgba_image(), w as u32, h as u32, image::imageops::FilterType::Triangle);
        let bgra = img.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        Card(Frame { rect: Rect::new(0, 0, w, h), bgra })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The board window at 1920x1017, which is what the fixtures show.
    pub const BOARD: Rect = Rect { x: 604, y: 254, w: 712, h: 508 };

    pub fn board(png: &[u8]) -> Frame {
        frame_from_png(png, (BOARD.x, BOARD.y)).unwrap()
    }

    pub const COVERED: &[u8] = include_bytes!("../../tests/fixtures/memory_match/covered.png");
    pub const MIDDLE: &[u8] = include_bytes!("../../tests/fixtures/memory_match/middle.png");
    pub const FLASH: &[u8] = include_bytes!("../../tests/fixtures/memory_match/flash.png");
    pub const FINISHED: &[u8] = include_bytes!("../../tests/fixtures/memory_match/finished.png");

    pub fn cards(png: &[u8]) -> Vec<Card> {
        let b = board(png);
        (0..CARDS).map(|i| Card::cut(&b, i).unwrap()).collect()
    }

    #[test]
    fn cards_are_where_they_are_drawn() {
        for (i, x, y) in [(0, 831, 357), (4, 1256, 357), (7, 1044, 471), (19, 1256, 700)] {
            let (cx, cy) = card_rect(BOARD, i).center();
            assert!((cx - x).abs() <= 1 && (cy - y).abs() <= 1, "card {i} at ({cx}, {cy})");
        }
    }

    #[test]
    fn sides() {
        let with = |png, side| {
            let c = cards(png);
            (0..CARDS).filter(|i| c[*i].side() == Some(side)).collect::<Vec<_>>()
        };
        assert_eq!(with(COVERED, Side::Covered).len(), CARDS);
        // Chances left: 5. Coins x1,000 in the second row is open.
        assert_eq!(with(MIDDLE, Side::Matched), [2, 6, 7, 8]);
        assert_eq!(with(MIDDLE, Side::Open), [9]);
        assert_eq!(with(MIDDLE, Side::Covered).len(), 15);
        assert_eq!(with(FINISHED, Side::Matched), [0, 1, 2, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(with(FINISHED, Side::Open).len(), 10);
    }

    /// The finished board shows every reward: what's a pair and what isn't, for all of them.
    #[test]
    fn pairs_on_a_real_board() {
        let c = cards(FINISHED);
        let open: Vec<usize> = (0..CARDS).filter(|i| c[*i].side() == Some(Side::Open)).collect();
        assert_eq!(open, [3, 4, 5, 13, 14, 15, 16, 17, 18, 19]);
        let pairs = [(3, 16), (4, 19), (5, 18), (13, 15), (14, 17)];
        for &a in &open {
            assert!(!c[a].is_blank());
            for &b in open.iter().filter(|b| **b > a) {
                assert_eq!(
                    c[a].same_reward(&c[b]),
                    pairs.contains(&(a, b)),
                    "{a} and {b}: {:?}",
                    c[a].differences(&c[b])
                );
            }
        }
    }

    /// Coins x1,000 and Coins x5,000 have the same picture.
    #[test]
    fn the_amount_counts() {
        let (coins_1000, coins_5000) = (cards(MIDDLE)[9].clone(), cards(FINISHED)[13].clone());
        let (picture, amount) = coins_1000.differences(&coins_5000);
        assert!(picture < 3.0 && amount > 40.0, "{picture} {amount}");
        assert!(!coins_1000.same_reward(&coins_5000));
    }

    #[test]
    fn a_card_that_is_still_turning() {
        // Card 1 right after the click: the star is over the picture.
        let turning = cards(FLASH)[0].clone();
        assert_eq!(turning.side(), None);
        assert!(turning.is_still(&turning));
        assert!(!turning.is_still(&cards(COVERED)[0]));
    }

    /// A picture saved while the window had another size is still recognized.
    #[test]
    fn another_window_size() {
        let c = cards(FINISHED);
        let small: Vec<Card> = c.iter().map(|c| c.resized((66, 71))).collect();
        for (a, b, same) in [(3, 3, true), (3, 16, true), (4, 19, true), (4, 5, false), (3, 4, false), (13, 14, false)]
        {
            assert_eq!(c[a].same_reward(&small[b]), same, "{a} and {b}");
        }
        let coins_1000 = cards(MIDDLE)[9].resized((66, 71));
        assert!(!c[13].same_reward(&coins_1000));
    }

    #[test]
    fn saved_pictures_come_back_the_same() {
        let c = cards(FINISHED);
        assert!(Card::from_png(&c[14].to_png()).unwrap().same_reward(&c[17]));
        assert!(Card::from_png(b"not a picture").is_none());
    }
}
