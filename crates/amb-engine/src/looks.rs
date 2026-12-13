// SPDX-License-Identifier: GPL-3.0-or-later
//! Adobe's raw looks ("Adobe Color" and the rest) and the Camera Matching
//! profiles, as Lightroom renders them: our own numbers, fitted to its
//! renders (`data/looks.json`, docs/lightroom-trial-plan.md, section 6, 13c).
//!
//! A look goes on top of our match of Adobe Standard ([`crate::camera_colour`]),
//! or of the user's own copy of that profile: a hue, saturation and value
//! table after the profile's, and a tone curve in place of our base curve.
//! A Camera Matching profile is one camera's only, and the user's own `.dcp`
//! of it goes first.

use crate::camera_colour;
use crate::pipeline::{BaseLook, DevelopSettings};
use crate::profile::{Dcp, HsvTable, ToneCurve};
use crate::raw::CameraImage;
use serde::Deserialize;
use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

const LOOKS_JSON: &str = include_str!("../data/looks.json");

#[derive(Deserialize)]
struct File {
    hues: usize,
    sats: usize,
    curve_in: Vec<f64>,
    looks: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    name: String,
    /// The one camera a Camera Matching profile is for, by rawler's names.
    #[serde(default)]
    make: String,
    #[serde(default)]
    model: String,
    curve: Vec<f64>,
    data: Vec<[f32; 3]>,
}

pub(crate) struct Look {
    name: String,
    make: String,
    model: String,
    table: HsvTable,
    pub curve: Arc<ToneCurve>,
}

static LOOKS: LazyLock<Vec<Look>> = LazyLock::new(|| {
    let file: File = serde_json::from_str(LOOKS_JSON).expect("our own file, read by a test");
    let look = |r: Row| {
        let points: Vec<f64> = file
            .curve_in
            .iter()
            .zip(&r.curve)
            .flat_map(|(&x, &y)| [x, y])
            .collect();
        Look {
            name: r.name,
            make: r.make,
            model: r.model,
            table: HsvTable {
                hues: file.hues,
                sats: file.sats,
                vals: 1,
                data: r.data,
                srgb_values: false,
            },
            curve: Arc::new(ToneCurve::from_points(&points).expect("the inputs rise")),
        }
    };
    file.looks.into_iter().map(look).collect()
});

impl Look {
    fn is_for(&self, make: &str, model: &str) -> bool {
        self.make.eq_ignore_ascii_case(make) && self.model.eq_ignore_ascii_case(model)
    }
}

/// The look the edit puts on this raw; none on a rendered image or a
/// negative, or when the user has the named Camera Matching profile.
pub(crate) fn of(img: &CameraImage, s: &DevelopSettings) -> Option<&'static Look> {
    if img.rendered || s.negative.enabled || s.base_look_for(false) != BaseLook::Default {
        return None;
    }
    if let Some(name) = s.raw_look {
        return LOOKS.iter().find(|l| l.make.is_empty() && l.name == name);
    }
    let name = s.profile_name.as_deref().map(str::trim)?;
    LOOKS.iter().find(|l| {
        s.camera_profile.is_none()
            && l.is_for(&img.make, &img.model)
            && l.name.eq_ignore_ascii_case(name)
    })
}

/// The profiles we can stand in for on a camera's raws: the raw looks, and
/// its Camera Matching profiles if we measured them.
pub fn names(make: &str, model: &str) -> Vec<String> {
    let ours = |l: &&Look| l.make.is_empty() || l.is_for(make, model);
    LOOKS.iter().filter(ours).map(|l| l.name.clone()).collect()
}

/// What to tell the user about the edit's profile, when it isn't on this
/// computer and we have no match of our own ([`DevelopSettings::profile_note`]).
pub fn profile_note(img: &CameraImage, s: &DevelopSettings) -> Option<String> {
    // Our default look is our match of Adobe Standard (and its "v2").
    let standard = |n: &str| n.trim().to_lowercase().starts_with("adobe standard");
    if of(img, s).is_some() || s.profile_name.as_deref().is_some_and(standard) {
        return None;
    }
    s.profile_note()
}

/// Whether a photo with no camera profile takes our base look: a raw, not a
/// negative, whose own file doesn't bring a tone curve.
pub(crate) fn base_is_ours(img: &CameraImage, s: &DevelopSettings) -> bool {
    !img.rendered
        && !s.negative.enabled
        && s.base_look_for(false) == BaseLook::Default
        && crate::base_curve::embedded(img, s).is_none()
}

