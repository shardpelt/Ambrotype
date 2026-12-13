// SPDX-License-Identifier: GPL-3.0-or-later
//! Each camera's colour as Lightroom renders it, and the look it gives every
//! camera: our own numbers, fitted to its renders (`data/camera-colour.json`,
//! docs/lightroom-trial-plan.md, section 6, 13b).
//!
//! A listed camera brings its exposure, the two matrices that turn a
//! Temperature into its white, and the two forward matrices that turn its
//! balanced channels into colour. Other cameras get their forward matrices
//! from their own calibration ([`forward`]). The look, a hue, saturation and
//! value table like a camera profile's, goes to them all.

use crate::profile::HsvTable;
use amb_color::matrix::{D50_XYZ, Mat3, apply3, bradford, invert3_or_identity, mul3, xy_to_xyz};
use serde::Deserialize;
use std::sync::LazyLock;

const TABLE_JSON: &str = include_str!("../data/camera-colour.json");

/// The temperatures the table's matrix pairs are for: illuminant A and D65.
pub(crate) const ILLUMINANTS: [f64; 2] = [2856.0, 6504.0];

/// Illuminant A's chromaticity, and the temperature below which a
/// calibration illuminant counts as a lamp like it rather than daylight.
const ILLUMINANT_A: (f64, f64) = (0.44757, 0.40745);
const LAMP_BELOW: f64 = 3500.0;

#[derive(Deserialize)]
struct Table {
    look: Look,
    cameras: Vec<Camera>,
}

#[derive(Deserialize)]
struct Look {
    hues: usize,
    sats: usize,
    data: Vec<[f32; 3]>,
}

/// One camera's row, by rawler's clean names.
#[derive(Deserialize)]
pub(crate) struct Camera {
    make: String,
    model: String,
    /// How much brighter than ours Lightroom renders it, before the curve.
    pub stops: f32,
    /// XYZ to camera, for each of [`ILLUMINANTS`].
    pub color: [Mat3; 2],
    /// White-balanced camera to XYZ D50, likewise.
    pub forward: [Mat3; 2],
}

static TABLE: LazyLock<Table> =
    LazyLock::new(|| serde_json::from_str(TABLE_JSON).expect("our own file, read by a test"));

static LOOK: LazyLock<HsvTable> = LazyLock::new(|| HsvTable {
    hues: TABLE.look.hues,
    sats: TABLE.look.sats,
    vals: 1,
    data: TABLE.look.data.clone(),
    srgb_values: false,
});

/// The camera's row, by its make and model in any case.
pub(crate) fn of(make: &str, model: &str) -> Option<&'static Camera> {
    TABLE
        .cameras
        .iter()
        .find(|c| c.make.eq_ignore_ascii_case(make) && c.model.eq_ignore_ascii_case(model))
}

/// The camera's exposure in stops; 0 for one the table doesn't name.
pub(crate) fn stops(make: &str, model: &str) -> f32 {
    of(make, model).map_or(0.0, |c| c.stops)
}

/// The look that goes with our base curve.
pub(crate) fn look() -> &'static HsvTable {
    &LOOK
}

/// The chromaticity of daylight at a temperature (CIE's D series; 4000 to
/// 25000 K).
fn daylight_xy(temp: f64) -> (f64, f64) {
    let t = temp.clamp(4000.0, 25000.0);
    let [a, b, c, d] = if t <= 7000.0 {
        [-4.6070e9, 2.9678e6, 99.11, 0.244063]
    } else {
        [-2.0064e9, 1.9018e6, 247.48, 0.237040]
    };
    let x = a / t.powi(3) + b / t.powi(2) + c / t + d;
    (x, -3.0 * x * x + 2.870 * x - 0.275)
}

