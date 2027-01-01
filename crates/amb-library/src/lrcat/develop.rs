// SPDX-License-Identifier: GPL-3.0-or-later
//! The develop settings as a catalogue keeps them
//! (`Adobe_imageDevelopSettings.text`, a Lua table), turned into the
//! settings an XMP file holds. The catalogue leaves out what an XMP file
//! says: measured on a Lightroom Classic 16 catalogue of 3,304 photos
//! (docs/lightroom-trial-plan.md §6 Results, 24).

use std::collections::BTreeMap;

use amb_presets::Value;

/// Settings whose own default isn't 0, and that the catalogue leaves out
/// when they are 0. `SharpenRadius` is always there, so it tells such a
/// table from one that holds only a few settings.
const LEFT_OUT_AT_ZERO: [&str; 2] = ["Sharpness", "ColorNoiseReduction"];
const ALWAYS_THERE: &str = "SharpenRadius";

/// The crop, and what each edge is when nothing is cut off. The catalogue
/// has these for a cropped photo only, and never `HasCrop`.
const CROP: [(&str, f64); 5] = [
    ("CropLeft", 0.0),
    ("CropTop", 0.0),
    ("CropRight", 1.0),
    ("CropBottom", 1.0),
    ("CropAngle", 0.0),
];

/// A Point Color swatch's numbers in the order of an XMP file's list; the
/// three ranges follow, each in the order of `RANGE`.
const SWATCH: [&str; 7] = [
    "SrcHue",
    "SrcSat",
    "SrcLum",
    "HueShift",
    "SatScale",
    "LumScale",
    "RangeAmount",
];
const SWATCH_RANGES: [&str; 3] = ["HueRange", "SatRange", "LumRange"];
const RANGE: [&str; 4] = ["LowerNone", "LowerFull", "UpperFull", "UpperNone"];

/// The settings in an `Adobe_imageDevelopSettings` text: a Lua table of
/// Camera Raw settings (or, like a preset, one with `value.settings`).
pub(super) fn settings(lua: &str) -> Result<BTreeMap<String, Value>, String> {
    let top = amb_presets::lrtemplate::parse(lua).map_err(|e| e.to_string())?;
    let table = top.as_struct().ok_or("not a table")?;
    let inner = table
        .get("value")
        .and_then(Value::as_struct)
        .and_then(|v| v.get("settings"))
        .and_then(Value::as_struct);
    let mut out = inner.unwrap_or(table).clone();
    // `PointColors = { }` and the like: nothing set.
    out.retain(|_, v| !is_empty(v));
    point_colors(&mut out);
    if out.contains_key(ALWAYS_THERE) {
        for key in LEFT_OUT_AT_ZERO {
            out.entry(key.into()).or_insert(Value::Number(0.0));
        }
    }
    let cropped = CROP.iter().any(|(key, whole)| {
        out.get(*key)
            .and_then(Value::as_f64)
            .is_some_and(|v| v != *whole)
    });
    if cropped {
        out.entry("HasCrop".into()).or_insert(Value::Bool(true));
    }
    Ok(out)
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Struct(map) => map.is_empty(),
        Value::Seq(items) => items.is_empty(),
        _ => false,
    }
}

