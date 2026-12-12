// SPDX-License-Identifier: GPL-3.0-or-later
//! The editor's panel layout: Lightroom-like panels and sections, with each
//! control's range, default, label and help text taken from the settings
//! registry and descriptions (so the UI never drifts from the engine).

use amb_presets::registry::Registry;
use amb_protocol::catalog::Catalog;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Control {
    pub name: String,
    pub label: String,
    /// "number", "bool" or "choice".
    pub kind: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: f64,
    pub default: Option<serde_json::Value>,
    pub units: Option<String>,
    pub description: String,
    /// The "?" card's longer help, when written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coach: Option<amb_protocol::catalog::Coach>,
    /// For choices: (stored value, label).
    pub options: Vec<(serde_json::Value, String)>,
    /// The setting this control drives instead on a rendered image (JPEG
    /// and the like): Temp and Tint become Lightroom's relative sliders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rendered: Option<Box<Control>>,
    /// A non-default value needs a learned model: AI-free mode turns the
    /// control off (the registry's `ai` flag).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ai: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub label: String,
    /// Layout hint for the UI: "sliders" or "hsl" (bands × hue/sat/lum tabs).
    pub layout: &'static str,
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Panel {
    pub id: &'static str,
    pub label: &'static str,
    /// Registry groups that "reset panel" clears.
    pub groups: Vec<&'static str>,
    pub sections: Vec<Section>,
}

const BANDS: [&str; 8] = [
    "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
];

fn choice_options(name: &str) -> Vec<(serde_json::Value, String)> {
    use serde_json::json;
    match name {
        "WhiteBalance" => vec![
            (json!("As Shot"), "As Shot".into()),
            (json!("Auto"), "Auto".into()),
            (json!("Custom"), "Custom".into()),
        ],
        "PostCropVignetteStyle" => vec![
            (json!(1), "Highlight Priority".into()),
            (json!(2), "Color Priority".into()),
            (json!(3), "Paint Overlay".into()),
        ],
        "GlowStyle" => vec![
            (json!(0), "Diffusion".into()),
            (json!(1), "Bloom".into()),
            (json!(2), "Halation".into()),
            (json!(3), "Motion".into()),
            (json!(4), "Streak".into()),
        ],
        // Filled per photo by the UI with the profiles found for its camera.
        "CameraProfile" => vec![(json!(""), "Default (Ambrotype)".into())],
        // Filled by the UI with the LUTs in the LUT folder.
        "amb:LUT" => vec![(json!(""), "None".into())],
        // Filled by the UI with the saved flat-field profiles.
        "amb:FlatField" => vec![(json!(""), "None".into())],
        "PerspectiveUpright" => vec![
            (json!(0), "Off".into()),
            (json!(1), "Auto".into()),
            // Lightroom's numbers, in its menu's order.
            (json!(3), "Level".into()),
            (json!(4), "Vertical".into()),
            (json!(2), "Full".into()),
        ],
        "amb:NegativeType" => vec![
            (json!("color"), "Colour".into()),
            (json!("bw"), "Black & white".into()),
            (json!("positive"), "Positive (slide)".into()),
        ],
        "amb:FilmStock" => amb_engine::negative::STOCKS
            .iter()
            .map(|s| (json!(s.id), s.name.to_string()))
            .collect(),
        "amb:Paper" => amb_engine::negative::PAPERS
            .iter()
            .map(|p| (json!(p.id), p.name.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

fn control(name: &str, label_override: Option<&str>) -> Control {
    let registry = Registry::builtin();
    let catalog = Catalog::builtin();
    let info = registry
        .lookup(name)
        .unwrap_or_else(|| panic!("{name} is not in the registry"));
    let text = catalog.text(name);
    let options = choice_options(name);
    let kind = if !options.is_empty() {
        "choice"
    } else if info.kind == "bool" {
        "bool"
    } else if info.kind == "text" {
        // Drawn by its own widget (amb:Effects).
        "text"
    } else {
        "number"
    };
    let span = match (info.min, info.max) {
        (Some(a), Some(b)) => b - a,
        _ => 100.0,
    };
    let step = match name {
        "PerspectiveRotate" => 0.1,
        _ if span <= 10.0 => 0.01,
        _ => 1.0,
    };
    Control {
        name: name.to_string(),
        label: label_override
            .map(str::to_string)
            .or_else(|| text.map(|t| t.label.clone()))
            .unwrap_or_else(|| name.to_string()),
        kind,
        min: info.min,
        max: info.max,
        step,
        default: info.default.clone().filter(|d| !d.is_null()),
        units: text.and_then(|t| t.units.clone()),
        description: text.map(|t| t.description.clone()).unwrap_or_default(),
        coach: text.and_then(|t| t.coach.clone()),
        options,
        ai: registry.needs_ai(name),
        rendered: match name {
            "Temperature" => Some(Box::new(control("IncrementalTemperature", label_override))),
            "Tint" => Some(Box::new(control("IncrementalTint", label_override))),
            _ => None,
        },
    }
}

fn section(label: &str, names: &[(&str, Option<&str>)]) -> Section {
    Section {
        label: label.to_string(),
        layout: "sliders",
        controls: names.iter().map(|(n, l)| control(n, *l)).collect(),
    }
}

fn plain<'a>(names: &[&'a str]) -> Vec<(&'a str, Option<&'a str>)> {
    names.iter().map(|n| (*n, None)).collect()
}

/// The full editor layout.
pub fn panels() -> Vec<Panel> {
    vec![
        basic_panel(),
        tone_curve_panel(),
        color_mixer_panel(),
        black_white_panel(),
        color_grading_panel(),
        detail_panel(),
        lens_panel(),
        transform_panel(),
        effects_panel(),
        calibration_panel(),
        negative_panel(),
    ]
}

fn basic_panel() -> Panel {
    Panel {
        id: "basic",
        label: "Basic",
        groups: vec!["white_balance", "tone", "presence"],
        sections: vec![
            section(
                "Profile",
                &[
                    ("CameraProfile", Some("Profile")),
                    ("amb:LUT", Some("LUT")),
                    ("amb:LUTAmount", Some("LUT amount")),
                ],
            ),
            section(
                "White Balance",
                &[
                    ("WhiteBalance", Some("WB")),
                    ("Temperature", Some("Temp")),
                    ("Tint", None),
                    ("amb:WBShiftRed", Some("Shift: red")),
                    ("amb:WBShiftBlue", Some("Shift: blue")),
                ],
            ),
            section(
                "Tone",
                &plain(&[
                    "Exposure2012",
                    "Contrast2012",
                    "Highlights2012",
                    "Shadows2012",
                    "Whites2012",
                    "Blacks2012",
                ]),
            ),
            section(
                "Presence",
                &plain(&["Texture", "Clarity2012", "Dehaze", "Vibrance", "Saturation"]),
            ),
        ],
    }
}

fn tone_curve_panel() -> Panel {
    Panel {
        id: "tone_curve",
        label: "Tone Curve",
        groups: vec!["tone_curve"],
        sections: vec![
            section(
                "Point curve",
                &[("CurveRefineSaturation", Some("Refine Saturation"))],
            ),
            section(
                "Parametric",
                &plain(&[
                    "ParametricHighlights",
                    "ParametricLights",
                    "ParametricDarks",
                    "ParametricShadows",
                    "ParametricShadowSplit",
                    "ParametricMidtoneSplit",
                    "ParametricHighlightSplit",
                ]),
            ),
        ],
    }
}

fn color_mixer_panel() -> Panel {
    let hsl_names: Vec<String> = ["Hue", "Saturation", "Luminance"]
        .iter()
        .flat_map(|k| BANDS.iter().map(move |b| format!("{k}Adjustment{b}")))
        .collect();
    Panel {
        id: "color_mixer",
        label: "Color Mixer",
        groups: vec!["hsl"],
        sections: vec![Section {
            label: "HSL".into(),
            layout: "hsl",
            controls: hsl_names.iter().map(|n| control(n, None)).collect(),
        }],
    }
}

fn black_white_panel() -> Panel {
    Panel {
        id: "black_white",
        label: "Black & White",
        groups: vec!["bw_mixer"],
        sections: vec![
            section(
                "Treatment",
                &[("ConvertToGrayscale", Some("Black & white"))],
            ),
            Section {
                label: "Mix".into(),
                layout: "sliders",
                controls: BANDS
                    .iter()
                    .map(|b| control(&format!("GrayMixer{b}"), Some(b)))
                    .collect(),
            },
        ],
    }
}

fn color_grading_panel() -> Panel {
    let grading = |region: &str| {
        // Lightroom's names: the shadow and highlight wheels' hue and
        // saturation are split-toning settings.
        let names = amb_presets::color_grading::wheel(region);
        section(
            region,
            &[
                (names[0].as_str(), Some("Hue")),
                (names[1].as_str(), Some("Saturation")),
                (names[2].as_str(), Some("Luminance")),
            ],
        )
    };
    Panel {
        id: "color_grading",
        label: "Color Grading",
        groups: vec!["color_grading", "split_toning"],
        sections: vec![
            grading("Shadow"),
            grading("Midtone"),
            grading("Highlight"),
            grading("Global"),
            section(
                "Mix",
                &[
                    ("ColorGradeBlending", Some("Blending")),
                    ("SplitToningBalance", Some("Balance")),
                ],
            ),
        ],
    }
}

fn detail_panel() -> Panel {
    Panel {
        id: "detail",
        label: "Detail",
        groups: vec!["detail"],
        sections: vec![
            section(
                "Sharpening",
                &[
                    ("Sharpness", Some("Amount")),
                    ("SharpenRadius", Some("Radius")),
                    ("SharpenDetail", Some("Detail")),
                    ("SharpenEdgeMasking", Some("Masking")),
                ],
            ),
            section(
                "Noise Reduction",
                &[
                    ("LuminanceSmoothing", Some("Luminance")),
                    ("LuminanceNoiseReductionDetail", Some("Detail")),
                    ("LuminanceNoiseReductionContrast", Some("Contrast")),
                    ("ColorNoiseReduction", Some("Color")),
                    ("ColorNoiseReductionDetail", Some("Color Detail")),
                    ("ColorNoiseReductionSmoothness", Some("Smoothness")),
                ],
            ),
        ],
    }
}

fn lens_panel() -> Panel {
    Panel {
        id: "lens",
        label: "Lens Corrections",
        groups: vec!["lens"],
        sections: vec![
            section(
                "Profile",
                &[
                    ("LensProfileEnable", Some("Enable Profile Corrections")),
                    ("AutoLateralCA", Some("Remove Chromatic Aberration")),
                    ("LensProfileDistortionScale", Some("Distortion")),
                    ("LensProfileVignettingScale", Some("Vignetting")),
                ],
            ),
            section(
                "Manual",
                &[
                    ("LensManualDistortionAmount", Some("Distortion")),
                    ("CropConstrainToWarp", Some("Constrain Crop")),
                    ("VignetteAmount", Some("Vignetting")),
                    ("VignetteMidpoint", Some("Midpoint")),
                ],
            ),
            section(
                "Defringe",
                &[
                    ("amb:DefringeAuto", Some("Auto")),
                    ("DefringePurpleAmount", Some("Purple Amount")),
                    ("DefringePurpleHueLo", Some("Purple Hue (low)")),
                    ("DefringePurpleHueHi", Some("Purple Hue (high)")),
                    ("DefringeGreenAmount", Some("Green Amount")),
                    ("DefringeGreenHueLo", Some("Green Hue (low)")),
                    ("DefringeGreenHueHi", Some("Green Hue (high)")),
                ],
            ),
        ],
    }
}

fn transform_panel() -> Panel {
    Panel {
        id: "transform",
        label: "Transform",
        groups: vec!["transform"],
        sections: vec![
            section("Upright", &[("PerspectiveUpright", Some("Upright"))]),
            section(
                "Transform",
                &[
                    ("PerspectiveVertical", Some("Vertical")),
                    ("PerspectiveHorizontal", Some("Horizontal")),
                    ("PerspectiveRotate", Some("Rotate")),
                    ("PerspectiveAspect", Some("Aspect")),
                    ("PerspectiveScale", Some("Scale")),
                    ("PerspectiveX", Some("Offset X")),
                    ("PerspectiveY", Some("Offset Y")),
                ],
            ),
        ],
    }
}

fn effects_panel() -> Panel {
    Panel {
        id: "effects",
        label: "Effects",
        groups: vec!["effects"],
        sections: vec![
            section(
                "Post-Crop Vignetting",
                &[
                    ("PostCropVignetteStyle", Some("Style")),
                    ("PostCropVignetteAmount", Some("Amount")),
                    ("PostCropVignetteMidpoint", Some("Midpoint")),
                    ("PostCropVignetteRoundness", Some("Roundness")),
                    ("PostCropVignetteFeather", Some("Feather")),
                    ("PostCropVignetteHighlightContrast", Some("Highlights")),
                ],
            ),
            section(
                "Grain",
                &[
                    ("GrainAmount", Some("Amount")),
                    ("GrainSize", Some("Size")),
                    ("GrainFrequency", Some("Roughness")),
                    ("amb:GrainFilm", Some("Film response")),
                ],
            ),
            section(
                "Film finish",
                &[("amb:HighlightRolloff", Some("Highlight roll-off"))],
            ),
            section(
                "Glow",
                &[
                    ("Glow", Some("Amount")),
                    ("GlowStyle", Some("Style")),
                    ("GlowSpread", Some("Spread")),
                    ("GlowRange", Some("Range")),
                    ("GlowWarmth", Some("Warmth")),
                    ("GlowDirection", Some("Direction")),
                    ("GlowDirectionalSoftness", Some("Softness")),
                ],
            ),
            section(
                "Film glow",
                &[
                    ("amb:Halation", Some("Halation")),
                    ("amb:Bloom", Some("Bloom")),
                    ("amb:GlowSize", Some("Size")),
                    ("amb:Diffusion", Some("Diffusion")),
                    ("amb:GlowMotion", Some("Motion")),
                    ("amb:GlowStreak", Some("Streak")),
                    ("amb:GlowRange", Some("Range")),
                    ("amb:GlowWarmth", Some("Warmth")),
                    ("amb:GlowDirection", Some("Direction")),
                    ("amb:GlowSoftness", Some("Softness")),
                ],
            ),
            section("Plugin effects", &[("amb:Effects", Some("Effects"))]),
        ],
    }
}

fn calibration_panel() -> Panel {
    Panel {
        id: "calibration",
        label: "Calibration",
        groups: vec!["calibration"],
        sections: vec![
            section("Shadows", &[("ShadowTint", Some("Tint"))]),
            section(
                "Red Primary",
                &[
                    ("RedHue", Some("Hue")),
                    ("RedSaturation", Some("Saturation")),
                ],
            ),
            section(
                "Green Primary",
                &[
                    ("GreenHue", Some("Hue")),
                    ("GreenSaturation", Some("Saturation")),
                ],
            ),
            section(
                "Blue Primary",
                &[
                    ("BlueHue", Some("Hue")),
                    ("BlueSaturation", Some("Saturation")),
                ],
            ),
        ],
    }
}

fn negative_panel() -> Panel {
    Panel {
        id: "negative",
        label: "Film Negative",
        groups: vec!["negative", "fade"],
        sections: vec![
            section("Scan", &[("amb:FlatField", Some("Flat-field"))]),
            section(
                "Conversion",
                &[
                    ("amb:NegativeConvert", Some("Convert negative")),
                    ("amb:NegativeAuto", Some("Auto")),
                    ("amb:NegativeAutoDensity", Some("Auto Density")),
                    ("amb:NegativeAutoGrade", Some("Auto Grade")),
                    ("amb:NegativeRange", Some("Fixed range")),
                    ("amb:NegativeType", Some("Type")),
                    ("amb:NegativeCastRemoval", Some("Cast removal")),
                    ("amb:NegativeExpired", Some("Expired film")),
                    ("amb:FilmStock", Some("Film stock")),
                    ("amb:FilmStockAmount", Some("Stock amount")),
                ],
            ),
            section(
                "Print",
                &[
                    ("amb:NegativeExposure", Some("Exposure")),
                    ("amb:NegativeContrast", Some("Contrast")),
                    ("amb:NegativeToe", Some("Toe")),
                    ("amb:NegativeShoulder", Some("Shoulder")),
                    ("amb:NegativeSaturation", Some("Saturation")),
                    ("amb:NegativeCyanRed", Some("Cyan ↔ Red")),
                    ("amb:NegativeMagentaGreen", Some("Magenta ↔ Green")),
                    ("amb:NegativeYellowBlue", Some("Yellow ↔ Blue")),
                ],
            ),
            section(
                "Channel bleed",
                &[
                    ("amb:BleedRG", Some("Red from green")),
                    ("amb:BleedRB", Some("Red from blue")),
                    ("amb:BleedGR", Some("Green from red")),
                    ("amb:BleedGB", Some("Green from blue")),
                    ("amb:BleedBR", Some("Blue from red")),
                    ("amb:BleedBG", Some("Blue from green")),
                ],
            ),
            section(
                "Paper",
                &[
                    ("amb:PaperCurve", Some("Paper curve")),
                    ("amb:Paper", Some("Paper")),
                    ("amb:PaperGrade", Some("Grade")),
                    ("amb:PaperSplitGrade", Some("Split grade")),
                    ("amb:PaperSoftExposure", Some("Soft exposure")),
                    ("amb:PaperHardExposure", Some("Hard exposure")),
                    ("amb:PaperPreflash", Some("Preflash")),
                ],
            ),
            section("Fade Restoration", &[("amb:FadeRestore", Some("Restore"))]),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_is_rendered_by_the_engine() {
        for panel in panels() {
            for section in &panel.sections {
                for c in &section.controls {
                    assert!(
                        amb_engine::pipeline::is_rendered(&c.name),
                        "{} in {} is not rendered",
                        c.name,
                        panel.label
                    );
                    if c.kind == "number" {
                        assert!(
                            c.min.is_some() && c.max.is_some(),
                            "{} has no range",
                            c.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn layout_serialises() {
        let json = serde_json::to_value(panels()).unwrap();
        assert!(json.as_array().unwrap().len() >= 8);
        let basic = &json[0]["sections"][2]["controls"][0];
        assert_eq!(basic["name"], "Exposure2012");
        assert_eq!(basic["step"], 0.01);
    }
}
