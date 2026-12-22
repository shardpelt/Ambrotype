// SPDX-License-Identifier: GPL-3.0-or-later
//! Raws to JPEGs in one go (`amb convert`, the library's Convert raws…), for
//! a card shot in RAW by mistake, with one of four looks:
//!
//! - **Camera:** what the camera would have saved as JPEG. Most raws keep
//!   that JPEG inside; when it is full size it is used as it is, else (a
//!   smaller one, as Fujifilm's) the raw is developed at full size and
//!   matched to it.
//! - **Auto:** each photo's own Auto tone and white balance.
//! - **Like:** each photo matched to the look of one the user edited.
//! - **Style:** a saved style fitted to each photo ([`crate::style`]).
//!
//! Auto, Like and Style write their settings into each raw's sidecar too, so a
//! photo can be changed and exported again. A photo the user edited already
//! keeps that edit with Camera and Auto. A photo whose JPEG this conversion
//! made already (`.amb-export.json` in the folder says which) is left out,
//! so a stopped run carries on where it was, unless the photo's edit changed
//! since; any other file is never written over.
//!
//! Photos are developed on the GPU when there is one ([`amb_gpu::full`]),
//! and a few at a time, so one is read while another is developed and a
//! third saved.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use amb_engine::matching::{self, LookStats, MatchOptions};
use amb_engine::pipeline;

use amb_library::look;

use crate::export_marker::{OutFolder, Place, fnv_hex};

/// The camera's own JPEG is used as it is when it is (about) full size:
/// from this long side up, and at least `FULL_SIZE` of the raw's. A smaller
/// one is only a guide to its colours: Fujifilm keeps a third to an eighth
/// of the pixels (4416 px for a 7728 px X-T5), so its raw is developed at
/// full size and matched to that JPEG.
pub(crate) const CAMERA_JPEG_EDGE: u32 = 2000;
const FULL_SIZE: f64 = 0.85;

/// Photos converted at once: enough to keep reading, developing and saving
/// busy, few enough for the memory (each full-size photo is a few hundred MB).
pub(crate) const AT_ONCE: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Camera,
    Auto,
    /// Like this photo (its own edit).
    Like(PathBuf),
    /// A saved style, blended at the Amount (1.0 is 100 %). The caller loads
    /// it, as it needs the styles folder.
    Style(Box<amb_library::styles::Style>, f64),
}

impl Look {
    /// `camera`, `auto` or `like:PHOTO` (a style is built by the caller).
    pub fn parse(text: &str) -> Option<Look> {
        match text {
            "camera" => Some(Look::Camera),
            "auto" => Some(Look::Auto),
            _ => text
                .strip_prefix("like:")
                .map(|p| Look::Like(PathBuf::from(p))),
        }
    }
}

/// What a conversion did.
#[derive(Debug, Default, serde::Serialize)]
pub struct Converted {
    pub written: Vec<PathBuf>,
    /// Photos whose JPEG this conversion had made already.
    pub skipped: usize,
    /// Photos given the camera's own JPEG as it is.
    pub camera_jpegs: usize,
    pub errors: Vec<String>,
    /// Where they were developed: "on the GPU (name)" or "on the CPU (why)".
    pub developed: Option<String>,
    /// Photos not converted: not the best of their burst
    /// ([`best_of_bursts`]; set by the caller).
    pub left_out: usize,
    /// Things worth knowing: with AI-free mode on, the AI parts of an edit
    /// that were left out of a file.
    pub warnings: Vec<String>,
}

