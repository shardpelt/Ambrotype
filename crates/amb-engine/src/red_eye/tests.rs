// SPDX-License-Identifier: GPL-3.0-or-later
//! Red and pet eyes on the synthetic `eyes` target.

use amb_presets::red_eye::{DEFAULT_CATCHLIGHT, ENABLE_TAG, RED_EYE_TAG, new_eye};

use super::*;
use crate::pipeline::{self, DevelopSettings};
use crate::raw::CameraImage;

/// The target's eyes ([`amb_testkit::patterns::eyes`]): centres and pupil
/// radius in pixels; red pupils at y 300, a pet's at 700.
const RED_EYE: (f64, f64) = (500.0, 300.0);
const PET_EYE: (f64, f64) = (500.0, 700.0);
const RADIUS: f64 = 22.0;

fn photo() -> CameraImage {
    let t = amb_testkit::patterns::eyes();
    let (w, h) = (t.width as usize, t.height as usize);
    crate::pipeline::tests::camera(w, h, |x, y| {
        let i = (y * w + x) * 3;
        [t.data[i], t.data[i + 1], t.data[i + 2]]
    })
}

fn eye_at(at: (f64, f64), pet: bool) -> Eye {
    Eye {
        centre: ((at.0 + 0.5) / 1600.0, (at.1 + 0.5) / 1000.0),
        size: (RADIUS / 1600.0, RADIUS / 1000.0),
        pet,
        pupil_size: 0.5,
        darken: 0.5,
        catchlight: pet,
        catchlight_at: DEFAULT_CATCHLIGHT,
    }
}

fn settings(eyes: &[Eye]) -> BTreeMap<String, Value> {
    let items = eyes.iter().map(|e| Value::Text(new_eye(e))).collect();
    BTreeMap::from([(RED_EYE_TAG.to_string(), Value::Seq(items))])
}

/// The light of the target with `s` applied.
fn light(img: &CameraImage, s: &BTreeMap<String, Value>) -> Image {
    pipeline::render_master(img, &DevelopSettings::from_settings(s).0)
}

/// The share of red in a pixel's light: 1/3 is neutral.
fn red_share(c: [f32; 3]) -> f32 {
    shares(c)[0]
}

#[test]
fn a_red_pupil_goes_dark_and_neutral_and_the_rest_stays() {
    let img = photo();
    let before = light(&img, &BTreeMap::new());
    let after = light(&img, &settings(&[eye_at(RED_EYE, false)]));
    let (x, y) = (RED_EYE.0 as usize, RED_EYE.1 as usize);
    assert!(red_share(before.get(x, y)) > 0.6, "{:?}", before.get(x, y));
    for (dx, dy) in [(0, 0), (12, 0), (0, 15), (19, 0)] {
        let c = after.get(x + dx, y + dy);
        assert!((red_share(c) - 1.0 / 3.0).abs() < 0.01, "{dx},{dy}: {c:?}");
        assert!(luminance(c) < 0.03, "{dx},{dy}: {c:?}");
    }
    // The catchlight, the iris, the white and the skin are as they were, and
    // so is the other eye.
    for (dx, dy) in [(-10, -10), (33, 0), (0, 40), (70, 0), (200, 0), (600, 0)] {
        let at = ((x as i32 + dx) as usize, (y as i32 + dy) as usize);
        assert_eq!(after.get(at.0, at.1), before.get(at.0, at.1), "{dx},{dy}");
    }
}

#[test]
fn a_rim_the_size_missed_loses_its_red_too() {
    let img = photo();
    let mut eye = eye_at(RED_EYE, false);
    // Lightroom's own size for this eye: a little inside the pupil.
    eye.size = (0.012908, 0.0196);
    let after = light(&img, &settings(&[eye]));
    let c = after.get(RED_EYE.0 as usize + 21, RED_EYE.1 as usize);
    assert!(red_share(c) < 0.4, "{c:?}");
}

#[test]
fn a_pet_eye_goes_dark_with_a_catchlight() {
    let img = photo();
    let before = light(&img, &BTreeMap::new());
    let eye = eye_at(PET_EYE, true);
    let after = light(&img, &settings(&[eye]));
    let (x, y) = (PET_EYE.0 as usize, PET_EYE.1 as usize);
    assert!(luminance(before.get(x, y)) > 0.6);
    for (dx, dy) in [(-6, 4), (-12, 0), (0, 18), (-10, -10)] {
        let c = after.get((x as i32 + dx) as usize, (y as i32 + dy) as usize);
        assert!(luminance(c) < 0.04, "{dx},{dy}: {c:?}");
    }
    // The catchlight is where Lightroom's fields say.
    let spot = (
        x + ((DEFAULT_CATCHLIGHT.0 - 0.5) * 2.0 * RADIUS) as usize,
        y - ((0.5 - DEFAULT_CATCHLIGHT.1) * 2.0 * RADIUS) as usize,
    );
    assert!(luminance(after.get(spot.0, spot.1)) > 0.7);
    let dark = Eye {
        catchlight: false,
        ..eye
    };
    let plain = light(&img, &settings(&[dark]));
    assert!(luminance(plain.get(spot.0, spot.1)) < 0.04);
    assert_eq!(
        after.get(x + 33, y),
        before.get(x + 33, y),
        "the iris stays"
    );
}

