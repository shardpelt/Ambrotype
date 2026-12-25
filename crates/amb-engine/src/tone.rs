// SPDX-License-Identifier: GPL-3.0-or-later
//! Tone controls: Contrast, Highlights, Shadows, Whites, Blacks, and the
//! parametric tone curve.
//!
//! **Model v2 (ours, not Adobe's).** Every control is a smooth, bounded
//! deformation of a luminance tone curve on perceptually encoded values (sRGB
//! transfer, 0..1). Contrast, Whites and Blacks act globally ([`tone_lut`]).
//! Highlights and Shadows are local, like Lightroom's PV2012 versions
//! (docs/research/05 §4): their curve ([`region_lut`]) is evaluated on an
//! edge-aware smooth base of the photo ([`crate::local_tone`]). All strength
//! constants live in [`ToneStrengths`] so the calibration harness can fit them
//! against Lightroom sweeps instead of us guessing. Whites and Blacks follow
//! Lightroom's measured response (`data/whites-blacks.json`).

use std::sync::OnceLock;

use crate::math::smoothstep_f64;

/// Strength constants, at slider = ±100, fitted to the trial's renders where noted.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ToneStrengths {
    /// Contrast S-curve: mid-tone slope change at ±100 (slope 1 ± this).
    /// Lightroom's renders (`2-real`, 2026-12-11) move tones as much as
    /// this does; its measured luminance curve fitted no better.
    pub contrast: f64,
    /// Peak lift/drop of the shadows (centred at 0.25) and highlights (0.75)
    /// bumps. Lightroom's renders of the ten trial raws (`2-real`,
    /// 2026-12-11) moved 1/1.43 and 1/1.33 as much as 0.25 did.
    pub shadows: f64,
    pub highlights: f64,
    /// Whites and Blacks: how much of Lightroom's measured move (1 = all of it).
    pub whites: f64,
    pub blacks: f64,
    /// Parametric curve: how much of Lightroom's measured move
    /// ([`Region`]; 1 = all of it).
    pub parametric: f64,
    /// Highlights/Shadows: radius of the edge-aware base, as a fraction of the
    /// image diagonal (larger = moves bigger areas as a whole).
    pub local_radius_frac: f64,
    /// Highlights/Shadows: how strong an edge must be (encoded luminance,
    /// squared) for the base to stop at it. Smaller = sharper, fewer halos.
    pub local_edge_eps: f64,
}

impl Default for ToneStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: ToneStrengths = ToneStrengths {
    contrast: 0.6,
    shadows: 0.175,
    highlights: 0.19,
    whites: 1.0,
    blacks: 1.0,
    parametric: 1.0,
    local_radius_frac: 0.012,
    local_edge_eps: 0.01,
};

/// Basic-panel tone sliders, each in -100..100.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ToneControls {
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
}

impl ToneControls {
    pub fn is_neutral(&self) -> bool {
        *self == ToneControls::default()
    }
}

/// Parametric curve: four region sliders (-100..100) and three split points (0..100).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParametricCurve {
    pub shadows: f64,
    pub darks: f64,
    pub lights: f64,
    pub highlights: f64,
    pub shadow_split: f64,
    pub midtone_split: f64,
    pub highlight_split: f64,
}

impl Default for ParametricCurve {
    fn default() -> Self {
        ParametricCurve {
            shadows: 0.0,
            darks: 0.0,
            lights: 0.0,
            highlights: 0.0,
            shadow_split: 25.0,
            midtone_split: 50.0,
            highlight_split: 75.0,
        }
    }
}

impl ParametricCurve {
    pub fn is_neutral(&self) -> bool {
        self.shadows == 0.0 && self.darks == 0.0 && self.lights == 0.0 && self.highlights == 0.0
    }
}

fn gaussian(x: f64, centre: f64, width: f64) -> f64 {
    let d = (x - centre) / width;
    (-d * d).exp()
}

