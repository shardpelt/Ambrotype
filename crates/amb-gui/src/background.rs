// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeping the library indexed while the editor runs, and making the
//! thumbnails the grid will want ahead of time. One thread: a first run
//! shortly after start, then one every half hour. Each run indexes the
//! library folders that can be reached (one at a time), then fills the
//! thumbnail cache, newest photos first. The manual Index and this loop
//! share one guard, so two runs never overlap.

use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Wait this long after start before the first run, so the first photo opens first.
const FIRST_RUN_DELAY: Duration = Duration::from_secs(20);
/// Time between runs.
const REPEAT_EVERY: Duration = Duration::from_secs(30 * 60);
/// The fill stops when the thumbnail cache is this share of its limit,
/// leaving room for the thumbnails of what is being looked at.
const PREFETCH_SHARE: f64 = 0.9;
/// Rest between two thumbnails, so the editor stays quick (ms).
const PREFETCH_PAUSE_MS: u64 = 30;
/// Progress events to the page come at most this often (ms).
const PROGRESS_EVERY_MS: u128 = 200;

/// Whether the library folders are being indexed now (one run at a time).
static INDEXING: AtomicBool = AtomicBool::new(false);

/// An index is running.
pub(crate) fn indexing() -> bool {
    INDEXING.load(Ordering::Relaxed)
}

/// Takes the one index slot; false when a run already has it. A run that
/// took it must end with [`run_index`], which gives it back.
pub(crate) fn try_claim() -> bool {
    !INDEXING.swap(true, Ordering::SeqCst)
}

#[derive(Clone, Serialize)]
struct IndexProgress {
    folder: PathBuf,
    done: usize,
    total: usize,
    /// The loop is indexing, not the person: the page shows it quietly.
    background: bool,
}

#[derive(Clone, Serialize)]
struct IndexDone {
    folder: PathBuf,
    #[serde(flatten)]
    result: amb_library::catalog::Indexed,
    background: bool,
}

#[derive(Clone, Serialize)]
struct IndexFinished {
    background: bool,
}

/// Index each of `roots` in turn (after [`try_claim`]): progress as
/// `index-progress`, each folder's result as `index-done`, and
/// `index-finished` at the end, which also frees the slot.
pub(crate) fn run_index(app: &tauri::AppHandle, roots: Vec<PathBuf>, background: bool) {
    use tauri::Emitter;
    for root in roots {
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let progress = |done, total| {
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if done == total || last.elapsed().as_millis() > PROGRESS_EVERY_MS {
                *last = std::time::Instant::now();
                let _ = app.emit(
                    "index-progress",
                    IndexProgress {
                        folder: root.clone(),
                        done,
                        total,
                        background,
                    },
                );
            }
        };
        match folder::catalog().index(&root, &progress) {
            Ok(result) => {
                let _ = app.emit(
                    "index-done",
                    IndexDone {
                        folder: root.clone(),
                        result,
                        background,
                    },
                );
            }
            Err(e) => eprintln!("indexing {}: {e}", root.display()),
        }
    }
    INDEXING.store(false, Ordering::SeqCst);
    let _ = app.emit("index-finished", IndexFinished { background });
}

/// The roots that can be reached now; an unplugged drive is left for later.
fn reachable(roots: Vec<PathBuf>, is_dir: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    roots.into_iter().filter(|r| is_dir(r)).collect()
}

/// The photos (path, offline) whose thumbnail isn't cached yet, in the
/// order given; photos on an unplugged drive can't be made.
fn missing_thumbnails(
    photos: impl Iterator<Item = (PathBuf, bool)>,
    cached: impl Fn(&Path) -> bool,
) -> impl Iterator<Item = PathBuf> {
    photos
        .filter(move |(path, offline)| !offline && !cached(path))
        .map(|(path, _)| path)
}

/// Whether the cache, at `used` bytes, has room for more of the fill.
fn has_room(used: u64, limit: u64) -> bool {
    (used as f64) < limit as f64 * PREFETCH_SHARE
}

/// The bytes the files directly in `dir` take.
fn dir_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()))
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Make the missing thumbnails of the catalogue's photos, newest first,
/// until the cache is nearly full or `wanted` says the setting went off.
fn prefetch(cache: &Path, wanted: impl Fn() -> bool) {
    let photos = folder::catalog()
        .all()
        .into_iter()
        .map(|e| (e.path, e.offline));
    let mut used = dir_bytes(cache);
    let todo = missing_thumbnails(photos, |p| {
        folder::thumbnail_cached(p, folder::THUMB_EDGE, cache)
    });
    for path in todo {
        if !wanted() || !has_room(used, folder::THUMB_CACHE_BYTES) {
            return;
        }
        if let Ok(jpeg) = folder::thumbnail(&path, folder::THUMB_EDGE, Some(cache)) {
            used += jpeg.len() as u64;
        }
        std::thread::sleep(Duration::from_millis(PREFETCH_PAUSE_MS));
    }
}

/// One pass: index, then fill thumbnails, each as the settings allow.
fn run_once(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let (index, thumbs) = state
        .prefs(|p| (p.background.auto_index, p.background.prefetch_thumbnails))
        .unwrap_or((false, false));
    if index {
        if let Ok(file) = commands::catalog::roots_file(app) {
            let roots = reachable(amb_library::roots::load(&file), |p| p.is_dir());
            // A manual Index may be running: this pass leaves indexing to it.
            if !roots.is_empty() && try_claim() {
                run_index(app, roots, true);
            }
        }
    }
    if thumbs {
        let Ok(cache) = app.path().app_cache_dir().map(|d| d.join("thumbnails")) else {
            return;
        };
        let app = app.clone();
        prefetch(&cache, move || {
            app.state::<AppState>()
                .prefs(|p| p.background.prefetch_thumbnails)
                .unwrap_or(false)
        });
    }
}

/// Start the loop (not in a UI test run, which must stay as it is
/// scripted). It reads the settings each pass, so turning them off stops it.
pub(crate) fn start(app: tauri::AppHandle) {
    if uitest::current().is_some() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_RUN_DELAY);
        loop {
            run_once(&app);
            std::thread::sleep(REPEAT_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unplugged_roots_are_left_out() {
        let roots = vec![PathBuf::from("/here"), PathBuf::from("/gone")];
        let got = reachable(roots, |p| p == Path::new("/here"));
        assert_eq!(got, [PathBuf::from("/here")]);
    }

    #[test]
    fn only_photos_without_a_thumbnail_on_a_reachable_drive_are_made() {
        let photos = vec![
            (PathBuf::from("a.dng"), false),
            (PathBuf::from("b.dng"), false),
            (PathBuf::from("c.dng"), true),
            (PathBuf::from("d.dng"), false),
        ];
        let have = [PathBuf::from("b.dng")];
        let got: Vec<_> =
            missing_thumbnails(photos.into_iter(), |p| have.iter().any(|h| h == p)).collect();
        assert_eq!(got, [PathBuf::from("a.dng"), PathBuf::from("d.dng")]);
    }

    #[test]
    fn the_fill_stops_at_ninety_percent_of_the_limit() {
        assert!(has_room(0, 1000));
        assert!(has_room(899, 1000));
        assert!(!has_room(900, 1000));
        assert!(!has_room(2000, 1000));
    }

    #[test]
    fn the_cache_size_counts_its_files() {
        let dir = std::env::temp_dir().join(format!("amb-bg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("b.jpg"), [0u8; 5]).unwrap();
        assert_eq!(dir_bytes(&dir), 15);
        assert_eq!(dir_bytes(&dir.join("none")), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
