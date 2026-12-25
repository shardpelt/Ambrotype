// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeping the library indexed while the editor runs, and making the
//! thumbnails the grid will want ahead of time. One thread: a first run
//! shortly after start, then one every half hour. Each run indexes the
//! library folders that can be reached (one at a time), then fills the
//! thumbnail cache, newest photos first. The manual Index and this loop
//! share one guard, so two runs never overlap.

use crate::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

/// The one index slot, held by a run; dropping it (also when the run panics)
/// gives the slot back, so a bad file can't leave Index stuck.
pub(crate) struct IndexClaim(());

impl Drop for IndexClaim {
    fn drop(&mut self) {
        INDEXING.store(false, Ordering::SeqCst);
    }
}

/// Takes the one index slot; `None` when a run already has it. Pass the
/// claim to [`run_index`].
pub(crate) fn try_claim() -> Option<IndexClaim> {
    (!INDEXING.swap(true, Ordering::SeqCst)).then_some(IndexClaim(()))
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

/// Run `f`, logging a panic (a crafted file can trip a decoder) instead of
/// letting it end the thread. False when it panicked.
fn survives(what: &str, f: impl FnOnce()) -> bool {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
    if !ok {
        eprintln!("{what}: stopped by an unexpected error; going on");
    }
    ok
}

/// Index each of `roots` in turn (after [`try_claim`]): progress as
/// `index-progress`, each folder's result as `index-done`, and
/// `index-finished` at the end, which also frees the slot. A folder that
/// panics is skipped.
pub(crate) fn run_index(
    app: &tauri::AppHandle,
    roots: Vec<PathBuf>,
    background: bool,
    claim: IndexClaim,
) {
    use tauri::Emitter;
    for root in roots {
        survives(&format!("indexing {}", root.display()), || {
            index_root(app, &root, background)
        });
    }
    drop(claim);
    let _ = app.emit("index-finished", IndexFinished { background });
}

/// One folder of a run: progress and result go to the page.
fn index_root(app: &tauri::AppHandle, root: &Path, background: bool) {
    use tauri::Emitter;
    let last = std::sync::Mutex::new(std::time::Instant::now());
    let progress = |done, total| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if done == total || last.elapsed().as_millis() > PROGRESS_EVERY_MS {
            *last = std::time::Instant::now();
            let _ = app.emit(
                "index-progress",
                IndexProgress {
                    folder: root.to_path_buf(),
                    done,
                    total,
                    background,
                },
            );
        }
    };
    match folder::catalog().index(root, &progress) {
        Ok(result) => {
            let _ = app.emit(
                "index-done",
                IndexDone {
                    folder: root.to_path_buf(),
                    result,
                    background,
                },
            );
        }
        Err(e) => eprintln!("indexing {}: {e}", root.display()),
    }
}

/// The roots that can be reached now; an unplugged drive is left for later.
fn reachable(roots: Vec<PathBuf>, is_dir: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    roots.into_iter().filter(|r| is_dir(r)).collect()
}

/// The photos (path, offline) whose thumbnail isn't cached yet, in the
/// order given; photos on an unplugged drive can't be made.
fn missing_thumbnails<'a>(
    photos: impl Iterator<Item = (PathBuf, bool)> + 'a,
    cached: impl Fn(&Path) -> bool + 'a,
    failed: &'a HashSet<PathBuf>,
) -> impl Iterator<Item = PathBuf> + 'a {
    photos
        .filter(move |(path, offline)| !offline && !failed.contains(path) && !cached(path))
        .map(|(path, _)| path)
}

/// Whether the catalogue changed since the last full pass (`last` is its
/// counter then, `u64::MAX` before the first pass).
fn catalogue_changed(now: u64, last: &AtomicU64) -> bool {
    last.load(Ordering::Relaxed) != now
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

/// Files whose thumbnail failed this session (corrupt, an unsupported
/// camera): the fill doesn't decode them again every pass.
static FAILED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
/// The catalogue's change count at the end of the last full pass.
static LAST_PASS: AtomicU64 = AtomicU64::new(u64::MAX);

/// The one thread the fill renders on, so a raw with no embedded preview
/// (a full decode) doesn't take the cores the editor's previews need.
fn fill_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(1).build().ok())
        .as_ref()
}

/// The size of `path`'s thumbnail from `make`. When that fails, by an error
/// or a panic, the photo goes into [`FAILED`].
fn make_once<E>(path: &Path, make: impl FnOnce() -> Result<Vec<u8>, E>) -> u64 {
    let mut made = None;
    survives(&format!("thumbnail of {}", path.display()), || {
        made = make().ok().map(|jpeg| jpeg.len() as u64);
    });
    if made.is_none() {
        locked(&FAILED)
            .get_or_insert_with(HashSet::new)
            .insert(path.to_path_buf());
    }
    made.unwrap_or(0)
}

