// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the pupil someone points at: the patch of the flash's colour
//! nearest the point, as an ellipse. Plain colour and shape, no AI model.

use std::collections::VecDeque;

use super::{RedEyes, glows, luminance, redness, shares, typical};
use crate::buffer::{Image, Rect};
use crate::mask::Frame;
use crate::pipeline::{self, DevelopSettings};
use crate::raw::CameraImage;

/// How far from the point a pupil may be looked for, as a fraction of the
/// photo's width: the most that is searched.
pub const MAX_REACH: f64 = 0.25;
/// Fewest pixels a pupil may have.
const MIN_PIXELS: usize = 12;
/// A pupil's shape: its height against its width, and how much of its
/// ellipse it must fill (a lid may cover some).
const ASPECT: (f64, f64) = (0.35, 2.9);
const MIN_FILL: f64 = 0.6;
/// A row or column counts towards the ellipse with at least this share of
/// the longest one's pixels, so a thin spur doesn't stretch it.
const SPUR: f64 = 0.2;
/// Darkest red looked at (scene-linear): below it, colour is noise.
const FLOOR: f32 = 0.002;
/// A pet eye's surroundings are at most this bright against its glow.
const PET_CONTRAST: f32 = 0.75;

/// A pupil: centre and half-extents, as [`amb_presets::red_eye::Eye`] has
/// them (fractions of the photo's width and height).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pupil {
    pub centre: (f64, f64),
    pub size: (f64, f64),
}

/// A patch of pixels: its bounds (inclusive) and area.
struct Patch {
    x: (usize, usize),
    y: (usize, usize),
    area: usize,
}

impl Patch {
    fn half(&self) -> (f64, f64) {
        (
            (self.x.1 - self.x.0 + 1) as f64 / 2.0,
            (self.y.1 - self.y.0 + 1) as f64 / 2.0,
        )
    }

    fn centre(&self) -> (f64, f64) {
        (
            (self.x.0 + self.x.1) as f64 / 2.0,
            (self.y.0 + self.y.1) as f64 / 2.0,
        )
    }

    /// Whether it can be a pupil in a `w`×`h` window.
    fn plausible(&self, w: usize, h: usize) -> bool {
        let (a, b) = self.half();
        let whole = self.x.0 > 0 && self.y.0 > 0 && self.x.1 + 1 < w && self.y.1 + 1 < h;
        whole
            && self.area >= MIN_PIXELS
            && (ASPECT.0..=ASPECT.1).contains(&(b / a))
            && self.area as f64 >= MIN_FILL * std::f64::consts::PI * a * b
    }
}

/// The pupil at `at` (fractions of the photo), looked for within `reach` of
/// it (a fraction of the photo's width) on `img` as `s` frames it. `None`
/// when nothing there looks like one.
pub fn find(
    img: &CameraImage,
    s: &DevelopSettings,
    at: (f64, f64),
    reach: f64,
    pet: bool,
) -> Option<Pupil> {
    // The photo's own light: no local edits, and no eye already corrected.
    let mut s = pipeline::solve_upright(img, s);
    s.masks = Default::default();
    s.spots = Default::default();
    s.red_eyes = RedEyes::default();
    s.effects.clear();
    s.dehaze = 0.0;
    s.rolloff = 0.0;
    s.glow = Default::default();
    let crop = s.crop.rendered(img.width, img.height, img.shot.sensor);
    let frame = Frame::new((img.width, img.height), crop.as_ref());
    let (w, h) = pipeline::output_size(img, &s);
    let (fx, fy) = frame.pixel(at.0, at.1);
    let (cx, cy) = frame.target(fx, fy);
    if !(0.0..w as f64).contains(&cx) || !(0.0..h as f64).contains(&cy) {
        return None;
    }
    let reach = (reach.min(MAX_REACH) * frame.width * frame.scale()).max(4.0);
    // Room for a pupil whose middle is as far as `reach`.
    let room = 2.0 * reach + 2.0;
    let (x0, y0) = ((cx - room).max(0.0) as usize, (cy - room).max(0.0) as usize);
    let window = Rect {
        x: x0,
        y: y0,
        width: ((cx + room) as usize + 1).min(w) - x0,
        height: ((cy + room) as usize + 1).min(h) - y0,
    };
    let globals = if pipeline::needs_globals(&s) {
        let small = crate::raw::downscale(img, pipeline::GLOBALS_LONG_SIDE);
        pipeline::measure_globals(img, &small, &s)
    } else {
        Default::default()
    };
    let light = pipeline::scene_region(img, &s, window, &globals);
    let point = (cx - x0 as f64, cy - y0 as f64);
    let patch = if pet {
        find_glow(&light, point, reach)
    } else {
        find_red(&light, point, reach)
    }?;
    let (px, py) = patch.centre();
    let (fx, fy) = frame.source(px + x0 as f64, py + y0 as f64);
    let (a, b) = patch.half();
    Some(Pupil {
        centre: ((fx + 0.5) / frame.width, (fy + 0.5) / frame.height),
        size: (
            a / frame.scale() / frame.width,
            b / frame.scale() / frame.height,
        ),
    })
}

