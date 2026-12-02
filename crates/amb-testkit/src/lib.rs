// SPDX-License-Identifier: GPL-3.0-or-later
//! Calibration tooling for the Lightroom measurement month
//! (docs/lightroom-trial-plan.md).
//!
//! A *sweep* varies one Camera Raw setting over a set of values while every
//! other setting stays at a neutral baseline. For each input raw and each
//! value, the kit holds a copy of the raw plus an XMP sidecar carrying the
//! settings. Lightroom applies the sidecar on import, and a batch export then
//! yields one reference render per (image, setting, value).
//!
//! Lightroom reads `.xmp` sidecars only for proprietary raw formats. DNG, TIFF
//! and JPEG files carry their settings inside the file, so those inputs are
//! rejected as sidecar inputs; synthetic DNG targets ([`patterns`], written by
//! [`dng`]) carry their settings embedded instead.

pub mod dng;
pub mod patterns;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use amb_presets::xmp_writer::{format_number, write_packet};
use amb_presets::{Value, is_signed_tag};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "{0}: Lightroom ignores sidecars for DNG/TIFF/JPEG files; use proprietary raws (CR2, CR3, NEF, ARW, RAF, ORF, RW2, ...)"
    )]
    UnsupportedInput(PathBuf),
    #[error("unknown synthetic pattern {0:?} (known: ramp, hue, edges, colorchecker, negative)")]
    UnknownPattern(String),
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
}

/// One setting swept over a list of values. `extra` settings are added to every
/// step (e.g. `WhiteBalance = Custom` for a temperature sweep).
#[derive(Debug, Clone)]
pub struct Sweep {
    pub group: &'static str,
    pub tag: String,
    pub values: Vec<f64>,
    pub extra: Vec<(String, Value)>,
    /// The extra settings are part of what is measured (one side of an
    /// interaction grid), so they are always in the file names.
    pub joint: bool,
}

const SIGNED_STEPS: [f64; 10] = [
    -100.0, -75.0, -50.0, -25.0, -10.0, 10.0, 25.0, 50.0, 75.0, 100.0,
];
const UNSIGNED_STEPS: [f64; 6] = [5.0, 10.0, 25.0, 50.0, 75.0, 100.0];

impl Sweep {
    fn new(group: &'static str, tag: impl Into<String>, values: &[f64]) -> Sweep {
        Sweep {
            group,
            tag: tag.into(),
            values: values.to_vec(),
            extra: vec![],
            joint: false,
        }
    }

    fn with(mut self, key: impl Into<String>, value: Value) -> Sweep {
        self.extra.push((key.into(), value));
        self
    }
}

/// Pairs of settings that work together, measured on a grid because a
/// single-slider sweep can't show the coupling (trial plan, part 3).
const INTERACTION_PAIRS: &[(&str, &str)] = &[
    ("Highlights2012", "Whites2012"),
    ("Shadows2012", "Blacks2012"),
    ("Contrast2012", "Exposure2012"),
    ("Vibrance", "Saturation"),
    ("Texture", "Clarity2012"),
];

/// A grid's five values per axis: the slider's range in halves, or, for
/// Exposure (stops), a stop at a time.
const GRID_SIGNED: [f64; 5] = [-100.0, -50.0, 0.0, 50.0, 100.0];
const GRID_EXPOSURE: [f64; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];

fn grid_values(tag: &str) -> &'static [f64; 5] {
    if tag == "Exposure2012" {
        &GRID_EXPOSURE
    } else {
        &GRID_SIGNED
    }
}

/// The 5 x 5 grid of each interaction pair, as one sweep of the first
/// setting for each value of the second.
fn interaction_sweeps() -> Vec<Sweep> {
    let mut out = Vec::new();
    for (a, b) in INTERACTION_PAIRS {
        for bv in grid_values(b) {
            let mut sweep =
                Sweep::new("interaction", *a, grid_values(a)).with(*b, Value::Number(*bv));
            sweep.joint = true;
            out.push(sweep);
        }
    }
    out
}

fn signed(group: &'static str, tags: &[&str]) -> Vec<Sweep> {
    tags.iter()
        .map(|tag| Sweep::new(group, *tag, &SIGNED_STEPS))
        .collect()
}

fn unsigned(group: &'static str, tags: &[&str]) -> Vec<Sweep> {
    tags.iter()
        .map(|tag| Sweep::new(group, *tag, &UNSIGNED_STEPS))
        .collect()
}

