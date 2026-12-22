// SPDX-License-Identifier: GPL-3.0-or-later
//! Calibration: every tunable model constant in one serialisable place, so the
//! Lightroom calibration harness can fit them and ship them as data
//! (`amb render --calibration fitted.json`) instead of code changes.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::color::ColorStrengths;
use crate::dehaze::DehazeStrengths;
use crate::detail::DetailStrengths;
use crate::effects::EffectsStrengths;
use crate::fade::FadeStrengths;
use crate::lens::LensStrengths;
use crate::local::LocalStrengths;
use crate::mask::MaskStrengths;
use crate::negative::NegativeStrengths;
use crate::primaries::PrimariesStrengths;
use crate::tone::{LegacyToneStrengths, ToneStrengths};
use crate::transform::TransformStrengths;
use crate::upright::UprightStrengths;

// A mistyped section is an error, not a fit that is silently not used. The
// sections themselves still accept old files' keys.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Calibration {
    pub tone: ToneStrengths,
    pub color: ColorStrengths,
    pub local: LocalStrengths,
    pub dehaze: DehazeStrengths,
    pub detail: DetailStrengths,
    pub effects: EffectsStrengths,
    pub lens: LensStrengths,
    pub negative: NegativeStrengths,
    /// Fade Restoration.
    pub fade: FadeStrengths,
    pub masks: MaskStrengths,
    pub transform: TransformStrengths,
    pub upright: UprightStrengths,
    /// The Calibration panel (camera primaries, shadow tint).
    pub primaries: PrimariesStrengths,
    /// Old process versions' Basic sliders read as today's.
    pub legacy_tone: LegacyToneStrengths,
}

impl Calibration {
    /// Load from JSON. Missing sections or fields keep their defaults.
    pub fn from_json_file(path: &Path) -> Result<Calibration, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("calibration serialises")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_keeps_defaults() {
        let c: Calibration = serde_json::from_str(r#"{"tone": {"contrast": 0.9}}"#).unwrap();
        assert_eq!(c.tone.contrast, 0.9);
        assert_eq!(c.tone.shadows, crate::tone::DEFAULT_STRENGTHS.shadows);
        assert_eq!(c.color, ColorStrengths::default());
        let round: Calibration = serde_json::from_str(&c.to_json()).unwrap();
        assert_eq!(round, c);
    }

    #[test]
    fn a_mistyped_section_is_an_error() {
        assert!(serde_json::from_str::<Calibration>(r#"{"tonne": {"contrast": 0.9}}"#).is_err());
    }
}
