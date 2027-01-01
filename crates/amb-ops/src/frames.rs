// SPDX-License-Identifier: GPL-3.0-or-later
//! Splitting a scan of a half-frame pair or a strip into its frames: the
//! photo gets the first frame's crop and each further frame is a virtual
//! copy with its own crop, so every copy keeps the rest of the edit
//! (docs/design/film-negatives.md).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use amb_engine::negative::frames::{self, Layout};
use amb_presets::Value;
use amb_protocol::sidecar;
use serde::Serialize;

/// How a scan is split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub layout: Layout,
    /// Find the frames and report them; write nothing.
    pub dry_run: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            layout: Layout::Strip { count: None },
            dry_run: false,
        }
    }
}

/// One frame: where its edit is kept and its crop.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Frame {
    /// The photo for the first frame, else the virtual copy's sidecar.
    pub path: PathBuf,
    /// Left, top, right, bottom, as fractions of the scan.
    pub crop: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub frames: Vec<Frame>,
    pub dry_run: bool,
}

/// Crops are kept to four decimals, as the editor's own crop is.
const CROP_DECIMALS: f64 = 10_000.0;

/// The frames `photo`'s scan holds as crops, without writing anything.
pub fn find(photo: &Path, layout: Layout) -> Result<Vec<[f64; 4]>, String> {
    Ok(scan(photo, layout)?.0)
}

/// What the editor's dialog shows: the scan and the frames found on it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub crops: Vec<[f64; 4]>,
    /// Where they are on the scan's picture (not the same on a raw the camera
    /// cropped: [`amb_engine::crop::Crop::on_photo`]).
    pub boxes: Vec<[f64; 4]>,
    /// The scan as it is (a negative stays orange), as a PNG.
    #[serde(skip)]
    pub png: Vec<u8>,
}

/// The share of the scan's green that is shown as white in a preview, so a
/// dim scan is visible; and the display gamma of the preview.
const PREVIEW_WHITE_PERCENTILE: f64 = 0.99;
const PREVIEW_GAMMA: f64 = 2.2;

/// The frames found, with a picture of the scan to draw them on.
pub fn preview(photo: &Path, layout: Layout) -> Result<Preview, String> {
    check(photo)?;
    let (crops, small) = scan(photo, layout)?;
    let mut greens: Vec<f32> = small.rgb.iter().skip(1).step_by(3).copied().collect();
    let at = ((greens.len() as f64 * PREVIEW_WHITE_PERCENTILE) as usize).min(greens.len() - 1);
    greens.select_nth_unstable_by(at, f32::total_cmp);
    let white = f64::from(greens[at]).max(1e-6);
    let img = image::RgbImage::from_fn(small.width as u32, small.height as u32, |x, y| {
        let i = (y as usize * small.width + x as usize) * 3;
        let c = |k: usize| {
            ((f64::from(small.rgb[i + k]) / white)
                .clamp(0.0, 1.0)
                .powf(1.0 / PREVIEW_GAMMA)
                * 255.0)
                .round() as u8
        };
        image::Rgb([c(0), c(1), c(2)])
    });
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let boxes = crops
        .iter()
        .map(|&[left, top, right, bottom]| {
            let c = amb_engine::crop::Crop {
                left,
                top,
                right,
                bottom,
                ..Default::default()
            }
            .on_photo(small.shot.sensor);
            [c.left, c.top, c.right, c.bottom]
        })
        .collect();
    Ok(Preview { crops, boxes, png })
}

/// The crops of the frames in `photo`'s scan, and the small copy they were
/// found on.
fn scan(
    photo: &Path,
    layout: Layout,
) -> Result<(Vec<[f64; 4]>, amb_engine::raw::CameraImage), String> {
    // Only the film type is read here: a sidecar that can't be read is
    // refused where it would be written (`split`).
    let settings = edit_to_change(photo).map(|e| e.0).unwrap_or_default();
    let img = amb_engine::raw::load(photo).map_err(|e| format!("{}: {e}", photo.display()))?;
    let small = amb_engine::raw::downscale(&img, amb_engine::pipeline::GLOBALS_LONG_SIDE);
    let found = frames::find(
        &small.rgb,
        small.width,
        small.height,
        crate::negative::film_type(&settings),
        &amb_engine::negative::DEFAULT_STRENGTHS,
        layout,
    )?;
    let round = |v: f64| (v * CROP_DECIMALS).round() / CROP_DECIMALS;
    let crops = found
        .iter()
        .map(|&(left, top, right, bottom)| {
            let c = amb_engine::crop::Crop {
                left,
                top,
                right,
                bottom,
                ..Default::default()
            }
            .on_sensor(small.shot.sensor);
            [c.left, c.top, c.right, c.bottom].map(round)
        })
        .collect();
    Ok((crops, small))
}

