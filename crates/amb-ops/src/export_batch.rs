// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch export: a folder of photos, subfolders and all, to smaller copies
//! (or any other export) in another folder with the same structure. One
//! export setting for every photo, each with its own edit.
//!
//! - [`plan`] walks the sources and says what would be written where. It
//!   uses the library's own idea of a photo ([`amb_library::folder`]): a raw
//!   with a JPEG of the same name is one photo, the raw (as in the library
//!   and Convert raws); virtual copies are photos of their own.
//! - [`run`] renders the jobs a few at a time and carries on after a photo
//!   fails. A file is written under a hidden name and renamed when whole, so
//!   a stopped run never leaves a half file that `skip_existing` would take
//!   for done: stop it, run it again, and it carries on.
//!
//! The render of one photo is the caller's ([`Render`]), so each passes its
//! own lens and profile sources; both call [`crate::render::photo`], so a
//! photo and its sidecar give the same file from `amb` and the editor.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

use amb_export::{ExportSettings, small_path};
use amb_library::folder;

use crate::export_marker::{Made, Marker, fnv_hex, settings_hash, stamp};

/// Photos exported at once: enough to keep reading, developing and encoding
/// busy, few enough for the memory (as [`crate::convert::AT_ONCE`]).
pub const AT_ONCE: usize = 3;

/// Name of a file while it is being written: hidden, so the library and a
/// second run don't see it.
const PARTIAL: &str = "partial";

#[derive(Debug, Clone)]
pub struct Options {
    /// Photos in the sources' subfolders too.
    pub recursive: bool,
    /// Keep a folder's subfolders under the output folder; off puts every
    /// file straight in it.
    pub keep_structure: bool,
    /// Leave alone an output that is newer than its photo and the photo's
    /// sidecar and that `.amb-export.json` says was made from this photo
    /// with these settings. Off, a photo's own earlier output is replaced,
    /// whatever its settings. Either way a file this photo didn't make, or
    /// one changed since, is never written over: the export takes another
    /// name.
    pub skip_existing: bool,
    /// How every photo is exported. A smaller copy beside each file
    /// (`small_copy`) is not made: the files are the smaller copies.
    pub export: ExportSettings,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            recursive: false,
            keep_structure: true,
            skip_existing: false,
            export: ExportSettings::new(amb_export::Format::Jpeg),
        }
    }
}

/// One photo and the file it becomes.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Job {
    pub source: PathBuf,
    pub out: PathBuf,
    /// The photo's folder below the source folder ("" for its own), for
    /// showing where a run is.
    pub folder: String,
}

/// What a run did.
#[derive(Debug, Default, serde::Serialize)]
pub struct Report {
    pub done: usize,
    /// Outputs that were there already and up to date.
    pub skipped: usize,
    /// Photos that could not be exported, with why.
    pub failed: Vec<(PathBuf, String)>,
    /// Size of the photos exported and of the files written.
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub seconds: f64,
    /// The run was stopped before the last photo.
    pub stopped: bool,
    /// Things worth knowing that did not stop a photo: with AI-free mode
    /// on, the AI parts of an edit that were left out of the file.
    pub warnings: Vec<String>,
    /// Photos exported without a part of their edit that failed to render
    /// (an effect plugin), with which and why.
    pub not_rendered: Vec<String>,
}

/// Renders one photo with its own edit into a file, with these settings;
/// returns the parts of the edit that failed to render.
pub type Render<'a> =
    dyn Fn(&Path, &Path, &ExportSettings) -> Result<Vec<String>, String> + Sync + 'a;

/// What would be written, for `sources` (photos and folders) into `out_dir`.
/// Names that two photos would share (`a/x.nef` and `a/x.dng`, or any two
/// with `keep_structure` off) get `-2`, `-3`… as in the editor's export,
/// the same on every run so `skip_existing` finds them.
pub fn plan(sources: &[PathBuf], out_dir: &Path, options: &Options) -> Result<Vec<Job>, String> {
    plan_with_warnings(sources, out_dir, options).map(|(jobs, _)| jobs)
}

