// SPDX-License-Identifier: GPL-3.0-or-later
//! The `masks` sweep: Lightroom's local adjustments (trial plan, part 4
//! item 7). Each step is one mask, made with Ambrotype's own mask commands
//! (`amb_protocol`), so the kit writes it as our sidecars do.
//!
//! For synthetic DNGs only: the plug-in sets a raw's settings through
//! Lightroom's SDK, which takes no masks, while a DNG carries its own and is
//! added as it is. On the `flat` target the linear and radial steps show
//! the fall-off; on the ramp, colour chart and edges each local slider at
//! full strength sits beside its global sweep (`1a-synthetic`, `1b-…`).

use amb_presets::Value;
use amb_presets::masks::{LOCAL_SLIDERS, MASK_TAG};
use amb_protocol::{Command, DevelopState};
use serde_json::{Map, json};

use crate::Sweep;

/// The fall-off steps' effect: local Exposure in EV (panel units), dark
/// enough to measure on 18 % grey without clipping.
const FALLOFF_EXPOSURE: f64 = -1.0;
/// Radial Feather values (0..100).
const RADIAL_FEATHERS: [f64; 5] = [0.0, 25.0, 50.0, 75.0, 100.0];
/// Each local slider's step, in panel units: +50, as part 4 asks, and
/// Exposure +1 EV, a step the global Exposure sweep has too.
const LOCAL_STRENGTH: f64 = 50.0;
const LOCAL_EXPOSURE: f64 = 1.0;
/// Local Color (toning): its hue and amount.
const TONING: (f64, f64) = (30.0, 50.0);

/// A mask list holding one mask, named `label` (the step's name in the
/// manifest, and what the plug-in checks Lightroom kept).
fn mask(label: &str, kind: &str, geometry: serde_json::Value, adjust: serde_json::Value) -> Value {
    masks(label, &[(kind, geometry, adjust)])
}

/// A mask list of one mask per part, the first named `label`.
fn masks(label: &str, parts: &[(&str, serde_json::Value, serde_json::Value)]) -> Value {
    let object = |v: &serde_json::Value| -> Option<Map<String, serde_json::Value>> {
        v.as_object().cloned()
    };
    let mut state = DevelopState::new();
    for (kind, geometry, adjust) in parts {
        state
            .execute(&Command::AddMask {
                kind: (*kind).into(),
                mask: None,
                mode: None,
                values: object(geometry),
                adjust: object(adjust),
            })
            .expect("the kit's masks are valid add_mask commands");
    }
    let mut list = state
        .get(MASK_TAG)
        .cloned()
        .expect("add_mask makes a mask list");
    if let Value::Seq(items) = &mut list {
        if let Some(Value::Struct(c)) = items.first_mut() {
            c.insert("CorrectionName".into(), Value::Text(label.into()));
        }
    }
    list
}

/// The whole frame: a linear gradient whose full side starts above the top.
fn whole_frame() -> serde_json::Value {
    json!({ "ZeroX": 0.5, "ZeroY": -0.2, "FullX": 0.5, "FullY": -0.1 })
}

pub(crate) fn sweeps() -> Vec<Sweep> {
    let dark = json!({ "Exposure": FALLOFF_EXPOSURE });
    let mut falloff = vec![
        mask(
            "Linear 25 to 75",
            "linear",
            json!({ "ZeroX": 0.25, "ZeroY": 0.5, "FullX": 0.75, "FullY": 0.5 }),
            dark.clone(),
        ),
        mask(
            "Linear 45 to 55",
            "linear",
            json!({ "ZeroX": 0.45, "ZeroY": 0.5, "FullX": 0.55, "FullY": 0.5 }),
            dark.clone(),
        ),
    ];
    for feather in RADIAL_FEATHERS {
        falloff.push(mask(
            &format!("Radial feather {feather}"),
            "radial",
            json!({ "Top": 0.25, "Left": 0.25, "Bottom": 0.75, "Right": 0.75, "Feather": feather }),
            dark.clone(),
        ));
    }
    falloff.push(mask(
        "Luminance 25 to 75",
        "luminance",
        json!({ "LumRange": [0.25, 0.35, 0.65, 0.75] }),
        dark,
    ));

    let mut local = Vec::new();
    for s in LOCAL_SLIDERS {
        let value = match s.tag {
            "LocalExposure2012" => LOCAL_EXPOSURE,
            // Ours, with no Lightroom tag; toning goes as a pair below.
            "amb:LocalGlow" | "LocalToningHue" | "LocalToningSaturation" => continue,
            // Rendered by the probe sessions 19b-grade, 19d-local and 19e-local.
            "LocalHue" | "LocalGrain" | "LocalGlow" => continue,
            t if t.starts_with("LocalColorGrade") => continue,
            _ => LOCAL_STRENGTH,
        };
        let mut adjust = Map::new();
        adjust.insert(s.label.into(), json!(value));
        local.push(mask(
            &format!("Local {} {value}", s.label),
            "linear",
            whole_frame(),
            adjust.into(),
        ));
    }
    let (hue, amount) = TONING;
    local.push(mask(
        &format!("Local Color {hue} {amount}"),
        "linear",
        whole_frame(),
        json!({ "Color hue": hue, "Color amount": amount }),
    ));

    [falloff, local]
        .into_iter()
        .map(|values| {
            let mut sweep = Sweep::of("masks", MASK_TAG, values);
            sweep.only = &["dng"];
            sweep
        })
        .collect()
}

