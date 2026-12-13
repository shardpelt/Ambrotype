// SPDX-License-Identifier: GPL-3.0-or-later
//! Colour controls: Vibrance, Saturation, the 8-band HSL / Color Mixer, and
//! Color Grading (three wheels + global, Blending, Balance; legacy Split Toning
//! maps onto it), whose curves are in [`crate::grading`].
//!
//! The maths of the first three is in [`crate::mixer`]. Here too: OkLab
//! (Björn Ottosson's perceptual space, public domain), which the masks,
//! Defringe and matching a look work in, and the bands' places in it.

use std::f32::consts::TAU;

use amb_color::matrix::{Mat3, PROPHOTO_TO_XYZ_D50, invert3_or_identity, mul3, xyz_d50_to_srgb};

use crate::grading::GradeCurves;
use crate::math::smoothstep;
use crate::mixer::Mixer;

/// How strong some controls are, as a multiple of Lightroom's (1, as fitted).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ColorStrengths {
    /// The Color Mixer's Hue.
    pub hsl_hue: f32,
    /// The Color Mixer's Luminance.
    pub hsl_lum: f32,
    pub vibrance: f32,
}

impl Default for ColorStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: ColorStrengths = ColorStrengths {
    hsl_hue: 1.0,
    hsl_lum: 1.0,
    vibrance: 1.0,
};

/// HSL band order used by Camera Raw tags.
pub const BANDS: [&str; 8] = [
    "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
];
const BAND_HSV_HUES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0];

/// The OkLCh hue (radians, 0..2π) of each HSL band's centre, in [`BANDS`] order.
pub fn hsl_band_hues() -> [f32; 8] {
    band_centres().0
}

/// The band centres, and the bands in order of hue.
fn band_centres() -> &'static ([f32; 8], [usize; 8]) {
    static CENTRES: std::sync::OnceLock<([f32; 8], [usize; 8])> = std::sync::OnceLock::new();
    CENTRES.get_or_init(|| {
        let hues = BAND_HSV_HUES.map(|deg| OkLab::hue_of_hsv(deg).rem_euclid(TAU));
        let mut order = [0, 1, 2, 3, 4, 5, 6, 7];
        order.sort_by(|&i, &j| hues[i].total_cmp(&hues[j]));
        (hues, order)
    })
}