/// The default sweep plan, ordered by priority (see docs/research/05 §19).
pub fn default_plan() -> Vec<Sweep> {
    let exposure: Vec<f64> = (-8..=8)
        .filter(|i| *i != 0)
        .map(|i| f64::from(i) * 0.5)
        .collect();
    let mut plan = vec![Sweep::new("tone", "Exposure2012", &exposure)];
    plan.extend(signed(
        "tone",
        &[
            "Contrast2012",
            "Highlights2012",
            "Shadows2012",
            "Whites2012",
            "Blacks2012",
        ],
    ));
    plan.push(
        Sweep::new(
            "white_balance",
            "Temperature",
            &[
                2500.0, 3500.0, 4500.0, 5500.0, 6500.0, 8000.0, 10000.0, 15000.0,
            ],
        )
        .with("WhiteBalance", Value::Text("Custom".into()))
        .with("Tint", Value::Number(0.0)),
    );
    plan.push(
        Sweep::new(
            "white_balance",
            "Tint",
            &[-150.0, -100.0, -50.0, -25.0, 25.0, 50.0, 100.0, 150.0],
        )
        .with("WhiteBalance", Value::Text("Custom".into()))
        .with("Temperature", Value::Number(5500.0)),
    );
    plan.extend(signed(
        "presence",
        &["Vibrance", "Saturation", "Texture", "Clarity2012", "Dehaze"],
    ));
    plan.extend(signed(
        "tone_curve",
        &[
            "ParametricShadows",
            "ParametricDarks",
            "ParametricLights",
            "ParametricHighlights",
        ],
    ));
    for colour in [
        "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
    ] {
        for kind in ["Hue", "Saturation", "Luminance"] {
            plan.push(Sweep::new(
                "hsl",
                format!("{kind}Adjustment{colour}"),
                &SIGNED_STEPS,
            ));
        }
    }
    let hues: Vec<f64> = (0..12).map(|i| f64::from(i) * 30.0).collect();
    for region in ["Shadow", "Midtone", "Highlight", "Global"] {
        let (hue, sat) = grade_hue_sat(region);
        let lum = format!("ColorGrade{region}Lum");
        plan.push(
            Sweep::new("color_grading", hue.clone(), &hues).with(sat.clone(), Value::Number(50.0)),
        );
        plan.push(Sweep::new("color_grading", sat, &UNSIGNED_STEPS).with(hue, Value::Number(30.0)));
        plan.push(Sweep::new("color_grading", lum, &SIGNED_STEPS));
    }
    plan.push(
        Sweep::new(
            "color_grading",
            "ColorGradeBlending",
            &[0.0, 25.0, 75.0, 100.0],
        )
        .with("SplitToningShadowHue", Value::Number(220.0))
        .with("SplitToningShadowSaturation", Value::Number(50.0))
        .with("SplitToningHighlightHue", Value::Number(40.0))
        .with("SplitToningHighlightSaturation", Value::Number(50.0)),
    );
    plan.extend(signed(
        "calibration",
        &[
            "ShadowTint",
            "RedHue",
            "RedSaturation",
            "GreenHue",
            "GreenSaturation",
            "BlueHue",
            "BlueSaturation",
        ],
    ));
    plan.push(Sweep::new(
        "detail",
        "Sharpness",
        &[25.0, 50.0, 100.0, 150.0],
    ));
    plan.extend(unsigned(
        "detail",
        &["LuminanceSmoothing", "ColorNoiseReduction"],
    ));
    plan.extend(signed("effects", &["PostCropVignetteAmount"]));
    plan.extend(unsigned("effects", &["GrainAmount"]));
    // Lens Corrections. The profile sweeps need a real raw whose lens Lightroom
    // has a profile for; the manual ones work on any input.
    plan.extend(signed(
        "lens",
        &["LensManualDistortionAmount", "VignetteAmount"],
    ));
    plan.push(
        Sweep::new("lens", "VignetteMidpoint", &[0.0, 25.0, 75.0, 100.0])
            .with("VignetteAmount", Value::Number(100.0)),
    );
    plan.push(
        Sweep::new(
            "lens",
            "LensManualDistortionAmount",
            &[-100.0, -50.0, 50.0, 100.0],
        )
        .with("CropConstrainToWarp", Value::Number(1.0)),
    );
    for tag in ["LensProfileDistortionScale", "LensProfileVignettingScale"] {
        plan.push(
            Sweep::new("lens", tag, &[0.0, 50.0, 100.0, 150.0, 200.0])
                .with("LensProfileEnable", Value::Number(1.0)),
        );
    }
    for tag in ["DefringePurpleAmount", "DefringeGreenAmount"] {
        plan.push(Sweep::new("lens", tag, &[2.0, 5.0, 10.0, 20.0]));
    }
    plan.extend(interaction_sweeps());
    plan
}