/// [`plan`], and the subfolders that could not be read (so were left out),
/// for the run's report ([`Report::warnings`]).
pub fn plan_with_warnings(
    sources: &[PathBuf],
    out_dir: &Path,
    options: &Options,
) -> Result<(Vec<Job>, Vec<String>), String> {
    let ext = options.export.format.extension();
    let skip = canonical(out_dir);
    let mut jobs = Vec::new();
    let mut seen_dirs = HashSet::new();
    let mut warnings = Vec::new();
    for source in sources {
        if source.is_dir() {
            if skip.is_some() && canonical(source) == skip {
                return Err(format!(
                    "{}: the output would replace the photo itself; choose another folder",
                    source.display()
                ));
            }
            let mut found = Vec::new();
            walk(
                source,
                "",
                options,
                skip.as_deref(),
                &mut seen_dirs,
                &mut found,
                &mut warnings,
            )?;
            for (photo, rel) in found {
                let dir = if options.keep_structure {
                    out_dir.join(&rel)
                } else {
                    out_dir.to_path_buf()
                };
                jobs.push(job(photo, dir, ext, rel));
            }
        } else if source.is_file() {
            if !folder::is_photo(source) && amb_engine::virtual_copy_of(source).is_none() {
                return Err(format!("{}: not a photo", source.display()));
            }
            jobs.push(job(
                source.clone(),
                out_dir.to_path_buf(),
                ext,
                String::new(),
            ));
        } else {
            return Err(format!("{}: no such file or folder", source.display()));
        }
    }
    // Two photos that share a name in one folder both take a short hash of
    // their full path, so a name never depends on what else is in the run.
    let mut stems: HashMap<String, usize> = HashMap::new();
    for j in &jobs {
        *stems.entry(clash_key(&j.out)).or_default() += 1;
    }
    let mut taken = HashSet::new();
    for j in &mut jobs {
        if same_file(&j.source, &j.out) {
            return Err(format!(
                "{}: the output would replace the photo itself; choose another folder",
                j.source.display()
            ));
        }
        let dir = j.out.parent().unwrap_or(Path::new("")).to_path_buf();
        let mut stem = j
            .out
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if stems[&clash_key(&j.out)] > 1 {
            stem = format!(
                "{stem}-{}",
                &fnv_hex(&full_path(&j.source))[..SOURCE_HASH_LEN]
            );
        }
        j.out = unique_name(&dir, &stem, ext, &mut taken, false, false);
    }
    Ok((jobs, warnings))
}

/// Characters of a source's path hash in the name of a photo that shares
/// its name with another (6 hex digits: 16 million values).
const SOURCE_HASH_LEN: usize = 6;

/// An output's folder and name without case: two with one key would clash.
fn clash_key(out: &Path) -> String {
    out.to_string_lossy().to_lowercase()
}

