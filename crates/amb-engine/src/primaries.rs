// SPDX-License-Identifier: GPL-3.0-or-later
//! The Calibration panel: `RedHue`, `RedSaturation`, `GreenHue`,
//! `GreenSaturation`, `BlueHue`, `BlueSaturation` and `ShadowTint`
//! (docs/design/calibration.md).
//!
//! Camera Raw describes these as moving the camera's red, green and blue
//! primaries. In Lightroom each slider is one matrix on scene-linear colour,
//! after the white balance and before the base look: it grows in proportion to
//! the slider and leaves white white (trial, 2026-12-13,
//! docs/lightroom-trial-plan.md, section 6, 15).
//!
//! - **Hue** turns a primary about the grey axis (R = G = B): positive moves
//!   red toward yellow, green toward cyan and blue toward magenta, the order
//!   of the colour wheel.
//! - **Saturation** moves it away from grey (positive) or toward it.
//!
//! On our linear ProPhoto charts the primaries are ProPhoto's own; on a raw
//! with a camera's base look they act as [`RAW_PRIMARIES`].
//!
//! **Shadow Tint** raises the photo's black in some channels: green for
//! positive values (magenta shadows), red and blue for negative ones (green
//! shadows). It takes nearly the same light off everywhere, less in the darks,
//! so it shows in the shadows. Lightroom's amount differs two to three times
//! between photos; ours is the middle of ten raws.
//!
//! The matrix folds into the camera matrix, so it costs nothing per pixel;
//! the shadow tint is one gain per pixel.

use amb_color::matrix::{Mat3, invert3_or_identity, mul3};

/// Strength constants. Hue and saturation are Lightroom Classic 16's, to 1 %
/// (synthetic charts and ten raws, ±25 to ±100); the shadow tint's are the best
/// for the ten raws together.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PrimariesStrengths {
    /// Hue ±100: how far a primary moves about the grey axis, in degrees of a
    /// small turn: 0.33 of red goes to green and leaves blue.
    pub max_hue_deg: f64,
    /// Saturation ±100: the change in the primary's distance from grey
    /// (1 would put it twice as far, or on grey): 0.4 of red leaves green and
    /// blue.
    pub max_saturation: f64,
    /// Shadow Tint +100: the light taken off red, green and blue (scene-linear).
    pub shadow_up: [f64; 3],
    /// The same at −100.
    pub shadow_down: [f64; 3],
    /// The level at which half of that is taken.
    pub shadow_toe: f64,
}

impl Default for PrimariesStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: PrimariesStrengths = PrimariesStrengths {
    max_hue_deg: 32.75,
    max_saturation: 1.2,
    shadow_up: [0.005, 0.022, 0.0],
    shadow_down: [0.019, 0.0, 0.023],
    shadow_toe: 0.045,
};

/// The primaries the sliders move on a raw with a camera's base look: red,
/// green and blue in columns, in linear ProPhoto, each row adding up to 1 as
/// white is the same. One set for all cameras, fitted to ten raws at
/// Temperature 5500 and Tint +150, the only white balance Lightroom rendered
/// them at. They are not the camera matrix's own primaries: those make the
/// hue sliders half as strong again as Lightroom's.
const RAW_PRIMARIES: Mat3 = [
    [1.5749, -0.2746, -0.3002],
    [-0.3782, 1.6950, -0.3168],
    [-0.4181, -0.2867, 1.7048],
];

/// The Calibration panel's sliders, −100..100 each.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CameraCalibration {
    pub shadow_tint: f64,
    /// Hue and saturation of the red, green and blue primaries.
    pub hue: [f64; 3],
    pub saturation: [f64; 3],
}

impl CameraCalibration {
    pub fn is_neutral(&self) -> bool {
        *self == CameraCalibration::default()
    }

    /// The matrix that moves the primaries of a raw with a camera's base look,
    /// in linear ProPhoto; `None` when the sliders leave them alone.
    pub fn raw_matrix(&self, k: &PrimariesStrengths) -> Option<Mat3> {
        let m = self.matrix(k)?;
        let back = invert3_or_identity(&RAW_PRIMARIES);
        Some(mul3(&mul3(&RAW_PRIMARIES, &m), &back))
    }