/// Convert `photos` into `out_dir` with `look`, written with `export`
/// (its format decides the extension), developed on `gpu` when given.
/// `edits`: keep Auto's and Like's settings in the raws' sidecars.
/// `progress` hears how many are done.
pub fn convert(
    photos: &[PathBuf],
    look: &Look,
    export: &amb_export::ExportSettings,
    out_dir: &Path,
    edits: bool,
    gpu: Option<&amb_gpu::Gpu>,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Converted {
    let mut done = Converted::default();
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        done.errors.push(format!("{}: {e}", out_dir.display()));
        return done;
    }
    // Like: the reference's look, measured once.
    let target = match look {
        Look::Like(reference) => match look::target_look(&[reference.as_path()]) {
            Ok(t) => Some(t),
            Err(e) => {
                done.errors.push(e);
                return done;
            }
        },
        _ => None,
    };
    let job = Job {
        look,
        target: target.as_ref(),
        export,
        edits,
        gpu,
    };
    let ext = export.format.extension();
    // Names are planned up front. Which file is which photo's is in the
    // folder's marker, so neither the list nor its order matters.
    let like = match look {
        Look::Like(reference) => crate::export_batch::full_path(reference),
        _ => format!("{look:?}"),
    };
    let settings = fnv_hex(&format!("{export:?} {like} {edits}"));
    let small = export.small_copy.is_some();
    let mut folder = OutFolder::open(out_dir, photos.iter().map(PathBuf::as_path));
    let names: Vec<Place> = photos
        .iter()
        .map(|photo| {
            let stem = photo.file_stem().unwrap_or_default().to_string_lossy();
            folder.place(photo, &stem, ext, &noted(&settings, photo), false, small)
        })
        .collect();
    let folder = Mutex::new(folder);
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let results = Mutex::new(vec![None; photos.len()]);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(photos.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(photo) = photos.get(i) else { break };
                    let result = match &names[i] {
                        Place::Done(_) => Outcome::Skipped,
                        // The names were chosen when the run began.
                        Place::Write(out) if out.exists() => Outcome::Failed(format!(
                            "{}: not converted: {} appeared during the run and was kept; run it again",
                            photo.display(),
                            out.display()
                        )),
                        Place::Write(out) => match crate::guard::run(|| job.one(photo, out)) {
                            Ok(camera_jpeg) => {
                                // Again: Auto, Like and Style wrote their
                                // settings into the sidecar meanwhile.
                                let noted = noted(&settings, photo);
                                let mut folder = folder.lock().unwrap_or_else(|e| e.into_inner());
                                folder.made(out, photo, &noted, small);
                                Outcome::Written(out.clone(), camera_jpeg)
                            }
                            Err(e) => Outcome::Failed(format!("{}: {e}", photo.display())),
                        },
                    };
                    results.lock().expect("results")[i] = Some(result);
                    progress(finished.fetch_add(1, Ordering::Relaxed) + 1, photos.len());
                }
            });
        }
    });
    // In the photos' order, whichever finished first.
    for (photo, result) in photos
        .iter()
        .zip(results.into_inner().expect("results"))
        .filter_map(|(p, r)| r.map(|r| (p, r)))
    {
        match result {
            Outcome::Skipped => done.skipped += 1,
            Outcome::Written(out, camera_jpeg) => {
                // The camera's own JPEG is developed with no edit.
                if !camera_jpeg {
                    let left = amb_engine::ai_free::left_out_of(photo);
                    if let Some(w) = crate::ai_label::left_out_warning(&left) {
                        done.warnings.push(format!("{}: {w}", photo.display()));
                    }
                }
                done.camera_jpegs += camera_jpeg as usize;
                done.written.push(out);
            }
            Outcome::Failed(e) => done.errors.push(e),
        }
    }
    let mut folder = folder.into_inner().unwrap_or_else(|e| e.into_inner());
    done.warnings.extend(folder.save().err());
    done.developed = amb_gpu::full::last_where();
    done
}

/// What the folder's marker notes a photo's file was made with: the run's
/// settings, and the photo's own edit (develop settings, masks and spots;
/// not its rating, label or keywords), so a changed edit is converted again.
fn noted(run: &str, photo: &Path) -> String {
    match look::photo_settings(photo) {
        Ok(s) if !s.is_empty() => {
            format!("{run}-{}", fnv_hex(&serde_json::json!(s).to_string()))
        }
        _ => run.to_string(),
    }
}

#[derive(Clone)]
enum Outcome {
    Skipped,
    /// Written, and whether as the camera's own JPEG.
    Written(PathBuf, bool),
    Failed(String),
}