/// A Color Grading wheel's hue and saturation settings. Lightroom keeps the
/// shadow and highlight wheels' in the split-toning settings and drops
/// `ColorGradeShadowHue` and the like; only their Lum, and the midtone and
/// global wheels, have Color Grading names (measured in the trial, 2026-12-02).
fn grade_hue_sat(region: &str) -> (String, String) {
    match region {
        "Shadow" | "Highlight" => (
            format!("SplitToning{region}Hue"),
            format!("SplitToning{region}Saturation"),
        ),
        _ => (
            format!("ColorGrade{region}Hue"),
            format!("ColorGrade{region}Sat"),
        ),
    }
}

/// The process version every kit file names: the one Lightroom Classic 16.0.1
/// (Camera Raw 19.0.1) gives a newly imported photo. Without one, Lightroom reads
/// the settings as a process 2003 edit: a raw's sidecar loses its 2012 settings
/// (Exposure2012 +1 imported as 0) and a synthetic DNG stays on process 5.0
/// (measured in 0-check, 2026-12-02).
const PROCESS_VERSION: &str = "15.4";

/// Neutral baseline written into every sidecar, so that Lightroom's raw defaults
/// (sharpening 40, colour NR 25, lens profile) do not contaminate measurements.
/// `ColorGradeBlending` is its default, 50, written out: with only split-toning
/// settings and no Color Grading one, Lightroom takes a file as old split
/// toning and sets it to 100 (measured 2026-12-02).
pub fn baseline() -> BTreeMap<String, Value> {
    [
        ("HasSettings", Value::Bool(true)),
        ("ProcessVersion", Value::Text(PROCESS_VERSION.into())),
        ("ColorGradeBlending", Value::Number(50.0)),
        ("WhiteBalance", Value::Text("As Shot".into())),
        ("Sharpness", Value::Number(0.0)),
        ("LuminanceSmoothing", Value::Number(0.0)),
        ("ColorNoiseReduction", Value::Number(0.0)),
        ("LensProfileEnable", Value::Number(0.0)),
        ("AutoLateralCA", Value::Number(0.0)),
        ("PostCropVignetteAmount", Value::Number(0.0)),
        ("GrainAmount", Value::Number(0.0)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

const SIDECAR_IGNORED: &[&str] = &["dng", "tif", "tiff", "jpg", "jpeg", "png", "heic", "psd"];

/// One file of the kit: output name, sweep group and tag, value, full settings.
type Step<'a> = (
    String,
    &'a str,
    &'a str,
    Option<f64>,
    BTreeMap<String, Value>,
);

pub struct KitSummary {
    pub files: usize,
    pub manifest: PathBuf,
}

/// Filesystem-safe label for a value, e.g. `-0.5` → `m0.5`, `25` → `p25`.
fn value_label(v: f64) -> String {
    let s = format_number(v.abs(), false);
    if v < 0.0 {
        format!("m{s}")
    } else {
        format!("p{s}")
    }
}

fn link_or_copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.exists() {
        std::fs::remove_file(dst)?;
    }
    std::fs::hard_link(src, dst).or_else(|_| std::fs::copy(src, dst).map(|_| ()))
}

/// What a kit is built from.
#[derive(Debug, Clone)]
pub enum Input {
    /// A proprietary camera raw: each step is a hard link (or copy) plus an XMP sidecar.
    Raw(PathBuf),
    /// A synthetic target from [`patterns`]: each step is a DNG with the settings embedded.
    Synthetic(String),
}

fn steps<'a>(stem: &str, plan: &'a [Sweep]) -> Vec<Step<'a>> {
    let mut steps: Vec<Step<'a>> = vec![(
        format!("{stem}__baseline"),
        "baseline",
        "",
        None,
        baseline(),
    )];
    for sweep in plan {
        for &v in &sweep.values {
            let mut settings = baseline();
            for (k, extra) in &sweep.extra {
                settings.insert(k.clone(), extra.clone());
            }
            settings.insert(sweep.tag.clone(), Value::Number(v));
            let mut name = format!("{stem}__{}_{}", sweep.tag, value_label(v));
            // A second sweep of the same setting (with other settings beside
            // it) gets those in its names, or its files would replace the
            // first sweep's.
            if sweep.joint || steps.iter().any(|s| s.0 == name) {
                for (k, extra) in &sweep.extra {
                    match extra.as_f64() {
                        Some(n) => name.push_str(&format!("__{k}_{}", value_label(n))),
                        None => name.push_str(&format!("__{k}")),
                    }
                }
            }
            steps.push((name, sweep.group, &sweep.tag, Some(v), settings));
        }
    }
    steps
}