    /// The same for any other photo, whose primaries are ProPhoto's.
    pub fn matrix(&self, k: &PrimariesStrengths) -> Option<Mat3> {
        if self.hue == [0.0; 3] && self.saturation == [0.0; 3] {
            return None;
        }
        let part = |v: f64| v.clamp(-100.0, 100.0) / 100.0;
        // Each primary's move, in its own column...
        let mut m = [[0.0f64; 3]; 3];
        for i in 0..3 {
            let mut d = [-1.0 / 3.0; 3];
            d[i] += 1.0;
            let aside = rotate_about_grey(d, std::f64::consts::FRAC_PI_2);
            let turn = part(self.hue[i]) * k.max_hue_deg.to_radians();
            let out = part(self.saturation[i]) * k.max_saturation;
            for (r, row) in m.iter_mut().enumerate() {
                row[i] = turn * aside[r] + out * d[r];
            }
        }
        // ...and the diagonal keeping white white.
        for (r, row) in m.iter_mut().enumerate() {
            row[r] += 1.0 - row.iter().sum::<f64>();
        }
        Some(m)
    }

    /// The per-pixel shadow tint, if any: the light to take off each channel
    /// and the toe, for [`tint_shadows`].
    pub fn shadow_tint(&self, k: &PrimariesStrengths) -> Option<([f32; 3], f32)> {
        let v = self.shadow_tint.clamp(-100.0, 100.0) / 100.0;
        let take = if v > 0.0 { k.shadow_up } else { k.shadow_down };
        (v != 0.0).then(|| (take.map(|t| (t * v.abs()) as f32), k.shadow_toe as f32))
    }
}

/// Turn `v` by `theta` about the grey axis (1, 1, 1): red → green → blue for
/// a positive angle (Rodrigues' formula).
fn rotate_about_grey(v: [f64; 3], theta: f64) -> [f64; 3] {
    let n = 1.0 / 3f64.sqrt();
    let (s, c) = theta.sin_cos();
    let dot = n * (v[0] + v[1] + v[2]);
    let cross = [n * (v[2] - v[1]), n * (v[0] - v[2]), n * (v[1] - v[0])];
    [0, 1, 2].map(|i| v[i] * c + cross[i] * s + n * dot * (1.0 - c))
}

