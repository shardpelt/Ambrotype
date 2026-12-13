// SPDX-License-Identifier: GPL-3.0-or-later
//! Red eye: from a point on an eye to the correction to add, for `amb
//! red-eye` and the editor's Red eye tool. The pupil is found by its colour
//! and shape ([`amb_engine::red_eye::find`], no AI model); the correction is
//! an `add_red_eye` command, so it undoes and is kept as Lightroom keeps it.

use std::path::Path;

use serde::Deserialize;

use amb_engine::pipeline::DevelopSettings;
use amb_engine::raw::CameraImage;
use amb_engine::red_eye::{MAX_REACH, Pupil, find};
use amb_presets::red_eye::Eye;
use amb_protocol::Command;

use crate::render::{Sources, develop};

/// How far from the point a pupil is looked for when no radius is given (a
/// fraction of the photo's width).
const REACH: f64 = 0.03;

/// Where an eye is, and how to correct it.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Options {
    /// A point on the eye (fractions of the uncropped photo as stored).
    pub at: [f64; 2],
    /// About how large the pupil is (a fraction of the photo's width): it is
    /// looked for within this of `at`, and taken as given when none is found.
    pub radius: Option<f64>,
    pub pet: bool,
    /// The two sliders, 0-100.
    pub pupil_size: f64,
    pub darken: f64,
    /// Draw a catchlight in a pet's eye.
    pub catchlight: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            at: [0.5; 2],
            radius: None,
            pet: false,
            pupil_size: 50.0,
            darken: 50.0,
            catchlight: true,
        }
    }
}

/// What was at the point.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// A pupil: the command that corrects it.
    Pupil(Command),
    /// No pupil, so the circle given.
    AsGiven(Command),
    /// An eye already corrected, by its position in the list.
    Already(usize),
    Nothing,
}

impl Found {
    pub fn command(&self) -> Option<&Command> {
        match self {
            Found::Pupil(c) | Found::AsGiven(c) => Some(c),
            Found::Already(_) | Found::Nothing => None,
        }
    }
}

/// The correction for the eye at `o.at` on `img`, whose edit is `develop`
/// (resolved for the photo) and corrects `eyes` already.
pub fn find_image(
    img: &CameraImage,
    develop: &DevelopSettings,
    eyes: &[Eye],
    o: &Options,
) -> Found {
    let covers = |p: (f64, f64)| {
        eyes.iter().position(|e| {
            ((p.0 - e.centre.0) / e.size.0).hypot((p.1 - e.centre.1) / e.size.1) <= 1.0
        })
    };
    let at = (o.at[0], o.at[1]);
    if let Some(i) = covers(at) {
        return Found::Already(i);
    }
    let command = |p: Pupil| Command::AddRedEye {
        at: [p.centre.0, p.centre.1],
        size: [p.size.0, p.size.1],
        pet: o.pet,
        pupil_size: o.pupil_size,
        darken: o.darken,
        catchlight: o.catchlight,
    };
    let given = o.radius.filter(|r| *r > 0.0);
    // A given circle is about the pupil: look a little past it.
    let reach = given.map_or(REACH, |r| (1.5 * r).min(MAX_REACH));
    if let Some(p) = find(img, develop, at, reach, o.pet) {
        return match covers(p.centre) {
            Some(i) => Found::Already(i),
            None => Found::Pupil(command(p)),
        };
    }
    match given {
        Some(r) => Found::AsGiven(command(Pupil {
            centre: at,
            size: (r, r * img.width as f64 / img.height.max(1) as f64),
        })),
        None => Found::Nothing,
    }
}

/// [`find_image`] for each of `points` on a photo and its edit, one after
/// another, so two points on one eye give one correction.
pub fn find_file(photo: &Path, points: &[Options]) -> Result<Vec<Found>, String> {
    let source = amb_engine::source_path(photo);
    let mut img =
        amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let edit = crate::render::read_edit(photo)?;
    let settings = edit.state.settings();
    let develop = develop(&mut img, settings, &Sources::load_default());
    let mut eyes = known(settings);
    Ok(points
        .iter()
        .map(|o| {
            let found = find_image(&img, &develop, &eyes, o);
            if let Some(Command::AddRedEye { at, size, pet, .. }) = found.command() {
                eyes.push(Eye {
                    centre: (at[0], at[1]),
                    size: (size[0], size[1]),
                    pet: *pet,
                    pupil_size: 0.5,
                    darken: 0.5,
                    catchlight: false,
                    catchlight_at: (0.5, 0.5),
                });
            }
            found
        })
        .collect())
}

