// SPDX-License-Identifier: GPL-3.0-or-later
//! Preset "Amount" (intensity) scaling, as Lightroom Classic 16 does it.
//!
//! Measured in the Lightroom trial (2026-12-03, Lightroom's own Style: Vintage
//! presets at 0 to 200 %; docs/lightroom-trial-plan.md, By hand as run):
//!
//! - Each number scales from the setting's default, not from the photo's own
//!   value, which the preset replaces: `default + (preset - default) × Amount`.
//!   It is rounded half away from zero and clamped to the range. At 0 it is
//!   the default.
//! - The Color Grading and Split Toning hues, Balance, Blending and Grain Size
//!   are not scaled: they are set at every Amount, 0 included.
//! - Up to 100 % a tone curve's points move from the straight line toward the
//!   preset's; above, the curve is sampled every 17 levels and pushed further.
//! - Everything else (switches, names, enums) is set as the preset has it.
//!
//! Auto, lens corrections and geometry (Transform, Upright, crop) are never
//! scaled either (Lightroom Queen on Lightroom Classic 11.4; see the
//! maintainers' source notes).
//!
//! Only whole-number settings were measured: Exposure is rounded to 0.01 and
//! Sharpening Radius to 0.1 as their sliders show them, and our own `amb:`
//! settings are not rounded.

use std::collections::BTreeMap;

use crate::curve::Spline;
use crate::registry::Registry;
use crate::value::{Value, curve_points};

/// Numbers Amount sets as the preset has them.
const FIXED: &[&str] = &[
    "ColorGradeMidtoneHue",
    "ColorGradeGlobalHue",
    "SplitToningShadowHue",
    "SplitToningHighlightHue",
    "SplitToningBalance",
    "ColorGradeBlending",
    "GrainSize",
];

/// One preset setting at an Amount.
#[derive(Debug, Clone, PartialEq)]
pub enum Scaled {
    /// Set it to this. Numbers are rounded but not clamped: callers clamp.
    Set(Value),
    /// A number with no fixed default to scale from (white balance depends
    /// on the image): the preset's value as it is.
    NoDefault(Value),
}

/// The preset setting `name` = `target` at `amount` (1.0 = 100 %).
pub fn scale(name: &str, target: &Value, amount: f64, registry: &Registry) -> Scaled {
    let amount = amount.max(0.0);
    let set = || Scaled::Set(target.clone());
    let Some(info) = registry.lookup(name) else {
        return set();
    };
    if amount == 1.0 || !scalable(name, Some(&info.group)) || FIXED.contains(&name) {
        return set();
    }
    match info.kind.as_str() {
        "number" => {
            let Some(to) = target.as_f64() else {
                return set();
            };
            match registry.numeric_default(name) {
                Some(from) => Scaled::Set(Value::Number(number(name, from, to, amount))),
                None => Scaled::NoDefault(target.clone()),
            }
        }
        "curve" => match curve_points(target) {
            Some(points) => Scaled::Set(curve_value(&curve(&points, amount), target)),
            None => set(),
        },
        _ => set(),
    }
}

/// A number at `amount`, from the setting's default: rounded, not clamped.
pub fn number(name: &str, default: f64, to: f64, amount: f64) -> f64 {
    let v = default + (to - default) * amount;
    match decimals(name) {
        Some(d) => round_half_away(v, d),
        None => v,
    }
}

/// A tone curve (0..255 points) at `amount`. Up to 100 % each point moves
/// from the straight line toward the preset's; above, the curve is sampled
/// every 17 levels and pushed further. Lightroom samples its own spline: ours
/// (the engine's) gives the same within two levels at 200 %.
pub fn curve(points: &[(f64, f64)], amount: f64) -> Vec<(f64, f64)> {
    let push = |x: f64, y: f64| {
        (
            x,
            round_half_away(x + (y - x) * amount, 0).clamp(0.0, 255.0),
        )
    };
    if amount <= 1.0 {
        return points.iter().map(|&(x, y)| push(x, y)).collect();
    }
    let Some(spline) = Spline::from_points_255(points) else {
        return points.to_vec();
    };
    (0..=15)
        .map(|i| {
            let x = f64::from(i * 17);
            push(x, spline.eval(x / 255.0) * 255.0)
        })
        .collect()
}

/// Apply `preset` on top of `base` at `amount` (1.0 = 100 %), as Lightroom
/// does: each setting replaces the photo's own (see [`scale`]). Numbers are
/// clamped to their range.
pub fn apply(
    base: &BTreeMap<String, Value>,
    preset: &BTreeMap<String, Value>,
    amount: f64,
    registry: &Registry,
) -> BTreeMap<String, Value> {
    let mut out = base.clone();
    for (name, target) in preset {
        let value = match scale(name, target, amount, registry) {
            Scaled::Set(Value::Number(v)) => {
                let range = registry.lookup(name).and_then(|i| i.min.zip(i.max));
                Value::Number(range.map_or(v, |(lo, hi)| v.clamp(lo, hi)))
            }
            Scaled::Set(v) | Scaled::NoDefault(v) => v,
        };
        out.insert(name.clone(), value);
    }
    out
}

