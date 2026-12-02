// SPDX-License-Identifier: GPL-3.0-or-later
//! Color Grading's settings as Lightroom names them, and how it blends them.
//!
//! Lightroom keeps the shadow and highlight wheels' hue and saturation in its
//! split-toning settings (`SplitToningShadowHue`, `SplitToningShadowSaturation`,
//! …); only their luminance, the midtone and global wheels, and Blending have
//! Color Grading names. Ambrotype once wrote the shadow and highlight ones as
//! `ColorGradeShadowHue` and the like, which Lightroom drops: those are read as
//! old names of Lightroom's and never written. A file with split toning and no
//! Color Grading setting is old split toning to Lightroom, which blends it at
//! 100. (Measured in Lightroom Classic 16.0.1, 2026-12-02,
//! docs/lightroom-trial-plan.md.)

use std::collections::BTreeMap;

use crate::Value;

/// The wheels, in the order Lightroom's panel lists them.
pub const REGIONS: [&str; 4] = ["Shadow", "Midtone", "Highlight", "Global"];

/// Ambrotype's old names and Lightroom's for them.
pub const OLD_NAMES: &[(&str, &str)] = &[
    ("ColorGradeShadowHue", "SplitToningShadowHue"),
    ("ColorGradeShadowSat", "SplitToningShadowSaturation"),
    ("ColorGradeHighlightHue", "SplitToningHighlightHue"),
    ("ColorGradeHighlightSat", "SplitToningHighlightSaturation"),
];

/// Blending's default.
pub const DEFAULT_BLENDING: f64 = 50.0;
/// Blending Lightroom applies to old split toning: split toning and no Color
/// Grading setting.
pub const SPLIT_TONING_BLENDING: f64 = 100.0;

/// A wheel's hue, saturation and luminance setting names. `region` is one of
/// [`REGIONS`].
pub fn wheel(region: &str) -> [String; 3] {
    match region {
        "Shadow" | "Highlight" => [
            format!("SplitToning{region}Hue"),
            format!("SplitToning{region}Saturation"),
            format!("ColorGrade{region}Lum"),
        ],
        _ => [
            format!("ColorGrade{region}Hue"),
            format!("ColorGrade{region}Sat"),
            format!("ColorGrade{region}Lum"),
        ],
    }
}

/// Whether `name` is one of the wheels' settings or Blending.
pub fn is_grading(name: &str) -> bool {
    name == "ColorGradeBlending" || REGIONS.iter().any(|r| wheel(r).iter().any(|n| n == name))
}

/// Lightroom's name for `name`: itself, unless it is one of [`OLD_NAMES`].
pub fn current_name(name: &str) -> &str {
    OLD_NAMES
        .iter()
        .find(|(old, _)| *old == name)
        .map_or(name, |(_, new)| new)
}

/// Move any old names in `settings` to Lightroom's. An old name wins over the
/// new one: Ambrotype wrote it, and showed the photo with it, at the Blending
/// written or 50, which is written out so it doesn't become old split toning.
pub fn rename_old(settings: &mut BTreeMap<String, Value>) {
    let mut renamed = false;
    for (old, new) in OLD_NAMES {
        if let Some(v) = settings.remove(*old) {
            settings.insert((*new).to_string(), v);
            renamed = true;
        }
    }
    if renamed {
        settings
            .entry("ColorGradeBlending".into())
            .or_insert(Value::Number(DEFAULT_BLENDING));
    }
}

/// Old split toning: a split-toning tint and no Color Grading setting.
pub fn is_old_split_toning(settings: &BTreeMap<String, Value>) -> bool {
    let toned = ["Shadow", "Highlight"].iter().any(|r| {
        let [hue, sat, _] = wheel(r);
        settings.contains_key(&hue) || settings.contains_key(&sat)
    });
    toned && !settings.keys().any(|k| k.starts_with("ColorGrade"))
}

/// Blending as Lightroom applies it: the setting, else 100 for old split
/// toning, else 50.
pub fn blending(settings: &BTreeMap<String, Value>) -> f64 {
    match settings.get("ColorGradeBlending").and_then(Value::as_f64) {
        Some(b) => b,
        None if is_old_split_toning(settings) => SPLIT_TONING_BLENDING,
        None => DEFAULT_BLENDING,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, f64)]) -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), Value::Number(*v)))
            .collect()
    }

    #[test]
    fn shadow_and_highlight_hue_and_saturation_are_split_toning() {
        assert_eq!(
            wheel("Shadow"),
            [
                "SplitToningShadowHue",
                "SplitToningShadowSaturation",
                "ColorGradeShadowLum"
            ]
        );
        assert_eq!(wheel("Highlight")[1], "SplitToningHighlightSaturation");
        assert_eq!(
            wheel("Midtone"),
            [
                "ColorGradeMidtoneHue",
                "ColorGradeMidtoneSat",
                "ColorGradeMidtoneLum"
            ]
        );
        assert!(is_grading("SplitToningShadowHue") && is_grading("ColorGradeBlending"));
        assert!(!is_grading("ColorGradeShadowHue") && !is_grading("SplitToningBalance"));
    }

    #[test]
    fn old_names_move_to_lightroom_s_and_win() {
        assert_eq!(
            current_name("ColorGradeShadowSat"),
            "SplitToningShadowSaturation"
        );
        assert_eq!(current_name("ColorGradeMidtoneSat"), "ColorGradeMidtoneSat");
        let mut s = map(&[
            ("ColorGradeShadowHue", 210.0),
            ("SplitToningShadowHue", 30.0),
            ("ColorGradeHighlightSat", 20.0),
        ]);
        rename_old(&mut s);
        assert_eq!(
            s,
            map(&[
                ("SplitToningShadowHue", 210.0),
                ("SplitToningHighlightSaturation", 20.0),
                ("ColorGradeBlending", DEFAULT_BLENDING),
            ])
        );
        assert_eq!(blending(&s), DEFAULT_BLENDING, "as Ambrotype showed it");
        let mut kept = map(&[("ColorGradeShadowSat", 10.0), ("ColorGradeBlending", 80.0)]);
        rename_old(&mut kept);
        assert_eq!(blending(&kept), 80.0);
        let mut none = map(&[("SplitToningShadowHue", 30.0)]);
        rename_old(&mut none);
        assert_eq!(
            none,
            map(&[("SplitToningShadowHue", 30.0)]),
            "nothing old, nothing added"
        );
    }

    #[test]
    fn blending_follows_lightroom() {
        assert_eq!(blending(&map(&[])), DEFAULT_BLENDING);
        let old = map(&[
            ("SplitToningShadowHue", 220.0),
            ("SplitToningShadowSaturation", 50.0),
        ]);
        assert!(is_old_split_toning(&old));
        assert_eq!(blending(&old), SPLIT_TONING_BLENDING);
        let mut graded = old.clone();
        graded.insert("ColorGradeMidtoneLum".into(), Value::Number(0.0));
        assert_eq!(blending(&graded), DEFAULT_BLENDING);
        graded.insert("ColorGradeBlending".into(), Value::Number(70.0));
        assert_eq!(blending(&graded), 70.0);
    }
}