/// What every photo of a conversion shares.
struct Job<'a> {
    look: &'a Look,
    target: Option<&'a LookStats>,
    export: &'a amb_export::ExportSettings,
    edits: bool,
    gpu: Option<&'a amb_gpu::Gpu>,
}

impl Job<'_> {
    /// Convert one photo to `out`; true when the camera's own JPEG was used.
    fn one(&self, photo: &Path, out: &Path) -> Result<bool, String> {
        let (export, edits) = (self.export, self.edits);
        let developed = |edits: bool, label: &str, solve: &Solver| {
            developed(photo, export, out, edits, label, self.gpu, solve).map(|()| false)
        };
        // A photo the user edited already keeps that edit (Camera, Auto).
        let edited = look::photo_settings(photo).is_ok_and(|s| !s.is_empty());
        match self.look {
            Look::Camera | Look::Auto if edited => developed(false, "", &|_, _, _| no_change()),
            Look::Camera => camera(photo, export, out, edits, self.gpu),
            Look::Auto => developed(edits, "Auto", &|img, base, d| {
                matching::auto(img, base, true, true, d)
            }),
            // The style is the edit, so its sidecar is written whatever `edits`
            // says; the photo is then developed from it.
            Look::Style(style, amount) => {
                crate::style::apply_one(photo, style, *amount)?;
                developed(false, "", &|_, _, _| no_change())
            }
            Look::Like(reference) if reference == photo => {
                developed(false, "", &|_, _, _| no_change())
            }
            Look::Like(_) => {
                let target = self.target.expect("measured before");
                developed(edits, "Match look", &|img, base, d| {
                    matching::solve(img, base, target, &MatchOptions::default(), d)
                })
            }
        }
    }
}

/// `photos` with only the best of each burst (and one of identical files),
/// as the duplicates finder ranks them ([`amb_library::duplicates`]), in their
/// order; and how many were left out.
pub fn best_of_bursts(
    catalog: &amb_library::catalog::Catalog,
    photos: &[PathBuf],
) -> (Vec<PathBuf>, usize) {
    let options = amb_library::duplicates::Options {
        max_bits: 0,
        ..Default::default()
    };
    let thumb = |p: &Path| amb_engine::raw::embedded_thumbnail(p, 256).ok().flatten();
    let groups = amb_library::duplicates::find(catalog, photos, options, &thumb, &|_, _| {});
    keep_best(photos, &groups)
}

/// `photos` without all but the first (best) of each group.
fn keep_best(
    photos: &[PathBuf],
    groups: &[amb_library::duplicates::Group],
) -> (Vec<PathBuf>, usize) {
    let left_out: std::collections::HashSet<&PathBuf> = groups
        .iter()
        .flat_map(|g| g.photos.iter().skip(1))
        .collect();
    let kept: Vec<PathBuf> = (photos.iter())
        .filter(|p| !left_out.contains(p))
        .cloned()
        .collect();
    let n = photos.len() - kept.len();
    (kept, n)
}

fn no_change() -> matching::MatchResult {
    matching::MatchResult {
        changes: Vec::new(),
        before: 0.0,
        after: 0.0,
        evaluations: 0,
        reasons: Vec::new(),
    }
}

