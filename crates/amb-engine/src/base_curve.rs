// SPDX-License-Identifier: GPL-3.0-or-later
//! The default base look: the tone curve Lightroom gives a raw, measured.
//!
//! Fitted on 2026-12-09 to Lightroom Classic 16's default (Adobe Standard)
//! renders of ten cameras' raws against our scene-linear renders of them
//! (docs/lightroom-trial-plan.md, section 6, `base-look`): black-box
//! measurement, no Adobe code or data. It runs like a camera profile's tone
//! curve, keeping hue ([`ToneCurve::apply_rgb`]).

use crate::pipeline::DevelopSettings;
use crate::profile::{Dcp, ToneCurve};
use crate::raw::CameraImage;
use std::sync::{Arc, LazyLock};

/// The curve's knots: (scene-linear in, display-linear out), ProPhoto, 0..1,
/// joined by straight lines. Each camera's own exposure comes first
/// ([`crate::camera_colour`]); the curve sits where the ten cameras'
/// median shift is 0, and their medians lie within 0.05 stop of it from
/// scene 0.02 up. Below scene 0.0056 (L* under 3) the renders are noise, so
/// the toe keeps 0.6 of the scene value; above 0.76, where few pixels are
/// unclipped, a shoulder meets (1, 1) with a falling slope.
pub(crate) const KNOTS: [(f64, f64); 29] = [
    (0.0, 0.0),
    (0.002, 0.0012),
    (0.00335, 0.00201),
    (0.00434, 0.0026),
    (0.00562, 0.00343),
    (0.00728, 0.00499),
    (0.00942, 0.00706),
    (0.0122, 0.01014),
    (0.0158, 0.01436),
    (0.02046, 0.02188),
    (0.02649, 0.03243),
    (0.0343, 0.04821),
    (0.04441, 0.06989),
    (0.05751, 0.10458),
    (0.07446, 0.14487),
    (0.09642, 0.2066),
    (0.12484, 0.28964),
    (0.16165, 0.38708),
    (0.2093, 0.48569),
    (0.27101, 0.60441),
    (0.3509, 0.70556),
    (0.45436, 0.78922),
    (0.58831, 0.86601),
    (0.76175, 0.92845),
    (0.82131, 0.94878),
    (0.88087, 0.96748),
    (0.94044, 0.98455),
    (0.97, 0.99242),
    (1.0, 1.0),
];

static CURVE: LazyLock<Arc<ToneCurve>> = LazyLock::new(|| {
    let points: Vec<f64> = KNOTS.iter().flat_map(|&(x, y)| [x, y]).collect();
    Arc::new(ToneCurve::from_points(&points).expect("the knots rise"))
});

/// The default base curve, shared.
pub(crate) fn curve() -> &'static Arc<ToneCurve> {
    &CURVE
}

/// The tone curve a raw gets before any edit: its camera profile's, its
/// look's, the one its DNG embeds, or our default one.
pub(crate) fn of(img: &CameraImage, s: &DevelopSettings, profile: Option<&Dcp>) -> Arc<ToneCurve> {
    if let Some(c) = profile.and_then(|p| p.tone_curve.as_ref()) {
        return Arc::new(c.clone());
    }
    let look = crate::looks::of(img, s).map(|l| &l.curve);
    look.or_else(|| embedded(img, s)).unwrap_or(&CURVE).clone()
}

/// A DNG's embedded profile curve, when it stands in for ours: the edit
/// names that profile or `Embedded`, or names none and no camera profile
/// was found. Lightroom picked the trial's synthetic DNGs' embedded profile
/// so (`CameraProfile` "Ambrotype Linear ProPhoto" in its renders). Not for
/// rendered images or converted negatives, which get no camera profile.
pub(crate) fn embedded<'a>(
    img: &'a CameraImage,
    s: &DevelopSettings,
) -> Option<&'a Arc<ToneCurve>> {
    let e = img.embedded_curve.as_ref()?;
    if img.rendered || s.negative.enabled || s.raw_look.is_some() {
        return None;
    }
    let picked = match s.profile_name.as_deref().map(str::trim) {
        None | Some("") => s.camera_profile.is_none(),
        Some(name) => name.eq_ignore_ascii_case("Embedded") || name == e.profile,
    };
    picked.then_some(&e.curve)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knots_rise_from_black_to_white() {
        assert_eq!(KNOTS[0], (0.0, 0.0));
        assert_eq!(KNOTS[KNOTS.len() - 1], (1.0, 1.0));
        for w in KNOTS.windows(2) {
            assert!(w[1].0 > w[0].0 && w[1].1 > w[0].1, "{w:?}");
        }
        // The shoulder's slope falls towards white.
        let slope = |i: usize| (KNOTS[i + 1].1 - KNOTS[i].1) / (KNOTS[i + 1].0 - KNOTS[i].0);
        for i in KNOTS.len() - 6..KNOTS.len() - 1 {
            assert!(slope(i) < slope(i - 1), "{i}");
        }
    }

    #[test]
    fn it_holds_lightrooms_measured_curve() {
        // Medians of the ten cameras' pixels in three of the fit's bins
        // (trial, 2026-12-09), display-linear: within 3 %.
        for (scene, lightroom) in [(0.04799, 0.0791), (0.1725, 0.4128), (0.45127, 0.78968)] {
            let ours = curve().eval(scene);
            assert!((ours / lightroom - 1.0).abs() < 0.03, "{scene}: {ours}");
        }
        assert_eq!(curve().eval(0.0), 0.0);
        assert!((curve().eval(1.0) - 1.0).abs() < 1e-6);
        assert!(
            (curve().eval(4.0) - 1.0).abs() < 1e-6,
            "past white stays white"
        );
    }
}