/// One region of the parametric curve at ±100: a bump that is zero at both
/// ends of its reach and rises from the left end as a power.
///
/// All of it was fitted to Lightroom Classic 16's renders of the ramp
/// (sessions `1a-synthetic` and `10c-redo`, 2026-12-13): over the steps with
/// a split moved it is 0.009 rms off in encoded luminance, at the default
/// splits 0.002 to 0.007. Highlights is Shadows turned round (black for
/// white), and Lights is Darks turned round with numbers of its own.
struct Region {
    /// Where it ends.
    reach: f64,
    /// Where it peaks, as a share of the reach.
    peak: f64,
    /// Its height there, in encoded luminance.
    height: f64,
    /// The power it rises with (about 1: nearly straight from the end).
    rise: f64,
}

impl Region {
    fn at(&self, x: f64) -> f64 {
        let t = (x / self.reach).clamp(0.0, 1.0);
        let fall = self.rise * (1.0 - self.peak) / self.peak;
        self.height * (t / self.peak).powf(self.rise) * ((1.0 - t) / (1.0 - self.peak)).powf(fall)
    }
}

/// Shadows, which stops at the midtone split `s2`. The further up its own
/// split `s1` lies, the further in it peaks, up to about half way.
fn shadows_region(s1: f64, s2: f64) -> Region {
    let share = (s1 / s2).min(1.2);
    let peak = 0.052 + 0.813 * share - 0.453 * share * share;
    Region {
        reach: s2,
        peak,
        height: (0.107 + 0.381 * peak) * s2,
        rise: 0.973,
    }
}

/// Darks, which reaches from black to white and follows the midtone split:
/// highest near its default, lower the further it is moved.
fn darks_region(s2: f64) -> Region {
    let moved = s2 - 0.5;
    Region {
        reach: 1.0,
        peak: 0.341 + 0.513 * moved,
        height: 0.215 + 0.186 * moved - 1.182 * moved * moved,
        rise: 1.09,
    }
}

/// Lights, as [`darks_region`] counted down from white. Lightroom rendered it
/// at the default splits only, so how it follows `s2` is taken from Darks.
fn lights_region(s2: f64) -> Region {
    let darks = darks_region(1.0 - s2);
    Region {
        reach: 1.0,
        peak: darks.peak - 0.035,
        height: darks.height + 0.031,
        rise: 1.219,
    }
}

/// How close the midtone split may come to the two others: Lightroom moves it
/// out of their way (with the shadow split at 70 and the highlight split at
/// 75, Shadows ends at 65; with the highlight split at 30, Highlights at 35).
const SPLIT_GAP: f64 = 0.1;

/// Make a table non-decreasing and clamp to 0..1 (sliders must never invert tones).
fn monotone(lut: &mut [f32]) {
    let mut last = 0.0f32;
    for v in lut.iter_mut() {
        *v = v.clamp(0.0, 1.0).max(last);
        last = *v;
    }
}

/// Encoded-luminance → encoded-luminance table for the global tone sliders:
/// Contrast, Whites and Blacks (Highlights and Shadows are [`region_lut`]).
pub fn tone_lut(c: &ToneControls, k: &ToneStrengths, size: usize) -> Vec<f32> {
    let mut lut: Vec<f32> = (0..size)
        .map(|i| {
            let x = i as f64 / (size - 1) as f64;
            // Contrast: S-curve pivoting at 0.5. Slope is 1 + a at mid-grey and 1 - a at
            // the ends, so it stays monotone for |a| <= 1.
            let a = k.contrast * c.contrast / 100.0;
            let tau = 2.0 * std::f64::consts::PI;
            let mut y = x + a * (tau * (x - 0.5)).sin() / tau;
            y += k.blacks * measured().blacks.delta(c.blacks, y);
            y += k.whites * measured().whites.delta(c.whites, y);
            y as f32
        })
        .collect();
    monotone(&mut lut);
    lut
}

// ---------------------------------------------------------------- Whites and Blacks, measured

/// One slider's measured move of encoded luminance: rows by slider value
/// (with 0 as no move), each sampled at [`Measured::x`].
struct Response {
    rows: Vec<(f64, Vec<f64>)>,
}

struct Measured {
    x: Vec<f64>,
    whites: Response,
    blacks: Response,
}

const WHITES_BLACKS_JSON: &str = include_str!("../data/whites-blacks.json");