/// The red patch near `point` that is largest for how far it is.
fn find_red(img: &Image, point: (f64, f64), reach: f64) -> Option<Patch> {
    let like: Vec<bool> = (img.rgb.chunks_exact(3))
        .map(|c| c[0] > FLOOR && redness([c[0], c[1], c[2]]) > 0.5)
        .collect();
    let mut seen = vec![false; like.len()];
    let mut best: Option<(f64, Patch)> = None;
    for y in 0..img.height {
        for x in 0..img.width {
            let i = y * img.width + x;
            let d = (x as f64 - point.0).hypot(y as f64 - point.1);
            if !like[i] || seen[i] || d > reach {
                continue;
            }
            let Some(p) = patch(&like, &mut seen, (img.width, img.height), (x, y)) else {
                continue;
            };
            if !p.plausible(img.width, img.height) {
                continue;
            }
            let (px, py) = p.centre();
            let far = (px - point.0).hypot(py - point.1) / reach;
            let score = p.area as f64 * (-4.0 * far * far).exp();
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The patch like the colour under `point` that is brighter than what is
/// round it. The colour is taken on wider and wider discs until one gives a
/// pupil, so a point on the catchlight works too.
fn find_glow(img: &Image, point: (f64, f64), reach: f64) -> Option<Patch> {
    let (w, h) = (img.width, img.height);
    let near = |r: f64| -> Vec<(usize, usize)> {
        let span =
            |c: f64, max: usize| ((c - r).max(0.0) as usize)..((c + r) as usize + 1).min(max);
        span(point.1, h)
            .flat_map(|y| span(point.0, w).map(move |x| (x, y)))
            .filter(|&(x, y)| (x as f64 - point.0).hypot(y as f64 - point.1) <= r)
            .collect()
    };
    let mut r = 1.5;
    while r <= reach {
        let disc = near(r);
        let pixels: Vec<[f32; 3]> = disc.iter().map(|&(x, y)| img.get(x, y)).collect();
        let colour = typical(&pixels)?;
        let level = luminance(colour);
        let like: Vec<bool> = (img.rgb.chunks_exact(3))
            .map(|c| level > FLOOR && glows([c[0], c[1], c[2]], level, shares(colour)) > 0.5)
            .collect();
        let seed = disc.iter().copied().find(|&(x, y)| like[y * w + x]);
        let found = seed.and_then(|s| patch(&like, &mut vec![false; like.len()], (w, h), s));
        if let Some(p) = found.filter(|p| p.plausible(w, h)) {
            if around(img, &p) < level * PET_CONTRAST {
                return Some(p);
            }
        }
        r *= 1.6;
    }
    None
}

/// The median luminance just outside a patch's ellipse.
fn around(img: &Image, p: &Patch) -> f32 {
    let ((cx, cy), (a, b)) = (p.centre(), p.half());
    let mut ring = Vec::new();
    let span = |c: f64, r: f64, max: usize| {
        ((c - 1.5 * r).max(0.0) as usize)..((c + 1.5 * r) as usize + 2).min(max)
    };
    for y in span(cy, b, img.height) {
        for x in span(cx, a, img.width) {
            let rho = ((x as f64 - cx) / a).hypot((y as f64 - cy) / b);
            if (1.15..1.5).contains(&rho) {
                ring.push(luminance(img.get(x, y)));
            }
        }
    }
    if ring.is_empty() {
        return f32::INFINITY;
    }
    super::median(&mut ring)
}

/// The connected patch of `like` pixels holding `from` (marked in `seen`),
/// its bounds without thin spurs. `None` when it is too small to be one.
fn patch(
    like: &[bool],
    seen: &mut [bool],
    (w, h): (usize, usize),
    from: (usize, usize),
) -> Option<Patch> {
    let (mut rows, mut columns) = (vec![0usize; h], vec![0usize; w]);
    let mut area = 0;
    let mut queue = VecDeque::from([from]);
    seen[from.1 * w + from.0] = true;
    while let Some((x, y)) = queue.pop_front() {
        area += 1;
        rows[y] += 1;
        columns[x] += 1;
        let next = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ];
        for (nx, ny) in next {
            if nx < w && ny < h && like[ny * w + nx] && !seen[ny * w + nx] {
                seen[ny * w + nx] = true;
                queue.push_back((nx, ny));
            }
        }
    }
    if area < MIN_PIXELS {
        return None;
    }
    let bounds = |counts: &[usize]| -> Option<(usize, usize)> {
        let least = (*counts.iter().max()? as f64 * SPUR).max(1.0);
        let counted = |n: &usize| *n as f64 >= least;
        Some((
            counts.iter().position(counted)?,
            counts.iter().rposition(counted)?,
        ))
    };
    Some(Patch {
        x: bounds(&columns)?,
        y: bounds(&rows)?,
        area,
    })
}