/// Blend `target` onto `base` at `amount`: numbers move linearly from the
/// photo's value (or the default) and are clamped; the rest is taken above 0.
/// For our own looks solved for a photo (styles), not for presets.
pub fn blend(
    base: &BTreeMap<String, Value>,
    target: &BTreeMap<String, Value>,
    amount: f64,
    registry: &Registry,
) -> BTreeMap<String, Value> {
    let mut out = base.clone();
    for (name, to) in target {
        let info = registry.lookup(name);
        if !scalable(name, info.as_ref().map(|i| i.group.as_str())) {
            out.insert(name.clone(), to.clone());
            continue;
        }
        if amount <= 0.0 {
            continue;
        }
        let numeric = info.as_ref().is_some_and(|i| i.kind == "number");
        let from = base
            .get(name)
            .and_then(Value::as_f64)
            .or_else(|| registry.numeric_default(name));
        let value = match (numeric, from, to.as_f64()) {
            (true, Some(from), Some(to)) => {
                let v = from + (to - from) * amount;
                let range = info.as_ref().and_then(|i| i.min.zip(i.max));
                Value::Number(range.map_or(v, |(lo, hi)| v.clamp(lo, hi)))
            }
            _ => to.clone(),
        };
        out.insert(name.clone(), value);
    }
    out
}

/// Whether Amount scales this setting: not Auto, lens corrections or
/// geometry.
fn scalable(name: &str, group: Option<&str>) -> bool {
    !(matches!(group, Some("lens" | "transform" | "crop")) || name.starts_with("Auto"))
}

/// Decimals a scaled number keeps: whole numbers, but for Exposure and
/// Sharpening Radius; our own settings aren't rounded.
fn decimals(name: &str) -> Option<i32> {
    match name {
        n if n.starts_with("amb:") => None,
        "Exposure2012" | "Exposure" => Some(2),
        "SharpenRadius" => Some(1),
        _ => Some(0),
    }
}

/// Round half away from zero to `decimals` places (-13.5 → -14).
fn round_half_away(v: f64, decimals: i32) -> f64 {
    let s = 10f64.powi(decimals);
    let x = v * s;
    // 0.175 × 100 = 17.4999…: a nudge so halves go away from zero.
    (x + x.signum() * 1e-9).round() / s
}