fn measured() -> &'static Measured {
    static M: OnceLock<Measured> = OnceLock::new();
    M.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct File {
            x: Vec<f64>,
            #[serde(rename = "Whites2012")]
            whites: std::collections::BTreeMap<String, Vec<f64>>,
            #[serde(rename = "Blacks2012")]
            blacks: std::collections::BTreeMap<String, Vec<f64>>,
        }
        let f: File = serde_json::from_str(WHITES_BLACKS_JSON)
            .expect("whites-blacks.json is checked in and tested");
        let n = f.x.len();
        let response = |m: std::collections::BTreeMap<String, Vec<f64>>| {
            let mut rows: Vec<(f64, Vec<f64>)> = m
                .into_iter()
                .filter_map(|(k, v)| Some((k.parse::<f64>().ok()?, v)))
                .filter(|(_, v)| v.len() == n)
                .collect();
            rows.push((0.0, vec![0.0; n]));
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            Response { rows }
        };
        Measured {
            x: f.x,
            whites: response(f.whites),
            blacks: response(f.blacks),
        }
    })
}

impl Response {
    /// The move at slider value `s` of tone `y`: linear between the measured
    /// slider values and between the sampled tones.
    fn delta(&self, s: f64, y: f64) -> f64 {
        if s == 0.0 || self.rows.len() < 2 {
            return 0.0;
        }
        let xs = &measured().x;
        let at = |row: &[f64]| {
            let y = y.clamp(xs[0], xs[xs.len() - 1]);
            let j = xs.partition_point(|&x| x <= y).clamp(1, xs.len() - 1);
            let t = (y - xs[j - 1]) / (xs[j] - xs[j - 1]);
            row[j - 1] + t * (row[j] - row[j - 1])
        };
        let s = s.clamp(self.rows[0].0, self.rows[self.rows.len() - 1].0);
        let i = self
            .rows
            .partition_point(|r| r.0 <= s)
            .clamp(1, self.rows.len() - 1);
        let (a, b) = (&self.rows[i - 1], &self.rows[i]);
        let t = (s - a.0) / (b.0 - a.0);
        at(&a.1) + t * (at(&b.1) - at(&a.1))
    }
}

/// Encoded → encoded table for Highlights and Shadows: smooth bumps centred
/// in the darks and the brights. Applied to the local base of a photo, not
/// to single pixels ([`crate::local_tone`]).
pub fn region_lut(c: &ToneControls, k: &ToneStrengths, size: usize) -> Vec<f32> {
    let mut lut: Vec<f32> = (0..size)
        .map(|i| {
            let x = i as f64 / (size - 1) as f64;
            // Pure black and white stay put (Blacks and Whites move those).
            let ends =
                smoothstep_f64(0.0, 1.0, x / 0.04) * smoothstep_f64(0.0, 1.0, (1.0 - x) / 0.04);
            let y = x + ends
                * (k.shadows * c.shadows / 100.0 * gaussian(x, 0.25, 0.17) * (1.0 - x)
                    + k.highlights * c.highlights / 100.0 * gaussian(x, 0.75, 0.17) * x);
            y as f32
        })
        .collect();
    monotone(&mut lut);
    lut
}

/// Encoded → encoded table for the parametric curve (applied per channel, before the point curve).
pub fn parametric_lut(p: &ParametricCurve, k: &ToneStrengths, size: usize) -> Vec<f32> {
    let s1 = (p.shadow_split / 100.0).clamp(0.01, 0.99);
    let s3 = (p.highlight_split / 100.0).clamp(0.01, 0.99);
    let (a, b) = (s1 + SPLIT_GAP, s3 - SPLIT_GAP);
    let s2 = (p.midtone_split / 100.0)
        .clamp(a.min(b), a.max(b))
        .clamp(0.01, 0.99);
    let shadows = shadows_region(s1, s2);
    let darks = darks_region(s2);
    let lights = lights_region(s2);
    let highlights = shadows_region(1.0 - s3, 1.0 - s2);
    let mut lut: Vec<f32> = (0..size)
        .map(|i| {
            let x = i as f64 / (size - 1) as f64;
            let delta = p.shadows * shadows.at(x)
                + p.darks * darks.at(x)
                + p.lights * lights.at(1.0 - x)
                + p.highlights * highlights.at(1.0 - x);
            (x + k.parametric * delta / 100.0) as f32
        })
        .collect();
    monotone(&mut lut);
    lut
}