/// The photo's full path as text, however it was spelled.
pub(crate) fn full_path(p: &Path) -> String {
    canonical(p)
        .unwrap_or_else(|| p.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// `dir/<stem>.<ext>`, or `<stem>-2.<ext>`, `-3`, … when that name is
/// taken: by an earlier one of this batch (`taken`, compared without
/// case, so names stay apart on a Mac or Windows too) or, with
/// `on_disk`, by a file that is already there. With `small`, the smaller
/// copy's name beside it ([`small_path`]) has to be free too.
pub fn unique_name(
    dir: &Path,
    stem: &str,
    ext: &str,
    taken: &mut HashSet<String>,
    on_disk: bool,
    small: bool,
) -> PathBuf {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let p = dir.join(name);
        let copy = small.then(|| small_path(&p));
        let mut files = std::iter::once(&p).chain(&copy);
        if files.all(|f| !taken.contains(&clash_key(f)) && !(on_disk && f.exists())) {
            taken.extend(std::iter::once(&p).chain(&copy).map(|f| clash_key(f)));
            return p;
        }
        n += 1;
    }
}

fn job(source: PathBuf, dir: PathBuf, ext: &str, folder: String) -> Job {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    Job {
        out: dir.join(format!("{stem}.{ext}")),
        source,
        folder,
    }
}

/// `dir`'s photos, then (with `recursive`) its subfolders', each with its
/// folder below the one the walk started in. The output folder, hidden
/// folders and a folder already walked (a link back up) are left out.
fn walk(
    dir: &Path,
    rel: &str,
    options: &Options,
    skip: Option<&Path>,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<(PathBuf, String)>,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    let here = canonical(dir).unwrap_or_else(|| dir.to_path_buf());
    if skip.is_some_and(|s| here == s) || !seen.insert(here) {
        return Ok(());
    }
    for photo in folder::photo_paths(dir)? {
        out.push((photo, rel.to_string()));
    }
    if options.recursive {
        for sub in folder::subfolders(dir) {
            let inner = if rel.is_empty() {
                sub.name.clone()
            } else {
                format!("{rel}/{}", sub.name)
            };
            // A folder that can't be read is skipped, not the whole tree,
            // and the report says so.
            if let Err(e) = walk(&sub.path, &inner, options, skip, seen, out, warnings) {
                warnings.push(format!("not looked at, can't be read: {e}"));
            }
        }
    }
    Ok(())
}

fn canonical(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok()
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (canonical(a), canonical(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Export `jobs`, `progress(done, total)` after each (skipped ones too).
/// Setting `stop` ends the run after the photos under way; the report says
/// so. A photo that fails is in the report and the run goes on.
pub fn run(
    jobs: &[Job],
    options: &Options,
    render: &Render,
    progress: &(dyn Fn(usize, usize) + Sync),
    stop: &AtomicBool,
) -> Report {
    let start = Instant::now();
    let mut export = options.export.clone();
    export.small_copy = None;
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let report = Mutex::new(Report::default());
    let batch = Batch::new(jobs, &export, options.skip_existing);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(jobs.len()) {
            scope.spawn(|| {
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else { break };
                    let result = crate::guard::catch(|| one(job, &batch, &export, render))
                        .unwrap_or_else(Outcome::Failed);
                    {
                        let mut r = report.lock().unwrap_or_else(|e| e.into_inner());
                        match result {
                            Outcome::Skipped => r.skipped += 1,
                            Outcome::Written(bytes_in, bytes_out, lacks) => {
                                let left = amb_engine::ai_free::left_out_of(&job.source);
                                if let Some(w) = crate::ai_label::left_out_warning(&left) {
                                    r.warnings.push(format!("{}: {w}", job.source.display()));
                                }
                                for l in lacks {
                                    r.not_rendered
                                        .push(format!("{}: {l}", job.source.display()));
                                }
                                r.done += 1;
                                r.bytes_in += bytes_in;
                                r.bytes_out += bytes_out;
                            }
                            Outcome::Failed(why) => r.failed.push((job.source.clone(), why)),
                        }
                    }
                    progress(finished.fetch_add(1, Ordering::Relaxed) + 1, jobs.len());
                }
            });
        }
    });
    let mut report = report.into_inner().unwrap_or_else(|e| e.into_inner());
    // In the photos' order, whichever finished first.
    report.failed.sort_by(|a, b| a.0.cmp(&b.0));
    report.warnings.sort();
    report.not_rendered.sort();
    report.warnings.extend(batch.save());
    report.stopped = finished.load(Ordering::Relaxed) < jobs.len();
    report.seconds = start.elapsed().as_secs_f64();
    report
}

enum Outcome {
    Skipped,
    /// Bytes read, bytes written, and what of the edit failed to render.
    Written(u64, u64, Vec<String>),
    Failed(String),
}

/// What a run shares between its workers: the markers of the folders it
/// writes into, and the names it has planned or taken.
struct Batch {
    skip_existing: bool,
    /// [`settings_hash`] of the export.
    settings: String,
    markers: Mutex<HashMap<PathBuf, (Marker, bool)>>,
    taken: Mutex<HashSet<String>>,
    /// The run's own photos, which no output may replace.
    sources: HashSet<String>,
}

impl Batch {
    fn new(jobs: &[Job], export: &ExportSettings, skip_existing: bool) -> Batch {
        let mut markers = HashMap::new();
        for dir in jobs.iter().filter_map(|j| j.out.parent()) {
            markers
                .entry(dir.to_path_buf())
                .or_insert_with(|| (Marker::load(dir), false));
        }
        Batch {
            skip_existing,
            settings: settings_hash(export),
            markers: Mutex::new(markers),
            taken: Mutex::new(jobs.iter().map(|j| clash_key(&j.out)).collect()),
            // A virtual copy's photo is a source too.
            sources: (jobs.iter())
                .flat_map(|j| {
                    [&j.source, &amb_engine::source_path(&j.source)].map(|p| full_path(p))
                })
                .collect(),
        }
    }

    /// Whether `out` was made from `source` with this run's settings.
    fn made_here(&self, out: &Path, source: &Path) -> bool {
        let markers = self.markers.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, name) = (out.parent().unwrap_or(Path::new("")), file_name(out));
        markers
            .get(dir)
            .is_some_and(|(m, _)| m.knows(&name, &full_path(source), &self.settings))
    }

    fn record(&self, out: &Path, source: &Path) {
        let mut markers = self.markers.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((m, dirty)) = markers.get_mut(out.parent().unwrap_or(Path::new(""))) {
            let made = Made {
                edit: None,
                source: full_path(source),
                settings: self.settings.clone(),
                file: stamp(out),
            };
            m.record(file_name(out), made);
            *dirty = true;
        }
    }

    /// Write the markers that changed; what could not be written.
    fn save(&self) -> Vec<String> {
        let markers = self.markers.lock().unwrap_or_else(|e| e.into_inner());
        (markers.iter())
            .filter(|(_, (_, dirty))| *dirty)
            .filter_map(|(dir, (m, _))| m.save(dir).err())
            .map(|e| format!("could not note what was exported (skip existing won't know): {e}"))
            .collect()
    }

    /// Where `job` is written, and whether that is over its own earlier file.
    fn place(&self, job: &Job) -> (PathBuf, bool) {
        let dir = job.out.parent().unwrap_or(Path::new(""));
        let stem = job.out.file_stem().unwrap_or_default().to_string_lossy();
        let ext = job.out.extension().unwrap_or_default().to_string_lossy();
        let settings = self.skip_existing.then_some(self.settings.as_str());
        let markers = self.markers.lock().unwrap_or_else(|e| e.into_inner());
        let own = markers.get(dir).and_then(|(m, _)| {
            let taken = self.taken.lock().unwrap_or_else(|e| e.into_inner());
            (m.made_from(&full_path(&job.source), &stem, &ext, settings)
                .into_iter())
            .map(|name| dir.join(name))
            .find(|p| {
                m.unchanged(p)
                    && (*p == job.out || !taken.contains(&clash_key(p)))
                    && !self.sources.contains(&full_path(p))
            })
        });
        match own {
            Some(own) => (own, true),
            None if job.out.exists() => (self.other_name(&job.out), false),
            None => (job.out.clone(), false),
        }
    }

    /// A name beside `out` that nothing is on and no job of the run is for.
    fn other_name(&self, out: &Path) -> PathBuf {
        let dir = out.parent().unwrap_or(Path::new(""));
        let stem = out.file_stem().unwrap_or_default().to_string_lossy();
        let ext = out.extension().unwrap_or_default().to_string_lossy();
        let mut taken = self.taken.lock().unwrap_or_else(|e| e.into_inner());
        unique_name(dir, &stem, &ext, &mut taken, true, false)
    }
}

