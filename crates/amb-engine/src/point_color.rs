// SPDX-License-Identifier: GPL-3.0-or-later
//! Point Color (`PointColors`, and `LocalPointColors` inside a mask): up to
//! eight sampled colours, each moving the hue, saturation and luminance of
//! the colours near it. Fitted to Lightroom Classic 16's renders of six
//! swatches on a chart of hues (docs/lightroom-trial-plan.md, 11): the moves
//! are plain HSV on linear ProPhoto, and how near a colour is to the sample
//! is three fall-offs, one per axis, multiplied.

use std::collections::BTreeMap;

use amb_presets::Value;
use rayon::prelude::*;

use crate::buffer::Image;

/// Lightroom's panel holds eight swatches; a list past that is cut.
const MAX_SWATCHES: usize = 8;
/// Numbers in a stored swatch, and in one ready to apply ([`Swatch::flat`]).
const STORED: usize = 19;
/// What [`PointColors::numbers`] gives for each swatch.
pub const NUMBERS: usize = 16;

/// Degrees in one unit of the stored hue (a full circle is 6).
const HUE_UNIT: f32 = 60.0;
/// The hue turn of Hue Shift ±100, degrees.
const HUE_TURN: f32 = 35.0;
/// Saturation Shift ±100 multiplies or divides the saturation by 1 + this.
const SAT_GAIN: f32 = 0.9;
/// Luminance Shift ±100 multiplies or divides the brightness by (1 + this)².
const LUM_GAIN: f32 = 0.5;

/// Every side of a fall-off is a ramp from 0 at its outer point to 1 at its
/// inner one, raised to this.
const FALL_POWER: f32 = 1.75;
/// The hue fall-off's reach each way, degrees, for stored ramp ends 0 and 1.
const HUE_REACH: f32 = 45.4;
/// The flat part of the hue fall-off as a share of the stored one: at Range
/// 0, and what Range 100 adds (as all the widening here, by its square).
const HUE_FLAT: [f32; 2] = [1.1, 0.195];
/// Where the saturation fall-off ends past the stored end.
const SAT_PAST: f32 = 0.03;
/// The brightness fall-off lies over HSV's value raised to this.
const VALUE_POWER: f32 = 0.577;
/// How far Range 100 moves the inner points towards the outer ones, below
/// and above: saturation, then brightness.
const SAT_WIDER: [f32; 2] = [0.23, 0.585];
const VALUE_WIDER: [f32; 2] = [0.571, 0.109];

/// One swatch, ready to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swatch {
    /// The sampled hue, degrees.
    hue: f32,
    /// What a colour at the sample gets: degrees of hue, and the factors on
    /// saturation and value less 1.
    turn: f32,
    sat: f32,
    value: f32,
    /// The fall-offs (outer, inner, inner, outer) over the hue's distance in
    /// degrees, the saturation, and the value to the power [`VALUE_POWER`].
    falls: [[f32; 4]; 3],
}

