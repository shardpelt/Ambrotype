// SPDX-License-Identifier: GPL-3.0-or-later
//! The Color Mixer (HSL), the black & white mix, Saturation and Vibrance.
//!
//! Ours, not Adobe's: fitted on 2026-12-13 to Lightroom Classic 16's renders
//! of a chart of 864 colours and of ten cameras' raws
//! (docs/lightroom-trial-plan.md, section 6, 11b). All of it works on the hue,
//! saturation and value of linear ProPhoto, before the base tone curve, in
//! this order: the bands, Saturation, Vibrance.

use crate::buffer::luminance_weights;
use crate::color::{ColorControls, ColorStrengths};
use crate::math::{from_hsv, smoothstep, to_hsv};

/// The bands' hues in degrees, in [`crate::color::BANDS`] order. Between two
/// of them a colour belongs to both, along a smoothstep.
const CENTRES: [f32; 8] = [0.0, 30.0, 55.0, 95.0, 160.0, 230.0, 275.0, 330.0];
/// Hue ±100 turns a band this far towards the next or the previous one, but
/// at least [`MIN_TURN`] degrees.
const TURN: f32 = 0.9;
const MIN_TURN: f32 = 30.0;
/// A band's Saturation above 0 raises the lowest channel's share of the
/// highest, 1 − S, to the power 1 / (1 − k), where k at 100 is the first
/// number × (1 + the second × S²) × value ^ the third.
const SAT_UP: [f32; 3] = [0.375, 0.197, -0.198];
/// k stays below this, so a dark, saturated colour keeps a finite power.
const SAT_UP_MAX: f32 = 0.9;

/// Vibrance above 0 holds back on skin: fully between hues 0° and 43°,
/// fading out to 300° and 60°. What is held back is the first number less
/// the second × the slider.
const SKIN_FADE: [f32; 3] = [300.0, 43.0, 60.0];
const SKIN_HOLD: [f32; 2] = [0.64, 0.28];

/// How dark a full colour's grey is without a mix, every 10° of hue: the grey
/// is value × (1 − S × this).
const GREY: [f32; 36] = [
    0.718, 0.594, 0.474, 0.356, 0.237, 0.126, 0.042, 0.097, 0.127, 0.153, 0.177, 0.196, //
    0.226, 0.233, 0.252, 0.270, 0.303, 0.371, 0.432, 0.540, 0.627, 0.712, 0.801, 0.863, //
    0.921, 0.867, 0.855, 0.841, 0.825, 0.803, 0.773, 0.759, 0.738, 0.721, 0.717, 0.717,
];
/// What each band of the black & white mix adds to a full colour's grey, as a
/// share of its value: gain and power of the slider above 0, then below.
const GREY_MIX: [[f32; 4]; 8] = [
    [2.16, 1.35, 1.52, 1.05],
    [1.90, 1.20, 2.02, 1.16],
    [2.18, 1.09, 2.70, 1.17],
    [2.02, 1.08, 2.30, 1.11],
    [2.00, 1.15, 2.18, 1.14],
    [2.03, 1.35, 1.24, 1.00],
    [1.94, 1.28, 1.42, 1.06],
    [1.93, 1.27, 1.46, 1.00],
];
/// A darkened grey nears black along a soft toe instead of stopping at it.
/// Its width in linear light is the first number × value ^ the second, with
/// the value held above the third.
const GREY_TOE: [f32; 3] = [0.069, 0.336, 0.02];

