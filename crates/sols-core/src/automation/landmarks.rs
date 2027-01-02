//! Where the character stands compared with a picture that was taken at the same place before.
//!
//! The camera looks straight down from the farthest zoom, so the ground is a map with the character in its middle.
//! The biomes and the night change every colour on it, but not where the edges of the blocks are and which way they
//! run. So only the directions of the edges are kept and compared.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::ctx::{Ctx, Step};
use crate::config::calibration::Rect;
use crate::platform::capture::{self, Frame};

/// The height of the game window that the maps are made for. Others are scaled to it.
const HEIGHT: f32 = 1017.0;
/// Half the size of the part of the window that is used, at [`HEIGHT`].
const HALF: i32 = 300;
/// The maps are this many times smaller than the window.
const SHRINK: f32 = 2.0;
/// Pixels per stud on a map.
pub const STUD: f32 = 5.48 / SHRINK;
/// The character is in the middle, and it looks another way each time.
const CHARACTER: f32 = 9.0;
/// The farthest a place is looked for, in studs.
const REACH: f32 = 24.0;
/// So many edges are enough to find the spot roughly.
const ROUGH: usize = 3000;
/// Pixels on each side of a map.
const SIZE: usize = (2 * HALF) as usize / 2;
/// Shorter edges on a map aren't looked for.
const CLEAR: f32 = 0.25;
const HALVED_CLEAR: f32 = 0.15;
/// A place is recognized when its map fits this much better than anywhere else around it. On a rainy night it's 0.1 or
/// more, and on maps of other places hardly ever over 0.05.
const LEAD: f32 = 0.06;
/// With this lead it can't be any other place.
const CERTAIN: f32 = 0.2;
/// Close enough to a place, in studs.
const CLOSE: f32 = 0.35;
/// Farther from a place than this after the last step, something is in the way.
const BESIDE: f32 = 1.2;
/// What a stud of distance takes off the score when two places are compared.
const FAR: f32 = 0.02;
/// Studs per second.
const WALK_SPEED: f32 = 18.0;

/// The part of the screen that a map shows.
pub fn area(client: Rect) -> Rect {
    let half = (HALF as f32 * client.h as f32 / HEIGHT).round() as i32;
    let (cx, cy) = client.center();
    Rect::new(cx - half, cy - half, 2 * half, 2 * half)
}

/// What it looks like where the character stands now. None when the screen can't be read.
pub fn look(client: Rect) -> Option<Map> {
    let mut frames = Vec::new();
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
        frames.extend(capture::grab(area(client)));
    }
    Map::new(&frames)
}

/// The place where the character of `now` is: one of the next to `expected`, or any other.
fn nearest(places: &[Option<Map>], now: &Map, expected: usize) -> Option<(usize, Found)> {
    // Most of the time it's right there, and the others don't have to be compared.
    let there = places.get(expected).and_then(Option::as_ref).and_then(|m| m.find(now));
    if let Some(f) = there.filter(|f| f.lead >= CERTAIN && f.x.hypot(f.y) <= BESIDE) {
        return Some((expected, f));
    }
    let best = |range: &mut dyn Iterator<Item = usize>| {
        range
            .filter_map(|i| Some((i, places.get(i)?.as_ref()?.find(now)?)))
            .filter(|(_, f)| f.lead >= LEAD)
            .max_by(|a, b| a.1.worth().total_cmp(&b.1.worth()))
    };
    let near = expected.saturating_sub(2)..expected + 3;
    best(&mut near.clone()).or_else(|| best(&mut (0..places.len()).filter(|i| !near.contains(i))))
}

/// What came of stepping onto a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// The character stands on this one.
    Place(usize),
    /// It's next to this one, but something is in the way.
    NextTo(usize),
    /// Nothing around here is known.
    Unknown,
}

