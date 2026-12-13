// SPDX-License-Identifier: GPL-3.0-or-later
//! Red eye and pet eye: a typed view of Camera Raw's `RedEyeInfo`.
//!
//! Like masks and spots, the eyes stay plain settings and round-trip
//! untouched; this module only reads and builds them. The format is from
//! Lightroom Classic 16's sidecar of the synthetic `eyes` target (trial,
//! 2026-12-05, docs/design/red-eye.md): a list of strings, one per eye, of
//! `name = value` pairs separated by commas:
//!
//! `x = 0.313636, y = 0.302703, width = 0.012908, height = 0.019600,
//! alpha = -0.089710, density = 0.916613, strength = 0.176716,
//! redBias = 0.472549, pupilSize = 0.500000, pupilDarkenAmount = 0.500000,
//! adaptivePupilColor = 0, gammaEncodeCorrection = 1, showPetEyeHighlight = 1,
//! highlightX = 0.591000, highlightY = 0.424000`
//!
//! - `x`, `y`: the pupil's centre; `width`, `height`: its half-extents. `x`
//!   and `width` are fractions of the uncropped photo's width (stored
//!   orientation), `y` and `height` of its height.
//! - `pupilSize` and `pupilDarkenAmount`: the two sliders, 0..1.
//! - `adaptivePupilColor`: 1 for a pet eye.
//! - `showPetEyeHighlight`, `highlightX`, `highlightY`: a pet eye's drawn
//!   catchlight, and where it is in the pupil's box (0.5, 0.5 the middle).
//! - `alpha`, `density`, `strength`, `redBias`: what Lightroom's detection
//!   found, as it seems. We don't read them, and keep them as they are.

use std::collections::BTreeMap;

use crate::value::Value;

pub const RED_EYE_TAG: &str = "RedEyeInfo";
pub const ENABLE_TAG: &str = "EnableRedEye";

/// Where Lightroom puts a pet eye's catchlight until it is moved.
pub const DEFAULT_CATCHLIGHT: (f64, f64) = (0.591, 0.424);

/// The fields of a new eye that Lightroom's detection fills in: the values
/// of its own eyes on the synthetic target (the trial's sidecar).
const DETECTED: [(&str, f64); 4] = [
    ("alpha", 0.0),
    ("density", 0.916613),
    ("strength", 0.176716),
    ("redBias", 0.472549),
];
/// Lightroom's `redBias` on a pet eye.
const PET_RED_BIAS: f64 = 0.343;

/// One corrected eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    /// The pupil's centre, as fractions of the photo's width and height.
    pub centre: (f64, f64),
    /// Its half-extents, as fractions of the photo's width and height.
    pub size: (f64, f64),
    pub pet: bool,
    /// The Pupil Size slider, 0..1.
    pub pupil_size: f64,
    /// The Darken slider, 0..1.
    pub darken: f64,
    /// A pet eye's drawn catchlight: shown, and where in the pupil's box.
    pub catchlight: bool,
    pub catchlight_at: (f64, f64),
}

/// One `RedEyeInfo` string, its fields in their order, so changing one keeps
/// the others as Lightroom wrote them.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields(Vec<(String, String)>);

impl Fields {
    pub fn parse(s: &str) -> Option<Fields> {
        s.split(',')
            .map(|part| {
                let (k, v) = part.split_once('=')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect::<Option<Vec<_>>>()
            .map(Fields)
    }

    /// The string as Lightroom writes it.
    pub fn to_text(&self) -> String {
        let parts: Vec<String> = (self.0.iter()).map(|(k, v)| format!("{k} = {v}")).collect();
        parts.join(", ")
    }

    fn num(&self, key: &str) -> Option<f64> {
        let (_, v) = self.0.iter().find(|(k, _)| k == key)?;
        v.parse().ok().filter(|v: &f64| v.is_finite())
    }

    fn put(&mut self, key: &str, value: String) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.0.push((key.to_string(), value)),
        }
    }

    fn set(&mut self, key: &str, v: f64) {
        self.put(key, format!("{v:.6}"));
    }

    fn switch(&mut self, key: &str, on: bool) {
        self.put(key, u8::from(on).to_string());
    }

    /// The eye these fields describe; `None` without a place or a size.
    pub fn eye(&self) -> Option<Eye> {
        let unit = |key, default| self.num(key).unwrap_or(default).clamp(0.0, 1.0);
        let eye = Eye {
            centre: (self.num("x")?, self.num("y")?),
            size: (self.num("width")?.abs(), self.num("height")?.abs()),
            pet: self.num("adaptivePupilColor").is_some_and(|v| v != 0.0),
            pupil_size: unit("pupilSize", 0.5),
            darken: unit("pupilDarkenAmount", 0.5),
            catchlight: self.num("showPetEyeHighlight").is_some_and(|v| v != 0.0),
            catchlight_at: (
                unit("highlightX", DEFAULT_CATCHLIGHT.0),
                unit("highlightY", DEFAULT_CATCHLIGHT.1),
            ),
        };
        (eye.size.0 > 0.0 && eye.size.1 > 0.0).then_some(eye)
    }