/// Where [`RESPONSE`]'s rows and columns lie: value, then saturation.
const VALUES: [f32; 5] = [0.03, 0.1, 0.25, 0.5, 1.0];
const SATS: [f32; 6] = [0.0, 0.22, 0.5, 0.75, 0.92, 1.0];
/// What a band's Luminance (the first eight numbers) and Vibrance (the last
/// eight) do to a colour's highest and lowest channel, in pairs, at −100, −50,
/// 50 and 100: the change as a share of the channel, but of the highest
/// channel for the lowest one below 0.
const RESPONSE: [[[f32; 16]; 6]; 5] = [
    [
        [0.0; 16],
        [
            -0.066, -0.058, -0.049, -0.040, 0.047, 0.043, 0.060, 0.040, -0.260, -0.044, -0.128,
            0.004, 0.033, -0.053, 0.068, -0.176,
        ],
        [
            -0.178, -0.096, -0.097, -0.049, 0.109, 0.092, 0.190, 0.165, -0.328, 0.097, -0.162,
            0.104, 0.046, -0.172, 0.094, -0.694,
        ],
        [
            -0.346, -0.095, -0.157, -0.049, 0.191, 0.149, 0.456, 0.407, -0.325, 0.232, -0.163,
            0.187, 0.037, -0.475, 0.076, -1.198,
        ],
        [
            -0.496, -0.051, -0.235, 0.000, 0.321, 0.153, 0.940, 0.750, -0.225, 0.323, -0.104,
            0.237, 0.026, -0.673, 0.054, -1.180,
        ],
        [
            -0.612, -0.003, -0.316, 0.021, 0.481, 0.145, 1.461, 1.120, -0.106, 0.347, -0.044,
            0.220, 0.011, -0.879, 0.025, -1.101,
        ],
    ],
    [
        [0.0; 16],
        [
            -0.268, -0.247, -0.157, -0.137, 0.160, 0.160, 0.274, 0.296, -0.283, -0.079, -0.141,
            -0.016, 0.039, -0.090, 0.084, -0.304,
        ],
        [
            -0.547, -0.283, -0.303, -0.163, 0.313, 0.366, 0.604, 0.724, -0.407, 0.016, -0.206,
            0.062, 0.057, -0.201, 0.117, -0.766,
        ],
        [
            -0.714, -0.201, -0.403, -0.106, 0.437, 0.542, 1.019, 1.271, -0.360, 0.188, -0.182,
            0.147, 0.046, -0.398, 0.091, -1.078,
        ],
        [
            -0.763, -0.058, -0.455, -0.039, 0.578, 0.670, 1.308, 1.779, -0.209, 0.259, -0.107,
            0.150, 0.027, -0.613, 0.055, -0.912,
        ],
        [
            -0.794, 0.000, -0.469, -0.002, 0.629, 0.908, 1.490, 2.337, -0.079, 0.270, -0.039,
            0.144, 0.009, -0.941, 0.018, -0.961,
        ],
    ],
    [
        [0.0; 16],
        [
            -0.496, -0.440, -0.255, -0.238, 0.257, 0.306, 0.558, 0.627, -0.223, -0.017, -0.109,
            0.017, 0.028, -0.074, 0.060, -0.288,
        ],
        [
            -0.781, -0.440, -0.445, -0.270, 0.540, 0.619, 1.178, 1.302, -0.324, 0.089, -0.165,
            0.090, 0.051, -0.176, 0.113, -0.484,
        ],
        [
            -0.926, -0.242, -0.529, -0.180, 0.769, 1.006, 1.698, 2.071, -0.266, 0.240, -0.135,
            0.168, 0.037, -0.362, 0.074, -1.050,
        ],
        [
            -0.980, -0.097, -0.578, -0.061, 0.725, 1.231, 1.528, 2.756, -0.154, 0.287, -0.072,
            0.176, 0.019, -0.624, 0.038, -0.921,
        ],
        [
            -1.008, -0.001, -0.619, 0.003, 0.747, 1.682, 1.483, 3.527, -0.070, 0.262, -0.036,
            0.136, 0.009, -0.994, 0.019, -0.881,
        ],
    ],
    [
        [0.0; 16],
        [
            -0.581, -0.541, -0.324, -0.283, 0.321, 0.379, 0.551, 0.686, -0.160, 0.043, -0.082,
            0.038, 0.018, -0.050, 0.035, -0.155,
        ],
        [
            -0.798, -0.476, -0.481, -0.281, 0.529, 0.717, 0.826, 1.424, -0.292, 0.130, -0.159,
            0.097, 0.059, -0.136, 0.140, -0.293,
        ],
        [
            -0.888, -0.274, -0.536, -0.199, 0.627, 1.004, 1.003, 2.384, -0.272, 0.238, -0.150,
            0.150, 0.049, -0.258, 0.107, -0.802,
        ],
        [
            -0.887, -0.060, -0.514, -0.070, 0.505, 1.445, 0.921, 3.457, -0.124, 0.294, -0.064,
            0.159, 0.013, -0.654, 0.025, -1.126,
        ],
        [
            -0.879, 0.002, -0.498, -0.005, 0.510, 2.348, 0.942, 4.607, -0.048, 0.279, -0.024,
            0.147, 0.006, -1.018, 0.011, -0.905,
        ],
    ],
    [
        [0.0; 16],
        [
            -0.276, -0.497, -0.092, -0.264, 0.039, 0.212, 0.065, 0.417, -0.014, 0.193, -0.005,
            0.115, 0.000, -0.011, 0.000, -0.024,
        ],
        [
            -0.506, -0.515, -0.177, -0.276, -0.090, 0.592, -0.112, 1.160, -0.058, 0.340, -0.025,
            0.193, 0.000, -0.107, -0.011, -0.250,
        ],
        [
            -0.415, -0.239, -0.093, -0.191, -0.168, 0.937, -0.195, 2.381, -0.006, 0.405, 0.007,
            0.225, -0.005, -0.229, -0.015, -0.555,
        ],
        [
            -0.364, -0.083, -0.070, -0.083, -0.050, 1.602, -0.172, 3.924, -0.008, 0.343, -0.002,
            0.189, 0.003, -0.694, 0.005, -0.892,
        ],
        [
            -0.370, 0.001, -0.093, 0.002, -0.047, 2.818, -0.150, 5.566, -0.013, 0.277, -0.007,
            0.140, 0.002, -1.023, 0.004, -0.945,
        ],
    ],
];