/// Step exactly onto the place that the character is next to.
pub fn settle(ctx: &mut Ctx, places: &[Option<Map>], expected: usize) -> Step<At> {
    let (mut misses, mut at) = (0, At::Unknown);
    for _ in 0..6 {
        // The character takes a moment to stand still.
        ctx.sleep_ms(200)?;
        let client = ctx.client()?;
        let Some((i, found)) = look(client).and_then(|now| nearest(places, &now, expected)) else {
            misses += 1;
            if misses == 2 {
                return Ok(At::Unknown);
            }
            ctx.sleep_ms(300)?;
            continue;
        };
        tracing::debug!("place {i} (expected {expected}): {found:.2?}");
        let (x, y) = (-found.x, -found.y);
        at = if x.hypot(y) <= BESIDE { At::Place(i) } else { At::NextTo(i) };
        if x.hypot(y) <= CLOSE {
            break;
        }
        for (key, distance) in [(if x > 0.0 { "d" } else { "a" }, x), (if y > 0.0 { "w" } else { "s" }, y)] {
            let ms = (distance.abs() / WALK_SPEED * 1000.0) as u64;
            if ms >= 10 {
                ctx.tap(key, ms)?;
            }
        }
    }
    Ok(at)
}

/// The edges around the character: for each pixel a vector as long as the edge is clear, at twice the angle of the
/// edge, so that it doesn't matter which side is brighter.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    size: i32,
    edges: Vec<(f32, f32)>,
}

/// Where the character is, seen from the place on the map it is compared with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Studs to the right.
    pub x: f32,
    /// Studs up.
    pub y: f32,
    /// How many of the map's edges were seen (up to 1).
    pub score: f32,
    /// How much that is more than at the next best spot.
    pub lead: f32,
}

impl Found {
    fn worth(&self) -> f32 {
        self.score - FAR * self.x.hypot(self.y)
    }
}