/// Red, green and blue's share in the brightness that Refine Saturation keeps
/// of a curve's move, on encoded values. Fitted freely to Lightroom Classic
/// 16's two point curves at Refine Saturation 0 (session `19-refine`,
/// 2026-12-12) they came out at 0.30, 0.58 to 0.60 and 0.10 to 0.11: these.
const CURVE_LUMA: [f32; 3] = [0.30, 0.59, 0.11];

/// `CurveRefineSaturation` (0 to 100) as 0..1; not set is 100.
pub(crate) fn refine_of(v: Option<f64>) -> f32 {
    (v.unwrap_or(100.0) / 100.0).clamp(0.0, 1.0) as f32
}

/// The point curve's Refine Saturation: `e` are a pixel's encoded values,
/// `moved` the same after the curve. At `refine` 1 that is the result; at 0
/// all three move by the same step, the curve's average one, so the curve
/// changes the brightness and leaves the colour; in between it is blended.
pub fn refine_saturation(e: [f32; 3], moved: [f32; 3], refine: f32) -> [f32; 3] {
    if refine >= 1.0 {
        return moved;
    }
    let step: f32 = (0..3).map(|c| CURVE_LUMA[c] * (moved[c] - e[c])).sum();
    std::array::from_fn(|c| {
        let plain = e[c] + step;
        plain + (moved[c] - plain) * refine
    })
}

/// How the old process versions' Basic sliders (PV2010/PV2003: `Exposure`,
/// `Brightness`, `Contrast`, `Shadows`, `HighlightRecovery`, `FillLight`,
/// `Clarity`) are read as today's (PV2012) ones. **Ours, a first guess**:
/// the scale of each slider against its 2012 counterpart, to be fitted from
/// Lightroom renders of old-process photos.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LegacyToneStrengths {
    /// EV per Brightness step from its default of 50.
    pub brightness_ev: f64,
    /// `Contrast2012` per Contrast step from its default of 25.
    pub contrast: f64,
    /// `Blacks2012` per Shadows step from its default of 5 (negative: darker).
    pub blacks: f64,
    /// `Highlights2012` per HighlightRecovery step (negative: darker).
    pub recovery: f64,
    /// `Shadows2012` per Fill Light step.
    pub fill: f64,
    /// `Clarity2012` per old Clarity step.
    pub clarity: f64,
}

impl Default for LegacyToneStrengths {
    fn default() -> Self {
        DEFAULT_LEGACY
    }
}

