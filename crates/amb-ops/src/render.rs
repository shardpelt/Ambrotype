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
/// otherwise hand out output made without the photo's edit. So is a linked
/// catalogue that may have the edit.
pub(crate) fn read_sidecar(photo: &Path) -> Result<Option<String>, String> {
    amb_engine::sidecar_read(photo)
        .map_err(|e| amb_presets::linked::unknown(&e).unwrap_or_else(|| unread(photo, &e)))
}

fn unread(photo: &Path, e: &std::io::Error) -> String {
    format!(
        "{} (next to the photo) can't be read: {e}. Fix or move it, then try again.",
        amb_engine::sidecar_path(photo).display()
    )
}

/// The settings of a photo's edit (empty without a sidecar or when it holds
/// none), with [`read_sidecar`]'s error for one that can't be read.
pub(crate) fn read_settings(photo: &Path) -> Result<BTreeMap<String, Value>, String> {
    Ok(read_sidecar(photo)?
        .and_then(|t| amb_presets::xmp::parse_crs(&t).ok())
        .unwrap_or_default())
}

/// Read the edit of `path` (a photo or a virtual copy). An empty sidecar
/// counts as none; a Lightroom catalogue opened in place may know the photo
/// instead.
pub fn read_edit(path: &Path) -> Result<Edit, String> {
    edit_of(path, read_sidecar(path)?)
}

/// [`read_edit`] to show the photo: while a linked catalogue that may have
/// its edit can't be read, the photo opens as if it had none there, and the
/// answer says so (`true`). Saving is what gives the error then.
pub fn read_edit_to_show(path: &Path) -> Result<(Edit, bool), String> {
    let (text, unknown) = match amb_engine::sidecar_read(path) {
        Ok(text) => (text, false),
        Err(e) if amb_presets::linked::unknown(&e).is_some() => (None, true),
        Err(e) => return Err(unread(path, &e)),
    };
    Ok((edit_of(path, text)?, unknown))
}

/// The edit of `path` in `sidecar`, its sidecar's text, or without one the
/// edit it keeps inside its own file.
fn edit_of(path: &Path, sidecar: Option<String>) -> Result<Edit, String> {
    let (state, xmp) = match sidecar {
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
        // metadata there that isn't readable is left alone. Found the way a
        // change to the edit finds it (`amb_library::edit`).
        None => {
            DevelopState::inside_or_new(amb_library::edit::inside(path).map_err(|e| e.to_string())?)
        }
    };
    Ok(Edit { state, xmp })
}

/// The lens profile for `img`'s shot under `develop`'s profile choice. The
/// camera's crop factor, when the file lacks it, is taken from the lensfun
/// database and kept on `img`.
pub fn lens_profile(
    img: &mut CameraImage,
    develop: &DevelopSettings,
    sources: &Sources,
) -> Option<amb_lens::Correction> {
    fill_crop_factor(img, sources);
    let hint = amb_lens::ProfileHint {
        name: develop.lens.profile_name.clone(),
        filename: develop.lens.profile_filename.clone(),
    };
    amb_lens::resolve(&img.shot, &hint, sources.lcp.as_ref(), sources.db.as_ref())
}