impl Map {
    /// The map from pictures of [`area`] that were taken shortly after each other.
    pub fn new(frames: &[Frame]) -> Option<Self> {
        let rect = frames.first()?.rect;
        let frames: Vec<&Frame> = frames.iter().filter(|f| f.rect == rect).collect();
        let n = SIZE;
        // Rain and snow are somewhere else in each picture.
        let img = image::RgbaImage::from_fn(rect.w as u32, rect.h as u32, |x, y| {
            let i = (y as usize * rect.w as usize + x as usize) * 4;
            let mean =
                |c: usize| (frames.iter().map(|f| f.bgra[i + c] as u32).sum::<u32>() / frames.len() as u32) as u8;
            image::Rgba([mean(2), mean(1), mean(0), 255])
        });
        let small = image::imageops::resize(&img, n as u32, n as u32, image::imageops::FilterType::Triangle);
        let mut edges = vec![(0.0f32, 0.0f32); n * n];
        let mut strength = vec![0.0f32; n * n];
        for c in 0..3 {
            let plane: Vec<f32> = small.pixels().map(|p| p.0[c] as f32).collect();
            let plane = blur(&plane, n);
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let i = y * n + x;
                    let gx = plane[i + 1] - plane[i - 1];
                    let gy = plane[i + n] - plane[i - n];
                    let g = gx.hypot(gy);
                    if g > strength[i] {
                        strength[i] = g;
                        // Twice the angle: (cos 2a, sin 2a) times the length.
                        edges[i] = ((gx * gx - gy * gy) / g, 2.0 * gx * gy / g);
                    }
                }
            }
        }
        // What counts as an edge depends on how clear the picture is around it.
        let around = box_mean(&strength, n, 12);
        for (i, e) in edges.iter_mut().enumerate() {
            let scale = 1.0 / (strength[i] + 1.5 * around[i] + 0.4);
            *e = (e.0 * scale, e.1 * scale);
        }
        Some(Self { size: n as i32, edges })
    }

    /// Where the character of `now` stands on this map.
    pub fn find(&self, now: &Map) -> Option<Found> {
        // All of the spots on maps of half the size, then the best one exactly.
        let (small, small_now) = (self.halved(), now.halved());
        let mut points = small.points(HALVED_CLEAR);
        if points.len() < 100 {
            return None;
        }
        let every = points.len().div_ceil(ROUGH);
        let mut i = 0;
        points.retain(|_| {
            i += 1;
            i % every == 0
        });
        let reach = (REACH * STUD / 2.0).ceil() as i32;
        let mut scores = Vec::new();
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                scores.push((dx, dy, small_now.score(&points, dx, dy)));
            }
        }
        let first = scores.iter().copied().max_by(|a, b| a.2.total_cmp(&b.2))?;
        let apart = (2.0 * STUD / 2.0).ceil() as i32;
        let next = scores
            .iter()
            .filter(|s| (s.0 - first.0).abs() > apart || (s.1 - first.1).abs() > apart)
            .map(|s| s.2)
            .fold(0.0, f32::max);
        let points = self.points(CLEAR);
        let score = |dx: i32, dy: i32| now.score(&points, dx, dy);
        let mut best = (0, 0, f32::MIN);
        for dy in 2 * first.1 - 2..=2 * first.1 + 2 {
            for dx in 2 * first.0 - 2..=2 * first.0 + 2 {
                let s = score(dx, dy);
                if s > best.2 {
                    best = (dx, dy, s);
                }
            }
        }
        // Between two pixels: the top of a parabola through the neighbours.
        let (dx, dy, s) = best;
        let top = |before: f32, after: f32| {
            let bend = before - 2.0 * s + after;
            if bend < 0.0 { ((before - after) / (2.0 * bend)).clamp(-0.5, 0.5) } else { 0.0 }
        };
        let fx = dx as f32 + top(score(dx - 1, dy), score(dx + 1, dy));
        let fy = dy as f32 + top(score(dx, dy - 1), score(dx, dy + 1));
        // When the character goes right, everything on the screen goes left.
        Some(Found { x: -fx / STUD, y: fy / STUD, score: s, lead: first.2 - next })
    }

    /// As text for a file: a picture with a byte for each pixel, the edge's length (4 steps) and angle (8 steps).
    /// The short edges are left out. They are different each time, and without them the text is a third as long.
    pub fn encode(&self) -> String {
        let pixels = self.edges.iter().map(|e| {
            let length = (e.0.hypot(e.1) * 4.0).round();
            if length < 2.0 {
                return 0;
            }
            let angle = (e.1.atan2(e.0) / std::f32::consts::TAU * 8.0).round() as i32 & 7;
            length.min(4.0) as u8 * 8 + angle as u8
        });
        let size = self.size as u32;
        let picture = image::GrayImage::from_raw(size, size, pixels.collect()).expect("one byte for each pixel");
        let mut png = std::io::Cursor::new(Vec::new());
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::NoFilter,
        );
        picture.write_with_encoder(encoder).expect("writing a picture to memory");
        STANDARD.encode(png.into_inner())
    }

    pub fn decode(text: &str) -> Option<Self> {
        let picture = image::load_from_memory(&STANDARD.decode(text).ok()?).ok()?.to_luma8();
        if (picture.width() as usize, picture.height() as usize) != (SIZE, SIZE) {
            return None;
        }
        let edge = |p: u8| {
            let (length, angle) = ((p >> 3) as f32 / 4.0, (p & 7) as f32 / 8.0 * std::f32::consts::TAU);
            (length * angle.cos(), length * angle.sin())
        };
        Some(Self { size: SIZE as i32, edges: picture.into_raw().into_iter().map(edge).collect() })
    }

    /// The clear edges, without the character's own.
    fn points(&self, clear: f32) -> Vec<Point> {
        let middle = self.size as f32 / 2.0;
        let character = CHARACTER * self.size as f32 / SIZE as f32;
        let mut out = Vec::new();
        for y in 0..self.size {
            for x in 0..self.size {
                let edge = self.edges[(y * self.size + x) as usize];
                let length = edge.0.hypot(edge.1);
                if length > clear && (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle) > character {
                    out.push(Point { x, y, edge, length });
                }
            }
        }
        out
    }

    /// How many of the `points` are edges on this map too, when they're moved.
    fn score(&self, points: &[Point], dx: i32, dy: i32) -> f32 {
        let (mut sum, mut all) = (0.0f32, 0.0f32);
        for p in points {
            let (x, y) = (p.x + dx, p.y + dy);
            if x < 0 || y < 0 || x >= self.size || y >= self.size {
                continue;
            }
            let e = self.edges[(y * self.size + x) as usize];
            sum += p.edge.0 * e.0 + p.edge.1 * e.1;
            // The clearest edges are about half as long as they could be.
            all += p.length * 0.5;
        }
        if all > 0.0 { sum / all } else { 0.0 }
    }

    fn halved(&self) -> Map {
        let (n, half) = (self.size as usize, self.size as usize / 2);
        let edges = (0..half * half)
            .map(|i| {
                let at = (i / half) * 2 * n + (i % half) * 2;
                let four = [at, at + 1, at + n, at + n + 1].map(|i| self.edges[i]);
                (four.iter().map(|e| e.0).sum::<f32>() / 4.0, four.iter().map(|e| e.1).sum::<f32>() / 4.0)
            })
            .collect();
        Map { size: half as i32, edges }
    }
}