pub const DEFAULT_LEGACY: LegacyToneStrengths = LegacyToneStrengths {
    brightness_ev: 0.01,
    contrast: 0.8,
    blacks: -1.5,
    recovery: -0.8,
    fill: 0.8,
    clarity: 0.7,
};

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 1024;

    fn at(lut: &[f32], x: f64) -> f64 {
        f64::from(lut[(x * (N - 1) as f64).round() as usize])
    }

    #[test]
    fn neutral_is_identity() {
        let lut = tone_lut(&ToneControls::default(), &DEFAULT_STRENGTHS, N);
        for (i, v) in lut.iter().enumerate() {
            assert!((f64::from(*v) - i as f64 / (N - 1) as f64).abs() < 1e-6);
        }
        let p = parametric_lut(&ParametricCurve::default(), &DEFAULT_STRENGTHS, N);
        assert!((at(&p, 0.3) - 0.3).abs() < 1e-3);
    }

    #[test]
    fn extremes_stay_monotone_and_bounded() {
        for v in [-100.0, 100.0] {
            let c = ToneControls {
                contrast: v,
                highlights: v,
                shadows: v,
                whites: v,
                blacks: v,
            };
            for lut in [
                tone_lut(&c, &DEFAULT_STRENGTHS, N),
                region_lut(&c, &DEFAULT_STRENGTHS, N),
            ] {
                assert!(lut.windows(2).all(|w| w[1] >= w[0]));
                assert!(lut.iter().all(|x| (0.0..=1.0).contains(x)));
            }
        }
    }

    #[test]
    fn controls_move_the_right_tones() {
        let k = &DEFAULT_STRENGTHS;
        let contrast = tone_lut(
            &ToneControls {
                contrast: 100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(
            at(&contrast, 0.25) < 0.25 && at(&contrast, 0.75) > 0.75,
            "contrast is an S-curve"
        );
        assert!((at(&contrast, 0.5) - 0.5).abs() < 1e-3, "pivot at mid-grey");

        let shadows = region_lut(
            &ToneControls {
                shadows: 100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(
            at(&shadows, 0.25) - 0.25 > 2.0 * (at(&shadows, 0.75) - 0.75).abs(),
            "shadows lifts darks most"
        );

        let highlights = region_lut(
            &ToneControls {
                highlights: -100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(
            0.75 - at(&highlights, 0.75) > 2.0 * (0.25 - at(&highlights, 0.25)).abs(),
            "highlights recovers brights most"
        );

        let whites = tone_lut(
            &ToneControls {
                whites: 100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(at(&whites, 0.6) - 0.6 > 3.0 * (at(&whites, 0.2) - 0.2).abs());
        let blacks = tone_lut(
            &ToneControls {
                blacks: -100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(0.25 - at(&blacks, 0.25) > 3.0 * (0.8 - at(&blacks, 0.8)).abs());
    }

    #[test]
    fn shadows_and_highlights_hold_lightrooms_strength() {
        // Fitted to Lightroom's renders of the ten trial raws (`2-real`):
        // Shadows +100 lifts a 0.25 base by 0.13, Highlights −100 takes a
        // 0.75 base down by 0.14 (0.25 strength moved 1.4 times as much).
        let at = |shadows, highlights, x: f64| {
            let c = ToneControls {
                shadows,
                highlights,
                ..Default::default()
            };
            let lut = region_lut(&c, &DEFAULT_STRENGTHS, 4097);
            lut[(x * 4096.0).round() as usize] as f64 - x
        };
        let lift = at(100.0, 0.0, 0.25);
        let drop = at(0.0, -100.0, 0.75);
        assert!((lift - 0.131).abs() < 0.005, "Shadows +100: {lift}");
        assert!((drop + 0.143).abs() < 0.005, "Highlights -100: {drop}");
    }

    #[test]
    fn whites_and_blacks_hold_lightrooms_measured_move() {
        // Lightroom's median move on the trial's ten raws (whites-blacks.json):
        // Whites +100 lifts 0.6 to about 0.9, Blacks −100 takes 0.25 to
        // about 0.04, and half the slider moves less than half as far.
        let lut = |whites, blacks| {
            let c = ToneControls {
                whites,
                blacks,
                ..Default::default()
            };
            tone_lut(&c, &DEFAULT_STRENGTHS, N)
        };
        assert!((at(&lut(100.0, 0.0), 0.6) - 0.9).abs() < 0.01);
        assert!((at(&lut(50.0, 0.0), 0.6) - 0.67).abs() < 0.01);
        assert!((at(&lut(-100.0, 0.0), 0.85) - 0.75).abs() < 0.01);
        assert!((at(&lut(0.0, -100.0), 0.25) - 0.04).abs() < 0.01);
        assert!((at(&lut(0.0, 100.0), 0.25) - 0.35).abs() < 0.01);
        assert!((at(&lut(0.0, -50.0), 0.25) - 0.19).abs() < 0.01);
        // Between measured values: halfway between −75's move and −100's.
        let m = measured();
        let mid = m.blacks.delta(-87.5, 0.3);
        let (a, b) = (m.blacks.delta(-75.0, 0.3), m.blacks.delta(-100.0, 0.3));
        assert!((mid - (a + b) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn parametric_regions_move_as_lightrooms() {
        // Lightroom's median move on the trial's ten raws at the default
        // splits: Shadows +100 lifts 0.2 by 0.11, Darks +100 lifts 0.35 by
        // 0.20, Highlights −100 takes 0.85 down by 0.13.
        let one =
            |p: ParametricCurve, x: f64| at(&parametric_lut(&p, &DEFAULT_STRENGTHS, N), x) - x;
        let shadows = one(
            ParametricCurve {
                shadows: 100.0,
                ..Default::default()
            },
            0.2,
        );
        let darks = one(
            ParametricCurve {
                darks: 100.0,
                ..Default::default()
            },
            0.35,
        );
        let highlights = one(
            ParametricCurve {
                highlights: -100.0,
                ..Default::default()
            },
            0.85,
        );
        assert!((shadows - 0.11).abs() < 0.015, "Shadows: {shadows}");
        assert!((darks - 0.20).abs() < 0.02, "Darks: {darks}");
        assert!(
            (highlights + 0.13).abs() < 0.015,
            "Highlights: {highlights}"
        );
    }

    /// With a split moved, Lightroom Classic 16's curve on the ramp (session
    /// `10c-redo`: encoded value, then the move there). The outer regions stop
    /// at the middle split.
    #[test]
    fn moved_splits_bend_the_curve_as_lightrooms() {
        let base = ParametricCurve::default();
        let shadows = |split: f64| ParametricCurve {
            shadows: 80.0,
            shadow_split: split,
            ..base
        };
        let darks = |split: f64| ParametricCurve {
            darks: 80.0,
            midtone_split: split,
            ..base
        };
        let highlights = |split: f64| ParametricCurve {
            highlights: -80.0,
            highlight_split: split,
            ..base
        };
        let cases = [
            (shadows(10.0), [(0.1, 0.056), (0.25, 0.022), (0.55, 0.0)]),
            (shadows(40.0), [(0.1, 0.067), (0.25, 0.092), (0.55, 0.0)]),
            (shadows(70.0), [(0.25, 0.113), (0.45, 0.09), (0.7, 0.0)]),
            (darks(35.0), [(0.25, 0.131), (0.45, 0.109), (0.7, 0.034)]),
            (darks(80.0), [(0.25, 0.132), (0.45, 0.175), (0.7, 0.123)]),
            (
                highlights(30.0),
                [(0.25, 0.0), (0.45, -0.041), (0.7, -0.138)],
            ),
            (
                highlights(60.0),
                [(0.45, 0.0), (0.7, -0.095), (0.85, -0.109)],
            ),
            (
                highlights(90.0),
                [(0.45, 0.0), (0.7, -0.025), (0.85, -0.069)],
            ),
        ];
        for (curve, points) in cases {
            let lut = parametric_lut(&curve, &DEFAULT_STRENGTHS, N);
            for (x, lightroom) in points {
                let ours = at(&lut, x) - x;
                assert!(
                    (ours - lightroom).abs() < 0.025,
                    "{curve:?} at {x}: {ours} against {lightroom}"
                );
            }
        }
    }

    /// Two chart patches under the S curve (0,0 64,48 192,208 255,255) as
    /// Lightroom Classic 16 renders them at Refine Saturation 0, 50 and 100
    /// (encoded values, session `19-refine`, 2026-12-12).
    #[test]
    fn refine_saturation_keeps_the_colour_as_lightrooms() {
        let patches = [
            (
                [0.7471, 0.6587, 0.3034],
                [0.7898, 0.7014, 0.3461],
                [0.8032, 0.7019, 0.2948],
                [0.8166, 0.7024, 0.2435],
            ),
            (
                [0.3029, 0.2439, 0.5538],
                [0.2504, 0.1914, 0.5012],
                [0.2510, 0.1837, 0.5371],
                [0.2516, 0.1760, 0.5730],
            ),
        ];
        for (e, at0, at50, at100) in patches {
            for (refine, lightroom) in [(0.0, at0), (0.5, at50), (1.0, at100)] {
                let ours = refine_saturation(e, at100, refine);
                for (a, b) in ours.iter().zip(lightroom) {
                    let off: f32 = a - b;
                    assert!(off.abs() < 0.003, "{refine}: {ours:?} {lightroom:?}");
                }
            }
        }
        assert_eq!(refine_of(None), 1.0);
        assert_eq!(refine_of(Some(-5.0)), 0.0);
    }

    #[test]
    fn parametric_regions_follow_splits() {
        let k = &DEFAULT_STRENGTHS;
        let lights = parametric_lut(
            &ParametricCurve {
                lights: 100.0,
                ..Default::default()
            },
            k,
            N,
        );
        assert!(
            at(&lights, 0.625) - 0.625 > 0.05,
            "lights region centre lifted"
        );
        assert!((at(&lights, 0.1) - 0.1).abs() < 0.01, "shadows untouched");
        assert!(
            at(&lights, 0.0) < 1e-3 && at(&lights, 1.0) > 0.999,
            "endpoints fixed"
        );
    }
}
