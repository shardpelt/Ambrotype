// SPDX-License-Identifier: GPL-3.0-or-later
//! AI Denoise: a raw, denoised by the AI model (`amb_engine::raw_denoise`,
//! run by `amb_ai::denoise`), written as a new linear DNG beside it, as
//! Lightroom's Denoise does: `<name>-Denoised.dng`. The photo's edit comes
//! along, with luminance noise reduction off (the noise is gone).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use amb_presets::Value;

/// Where the denoised copy of `photo` goes: `<name>-Denoised.dng` beside
/// it, or `-Denoised-2` … when that (or its sidecar) is taken.
pub(crate) fn default_output(photo: &Path) -> Option<PathBuf> {
    let dir = photo.parent().unwrap_or(Path::new("."));
    let stem = photo.file_stem()?.to_string_lossy();
    let photos = crate::output::photo_stems(dir).ok()?;
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}-Denoised.dng")),
            n => dir.join(format!("{stem}-Denoised-{n}.dng")),
        })
        .find(|p| {
            !p.exists()
                && !amb_engine::sidecar_path(p).exists()
                && p.file_stem()
                    .is_some_and(|s| !photos.contains(&s.to_ascii_lowercase()))
        })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Report {
    pub output: PathBuf,
    pub width: usize,
    pub height: usize,
    pub seconds: f64,
}

/// How much of the denoised photo by default (0–100), as Lightroom's
/// Denoise starts: the rest is the photo as it was, so fine texture stays.
pub const AMOUNT: f32 = 70.0;

/// Denoise `photo` into `output` (or [`default_output`]), `amount` (0–100)
/// of it. The app must have registered a denoiser
/// (`amb_ai::denoise::Denoiser`).
pub fn denoise(
    photo: &Path,
    output: Option<&Path>,
    amount: f32,
    progress: &dyn Fn(usize, usize),
) -> Result<Report, String> {
    amb_presets::ai_free::check()?;
    let start = std::time::Instant::now();
    let output = match output {
        Some(o) => crate::output::named_dng(&[photo], o)?,
        None => default_output(photo).ok_or("no name for the denoised photo")?,
    };
    // Read before the copy is written: an unreadable sidecar stops the job early.
    let text = crate::render::read_sidecar(photo)?;
    let img = amb_engine::raw_denoise::load(photo, amount / 100.0, progress)
        .map_err(|e| e.to_string())?;
    amb_export::dng::write_linear(&output, &img, None).map_err(|e| e.to_string())?;
    // The edit, without luminance noise reduction.
    if let Some(text) = text {
        let mut settings = amb_presets::Preset::parse_xmp(&text)
            .map(|p| p.settings)
            .unwrap_or_default();
        settings.insert("LuminanceSmoothing".into(), Value::Number(0.0));
        crop_on_copy(&mut settings, img.shot.sensor);
        let merged = amb_protocol::sidecar::merge(&text, &settings).map_err(|e| e.to_string())?;
        amb_protocol::sidecar::write_atomic(&amb_engine::sidecar_path(&output), &merged)
            .map_err(|e| e.to_string())?;
    }
    Ok(Report {
        output,
        width: img.width,
        height: img.height,
        seconds: start.elapsed().as_secs_f64(),
    })
}

/// The crop as the copy needs it: a raw's is measured on the camera's whole
/// sensor (`sensor`), and the copy holds only the photo.
fn crop_on_copy(settings: &mut BTreeMap<String, Value>, sensor: Option<(f64, f64)>) {
    if sensor.is_none() {
        return;
    }
    let (develop, _) = amb_engine::pipeline::DevelopSettings::from_settings(settings);
    if !develop.crop.enabled {
        return;
    }
    let c = develop.crop.on_photo(sensor);
    for (name, v) in [
        ("CropLeft", c.left),
        ("CropTop", c.top),
        ("CropRight", c.right),
        ("CropBottom", c.bottom),
    ] {
        settings.insert(name.into(), Value::Number(v.clamp(0.0, 1.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_on_a_photo_the_camera_cropped_stays_where_it_was() {
        let edit = BTreeMap::from([
            ("HasCrop".to_string(), Value::Text("True".into())),
            ("CropTop".to_string(), Value::Number(0.25)),
            ("CropBottom".to_string(), Value::Number(0.75)),
        ]);
        let (mut same, mut copy) = (edit.clone(), edit.clone());
        crop_on_copy(&mut same, None);
        assert_eq!(same, edit);
        crop_on_copy(&mut copy, Some((1.0, 1.2)));
        assert_eq!(copy["CropTop"], Value::Number(0.2));
        assert_eq!(copy["CropBottom"], Value::Number(0.8));
    }

    #[test]
    fn names_the_copy_after_the_photo_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("amb-denoise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("DSC_0001.NEF");
        assert_eq!(
            default_output(&photo).unwrap(),
            dir.join("DSC_0001-Denoised.dng")
        );
        std::fs::write(dir.join("DSC_0001-Denoised.dng"), b"").unwrap();
        assert_eq!(
            default_output(&photo).unwrap(),
            dir.join("DSC_0001-Denoised-2.dng")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_its_own_photo_as_the_output() {
        let dir = std::env::temp_dir().join(format!("amb-denoise-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a.dng");
        std::fs::write(&photo, b"original").unwrap();
        let dotted = dir.join(".").join("a.dng");
        for out in [&photo, &dotted, &dir.join("existing.dng")] {
            std::fs::write(dir.join("existing.dng"), b"keep").unwrap();
            let e = denoise(&photo, Some(out), 70.0, &|_, _| {}).unwrap_err();
            assert!(e.contains("a.dng") || e.contains("existing"), "{e}");
        }
        assert_eq!(std::fs::read(&photo).unwrap(), b"original");
        assert_eq!(std::fs::read(dir.join("existing.dng")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `b.dng` beside `b.NEF` would make a `b.xmp` that both read.
    #[test]
    fn a_photo_of_the_same_name_takes_the_name() {
        let dir = std::env::temp_dir().join(format!("amb-denoise-twin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a.NEF");
        for name in ["a.NEF", "b.NEF", "a-Denoised.NEF"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let e = denoise(&photo, Some(&dir.join("B.dng")), 70.0, &|_, _| {}).unwrap_err();
        assert!(e.contains("name of a photo"), "{e}");
        assert_eq!(
            default_output(&photo).unwrap(),
            dir.join("a-Denoised-2.dng")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