/// Prepared sliders, ready to run on pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Mixer {
    /// Per band: the turn in degrees, then the sliders as fractions.
    hue: [f32; 8],
    sat: [f32; 8],
    lum: [f32; 8],
    /// Black & white and its mix, instead of the three above.
    grey: Option<[f32; 8]>,
    saturation: f32,
    vibrance: f32,
}

impl Mixer {
    /// `None` when nothing here is set.
    pub fn new(c: &ColorControls, k: ColorStrengths) -> Option<Mixer> {
        let bands = |i: usize, k: f32| c.hsl.map(|b| b[i] as f32 / 100.0 * k);
        let mut hue = bands(0, k.hsl_hue);
        for (i, h) in hue.iter_mut().enumerate() {
            let side = if *h < 0.0 { (i + 7) % 8 } else { i };
            *h *= (TURN * gap(side)).max(MIN_TURN);
        }
        let m = Mixer {
            hue,
            sat: bands(1, 1.0),
            lum: bands(2, k.hsl_lum),
            grey: c.grayscale.then(|| c.gray_mix.map(|v| v as f32 / 100.0)),
            saturation: c.saturation as f32 / 100.0,
            vibrance: c.vibrance as f32 / 100.0 * k.vibrance,
        };
        let still = |b: &[f32; 8]| b.iter().all(|v| *v == 0.0);
        let idle = m.grey.is_none()
            && [&m.hue, &m.sat, &m.lum].into_iter().all(still)
            && m.saturation == 0.0
            && m.vibrance == 0.0;
        (!idle).then_some(m)
    }

    /// Everything a pixel needs, one list after the other, for running this
    /// elsewhere (the GPU's color.wgsl reads it by place): black & white (0
    /// or 1), Saturation, Vibrance; the bands' turns, Saturation, Luminance
    /// and grey mix; then the tables above.
    pub fn numbers(&self) -> Vec<f32> {
        let mut n = vec![
            self.grey.is_some() as u32 as f32,
            self.saturation,
            self.vibrance,
        ];
        n.extend([self.hue, self.sat, self.lum].as_flattened());
        n.extend(self.grey.unwrap_or_default());
        n.extend(CENTRES);
        n.extend(GREY);
        n.extend(GREY_MIX.as_flattened());
        n.extend(VALUES);
        n.extend(SATS);
        n.extend(RESPONSE.as_flattened().as_flattened());
        n
    }

