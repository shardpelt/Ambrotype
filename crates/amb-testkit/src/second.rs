// SPDX-License-Identifier: GPL-3.0-or-later
//! The trial's second round of sweeps (2026-12-05): the settings the first
//! batches left out, while the Lightroom trial still runs. Point curves,
//! the parametric splits, the black-and-white mix, the sharpening and noise
//! reduction sub-sliders, vignette style and grain size, Lightroom 16's Glow,
//! white balance presets, crop, spot removal and Point Color.
//!
//! Lists (curves, spots, Point Color) are for synthetic DNGs only: the
//! plug-in sets a raw's settings from its sidecar's plain values, and a DNG
//! carries its own.

use amb_presets::Value;
use amb_protocol::{Command, DevelopState};

use crate::Sweep;

/// Point curves (input, output on 0..255), each with the name the manifest
/// gives it.
const CURVES: [(&str, &[(u8, u8)]); 5] = [
    ("S", &[(0, 0), (64, 48), (192, 208), (255, 255)]),
    ("lift", &[(0, 40), (255, 255)]),
    ("fade", &[(0, 0), (255, 215)]),
    ("bright", &[(0, 0), (128, 170), (255, 255)]),
    (
        "wave",
        &[
            (0, 0),
            (48, 70),
            (96, 80),
            (160, 180),
            (208, 200),
            (255, 255),
        ],
    ),
];
/// One curve per colour channel: midtones lifted.
const CHANNEL_CURVE: &[(u8, u8)] = &[(0, 0), (128, 160), (255, 255)];

const GRAY_MIXER: [&str; 8] = [
    "GrayMixerRed",
    "GrayMixerOrange",
    "GrayMixerYellow",
    "GrayMixerGreen",
    "GrayMixerAqua",
    "GrayMixerBlue",
    "GrayMixerPurple",
    "GrayMixerMagenta",
];
const HALVES: [f64; 4] = [-100.0, -50.0, 50.0, 100.0];