impl Swatch {
    /// A stored swatch: 1–3 the sampled hue, saturation and luminance, 4–6
    /// the shifts, 7 the range (fractions), 8–19 three four-point fall-offs.
    /// `None` for what isn't one (Lightroom writes −1s for "no swatch") or
    /// changes nothing.
    fn read(v: &Value) -> Option<Swatch> {
        let n: Vec<f32> = v
            .as_str()?
            .split(',')
            .map(|p| p.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()?;
        if n.len() < STORED || n[..3].iter().any(|v| *v < 0.0) {
            return None;
        }
        let shift = |i: usize| n[i].clamp(-1.0, 1.0);
        let gain = |s: f32, k: f32| if s < 0.0 { 1.0 / k } else { k };
        let (hue, sat, lum) = (shift(3), shift(4), shift(5));
        if (hue, sat, lum) == (0.0, 0.0, 0.0) {
            return None;
        }
        let range = n[6].clamp(0.0, 1.0);
        let ramp = |i: usize| [0, 1, 2, 3].map(|k| n[i + k].clamp(0.0, 1.0));
        let (h, s, l) = (ramp(7), ramp(11), ramp(15));
        let wider = range * range;
        let flat = HUE_REACH * (HUE_FLAT[0] + HUE_FLAT[1] * wider);
        let widened = |r: [f32; 4], k: [f32; 2]| {
            let low = r[1] + (r[0] - r[1]) * k[0] * wider;
            [r[0], low, r[2] + (r[3] - r[2]) * k[1] * wider, r[3]]
        };
        let mut sat_fall = widened(s, SAT_WIDER);
        sat_fall[3] += SAT_PAST;
        Some(Swatch {
            hue: (n[0] * HUE_UNIT).rem_euclid(360.0),
            turn: HUE_TURN * hue,
            sat: gain(sat, 1.0 + SAT_GAIN * sat.abs()) - 1.0,
            value: gain(lum, (1.0 + LUM_GAIN * lum.abs()).powi(2)) - 1.0,
            falls: [
                [
                    HUE_REACH * (2.0 * h[0] - 1.0),
                    (flat * (2.0 * h[1] - 1.0)).min(0.0),
                    (flat * (2.0 * h[2] - 1.0)).max(0.0),
                    HUE_REACH * (2.0 * h[3] - 1.0),
                ],
                sat_fall,
                widened(l, VALUE_WIDER),
            ],
        })
    }

    /// The swatch's numbers in the order `point.wgsl` reads them.
    fn flat(&self) -> [f32; NUMBERS] {
        let mut out = [self.hue, self.turn, self.sat, self.value].to_vec();
        out.extend(self.falls.iter().flatten());
        std::array::from_fn(|i| out[i])
    }

    /// How much of the swatch the colour (`hue` in degrees, saturation, and
    /// value to the power [`VALUE_POWER`]) gets, 0..1.
    fn weight(&self, hue: f32, sat: f32, value: f32) -> f32 {
        let d = (hue - self.hue + 180.0).rem_euclid(360.0) - 180.0;
        let side = |x: f32, outer: f32, inner: f32| {
            let across = (inner - outer).abs().max(1e-4) * if inner < outer { -1.0 } else { 1.0 };
            ((x - outer) / across).clamp(0.0, 1.0)
        };
        [d, sat, value]
            .iter()
            .zip(&self.falls)
            .map(|(&x, f)| side(x, f[0], f[1]) * side(x, f[3], f[2]))
            .product::<f32>()
            .powf(FALL_POWER)
    }
}

/// The swatches of an edit or of a mask.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointColors(Vec<Swatch>);

impl PointColors {
    /// Read `PointColors` or `LocalPointColors`; `None` when no swatch in it
    /// changes anything.
    pub fn read(v: &Value) -> Option<PointColors> {
        let Value::Seq(items) = v else { return None };
        let swatches: Vec<Swatch> = items
            .iter()
            .filter_map(Swatch::read)
            .take(MAX_SWATCHES)
            .collect();
        (!swatches.is_empty()).then_some(PointColors(swatches))
    }

    /// The swatches at `amount` (0..1) of their strength, a mask's Amount.
    pub fn scaled(mut self, amount: f64) -> Option<PointColors> {
        let amount = amount as f32;
        for s in &mut self.0 {
            s.turn *= amount;
            s.sat *= amount;
            s.value *= amount;
        }
        (amount > 0.0).then_some(self)
    }

    /// Every swatch's numbers, for a backend that has its own kernel.
    pub fn numbers(&self) -> Vec<f32> {
        self.0.iter().flat_map(Swatch::flat).collect()
    }