    /// One linear ProPhoto pixel. Greys have no hue and stay as they are.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let Some((hue, sat, value)) = to_hsv(rgb) else {
            return rgb;
        };
        let hue = hue.rem_euclid(360.0);
        let sat = sat.min(1.0);
        let near = bands_at(hue);
        if let Some(mix) = &self.grey {
            return [grey(mix, near, hue, sat, value); 3];
        }
        let amount = |of: &[f32; 8]| near.iter().map(|&(i, w)| w * of[i]).sum::<f32>();
        let (turn, ds, dl) = (amount(&self.hue), amount(&self.sat), amount(&self.lum));
        let mut c = rgb;
        if turn != 0.0 || ds != 0.0 || dl != 0.0 {
            let (mut hi, mut lo) = (value, value * (1.0 - sat));
            if dl != 0.0 {
                (hi, lo) = respond(0, dl, sat, value, hi, lo);
            }
            if ds > 0.0 && hi > 0.0 {
                let s = 1.0 - lo / hi;
                let k = SAT_UP[0]
                    * (1.0 + SAT_UP[1] * s * s)
                    * hi.clamp(VALUES[0], 1.0).powf(SAT_UP[2])
                    * ds;
                lo = hi * (1.0 - s).powf(1.0 / (1.0 - k.min(SAT_UP_MAX)));
            } else if ds < 0.0 {
                let mid = (hi + lo) / 2.0;
                let keep = (1.0 + ds).max(0.0);
                (hi, lo) = (mid + (hi - mid) * keep, mid + (lo - mid) * keep);
            }
            c = rebuild(hue + turn, hi, lo);
        }
        if self.saturation != 0.0 {
            let w = luminance_weights();
            let y = w[0] * c[0] + w[1] * c[1] + w[2] * c[2];
            c = c.map(|v| (y + (v - y) * (1.0 + self.saturation)).max(0.0));
        }
        if self.vibrance != 0.0
            && let Some((hue, sat, value)) = to_hsv(c)
        {
            let sat = sat.min(1.0);
            let amount = if self.vibrance > 0.0 {
                let hold = SKIN_HOLD[0] - SKIN_HOLD[1] * self.vibrance;
                self.vibrance * (1.0 - skin(hue.rem_euclid(360.0)) * hold)
            } else {
                self.vibrance
            };
            let (hi, lo) = respond(8, amount, sat, value, value, value * (1.0 - sat));
            c = rebuild(hue, hi, lo);
        }
        c
    }
}

/// Degrees from band `i`'s centre to the next one's.
fn gap(i: usize) -> f32 {
    let next = if i == 7 { 360.0 } else { CENTRES[i + 1] };
    next - CENTRES[i]
}

/// The two bands a hue (0..360) lies between, with their shares.
fn bands_at(hue: f32) -> [(usize, f32); 2] {
    let i = CENTRES.iter().rposition(|c| hue >= *c).unwrap_or(0);
    let t = smoothstep(0.0, 1.0, (hue - CENTRES[i]) / gap(i));
    [(i, 1.0 - t), ((i + 1) % 8, t)]
}

/// How much of Vibrance's skin protection a hue (0..360) gets.
fn skin(hue: f32) -> f32 {
    let [from, flat, end] = SKIN_FADE;
    if hue >= from {
        (hue - from) / (360.0 - from)
    } else {
        ((end - hue) / (end - flat)).clamp(0.0, 1.0)
    }
}

/// The place of `v` in a rising list: the point below it, and how far it is
/// to the next.
fn place(list: &[f32], v: f32) -> (usize, f32) {
    let i = list[1..list.len() - 1].iter().filter(|p| v >= **p).count();
    (i, ((v - list[i]) / (list[i + 1] - list[i])).clamp(0.0, 1.0))
}

/// [`RESPONSE`] from number `at` on, for a colour of this saturation and
/// value, on its highest and lowest channels.
fn respond(at: usize, amount: f32, sat: f32, value: f32, hi: f32, lo: f32) -> (f32, f32) {
    let ((i, a), (j, b)) = (place(&VALUES, value), place(&SATS, sat));
    let read = |n: usize| {
        let row = |i: usize| RESPONSE[i][j][at + n] * (1.0 - b) + RESPONSE[i][j + 1][at + n] * b;
        row(i) * (1.0 - a) + row(i + 1) * a
    };
    let y = amount.abs();
    // A curve through 0, the value at 50 and the one at 100.
    let (half, full) = if amount > 0.0 { (4, 6) } else { (2, 0) };
    let change =
        |c: usize| read(half + c) * y * (4.0 - 4.0 * y) + read(full + c) * y * (2.0 * y - 1.0);
    let low = if amount > 0.0 {
        lo * (1.0 + change(1))
    } else {
        lo + value * change(1)
    };
    let hi = (hi * (1.0 + change(0))).max(0.0);
    (hi, low.clamp(0.0, hi))
}

/// The colour of a hue in degrees with these highest and lowest channels.
fn rebuild(hue: f32, hi: f32, lo: f32) -> [f32; 3] {
    if hi <= 0.0 {
        return [0.0; 3];
    }
    from_hsv(hue, 1.0 - lo / hi, hi)
}