/// The camera's look: its own JPEG when it keeps a big one (true), else the
/// raw developed and matched to the small one (false).
fn camera(
    photo: &Path,
    export: &amb_export::ExportSettings,
    out: &Path,
    edits: bool,
    gpu: Option<&amb_gpu::Gpu>,
) -> Result<bool, String> {
    let source = amb_engine::source_path(photo);
    // A preview that can't be read counts as none.
    let preview = amb_engine::raw::embedded_preview(&source).ok().flatten();
    let Some(preview) = preview else {
        // No JPEG inside: Auto is the nearest thing.
        developed(photo, export, out, edits, "Auto", gpu, &|img, base, d| {
            matching::auto(img, base, true, true, d)
        })?;
        return Ok(false);
    };
    // Through a file, so it reads like any photo (sRGB, as the camera saved
    // it); PNG, so the camera's JPEG isn't compressed a second time.
    let tmp = TempPng(temp_png(photo));
    let tmp = &tmp.0;
    preview
        .save_with_format(tmp, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let long = preview.width().max(preview.height());
    let raw_long = amb_engine::raw::raw_size(&source).map(|(w, h)| w.max(h) as f64);
    let full_size =
        long >= CAMERA_JPEG_EDGE && raw_long.is_none_or(|r| f64::from(long) >= FULL_SIZE * r);
    if full_size {
        (|| {
            let img = amb_engine::raw::load(tmp).map_err(|e| e.to_string())?;
            let develop = matching::develop_plain(&Default::default());
            let (rendered, _) = amb_gpu::full::render(gpu, &img, &develop);
            // The raw's date, camera and lens; the JPEG is upright already.
            let (_, mut meta) =
                amb_engine::raw::read_metadata(&source).map_err(|e| e.to_string())?;
            meta.orientation = 1;
            amb_export::export(&rendered, &meta, export, out).map_err(|e| e.to_string())?;
            Ok(true)
        })()
    } else {
        look::reference_look(tmp).and_then(|target: LookStats| {
            developed(
                photo,
                export,
                out,
                edits,
                "Camera look",
                gpu,
                &|img, base, d| matching::solve(img, base, &target, &MatchOptions::default(), d),
            )
            .map(|()| false)
        })
    }
}

/// A temp file of the camera's JPEG, removed when dropped, on every path
/// out of [`camera`] (an early `?` too).
struct TempPng(PathBuf);

impl Drop for TempPng {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A name no other photo of this run or process shares, even with the same
/// stem (`a/DSC_0001.NEF` and `b/DSC_0001.NEF` are converted side by side).
fn temp_png(photo: &Path) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "amb-convert-{}-{}-{}.png",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed),
        photo.file_stem().unwrap_or_default().to_string_lossy()
    ))
}

type Solver<'a> = dyn Fn(
        &amb_engine::raw::CameraImage,
        &matching::Settings,
        &dyn Fn(&matching::Settings) -> pipeline::DevelopSettings,
    ) -> matching::MatchResult
    + 'a;