/// Whether `photo` can be split: not a virtual copy, and without copies, so
/// a split never mixes with edits somebody made.
pub fn check(photo: &Path) -> Result<(), String> {
    if amb_engine::virtual_copy_of(photo).is_some() {
        return Err("This is a virtual copy. Split the photo it belongs to instead.".into());
    }
    if !amb_library::virtual_copy::copies_of(photo).is_empty() {
        return Err(
            "This photo already has virtual copies. Delete them first, then split it.".into(),
        );
    }
    Ok(())
}

/// A virtual copy of `photo` for each of `crops`, each with `settings` (the
/// edit as it is) and `keywords`, and its crop. The editor makes the copies
/// this way and crops the open photo through its own undo step.
pub fn make_copies(
    photo: &Path,
    settings: &BTreeMap<String, Value>,
    keywords: &[String],
    crops: &[[f64; 4]],
) -> Result<Vec<Frame>, String> {
    check(photo)?;
    copies_with(settings, crops, |edit| {
        amb_library::virtual_copy::create(photo, edit, keywords.to_vec())
    })
}

/// [`make_copies`] with the copy maker given. A failure removes the copies
/// already made: left behind, they would make `check` refuse every retry.
fn copies_with(
    settings: &BTreeMap<String, Value>,
    crops: &[[f64; 4]],
    create: impl Fn(&BTreeMap<String, Value>) -> Result<PathBuf, String>,
) -> Result<Vec<Frame>, String> {
    let mut made: Vec<Frame> = Vec::new();
    for crop in crops {
        match create(&with_crop(settings, *crop)) {
            Ok(path) => made.push(Frame { path, crop: *crop }),
            Err(e) => {
                remove_all(made.iter().map(|f| &f.path));
                return Err(e);
            }
        }
    }
    Ok(made)
}

/// Find the frames of `photo`'s scan and give each its crop ([`check`] says
/// which photos are refused).
pub fn split(photo: &Path, options: &Options) -> Result<Report, String> {
    check(photo)?;
    // First, so a sidecar that can't be read stops a dry run too.
    let (settings, text) = edit_to_change(photo)?;
    let crops = find(photo, options.layout)?;
    if crops.len() < 2 {
        return Err(
            "Found only one frame in this scan. Try Half, or give the number of frames.".into(),
        );
    }
    let mut report = Report {
        frames: Vec::new(),
        dry_run: options.dry_run,
    };
    let first = Frame {
        path: photo.to_path_buf(),
        crop: crops[0],
    };
    if options.dry_run {
        report.frames.push(first);
        let paths = copy_paths(photo, crops.len() - 1);
        for (path, crop) in paths.into_iter().zip(&crops[1..]) {
            report.frames.push(Frame { path, crop: *crop });
        }
        return Ok(report);
    }
    // The copies first, so they take the edit as it is; then the photo.
    let keywords = text
        .as_deref()
        .map(sidecar::read_info)
        .unwrap_or_default()
        .keywords;
    report.frames.push(first);
    let copies = make_copies(photo, &settings, &keywords, &crops[1..])?;
    let finish = || -> Result<(), String> {
        let merged = sidecar::merge(
            text.as_deref().unwrap_or(""),
            &with_crop(&settings, crops[0]),
        )
        .map_err(|e| e.to_string())?;
        sidecar::write_atomic(&amb_engine::sidecar_path(photo), &merged).map_err(|e| e.to_string())
    };
    // A failed last step leaves no copies behind, so the split can be retried.
    if let Err(e) = finish() {
        remove_all(copies.iter().map(|f| &f.path));
        return Err(e);
    }
    report.frames.extend(copies);
    Ok(report)
}