/// A colour's grey under the black & white mix.
fn grey(mix: &[f32; 8], near: [(usize, f32); 2], hue: f32, sat: f32, value: f32) -> f32 {
    let at = hue / 10.0;
    let i = (at as usize).min(35);
    let t = at - i as f32;
    let plain = 1.0 - sat * (GREY[i] * (1.0 - t) + GREY[(i + 1) % 36] * t);
    let m: f32 = near.iter().map(|&(i, w)| w * mix[i]).sum();
    if m == 0.0 {
        return value * plain;
    }
    let side = if m > 0.0 { 0 } else { 2 };
    let of = |n: usize| {
        near.iter()
            .map(|&(i, w)| w * GREY_MIX[i][side + n])
            .sum::<f32>()
    };
    let add = of(0) * m.abs().powf(of(1));
    if m > 0.0 {
        return value * (plain + sat * add);
    }
    let [width, by_value, least] = GREY_TOE;
    let t = width * value.clamp(least, 1.0).powf(by_value);
    // What the toe adds to a line at `v`.
    let toe = |v: f32| t * (-v / t).exp().ln_1p();
    let dark = value * (plain - sat * add);
    // Far below black nothing is left, and the exponential would overflow.
    let soft = if dark < -20.0 * t {
        0.0
    } else {
        dark + toe(dark)
    };
    (soft - toe(value * plain)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{BANDS, DEFAULT_STRENGTHS};
    use crate::math::srgb_encode;

    /// A setting by Lightroom's name at a value.
    fn set(name: &str, value: f64) -> ColorControls {
        let mut c = ColorControls::default();
        let band = |kind: &str| {
            BANDS
                .iter()
                .position(|b| name.strip_prefix(kind) == Some(b))
        };
        match name {
            "Saturation" => c.saturation = value,
            "Vibrance" => c.vibrance = value,
            "ConvertToGrayscale" => c.grayscale = true,
            _ => {
                if let Some(i) = band("GrayMixer") {
                    c.grayscale = true;
                    c.gray_mix[i] = value;
                } else {
                    let (k, i) = ["Hue", "Saturation", "Luminance"]
                        .iter()
                        .enumerate()
                        .find_map(|(k, kind)| Some((k, band(&format!("{kind}Adjustment"))?)))
                        .expect("a band's setting");
                    c.hsl[i][k] = value;
                }
            }
        }
        c
    }

    fn run(c: &ColorControls, rgb: [f32; 3]) -> [f32; 3] {
        Mixer::new(c, DEFAULT_STRENGTHS).map_or(rgb, |m| m.apply(rgb))
    }

    /// Patches of the hue chart (linear ProPhoto) as Lightroom rendered them
    /// without the setting and with it (trial, sessions 1a and 10).
    #[test]
    fn colours_move_as_lightrooms_do() {
        for (name, value, from, lightroom) in [
            (
                "HueAdjustmentGreen",
                50.0,
                [0.2001, 0.3961, 0.1683],
                [0.1630, 0.4004, 0.2267],
            ),
            (
                "HueAdjustmentBlue",
                -100.0,
                [0.1681, 0.2343, 0.3972],
                [0.1773, 0.4073, 0.3367],
            ),
            (
                "SaturationAdjustmentRed",
                -50.0,
                [0.3966, 0.1998, 0.1683],
                [0.3522, 0.2354, 0.2167],
            ),
            (
                "SaturationAdjustmentAqua",
                100.0,
                [0.0873, 0.1479, 0.1372],
                [0.0423, 0.1508, 0.1316],
            ),
            (
                "SaturationAdjustmentPurple",
                50.0,
                [0.6183, 0.3204, 0.7472],
                [0.6045, 0.2645, 0.7517],
            ),
            (
                "LuminanceAdjustmentOrange",
                -100.0,
                [0.3966, 0.3105, 0.1683],
                [0.1164, 0.0833, 0.0285],
            ),
            (
                "LuminanceAdjustmentYellow",
                50.0,
                [0.3966, 0.3961, 0.1683],
                [0.6016, 0.6010, 0.3004],
            ),
            (
                "LuminanceAdjustmentMagenta",
                100.0,
                [0.1481, 0.0872, 0.1264],
                [0.2420, 0.1476, 0.2084],
            ),
            (
                "Saturation",
                50.0,
                [0.1681, 0.3105, 0.3972],
                [0.1174, 0.3310, 0.4610],
            ),
            (
                "Saturation",
                -50.0,
                [0.1681, 0.3105, 0.3972],
                [0.2188, 0.2900, 0.3333],
            ),
            (
                "Vibrance",
                100.0,
                [0.2345, 0.3380, 0.3972],
                [0.1443, 0.3265, 0.4307],
            ),
            (
                "Vibrance",
                100.0,
                [0.3966, 0.3105, 0.2349],
                [0.4245, 0.3056, 0.2010],
            ),
            (
                "Vibrance",
                -50.0,
                [0.0623, 0.1479, 0.0624],
                [0.0763, 0.1209, 0.0764],
            ),
            (
                "ConvertToGrayscale",
                1.0,
                [0.3965, 0.0309, 0.0309],
                [0.1310; 3],
            ),
            (
                "ConvertToGrayscale",
                1.0,
                [0.3965, 0.3961, 0.0309],
                [0.3810; 3],
            ),
            (
                "ConvertToGrayscale",
                1.0,
                [0.1681, 0.1678, 0.3972],
                [0.1877; 3],
            ),
            ("GrayMixerRed", 50.0, [0.3966, 0.1998, 0.1683], [0.4006; 3]),
            (
                "GrayMixerGreen",
                100.0,
                [0.0743, 0.1479, 0.0624],
                [0.2772; 3],
            ),
            (
                "GrayMixerBlue",
                -50.0,
                [0.2345, 0.2586, 0.3972],
                [0.1347; 3],
            ),
            (
                "GrayMixerMagenta",
                -100.0,
                [0.3966, 0.2342, 0.3397],
                [0.0435; 3],
            ),
        ] {
            let c = set(name, value);
            let got = run(&c, from);
            let off = got
                .iter()
                .zip(lightroom)
                .map(|(a, b): (&f32, f32)| (srgb_encode(*a) - srgb_encode(b)).abs())
                .fold(0.0, f32::max);
            // The toe of a darkened grey fits less closely.
            let within = if value < 0.0 && c.grayscale {
                0.07
            } else {
                0.022
            };
            assert!(
                off < within,
                "{name} {value}: {off} off, {got:?}, Lightroom {lightroom:?}"
            );
        }
    }

    #[test]
    fn saturation_runs_before_vibrance() {
        // Vibrance looks at a colour's saturation, so the order shows.
        let c = ColorControls {
            saturation: 60.0,
            vibrance: -80.0,
            ..Default::default()
        };
        let rgb = [0.2, 0.35, 0.4];
        let one = run(&set("Saturation", 60.0), rgb);
        let both = run(&set("Vibrance", -80.0), one);
        for (a, b) in run(&c, rgb).iter().zip(both) {
            assert!((a - b).abs() < 1e-5, "{a} {b}");
        }
        let other = run(&set("Saturation", 60.0), run(&set("Vibrance", -80.0), rgb));
        assert!((other[2] - both[2]).abs() > 0.02, "{other:?} {both:?}");
    }

    /// Greys, black, colours outside the space and light above white: nothing
    /// here may turn a pixel into something that isn't a number.
    #[test]
    fn every_input_stays_finite_and_greys_stay() {
        let mut names = vec!["Saturation".to_string(), "Vibrance".to_string()];
        for b in BANDS {
            for kind in [
                "HueAdjustment",
                "SaturationAdjustment",
                "LuminanceAdjustment",
                "GrayMixer",
            ] {
                names.push(format!("{kind}{b}"));
            }
        }
        for name in &names {
            for value in [-100.0, -1.0, 1.0, 100.0] {
                let c = set(name, value);
                for grey in [0.0, 1e-6, 0.18, 1.0, 3.0] {
                    assert_eq!(run(&c, [grey; 3]), [grey; 3], "{name}");
                }
                for rgb in [
                    [1e-7, 0.0, 0.0],
                    [-0.02, 0.3, 0.1],
                    [4.0, 0.2, 0.0],
                    [0.0, 0.0, 1.0],
                    [0.5, 0.5, 0.499_99],
                ] {
                    let out = run(&c, rgb);
                    assert!(
                        out.iter()
                            .all(|v| v.is_finite() && *v >= -0.02 && *v < 12.0),
                        "{name} {value} {rgb:?}: {out:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_numbers_lie_where_the_gpu_reads_them() {
        let m = Mixer::new(&set("GrayMixerBlue", 40.0), DEFAULT_STRENGTHS).unwrap();
        let n = m.numbers();
        assert_eq!(n[0], 1.0);
        assert_eq!(n[27 + 5], 0.4);
        assert_eq!(n[35..43], CENTRES);
        assert_eq!(n[43..79], GREY);
        assert_eq!(n[79..83], GREY_MIX[0]);
        assert_eq!(n[111..116], VALUES);
        assert_eq!(n[116..122], SATS);
        assert_eq!(n[122 + (2 * 6 + 3) * 16 + 5], RESPONSE[2][3][5]);
        assert_eq!(n.len(), 122 + 5 * 6 * 16);
    }
}