    /// One linear ProPhoto colour, `amount` (0..1) of the way.
    pub fn apply(&self, c: [f32; 3], amount: f32) -> [f32; 3] {
        let Some((hue, sat, value)) = to_hsv(c) else {
            return c;
        };
        let (mut turn, mut sat_gain, mut value_gain) = (0.0, 1.0, 1.0);
        let v = value.powf(VALUE_POWER);
        for s in &self.0 {
            // Swatches that overlap add their turns and multiply their gains.
            let w = s.weight(hue, sat, v) * amount;
            turn += s.turn * w;
            sat_gain *= 1.0 + s.sat * w;
            value_gain *= 1.0 + s.value * w;
        }
        if (turn, sat_gain, value_gain) == (0.0, 1.0, 1.0) {
            return c;
        }
        // A colour past ProPhoto's edge stays where it is, not further out.
        let sat = (sat * sat_gain).min(sat.max(1.0));
        from_hsv(hue + turn, sat, value * value_gain)
    }

    /// The whole image, faded by `alpha` (a mask's plane) when there is one.
    pub fn apply_image(&self, img: &mut Image, alpha: Option<&[f32]>) {
        img.rgb.par_chunks_mut(3).enumerate().for_each(|(i, p)| {
            let amount = alpha.map_or(1.0, |a| a[i]);
            if amount > 0.0 {
                p.copy_from_slice(&self.apply([p[0], p[1], p[2]], amount));
            }
        });
    }
}

/// Whether a swatch of the edit has a Variance (`ColorVariance`, a list
/// beside the swatches), which isn't rendered.
pub fn varies(settings: &BTreeMap<String, Value>) -> bool {
    let list = |tag: &str| match settings.get(tag) {
        Some(Value::Seq(items)) => items.as_slice(),
        _ => &[],
    };
    list("PointColors")
        .iter()
        .zip(list("ColorVariance"))
        .any(|(s, v)| Swatch::read(s).is_some() && v.as_f64().is_some_and(|v| v != 0.0))
}

/// Hue (degrees), saturation and value; `None` for black and for greys, which
/// have no hue.
fn to_hsv(c: [f32; 3]) -> Option<(f32, f32, f32)> {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    if !(max > 0.0 && d > 0.0) {
        return None;
    }
    let sextant = if max == c[0] {
        (c[1] - c[2]) / d
    } else if max == c[1] {
        2.0 + (c[2] - c[0]) / d
    } else {
        4.0 + (c[0] - c[1]) / d
    };
    Some((sextant * 60.0, d / max, max))
}

fn from_hsv(hue: f32, sat: f32, value: f32) -> [f32; 3] {
    let h = (hue / 60.0).rem_euclid(6.0);
    // How far each channel's own hue is from this one, 0 (none) to 1 (full).
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h).rem_euclid(6.0);
        value * (1.0 - sat * k.min(4.0 - k).clamp(0.0, 1.0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAMPS: &str = "0, .33, .67, 1, 0, .5, .86, 1, 0, .31, .67, 1";

    fn swatches(list: &[&str]) -> PointColors {
        let items = list.iter().map(|s| Value::Text(s.to_string())).collect();
        PointColors::read(&Value::Seq(items)).expect("a swatch that changes something")
    }

    fn close(got: f32, lightroom: f32, within: f32, what: &str) {
        assert!(
            (got - lightroom).abs() <= within,
            "{what}: {got}, Lightroom {lightroom}"
        );
    }

    /// Hue turned, saturation and value factors of one patch.
    fn moved(p: &PointColors, hue: f32, sat: f32, value: f32) -> (f32, f32, f32) {
        let (h, s, v) = to_hsv(p.apply(from_hsv(hue, sat, value), 1.0)).expect("a colour");
        let turn = (h - hue + 180.0).rem_euclid(360.0) - 180.0;
        (turn, s / sat, v / value)
    }

    #[test]
    fn hsv_goes_there_and_back() {
        for c in [
            [0.8, 0.2, 0.1],
            [0.1, 0.5, 0.3],
            [0.2, 0.1, 0.9],
            [0.6, 0.6, 0.1],
        ] {
            let (h, s, v) = to_hsv(c).unwrap();
            for (a, b) in from_hsv(h, s, v).iter().zip(c) {
                assert!((a - b).abs() < 1e-6, "{c:?}");
            }
        }
    }

    #[test]
    fn shifts_move_a_colour_as_lightrooms_do() {
        let red = |shifts: &str| swatches(&[&format!("0, .7, .2, {shifts}, .5, {RAMPS}")]);
        let at = |p: &PointColors| moved(p, 0.0, 0.719, 0.148);
        close(at(&red("0.2, 0, 0")).0, 7.0, 0.05, "Hue +20");
        close(at(&red("0, -0.5, 0")).1, 0.69, 0.002, "Saturation -50");
        close(at(&red("0, -0.3, 0")).1, 0.787, 0.002, "Saturation -30");
        close(at(&red("0, 0, 0.3")).2, 1.326, 0.005, "Luminance +30");
        close(at(&red("0, 0, 0.1")).2, 1.102, 0.002, "Luminance +10");
        close(at(&red("0, 0, -0.3")).2, 0.756, 0.003, "Luminance -30");
    }

    /// Lightroom's renders of a red swatch on the chart of hues, as the share
    /// of the full move each patch gets.
    #[test]
    fn a_swatch_falls_off_as_lightrooms_does() {
        let p = swatches(&[&format!("0, .7, .2, .2, 0, 0, .5, {RAMPS}")]);
        let w = |h, s, v| moved(&p, h, s, v).0 / 7.0;
        for (degrees, share) in [
            (9.0, 1.0),
            (23.0, 0.72),
            (29.0, 0.41),
            (35.0, 0.16),
            (49.0, 0.0),
        ] {
            close(
                w(degrees, 0.719, 0.148),
                share,
                0.07,
                &format!("hue {degrees}"),
            );
            close(
                w(-degrees, 0.719, 0.148),
                share,
                0.07,
                &format!("hue -{degrees}"),
            );
        }
        for (sat, share) in [
            (0.216, 0.247),
            (0.409, 0.813),
            (0.719, 1.0),
            (0.922, 0.575),
            (0.979, 0.155),
        ] {
            close(
                w(0.0, sat, 0.148),
                share,
                0.04,
                &format!("saturation {sat}"),
            );
        }
        for (value, share) in [(0.148, 1.0), (0.397, 1.0), (0.746, 0.272)] {
            close(w(0.0, 0.719, value), share, 0.03, &format!("value {value}"));
        }
        // Range 100 reaches further.
        let wide = swatches(&[&format!("0, .7, .2, .2, 0, 0, 1, {RAMPS}")]);
        close(moved(&wide, 0.0, 0.922, 0.148).0 / 7.0, 0.99, 0.03, "wide");
    }

    #[test]
    fn no_swatch_and_greys_change_nothing() {
        let none = Value::Seq(vec![Value::Text(["-1.0"; STORED].join(", "))]);
        assert_eq!(PointColors::read(&none), None);
        let still = format!("0, .7, .2, 0, 0, 0, .5, {RAMPS}");
        assert_eq!(
            PointColors::read(&Value::Seq(vec![Value::Text(still)])),
            None
        );
        let p = swatches(&[&format!("0, .7, .2, .2, -.5, .3, .5, {RAMPS}")]);
        for c in [[0.0; 3], [0.18; 3], [0.1, 0.5, 0.1], [-0.1, -0.2, -0.1]] {
            assert_eq!(p.apply(c, 1.0), c);
        }
    }

    #[test]
    fn a_long_list_is_cut_to_eight() {
        let one = Value::Text(format!("0, .7, .2, .2, 0, 0, .5, {RAMPS}"));
        let p = PointColors::read(&Value::Seq(vec![one; 1000])).unwrap();
        assert_eq!(p.numbers().len(), MAX_SWATCHES * NUMBERS);
    }
}