/// Apply the shadow tint to linear ProPhoto `rgb` (one pixel): `take` off each
/// channel, half of it at the level `toe` and none at black.
#[inline]
pub fn tint_shadows(rgb: &mut [f32], take: [f32; 3], toe: f32) {
    for (v, t) in rgb.iter_mut().zip(take) {
        let x = v.max(0.0);
        *v -= (t * x / (x + toe)).min(x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: PrimariesStrengths = DEFAULT_STRENGTHS;

    fn apply(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
        m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    #[test]
    fn neutral_sliders_do_nothing() {
        assert!(CameraCalibration::default().matrix(&K).is_none());
        assert!(CameraCalibration::default().shadow_tint(&K).is_none());
    }

    #[test]
    fn a_third_of_a_turn_takes_red_to_green() {
        let g = rotate_about_grey([2.0 / 3.0, -1.0 / 3.0, -1.0 / 3.0], 120f64.to_radians());
        assert!(
            (g[1] - 2.0 / 3.0).abs() < 1e-12 && (g[0] + 1.0 / 3.0).abs() < 1e-12,
            "{g:?}"
        );
    }

    #[test]
    fn white_stays_white_and_primaries_move() {
        let c = CameraCalibration {
            hue: [50.0, -30.0, 80.0],
            saturation: [40.0, -60.0, 20.0],
            ..Default::default()
        };
        let m = c.matrix(&K).unwrap();
        for grey in [1.0, 0.18] {
            let w = apply(&m, [grey; 3]);
            assert!(w.iter().all(|v| (v - grey).abs() < 1e-9), "{w:?}");
        }
        // Red hue +: red leans toward yellow (more green than blue).
        let red = CameraCalibration {
            hue: [60.0, 0.0, 0.0],
            ..Default::default()
        };
        let r = apply(&red.matrix(&K).unwrap(), [1.0, 0.0, 0.0]);
        assert!(r[1] > r[2], "{r:?}");
        // Green saturation −100: green moves toward grey.
        let dull = CameraCalibration {
            saturation: [0.0, -100.0, 0.0],
            ..Default::default()
        };
        let g = apply(&dull.matrix(&K).unwrap(), [0.2, 0.6, 0.2]);
        let spread = |v: [f64; 3]| {
            v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
        };
        assert!(spread(g) < 0.4 * 0.8, "{g:?}");
    }

    /// What +100 adds in Lightroom, fitted to its renders of the synthetic
    /// charts one slider at a time with no model (2026-12-13); −100 takes the
    /// same away.
    #[test]
    fn sliders_are_lightrooms_matrices() {
        let measured: [Mat3; 6] = [
            [[0.0, 0.0, 0.0], [0.33, -0.33, 0.0], [-0.33, 0.0, 0.33]],
            [[0.33, -0.33, 0.0], [0.0, 0.0, 0.0], [0.0, 0.33, -0.33]],
            [[-0.33, 0.0, 0.33], [0.0, 0.33, -0.33], [0.0, 0.0, 0.0]],
            [[0.0, 0.0, 0.0], [-0.4, 0.4, 0.0], [-0.4, 0.0, 0.4]],
            [[0.4, -0.4, 0.0], [0.0, 0.0, 0.0], [0.0, -0.4, 0.4]],
            [[0.4, 0.0, -0.4], [0.0, 0.4, -0.4], [0.0, 0.0, 0.0]],
        ];
        for (i, want) in measured.iter().enumerate() {
            for amount in [-100.0, -50.0, 100.0] {
                let mut c = CameraCalibration::default();
                let sliders = if i < 3 { &mut c.hue } else { &mut c.saturation };
                sliders[i % 3] = amount;
                let m = c.matrix(&K).unwrap();
                for (r, (got, want)) in m.iter().zip(want).enumerate() {
                    for (col, (g, w)) in got.iter().zip(want).enumerate() {
                        let g = (g - (r == col) as u8 as f64) / (amount / 100.0);
                        assert!((g - w).abs() < 0.001, "slider {i} at {amount}: {g} for {w}");
                    }
                }
            }
        }
    }

    /// On raws: the matrices fitted one slider at a time with no model (all
    /// steps of ten raws, 2026-12-13).
    #[test]
    fn raws_take_lightrooms_matrices() {
        let measured: [Mat3; 6] = [
            [
                [-0.002, 0.051, -0.048],
                [0.325, -0.274, -0.051],
                [-0.323, 0.055, 0.268],
            ],
            [
                [0.264, -0.327, 0.063],
                [-0.056, -0.003, 0.059],
                [-0.077, 0.327, -0.251],
            ],
            [
                [-0.245, -0.061, 0.306],
                [0.053, 0.275, -0.328],
                [0.075, -0.068, -0.007],
            ],
            [
                [0.088, -0.038, -0.050],
                [-0.296, 0.348, -0.052],
                [-0.292, -0.059, 0.351],
            ],
            [
                [0.306, -0.248, -0.058],
                [-0.082, 0.144, -0.061],
                [-0.082, -0.264, 0.345],
            ],
            [
                [0.300, -0.040, -0.260],
                [-0.087, 0.345, -0.258],
                [-0.085, -0.057, 0.141],
            ],
        ];
        for (i, want) in measured.iter().enumerate() {
            let mut c = CameraCalibration::default();
            let sliders = if i < 3 { &mut c.hue } else { &mut c.saturation };
            sliders[i % 3] = 100.0;
            let m = c.raw_matrix(&K).unwrap();
            for (r, (got, want)) in m.iter().zip(want).enumerate() {
                for (col, (g, w)) in got.iter().zip(want).enumerate() {
                    let g = g - (r == col) as u8 as f64;
                    assert!((g - w).abs() < 0.03, "slider {i}, {r} {col}: {g} for {w}");
                }
            }
        }
    }

    /// What ±100 leaves of a grey of raw 983 in Lightroom (2-real, 2026-12-13).
    #[test]
    fn shadow_tint_raises_the_black_per_channel() {
        let at = |v: f64, grey: f32| {
            let c = CameraCalibration {
                shadow_tint: v,
                ..Default::default()
            };
            let (take, toe) = c.shadow_tint(&K).unwrap();
            let mut o = [grey; 3];
            tint_shadows(&mut o, take, toe);
            o.map(|v| grey - v)
        };
        for (grey, want) in [(0.0212, 0.0054), (0.0849, 0.0097), (0.1732, 0.0124)] {
            // Its own black is the smallest but one of the ten raws.
            let g = at(100.0, grey)[1] / want;
            assert!((1.0..1.6).contains(&g), "{grey}: {g}");
        }
        assert_eq!((at(100.0, 0.1)[2], at(-100.0, 0.1)[1]), (0.0, 0.0));
        assert!(at(-100.0, 0.1)[0] > 0.01 && at(-100.0, 0.1)[2] > 0.01);
        assert_eq!(at(100.0, 0.0), [0.0; 3]);
    }

    #[test]
    fn shadow_tint_touches_the_shadows_and_hardly_the_midtones() {
        let c = CameraCalibration {
            shadow_tint: 100.0,
            ..Default::default()
        };
        let (stops, end) = c.shadow_tint(&K).unwrap();
        let mut dark = [0.01f32; 3];
        tint_shadows(&mut dark, stops, end);
        assert!(dark[1] < dark[0] && dark[1] < dark[2], "magenta: {dark:?}");
        let mut bright = [0.5f32; 3];
        tint_shadows(&mut bright, stops, end);
        // Lightroom's reaches the midtones a little.
        assert!(bright.iter().all(|v| (v - 0.5).abs() < 0.021), "{bright:?}");
    }
}