/// The forward matrix a calibration gives: white-balanced camera RGB to XYZ
/// D50, from its XYZ-to-camera matrix and its illuminant's temperature. The
/// white of the illuminant stays white, and other white balances scale the
/// camera's own channels, as Lightroom does.
pub(crate) fn forward(xyz_to_cam: &Mat3, illuminant: f64) -> Mat3 {
    let (x, y) = if illuminant < LAMP_BELOW {
        ILLUMINANT_A
    } else {
        daylight_xy(illuminant)
    };
    let white = xy_to_xyz(x, y);
    let n = apply3(xyz_to_cam, white);
    let to_xyz = mul3(&bradford(white, D50_XYZ), &invert3_or_identity(xyz_to_cam));
    to_xyz.map(|row| [row[0] * n[0], row[1] * n[1], row[2] * n[2]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{DevelopSettings, WhiteBalance};
    use crate::raw::CameraImage;

    #[test]
    fn the_table_reads_and_finds_its_cameras() {
        assert_eq!(TABLE.cameras.len(), 10, "every row parsed");
        assert!((stops("Pentax", "K-1") + 0.69).abs() < 1e-6);
        assert!((stops("OLYMPUS", "e-m1markii") - 0.65).abs() < 1e-6);
        assert_eq!(stops("Ambrotype", "Synthetic"), 0.0);
        assert!(TABLE.cameras.iter().all(|c| c.stops.abs() < 2.0));
        assert_eq!(look().data.len(), look().hues * look().sats);
    }

    #[test]
    fn daylight_is_where_cie_puts_it() {
        for (t, x, y) in [(5003.0, 0.3457, 0.3585), (6504.0, 0.3127, 0.3290)] {
            let d = daylight_xy(t);
            assert!((d.0 - x).abs() < 2e-4 && (d.1 - y).abs() < 2e-4, "{d:?}");
        }
    }

    #[test]
    fn balanced_channels_are_white() {
        let white = |m: &Mat3| {
            let w = apply3(m, [1.0; 3]);
            for (a, b) in w.iter().zip(D50_XYZ) {
                assert!((a - b).abs() < 1e-3, "{w:?}");
            }
        };
        for c in &TABLE.cameras {
            for (cm, fm) in c.color.iter().zip(&c.forward) {
                white(fm);
                assert!(amb_color::matrix::invert3(cm).is_some(), "{}", c.model);
            }
            white(&forward(&c.color[0], ILLUMINANTS[0]));
            white(&forward(&c.color[1], ILLUMINANTS[1]));
        }
        // Greys hardly change: the table's greys keep their value.
        let mut grey = [0.4f32; 3];
        look().apply(&mut grey);
        assert!(grey.iter().all(|v| (v - 0.4).abs() < 0.005), "{grey:?}");
    }

    /// A flat picture in one of the listed cameras' own channels.
    fn flat(make: &str, model: &str, neutral: [f64; 3], rgb: [f64; 3]) -> CameraImage {
        let c = of(make, model).expect("listed");
        CameraImage {
            width: 16,
            height: 16,
            rgb: rgb.map(|v| v as f32).repeat(256),
            xyz_to_cam: c.color[1],
            matrices: ILLUMINANTS.into_iter().zip(c.color).collect(),
            highlights_rebuilt: false,
            embedded_curve: None,
            as_shot_neutral: neutral,
            shrunk: 1.0,
            clip: [f32::INFINITY; 3],
            rendered: false,
            make: make.into(),
            model: model.into(),
            shot: Default::default(),
            metadata: Default::default(),
        }
    }

    /// Smooth patches of the trial's raws: the camera's values, and what
    /// Lightroom made of them (linear ProPhoto), at As Shot and far from it.
    #[test]
    fn raws_take_lightrooms_colours() {
        let (r6, om, mk4, k1) = (
            ("Canon", "EOS R6", [0.5538, 1.0, 0.6103]),
            ("Olympus", "E-M1MarkII", [0.8101, 1.0, 0.2618]),
            ("Canon", "EOS 5D Mark IV", [0.5039, 1.0, 0.6777]),
            ("Pentax", "K-1", [0.4655, 1.0, 0.6184]),
        );
        let wb = |t: f64, tint: f64| Some((t, tint));
        for ((make, model, neutral), white, camera, lightroom) in [
            (
                r6,
                None,
                [0.04242, 0.03943, 0.01682],
                [0.1297, 0.0733, 0.0336],
            ),
            (
                r6,
                None,
                [0.07534, 0.13264, 0.05179],
                [0.3044, 0.3449, 0.1448],
            ),
            (
                r6,
                wb(5500.0, -150.0),
                [0.09325, 0.16602, 0.10105],
                [0.2911, 0.4385, 0.1738],
            ),
            (
                om,
                wb(5500.0, 0.0),
                [0.0187, 0.02159, 0.00492],
                [0.0791, 0.0572, 0.0136],
            ),
            (
                mk4,
                wb(10000.0, 0.0),
                [0.09007, 0.07097, 0.04659],
                [0.5095, 0.1793, 0.0847],
            ),
            (
                mk4,
                wb(10000.0, 0.0),
                [0.08012, 0.24897, 0.19696],
                [0.4493, 0.5759, 0.456],
            ),
            (
                k1,
                wb(2500.0, 0.0),
                [0.06314, 0.15123, 0.10711],
                [0.1313, 0.1894, 0.5604],
            ),
        ] {
            let mut s = DevelopSettings::default();
            if let Some((temperature, tint)) = white {
                s.white_balance = WhiteBalance::Custom {
                    temperature,
                    tint: Some(tint),
                };
            }
            let out = crate::pipeline::render(&flat(make, model, neutral, camera), &s).rgb;
            let at = 3 * (8 * 16 + 8);
            for (i, want) in lightroom.into_iter().enumerate() {
                let got = out[at + i];
                assert!(
                    (got - want).abs() < 0.05 * want + 0.004,
                    "{model} {white:?} channel {i}: {got} for {want}"
                );
            }
        }
    }

    /// What Lightroom's catalogue shows for the trial's raws at As Shot.
    #[test]
    fn as_shot_reads_as_lightrooms() {
        for (make, model, neutral, kelvin) in [
            ("Olympus", "E-M1MarkII", [0.81013, 1.0, 0.26176], 3050.0),
            ("Sony", "ILCE-7M3", [0.4507, 1.0, 0.56889], 5050.0),
            ("Sony", "ILCE-6400", [0.38323, 1.0, 0.58447], 5700.0),
            ("Canon", "EOS 90D", [0.49207, 1.0, 0.72934], 6650.0),
        ] {
            let img = flat(make, model, neutral, [0.1; 3]);
            let (t, _) = crate::pipeline::as_shot_temp_tint(&img);
            assert!((t / kelvin - 1.0).abs() < 0.02, "{model}: {t} for {kelvin}");
        }
    }

    /// Grey in a raw whose channels are ProPhoto's, as Lightroom rendered it
    /// at five white balances: each channel scaled, the smallest gain 1. Most
    /// come within 2 %; blue at 2500 K, the end of the scale, is 3.7 % over.
    #[test]
    fn white_balance_scales_the_cameras_channels() {
        let mut img = flat("Canon", "EOS R6", [1.0; 3], [0.1; 3]);
        img.model = "Not listed".into();
        img.xyz_to_cam = invert3_or_identity(&amb_color::matrix::PROPHOTO_TO_XYZ_D50);
        img.matrices = vec![(5003.0, img.xyz_to_cam)];
        for (temp, tint, lightroom) in [
            (2500.0, 0.0, [0.999, 1.426, 3.863]),
            (4500.0, 0.0, [0.999, 1.061, 1.134]),
            (10000.0, 0.0, [1.873, 1.817, 0.997]),
            (5500.0, -100.0, [1.322, 1.865, 0.997]),
            (5500.0, 100.0, [1.374, 1.0, 1.482]),
        ] {
            let (x, y) = amb_color::temperature::temp_tint_to_xy(temp, tint);
            let m = img.to_prophoto(img.neutral_for(x, y));
            let got = apply3(&m, [1.0; 3]);
            for (g, l) in got.iter().zip(lightroom) {
                assert!((g / l - 1.0).abs() < 0.05, "{temp} {tint}: {got:?}");
            }
        }
    }
}