/// How much a colour of OkLCh `hue` (radians) and `chroma` belongs to each
/// HSL band, as the Color Mixer weighs it: the two bands around the hue, as
/// (index in [`BANDS`] order, weight), fading out near grey.
pub fn hsl_band_membership(hue: f32, chroma: f32) -> [(usize, f32); 2] {
    let (centres, order) = band_centres();
    let h = hue.rem_euclid(TAU);
    let colourful = smoothstep(0.0, 0.08, chroma);
    for k in 0..8 {
        let (i, j) = (order[k], order[(k + 1) % 8]);
        let lo = centres[i];
        let hi = if k + 1 < 8 {
            centres[j]
        } else {
            centres[j] + TAU
        };
        let hh = if h < lo { h + TAU } else { h };
        if hh >= lo && hh < hi {
            let t = smoothstep(0.0, 1.0, (hh - lo) / (hi - lo));
            return [(i, (1.0 - t) * colourful), (j, t * colourful)];
        }
    }
    [(order[0], colourful), (order[0], 0.0)]
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wheel {
    pub hue: f64,
    pub sat: f64,
    pub lum: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grading {
    pub shadows: Wheel,
    pub midtones: Wheel,
    pub highlights: Wheel,
    pub global: Wheel,
    /// 0..100, default 50: overlap between the tonal regions.
    pub blending: f64,
    /// -100..100, default 0: positive favours highlights.
    pub balance: f64,
}

impl Default for Grading {
    fn default() -> Self {
        Grading {
            shadows: Wheel::default(),
            midtones: Wheel::default(),
            highlights: Wheel::default(),
            global: Wheel::default(),
            blending: 50.0,
            balance: 0.0,
        }
    }
}

impl Grading {
    pub(crate) fn is_neutral(&self) -> bool {
        [self.shadows, self.midtones, self.highlights, self.global]
            .iter()
            .all(|w| w.sat == 0.0 && w.lum == 0.0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColorControls {
    pub vibrance: f64,
    pub saturation: f64,
    /// Per band: (hue, saturation, luminance), each -100..100.
    pub hsl: [[f64; 3]; 8],
    pub grading: Grading,
    /// Black & white: the photo becomes grey, each band's grey tone set by
    /// `gray_mix` (-100..100, darker..lighter), before colour grading (so
    /// grading can tone it, e.g. sepia). The HSL sliders don't apply then.
    pub grayscale: bool,
    pub gray_mix: [f64; 8],
}

impl ColorControls {
    pub fn is_neutral(&self) -> bool {
        !self.grayscale
            && self.vibrance == 0.0
            && self.saturation == 0.0
            && self.hsl.iter().all(|b| b.iter().all(|v| *v == 0.0))
            && self.grading.is_neutral()
    }

    /// The controls in the two places they run: the mixer's before the base
    /// tone curve, Color Grading after the tone controls.
    pub fn split(&self) -> (ColorControls, ColorControls) {
        let mixer = ColorControls {
            grading: Grading::default(),
            ..*self
        };
        let grading = ColorControls {
            grading: self.grading,
            ..Default::default()
        };
        (mixer, grading)
    }
}

// --- OkLab -----------------------------------------------------------------

const M1: Mat3 = [
    [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
    [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
    [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
];
const M2: Mat3 = [
    [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
];
const M2_INV: Mat3 = [
    [1.0, 0.396_337_777_4, 0.215_803_757_3],
    [1.0, -0.105_561_345_8, -0.063_854_172_8],
    [1.0, -0.089_484_177_5, -1.291_485_548_0],
];

fn mat_f32(m: &Mat3) -> [[f32; 3]; 3] {
    m.map(|row| row.map(|v| v as f32))
}

fn apply(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

/// Precomputed conversions between the working space (linear ProPhoto) and OkLab.
#[derive(Debug, Clone)]
pub struct OkLab {
    to_lms: [[f32; 3]; 3],
    from_lms: [[f32; 3]; 3],
    m2: [[f32; 3]; 3],
    m2_inv: [[f32; 3]; 3],
}

impl OkLab {
    pub fn new() -> Self {
        let prophoto_to_srgb = mul3(&xyz_d50_to_srgb(), &PROPHOTO_TO_XYZ_D50);
        let to_lms = mul3(&M1, &prophoto_to_srgb);
        OkLab {
            to_lms: mat_f32(&to_lms),
            from_lms: mat_f32(&invert3_or_identity(&to_lms)),
            m2: mat_f32(&M2),
            m2_inv: mat_f32(&M2_INV),
        }
    }

    /// The four matrices (working space to LMS, LMS to working space, LMS'
    /// to OkLab and back), for running these conversions elsewhere (the GPU).
    pub fn matrices(&self) -> [[[f32; 3]; 3]; 4] {
        [self.to_lms, self.from_lms, self.m2, self.m2_inv]
    }

    pub fn from_working(&self, rgb: [f32; 3]) -> [f32; 3] {
        let lms = apply(&self.to_lms, rgb).map(f32::cbrt);
        apply(&self.m2, lms)
    }

    pub fn to_working(&self, lab: [f32; 3]) -> [f32; 3] {
        let lms = apply(&self.m2_inv, lab).map(|v| v * v * v);
        apply(&self.from_lms, lms)
    }

    /// OkLab hue angle (radians) of the sRGB colour with HSV hue `deg` at full saturation.
    fn hue_of_hsv(deg: f32) -> f32 {
        let h = deg.rem_euclid(360.0) / 60.0;
        let x = 1.0 - ((h % 2.0) - 1.0).abs();
        let srgb = match h as u32 {
            0 => [1.0, x, 0.0],
            1 => [x, 1.0, 0.0],
            2 => [0.0, 1.0, x],
            3 => [0.0, x, 1.0],
            4 => [x, 0.0, 1.0],
            _ => [1.0, 0.0, x],
        };
        let lms = apply(&mat_f32(&M1), srgb).map(f32::cbrt);
        let lab = apply(&mat_f32(&M2), lms);
        lab[2].atan2(lab[1])
    }
}

impl Default for OkLab {
    fn default() -> Self {
        Self::new()
    }
}

/// Prepared per-image colour operation.
pub struct ColorOp {
    mixer: Option<Mixer>,
    /// Color Grading, after the mixer.
    grading: Option<GradeCurves>,
}

/// A [`ColorOp`]'s prepared numbers, for running it elsewhere (the GPU).
#[derive(Debug, Clone, PartialEq)]
pub struct ColorPlan {
    /// [`Mixer::numbers`]; empty without any.
    pub mixer: Vec<f32>,
    /// Color Grading's three curves, one after the other
    /// ([`GradeCurves::flat`]); empty without grading.
    pub grading: Vec<f32>,
}

impl ColorOp {
    pub fn new(c: &ColorControls, k: ColorStrengths) -> Self {
        ColorOp {
            mixer: Mixer::new(c, k),
            grading: GradeCurves::new(&c.grading),
        }
    }

    /// The prepared numbers ([`ColorPlan`]).
    pub fn plan(&self) -> ColorPlan {
        ColorPlan {
            mixer: self.mixer.as_ref().map_or_else(Vec::new, Mixer::numbers),
            grading: self.grading.as_ref().map_or_else(Vec::new, |g| g.flat()),
        }
    }

    /// Apply to one linear working-space pixel.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let c = self.mixer.as_ref().map_or(rgb, |m| m.apply(rgb));
        self.grading.as_ref().map_or(c, |g| g.apply(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chroma(rgb: [f32; 3]) -> f32 {
        let [_, a, b] = OkLab::new().from_working(rgb);
        a.hypot(b)
    }

    fn hue_deg(rgb: [f32; 3]) -> f32 {
        let [_, a, b] = OkLab::new().from_working(rgb);
        b.atan2(a).to_degrees()
    }

    const RED: [f32; 3] = [0.6, 0.12, 0.1];
    const GREY: [f32; 3] = [0.2, 0.2, 0.2];

    #[test]
    fn oklab_round_trip_and_neutral_axis() {
        let lab = OkLab::new();
        for rgb in [RED, GREY, [0.05, 0.4, 0.9]] {
            let back = lab.to_working(lab.from_working(rgb));
            for c in 0..3 {
                assert!((back[c] - rgb[c]).abs() < 1e-4, "{rgb:?} → {back:?}");
            }
        }
        let [_, a, b] = lab.from_working(GREY);
        assert!(
            a.abs() < 1e-3 && b.abs() < 1e-3,
            "D50 grey is neutral in OkLab: {a} {b}"
        );
    }

    #[test]
    fn neutral_controls_are_identity() {
        let op = ColorOp::new(&ColorControls::default(), DEFAULT_STRENGTHS);
        let out = op.apply(RED);
        for c in 0..3 {
            assert!((out[c] - RED[c]).abs() < 1e-4);
        }
    }

    #[test]
    fn saturation_minus_100_is_greyscale() {
        let op = ColorOp::new(
            &ColorControls {
                saturation: -100.0,
                ..Default::default()
            },
            DEFAULT_STRENGTHS,
        );
        let out = op.apply(RED);
        assert!(chroma(out) < 1e-3);
    }

    #[test]
    fn vibrance_favours_muted_colours() {
        let k = DEFAULT_STRENGTHS;
        let op = ColorOp::new(
            &ColorControls {
                vibrance: 100.0,
                ..Default::default()
            },
            k,
        );
        let muted = [0.22, 0.2, 0.25];
        let vivid = [0.05, 0.2, 0.8];
        let gain = |c: [f32; 3]| chroma(op.apply(c)) / chroma(c);
        assert!(
            gain(muted) > gain(vivid) + 0.2,
            "muted {} vivid {}",
            gain(muted),
            gain(vivid)
        );
    }

    #[test]
    fn red_hue_slider_moves_red_towards_orange() {
        let mut c = ColorControls::default();
        c.hsl[0][0] = 100.0; // Red hue +100
        let op = ColorOp::new(&c, DEFAULT_STRENGTHS);
        let before = hue_deg(RED);
        let after = hue_deg(op.apply(RED));
        assert!(after > before + 10.0, "{before} → {after}");
        // Blue is far from the red band and must not move.
        let blue = [0.05, 0.1, 0.7];
        assert!((hue_deg(op.apply(blue)) - hue_deg(blue)).abs() < 0.5);
    }

    #[test]
    fn shadow_grading_tints_darks_more_than_brights() {
        let mut c = ColorControls::default();
        c.grading.shadows = Wheel {
            hue: 220.0,
            sat: 100.0,
            lum: 0.0,
        };
        let op = ColorOp::new(&c, DEFAULT_STRENGTHS);
        let dark = [0.01, 0.01, 0.01];
        let bright = [0.8, 0.8, 0.8];
        assert!(chroma(op.apply(dark)) > 3.0 * chroma(op.apply(bright)));
        // The tint points towards blue-ish (negative b in OkLab for hue 220).
        let [_, _, b] = OkLab::new().from_working(op.apply(dark));
        assert!(b < 0.0);
    }

    #[test]
    fn black_and_white_mix_and_toning() {
        let mono = |red_mix: f64| {
            let mut c = ColorControls {
                grayscale: true,
                ..Default::default()
            };
            c.gray_mix[0] = red_mix;
            ColorOp::new(&c, DEFAULT_STRENGTHS)
        };
        let plain = mono(0.0);
        assert!(chroma(plain.apply(RED)) < 1e-4, "grey");
        assert!(
            !ColorControls {
                grayscale: true,
                ..Default::default()
            }
            .is_neutral()
        );
        // Red mix lightens or darkens reds' grey; a neutral stays as it was.
        let l = |op: &ColorOp, rgb| OkLab::new().from_working(op.apply(rgb))[0];
        assert!(l(&mono(80.0), RED) > l(&plain, RED) + 0.02);
        assert!(l(&mono(-80.0), RED) < l(&plain, RED) - 0.02);
        assert!((l(&mono(80.0), GREY) - l(&plain, GREY)).abs() < 1e-4);
        // Grading still tones the grey (sepia).
        let mut c = ColorControls {
            grayscale: true,
            ..Default::default()
        };
        c.grading.global = Wheel {
            hue: 35.0,
            sat: 30.0,
            lum: 0.0,
        };
        let op = ColorOp::new(&c, DEFAULT_STRENGTHS);
        assert!(chroma(op.apply(GREY)) > 0.005);
    }
}