/// A photo's edit, and the text its sidecar is written over
/// (`amb_library::info::read_for_write`): the sidecar's, or without a
/// sidecar the packet the photo keeps inside its own file (a scan edited in
/// Lightroom). Started from nothing, the scan's new sidecar would hold only
/// the crop and hide that edit. An error for a sidecar that can't be read,
/// so it isn't written over.
fn edit_to_change(photo: &Path) -> Result<(BTreeMap<String, Value>, Option<String>), String> {
    let text = amb_library::info::read_for_write(photo)?;
    let settings = text
        .as_deref()
        .and_then(|t| amb_presets::xmp::parse_crs(t).ok())
        .unwrap_or_default();
    Ok((settings, text))
}

/// Remove sidecars a failed job made (best effort: they are ours, just made).
fn remove_all<'a>(paths: impl Iterator<Item = &'a PathBuf>) {
    for p in paths {
        let _ = std::fs::remove_file(p);
    }
}

/// `settings` with the crop set to `crop` and no straightening.
fn with_crop(settings: &BTreeMap<String, Value>, crop: [f64; 4]) -> BTreeMap<String, Value> {
    let mut s = settings.clone();
    s.insert("HasCrop".into(), Value::Bool(true));
    for (name, v) in ["CropLeft", "CropTop", "CropRight", "CropBottom"]
        .into_iter()
        .zip(crop)
    {
        s.insert(name.into(), Value::Number(v));
    }
    s.insert("CropAngle".into(), Value::Number(0.0));
    s
}