/// Make the missing thumbnails of the catalogue's photos, newest first,
/// until the cache is nearly full or `wanted` says the setting went off.
/// A pass is skipped when the catalogue hasn't changed since the last full one.
fn prefetch(cache: &Path, wanted: impl Fn() -> bool) {
    let catalog = folder::catalog();
    let seen = catalog.changes();
    if !catalogue_changed(seen, &LAST_PASS) {
        return;
    }
    let photos = catalog.all().into_iter().map(|e| (e.path, e.offline));
    let mut used = dir_bytes(cache);
    let failed = locked(&FAILED).clone().unwrap_or_default();
    let todo = missing_thumbnails(
        photos,
        |p| folder::thumbnail_cached(p, folder::THUMB_EDGE, cache),
        &failed,
    );
    for path in todo {
        if !wanted() {
            return;
        }
        if !has_room(used, folder::THUMB_CACHE_BYTES) {
            break;
        }
        used += make_once(&path, || {
            let make = || folder::thumbnail(&path, folder::THUMB_EDGE, Some(cache));
            fill_pool().map_or_else(make, |pool| pool.install(make))
        });
        std::thread::sleep(Duration::from_millis(PREFETCH_PAUSE_MS));
    }
    LAST_PASS.store(seen, Ordering::Relaxed);
}

/// One pass: index, then fill thumbnails, each as the settings allow.
fn run_once(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let (index, thumbs) = state
        .prefs(|p| (p.background.auto_index, p.background.prefetch_thumbnails))
        .unwrap_or((false, false));
    if index {
        if let Ok(file) = commands::catalog::roots_file(app) {
            let listed = amb_library::roots::load(&file).unwrap_or_else(|e| {
                eprintln!("{e}");
                Vec::new()
            });
            let roots = reachable(listed, |p| p.is_dir());
            // A manual Index may be running: this pass leaves indexing to it.
            if let Some(claim) = try_claim().filter(|_| !roots.is_empty()) {
                run_index(app, roots, true, claim);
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
    fn a_panic_under_the_claim_frees_the_slot() {
        // Other tests don't touch INDEXING, so this is the only user.
        let claim = try_claim().expect("free at start");
        assert!(try_claim().is_none(), "one run at a time");
        let ok = survives("test", move || {
            let _held = claim;
            panic!("a decoder trips");
        });
        assert!(!ok);
        assert!(!indexing());
        drop(try_claim().expect("free again"));
    }

    #[test]
    fn a_photo_whose_thumbnail_panics_is_not_tried_again() {
        let [good, bad, worse] = ["good", "bad", "worse"].map(|n| PathBuf::from(n).join("x.dng"));
        assert_eq!(make_once(&good, || Ok::<_, ()>(vec![0; 7])), 7);
        assert_eq!(make_once(&bad, || Err(())), 0);
        let trips = || -> Result<Vec<u8>, ()> { panic!("a decoder trips") };
        assert_eq!(make_once(&worse, trips), 0);
        let failed = locked(&FAILED).clone().unwrap_or_default();
        assert!(!failed.contains(&good));
        assert!(failed.contains(&bad) && failed.contains(&worse));
    }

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
        let none = HashSet::new();
        let got: Vec<_> =
            missing_thumbnails(photos.into_iter(), |p| have.iter().any(|h| h == p), &none)
                .collect();
        assert_eq!(got, [PathBuf::from("a.dng"), PathBuf::from("d.dng")]);
    }

    #[test]
    fn a_file_that_failed_is_not_tried_again() {
        let photos = vec![
            (PathBuf::from("a.dng"), false),
            (PathBuf::from("bad.dng"), false),
        ];
        let failed: HashSet<PathBuf> = [PathBuf::from("bad.dng")].into();
        let got: Vec<_> = missing_thumbnails(photos.into_iter(), |_| false, &failed).collect();
        assert_eq!(got, [PathBuf::from("a.dng")]);
    }

    #[test]
    fn a_pass_runs_only_when_the_catalogue_changed() {
        let last = AtomicU64::new(u64::MAX);
        assert!(catalogue_changed(0, &last), "the first pass always runs");
        last.store(7, Ordering::Relaxed);
        assert!(!catalogue_changed(7, &last));
        assert!(catalogue_changed(8, &last));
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