/// The second round (2026-12-05, `masks_more`): how two masks stack, whether
/// a luminance range reads the photo before or after global Exposure, which
/// frame a mask is drawn in once distortion, Transform or a crop is set, and
/// local sliders at other strengths than +50.
pub(crate) fn more() -> Vec<Sweep> {
    let dark = json!({ "Exposure": FALLOFF_EXPOSURE });
    let radial =
        json!({ "Top": 0.25, "Left": 0.25, "Bottom": 0.75, "Right": 0.75, "Feather": 50.0 });
    let one = |v: Value| {
        let mut sweep = Sweep::of("masks_more", MASK_TAG, vec![v]);
        sweep.only = &["dng"];
        sweep
    };
    let mut out = vec![
        one(masks(
            "Two masks overlapping",
            &[
                (
                    "linear",
                    json!({ "ZeroX": 0.6, "ZeroY": 0.5, "FullX": 0.4, "FullY": 0.5 }),
                    dark.clone(),
                ),
                (
                    "linear",
                    json!({ "ZeroX": 0.5, "ZeroY": 0.6, "FullX": 0.5, "FullY": 0.4 }),
                    dark.clone(),
                ),
            ],
        )),
        one(mask(
            "Luminance 25 to 75 exposure +1",
            "luminance",
            json!({ "LumRange": [0.25, 0.35, 0.65, 0.75] }),
            dark.clone(),
        ))
        .with("Exposure2012", Value::Number(1.0)),
        one(mask(
            "Radial distortion 100",
            "radial",
            radial.clone(),
            dark.clone(),
        ))
        .with("LensManualDistortionAmount", Value::Number(100.0)),
        one(mask(
            "Radial vertical 50",
            "radial",
            radial.clone(),
            dark.clone(),
        ))
        .with("PerspectiveVertical", Value::Number(50.0)),
        one(mask("Radial cropped", "radial", radial, dark))
            .with("HasCrop", Value::Bool(true))
            .with("CropLeft", Value::Number(0.4))
            .with("CropTop", Value::Number(0.1))
            .with("CropRight", Value::Number(0.9))
            .with("CropBottom", Value::Number(0.6)),
    ];
    for (label, values) in [
        ("Exposure", &[-1.0, 2.0][..]),
        ("Contrast", &[-50.0, 100.0]),
        ("Saturation", &[-50.0, 100.0]),
        ("Shadows", &[-50.0, 100.0]),
        ("Blacks", &[-50.0, 20.0]),
        ("Highlights", &[-50.0, 100.0]),
    ] {
        for v in values {
            let mut adjust = Map::new();
            adjust.insert(label.into(), json!(v));
            out.push(one(mask(
                &format!("Local {label} {v}"),
                "linear",
                whole_frame(),
                adjust.into(),
            )));
        }
    }
    out
}

/// The name a kit mask list carries (its first correction's).
pub(crate) fn name(list: &Value) -> Option<&str> {
    let Value::Seq(items) = list else {
        return None;
    };
    match items.first()? {
        Value::Struct(c) => c.get("CorrectionName")?.as_str(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn correction(list: &Value) -> &BTreeMap<String, Value> {
        match list {
            Value::Seq(items) => match &items[0] {
                Value::Struct(c) => c,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn masks_are_named_and_for_dngs_only() {
        let sweeps = sweeps();
        let all: Vec<&Value> = sweeps.iter().flat_map(|s| &s.values).collect();
        assert!(
            sweeps
                .iter()
                .all(|s| s.only == ["dng"] && s.tag == MASK_TAG)
        );
        let names: Vec<&str> = all.iter().filter_map(|v| name(v)).collect();
        assert_eq!(names.len(), all.len());
        assert!(names.contains(&"Radial feather 50"));
        assert!(names.contains(&"Local Exposure 1"));
        assert!(names.contains(&"Local Dehaze 50"));
        assert!(!names.iter().any(|n| n.contains("Glow")));
    }

    #[test]
    fn local_sliders_are_stored_as_lightroom_holds_them() {
        let sweeps = sweeps();
        let find = |n: &str| {
            sweeps
                .iter()
                .flat_map(|s| &s.values)
                .find(|v| name(v) == Some(n))
                .unwrap_or_else(|| panic!("{n}"))
        };
        // Panel Exposure 1.00 is stored as 0.25 (trial, part 4 item 7).
        let exposure = correction(find("Local Exposure 1"));
        assert_eq!(exposure["LocalExposure2012"].as_f64(), Some(0.25));
        let contrast = correction(find("Local Contrast 50"));
        assert_eq!(contrast["LocalContrast2012"].as_f64(), Some(0.5));
        let radial = correction(find("Radial feather 75"));
        assert_eq!(radial["LocalExposure2012"].as_f64(), Some(-0.25));
    }
}