/// Point Color's swatches are tables in the catalogue, and lines of 19
/// numbers in an XMP file, with each swatch's Variance in a list of its own.
fn point_colors(settings: &mut BTreeMap<String, Value>) {
    let Some(tables) = settings
        .get("PointColors")
        .and_then(Value::as_seq)
        .and_then(|items| {
            items
                .iter()
                .map(Value::as_struct)
                .collect::<Option<Vec<_>>>()
        })
    else {
        return;
    };
    let number = |t: &BTreeMap<String, Value>, key: &str| t.get(key).and_then(Value::as_f64);
    let line = |t: &BTreeMap<String, Value>| -> Option<Value> {
        let mut all: Vec<f64> = Vec::new();
        for key in SWATCH {
            all.push(number(t, key)?);
        }
        for range in SWATCH_RANGES {
            let range = t.get(range)?.as_struct()?;
            for key in RANGE {
                all.push(number(range, key)?);
            }
        }
        let all: Vec<String> = all.iter().map(|v| format!("{v:.6}")).collect();
        Some(Value::Text(all.join(", ")))
    };
    // A swatch we can't read is left out, with its Variance.
    let (lines, variances): (Vec<Value>, Vec<Value>) = tables
        .into_iter()
        .filter_map(|t| {
            let variance = number(t, "Variance").unwrap_or(0.0);
            Some((line(t)?, Value::Text(format!("{variance:.6}"))))
        })
        .unzip();
    settings.insert("PointColors".into(), Value::Seq(lines));
    settings.insert("ColorVariance".into(), Value::Seq(variances));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table as Lightroom 16 writes it, cut down.
    const LR16: &str = r#"s = { CropAngle = -10, CropBottom = 0.85, CropLeft = 0.15, CropRight = 0.85,
        CropTop = 0.15, Exposure2012 = 0.5, LensBlur = { }, PointColors = { { HueRange = { LowerFull = 0.33,
        LowerNone = 0, UpperFull = 0.67, UpperNone = 1 }, HueShift = 0.2, LumRange = { LowerFull = 0.31,
        LowerNone = 0, UpperFull = 0.68, UpperNone = 1 }, LumScale = 0.1, RangeAmount = 0.5,
        SatRange = { LowerFull = 0.5, LowerNone = 0, UpperFull = 0.86, UpperNone = 1 }, SatScale = -0.3,
        SrcHue = 0.352951, SrcLum = 0.203451, SrcSat = 0.684448, Variance = 0 } }, RedEyeInfo = { },
        SharpenDetail = 25, SharpenRadius = 1, ToneCurvePV2012 = { 0, 0, 64, 48, 255, 255 } }"#;

    #[test]
    fn what_lightroom_16_leaves_out_is_put_back() {
        let s = settings(LR16).unwrap();
        assert_eq!(s["HasCrop"], Value::Bool(true));
        assert_eq!(s["Sharpness"].as_f64(), Some(0.0));
        assert_eq!(s["ColorNoiseReduction"].as_f64(), Some(0.0));
        assert!(!s.contains_key("RedEyeInfo") && !s.contains_key("LensBlur"));
        assert_eq!(
            s["PointColors"],
            Value::Seq(vec![Value::Text(
                "0.352951, 0.684448, 0.203451, 0.200000, -0.300000, 0.100000, 0.500000, \
                 0.000000, 0.330000, 0.670000, 1.000000, 0.000000, 0.500000, 0.860000, 1.000000, \
                 0.000000, 0.310000, 0.680000, 1.000000"
                    .into()
            )])
        );
        // The engine and the sidecar read it.
        let sidecar = amb_protocol::sidecar::merge_with_info("", &s, None).unwrap();
        assert!(sidecar.contains("<rdf:li>64, 48</rdf:li>"), "{sidecar}");
        let back = amb_presets::xmp::parse_crs(&sidecar).unwrap();
        let (develop, missing) = amb_engine::pipeline::DevelopSettings::from_settings(&back);
        assert!(missing.is_empty(), "{missing:?}");
        assert!(develop.crop.enabled && develop.crop.angle == -10.0);
        assert!(develop.point_colors.is_some());
    }

    #[test]
    fn a_table_of_a_few_settings_or_an_uncropped_one_gains_nothing() {
        let s = settings("s = { Exposure2012 = 0.5 }").unwrap();
        assert_eq!(s.len(), 1);
        let s = settings(
            "s = { CropLeft = 0, CropTop = 0, CropRight = 1, CropBottom = 1, CropAngle = 0, \
             SharpenRadius = 1, Sharpness = 40 }",
        )
        .unwrap();
        assert!(!s.contains_key("HasCrop"));
        assert_eq!(s["Sharpness"].as_f64(), Some(40.0));
    }
}
