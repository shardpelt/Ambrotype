// SPDX-License-Identifier: GPL-3.0-or-later
//! From the edit's settings (`crs:` and `amb:` tags) to [`DevelopSettings`]:
//! which tags render, their defaults, panel switches and legacy tone.

use super::*;

mod from_settings;
mod tags;

pub use tags::{RENDERED_TAGS, is_rendered};

#[derive(Debug, Clone, PartialEq)]
pub enum WhiteBalance {
    AsShot,
    /// A Kelvin temperature and a tint; with no tint set, the photo's
    /// as-shot tint (a script that only sets Temperature keeps it).
    Custom {
        temperature: f64,
        tint: Option<f64>,
    },
}

impl WhiteBalance {
    /// The white balance an edit's settings ask for. A light source's name
    /// stands for its Temperature and Tint
    /// ([`amb_presets::white_balance::LIGHT_SOURCES`]), as in a Lightroom
    /// preset, which holds the name alone. A Temperature or Tint in the
    /// settings wins, since Lightroom writes both beside the name. Auto and
    /// Custom have no numbers of their own: without a Temperature they are As
    /// Shot.
    pub fn from_settings(settings: &BTreeMap<String, Value>) -> WhiteBalance {
        let mode = settings.get("WhiteBalance").and_then(Value::as_str);
        if matches!(mode, None | Some("As Shot")) {
            return WhiteBalance::AsShot;
        }
        let source = mode.and_then(amb_presets::white_balance::light_source);
        let temperature = num(settings, "Temperature").or(source.map(|s| s.temperature));
        match temperature {
            Some(temperature) => WhiteBalance::Custom {
                temperature,
                tint: num(settings, "Tint").or(source.map(|s| s.tint)),
            },
            None => WhiteBalance::AsShot,
        }
    }
}

/// Which raw-default detail settings an edit leaves unset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnsetDetail {
    pub sharpness: bool,
    pub color_noise: bool,
}

impl Default for UnsetDetail {
    fn default() -> Self {
        Self {
            sharpness: true,
            color_noise: true,
        }
    }
}

/// Settings whose default differs for rendered images (Lightroom sharpens
/// and denoises raws by default, but not JPEGs).
pub const RENDERED_DEFAULTS: &[(&str, f64)] = &[("Sharpness", 0.0), ("ColorNoiseReduction", 0.0)];

/// Relative white balance of rendered images (JPEG and the like):
/// Lightroom's `IncrementalTemperature` and `IncrementalTint`, -100..100.
/// Raws ignore it, and rendered images ignore Kelvin.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct IncrementalWhiteBalance {
    pub temperature: f64,
    pub tint: f64,
}

/// The base rendering applied before user tone edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BaseLook {
    /// Scene-linear straight to output (for measurements).
    Linear,
    /// The tone curve Lightroom gives a raw, measured ([`crate::base_curve`]),
    /// unless a camera profile brings its own.
    Default,
}

impl BaseLook {
    /// Scene-linear → display-linear, per channel.
    pub(crate) fn apply(self, x: f32) -> f32 {
        match self {
            BaseLook::Linear => x,
            BaseLook::Default => crate::base_curve::curve().eval(x),
        }
    }
}

/// The base look in use: ours, or a camera profile's tone curve.
pub(super) enum Base<'a> {
    Look(BaseLook),
    Curve(&'a crate::profile::ToneCurve),
}

impl Base<'_> {
    pub(super) fn apply(&self, x: f32) -> f32 {
        match self {
            Base::Look(l) => l.apply(x),
            Base::Curve(c) => c.eval(x),
        }
    }

    pub(super) fn apply_rgb(&self, c: [f32; 3]) -> [f32; 3] {
        match self {
            Base::Look(l) => c.map(|v| l.apply(v)),
            // The DNG way: hue-preserving.
            Base::Curve(curve) => curve.apply_rgb(c),
        }
    }
}

/// A `.cube` LUT and how much of it (`amb:LUTAmount`, 0..1).
#[derive(Debug, Clone)]
pub struct LookLut {
    pub table: std::sync::Arc<crate::lut::CubeLut>,
    pub amount: f64,
}