/// The sidecars `n` new copies of `photo` will have, for a dry run.
fn copy_paths(photo: &Path, n: usize) -> Vec<PathBuf> {
    let first = amb_engine::next_virtual_copy_path(photo);
    let name = first
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let Some((stem, number)) = name
        .strip_suffix(".xmp")
        .and_then(|s| s.rsplit_once(".copy-"))
        .and_then(|(stem, k)| Some((stem.to_string(), k.parse::<u32>().ok()?)))
    else {
        return Vec::new();
    };
    (0..n as u32)
        .map(|i| first.with_file_name(format!("{stem}.copy-{}.xmp", number + i)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG strip of four photos (dark) on film base, 1000 x 250.
    fn strip(dir: &Path) -> PathBuf {
        let spans = [(0.02, 0.22), (0.265, 0.465), (0.51, 0.71), (0.755, 0.955)];
        let img = image::RgbImage::from_fn(1000, 250, |x, y| {
            let (fx, fy) = (x as f64 / 1000.0, y as f64 / 250.0);
            let photo = (0.1..0.9).contains(&fy) && spans.iter().any(|s| fx >= s.0 && fx < s.1);
            let t = if photo {
                0.15 + 0.2 * ((x * 7 + y * 3) % 50) as f64 / 50.0
            } else {
                1.0
            };
            image::Rgb([(204.0 * t) as u8, (128.0 * t) as u8, (77.0 * t) as u8])
        });
        let path = dir.join("strip.png");
        img.save(&path).unwrap();
        path
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("amb-frames-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_strip_becomes_a_crop_and_three_copies() {
        let dir = temp("split");
        let photo = strip(&dir);
        let report = split(&photo, &Options::default()).unwrap();
        assert_eq!(report.frames.len(), 4);
        assert_eq!(report.frames[0].path, photo);
        let copies = amb_library::virtual_copy::copies_of(&photo);
        assert_eq!(copies.len(), 3);
        let crop_of = |p: &Path| {
            let s = amb_presets::xmp::parse_crs(&amb_engine::sidecar_text(p).unwrap()).unwrap();
            assert_eq!(s.get("HasCrop"), Some(&Value::Text("True".into())));
            s["CropLeft"].as_f64().unwrap()
        };
        let lefts: Vec<f64> = std::iter::once(photo.clone())
            .chain(copies)
            .map(|p| crop_of(&p))
            .collect();
        for (got, want) in lefts.iter().zip([0.02, 0.265, 0.51, 0.755]) {
            assert!((got - want).abs() < 0.01, "{lefts:?}");
        }
        // Not again.
        assert!(split(&photo, &Options::default()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_sidecar_stops_the_split_and_is_kept() {
        let dir = temp("unreadable");
        let photo = strip(&dir);
        let sidecar = amb_engine::sidecar_path(&photo);
        std::fs::write(&sidecar, [0xff, 0xfe, 0xfd]).unwrap(); // not UTF-8
        let err = split(&photo, &Options::default()).unwrap_err();
        assert!(err.contains("left as it was"), "{err}");
        assert_eq!(std::fs::read(&sidecar).unwrap(), [0xff, 0xfe, 0xfd]);
        assert!(amb_library::virtual_copy::copies_of(&photo).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_copy_removes_the_ones_made_so_the_split_can_retry() {
        let dir = temp("rollback");
        let photo = strip(&dir);
        let calls = std::cell::Cell::new(0);
        let crops = [[0.0, 0.0, 0.2, 1.0]; 3];
        let err = copies_with(&BTreeMap::new(), &crops, |edit| {
            calls.set(calls.get() + 1);
            if calls.get() == 3 {
                return Err("disk full".into());
            }
            amb_library::virtual_copy::create(&photo, edit, Vec::new())
        })
        .unwrap_err();
        assert_eq!(err, "disk full");
        assert!(amb_library::virtual_copy::copies_of(&photo).is_empty());
        assert!(check(&photo).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dry_run_writes_nothing() {
        let dir = temp("dry");
        let photo = strip(&dir);
        let options = Options {
            layout: Layout::Strip { count: Some(4) },
            dry_run: true,
        };
        let report = split(&photo, &options).unwrap();
        assert_eq!(report.frames.len(), 4);
        assert!(report.frames[1].path.ends_with("strip.png.copy-2.xmp"));
        assert!(report.frames[3].path.ends_with("strip.png.copy-4.xmp"));
        assert!(amb_engine::sidecar_text(&photo).is_none());
        assert!(amb_library::virtual_copy::copies_of(&photo).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_split_keeps_the_edit_the_scan_holds_inside() {
        // A scan edited in Lightroom keeps its edit, stars and keywords in
        // its own file, with no sidecar. Split from nothing, its new sidecar
        // held only the crop and hid that edit from then on.
        let dir = temp("inside");
        let photo = strip(&dir);
        let settings = BTreeMap::from([("Contrast2012".to_string(), Value::Number(20.0))]);
        let info = sidecar::PhotoInfo {
            rating: Some(3),
            keywords: vec!["roll 12".into()],
            ..Default::default()
        };
        let packet = sidecar::merge_with_info("", &settings, Some(&info)).unwrap();
        let mut bytes = std::fs::read(&photo).unwrap();
        bytes.extend_from_slice(packet.as_bytes());
        std::fs::write(&photo, bytes).unwrap();

        split(&photo, &Options::default()).unwrap();
        let copies = amb_library::virtual_copy::copies_of(&photo);
        assert_eq!(copies.len(), 3);
        // Every frame has the scan's edit and keywords, and its own crop.
        for frame in std::iter::once(photo.clone()).chain(copies) {
            let text = amb_engine::sidecar_text(&frame).unwrap();
            let s = amb_presets::xmp::parse_crs(&text).unwrap();
            let contrast = s.get("Contrast2012").and_then(Value::as_f64);
            assert_eq!(contrast, Some(20.0), "{}", frame.display());
            assert_eq!(s.get("HasCrop"), Some(&Value::Text("True".into())));
            assert_eq!(sidecar::read_info(&text).keywords, ["roll 12"]);
        }
        // The scan keeps its stars; a copy starts without, as in Lightroom.
        let own = sidecar::read_info(&amb_engine::sidecar_text(&photo).unwrap());
        assert_eq!(own.rating, Some(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_that_cannot_be_read_is_left_as_it_was() {
        // Read as "no sidecar", it was written over with only the crop.
        let dir = temp("unreadable");
        let photo = strip(&dir);
        let side = amb_engine::sidecar_path(&photo);
        std::fs::write(&side, [b'<', 0xFF, 0xFE]).unwrap();
        let e = split(&photo, &Options::default()).unwrap_err();
        assert!(e.contains("left as it was"), "{e}");
        // A dry run says so too, rather than promising frames.
        let dry = Options {
            dry_run: true,
            ..Options::default()
        };
        assert!(split(&photo, &dry).is_err());
        assert_eq!(std::fs::read(&side).unwrap(), [b'<', 0xFF, 0xFE]);
        assert!(amb_library::virtual_copy::copies_of(&photo).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
