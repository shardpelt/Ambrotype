// SPDX-License-Identifier: GPL-3.0-or-later
//! One photo with its sidecar to a file, for the editor and `amb` alike: the
//! edit read as the editor opens it, the lens profile, the camera profile
//! and Upright found as the editor finds them, then the full render and the
//! export. The editor's session keeps caches around the same helpers, so a
//! batch export and the open photo give the same pixels.

use std::collections::BTreeMap;
use std::path::Path;

use amb_engine::pipeline::DevelopSettings;
use amb_engine::raw::CameraImage;
use amb_engine::transform::Keystone;
use amb_lens::lcp::LcpLibrary;
use amb_lens::lensfun::LensfunDb;
use amb_presets::Value;
use amb_protocol::DevelopState;

/// Lens and camera profile sources, loaded once per run.
#[derive(Default)]
pub struct Sources {
    pub db: Option<LensfunDb>,
    pub lcp: Option<LcpLibrary>,
    /// The user's camera profiles (`.dcp`), read in place.
    pub dcp: amb_engine::profile::ProfileLibrary,
}

impl Sources {
    pub fn load_default() -> Sources {
        let lcp = LcpLibrary::scan_default();
        Sources {
            db: LensfunDb::load_default(),
            lcp: (!lcp.files.is_empty()).then_some(lcp),
            dcp: amb_engine::profile::ProfileLibrary::load_default(),
        }
    }
}

/// What an Upright mode does when the photo has too few lines.
pub const NO_UPRIGHT: Keystone = Keystone {
    alpha: 0.0,
    beta: 0.0,
    theta: 0.0,
    focal: 1.0,
};

/// A photo's edit as read from its sidecar: the develop state and the XMP
/// text it came from (`None`: no sidecar, a fresh edit).
pub struct Edit {
    pub state: DevelopState,
    pub xmp: Option<String>,
}

/// A photo's sidecar text (or its linked catalogue's). A sidecar that exists
/// but can't be read is an error naming it, never "no edit": the job would
/// otherwise hand out output made without the photo's edit.
pub(crate) fn read_sidecar(photo: &Path) -> Result<Option<String>, String> {
    amb_engine::sidecar_read(photo).map_err(|e| {
        format!(
            "{} (next to the photo) can't be read: {e}. Fix or move it, then try again.",
            amb_engine::sidecar_path(photo).display()
        )
    })
}

/// The settings of a photo's edit (empty without a sidecar or when it holds
/// none), with [`read_sidecar`]'s error for one that can't be read.
pub(crate) fn read_settings(photo: &Path) -> Result<BTreeMap<String, Value>, String> {
    Ok(read_sidecar(photo)?
        .and_then(|t| amb_presets::xmp::parse_crs(&t).ok())
        .unwrap_or_default())
}

/// Read the edit of `path` (a photo or a virtual copy) whose pixels are
/// `img`. An empty sidecar counts as none; a Lightroom catalogue opened in
/// place may know the photo instead.
pub fn read_edit(path: &Path, img: &CameraImage) -> Result<Edit, String> {
    let (state, xmp) = match read_sidecar(path)? {
        Some(text) => {
            let state = DevelopState::from_xmp_str(&text).map_err(|e| {
                format!(
                    "{} (next to the photo) isn't an XMP file Ambrotype can read: {e}. Move or rename it to open the photo without it.",
                    amb_engine::sidecar_path(path).display()
                )
            })?;
            (state, Some(text))
        }
        // No sidecar yet: a DNG, JPEG or TIFF may carry Lightroom's edits
        // inside (Lightroom keeps a DNG's edit in the file, not beside it);
        // metadata there that isn't readable is left alone.
        None => (img.rendered || is_dng(path))
            .then(|| std::fs::read(path).ok())
            .flatten()
            .and_then(|b| amb_presets::find_embedded_xmp(&b).map(str::to_string))
            .and_then(|text| Some((DevelopState::from_xmp_str(&text).ok()?, Some(text))))
            .unwrap_or_else(|| (DevelopState::new(), None)),
    };
    Ok(Edit { state, xmp })
}

fn is_dng(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
}