/// Points back in the form the preset holds them: a flat Lua array, or
/// XMP `"x, y"` strings.
fn curve_value(points: &[(f64, f64)], like: &Value) -> Value {
    let flat = like
        .as_seq()
        .is_some_and(|s| s.iter().all(|v| matches!(v, Value::Number(_))));
    Value::Seq(if flat {
        points
            .iter()
            .flat_map(|&(x, y)| [Value::Number(x), Value::Number(y)])
            .collect()
    } else {
        points
            .iter()
            .map(|(x, y)| Value::Text(format!("{x}, {y}")))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn texts(points: &[(i32, i32)]) -> Value {
        Value::Seq(
            points
                .iter()
                .map(|(x, y)| Value::Text(format!("{x}, {y}")))
                .collect(),
        )
    }

    /// Lightroom's own Style: Vintage VN01 on a photo at defaults (trial,
    /// `lr-out/ui/amount`).
    #[test]
    fn numbers_scale_from_the_default_and_round_half_away() {
        let reg = Registry::builtin();
        let preset = map(&[
            ("Blacks2012", Value::Number(-54.0)),
            ("GrainAmount", Value::Number(22.0)),
            ("HueAdjustmentOrange", Value::Number(-13.0)),
            ("LuminanceAdjustmentRed", Value::Number(-25.0)),
        ]);
        let at =
            |amount: f64, name: &str| apply(&BTreeMap::new(), &preset, amount, reg)[name].as_f64();
        assert_eq!(at(0.25, "Blacks2012"), Some(-14.0)); // -13.5
        assert_eq!(at(0.75, "GrainAmount"), Some(17.0)); // 16.5
        assert_eq!(at(0.5, "HueAdjustmentOrange"), Some(-7.0)); // -6.5
        assert_eq!(at(0.5, "LuminanceAdjustmentRed"), Some(-13.0)); // -12.5
        assert_eq!(at(2.0, "Blacks2012"), Some(-100.0)); // clamped
        assert_eq!(at(0.0, "Blacks2012"), Some(0.0)); // the default
        // Not 0-based: from the default 25.
        let nr = map(&[("ColorNoiseReduction", Value::Number(45.0))]);
        assert_eq!(
            apply(&BTreeMap::new(), &nr, 0.5, reg)["ColorNoiseReduction"].as_f64(),
            Some(35.0)
        );
        // Exposure keeps hundredths.
        let exp = map(&[("Exposure2012", Value::Text("+0.35".into()))]);
        assert_eq!(
            apply(&BTreeMap::new(), &exp, 0.5, reg)["Exposure2012"].as_f64(),
            Some(0.18)
        );
    }

    #[test]
    fn the_photos_own_value_is_replaced() {
        // Blacks +20 by hand, then VN02 (Blacks -59) at 50 %: -30, not -20.
        let reg = Registry::builtin();
        let base = map(&[("Blacks2012", Value::Number(20.0))]);
        let preset = map(&[("Blacks2012", Value::Number(-59.0))]);
        assert_eq!(
            apply(&base, &preset, 0.5, reg)["Blacks2012"].as_f64(),
            Some(-30.0)
        );
    }

    #[test]
    fn hues_balance_blending_and_grain_size_are_set_at_every_amount() {
        let reg = Registry::builtin();
        let preset = map(&[
            ("ColorGradeMidtoneHue", Value::Number(185.0)),
            ("SplitToningShadowHue", Value::Number(337.0)),
            ("SplitToningBalance", Value::Number(39.0)),
            ("ColorGradeBlending", Value::Number(100.0)),
            ("GrainSize", Value::Number(17.0)),
            ("ToneCurveName2012", Value::Text("Custom".into())),
        ]);
        for amount in [0.0, 0.25, 1.5, 2.0] {
            assert_eq!(
                apply(&BTreeMap::new(), &preset, amount, reg),
                preset,
                "{amount}"
            );
        }
    }

    #[test]
    fn curves_blend_toward_the_straight_line() {
        let reg = Registry::builtin();
        let vn01 = texts(&[(0, 9), (37, 47), (108, 122), (177, 185), (255, 248)]);
        let preset = map(&[("ToneCurvePV2012", vn01.clone())]);
        let at = |amount| apply(&BTreeMap::new(), &preset, amount, reg)["ToneCurvePV2012"].clone();
        assert_eq!(
            at(0.25),
            texts(&[(0, 2), (37, 40), (108, 112), (177, 179), (255, 253)])
        );
        assert_eq!(
            at(0.5),
            texts(&[(0, 5), (37, 42), (108, 115), (177, 181), (255, 252)])
        );
        assert_eq!(
            at(0.0),
            texts(&[(0, 0), (37, 37), (108, 108), (177, 177), (255, 255)])
        );
        assert_eq!(at(1.0), vn01);
        // Above 100: every 17 levels. Lightroom has 14, 31, 49, 68 ... 246 at 150.
        let p150 = curve_points(&at(1.5)).unwrap();
        assert_eq!(p150.len(), 16);
        let lr = [
            14, 31, 49, 68, 86, 105, 123, 139, 155, 169, 183, 196, 209, 221, 234, 246,
        ];
        for (i, ((x, y), want)) in p150.iter().zip(lr).enumerate() {
            assert_eq!(*x, (i * 17) as f64);
            assert!((y - f64::from(want)).abs() <= 1.0, "{x}: {y} vs {want}");
        }
        // A Lua curve stays a flat array.
        let flat = Value::Seq([0.0, 9.0, 255.0, 248.0].map(Value::Number).to_vec());
        let out = scale("ToneCurvePV2012", &flat, 0.5, reg);
        let want = Value::Seq([0.0, 5.0, 255.0, 252.0].map(Value::Number).to_vec());
        assert_eq!(out, Scaled::Set(want));
    }

    #[test]
    fn white_balance_has_no_default_to_scale_from() {
        let reg = Registry::builtin();
        let t = Value::Number(4500.0);
        assert_eq!(
            scale("Temperature", &t, 0.5, reg),
            Scaled::NoDefault(t.clone())
        );
        assert_eq!(scale("Temperature", &t, 1.0, reg), Scaled::Set(t));
    }

    #[test]
    fn auto_lens_and_geometry_are_never_scaled() {
        let reg = Registry::builtin();
        let preset = map(&[
            ("AutoTone", Value::Text("True".into())),
            ("LensProfileDistortionScale", Value::Number(50.0)),
            ("PerspectiveVertical", Value::Number(20.0)),
            ("CropAngle", Value::Number(3.0)),
        ]);
        for amount in [0.0, 0.5, 2.0] {
            assert_eq!(apply(&BTreeMap::new(), &preset, amount, reg), preset);
        }
    }

    #[test]
    fn blend_moves_from_the_photos_value() {
        let reg = Registry::builtin();
        let target = map(&[
            ("Exposure2012", Value::Text("+1.0".into())),
            ("ColorGradeBlending", Value::Number(100.0)),
            ("ToneCurveName2012", Value::Text("Custom".into())),
            ("Vibrance", Value::Number(80.0)),
        ]);
        let base = map(&[("Exposure2012", Value::Number(0.5))]);
        let out = blend(&base, &target, 0.5, reg);
        assert_eq!(out["Exposure2012"].as_f64(), Some(0.75));
        assert_eq!(out["ColorGradeBlending"].as_f64(), Some(75.0));
        assert_eq!(out["ToneCurveName2012"].as_str(), Some("Custom"));
        assert_eq!(blend(&base, &target, 0.0, reg), base);
        assert_eq!(
            blend(&base, &target, 2.0, reg)["Vibrance"].as_f64(),
            Some(100.0)
        );
    }
}