pub(crate) fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn one(job: &Job, batch: &Batch, export: &ExportSettings, render: &Render) -> Outcome {
    // With skip_existing, a file is trusted only when this photo made it
    // with these settings.
    if batch.skip_existing && batch.made_here(&job.out, &job.source) && up_to_date(job) {
        return Outcome::Skipped;
    }
    let (out, over) = batch.place(job);
    // Its own file under another name: its first one was someone else's.
    let own = Job {
        out: out.clone(),
        ..job.clone()
    };
    if batch.skip_existing && over && up_to_date(&own) {
        return Outcome::Skipped;
    }
    let Some(dir) = out.parent() else {
        return Outcome::Failed("no folder to write in".into());
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return Outcome::Failed(format!("{}: {e}", dir.display()));
    }
    let partial = partial_path(&out);
    let written = render(&job.source, &partial, export).and_then(|lacks| {
        if !over && out.exists() {
            return Err(format!(
                "not exported: {} appeared during the run and was kept; run it again",
                out.display()
            ));
        }
        std::fs::rename(&partial, &out).map_err(|e| format!("{}: {e}", out.display()))?;
        Ok(lacks)
    });
    match written {
        Ok(lacks) => {
            batch.record(&out, &job.source);
            let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
            Outcome::Written(
                size(&amb_engine::source_path(&job.source)),
                size(&out),
                lacks,
            )
        }
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            Outcome::Failed(e)
        }
    }
}