/// Solve settings on the photo developed small, keep them in its sidecar
/// (with `edits`, as one undo step called `label`), and export it developed
/// at full size with them (on `gpu` when given).
fn developed(
    photo: &Path,
    export: &amb_export::ExportSettings,
    out: &Path,
    edits: bool,
    label: &str,
    gpu: Option<&amb_gpu::Gpu>,
    solve: &Solver,
) -> Result<(), String> {
    let source = amb_engine::source_path(photo);
    let full = amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let small = amb_engine::raw::downscale(&full, look::EDGE);
    let mut edit = amb_library::edit::load(photo).map_err(|e| e.to_string())?;
    let base = edit.state.settings().clone();
    let result = solve(&small, &base, &|s| matching::develop_plain(s));
    let commands = look::commands(&result.changes);
    if !commands.is_empty() {
        edit.state
            .execute_grouped(label, &commands)
            .map_err(|e| e.to_string())?;
        if edits {
            edit.save().map_err(|e| e.to_string())?;
        }
    }
    let develop = matching::develop_plain(edit.state.settings());
    let (rendered, _) = amb_gpu::full::render(gpu, &full, &develop);
    amb_export::export(&rendered, &full.metadata, export, out).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_protocol::DevelopState;

    #[test]
    fn looks_read_from_text() {
        assert_eq!(Look::parse("camera"), Some(Look::Camera));
        assert_eq!(
            Look::parse("like:a.nef"),
            Some(Look::Like(PathBuf::from("a.nef")))
        );
        assert_eq!(Look::parse("sepia"), None);
    }

    #[test]
    fn a_style_look_leaves_the_style_step_in_the_sidecar() {
        use amb_engine::matching::Focus;
        let dir = std::env::temp_dir().join(format!("amb-ops-convstyle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let (bright, dark) = (dir.join("bright.dng"), dir.join("dark.dng"));
        for p in [&bright, &dark] {
            amb_testkit::dng::write(p, &img, &Default::default()).unwrap();
        }
        let mut state = DevelopState::new();
        state
            .execute(&amb_protocol::Command::SetParam {
                name: "Exposure2012".into(),
                value: serde_json::json!(1.5),
            })
            .unwrap();
        state.save(&amb_engine::sidecar_path(&bright)).unwrap();
        let style =
            amb_library::styles::from_photos("Bright", &[bright.as_path()], Focus::Tone).unwrap();
        let export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let done = convert(
            std::slice::from_ref(&dark),
            &Look::Style(Box::new(style), 1.0),
            &export,
            &dir.join("out"),
            true,
            None,
            &|_, _| {},
        );
        assert_eq!(done.written.len(), 1, "{:?}", done.errors);
        let loaded = DevelopState::load(&amb_engine::sidecar_path(&dark)).unwrap();
        assert!(format!("{:?}", loaded.undo_stack()).contains("Style: Bright"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_stem_photos_get_their_own_temp_file() {
        let (a, b) = (Path::new("a/DSC_0001.NEF"), Path::new("b/DSC_0001.NEF"));
        assert_ne!(temp_png(a), temp_png(b));
        assert_ne!(temp_png(a), temp_png(a));
    }

    #[test]
    fn same_name_photos_in_two_folders_give_two_files() {
        let dir = std::env::temp_dir().join(format!("amb-ops-convsame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let photos: Vec<PathBuf> = ["a", "b"]
            .iter()
            .map(|d| {
                std::fs::create_dir_all(dir.join(d)).unwrap();
                let p = dir.join(d).join("DSC_0001.dng");
                amb_testkit::dng::write(&p, &img, &Default::default()).unwrap();
                p
            })
            .collect();
        let export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let run = || {
            convert(
                &photos,
                &Look::Auto,
                &export,
                &dir.join("out"),
                false,
                None,
                &|_, _| {},
            )
        };
        let done = run();
        assert_eq!(done.written.len(), 2, "{:?}", done.errors);
        assert_ne!(done.written[0], done.written[1]);
        // The same list again finds both names taken.
        let again = run();
        assert_eq!((again.skipped, again.written.len()), (2, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_is_done_only_for_the_photo_that_made_it() {
        let dir = std::env::temp_dir().join(format!("amb-ops-convown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let [a, b, c] = ["a", "b", "c"].map(|d| {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            let p = dir.join(d).join("X.dng");
            amb_testkit::dng::write(&p, &img, &Default::default()).unwrap();
            p
        });
        let out = dir.join("out");
        let mut export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let run = |photos: &[&PathBuf], export: &amb_export::ExportSettings| {
            let photos: Vec<PathBuf> = photos.iter().map(|p| (*p).clone()).collect();
            let done = convert(&photos, &Look::Auto, export, &out, false, None, &|_, _| {});
            assert!(done.errors.is_empty(), "{:?}", done.errors);
            (done.written, done.skipped)
        };
        assert_eq!(run(&[&a], &export), (vec![out.join("X.jpg")], 0));
        assert_eq!(run(&[&b], &export), (vec![out.join("X-2.jpg")], 0));
        assert_eq!(run(&[&a, &b], &export), (vec![], 2));
        assert_eq!(run(&[&b, &a], &export), (vec![], 2));
        // b's own file is found further along, also with X.jpg gone.
        std::fs::remove_file(out.join("X.jpg")).unwrap();
        assert_eq!(run(&[&b], &export), (vec![], 1));
        assert_eq!(run(&[&a], &export), (vec![out.join("X.jpg")], 0));
        // Another program's file is kept, and isn't taken for done.
        std::fs::write(out.join("X-3.jpg"), b"mine").unwrap();
        assert_eq!(run(&[&c], &export), (vec![out.join("X-4.jpg")], 0));
        assert_eq!(std::fs::read(out.join("X-3.jpg")).unwrap(), b"mine");
        // A file with no record (a run cut off) isn't done either.
        std::fs::remove_file(out.join(crate::export_marker::MARKER)).unwrap();
        assert_eq!(run(&[&c], &export), (vec![out.join("X-5.jpg")], 0));
        // Another quality: a new file, the old one untouched.
        let old = std::fs::read(out.join("X-5.jpg")).unwrap();
        export.quality = 50;
        assert_eq!(run(&[&c], &export), (vec![out.join("X-6.jpg")], 0));
        assert_eq!(std::fs::read(out.join("X-5.jpg")).unwrap(), old);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_edit_is_converted_again() {
        let dir = std::env::temp_dir().join(format!("amb-ops-convedit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let reference = dir.join("ref.dng");
        amb_testkit::dng::write(&reference, &img, &Default::default()).unwrap();
        let looks = [Look::Camera, Look::Auto, Look::Like(reference)];
        for (i, look) in looks.iter().enumerate() {
            for edits in [false, true] {
                let photo = dir.join(format!("{i}{edits}.dng"));
                amb_testkit::dng::write(&photo, &img, &Default::default()).unwrap();
                let out = dir.join(format!("out{i}{edits}"));
                let run = || {
                    let photos = std::slice::from_ref(&photo);
                    let done = convert(photos, look, &export, &out, edits, None, &|_, _| {});
                    assert!(done.errors.is_empty(), "{:?}", done.errors);
                    (done.written, done.skipped)
                };
                assert_eq!(run().0.len(), 1);
                assert_eq!(run(), (vec![], 1), "{look:?} {edits}: nothing changed");
                amb_library::info::update_info(&photo, |i| i.rating = Some(4)).unwrap();
                assert_eq!(run(), (vec![], 1), "{look:?} {edits}: only a rating");
                let mut edit = amb_library::edit::load(&photo).unwrap();
                edit.state
                    .execute(&amb_protocol::Command::SetParam {
                        name: "Exposure2012".into(),
                        value: serde_json::json!(1.25),
                    })
                    .unwrap();
                edit.save().unwrap();
                let first = out.join(format!("{i}{edits}.jpg"));
                let old = std::fs::read(&first).unwrap();
                let second = out.join(format!("{i}{edits}-2.jpg"));
                assert_eq!(run(), (vec![second], 0), "{look:?} {edits}: edit changed");
                assert_eq!(std::fs::read(&first).unwrap(), old);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_appears_during_the_run_is_kept() {
        let dir = std::env::temp_dir().join(format!("amb-ops-convlate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        // More photos than are developed at once, so the last one waits.
        let photos: Vec<PathBuf> = (0..40).map(|i| dir.join(format!("{i:02}.dng"))).collect();
        for p in &photos {
            amb_testkit::dng::write(p, &img, &Default::default()).unwrap();
        }
        let late = dir.join("out/39.jpg");
        let mut export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        export.resize = amb_export::Resize::LongEdge(32);
        let progress = |done: usize, _: usize| {
            if done == 1 {
                std::fs::write(&late, b"mine").unwrap();
            }
        };
        let out = dir.join("out");
        let done = convert(
            &photos,
            &Look::Camera,
            &export,
            &out,
            false,
            None,
            &progress,
        );
        assert_eq!(std::fs::read(&late).unwrap(), b"mine");
        assert_eq!((done.written.len(), done.errors.len()), (39, 1));
        assert!(done.errors[0].contains("was kept"), "{:?}", done.errors);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_best_of_a_burst_is_kept() {
        use amb_library::duplicates::{Group, Kind};
        let p = |s: &str| PathBuf::from(s);
        let photos = [p("a"), p("b1"), p("b2"), p("b3"), p("c")];
        let burst = Group {
            kind: Kind::Burst,
            photos: vec![p("b2"), p("b1"), p("b3")],
        };
        let (kept, left_out) = keep_best(&photos, &[burst]);
        assert_eq!(kept, [p("a"), p("b2"), p("c")]);
        assert_eq!(left_out, 2);
    }
}
