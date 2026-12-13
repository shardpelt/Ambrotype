// SPDX-License-Identifier: GPL-3.0-or-later
//! Red eye and pet eye correction (docs/design/red-eye.md): `RedEyeInfo`,
//! the eyes Lightroom's Red Eye tool stores, drawn our own way (there is no
//! Lightroom render of a fixed eye to match). No AI model takes part.
//!
//! Inside the pupil the flash's colour is taken out and the rest darkened.
//! Just outside it only what has the flash's colour changes, so a rim the
//! stored size missed goes too, and the iris and the skin stay. On a red
//! eye the light left is green and blue's, and bright neutral pixels (the
//! catchlight, the white of the eye) stay as they are; a pet eye glows in
//! any colour and often to white, so all of its pupil goes dark and a
//! catchlight is drawn.
//!
//! Runs on the scene-linear image right after spot removal, before masks.

use std::collections::BTreeMap;

use amb_presets::Value;
use amb_presets::limits::MAX_RED_EYES;
use amb_presets::red_eye::{self, Eye};

use crate::buffer::{Image, Tile, luminance_weights};
use crate::crop::CropGeometry;
use crate::mask::Frame;
use crate::math::{smoothstep, smoothstep_f64};

mod find;
#[cfg(test)]
mod tests;

pub use find::{MAX_REACH, Pupil, find};

/// Where a pupil's full correction ends and fades out, and where the
/// correction of what has the flash's colour around it does, in pupil radii.
const CORE: (f64, f64) = (0.92, 1.1);
const RIM: (f64, f64) = (1.2, 1.45);
/// The part of the pupil its own colour and level are measured on.
const MEASURED: f64 = 0.7;
/// Pupil Size at 0 and at 100: how large the corrected pupil is against the
/// stored one (the middle, 50, is the stored size).
const PUPIL_SCALE: (f64, f64) = (0.5, 1.5);
/// How red a pixel is by its red against its green and blue (linear
/// ProPhoto): from none to all. Skin is near 1.3, a brown iris 1.4, a red
/// pupil 2 to 5.
const RED: (f32, f32) = (1.6, 2.6);
/// Darken at 100, in stops below the pupil without its red.
const RED_STOPS: f64 = 3.3;
/// Darken on a pet eye, in stops below its glow, at 0 and at 100.
const PET_STOPS: (f64, f64) = (1.5, 9.5);
/// A pet eye's drawn catchlight: its radius in pupil radii, and its light
/// (scene-linear; 1 is white).
const CATCHLIGHT_RADIUS: f64 = 0.17;
const CATCHLIGHT: f32 = 0.8;

/// The eyes to correct.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RedEyes {
    pub eyes: Vec<Eye>,
}