/// `.name.partial.ext` beside `out`.
fn partial_path(out: &Path) -> PathBuf {
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    out.with_file_name(format!(".{stem}.{PARTIAL}.{ext}"))
}

/// The output exists and is no older than the photo or its sidecar.
fn up_to_date(job: &Job) -> bool {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(out) = modified(&job.out) else {
        return false;
    };
    let newest = [
        amb_engine::source_path(&job.source),
        amb_engine::sidecar_path(&job.source),
        job.source.clone(),
    ]
    .iter()
    .filter_map(|p| modified(p))
    .max()
    .unwrap_or(SystemTime::UNIX_EPOCH);
    out >= newest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_name_keeps_names_apart() {
        let dir = std::env::temp_dir().join(format!("amb-unique-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut taken = HashSet::new();
        assert_eq!(
            unique_name(&dir, "x", "jpg", &mut taken, false, false),
            dir.join("x.jpg")
        );
        assert_eq!(
            unique_name(&dir, "X", "jpg", &mut taken, false, false),
            dir.join("X-2.jpg")
        );
        std::fs::write(dir.join("y.jpg"), "x").unwrap();
        assert_eq!(
            unique_name(&dir, "y", "jpg", &mut taken, true, false),
            dir.join("y-2.jpg")
        );
        // The smaller copy's name counts too: taken, or on the disk.
        std::fs::write(dir.join("z-small.jpg"), b"a photo").unwrap();
        assert_eq!(
            unique_name(&dir, "z", "jpg", &mut taken, true, true),
            dir.join("z-2.jpg")
        );
        assert_eq!(
            unique_name(&dir, "z-2-small", "jpg", &mut taken, false, false),
            dir.join("z-2-small-2.jpg")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-batch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"photo").unwrap();
    }

    /// A tree: two JPEGs in the root, a raw with its JPEG and a PNG in
    /// `trip/day1`, a JPEG in `trip/day1/deep`, and a text file.
    fn tree(root: &Path) {
        for f in [
            "a.jpg",
            "b.JPG",
            "notes.txt",
            "trip/day1/c.nef",
            "trip/day1/c.jpg",
            "trip/day1/d.png",
            "trip/day1/deep/e.jpg",
        ] {
            touch(&root.join(f));
        }
    }

    fn outs(jobs: &[Job], out: &Path) -> Vec<String> {
        let mut v: Vec<String> = jobs
            .iter()
            .map(|j| {
                j.out
                    .strip_prefix(out)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn plans_a_tree_keeping_its_structure() {
        let (root, out) = (temp("tree"), temp("tree-out"));
        tree(&root);
        let options = Options {
            recursive: true,
            ..Options::default()
        };
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        // The raw stands for its JPEG; the text file is no photo.
        assert_eq!(
            outs(&jobs, &out),
            [
                "a.jpg",
                "b.jpg",
                "trip/day1/c.jpg",
                "trip/day1/d.jpg",
                "trip/day1/deep/e.jpg"
            ]
        );
        assert!(jobs.iter().any(|j| j.folder == "trip/day1/deep"));
        assert!(jobs.iter().any(|j| j.source.ends_with("c.nef")));
        assert!(!jobs.iter().any(|j| j.source.ends_with("c.jpg")));
    }

    #[test]
    fn without_recursive_only_the_folders_own_photos() {
        let (root, out) = (temp("flat1"), temp("flat1-out"));
        tree(&root);
        let jobs = plan(&[root], &out, &Options::default()).unwrap();
        assert_eq!(outs(&jobs, &out), ["a.jpg", "b.jpg"]);
    }

    #[test]
    fn flat_puts_everything_in_one_folder_and_numbers_clashes() {
        let (root, out) = (temp("flat2"), temp("flat2-out"));
        touch(&root.join("x/photo.jpg"));
        touch(&root.join("y/photo.jpg"));
        touch(&root.join("y/Photo.png"));
        let options = Options {
            recursive: true,
            keep_structure: false,
            ..Options::default()
        };
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        // Three photos share the name `photo`: each takes a short hash of
        // its path, so the names do not depend on the rest of the run.
        let names = outs(&jobs, &out);
        assert_eq!(names.len(), 3);
        assert!(names.iter().all(|n| n.to_lowercase().starts_with("photo-")));
        assert_eq!(
            names,
            outs(
                &plan(std::slice::from_ref(&root), &out, &options).unwrap(),
                &out
            )
        );
        // The same plan twice, so a second run finds the same names.
        assert_eq!(
            plan(&[jobs[0].source.parent().unwrap().into()], &out, &options)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn leaves_out_an_output_folder_inside_the_source() {
        let root = temp("inside");
        let out = root.join("small");
        touch(&root.join("a.jpg"));
        touch(&out.join("old.jpg"));
        let options = Options {
            recursive: true,
            ..Options::default()
        };
        let jobs = plan(&[root], &out, &options).unwrap();
        assert_eq!(outs(&jobs, &out), ["a.jpg"]);
    }

    #[test]
    fn refuses_to_write_over_a_photo() {
        let root = temp("same");
        touch(&root.join("a.jpg"));
        let e = plan(std::slice::from_ref(&root), &root, &Options::default()).unwrap_err();
        assert!(e.contains("replace the photo"), "{e}");
    }

    #[test]
    fn a_single_file_goes_straight_into_the_folder() {
        let (root, out) = (temp("file"), temp("file-out"));
        tree(&root);
        let jobs = plan(&[root.join("a.jpg")], &out, &Options::default()).unwrap();
        assert_eq!(outs(&jobs, &out), ["a.jpg"]);
        assert!(plan(&[root.join("notes.txt")], &out, &Options::default()).is_err());
        assert!(plan(&[root.join("nope.jpg")], &out, &Options::default()).is_err());
    }

    /// Writes a file of `n` bytes; fails for a photo called "bad".
    fn fake(source: &Path, out: &Path, _: &ExportSettings) -> Result<Vec<String>, String> {
        if source.file_stem().is_some_and(|s| s == "bad") {
            return Err("cannot read it".into());
        }
        std::fs::write(out, b"small").map_err(|e| e.to_string())?;
        Ok(Vec::new())
    }

    #[test]
    fn runs_reports_and_skips_what_is_done() {
        let (root, out) = (temp("run"), temp("run-out"));
        for f in ["a.jpg", "sub/b.jpg", "sub/bad.jpg"] {
            touch(&root.join(f));
        }
        let options = Options {
            recursive: true,
            skip_existing: true,
            ..Options::default()
        };
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let heard = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let report = run(
            &jobs,
            &options,
            &fake,
            &|_, _| {
                heard.fetch_add(1, Ordering::Relaxed);
            },
            &stop,
        );
        assert_eq!(
            (report.done, report.skipped, report.failed.len()),
            (2, 0, 1)
        );
        assert!(report.failed[0].0.ends_with("bad.jpg") && report.failed[0].1.contains("read"));
        assert_eq!((report.bytes_in, report.bytes_out), (10, 10));
        assert_eq!(heard.load(Ordering::Relaxed), 3);
        assert!(out.join("sub/b.jpg").is_file() && !out.join("sub/bad.jpg").exists());
        // No partial file is left behind.
        assert!(!out.join("sub/.bad.partial.jpg").exists());
        // Again: the two done are skipped, the failure is tried again.
        let again = run(&jobs, &options, &fake, &|_, _| {}, &stop);
        assert_eq!((again.done, again.skipped, again.failed.len()), (0, 2, 1));
    }

    #[test]
    fn a_changed_photo_or_edit_is_exported_again() {
        let (root, out) = (temp("fresh"), temp("fresh-out"));
        touch(&root.join("a.jpg"));
        let options = Options {
            skip_existing: true,
            ..Options::default()
        };
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let stop = AtomicBool::new(false);
        assert_eq!(run(&jobs, &options, &fake, &|_, _| {}, &stop).done, 1);
        assert!(up_to_date(&jobs[0]));
        // The edit changes after the export.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(amb_engine::sidecar_path(&jobs[0].source), b"<x/>").unwrap();
        assert!(!up_to_date(&jobs[0]));
        assert_eq!(run(&jobs, &options, &fake, &|_, _| {}, &stop).done, 1);
    }

    #[test]
    fn stop_ends_the_run_early() {
        let (root, out) = (temp("stop"), temp("stop-out"));
        for i in 0..20 {
            touch(&root.join(format!("{i:02}.jpg")));
        }
        let options = Options::default();
        let jobs = plan(&[root], &out, &options).unwrap();
        let stop = AtomicBool::new(false);
        let report = run(
            &jobs,
            &options,
            &fake,
            &|done, _| {
                if done >= 4 {
                    stop.store(true, Ordering::Relaxed);
                }
            },
            &stop,
        );
        assert!(report.stopped);
        assert!(report.done >= 4 && report.done < 20, "{}", report.done);
    }

    #[test]
    fn a_panic_in_one_photo_fails_that_photo_only() {
        let (root, out) = (temp("panic"), temp("panic-out"));
        for f in ["a.jpg", "boom.jpg", "c.jpg"] {
            touch(&root.join(f));
        }
        let options = Options::default();
        let jobs = plan(&[root], &out, &options).unwrap();
        let render = |src: &Path, out: &Path, e: &ExportSettings| {
            if src.ends_with("boom.jpg") {
                panic!("bad raw");
            }
            fake(src, out, e)
        };
        let report = run(
            &jobs,
            &options,
            &render,
            &|_, _| {},
            &AtomicBool::new(false),
        );
        assert_eq!((report.done, report.failed.len()), (2, 1));
        assert!(report.failed[0].1.contains("crashed"));
    }

    #[test]
    fn skip_existing_trusts_only_files_made_with_these_settings() {
        let (root, out) = (temp("marker"), temp("marker-out"));
        touch(&root.join("a.jpg"));
        touch(&root.join("b.jpg"));
        std::fs::write(out.join("b.jpg"), b"someone else's").unwrap();
        let mut options = Options {
            skip_existing: true,
            ..Options::default()
        };
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let stop = AtomicBool::new(false);
        // b.jpg was not made by us: it stays and the export takes another name.
        let first = run(&jobs, &options, &fake, &|_, _| {}, &stop);
        assert_eq!((first.done, first.skipped), (2, 0));
        assert_eq!(std::fs::read(out.join("b.jpg")).unwrap(), b"someone else's");
        assert!(out.join("b-2.jpg").is_file());
        // Same settings again: both are skipped, b by its second name (Z1-240).
        assert_eq!(run(&jobs, &options, &fake, &|_, _| {}, &stop).skipped, 2);
        // Other settings: neither is skipped and the old files stay.
        options.export.quality = 40;
        let again = run(&jobs, &options, &fake, &|_, _| {}, &stop);
        assert_eq!((again.done, again.skipped), (2, 0));
        assert!(out.join("a-2.jpg").is_file() && out.join("a.jpg").is_file());
    }

    #[test]
    fn without_skip_existing_only_its_own_unchanged_file_is_replaced() {
        let (root, out) = (temp("over"), temp("over-out"));
        touch(&root.join("a.jpg"));
        touch(&root.join("b.jpg"));
        std::fs::write(out.join("b.jpg"), b"an original").unwrap();
        let options = Options::default();
        let jobs = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let go = || run(&jobs, &options, &fake, &|_, _| {}, &AtomicBool::new(false));
        let names = || {
            let all = std::fs::read_dir(&out).unwrap().flatten();
            let mut all: Vec<_> = all.map(|e| file_name(&e.path())).collect();
            all.sort();
            all
        };
        // Twice: the second run writes over the first's files, no new names.
        for _ in 0..2 {
            assert_eq!(go().done, 2);
            assert_eq!(std::fs::read(out.join("b.jpg")).unwrap(), b"an original");
            assert_eq!(names(), [".amb-export.json", "a.jpg", "b-2.jpg", "b.jpg"]);
        }
        // An export changed in another program is kept too.
        std::fs::write(out.join("a.jpg"), b"retouched by hand").unwrap();
        assert_eq!(go().done, 2);
        assert_eq!(
            std::fs::read(out.join("a.jpg")).unwrap(),
            b"retouched by hand"
        );
        assert!(out.join("a-2.jpg").is_file());
        // A file that appears while its photo renders is kept as well.
        let late = |s: &Path, o: &Path, e: &ExportSettings| {
            std::fs::write(out.join("c.jpg"), b"came late").unwrap();
            fake(s, o, e)
        };
        touch(&root.join("c.jpg"));
        let jobs = plan(&[root.join("c.jpg")], &out, &options).unwrap();
        let report = run(&jobs, &options, &late, &|_, _| {}, &AtomicBool::new(false));
        assert!(report.failed[0].1.contains("appeared"), "{report:?}");
        assert_eq!(std::fs::read(out.join("c.jpg")).unwrap(), b"came late");
    }

    #[test]
    fn flat_names_do_not_depend_on_the_other_photos_of_the_run() {
        let (root, out) = (temp("flatname"), temp("flatname-out"));
        touch(&root.join("x/photo.jpg"));
        touch(&root.join("y/photo.jpg"));
        let options = Options {
            keep_structure: false,
            recursive: true,
            ..Options::default()
        };
        let both = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let names: Vec<_> = both.iter().map(|j| j.out.clone()).collect();
        assert_ne!(names[0], names[1]);
        assert!(names.iter().all(|n| n.file_name().unwrap() != "photo.jpg"));
        // Run 2 has only y: its name is not run 1's name for x, and not
        // the one it had for y either (no clash now, so it is plain).
        let only_y = plan(&[root.join("y")], &out, &options).unwrap();
        assert!(!names.contains(&only_y[0].out));
        // Run 1 again: the same names.
        let again = plan(std::slice::from_ref(&root), &out, &options).unwrap();
        let again: Vec<_> = again.iter().map(|j| j.out.clone()).collect();
        assert_eq!(names, again);
    }
}