struct Point {
    x: i32,
    y: i32,
    edge: (f32, f32),
    length: f32,
}

/// A small blur: the studs on the blocks are finer than what is looked for.
fn blur(p: &[f32], n: usize) -> Vec<f32> {
    const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
    let at = |i: usize, d: usize| (i + d).saturating_sub(2).min(n - 1);
    let mut h = vec![0.0; n * n];
    for y in 0..n {
        for x in 0..n {
            h[y * n + x] = K.iter().enumerate().map(|(d, k)| k * p[y * n + at(x, d)]).sum();
        }
    }
    let mut v = vec![0.0; n * n];
    for y in 0..n {
        for x in 0..n {
            v[y * n + x] = K.iter().enumerate().map(|(d, k)| k * h[at(y, d) * n + x]).sum();
        }
    }
    v
}

/// The mean of the square around each pixel.
fn box_mean(p: &[f32], n: usize, r: usize) -> Vec<f32> {
    let w = n + 1;
    let mut sums = vec![0.0f64; w * w];
    for y in 0..n {
        let mut row = 0.0f64;
        for x in 0..n {
            row += p[y * n + x] as f64;
            sums[(y + 1) * w + x + 1] = sums[y * w + x + 1] + row;
        }
    }
    let mut out = vec![0.0; n * n];
    for y in 0..n {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(n));
        for x in 0..n {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(n));
            let sum = sums[y1 * w + x1] - sums[y0 * w + x1] - sums[y1 * w + x0] + sums[y0 * w + x0];
            out[y * n + x] = (sum / ((y1 - y0) * (x1 - x0)) as f64) as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::capture::frame_from_png;

    fn map(png: &[u8]) -> Map {
        Map::new(&[frame_from_png(png, (0, 0)).unwrap()]).unwrap()
    }

    /// The mountain below the Grail, seen at noon and at night during a Starfall, with an aura on.
    fn day() -> Map {
        map(include_bytes!("../../tests/fixtures/walks/day.png"))
    }
    fn night() -> Map {
        map(include_bytes!("../../tests/fixtures/walks/night.png"))
    }
    fn elsewhere() -> Map {
        map(include_bytes!("../../tests/fixtures/walks/elsewhere.png"))
    }

    /// Blocks of random sizes and colours, seen by a character that is `x` studs to the right and `y` up.
    fn blocks(x: f32, y: f32) -> Map {
        let n = SIZE as i32;
        let (dx, dy) = ((x * STUD).round() as i32, (y * STUD).round() as i32);
        let mut bgra = vec![90u8; (n * n * 4) as usize];
        let mut random = 7u32;
        let mut next = |below: i32| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (random >> 16) as i32 % below
        };
        for _ in 0..150 {
            let (left, top, w, h) = (next(n + 100) - 50, next(n + 100) - 50, 8 + next(30), 8 + next(30));
            let color = [next(200) as u8 + 40, next(200) as u8 + 40, next(200) as u8 + 40, 255];
            for py in (top + dy).max(0)..(top + dy + h).min(n) {
                for px in (left - dx).max(0)..(left - dx + w).min(n) {
                    bgra[((py * n + px) * 4) as usize..][..4].copy_from_slice(&color);
                }
            }
        }
        Map::new(&[Frame { rect: Rect::new(0, 0, n, n), bgra }]).unwrap()
    }

    #[test]
    fn knows_a_place_at_night_and_in_another_biome() {
        for (a, b, up) in [(day(), night(), -0.4), (night(), day(), 0.4)] {
            let f = a.find(&b).unwrap();
            assert!(f.lead > 4.0 * LEAD, "{f:?}");
            assert!(f.x.abs() < 0.3 && (f.y - up).abs() < 0.3, "{f:?}");
        }
    }

    #[test]
    fn knows_a_place_in_a_window_of_another_size() {
        let png = include_bytes!("../../tests/fixtures/walks/night.png");
        let night = image::load_from_memory(png).unwrap().to_rgba8();
        // Fullscreen on a 1080p and a 1440p monitor, and a small window.
        for height in [1080, 1440, 700] {
            let rect = area(Rect::new(0, 0, height * 16 / 9, height));
            let (w, h) = (rect.w as u32, rect.h as u32);
            let mut img = image::imageops::resize(&night, w, h, image::imageops::FilterType::Triangle);
            img.pixels_mut().for_each(|p| p.0.swap(0, 2));
            let f = day().find(&Map::new(&[Frame { rect, bgra: img.into_raw() }]).unwrap()).unwrap();
            assert!(f.lead > 4.0 * LEAD, "{height}: {f:?}");
            assert!(f.x.abs() < 0.3 && (f.y + 0.4).abs() < 0.3, "{height}: {f:?}");
        }
    }

    #[test]
    fn doesnt_know_another_place() {
        for (a, b) in [(day(), elsewhere()), (elsewhere(), day()), (night(), elsewhere()), (elsewhere(), night())] {
            assert!(a.find(&b).is_none_or(|f| f.lead < LEAD), "{:?}", a.find(&b));
        }
        // Nothing to see at all.
        let n = SIZE as i32;
        let black = Map::new(&[Frame { rect: Rect::new(0, 0, n, n), bgra: vec![0; (n * n * 4) as usize] }]).unwrap();
        assert!(day().find(&black).is_none_or(|f| f.lead < LEAD));
        assert_eq!(black.find(&day()), None);
    }

    #[test]
    fn measures_which_way_and_how_far() {
        let here = blocks(0.0, 0.0);
        for (x, y) in [(0.0, 0.0), (3.0, 0.0), (0.0, 3.0), (-5.0, 2.0), (11.0, -14.0)] {
            let f = here.find(&blocks(x, y)).unwrap();
            assert!(f.lead >= LEAD, "{x} {y}: {f:?}");
            assert!((f.x - x).abs() < 0.3 && (f.y - y).abs() < 0.3, "{x} {y}: {f:?}");
        }
    }

    #[test]
    fn a_saved_map_still_fits() {
        let text = day().encode();
        assert!(text.len() < 30_000, "{}", text.len());
        let saved = Map::decode(&text).unwrap();
        let f = saved.find(&night()).unwrap();
        assert!(f.lead > 4.0 * LEAD && f.x.hypot(f.y) < 1.0, "{f:?}");
        assert_eq!(Map::decode("not a map"), None);
        assert_eq!(Map::decode(""), None);
    }

    #[test]
    fn prefers_the_places_next_on_the_way() {
        // The first and the last place are the same one.
        let places = [Some(day()), None, Some(elsewhere()), Some(elsewhere()), Some(elsewhere()), Some(day())];
        let found = |now: Map, expected: usize| nearest(&places, &now, expected).map(|(i, _)| i);
        assert_eq!(found(night(), 5), Some(5));
        assert_eq!(found(night(), 1), Some(0));
        // It's none of the next ones, but the character fell back to it.
        assert_eq!(nearest(&places[..5], &night(), 4).map(|(i, _)| i), Some(0));
        assert_eq!(nearest(&places[2..5], &night(), 1).map(|(i, _)| i), None);
    }
}