/// The eyes an edit corrects, in the list's order, an unreadable one as an
/// eye that covers nothing.
pub fn known(settings: &std::collections::BTreeMap<String, amb_presets::Value>) -> Vec<Eye> {
    let none = Eye {
        centre: (f64::INFINITY, f64::INFINITY),
        size: (1.0, 1.0),
        pet: false,
        pupil_size: 0.0,
        darken: 0.0,
        catchlight: false,
        catchlight_at: (0.0, 0.0),
    };
    (amb_presets::red_eye::entries(settings).iter())
        .map(|v| amb_presets::red_eye::read(v).unwrap_or(none))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_protocol::DevelopState;

    fn target(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("amb-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("eyes.dng");
        let img = amb_testkit::patterns::generate("eyes").unwrap();
        amb_testkit::dng::write(&raw, &img, &Default::default()).unwrap();
        (dir, raw)
    }

    fn at(x: f64, y: f64, pet: bool) -> Options {
        Options {
            at: [x / 1600.0, y / 1000.0],
            pet,
            ..Default::default()
        }
    }

    #[test]
    fn eyes_are_found_once_fixed_and_survive_the_sidecar() {
        let (dir, raw) = target("red-eye");
        let points = [
            at(505.0, 303.0, false),
            at(495.0, 300.0, false),
            at(1104.0, 702.0, true),
            at(800.0, 500.0, false),
        ];
        let found = find_file(&raw, &points).unwrap();
        assert!(matches!(found[0], Found::Pupil(_)), "{found:?}");
        assert_eq!(found[1], Found::Already(0));
        assert!(matches!(found[2], Found::Pupil(_)), "{found:?}");
        assert_eq!(found[3], Found::Nothing);

        let export = amb_export::ExportSettings::new(amb_export::Format::Png);
        let (sources, o) = (Sources::default(), Default::default());
        let png = |name: &str| {
            let out = dir.join(name);
            crate::render::photo(&raw, &out, &export, &sources, &o).unwrap();
            image::open(&out).unwrap().to_rgb8()
        };
        let before = png("before.png");
        let mut state = DevelopState::new();
        let commands: Vec<Command> = found.iter().filter_map(Found::command).cloned().collect();
        state.execute_grouped("Red eye", &commands).unwrap();
        let sidecar = amb_engine::sidecar_path(&raw);
        state.save(&sidecar).unwrap();
        let after = png("after.png");
        let (red, pet) = ((508, 300), (1108, 704));
        assert!(before.get_pixel(red.0, red.1).0[0] > 100);
        assert!(before.get_pixel(pet.0, pet.1).0[1] > 180);
        for p in [red, pet] {
            let [r, g, b] = after.get_pixel(p.0, p.1).0;
            assert!(r.max(g).max(b) < 60, "{p:?}: {r} {g} {b}");
            assert!(r.abs_diff(g) < 6 && r.abs_diff(b) < 6, "{p:?}: {r} {g} {b}");
        }
        // Read back from the sidecar, the eyes are as they were.
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert!(text.contains("adaptivePupilColor = 1"), "{text}");
        let again = DevelopState::from_xmp_str(&text).unwrap();
        assert_eq!(known(again.settings()), known(state.settings()));
        // A second run finds them corrected.
        let second = find_file(&raw, &points).unwrap();
        assert_eq!(second[0], Found::Already(0));
        assert_eq!(second[2], Found::Already(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_circle_drawn_where_no_pupil_is_is_taken_as_given() {
        let (dir, raw) = target("red-eye-given");
        let o = Options {
            radius: Some(0.01),
            ..at(800.0, 500.0, false)
        };
        let found = find_file(&raw, &[o]).unwrap();
        let Found::AsGiven(Command::AddRedEye { at, size, .. }) = &found[0] else {
            panic!("{found:?}");
        };
        assert_eq!(*at, [0.5, 0.5]);
        assert!((size[0] - 0.01).abs() < 1e-9 && (size[1] - 0.016).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