#[derive(Debug, Clone)]
pub struct DevelopSettings {
    pub base_look: BaseLook,
    pub white_balance: WhiteBalance,
    pub incremental_wb: IncrementalWhiteBalance,
    /// A camera-style white balance shift (red, blue; -9..9 steps) on top of
    /// the white balance: `amb:WBShiftRed`/`Blue`.
    pub wb_shift: [f64; 2],
    /// Settings left at Camera Raw's raw defaults because the edit doesn't
    /// set them; rendered images default them to 0 instead ([`RENDERED_DEFAULTS`]).
    pub unset_detail: UnsetDetail,
    pub exposure_ev: f64,
    pub tone: ToneControls,
    pub color: ColorControls,
    /// Point Color's swatches (`PointColors`).
    pub point_colors: Option<crate::point_color::PointColors>,
    pub parametric: ParametricCurve,
    pub curve_rgb: Option<Spline>,
    /// `CurveRefineSaturation` as 0..1 (1, the default, is Lightroom's plain
    /// curve on each channel): see [`crate::tone::refine_saturation`].
    pub curve_refine: f32,
    pub curve_channels: [Option<Spline>; 3],
    pub dehaze: f64,
    pub local: LocalContrast,
    pub noise_reduction: NoiseReduction,
    pub sharpening: Sharpening,
    pub vignette: Vignette,
    pub grain: Grain,
    /// The glow styles and their shaping (`amb:Halation` …, see `glow`).
    pub glow: crate::glow::Glow,
    /// `amb:HighlightRolloff`, 0..100 ([`crate::rolloff`]).
    pub rolloff: f64,
    pub lens: LensCorrections,
    /// The Transform sliders (after the lens corrections, before the crop).
    pub transform: Transform,
    /// The Calibration panel.
    pub camera_calibration: CameraCalibration,
    /// The raw look named in the settings (`Look`: "Adobe Color"…), which
    /// [`crate::looks`] renders.
    pub raw_look: Option<&'static str>,
    /// `CameraProfile`, as named in the settings.
    pub profile_name: Option<String>,
    /// The camera profile resolved for this photo by the caller
    /// ([`crate::profile::ProfileLibrary`]); `None` uses our own colour and
    /// base look.
    pub camera_profile: Option<std::sync::Arc<crate::profile::Dcp>>,
    /// Crop and straighten (after the lens corrections, in stored orientation).
    pub crop: Crop,
    pub negative: Negative,
    /// Fade Restoration (`amb:FadeRestore`, 0..100; 0 is off).
    pub fade_restore: f64,
    /// Masks and their local adjustments.
    pub masks: Masks,
    /// Spot removal (heal and clone).
    pub spots: Spots,
    /// Red eyes and pet eyes (`RedEyeInfo`).
    pub red_eyes: RedEyes,
    /// A `.cube` look (`amb:LUT`), after the colour and curves.
    pub lut: Option<LookLut>,
    /// Flat-field profile (`amb:FlatField`), applied first, in sensor light.
    pub flat_field: Option<std::sync::Arc<crate::flat_field::FlatField>>,
    /// Effect plugins (`amb:Effects`), in order, after the LUT.
    pub effects: Vec<crate::plugin_effects::ActiveEffect>,
    /// Model constants; [`Calibration::default`] until fitted against Lightroom.
    pub calibration: Calibration,
}

impl Default for DevelopSettings {
    fn default() -> Self {
        DevelopSettings {
            base_look: BaseLook::Default,
            white_balance: WhiteBalance::AsShot,
            incremental_wb: IncrementalWhiteBalance::default(),
            wb_shift: [0.0; 2],
            unset_detail: UnsetDetail::default(),
            exposure_ev: 0.0,
            tone: ToneControls::default(),
            color: ColorControls::default(),
            parametric: ParametricCurve::default(),
            curve_rgb: None,
            curve_refine: 1.0,
            point_colors: None,
            curve_channels: [None, None, None],
            dehaze: 0.0,
            local: LocalContrast::default(),
            noise_reduction: NoiseReduction::default(),
            sharpening: Sharpening::default(),
            vignette: Vignette::default(),
            grain: Grain::default(),
            glow: crate::glow::Glow::default(),
            rolloff: 0.0,
            lens: LensCorrections::default(),
            transform: Transform::default(),
            camera_calibration: CameraCalibration::default(),
            raw_look: None,
            profile_name: None,
            camera_profile: None,
            crop: Crop::default(),
            negative: Negative::default(),
            fade_restore: 0.0,
            lut: None,
            flat_field: None,
            effects: Vec::new(),
            masks: Masks::default(),
            spots: Spots::default(),
            red_eyes: RedEyes::default(),
            calibration: Calibration::default(),
        }
    }
}

/// The one place a number from a sidecar or preset enters the engine: finite
/// (`as_f64`) and inside the registry's range for its tag.
pub(super) fn num(settings: &BTreeMap<String, Value>, key: &str) -> Option<f64> {
    let v = settings.get(key).and_then(Value::as_f64)?;
    let (min, max) = amb_presets::registry::Registry::builtin().range(key);
    Some(v.clamp(
        min.unwrap_or(f64::NEG_INFINITY),
        max.unwrap_or(f64::INFINITY),
    ))
}

/// A Color Grading wheel, by Lightroom's names (the shadow and highlight
/// wheels' hue and saturation are split-toning settings).
pub(super) fn wheel(settings: &BTreeMap<String, Value>, region: &str) -> Wheel {
    let [hue, sat, lum] = amb_presets::color_grading::wheel(region);
    Wheel {
        hue: num(settings, &hue).unwrap_or(0.0),
        sat: num(settings, &sat).unwrap_or(0.0),
        lum: num(settings, &lum).unwrap_or(0.0),
    }
}

pub(super) fn spline_of(settings: &BTreeMap<String, Value>, key: &str) -> Option<Spline> {
    let points = curve_points(settings.get(key)?)?;
    Spline::from_points_255(&points).filter(|s| !s.is_identity())
}

impl DevelopSettings {
    /// What to tell the user when `CameraProfile` names a profile that
    /// wasn't found for this photo (the caller resolves profiles).
    pub fn profile_note(&self) -> Option<String> {
        let name = self.profile_name.as_deref()?;
        (self.camera_profile.is_none()).then(|| {
            format!(
                "CameraProfile (\"{name}\" is not among the camera profiles on this computer; our default look is used)"
            )
        })
    }
    /// Whether a film negative is printed on the paper curve: the result is
    /// then a print's reflectance (display-referred), so it gets no base look.
    pub fn paper_print(&self) -> bool {
        self.negative.enabled && self.negative.paper.enabled
    }

    /// The base look for a photo (`rendered`: a JPEG or the like, which has
    /// its tone curve already): linear for those and for paper prints.
    pub(crate) fn base_look_for(&self, rendered: bool) -> BaseLook {
        if rendered || self.paper_print() {
            BaseLook::Linear
        } else {
            self.base_look
        }
    }
}
