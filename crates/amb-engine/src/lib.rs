// SPDX-License-Identifier: GPL-3.0-or-later
//! Ambrotype processing engine, v0.
//!
//! A first end-to-end path: decode a raw ([`raw`]), develop it in linear
//! ProPhoto with white balance, Exposure, the Basic tone sliders ([`tone`]),
//! colour sliders ([`color`]) and curves ([`pipeline`]), and
//! write sRGB output ([`output`]). The full tiled, GPU-backed graph described in
//! docs/SCOPE.md §9 replaces this incrementally; this crate fixes the colour
//! maths and gives the calibration harness something to compare against.

/// The most pixels one picture we make may have: 512 megapixels, as
/// Lightroom Classic allows (owner's choice, 2026-12-01). About 6 GB as f32
/// RGB, and making one takes several times that: an export asks first whether
/// so much is free (`amb-export`'s `memory.rs`). Panoramas are scaled to fit
/// and exports refuse more (`amb_export::check_pixels`).
pub const MAX_PIXELS: u64 = 512_000_000;

pub mod ai_free;
pub(crate) mod base_curve;
pub mod brush;
pub mod buffer;
pub mod calibration;
pub(crate) mod camera_colour;
pub mod color;
pub mod crop;
pub mod curve;
mod decode;
pub use decode::guarded;
pub mod dehaze;
pub mod detail;
pub mod dng_opcodes;
pub mod dust;
pub mod effects;
pub mod fade;
pub mod filters;
pub mod flat_field;
pub mod focus;
pub mod glow;
pub mod grading;
pub mod highlights;
pub mod lens;
pub mod local;
pub mod local_tone;
pub mod looks;
pub mod lut;
pub mod maker_lens;
pub mod mask;
pub mod matching;
pub(crate) mod math;
pub mod merge;
pub mod mixer;
pub mod negative;
pub mod orientation;
pub mod output;
pub mod pano;
pub mod pipeline;
pub mod plan;
pub mod plugin_effects;
pub mod point_color;
pub mod primaries;
pub mod profile;
pub mod raster;
pub mod raw;
pub mod raw_denoise;
pub mod rcd;
pub mod red_eye;
pub mod retouch;
pub mod rolloff;
pub mod scopes;
pub mod sony;
pub mod stats;
pub mod subject;
pub mod table_plans;
pub(crate) mod tiff_tags;
pub mod tone;
pub mod transform;
pub mod upright;
pub mod xtrans;

/// Where a photo's edits are kept. A raw follows Lightroom: `photo.nef` →
/// `photo.xmp`. A rendered image keeps its extension, `photo.jpg` →
/// `photo.jpg.xmp`, so a JPEG shot next to a raw of the same name never
/// shares the raw's sidecar. (Lightroom writes JPEG edits into the JPEG
/// itself; we read those but don't write into the file.)
///
/// A virtual copy ([`virtual_copy_of`]) is its own sidecar.
pub fn sidecar_path(photo: &std::path::Path) -> std::path::PathBuf {
    if virtual_copy_of(photo).is_some() {
        return photo.to_path_buf();
    }
    if raster::is_raster(photo) {
        let mut name = photo.as_os_str().to_owned();
        name.push(".xmp");
        name.into()
    } else {
        photo.with_extension("xmp")
    }
}

/// A photo's edits as sidecar XMP: its sidecar (an empty one counts as
/// none), or what a Lightroom catalogue opened in place knows of it when
/// that changed after the sidecar ([`amb_presets::linked`]).
pub fn sidecar_text(photo: &std::path::Path) -> Option<String> {
    amb_presets::linked::text(&sidecar_path(photo))
}

/// [`sidecar_text`] for code that writes the sidecar back: a sidecar that
/// exists but can't be read is an error, never "none", and so is a
/// catalogue that may know the photo and can't be read now
/// ([`amb_presets::linked::unknown`]).
pub fn sidecar_read(photo: &std::path::Path) -> std::io::Result<Option<String>> {
    amb_presets::linked::read(&sidecar_path(photo))
}

/// The size and modified time (nanoseconds) of what [`sidecar_text`]
/// reads, to tell when it changed; `None` when there's nothing.
pub fn sidecar_stamp(photo: &std::path::Path) -> Option<(i64, i64)> {
    amb_presets::linked::stamp(&sidecar_path(photo))
}

/// A virtual copy: a second edit of a photo, kept as its own sidecar next
/// to it, `IMG_0001.copy-2.xmp` for `IMG_0001.nef` (`photo.jpg.copy-2.xmp`
/// for `photo.jpg`). Lightroom reads only `IMG_0001.xmp`, so it doesn't see
/// copies. Returns the photo the copy belongs to and the copy's number, or
/// `None` when `path` isn't a copy (no such photo next to it).
pub fn virtual_copy_of(path: &std::path::Path) -> Option<(std::path::PathBuf, u32)> {
    let (dir, base, n) = copy_parts(path)?;
    // A rendered image needs no listing.
    if let Some(direct) = raster_base(dir, base) {
        return Some((direct, n));
    }
    cached_raw(dir, base).map(|p| (p, n))
}