/// Takes the camera's crop factor, when the file lacks it, from the lensfun
/// database and keeps it on `img`. The lens profile needs it, and so do
/// Upright and the Transform sliders, whose keystone follows the focal length.
pub fn fill_crop_factor(img: &mut CameraImage, sources: &Sources) {
    let shot = &mut img.shot;
    if shot.crop_factor.is_none() {
        shot.crop_factor = sources
            .db
            .as_ref()
            .and_then(|db| db.camera_crop(&shot.camera_make, &shot.camera_model));
    }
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
    if develop.transform != Default::default() {
        fill_crop_factor(img, sources);
    }
    if develop.transform.needs_upright() {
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

/// The tags of the photo's exports, from the info its sidecar holds, or
/// without one what the photo keeps inside its own file.
pub fn photo_tags(photo: &Path) -> Result<amb_export::exif::Tags, String> {
    let text = match read_sidecar(photo)? {
        Some(text) => Some(text),
        None => amb_library::edit::inside(photo).map_err(|e| e.to_string())?,
    };
    let info = text
        .map(|t| amb_protocol::sidecar::read_info(&t))
        .unwrap_or_default();
    Ok(tags(&info))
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
    let edit = read_edit(photo)?;
    let mut export = export.clone();
    if o.include_tags {
        export.tags = photo_tags(photo)?;
    }
    let develop = develop(&mut img, edit.state.settings(), sources);
    let developed = developed(&img, &develop, &export);
    let mut report = amb_export::export(&developed, &img.metadata, &export, out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    report.not_rendered = amb_engine::plugin_effects::failures(&develop.effects);
    Ok(report)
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
        let err = |r: Result<(), String>| r.unwrap_err();
        assert!(err(read_edit(&raw).map(|_| ())).contains("can't be read"));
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
    fn a_transform_knows_the_photos_focal_length_without_a_lens_profile() {
        let mut db = LensfunDb::load_files(Vec::<std::path::PathBuf>::new());
        let xml = "<lensdatabase><camera><maker>Maker</maker><model>Body</model>\
                   <mount>M</mount><cropfactor>1.6</cropfactor></camera></lensdatabase>";
        db.load_str(xml, Path::new("test.xml")).unwrap();
        let sources = Sources {
            db: Some(db),
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("amb-ops-focal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("edges.dng");
        let chart = amb_testkit::patterns::generate("edges").unwrap();
        amb_testkit::dng::write(&raw, &chart, &Default::default()).unwrap();
        let mut img = amb_engine::raw::load(&raw).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        img.shot.camera_make = "Maker".into();
        img.shot.camera_model = "Body".into();
        img.shot.focal_mm = Some(20.0);

        // Nothing needs it: not looked up.
        develop(&mut img, &BTreeMap::new(), &sources);
        assert_eq!(img.shot.focal_35mm(), None);
        let vertical = [("PerspectiveVertical".to_string(), Value::Number(50.0))];
        let d = develop(&mut img, &vertical.into_iter().collect(), &sources);
        assert!(!d.lens.profile_enable);
        assert_eq!(img.shot.focal_35mm(), Some(32.0));
    }

    #[test]
    fn lightroom_s_stored_upright_is_rendered_and_a_swapped_one_followed() {
        // Lightroom keeps the correction it found for each Upright mode in
        // the file (`UprightTransform_N`) and renders from it (the trial's
        // `17b-upright`). These two move the photo a quarter of the frame,
        // right and down: nothing found from a photo's lines does that.
        const RIGHT: &str = "1,0,0.25,0,1,0,0,0,1";
        const DOWN: &str = "1,0,0,0,1,0.25,0,0,1";
        let dir = std::env::temp_dir().join(format!("amb-ops-upright-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (480u32, 320u32);
        let mut img = amb_testkit::dng::LinearImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (f64::from(x) / f64::from(w), f64::from(y) / f64::from(h));
                img.set(x, y, [0.05 + 0.5 * fx, 0.05 + 0.5 * fy, 0.2]);
            }
        }
        let render = |name: &str, mode: &str, auto: &str| {
            let settings: BTreeMap<String, Value> = [
                ("PerspectiveUpright", mode),
                ("UprightTransform_1", auto),
                ("UprightTransform_3", DOWN),
            ]
            .iter()
            .map(|(k, v)| (k.to_string(), Value::Text(v.to_string())))
            .collect();
            let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
            let raw = dir.join(format!("{name}.dng"));
            let opts = amb_testkit::dng::DngOptions {
                xmp: Some(&xmp),
                ..Default::default()
            };
            amb_testkit::dng::write(&raw, &img, &opts).unwrap();
            let out = dir.join(format!("{name}.png"));
            let export = amb_export::ExportSettings::new(amb_export::Format::Png);
            photo(
                &raw,
                &out,
                &export,
                &Sources::default(),
                &PhotoOptions::default(),
            )
            .unwrap();
            decoded(&out)
        };
        // Mean difference, in 8-bit levels, between `out` and `plain` moved
        // by (dx, dy), where both have the photo (a little inside its edge).
        let off = |out: &image::RgbImage, plain: &image::RgbImage, dx: u32, dy: u32| {
            assert_eq!(out.dimensions(), (w, h));
            let (mut sum, mut n) = (0.0, 0.0);
            for y in dy + 4..h {
                for x in dx + 4..w {
                    let (a, b) = (out.get_pixel(x, y), plain.get_pixel(x - dx, y - dy));
                    for c in 0..3 {
                        sum += (f64::from(a[c]) - f64::from(b[c])).abs();
                        n += 1.0;
                    }
                }
            }
            sum / n
        };
        // Off: the stored matrices do nothing.
        let plain = render("off", "0", RIGHT);
        // Auto renders Auto's matrix, Level renders Level's.
        let auto = render("auto", "1", RIGHT);
        let level = render("level", "3", RIGHT);
        // The swap: Level's matrix in Auto's place renders Level's correction.
        let swapped = render("swapped", "1", DOWN);
        let (right, down) = ((w / 4, 0), (0, h / 4));
        for (name, out, is, isnt) in [
            ("auto", &auto, right, down),
            ("level", &level, down, right),
            ("swapped", &swapped, down, right),
        ] {
            let (hit, miss) = (
                off(out, &plain, is.0, is.1),
                off(out, &plain, isnt.0, isnt.1),
            );
            assert!(hit < 1.0 && miss > 5.0, "{name}: {hit} and {miss}");
        }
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
        let edit = read_edit(&raw).unwrap();
        let exposure = edit
            .state
            .settings()
            .get("Exposure2012")
            .and_then(|v| v.as_f64());
        assert_eq!(exposure, Some(1.0));
        // So must its exports have the credit it keeps there.
        let info = amb_protocol::sidecar::PhotoInfo {
            creator: Some("Ann Example".into()),
            ..Default::default()
        };
        let xmp = amb_protocol::sidecar::with_info(Some(&xmp), &info).unwrap();
        let opts = amb_testkit::dng::DngOptions {
            xmp: Some(&xmp),
            ..Default::default()
        };
        amb_testkit::dng::write(&raw, &img, &opts).unwrap();
        let tags = photo_tags(&raw).unwrap();
        assert_eq!(tags.creator.as_deref(), Some("Ann Example"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