fn manifest_extra(settings: &BTreeMap<String, Value>, tag: &str) -> String {
    let base = baseline();
    settings
        .iter()
        .filter(|(k, _)| k.as_str() != tag && !base.contains_key(k.as_str()))
        .map(|(k, v)| {
            let text = v.as_f64().map_or_else(
                || v.as_str().unwrap_or("").to_string(),
                |n| format_number(n, false),
            );
            format!("{k}={text}")
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Write a sweep kit into `out`, plus `manifest.csv` listing every file with its
/// settings. Every input also gets one baseline step (`__baseline`).
pub fn generate(inputs: &[Input], plan: &[Sweep], out: &Path) -> Result<KitSummary, Error> {
    std::fs::create_dir_all(out).map_err(|e| Error::Io(out.to_path_buf(), e))?;
    for input in inputs {
        match input {
            Input::Raw(image) => {
                let ext = image
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if SIDECAR_IGNORED.contains(&ext.as_str()) {
                    return Err(Error::UnsupportedInput(image.clone()));
                }
            }
            Input::Synthetic(name) => {
                if !patterns::NAMES.contains(&name.as_str()) {
                    return Err(Error::UnknownPattern(name.clone()));
                }
            }
        }
    }
    let mut manifest = String::from("file,source,group,tag,value,extra\n");
    let mut files = 0;
    for input in inputs {
        match input {
            Input::Raw(image) => {
                let stem = image
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image");
                let ext = image.extension().and_then(|e| e.to_str()).unwrap_or("raw");
                for (name, group, tag, value, settings) in steps(stem, plan) {
                    let raw = out.join(format!("{name}.{ext}"));
                    link_or_copy(image, &raw).map_err(|e| Error::Io(raw.clone(), e))?;
                    let sidecar = out.join(format!("{name}.xmp"));
                    std::fs::write(&sidecar, write_packet(&settings, is_signed_tag))
                        .map_err(|e| Error::Io(sidecar.clone(), e))?;
                    let value = value.map_or_else(String::new, |v| format_number(v, false));
                    let extra = manifest_extra(&settings, tag);
                    let _ = writeln!(
                        manifest,
                        "{name}.{ext},{},{group},{tag},{value},{extra}",
                        image.display()
                    );
                    files += 1;
                }
            }
            Input::Synthetic(pattern) => {
                let image = patterns::generate(pattern).expect("validated above");
                for (name, group, tag, value, settings) in steps(pattern, plan) {
                    let path = out.join(format!("{name}.dng"));
                    let xmp = write_packet(&settings, is_signed_tag);
                    let opts = dng::DngOptions {
                        xmp: Some(&xmp),
                        ..Default::default()
                    };
                    dng::write(&path, &image, &opts).map_err(|e| Error::Io(path.clone(), e))?;
                    let value = value.map_or_else(String::new, |v| format_number(v, false));
                    let extra = manifest_extra(&settings, tag);
                    let _ = writeln!(
                        manifest,
                        "{name}.dng,synthetic:{pattern},{group},{tag},{value},{extra}"
                    );
                    files += 1;
                }
            }
        }
    }
    let manifest_path = out.join("manifest.csv");
    std::fs::write(&manifest_path, manifest).map_err(|e| Error::Io(manifest_path.clone(), e))?;
    Ok(KitSummary {
        files,
        manifest: manifest_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_presets::Preset;

    #[test]
    fn plan_tags_are_known_and_in_range() {
        let registry = amb_presets::registry::Registry::builtin();
        for sweep in default_plan() {
            let info = registry
                .lookup(&sweep.tag)
                .unwrap_or_else(|| panic!("{} not in registry", sweep.tag));
            for v in &sweep.values {
                if let (Some(lo), Some(hi)) = (info.min, info.max) {
                    assert!(
                        (lo..=hi).contains(v),
                        "{} = {v} outside {lo}..{hi}",
                        sweep.tag
                    );
                }
            }
        }
    }

    #[test]
    fn each_interaction_pair_is_a_five_by_five_grid() {
        let plan: Vec<Sweep> = default_plan()
            .into_iter()
            .filter(|s| s.group == "interaction")
            .collect();
        assert_eq!(plan.len(), INTERACTION_PAIRS.len() * 5);
        let names: Vec<String> = steps("x", &plan).into_iter().map(|s| s.0).collect();
        assert_eq!(names.len(), 1 + INTERACTION_PAIRS.len() * 25);
        let unique: std::collections::BTreeSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
        assert!(names.contains(&"x__Highlights2012_m100__Whites2012_p50".to_string()));
        assert!(names.contains(&"x__Contrast2012_p0__Exposure2012_m2".to_string()));
        assert!(names.contains(&"x__Texture_p100__Clarity2012_p100".to_string()));
    }

    #[test]
    fn every_step_has_its_own_file() {
        let plan = default_plan();
        let names: Vec<String> = steps("x", &plan).into_iter().map(|s| s.0).collect();
        let unique: std::collections::BTreeSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
        assert!(
            names.contains(
                &"x__LensManualDistortionAmount_m100__CropConstrainToWarp_p1".to_string()
            )
        );
    }

    #[test]
    fn generates_kit_and_rejects_dng() {
        let dir = std::env::temp_dir().join(format!("amb-testkit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("ramp.nef");
        std::fs::write(&raw, b"not really a raw").unwrap();
        let plan = vec![Sweep::new("tone", "Exposure2012", &[-0.5, 1.0])];
        let out = dir.join("kit");
        let summary = generate(&[Input::Raw(raw.clone())], &plan, &out).unwrap();
        assert_eq!(summary.files, 3); // baseline + 2 steps
        let sidecar = Preset::from_path(&out.join("ramp__Exposure2012_m0.5.xmp")).unwrap();
        assert_eq!(sidecar.get("Exposure2012").unwrap().as_f64(), Some(-0.5));
        assert_eq!(sidecar.get("Sharpness").unwrap().as_f64(), Some(0.0));
        let manifest = std::fs::read_to_string(&summary.manifest).unwrap();
        assert!(manifest.contains("ramp__Exposure2012_p1.nef,"));

        let dng = dir.join("x.dng");
        std::fs::write(&dng, b"").unwrap();
        assert!(matches!(
            generate(&[Input::Raw(dng)], &plan, &out),
            Err(Error::UnsupportedInput(_))
        ));

        // Synthetic targets embed the settings in the DNG.
        let summary = generate(&[Input::Synthetic("colorchecker".into())], &plan, &out).unwrap();
        assert_eq!(summary.files, 3);
        let embedded = Preset::from_path(&out.join("colorchecker__Exposure2012_p1.dng")).unwrap();
        assert_eq!(embedded.get("Exposure2012").unwrap().as_f64(), Some(1.0));
        assert!(matches!(
            generate(&[Input::Synthetic("nope".into())], &plan, &out),
            Err(Error::UnknownPattern(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn colour_grading_uses_the_names_lightroom_keeps() {
        // Lightroom drops these; the wheels' hue and saturation live in
        // SplitToning*, and only split toning reads as old split toning.
        let dropped = [
            "ColorGradeShadowHue",
            "ColorGradeShadowSat",
            "ColorGradeHighlightHue",
            "ColorGradeHighlightSat",
        ];
        for sweep in default_plan() {
            assert!(!dropped.contains(&sweep.tag.as_str()), "{}", sweep.tag);
            for (k, _) in &sweep.extra {
                assert!(!dropped.contains(&k.as_str()), "{} with {k}", sweep.tag);
            }
        }
        let tags: Vec<String> = default_plan().into_iter().map(|s| s.tag).collect();
        assert!(tags.contains(&"SplitToningShadowHue".to_string()));
        assert!(tags.contains(&"SplitToningHighlightSaturation".to_string()));
        assert_eq!(baseline()["ColorGradeBlending"].as_f64(), Some(50.0));
    }

    #[test]
    fn kit_files_name_the_process_version() {
        // Without it Lightroom imports the kit as a process 2003 edit.
        let dir = std::env::temp_dir().join(format!("amb-testkit-pv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("x.arw");
        std::fs::write(&raw, b"not really a raw").unwrap();
        let plan = vec![Sweep::new("tone", "Exposure2012", &[1.0])];
        let out = dir.join("kit");
        let inputs = [Input::Raw(raw), Input::Synthetic("ramp".into())];
        generate(&inputs, &plan, &out).unwrap();
        for file in [
            "x__baseline.xmp",
            "x__Exposure2012_p1.xmp",
            "ramp__Exposure2012_p1.dng",
        ] {
            let settings = Preset::from_path(&out.join(file)).unwrap();
            assert_eq!(settings.process_version(), Some(PROCESS_VERSION), "{file}");
        }
        let manifest = std::fs::read_to_string(out.join("manifest.csv")).unwrap();
        assert!(
            !manifest.contains("ProcessVersion"),
            "it isn't a swept setting"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