/// A folder's raws as last listed, for [`cached_raw`].
struct Listing {
    /// The folder's modified time when it was listed.
    dir_mtime: std::time::SystemTime,
    /// When the listing was made.
    listed_at: std::time::SystemTime,
    raws: std::collections::HashMap<String, std::path::PathBuf>,
}

/// Seconds a listing must be newer than its folder's mtime to be trusted
/// as complete: FAT and exFAT store mtimes in 2 s steps, so an entry added
/// in the same step as the listing leaves the mtime unchanged.
const RACY_SECS: u64 = 2;
/// Folders whose listing is kept. Only folders with copies are listed.
const MAX_CACHED_FOLDERS: usize = 256;

static RAW_LISTINGS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Listing>>,
> = std::sync::LazyLock::new(Default::default);

/// The raw named `base` in `dir`, from a listing kept while the folder is
/// unchanged. A folder's mtime changes when an entry is added, removed or
/// renamed, which is all [`raw_names`] reads, so it tells when the listing
/// is stale. Every caller shares it: a folder with many copies is listed
/// once, not once per copy.
fn cached_raw(dir: &std::path::Path, base: &str) -> Option<std::path::PathBuf> {
    let Some(dir_mtime) = std::fs::metadata(dir).and_then(|m| m.modified()).ok() else {
        return raw_names(dir).get(base).cloned();
    };
    let lock = || RAW_LISTINGS.lock().unwrap_or_else(|e| e.into_inner());
    let cached = lock()
        .get(dir)
        .filter(|l| l.dir_mtime == dir_mtime)
        .map(|l| {
            let settled = l.listed_at >= dir_mtime + std::time::Duration::from_secs(RACY_SECS);
            (l.raws.get(base).cloned(), settled)
        });
    match cached {
        // A listing in the folder's last clock step may hold a raw removed
        // or renamed in that same step, so the raw is checked (one stat).
        Some((Some(p), settled)) if settled || p.is_file() => return Some(p),
        Some((None, true)) => return None,
        _ => {}
    }
    // Listed outside the lock: a slow disk must not hold up other folders.
    let raws = raw_names(dir);
    let found = raws.get(base).cloned();
    let mut map = lock();
    if map.len() >= MAX_CACHED_FOLDERS && !map.contains_key(dir) {
        map.clear();
    }
    map.insert(
        dir.to_path_buf(),
        Listing {
            dir_mtime,
            listed_at: std::time::SystemTime::now(),
            raws,
        },
    );
    found
}

/// The raws of `dir` by file stem. The raw's name is read from the folder,
/// not guessed: on a case-insensitive disk (macOS, Windows) `IMG.nef` would
/// also "exist" for `IMG.NEF`.
fn raw_names(dir: &std::path::Path) -> std::collections::HashMap<String, std::path::PathBuf> {
    let mut out = std::collections::HashMap::new();
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = p.path();
        let is_raw = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| raw::RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()).filter(|_| is_raw) {
            if p.is_file() {
                out.entry(stem.to_string()).or_insert(p);
            }
        }
    }
    out
}

/// The folder, base name and number of a `<base>.copy-N.xmp` path.
fn copy_parts(path: &std::path::Path) -> Option<(&std::path::Path, &str, u32)> {
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_suffix(".xmp")
        .or_else(|| name.strip_suffix(".XMP"))?;
    let (base, n) = stem.rsplit_once(".copy-")?;
    let n: u32 = n.parse().ok().filter(|n| *n >= 2)?;
    Some((path.parent()?, base, n))
}

/// A rendered image keeps its extension in the base name.
fn raster_base(dir: &std::path::Path, base: &str) -> Option<std::path::PathBuf> {
    let direct = dir.join(base);
    (raster::is_raster(&direct) && direct.is_file()).then_some(direct)
}

/// The image file to decode for `photo`: the photo itself, or for a
/// virtual copy the photo it belongs to.
pub fn source_path(photo: &std::path::Path) -> std::path::PathBuf {
    virtual_copy_of(photo).map_or_else(|| photo.to_path_buf(), |(p, _)| p)
}

/// The `.copy-N.xmp` names `photo`'s next virtual copy may take, from 2.
fn copy_candidates(photo: &std::path::Path) -> impl Iterator<Item = std::path::PathBuf> {
    let source = source_path(photo);
    let base = if raster::is_raster(&source) {
        source.file_name()
    } else {
        source.file_stem()
    }
    .unwrap_or_default()
    .to_string_lossy()
    .into_owned();
    let dir = source
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    (2..).map(move |n| dir.join(format!("{base}.copy-{n}.xmp")))
}

/// Where a new virtual copy of `photo` (or of the photo a copy belongs
/// to) would go: the next free `.copy-N.xmp`, from 2. Reserves nothing: for
/// a dry run. [`new_virtual_copy_path`] is the one that makes a copy.
pub fn next_virtual_copy_path(photo: &std::path::Path) -> std::path::PathBuf {
    copy_candidates(photo)
        .find(|p| !p.exists())
        .expect("some copy number is free")
}