#[test]
fn the_sliders_and_the_switch_do_what_they_say() {
    let img = photo();
    let (x, y) = (RED_EYE.0 as usize, RED_EYE.1 as usize);
    let with = |pupil_size: f64, darken: f64| {
        let eye = Eye {
            pupil_size,
            darken,
            ..eye_at(RED_EYE, false)
        };
        light(&img, &settings(&[eye]))
    };
    let level = |i: &Image, dx: usize| luminance(i.get(x + dx, y));
    let (soft, mid, full) = (with(0.5, 0.0), with(0.5, 0.5), with(0.5, 1.0));
    assert!(level(&soft, 0) > level(&mid, 0) && level(&mid, 0) > level(&full, 0));
    // A larger pupil darkens the iris round it, a smaller one stops short.
    let (small, large) = (with(0.0, 0.5), with(1.0, 0.5));
    assert!(level(&large, 28) < level(&mid, 28) * 0.5);
    assert!(
        red_share(small.get(x + 19, y)) > 0.6,
        "{:?}",
        small.get(x + 19, y)
    );

    let mut off = settings(&[eye_at(RED_EYE, false)]);
    off.insert(ENABLE_TAG.into(), Value::Text("False".into()));
    let plain = light(&img, &BTreeMap::new());
    assert_eq!(light(&img, &off).get(x, y), plain.get(x, y));
}

#[test]
fn a_region_matches_the_full_render() {
    let img = photo();
    let s =
        DevelopSettings::from_settings(&settings(&[eye_at(RED_EYE, false), eye_at(PET_EYE, true)]))
            .0;
    let full = pipeline::render_master(&img, &s);
    // Windows that cut through each eye.
    for (x, y) in [(495, 250), (480, 702)] {
        let window = crate::buffer::Rect {
            x,
            y,
            width: 60,
            height: 40,
        };
        let part = pipeline::scene_region(&img, &s, window, &Default::default());
        for (i, (dx, dy)) in [(0, 0), (6, 30), (20, 10), (50, 20)]
            .into_iter()
            .enumerate()
        {
            let (a, b) = (part.get(dx, dy), full.get(x + dx, y + dy));
            assert!(
                (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5),
                "{i}: {a:?} {b:?}"
            );
        }
    }
}

#[test]
fn the_pupil_under_the_pointer_is_found() {
    let img = photo();
    let s = DevelopSettings::default();
    let near = |p: Pupil, at: (f64, f64)| {
        assert!((p.centre.0 * 1600.0 - 0.5 - at.0).abs() < 1.5, "{p:?}");
        assert!((p.centre.1 * 1000.0 - 0.5 - at.1).abs() < 1.5, "{p:?}");
        assert!((p.size.0 * 1600.0 - RADIUS).abs() < 1.5, "{p:?}");
        assert!((p.size.1 * 1000.0 - RADIUS).abs() < 1.5, "{p:?}");
    };
    // The middle, off to a side, and on the catchlight.
    for (dx, dy) in [(0.0, 0.0), (14.0, -3.0), (-10.0, -10.0)] {
        for (at, pet) in [(RED_EYE, false), (PET_EYE, true)] {
            let point = ((at.0 + dx) / 1600.0, (at.1 + dy) / 1000.0);
            let p = find(&img, &s, point, 0.03, pet)
                .unwrap_or_else(|| panic!("no pupil at {dx},{dy} (pet {pet})"));
            near(p, at);
        }
    }
    // Skin, and the wrong kind of eye, hold none.
    assert_eq!(find(&img, &s, (0.5, 0.05), 0.03, false), None);
    assert_eq!(find(&img, &s, (0.5, 0.05), 0.03, true), None);
    let pet = (PET_EYE.0 / 1600.0, PET_EYE.1 / 1000.0);
    assert_eq!(find(&img, &s, pet, 0.03, false), None);
}

#[test]
fn a_pupil_is_found_and_fixed_through_a_crop_and_in_black_and_white() {
    let img = photo();
    let mut s = BTreeMap::new();
    for (k, v) in [
        ("HasCrop", "True"),
        ("CropLeft", "0.2"),
        ("CropTop", "0.15"),
        ("CropRight", "0.5"),
        ("CropBottom", "0.5"),
        ("CropAngle", "3"),
        ("ConvertToGrayscale", "True"),
    ] {
        s.insert(k.to_string(), Value::Text(v.into()));
    }
    let develop = DevelopSettings::from_settings(&s).0;
    let p = find(&img, &develop, (0.3125, 0.3), 0.03, false).expect("a pupil");
    assert!((p.centre.0 * 1600.0 - RED_EYE.0).abs() < 2.0, "{p:?}");
    assert!((p.centre.1 * 1000.0 - RED_EYE.1).abs() < 2.0, "{p:?}");
    let eye = Eye {
        centre: p.centre,
        size: p.size,
        ..eye_at(RED_EYE, false)
    };
    let mut fixed = settings(&[eye]);
    fixed.extend(s);
    let out = light(&img, &fixed);
    let reds = |i: &Image| {
        i.rgb
            .chunks_exact(3)
            .filter(|c| redness([c[0], c[1], c[2]]) > 0.5)
            .count()
    };
    assert_eq!(reds(&out), 0);
}

#[test]
fn eyes_off_the_photo_or_past_the_cap_do_no_harm() {
    let mut img = Image::from_fn(40, 30, |_, _| [0.5, 0.1, 0.05]);
    let before = img.rgb.clone();
    let mut eye = eye_at(RED_EYE, false);
    eye.centre = (4.0, -3.0);
    let tile = Tile::of(&img);
    let eyes = RedEyes { eyes: vec![eye] };
    apply_in(&mut img, &eyes, (40, 30), None, &tile);
    assert_eq!(img.rgb, before);
    let many = settings(&vec![eye; MAX_RED_EYES + 5]);
    assert_eq!(RedEyes::from_settings(&many).eyes.len(), MAX_RED_EYES);
}