/// The lens profile for `img`'s shot under `develop`'s profile choice. The
/// camera's crop factor, when the file lacks it, is taken from the lensfun
/// database and kept on `img`.
pub fn lens_profile(
    img: &mut CameraImage,
    develop: &DevelopSettings,
    sources: &Sources,
) -> Option<amb_lens::Correction> {
    let shot = &mut img.shot;
    if shot.crop_factor.is_none() {
        shot.crop_factor = sources
            .db
            .as_ref()
            .and_then(|db| db.camera_crop(&shot.camera_make, &shot.camera_model));
    }
    let hint = amb_lens::ProfileHint {
        name: develop.lens.profile_name.clone(),
        filename: develop.lens.profile_filename.clone(),
    };
    amb_lens::resolve(shot, &hint, sources.lcp.as_ref(), sources.db.as_ref())
}

/// The camera profile called `name` for `img`'s camera (none for rendered
/// images).
pub fn camera_profile(
    img: &CameraImage,
    name: &str,
    sources: &Sources,
) -> Option<std::sync::Arc<amb_engine::profile::Dcp>> {
    (!img.rendered)
        .then(|| sources.dcp.find(&img.make, &img.model, name))
        .flatten()
}

/// The Upright correction `develop`'s mode finds in `img`, through its lens
/// corrections; `None` when the photo has too few lines.
pub fn solve_upright(img: &CameraImage, develop: &DevelopSettings) -> Option<Keystone> {
    let cal = &develop.calibration;
    amb_engine::upright::analyse(
        img,
        &develop.lens,
        &cal.lens,
        develop.transform.upright_mode,
        &cal.upright,
    )
}

/// `develop` with its lens profile, camera profile and Upright found for
/// `img`, without a cache. For settings built in other ways than from a
/// settings map (a base look, a calibration file).
pub fn resolve(img: &mut CameraImage, develop: &mut DevelopSettings, sources: &Sources) {
    if develop.lens.profile_enable || develop.lens.auto_ca {
        develop.lens.profile = lens_profile(img, develop, sources);
    }
    if let Some(name) = develop.profile_name.clone() {
        develop.camera_profile = camera_profile(img, &name, sources);
    }
    if develop.transform.upright_mode.is_solved() {
        // Too few lines stays uncorrected.
        develop.transform.upright = Some(solve_upright(img, develop).unwrap_or(NO_UPRIGHT));
    }
}

/// The develop settings for `settings` on `img`, with the lens profile,
/// camera profile and Upright found: what the editor renders.
pub fn develop(
    img: &mut CameraImage,
    settings: &BTreeMap<String, Value>,
    sources: &Sources,
) -> DevelopSettings {
    let (mut develop, _) = DevelopSettings::from_settings(settings);
    resolve(img, &mut develop, sources);
    develop
}

/// `img` developed at full size for `export`: the whole edit (on the GPU
/// when there is one), or, for a flat master (`export.master`), the edit up
/// to the end of stage 2 ([`amb_engine::pipeline::render_master`]). A master
/// is made on the CPU: the GPU's plan has no stop point there yet.
pub fn developed(
    img: &CameraImage,
    develop: &DevelopSettings,
    export: &amb_export::ExportSettings,
) -> amb_engine::buffer::Image {
    if export.master.is_some() {
        return amb_engine::pipeline::render_master(img, develop);
    }
    amb_gpu::full::render(amb_gpu::full::shared(), img, develop).0
}

#[derive(Debug, Clone, Default)]
pub struct PhotoOptions {
    /// Put the photo's rating, keywords, label, title, caption, creator,
    /// copyright and place in the file's metadata.
    pub include_tags: bool,
}

/// The tags of the file from a photo's info.
pub fn tags(info: &amb_protocol::sidecar::PhotoInfo) -> amb_export::exif::Tags {
    amb_export::exif::Tags {
        rating: info.rating,
        keywords: info.keywords.clone(),
        label: info.label.clone(),
        title: info.title.clone(),
        caption: info.caption.clone(),
        creator: info.creator.clone(),
        copyright: info.copyright.clone(),
        place: info.place(),
    }
}