/// Where a new virtual copy of `photo` goes, reserved: the next free
/// `.copy-N.xmp` is created empty, so two callers at once get two names; the
/// caller's atomic write replaces it.
pub fn new_virtual_copy_path(photo: &std::path::Path) -> std::path::PathBuf {
    copy_candidates(photo)
        .find(|p| {
            let made = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(p);
            // Any other error (a read-only folder) ends the search here: the
            // caller's own write then says what is wrong.
            !matches!(&made, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
        })
        .expect("some copy number is free")
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("decode failed: {0}")]
    Decode(String),
    #[error("unsupported input: {0}")]
    Unsupported(String),
    #[error("output failed: {0}")]
    Output(String),
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn two_new_copies_never_share_a_name() {
        let dir = std::env::temp_dir().join(format!("amb-copies-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("IMG_9.NEF");
        std::fs::write(&raw, b"raw").unwrap();
        // Nothing is written between the calls: the name itself is reserved.
        let (a, b) = (new_virtual_copy_path(&raw), new_virtual_copy_path(&raw));
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_without_copies_is_never_listed_for_them() {
        let dir = std::env::temp_dir().join(format!("amb-copies-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (raw, copy) = (dir.join("A.NEF"), dir.join("A.copy-2.xmp"));
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&copy, b"x").unwrap();
        let listed = || RAW_LISTINGS.lock().unwrap().contains_key(&dir);
        assert_eq!(virtual_copy_of(&raw), None);
        assert!(!listed());
        assert_eq!(virtual_copy_of(&copy), Some((raw, 2)));
        assert!(listed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_raw_that_appears_after_a_lookup_is_found() {
        let dir = std::env::temp_dir().join(format!("amb-copies-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (raw, copy) = (dir.join("L.NEF"), dir.join("L.copy-2.xmp"));
        std::fs::write(&copy, b"x").unwrap();
        assert_eq!(virtual_copy_of(&copy), None);
        std::fs::write(&raw, b"raw").unwrap();
        assert_eq!(virtual_copy_of(&copy), Some((raw, 2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_raw_that_goes_away_ends_its_copies() {
        let dir = std::env::temp_dir().join(format!("amb-copies-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (raw, copy) = (dir.join("G.NEF"), dir.join("G.copy-2.xmp"));
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&copy, b"x").unwrap();
        assert_eq!(virtual_copy_of(&copy), Some((raw.clone(), 2)));
        std::fs::remove_file(&raw).unwrap();
        assert_eq!(virtual_copy_of(&copy), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A raw removed in the same clock step as the listing leaves the
    /// folder's mtime as it was (FAT, HFS+): the cached raw is not trusted.
    #[test]
    fn a_raw_removed_in_the_listings_clock_step_ends_its_copies() {
        let dir = std::env::temp_dir().join(format!("amb-copies-racy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (raw, copy) = (dir.join("R.NEF"), dir.join("R.copy-2.xmp"));
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&copy, b"x").unwrap();
        assert_eq!(virtual_copy_of(&copy), Some((raw.clone(), 2)));
        let listed = std::fs::metadata(&dir).unwrap().modified().unwrap();
        std::fs::remove_file(&raw).unwrap();
        // A coarse clock: the removal doesn't move the folder's mtime.
        amb_testkit::set_folder_time(&dir, listed).unwrap();
        assert_eq!(virtual_copy_of(&copy), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn virtual_copies_point_at_their_photo() {
        let dir = std::env::temp_dir().join(format!("amb-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("IMG_1.NEF");
        let jpg = dir.join("phone.jpg");
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&jpg, b"jpg").unwrap();
        let copy = new_virtual_copy_path(&raw);
        assert_eq!(copy, dir.join("IMG_1.copy-2.xmp"));
        std::fs::write(&copy, b"").unwrap();
        assert_eq!(virtual_copy_of(&copy), Some((raw.clone(), 2)));
        assert_eq!(new_virtual_copy_path(&copy), dir.join("IMG_1.copy-3.xmp"));
        assert_eq!(sidecar_path(&copy), copy);
        assert_eq!(source_path(&copy), raw);
        assert_eq!(sidecar_path(&raw), dir.join("IMG_1.xmp"));
        let jcopy = new_virtual_copy_path(&jpg);
        assert_eq!(jcopy, dir.join("phone.jpg.copy-2.xmp"));
        assert_eq!(virtual_copy_of(&jcopy), Some((jpg, 2)));
        // The raw's name comes back as it is on disk, whatever its case (on
        // a case-insensitive disk `IMG_2.NEF` would also match `IMG_2.nef`).
        let lower = dir.join("IMG_2.nef");
        std::fs::write(&lower, b"raw").unwrap();
        assert_eq!(
            virtual_copy_of(&dir.join("IMG_2.copy-2.xmp")),
            Some((lower, 2))
        );
        // Not copies: a plain sidecar, number 1, or no photo next to it.
        assert!(virtual_copy_of(&dir.join("IMG_1.xmp")).is_none());
        assert!(virtual_copy_of(&dir.join("IMG_1.copy-1.xmp")).is_none());
        assert!(virtual_copy_of(&dir.join("other.copy-2.xmp")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