/// The hue, saturation and value table a raw goes through before its tone
/// curve: the camera profile's, or our own with our own base curve, then the
/// look's.
pub(crate) fn table<'a>(
    img: &CameraImage,
    s: &DevelopSettings,
    profile: Option<&'a Dcp>,
) -> Option<Cow<'a, HsvTable>> {
    let look = of(img, s);
    let first = match profile {
        Some(p) => p.look_table.as_ref(),
        None => base_is_ours(img, s).then(camera_colour::look),
    };
    match (first, look) {
        (Some(t), Some(l)) => Some(Cow::Owned(t.then(&l.table))),
        (Some(t), None) => Some(Cow::Borrowed(t)),
        (None, Some(l)) => Some(Cow::Owned(l.table.clone())),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_looks_read_and_are_the_ones_the_settings_name() {
        let raw: Vec<&str> = LOOKS
            .iter()
            .filter(|l| l.make.is_empty())
            .map(|l| l.name.as_str())
            .collect();
        for name in amb_presets::looks::RAW_LOOKS {
            assert!(raw.contains(&name), "{name}");
        }
        assert_eq!(raw.len(), amb_presets::looks::RAW_LOOKS.len());
        for l in LOOKS.iter() {
            assert_eq!(
                l.table.data.len(),
                l.table.hues * l.table.sats,
                "{}",
                l.name
            );
            assert!(l.curve.eval(0.0) == 0.0 && l.curve.eval(1.0) > 0.999);
            assert!((1..100).all(|i| {
                let x = i as f32 / 100.0;
                l.curve.eval(x) <= l.curve.eval(x + 0.01)
            }));
            // Every camera profile is for a camera we know.
            assert!(l.make.is_empty() || camera_colour::of(&l.make, &l.model).is_some());
        }
        assert!(names("Canon", "EOS R6").contains(&"Camera Faithful".to_string()));
        assert!(!names("Canon", "EOS 90D").contains(&"Camera Faithful".to_string()));
    }

    /// Smooth patches of the trial's raws: the colour under Adobe Standard
    /// before its curve, and what Lightroom made of it under each look.
    #[test]
    fn looks_take_lightrooms_colours() {
        for (name, scene, lightroom) in [
            (
                "Adobe Color",
                [0.0843, 0.0593, 0.0413],
                [0.1753, 0.1026, 0.056],
            ),
            (
                "Adobe Color",
                [0.0684, 0.0754, 0.1433],
                [0.1281, 0.1466, 0.3456],
            ),
            (
                "Adobe Landscape",
                [0.109, 0.0745, 0.0534],
                [0.2723, 0.1338, 0.069],
            ),
            (
                "Adobe Landscape",
                [0.1286, 0.1549, 0.2695],
                [0.2755, 0.3394, 0.6384],
            ),
            (
                "Adobe Neutral",
                [0.1058, 0.0718, 0.0517],
                [0.2346, 0.1514, 0.0979],
            ),
            (
                "Adobe Neutral",
                [0.0839, 0.0949, 0.1757],
                [0.1788, 0.2008, 0.3607],
            ),
            (
                "Adobe Portrait",
                [0.1045, 0.0512, 0.0767],
                [0.2306, 0.0842, 0.1538],
            ),
            (
                "Adobe Portrait",
                [0.0898, 0.1141, 0.0658],
                [0.19, 0.2603, 0.1211],
            ),
            (
                "Adobe Vivid",
                [0.145, 0.1762, 0.1019],
                [0.3454, 0.4602, 0.2065],
            ),
            (
                "Adobe Vivid",
                [0.0661, 0.0728, 0.1388],
                [0.1139, 0.1337, 0.3601],
            ),
            (
                "Camera Faithful",
                [0.1012, 0.0677, 0.0465],
                [0.2509, 0.1263, 0.0744],
            ),
        ] {
            let look = LOOKS
                .iter()
                .find(|l| l.name == name && (l.make.is_empty() || l.model == "EOS R6"))
                .expect(name);
            let mut c: [f32; 3] = scene;
            look.table.apply(&mut c);
            let got = look.curve.apply_rgb(c);
            for (g, want) in got.iter().zip(lightroom) {
                assert!((g - want).abs() < 0.06 * want + 0.004, "{name}: {got:?}");
            }
        }
    }

    #[test]
    fn two_tables_in_one_give_what_they_give_in_turn() {
        let base = camera_colour::look();
        let vivid = &LOOKS
            .iter()
            .find(|l| l.name == "Adobe Vivid")
            .unwrap()
            .table;
        let both = base.then(vivid);
        for scene in [
            [0.3, 0.1, 0.12],
            [0.2, 0.31, 0.05],
            [0.12, 0.2, 0.4],
            [0.2; 3],
        ] {
            let (mut a, mut b): ([f32; 3], [f32; 3]) = (scene, scene);
            both.apply(&mut a);
            base.apply(&mut b);
            vivid.apply(&mut b);
            let off = a
                .iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(off < 0.004, "{scene:?}: {a:?} for {b:?}");
        }
    }
}