    /// Write what differs from `eye`; the rest stays as it was written.
    pub fn update(&mut self, eye: &Eye) {
        let was = self.eye();
        let numbers = |e: &Eye| {
            [
                ("x", e.centre.0),
                ("y", e.centre.1),
                ("width", e.size.0),
                ("height", e.size.1),
                ("pupilSize", e.pupil_size),
                ("pupilDarkenAmount", e.darken),
                ("highlightX", e.catchlight_at.0),
                ("highlightY", e.catchlight_at.1),
            ]
        };
        let old = was.as_ref().map(numbers);
        for (i, (key, v)) in numbers(eye).into_iter().enumerate() {
            if old.is_none_or(|o| o[i].1 != v) {
                self.set(key, v);
            }
        }
        if was.is_none_or(|w| w.pet != eye.pet) {
            self.switch("adaptivePupilColor", eye.pet);
        }
        if was.is_none_or(|w| w.catchlight != eye.catchlight) {
            self.switch("showPetEyeHighlight", eye.catchlight);
        }
    }
}

/// A new eye's string, with every field Lightroom writes, in its order.
pub fn new_eye(eye: &Eye) -> String {
    let mut f = Fields(Vec::new());
    f.set("x", eye.centre.0);
    f.set("y", eye.centre.1);
    f.set("width", eye.size.0);
    f.set("height", eye.size.1);
    for (key, v) in DETECTED {
        let pet = key == "redBias" && eye.pet;
        f.set(key, if pet { PET_RED_BIAS } else { v });
    }
    f.set("pupilSize", eye.pupil_size);
    f.set("pupilDarkenAmount", eye.darken);
    f.switch("adaptivePupilColor", eye.pet);
    f.switch("gammaEncodeCorrection", true);
    f.switch("showPetEyeHighlight", eye.catchlight);
    f.set("highlightX", eye.catchlight_at.0);
    f.set("highlightY", eye.catchlight_at.1);
    f.to_text()
}

/// The strings of `RedEyeInfo`.
pub fn entries(settings: &BTreeMap<String, Value>) -> &[Value] {
    match settings.get(RED_EYE_TAG) {
        Some(Value::Seq(items)) => items,
        _ => &[],
    }
}

/// The eye of one entry of [`entries`].
pub fn read(entry: &Value) -> Option<Eye> {
    Fields::parse(entry.as_str()?)?.eye()
}

/// Whether red eye correction is on (`EnableRedEye`, on when absent).
pub fn enabled(settings: &BTreeMap<String, Value>) -> bool {
    settings.get(ENABLE_TAG).and_then(Value::as_bool) != Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lightroom Classic 16's own string (the trial's sidecar).
    const LIGHTROOM: &str = "x = 0.313636, y = 0.302703, width = 0.012908, height = 0.019600, alpha = -0.089710, density = 0.916613, strength = 0.176716, redBias = 0.472549, pupilSize = 0.500000, pupilDarkenAmount = 0.500000, adaptivePupilColor = 0, gammaEncodeCorrection = 1, showPetEyeHighlight = 1, highlightX = 0.591000, highlightY = 0.424000";

    #[test]
    fn lightrooms_eye_reads_and_writes_back_unchanged() {
        let mut f = Fields::parse(LIGHTROOM).unwrap();
        let eye = f.eye().unwrap();
        assert_eq!(eye.centre, (0.313636, 0.302703));
        assert_eq!(eye.size, (0.012908, 0.0196));
        assert_eq!((eye.pupil_size, eye.darken), (0.5, 0.5));
        assert!(!eye.pet && eye.catchlight);
        assert_eq!(f.to_text(), LIGHTROOM);
        f.update(&eye);
        assert_eq!(f.to_text(), LIGHTROOM);
    }

    #[test]
    fn a_change_keeps_the_fields_it_does_not_touch() {
        let text = format!("{LIGHTROOM}, newerField = abc");
        let mut f = Fields::parse(&text).unwrap();
        let mut eye = f.eye().unwrap();
        eye.darken = 0.8;
        eye.pet = true;
        f.update(&eye);
        assert_eq!(
            f.to_text(),
            text.replace(
                "pupilDarkenAmount = 0.500000",
                "pupilDarkenAmount = 0.800000"
            )
            .replace("adaptivePupilColor = 0", "adaptivePupilColor = 1")
        );
        assert_eq!(f.eye(), Some(eye));
    }

    #[test]
    fn a_new_eye_has_lightrooms_fields_in_its_order() {
        let eye = Eye {
            centre: (0.3, 0.4),
            size: (0.01, 0.015),
            pet: true,
            pupil_size: 0.6,
            darken: 0.7,
            catchlight: true,
            catchlight_at: DEFAULT_CATCHLIGHT,
        };
        let text = new_eye(&eye);
        let names = |s: &str| -> Vec<String> {
            let f = Fields::parse(s).unwrap();
            f.0.into_iter().map(|(k, _)| k).collect()
        };
        assert_eq!(names(&text), names(LIGHTROOM));
        assert_eq!(Fields::parse(&text).unwrap().eye(), Some(eye));
    }

    #[test]
    fn broken_strings_are_no_eye() {
        for s in [
            "",
            "nonsense",
            "x = 0.3, y = 0.3",
            "x = nan, y = 0.3, width = 0.01, height = 0.01",
            "x = 0.3, y = 0.3, width = 0, height = 0.01",
        ] {
            assert_eq!(read(&Value::Text(s.into())), None, "{s:?}");
        }
    }
}