impl RedEyes {
    /// Read `RedEyeInfo`; none with `EnableRedEye` off.
    pub fn from_settings(settings: &BTreeMap<String, Value>) -> RedEyes {
        if !red_eye::enabled(settings) {
            return RedEyes::default();
        }
        let eyes = red_eye::entries(settings).iter().take(MAX_RED_EYES);
        RedEyes {
            eyes: eyes.filter_map(red_eye::read).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.eyes.is_empty()
    }
}

/// An eye laid out on the output.
struct Placed {
    /// The pupil's centre, in frame pixels and in output pixels.
    frame_centre: (f64, f64),
    centre: (f64, f64),
    /// Its stored half-extents, in frame pixels.
    size: (f64, f64),
    /// How much larger the corrected pupil is ([`PUPIL_SCALE`]).
    grow: f64,
    /// How far the correction reads and writes, in output pixels.
    reach: f64,
}

fn place(eye: &Eye, frame: &Frame) -> Option<Placed> {
    let frame_centre = frame.pixel(eye.centre.0, eye.centre.1);
    let size = (eye.size.0 * frame.width, eye.size.1 * frame.height);
    let centre = frame.target(frame_centre.0, frame_centre.1);
    let grow = PUPIL_SCALE.0 + (PUPIL_SCALE.1 - PUPIL_SCALE.0) * eye.pupil_size;
    let reach = size.0.max(size.1) * frame.scale() * (grow * RIM.1).max(MEASURED) + 1.0;
    (size.0 > 0.0
        && size.1 > 0.0
        && reach.is_finite()
        && centre.0.is_finite()
        && centre.1.is_finite())
    .then_some(Placed {
        frame_centre,
        centre,
        size,
        grow,
        reach,
    })
}

/// Where each eye writes and what it reads, in output pixels, as
/// [`crate::retouch::footprints`]: the same box.
pub fn footprints(
    eyes: &RedEyes,
    frame: (usize, usize),
    crop: Option<&CropGeometry>,
) -> Vec<([f64; 4], [f64; 4])> {
    let frame = Frame::new(frame, crop);
    (eyes.eyes.iter())
        .filter_map(|e| place(e, &frame))
        .map(|p| {
            let ((x, y), r) = (p.centre, p.reach + 1.0);
            let area = [x - r, y - r, x + r, y + r];
            (area, area)
        })
        .collect()
}

/// How red a pixel is, 0..1 ([`RED`]).
fn redness(c: [f32; 3]) -> f32 {
    let other = c[1].max(c[2]).max(1e-6);
    smoothstep(RED.0, RED.1, c[0] / other)
}

fn luminance(c: [f32; 3]) -> f32 {
    let w = luminance_weights();
    (w[0] * c[0] + w[1] * c[1] + w[2] * c[2]).max(0.0)
}

/// A pixel's colour without its brightness: its channels' shares.
fn shares(c: [f32; 3]) -> [f32; 3] {
    let c = c.map(|v| v.max(0.0));
    let sum = (c[0] + c[1] + c[2]).max(1e-9);
    c.map(|v| v / sum)
}

/// How much a pixel looks like a pet eye's glow (`level` its luminance,
/// `colour` its [`shares`]), 0..1.
fn glows(c: [f32; 3], level: f32, colour: [f32; 3]) -> f32 {
    let own = shares(c);
    let off: f32 = (0..3).map(|k| (own[k] - colour[k]).abs()).sum();
    smoothstep(0.4, 0.7, luminance(c) / level.max(1e-9)) * (1.0 - smoothstep(0.05, 0.14, off))
}

fn median(values: &mut [f32]) -> f32 {
    let mid = values.len() / 2;
    *values.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// A pupil's typical colour; `None` for no pixels.
fn typical(pixels: &[[f32; 3]]) -> Option<[f32; 3]> {
    if pixels.is_empty() {
        return None;
    }
    Some(std::array::from_fn(|k| {
        median(&mut pixels.iter().map(|p| p[k]).collect::<Vec<_>>())
    }))
}

/// Correct every eye on `img`, which holds `tile` of the output. `frame` is
/// the uncropped photo's size and `crop` the output → frame map, as for
/// masks.
pub fn apply_in(
    img: &mut Image,
    eyes: &RedEyes,
    frame: (usize, usize),
    crop: Option<&CropGeometry>,
    tile: &Tile,
) {
    if eyes.is_empty() || img.pixel_count() == 0 {
        return;
    }
    let frame = Frame::new(frame, crop).in_tile(tile);
    for eye in &eyes.eyes {
        if let Some(p) = place(eye, &frame) {
            correct(img, eye, &p, &frame);
        }
    }
}

fn correct(img: &mut Image, eye: &Eye, p: &Placed, frame: &Frame) {
    let edge = |v: f64, max: usize| (v.max(0.0) as usize).min(max);
    let (x0, x1) = (
        edge((p.centre.0 - p.reach).floor(), img.width),
        edge((p.centre.0 + p.reach).ceil() + 1.0, img.width),
    );
    let (y0, y1) = (
        edge((p.centre.1 - p.reach).floor(), img.height),
        edge((p.centre.1 + p.reach).ceil() + 1.0, img.height),
    );
    // A pixel's place in the pupil: its offset from the centre in pupil radii.
    let offset = |x: usize, y: usize| {
        let (fx, fy) = frame.source(x as f64, y as f64);
        (
            (fx - p.frame_centre.0) / p.size.0,
            (fy - p.frame_centre.1) / p.size.1,
        )
    };
    let mut inside = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let (u, v) = offset(x, y);
            if u.hypot(v) <= MEASURED {
                inside.push(img.get(x, y));
            }
        }
    }
    let Some(pupil) = typical(&inside) else {
        return;
    };
    let fix = Fix::new(eye, pupil);
    // The catchlight's middle, in pupil radii.
    let light = (
        (eye.catchlight_at.0 - 0.5) * 2.0 * p.grow,
        (eye.catchlight_at.1 - 0.5) * 2.0 * p.grow,
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let (u, v) = offset(x, y);
            let rho = u.hypot(v) / p.grow;
            if rho >= RIM.1 {
                continue;
            }
            let c = img.get(x, y);
            let core = (1.0 - smoothstep_f64(CORE.0, CORE.1, rho)) as f32;
            let rim = (1.0 - smoothstep_f64(RIM.0, RIM.1, rho)) as f32;
            let (dark, like) = fix.pixel(c);
            let a = core.max(rim * like) * (1.0 - fix.kept(c));
            let mut out: [f32; 3] = std::array::from_fn(|k| c[k] + (dark - c[k]) * a);
            if eye.pet && eye.catchlight {
                let d = (u - light.0).hypot(v - light.1) / (CATCHLIGHT_RADIUS * p.grow);
                let lit = (1.0 - smoothstep_f64(0.6, 1.2, d)) as f32;
                out = out.map(|v| v + (CATCHLIGHT - v) * lit);
            }
            img.set(x, y, out);
        }
    }
}

/// What to do to the pixels of one eye.
struct Fix {
    pet: bool,
    /// The pupil's own level: its strongest channel (red eye) or its
    /// luminance (pet eye).
    level: f32,
    colour: [f32; 3],
    /// What the pupil's light is multiplied by.
    gain: f32,
}

impl Fix {
    fn new(eye: &Eye, pupil: [f32; 3]) -> Fix {
        let stops = if eye.pet {
            PET_STOPS.0 + (PET_STOPS.1 - PET_STOPS.0) * eye.darken
        } else {
            RED_STOPS * eye.darken
        };
        Fix {
            pet: eye.pet,
            level: if eye.pet {
                luminance(pupil)
            } else {
                pupil[0].max(pupil[1]).max(pupil[2])
            },
            colour: shares(pupil),
            gain: (-stops).exp2() as f32,
        }
    }

    /// The neutral level a pixel goes to, and how much it has the flash's
    /// colour (0..1).
    fn pixel(&self, c: [f32; 3]) -> (f32, f32) {
        if self.pet {
            (luminance(c) * self.gain, glows(c, self.level, self.colour))
        } else {
            let rest = (c[1].max(0.0) + c[2].max(0.0)) / 2.0;
            (rest * self.gain, redness(c))
        }
    }

    /// How much of a pixel stays as it is: on a red eye, what is neutral and
    /// as bright as the pupil (a catchlight, the white of the eye).
    fn kept(&self, c: [f32; 3]) -> f32 {
        if self.pet {
            return 0.0;
        }
        let least = c[0].min(c[1]).min(c[2]);
        smoothstep(0.5, 1.0, least / self.level.max(1e-6))
    }
}
