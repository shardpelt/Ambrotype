// SPDX-License-Identifier: GPL-3.0-or-later
//! Flat-field profiles made from a shot of the bare light source: the photo
//! is decoded to sensor-linear light and the grid of gains measured on it
//! ([`amb_engine::flat_field`]). Saved by name with
//! [`amb_library::flat_fields`]; a photo uses one through `amb:FlatField`.

use std::path::Path;

use amb_engine::flat_field::FlatField;
use amb_library::flat_fields::{self, SavedFlatField};

/// The profile of the light in `shot`, a photo of the bare light source
/// (no film in the way). Refused, with what to do, when the shot is too dark
/// or clipped.
pub fn make(shot: &Path) -> Result<FlatField, String> {
    let source = amb_engine::source_path(shot);
    let img = amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    FlatField::from_image(&img.rgb, img.width, img.height)
        .map_err(|e| format!("{}: {e}", shot.display()))
}

/// [`make`], then saved as `name` in `dir`.
pub fn make_and_save(shot: &Path, name: &str, dir: &Path) -> Result<SavedFlatField, String> {
    let field = make(shot)?;
    flat_fields::save(dir, name, &field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_testkit::dng::{DngOptions, LinearImage, write};

    fn bare_light(path: &Path, level: f64) {
        let (w, h) = (96u32, 64u32);
        let mut img = LinearImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (
                    (x as f64 + 0.5) / w as f64 - 0.5,
                    (y as f64 + 0.5) / h as f64 - 0.5,
                );
                let fall = 1.0 - 1.0 * (dx * dx + dy * dy);
                img.set(x, y, [level * fall, level * fall, level * fall]);
            }
        }
        write(path, &img, &DngOptions::default()).expect("writes the test raw");
    }

    #[test]
    fn a_bare_light_gives_gains_that_grow_towards_the_corners() {
        let dir = std::env::temp_dir().join(format!("amb-ops-flat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let shot = dir.join("light.dng");
        bare_light(&shot, 0.6);
        let field = make(&shot).expect("a good shot");
        let centre = field.gain_at(0.5, 0.5);
        let corner = field.gain_at(0.0, 0.0);
        assert!(centre.iter().all(|&g| (g - 1.0).abs() < 0.02), "{centre:?}");
        assert!(corner.iter().all(|&g| g > 1.15), "{corner:?}");
        let saved = make_and_save(&shot, "Light Panel", &dir.join("saved")).expect("saves");
        assert_eq!(saved.name, "light-panel");
        assert_eq!(
            amb_engine::flat_field::load(&saved.path)
                .expect("loads")
                .width,
            field.width
        );

        // A shot that is too dark is refused in words.
        let dark = dir.join("dark.dng");
        bare_light(&dark, 0.02);
        let e = make(&dark).unwrap_err();
        assert!(e.contains("too dark"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