/// Lightroom 16's white balance presets for raws.
const WB_PRESETS: [&str; 6] = [
    "Daylight",
    "Cloudy",
    "Shade",
    "Tungsten",
    "Fluorescent",
    "Flash",
];
/// Every raw file type the kit takes (not the synthetic DNGs).
const RAWS: &[&str] = &["cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "pef"];

/// Lightroom 16's settings our registry doesn't hold yet (Glow, Reshape,
/// Point Color's variance), with their range from its sliders
/// (`lr-out/ui/sliders.csv`), so the plan's own test can check them.
#[cfg(test)]
pub(crate) const LIGHTROOM_ONLY: &[(&str, f64, f64)] = &[
    ("Glow", 0.0, 100.0),
    ("GlowStyle", 0.0, 4.0),
    ("GlowSpread", 0.0, 100.0),
    ("GlowRange", 0.0, 100.0),
    ("GlowWarmth", -100.0, 100.0),
    ("GlowDirection", -180.0, 180.0),
    ("GlowDirectionalSoftness", 0.0, 100.0),
    ("ReshapeAmount", 0.0, 100.0),
    ("ColorVariance", 0.0, 1.0),
];

fn num(v: f64) -> Value {
    Value::Number(v)
}

/// A curve as Lightroom writes it: `"x, y"` points.
fn curve(points: &[(u8, u8)]) -> Value {
    Value::Seq(
        points
            .iter()
            .map(|(x, y)| Value::Text(format!("{x}, {y}")))
            .collect(),
    )
}

fn labelled(group: &'static str, tag: &str, items: Vec<(String, Value)>) -> Sweep {
    let (labels, values) = items.into_iter().unzip();
    let mut sweep = Sweep::of(group, tag, values);
    sweep.labels = labels;
    sweep.only = &["dng"];
    sweep
}

fn curves() -> Vec<Sweep> {
    let custom = || Value::Text("Custom".into());
    let mut out = vec![
        labelled(
            "curves",
            "ToneCurvePV2012",
            CURVES
                .iter()
                .map(|(name, pts)| ((*name).to_string(), curve(pts)))
                .collect(),
        )
        .with("ToneCurveName2012", custom()),
    ];
    for channel in ["Red", "Green", "Blue"] {
        out.push(
            labelled(
                "curves",
                &format!("ToneCurvePV2012{channel}"),
                vec![("mid".to_string(), curve(CHANNEL_CURVE))],
            )
            .with("ToneCurveName2012", custom()),
        );
    }
    // Where the parametric regions meet: each split moved, with the region
    // it bounds pushed hard.
    out.push(
        Sweep::new("curves", "ParametricShadowSplit", &[10.0, 40.0, 70.0])
            .with("ParametricShadows", num(80.0)),
    );
    out.push(
        Sweep::new(
            "curves",
            "ParametricMidtoneSplit",
            &[20.0, 35.0, 65.0, 80.0],
        )
        .with("ParametricDarks", num(80.0)),
    );
    out.push(
        Sweep::new("curves", "ParametricHighlightSplit", &[30.0, 60.0, 90.0])
            .with("ParametricHighlights", num(-80.0)),
    );
    out
}

/// The black-and-white mix: each colour alone, the others held at 0 (so
/// Lightroom doesn't put in its auto mix), and the plain conversion.
fn black_and_white() -> Vec<Sweep> {
    let mut plain = Sweep::of("bw", "ConvertToGrayscale", vec![Value::Bool(true)]);
    for other in GRAY_MIXER {
        plain = plain.with(other, num(0.0));
    }
    let mut out = vec![plain];
    for tag in GRAY_MIXER {
        let mut sweep =
            Sweep::new("bw", tag, &HALVES).with("ConvertToGrayscale", Value::Bool(true));
        for other in GRAY_MIXER.iter().filter(|o| **o != tag) {
            sweep = sweep.with(*other, num(0.0));
        }
        out.push(sweep);
    }
    out
}

/// Sharpening and noise reduction's sub-sliders, each with its main slider on.
fn detail() -> Vec<Sweep> {
    let sharp = |tag: &str, values: &[f64]| {
        Sweep::new("detail_more", tag, values).with("Sharpness", num(100.0))
    };
    let luma = |tag: &str, values: &[f64]| {
        Sweep::new("detail_more", tag, values).with("LuminanceSmoothing", num(50.0))
    };
    let chroma = |tag: &str, values: &[f64]| {
        Sweep::new("detail_more", tag, values).with("ColorNoiseReduction", num(50.0))
    };
    vec![
        Sweep::new("detail_more", "Sharpness", &[40.0]),
        sharp("SharpenRadius", &[0.5, 2.0, 3.0]),
        sharp("SharpenDetail", &[0.0, 50.0, 100.0]),
        sharp("SharpenEdgeMasking", &[25.0, 50.0, 100.0]),
        luma("LuminanceNoiseReductionDetail", &[0.0, 100.0]),
        luma("LuminanceNoiseReductionContrast", &[50.0, 100.0]),
        chroma("ColorNoiseReductionDetail", &[0.0, 100.0]),
        chroma("ColorNoiseReductionSmoothness", &[0.0, 100.0]),
    ]
}

/// Post-crop vignette's style and shape, and grain's size and roughness.
fn effects() -> Vec<Sweep> {
    let vignette = |tag: &str, values: &[f64]| {
        Sweep::new("effects_more", tag, values).with("PostCropVignetteAmount", num(-60.0))
    };
    let grain = |tag: &str, values: &[f64]| {
        Sweep::new("effects_more", tag, values).with("GrainAmount", num(60.0))
    };
    vec![
        vignette("PostCropVignetteStyle", &[1.0, 2.0, 3.0]),
        Sweep::new("effects_more", "PostCropVignetteStyle", &[1.0, 2.0, 3.0])
            .with("PostCropVignetteAmount", num(60.0)),
        vignette("PostCropVignetteMidpoint", &[0.0, 100.0]),
        vignette("PostCropVignetteRoundness", &[-100.0, 100.0]),
        vignette("PostCropVignetteFeather", &[0.0, 100.0]),
        vignette("PostCropVignetteHighlightContrast", &[50.0, 100.0]),
        grain("GrainSize", &[0.0, 50.0, 100.0]),
        grain("GrainFrequency", &[0.0, 100.0]),
    ]
}

/// Lightroom 16's Glow (Effects), whose names and maths we don't have yet
/// (roadmap `glow-styles`), and ReshapeAmount.
fn glow() -> Vec<Sweep> {
    let on = |tag: &str, values: &[f64]| Sweep::new("glow", tag, values).with("Glow", num(50.0));
    let mut out = vec![
        Sweep::new("glow", "Glow", &[25.0, 50.0, 100.0]),
        on("GlowStyle", &[0.0, 2.0, 3.0, 4.0]),
        on("GlowSpread", &[0.0, 100.0]),
        on("GlowRange", &[0.0, 100.0]),
        on("GlowWarmth", &[-100.0, 100.0]),
        Sweep::new("glow", "ReshapeAmount", &[50.0, 100.0]),
    ];
    for style in [3.0, 4.0] {
        out.push(on("GlowDirection", &[-90.0, 45.0, 90.0]).with("GlowStyle", num(style)));
        out.push(on("GlowDirectionalSoftness", &[0.0, 100.0]).with("GlowStyle", num(style)));
    }
    out
}

fn white_balance() -> Vec<Sweep> {
    let mut sweep = Sweep::of(
        "wb_presets",
        "WhiteBalance",
        WB_PRESETS
            .iter()
            .map(|p| Value::Text((*p).into()))
            .collect(),
    );
    sweep.only = RAWS;
    vec![sweep]
}

/// Crops: a centred box turned, and an off-centre box, plain and turned, so
/// the fit sees Lightroom's angle sign and what its corners mean.
fn crop() -> Vec<Sweep> {
    let boxed = |sweep: Sweep, (l, t, r, b): (f64, f64, f64, f64)| {
        sweep
            .with("HasCrop", Value::Bool(true))
            .with("CropLeft", num(l))
            .with("CropTop", num(t))
            .with("CropRight", num(r))
            .with("CropBottom", num(b))
    };
    let centred = (0.15, 0.15, 0.85, 0.85);
    let off = (0.4, 0.1, 0.9, 0.6);
    vec![
        boxed(
            Sweep::new("crop", "CropAngle", &[-10.0, -5.0, 0.0, 5.0, 10.0]),
            centred,
        ),
        boxed(Sweep::new("crop", "CropAngle", &[-10.0, 0.0, 10.0]), off),
    ]
}

/// Spot removal on the synthetic targets, made with our own spot command,
/// so Lightroom renders what our sidecars hold: a heal and a clone, each
/// over a sharp edge and on a flat area.
fn spots() -> Vec<Sweep> {
    let spot = |kind: &str, at: [f64; 2], source: [f64; 2]| -> Value {
        let mut state = DevelopState::new();
        state
            .execute(&Command::AddSpot {
                at,
                radius: 0.03,
                kind: Some(kind.into()),
                source: Some(source),
                source_auto: false,
                feather: 50.0,
                opacity: 100.0,
                points: None,
                separate: false,
            })
            .expect("the kit's spots are valid add_spot commands");
        state
            .get("RetouchAreas")
            .cloned()
            .expect("add_spot makes a spot list")
    };
    let items = vec![
        (
            "heal edge".to_string(),
            spot("heal", [0.3, 0.25], [0.6, 0.45]),
        ),
        (
            "clone edge".to_string(),
            spot("clone", [0.3, 0.25], [0.6, 0.45]),
        ),
        (
            "heal flat".to_string(),
            spot("heal", [0.5, 0.5], [0.7, 0.7]),
        ),
        (
            "clone flat".to_string(),
            spot("clone", [0.5, 0.5], [0.7, 0.7]),
        ),
    ];
    vec![labelled("spots", "RetouchAreas", items)]
}

/// The kit's swatches' sampled saturation, and the luminance each hue is
/// sampled at: red's is one Lightroom kept; green's and blue's follow how
/// bright those primaries are (green bright, blue dark).
const SWATCH_SATURATION: f64 = 0.7;
const RED_LUMINANCE: f64 = 0.2;
const GREEN_LUMINANCE: f64 = 0.4;
const BLUE_LUMINANCE: f64 = 0.1;

/// One Point Color swatch as Lightroom writes it (measured, trial
/// 2026-12-03): the sampled hue in radians, saturation and luminance; the
/// hue, saturation and luminance shifts; the range; three four-point
/// fall-off ramps (the ones Lightroom wrote for its first swatch).
/// Lightroom drops a swatch whose sampled colour can't be: a red of
/// saturation 0.5 to 0.7 at luminance 0.5 is dropped, at 0.2 kept (trial,
/// 2026-12-05), so each hue is sampled at a luminance it can have.
fn swatch(hue: f64, luminance: f64, shift: [f64; 3], range: f64) -> String {
    let [dh, ds, dl] = shift;
    format!(
        "{hue:.6}, {SWATCH_SATURATION:.6}, {luminance:.6}, {dh:.6}, {ds:.6}, {dl:.6}, {range:.6}, \
         0.000000, 0.330000, 0.670000, 1.000000, 0.000000, 0.500000, 0.860000, 1.000000, \
         0.000000, 0.310000, 0.670000, 1.000000"
    )
}

/// Point Color on the hue grid: one swatch per step, its hue, saturation or
/// luminance shifted, at two ranges; and Lightroom's own two swatches from
/// the trial's 4662.
fn point_color() -> Vec<Sweep> {
    use std::f64::consts::TAU;
    let one = |s: String| Value::Seq(vec![Value::Text(s)]);
    let mut items = vec![
        (
            "red hue".into(),
            one(swatch(0.0, RED_LUMINANCE, [0.2, 0.0, 0.0], 0.5)),
        ),
        (
            "red sat".into(),
            one(swatch(0.0, RED_LUMINANCE, [0.0, -0.5, 0.0], 0.5)),
        ),
        (
            "red lum".into(),
            one(swatch(0.0, RED_LUMINANCE, [0.0, 0.0, 0.3], 0.5)),
        ),
        (
            "red hue wide".into(),
            one(swatch(0.0, RED_LUMINANCE, [0.2, 0.0, 0.0], 1.0)),
        ),
        (
            "green hue".into(),
            one(swatch(TAU / 3.0, GREEN_LUMINANCE, [0.2, 0.0, 0.0], 0.5)),
        ),
        (
            "blue lum".into(),
            one(swatch(
                2.0 * TAU / 3.0,
                BLUE_LUMINANCE,
                [0.0, 0.0, -0.3],
                0.5,
            )),
        ),
    ];
    items.push((
        "lightroom 4662".into(),
        Value::Seq(vec![
            Value::Text(
                "0.352951, 0.684448, 0.203451, 0.200000, -0.300000, 0.100000, 0.500000, \
                 0.000000, 0.330000, 0.670000, 1.000000, 0.000000, 0.500000, 0.860000, 1.000000, \
                 0.000000, 0.310000, 0.670000, 1.000000"
                    .into(),
            ),
            Value::Text(
                "1.325340, 0.517528, 0.413391, -0.150000, 0.000000, 0.000000, 0.700000, \
                 0.000000, 0.330000, 0.670000, 1.000000, 0.000000, 0.340000, 0.700000, 1.000000, \
                 0.000000, 0.500000, 0.860000, 1.000000"
                    .into(),
            ),
        ]),
    ));
    let mut out = Vec::new();
    for (label, value) in items {
        let n = value.as_seq().map_or(0, <[Value]>::len);
        let variance = Value::Seq(vec![Value::Text("0.000000".into()); n]);
        out.push(
            labelled("point_color", "PointColors", vec![(label, value)])
                .with("ColorVariance", variance),
        );
    }
    out
}

pub(crate) fn sweeps() -> Vec<Sweep> {
    [
        curves(),
        black_and_white(),
        detail(),
        effects(),
        glow(),
        white_balance(),
        crop(),
        spots(),
        point_color(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_steps_are_named_and_for_dngs_only() {
        for sweep in sweeps() {
            if sweep.values.iter().any(|v| matches!(v, Value::Seq(_))) {
                assert_eq!(sweep.only, ["dng"], "{}", sweep.tag);
                assert_eq!(sweep.labels.len(), sweep.values.len(), "{}", sweep.tag);
            }
        }
    }

    #[test]
    fn spots_are_one_lightroom_spot_each() {
        let spots = spots();
        for v in &spots[0].values {
            assert_eq!(v.as_seq().map(<[Value]>::len), Some(1), "{v:?}");
        }
    }

    #[test]
    fn white_balance_presets_skip_synthetic_dngs() {
        assert!(white_balance().iter().all(|s| !s.only.contains(&"dng")));
    }
}