/// Render `photo` (or a virtual copy) with its own edit into `out`.
pub fn photo(
    photo: &Path,
    out: &Path,
    export: &amb_export::ExportSettings,
    sources: &Sources,
    o: &PhotoOptions,
) -> Result<amb_export::ExportReport, String> {
    let source = amb_engine::source_path(photo);
    let mut img =
        amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let edit = read_edit(photo, &img)?;
    let mut export = export.clone();
    if o.include_tags {
        let info = (edit.xmp.as_deref())
            .map(amb_protocol::sidecar::read_info)
            .unwrap_or_default();
        export.tags = tags(&info);
    }
    let develop = develop(&mut img, edit.state.settings(), sources);
    let developed = developed(&img, &develop, &export);
    amb_export::export(&developed, &img.metadata, &export, out)
        .map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(path: &Path) -> image::RgbImage {
        image::open(path).unwrap().to_rgb8()
    }

    #[test]
    fn an_unreadable_sidecar_is_an_error_in_every_reader() {
        let dir = std::env::temp_dir().join(format!("amb-ops-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("edges.dng");
        let img = amb_testkit::patterns::generate("edges").unwrap();
        amb_testkit::dng::write(&raw, &img, &Default::default()).unwrap();
        std::fs::write(amb_engine::sidecar_path(&raw), [0xff, 0xfe]).unwrap(); // not UTF-8
        let cam = amb_engine::raw::load(&raw).unwrap();
        let err = |r: Result<(), String>| r.unwrap_err();
        assert!(err(read_edit(&raw, &cam).map(|_| ())).contains("can't be read"));
        assert!(err(crate::dust::find_file(&raw).map(|_| ())).contains("can't be read"));
        assert!(err(crate::negative::analyze_file(&raw).map(|_| ())).contains("can't be read"));
        let refused = crate::denoise::denoise(&raw, None, 50.0, &|_, _| {});
        assert!(err(refused.map(|_| ())).contains("can't be read"));
        assert!(!dir.join("edges-denoised.dng").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_photos_sidecar_changes_its_render() {
        let dir = std::env::temp_dir().join(format!("amb-ops-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("edges.dng");
        let img = amb_testkit::patterns::generate("edges").unwrap();
        amb_testkit::dng::write(&raw, &img, &Default::default()).unwrap();
        let export = amb_export::ExportSettings::new(amb_export::Format::Png);
        let sources = Sources::default();
        let o = PhotoOptions::default();
        let plain = dir.join("plain.png");
        photo(&raw, &plain, &export, &sources, &o).unwrap();

        let mut state = DevelopState::new();
        for (name, value) in [("Exposure2012", 1.0), ("PerspectiveUpright", 1.0)] {
            state
                .execute(&amb_protocol::Command::SetParam {
                    name: name.into(),
                    value: serde_json::json!(value),
                })
                .unwrap();
        }
        state.save(&amb_engine::sidecar_path(&raw)).unwrap();
        let edited = dir.join("edited.png");
        photo(&raw, &edited, &export, &sources, &o).unwrap();

        let (a, b) = (decoded(&plain), decoded(&edited));
        assert_eq!(a.dimensions(), b.dimensions());
        assert_ne!(a.as_raw(), b.as_raw());
        let mean = |i: &image::RgbImage| {
            i.as_raw().iter().map(|&v| f64::from(v)).sum::<f64>() / i.as_raw().len() as f64
        };
        assert!(mean(&b) > mean(&a), "Exposure +1 brightens");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dngs_own_edit_is_read_without_a_sidecar() {
        // Lightroom keeps a DNG's edit inside the file (the trial kit's
        // synthetic DNGs too), so it must open with that edit.
        let dir = std::env::temp_dir().join(format!("amb-ops-dng-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("ramp.dng");
        let settings = BTreeMap::from([("Exposure2012".to_string(), Value::Number(1.0))]);
        let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
        let img = amb_testkit::patterns::generate("ramp").unwrap();
        let opts = amb_testkit::dng::DngOptions {
            xmp: Some(&xmp),
            ..Default::default()
        };
        amb_testkit::dng::write(&raw, &img, &opts).unwrap();
        let loaded = amb_engine::raw::load(&raw).unwrap();
        let edit = read_edit(&raw, &loaded).unwrap();
        let exposure = edit
            .state
            .settings()
            .get("Exposure2012")
            .and_then(|v| v.as_f64());
        assert_eq!(exposure, Some(1.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
