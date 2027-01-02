//! Where the character stands on the spawn pad.
//!
//! The game puts the character on a random spot of the pad after every reset, up to about four studs from the middle.
//! A recorded walk would carry that difference all the way to its end, which is enough to miss a ladder or a plank.
//! So every walk begins by stepping to the middle of the pad.
//!
//! The pad is a square that stands on its corner. Nothing about its colour can be relied on (the biomes, the night
//! and the aura's light all change it), only that its outline is an edge. The camera is known: it looks at the
//! character from the farthest zoom. So the outline is drawn where it would be for every spot the character could
//! have, and the one that lies on edges all around wins.

use super::ctx::{Ctx, Step};
use crate::config::calibration::Rect;
use crate::platform::capture::Frame;

/// From the middle of the pad to its corners, in studs.
const HALF_DIAGONAL: f32 = 8.485;
/// Roblox's farthest zoom, in studs.
const CAMERA_DISTANCE: f32 = 128.0;
/// What the camera looks at is this far above the character's feet, in studs.
const FOCUS_HEIGHT: f32 = 5.0;
/// Half of Roblox's vertical field of view, in degrees.
const HALF_FOV: f32 = 35.0;
/// The farthest the character can be from the middle, in studs.
const REACH: f32 = 7.0;
/// How far down the camera looks at the start of a walk, in degrees.
const PITCH: u32 = 31;
/// Where else to look for the pad: the angle depends on the camera sensitivity.
const PITCHES: std::ops::RangeInclusive<u32> = 20..=80;
/// Samples on each side of the pad.
const SAMPLES: usize = 14;
/// The part of the outline that has to be seen. Places without the pad stay below 0.73.
const SEEN: f32 = 0.75;
/// How much two clear sides count, compared with all four.
const TWO_SIDES: f32 = 0.8;
/// The mean difference between pixels three apart in a clear picture.
const CLEAR: f32 = 3.0;
/// The least clarity that is assumed, so that the steps between two shades don't count as edges.
const HAZY: f32 = 0.12;
/// Close enough to the middle, in studs.
const CLOSE: f32 = 0.35;
/// Studs per second.
const WALK_SPEED: f32 = 18.0;

/// The middle of the pad seen from the character, in studs, with the camera where a walk begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    /// To the right.
    pub x: f32,
    /// Away from the camera.
    pub y: f32,
    /// How far down the camera looks, in degrees.
    pub pitch: f32,
    /// How much of the outline was seen (0 to 1).
    pub score: f32,
}

/// Step to the middle of the spawn pad. Call it with the camera reset and zoomed out, before it's turned.
/// The walk goes on from where the character is when the pad can't be seen.
pub fn center(ctx: &mut Ctx) -> Step {
    let (mut steps, mut misses) = (0, 0);
    while steps < 4 {
        let Some(pad) = look(ctx)? else {
            misses += 1;
            if misses == 6 {
                ctx.log("Couldn't see the spawn pad; walking from where the character stands");
                return Ok(());
            }
            // Lightning, a passing cloud or the light of a new aura.
            ctx.sleep_ms(400)?;
            continue;
        };
        tracing::debug!("spawn pad: {pad:.2?}");
        if pad.x.hypot(pad.y) <= CLOSE {
            return Ok(());
        }
        let keys = [(if pad.x > 0.0 { "d" } else { "a" }, pad.x), (if pad.y > 0.0 { "w" } else { "s" }, pad.y)];
        for (key, distance) in keys {
            let ms = (distance.abs() / WALK_SPEED * 1000.0) as u64;
            if ms >= 10 {
                ctx.tap(key, ms)?;
                // The character takes a moment to stand still.
                ctx.sleep_ms(150)?;
            }
        }
        steps += 1;
    }
    Ok(())
}

fn look(ctx: &mut Ctx) -> Step<Option<Pad>> {
    let client = ctx.client()?;
    let mut frames = Vec::new();
    // Rain and snow are somewhere else in each picture.
    for i in 0..3 {
        if i > 0 {
            ctx.sleep_ms(50)?;
        }
        frames.extend(ctx.grab(area(client)));
    }
    Ok(find(&frames, client))
}

/// The part of the screen where the pad can be.
pub fn area(client: Rect) -> Rect {
    let s = client.h as f32 / 1017.0;
    let (cx, cy) = client.center();
    let (w, up, down) = ((105.0 * s) as i32, (85.0 * s) as i32, (130.0 * s) as i32);
    Rect::new(cx - w, cy - up, 2 * w, up + down)
}

/// The average of some pictures, one plane per colour.
struct Planes {
    w: i32,
    h: i32,
    px: [Vec<f32>; 3],
    /// How clear the picture is, from 0 to 1. A sandstorm leaves only a few shades.
    clarity: [f32; 3],
}

impl Planes {
    fn new(frames: &[Frame]) -> Option<Self> {
        let rect = frames.first()?.rect;
        let frames: Vec<&Frame> = frames.iter().filter(|f| f.rect == rect).collect();
        let n = frames.len() as f32;
        let plane = |c: usize| {
            (0..(rect.w * rect.h) as usize)
                .map(|i| frames.iter().map(|f| f.bgra[i * 4 + c] as f32).sum::<f32>() / n)
                .collect()
        };
        let px: [Vec<f32>; 3] = [plane(0), plane(1), plane(2)];
        let w = rect.w as usize;
        let clarity = [0, 1, 2].map(|c| {
            let differences =
                px[c].chunks(w).flat_map(|row| row.iter().zip(row.iter().skip(3)).map(|(a, b)| (a - b).abs()));
            let (sum, n) = differences.fold((0.0f32, 0usize), |(sum, n), d| (sum + d, n + 1));
            (sum / n.max(1) as f32 / CLEAR).clamp(HAZY, 1.0)
        });
        Some(Self { w: rect.w, h: rect.h, px, clarity })
    }

    fn at(&self, c: usize, x: f32, y: f32) -> Option<f32> {
        let (x0, y0) = (x.floor() as i32, y.floor() as i32);
        if x0 < 0 || y0 < 0 || x0 + 1 >= self.w || y0 + 1 >= self.h {
            return None;
        }
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let i = (y0 * self.w + x0) as usize;
        let (p, w) = (&self.px[c], self.w as usize);
        let top = p[i] * (1.0 - fx) + p[i + 1] * fx;
        let bottom = p[i + w] * (1.0 - fx) + p[i + w + 1] * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

/// Where a point on the ground is on the screen, from the middle of the screen and in units of its height.
fn project(x: f32, y: f32, pitch: f32) -> (f32, f32) {
    let (sin, cos) = pitch.to_radians().sin_cos();
    let depth = CAMERA_DISTANCE + y * cos + FOCUS_HEIGHT * sin;
    let up = y * sin - FOCUS_HEIGHT * cos;
    let f = 0.5 / HALF_FOV.to_radians().tan();
    (f * x / depth, -f * up / depth)
}

/// How much of the outline lies on an edge that goes the same way all around (the pad is darker or brighter than
/// the ground), for the clearest colour.
fn score(p: &Planes, origin: (f32, f32), height: f32, pad: (f32, f32, f32)) -> f32 {
    let (x, y, pitch) = pad;
    let corner = |dx: f32, dy: f32| {
        let (sx, sy) = project(x + dx * HALF_DIAGONAL, y + dy * HALF_DIAGONAL, pitch);
        (origin.0 + sx * height, origin.1 + sy * height)
    };
    let corners = [corner(0.0, 1.0), corner(1.0, 0.0), corner(0.0, -1.0), corner(-1.0, 0.0)];
    let s = height / 1017.0;
    let (near, far) = (1.5 * s, 4.5 * s);
    // One sum for each side and colour.
    let mut sums = [[0.0f32; 3]; 4];
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        // The corners go clockwise, so this points outwards.
        let (nx, ny) = (dy / len, -dx / len);
        for k in 0..SAMPLES {
            let t = (k as f32 + 1.0) / (SAMPLES as f32 + 1.0);
            let (px, py) = (a.0 + dx * t, a.1 + dy * t);
            for (c, sum) in sums[i].iter_mut().enumerate() {
                let at = |d: f32| p.at(c, px + nx * d, py + ny * d);
                let (Some(o), Some(i), Some(oo), Some(ii)) = (at(near), at(-near), at(far), at(-far)) else { continue };
                // The light of an aura gets weaker evenly; only what changes at the line itself counts.
                let step = o - i;
                let step = step.signum() * (step.abs() - ((oo - o) + (i - ii)).abs() * 0.5).max(0.0);
                let noise = (1.0 + 0.03 * (o + i) * 0.5) * p.clarity[c];
                *sum += (step / noise).clamp(-1.0, 1.0);
            }
        }
    }
    let mut best = 0.0f32;
    for c in 0..3 {
        let all: f32 = sums.iter().map(|s| s[c]).sum();
        best = best.max(all.abs() / (4 * SAMPLES) as f32);
        // The character's aura can hide the sides next to it. Two that meet in a corner are enough to tell where
        // the pad is.
        for i in 0..4 {
            let two = sums[i][c] + sums[(i + 1) % 4][c];
            best = best.max(TWO_SIDES * two.abs() / (2 * SAMPLES) as f32);
        }
    }
    best
}

/// Find the pad in pictures of (at least) [`area`].
pub fn find(frames: &[Frame], client: Rect) -> Option<Pad> {
    let planes = Planes::new(frames)?;
    let (cx, cy) = (client.x as f32 + client.w as f32 / 2.0, client.y as f32 + client.h as f32 / 2.0);
    let origin = (cx - frames[0].rect.x as f32, cy - frames[0].rect.y as f32);
    let best = |pitches: &mut dyn Iterator<Item = u32>| search(&planes, origin, client.h as f32, pitches);
    let usual = best(&mut [PITCH].into_iter());
    let pad = if usual.score >= SEEN { usual } else { best(&mut PITCHES.step_by(2)) };
    (pad.score >= SEEN).then_some(pad)
}

fn search(planes: &Planes, origin: (f32, f32), height: f32, pitches: &mut dyn Iterator<Item = u32>) -> Pad {
    const COARSE: f32 = 0.35;
    let mut best = Pad { x: 0.0, y: 0.0, pitch: 0.0, score: 0.0 };
    let look = |x: f32, y: f32, pitch: f32, best: &mut Pad| {
        let score = score(planes, origin, height, (x, y, pitch));
        if score > best.score {
            *best = Pad { x, y, pitch, score };
        }
    };
    let steps = (REACH / COARSE) as i32;
    for pitch in pitches {
        for ix in -steps..=steps {
            for iy in -steps..=steps {
                look(ix as f32 * COARSE, iy as f32 * COARSE, pitch as f32, &mut best);
            }
        }
    }
    for step in [0.17, 0.08, 0.04] {
        let from = best;
        for ix in -2..=2 {
            for iy in -2..=2 {
                look(from.x + ix as f32 * step, from.y + iy as f32 * step, from.pitch, &mut best);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::capture::frame_from_png;

    const CLIENT: Rect = Rect { x: 0, y: 0, w: 1920, h: 1017 };

    fn shot(name: &str) -> image::RgbaImage {
        let png = match name {
            "night" => &include_bytes!("../../tests/fixtures/spawn_pad/night.png")[..],
            "aura" => &include_bytes!("../../tests/fixtures/spawn_pad/aura.png")[..],
            "aura_in_front" => &include_bytes!("../../tests/fixtures/spawn_pad/aura_in_front.png")[..],
            "sandstorm" => &include_bytes!("../../tests/fixtures/spawn_pad/sandstorm.png")[..],
            "aura_night" => &include_bytes!("../../tests/fixtures/spawn_pad/aura_night.png")[..],
            _ => &include_bytes!("../../tests/fixtures/spawn_pad/elsewhere.png")[..],
        };
        image::load_from_memory(png).unwrap().to_rgba8()
    }

    fn frame(img: &image::RgbaImage, client: Rect) -> Frame {
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let at = area(client);
        frame_from_png(&png.into_inner(), (at.x, at.y)).unwrap()
    }

    /// Where the pad is in a picture from straight above, taken from the same spot.
    const SEEN_FROM_ABOVE: [(&str, f32, f32); 3] =
        [("night", 1.9, 2.8), ("aura", -2.9, 2.45), ("aura_night", -0.5, 2.9)];

    #[test]
    fn finds_the_pad_at_night_and_behind_an_aura() {
        for (name, x, y) in SEEN_FROM_ABOVE {
            let pad = find(&[frame(&shot(name), CLIENT)], CLIENT).unwrap();
            assert!((pad.x - x).abs() < 0.4 && (pad.y - y).abs() < 0.4, "{name}: {pad:?}");
        }
    }

    /// The character stands at the far corner, and its aura covers both sides there.
    #[test]
    fn finds_the_pad_when_an_aura_hides_two_sides() {
        let pad = find(&[frame(&shot("aura_in_front"), CLIENT)], CLIENT).unwrap();
        assert!((pad.x - 1.9).abs() < 0.4 && (pad.y + 4.4).abs() < 0.4, "{pad:?}");
    }

    /// The pad is three shades brighter than the ground.
    #[test]
    fn finds_the_pad_in_a_sandstorm() {
        let pad = find(&[frame(&shot("sandstorm"), CLIENT)], CLIENT).unwrap();
        assert!((pad.x - 2.1).abs() < 0.4 && (pad.y + 2.3).abs() < 0.4, "{pad:?}");
    }

    #[test]
    fn finds_the_pad_in_a_window_of_another_size() {
        for (w, h) in [(1280, 720), (2560, 1417)] {
            let client = Rect::new(200, 100, w, h);
            let at = area(client);
            for (name, x, y) in SEEN_FROM_ABOVE {
                let img = image::imageops::resize(
                    &shot(name),
                    at.w as u32,
                    at.h as u32,
                    image::imageops::FilterType::Triangle,
                );
                let pad = find(&[frame(&img, client)], client).unwrap_or_else(|| panic!("{name} at {w}x{h}"));
                assert!((pad.x - x).abs() < 0.5 && (pad.y - y).abs() < 0.5, "{name} at {w}x{h}: {pad:?}");
            }
        }
    }

    #[test]
    fn sees_no_pad_where_there_is_none() {
        assert_eq!(find(&[frame(&shot("elsewhere"), CLIENT)], CLIENT), None);
        assert_eq!(find(&[], CLIENT), None);
        // Light that gets weaker evenly has no edges.
        let at = area(CLIENT);
        let glow = image::RgbaImage::from_fn(at.w as u32, at.h as u32, |x, y| {
            let d = (x as f32 - 105.0).hypot(y as f32 - 108.0);
            image::Rgba([(220.0 - d).max(0.0) as u8, 60, 80, 255])
        });
        assert_eq!(find(&[frame(&glow, CLIENT)], CLIENT), None);
    }
}
