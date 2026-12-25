// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightroom Classic catalogues opened in place: no import, nothing
//! written. The library shows a catalogue's folders and collections, and
//! its photos with their Lightroom edits, ratings, labels, flags and
//! keywords, read from the catalogue (`lrcat`) through
//! [`amb_presets::linked`]: where a photo has no sidecar, or one older than
//! that photo's last change in the catalogue, the catalogue's copy is what is read.
//!
//! It stays in sync both ways, the last change winning: editing a photo
//! here writes its sidecar as usual (starting from the catalogue's edit,
//! with its metadata), and a later change in Lightroom brings the
//! catalogue's back. The catalogue is read again when its file changes
//! (looked at no more than every two seconds), and never written.
//!
//! The list is the user's, beside the library folders:
//!
//! ```json
//! { "format": "ambrotype-lightroom-catalogues/1", "catalogues": ["/Users/me/Pictures/Lightroom/Lightroom Catalog.lrcat"] }
//! ```
//!
//! Virtual copies aren't shown in place (they are files of ours, so they
//! need From Lightroom…), and smart collections are only named.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "ambrotype-lightroom-catalogues/1";

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    format: String,
    catalogues: Vec<PathBuf>,
}

/// Where the editor keeps the list: its config folder.
pub fn default_path() -> Option<PathBuf> {
    Some(
        crate::collections::editor_dir()?
            .parent()?
            .join("lightroom-catalogues.json"),
    )
}

/// The catalogues opened in place, as listed in `file`; none when it doesn't
/// exist. A file that can't be read or parsed is an error, so `add` and
/// `remove` never write over it.
pub fn load(file: &Path) -> Result<Vec<PathBuf>, String> {
    let bad = |e: String| {
        format!(
            "The Lightroom catalogues list ({}) can't be read: {e}. Fix or remove the file, then try again.",
            file.display()
        )
    };
    match amb_presets::files::read_existing(file).map_err(|e| bad(e.to_string()))? {
        None => Ok(Vec::new()),
        Some(t) => serde_json::from_str::<File>(&t)
            .map(|f| f.catalogues)
            .map_err(|e| bad(e.to_string())),
    }
}

fn save(file: &Path, catalogues: &[PathBuf]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&File {
        format: FORMAT.into(),
        catalogues: catalogues.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    amb_presets::files::write_atomic(file, text.as_bytes())
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// A folder of a catalogue's photos, with how many it has there.
#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    pub path: PathBuf,
    pub photos: usize,
}

/// A collection of a catalogue's, by its photos' paths.
#[derive(Debug, Clone, Serialize)]
pub struct Collection {
    pub name: String,
    pub set: Option<String>,
    pub photos: Vec<PathBuf>,
}

/// What a catalogue opened in place holds, as last read.
#[derive(Debug, Clone, Serialize)]
pub struct Opened {
    pub catalogue: PathBuf,
    /// Its file name without `.lrcat`.
    pub name: String,
    pub version: Option<String>,
    /// Photos found where the catalogue says (virtual copies not counted).
    pub photos: usize,
    /// Photos the catalogue lists that aren't there (moved, or a drive
    /// not plugged in).
    pub missing: usize,
    pub folders: Vec<Folder>,
    pub collections: Vec<Collection>,
    pub smart_collections: Vec<String>,
    /// Signs that Lightroom has it open, or that it couldn't be read.
    pub warnings: Vec<String>,
    /// The catalogue file's modified time (nanoseconds) when read.
    #[serde(skip)]
    modified: i64,
    /// Each photo's record (without its texts, which are read from the
    /// catalogue when asked for) and the time (nanoseconds) the catalogue's
    /// copy is from, by its sidecar's path: the photo's own `touchTime`, or
    /// the catalogue file's when it has none.
    #[serde(skip)]
    sidecars: HashMap<PathBuf, (crate::lrcat::Photo, i64)>,
    /// For the sidecars whose folder the catalogue names through a link: the
    /// path with that resolved ([`crate::files::place`]), to the path in
    /// `sidecars`.
    #[serde(skip)]
    resolved: HashMap<PathBuf, PathBuf>,
    /// One read-only connection the texts are read through, so a sidecar
    /// read doesn't open the catalogue (about 70 times slower). It goes
    /// with this state: a reopen makes a new one, and it is replaced when
    /// the catalogue's files change.
    #[serde(skip)]
    db: Option<Arc<Db>>,
}

impl Opened {
    /// The photo whose sidecar is at `place`, a path resolved by
    /// [`crate::files::place`].
    fn at_place(&self, place: &Path) -> Option<&(crate::lrcat::Photo, i64)> {
        self.sidecars
            .get(self.resolved.get(place).map_or(place, PathBuf::as_path))
    }
}

/// The sidecars that have another path once their folder is resolved, by
/// that path. Each folder is looked at once.
fn resolve<'a>(sidecars: impl Iterator<Item = &'a PathBuf>) -> HashMap<PathBuf, PathBuf> {
    let mut folders: HashMap<&Path, Option<PathBuf>> = HashMap::new();
    sidecars
        .filter_map(|sidecar| {
            let (dir, name) = (sidecar.parent()?, sidecar.file_name()?);
            let real = folders.entry(dir).or_insert_with(|| {
                let real = crate::files::place(sidecar).parent()?.to_path_buf();
                (real != dir).then_some(real)
            });
            Some((real.as_ref()?.join(name), sidecar.clone()))
        })
        .collect()
}

/// What the catalogue's files looked like: length and modified time of the
/// `.lrcat`, its `-wal` and its `-journal` (`None` where there is none).
// shortcut: a write that keeps the length inside one modified-time tick (2 s on FAT/exFAT drives) is missed until the next write; compare the SQLite header's change counter if that shows up.
type Stamp = [Option<(u64, SystemTime)>; 3];

fn stamp(catalogue: &Path) -> Stamp {
    ["", "-wal", "-journal"].map(|suffix| {
        let mut name = catalogue.as_os_str().to_owned();
        name.push(suffix);
        let m = std::fs::metadata(PathBuf::from(name)).ok()?;
        Some((m.len(), m.modified().ok()?))
    })
}

/// The kept connection and the [`Stamp`] it was opened at. The connection
/// is `immutable=1`, so it never sees a later write: when the files differ
/// from the stamp it is opened again.
struct Db {
    catalogue: PathBuf,
    conn: Mutex<(rusqlite::Connection, Stamp)>,
}

impl Db {
    fn open(catalogue: &Path) -> Option<Db> {
        // Stamped before opening, so a write during the open shows up next read.
        let at = stamp(catalogue);
        Some(Db {
            catalogue: catalogue.to_path_buf(),
            conn: Mutex::new((crate::lrcat::open_db(catalogue).ok()?, at)),
        })
    }

    /// The photo's two texts, from a connection that matches the files now.
    /// Only the rows are read under the mutex; the caller builds the text.
    fn rows(&self, photo: &crate::lrcat::Photo) -> Option<(Option<String>, Option<String>)> {
        let now = stamp(&self.catalogue);
        let mut g = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if g.1 != now {
            drop(g);
            // Opened outside the mutex; reads meanwhile wait only for the swap.
            let fresh = crate::lrcat::open_db(&self.catalogue).ok()?;
            g = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            if g.1 != now {
                *g = (fresh, now);
            }
        }
        Some(crate::lrcat::photo_rows(&g.0, photo))
    }
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Db")
    }
}

/// Read `catalogue` for showing in place.
pub fn open(catalogue: &Path) -> Result<Opened, String> {
    #[cfg(test)]
    slow::hook(catalogue);
    let modified = amb_presets::linked::file_stamp(catalogue)
        .ok_or_else(|| format!("{}: no such file", catalogue.display()))?
        .1;
    let plan = crate::lrcat::plan(catalogue, &Default::default())?;
    let mut sidecars = HashMap::new();
    let mut folders: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let (mut photos, mut missing) = (0, 0);
    for p in plan.photos {
        // Virtual copies are sidecars of ours: not shown in place.
        if p.sidecar != amb_engine::sidecar_path(&p.photo) {
            continue;
        }
        if p.action == "missing" {
            missing += 1;
            continue;
        }
        photos += 1;
        if let Some(dir) = p.photo.parent() {
            *folders.entry(dir.to_path_buf()).or_default() += 1;
        }
        sidecars.insert(p.sidecar, (p.source, p.touched.unwrap_or(modified)));
    }
    let name = catalogue
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Opened {
        catalogue: catalogue.to_path_buf(),
        name,
        version: plan.version,
        photos,
        missing,
        folders: folders
            .into_iter()
            .map(|(path, photos)| Folder { path, photos })
            .collect(),
        collections: plan
            .collections
            .into_iter()
            .map(|c| Collection {
                name: c.name,
                set: c.set,
                photos: c.photos.into_iter().filter(|p| p.is_file()).collect(),
            })
            .collect(),
        smart_collections: plan.smart_collections,
        warnings: plan.warnings,
        modified,
        resolved: resolve(sidecars.keys()),
        sidecars,
        db: Db::open(catalogue).map(Arc::new),
    })
}

/// How often a catalogue's file is looked at for changes, at most.
const LOOK: Duration = Duration::from_secs(2);

struct Kept {
    looked: Instant,
    /// How long to wait before looking again: [`LOOK`], or as long as the
    /// last reopen took when that was longer, so a big catalogue that
    /// Lightroom keeps writing isn't read again all the time.
    wait: Duration,
    /// Another thread is reading it again; the old state is still served.
    reopening: bool,
    opened: Result<Arc<Opened>, String>,
}

/// Catalogues whose first read is running, and the wake-up for the threads
/// that wait for it. Shared by all lists: one read of a file at a time.
static FIRST: (Mutex<Vec<PathBuf>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

/// Marks a first read as running; dropping it (also on a panic) wakes the waiters.
struct FirstOpen(PathBuf);

impl Drop for FirstOpen {
    fn drop(&mut self) {
        FIRST
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c| *c != self.0);
        FIRST.1.notify_all();
    }
}

/// The catalogues opened in place, read when first asked and again when
/// their files change.
pub struct Catalogues {
    file: PathBuf,
    kept: Mutex<HashMap<PathBuf, Kept>>,
    look: Duration,
    /// The list, as last read from `file`.
    list: Mutex<(Option<Instant>, Vec<PathBuf>)>,
}

impl Catalogues {
    /// The catalogues listed in `file` (see [`default_path`]).
    pub fn new(file: PathBuf) -> Arc<Catalogues> {
        Arc::new(Catalogues {
            file,
            kept: Mutex::new(HashMap::new()),
            look: LOOK,
            list: Mutex::new((None, Vec::new())),
        })
    }

    /// Open `catalogue` in place (it must be one Lightroom can read).
    pub fn add(&self, catalogue: &Path) -> Result<Arc<Opened>, String> {
        let catalogue =
            crate::lrcat::full_path(catalogue).unwrap_or_else(|_| catalogue.to_path_buf());
        let mut list = load(&self.file)?;
        let opened = Arc::new(open(&catalogue)?);
        if !list.contains(&catalogue) {
            list.push(catalogue.clone());
            save(&self.file, &list)?;
            self.changed();
        }
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(
            catalogue,
            Kept {
                looked: Instant::now(),
                wait: self.look,
                reopening: false,
                opened: Ok(opened.clone()),
            },
        );
        Ok(opened)
    }

    /// Stop showing `catalogue`; its photos' sidecars stay as they are.
    pub fn remove(&self, catalogue: &Path) -> Result<(), String> {
        let full = crate::lrcat::full_path(catalogue).unwrap_or_else(|_| catalogue.to_path_buf());
        let mut list = load(&self.file)?;
        list.retain(|c| c != catalogue && *c != full);
        save(&self.file, &list)?;
        self.changed();
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.remove(catalogue);
        kept.remove(&full);
        Ok(())
    }

    /// The catalogues listed (the file read again now and then).
    pub fn listed(&self) -> Vec<PathBuf> {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if list.0.is_none_or(|t| t.elapsed() >= LOOK) {
            *list = (Some(Instant::now()), load(&self.file).unwrap_or_default());
        }
        list.1.clone()
    }

    fn changed(&self) {
        self.list.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
    }

    /// Each catalogue listed, as read now (or why it couldn't be).
    pub fn all(&self) -> Vec<(PathBuf, Result<Arc<Opened>, String>)> {
        self.listed()
            .into_iter()
            .map(|c| {
                let opened = self.get(&c);
                (c, opened)
            })
            .collect()
    }

    /// One catalogue, read again if its file changed. The reading is done
    /// without the lock, so sidecar reads meanwhile get the old state.
    pub fn get(&self, catalogue: &Path) -> Result<Arc<Opened>, String> {
        let mut first = None;
        loop {
            let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(k) = kept.get_mut(catalogue) {
                if k.reopening || k.looked.elapsed() < k.wait {
                    return k.opened.clone();
                }
                k.looked = Instant::now();
                let now = amb_presets::linked::file_stamp(catalogue).map(|s| s.1);
                if matches!((&k.opened, now), (Ok(o), Some(t)) if o.modified == t) {
                    return k.opened.clone();
                }
                k.reopening = true;
                break;
            }
            // Not read yet: one thread reads it, the others wait for that.
            let mut busy = FIRST.0.lock().unwrap_or_else(|e| e.into_inner());
            if !busy.iter().any(|c| c == catalogue) {
                busy.push(catalogue.to_path_buf());
                first = Some(FirstOpen(catalogue.to_path_buf()));
                break;
            }
            drop(kept);
            drop(
                FIRST
                    .1
                    .wait_while(busy, |b| b.iter().any(|c| c == catalogue))
                    .unwrap_or_else(|e| e.into_inner()),
            );
        }
        let started = Instant::now();
        let opened = open(catalogue).map(Arc::new);
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(
            catalogue.to_path_buf(),
            Kept {
                looked: Instant::now(),
                wait: self.look.max(started.elapsed()),
                reopening: false,
                opened: opened.clone(),
            },
        );
        drop(first);
        opened
    }

    /// What the catalogues know of the photo whose sidecar is `sidecar`,
    /// however its path is written: as given, else with it resolved (a
    /// relative path, a link to the folder).
    pub fn lookup(&self, sidecar: &Path) -> Option<amb_presets::linked::Linked> {
        let opened: Vec<Arc<Opened>> = self.all().into_iter().filter_map(|(_, o)| o.ok()).collect();
        if opened.is_empty() {
            return None;
        }
        let given = opened
            .iter()
            .find_map(|o| Some((o, o.sidecars.get(sidecar)?)));
        let (o, (photo, modified)) = given.or_else(|| {
            let place = crate::files::place(sidecar);
            opened.iter().find_map(|o| Some((o, o.at_place(&place)?)))
        })?;
        let rows = match &o.db {
            Some(db) => db.rows(photo)?,
            None => crate::lrcat::photo_rows(&crate::lrcat::open_db(&o.catalogue).ok()?, photo),
        };
        Some(amb_presets::linked::Linked {
            xmp: crate::lrcat::photo_text_of(photo, &rows).0,
            modified: *modified,
        })
    }

    /// Make these the catalogues every sidecar read asks
    /// ([`amb_presets::linked::set_source`]).
    pub fn install(self: &Arc<Self>) {
        let me = self.clone();
        amb_presets::linked::set_source(Some(Arc::new(move |sidecar: &Path| me.lookup(sidecar))));
    }
}

/// Makes a reopen slow, and counts them, for the tests.
#[cfg(test)]
mod slow {
    use super::*;
    pub(super) static HOOKS: Mutex<Vec<(PathBuf, u64, usize)>> = Mutex::new(Vec::new());

    pub(super) fn hook(catalogue: &Path) {
        let ms = {
            let mut h = HOOKS.lock().unwrap_or_else(|e| e.into_inner());
            let Some(e) = h.iter_mut().find(|e| e.0 == catalogue) else {
                return;
            };
            e.2 += 1;
            e.1
        };
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch_file(catalog: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(catalog).unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(secs))
            .unwrap();
    }

    /// `cargo test --release -p amb-library --lib -- --ignored --nocapture lookups`
    #[test]
    #[ignore = "measures: builds a 100k-photo catalogue (about 3 GB on disk)"]
    fn lookups_are_fast_in_a_big_catalogue() {
        let dir = crate::lrcat::tests::temp("lookups");
        let catalog = crate::lrcat::tests::big_catalogue(&dir);
        let folder = crate::lrcat::full_path(&dir.join("photos/2024")).unwrap();
        for id in 2..=5001 {
            std::fs::write(folder.join(format!("p{id}.dng")), b"x").unwrap();
        }
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        list.add(&catalog).unwrap();
        let t = Instant::now();
        for id in 2..=5001 {
            let sidecar = amb_engine::sidecar_path(&folder.join(format!("p{id}.dng")));
            assert!(list.lookup(&sidecar).is_some());
        }
        let each = t.elapsed() / 5000;
        eprintln!("lookup: {each:?} each");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `cargo test --release -p amb-library --lib -- --ignored --nocapture lookups_of_photos`
    #[test]
    #[ignore = "measures"]
    fn lookups_of_photos_the_catalogue_doesnt_have() {
        let dir = crate::lrcat::tests::temp("lookups-none");
        let photo = dir.join("photos/2024/a.dng");
        std::fs::write(&photo, b"x").unwrap();
        let catalog = dir.join("Small.lrcat");
        crate::lrcat::write_sample(&catalog, &[photo]).unwrap();
        let folders: Vec<PathBuf> = (0..100)
            .map(|i| dir.join(format!("library/2025/trip-{i}")))
            .collect();
        for f in &folders {
            std::fs::create_dir_all(f).unwrap();
        }
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        list.add(&catalog).unwrap();
        let sidecars: Vec<PathBuf> = (0..100_000)
            .map(|i| folders[i / 1000].join(format!("p{i}.xmp")))
            .collect();
        let t = Instant::now();
        for s in &sidecars {
            assert!(list.lookup(s).is_none());
        }
        eprintln!("100,000 lookups: {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_slow_reopen_doesnt_block_reads_and_backs_off() {
        let dir = std::env::temp_dir().join(format!("amb-lightroom-slow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        for f in ["IMG_0001.NEF", "beach.jpg", "old.NEF"] {
            std::fs::write(photos.join("2024").join(f), b"x").unwrap();
        }
        // Its full path, as `add` keeps it (macOS's temp folder is a link).
        let catalog = crate::lrcat::tests::catalogue(&dir, &photos);
        let catalog = crate::lrcat::full_path(&catalog).unwrap();
        let list = Arc::new(Catalogues {
            file: dir.join("lightroom-catalogues.json"),
            kept: Mutex::new(HashMap::new()),
            look: Duration::from_millis(50),
            list: Mutex::new((None, Vec::new())),
        });
        let first = list.add(&catalog).unwrap();
        let opens = || {
            let h = slow::HOOKS.lock().unwrap();
            h.iter().find(|e| e.0 == catalog).map_or(0, |e| e.2)
        };
        slow::HOOKS.lock().unwrap().push((catalog.clone(), 600, 0));

        // The file changed: the next look reopens it, slowly, in a thread.
        touch_file(&catalog, 10);
        std::thread::sleep(Duration::from_millis(80));
        let l = list.clone();
        let c = catalog.clone();
        let reopen = std::thread::spawn(move || l.get(&c).unwrap());
        std::thread::sleep(Duration::from_millis(150));
        let t = Instant::now();
        let during = list.get(&catalog).unwrap();
        assert!(t.elapsed() < Duration::from_millis(200), "a read waited");
        assert!(Arc::ptr_eq(&during, &first), "the old state is served");
        let second = reopen.join().unwrap();
        assert!(!Arc::ptr_eq(&second, &first));
        assert_eq!(opens(), 1);

        // The reopen took 600 ms, far past the 50 ms look: the file changes
        // again, and a look 100 ms later does not reopen it.
        touch_file(&catalog, 20);
        std::thread::sleep(Duration::from_millis(100));
        list.get(&catalog).unwrap();
        assert_eq!(opens(), 1, "backed off");
        slow::HOOKS.lock().unwrap().retain(|e| e.0 != catalog);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_catalogue_opened_in_place_shows_its_edits_until_one_is_made_here() {
        let dir = std::env::temp_dir().join(format!("amb-lightroom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        for f in ["IMG_0001.NEF", "beach.jpg", "old.NEF"] {
            std::fs::write(photos.join("2024").join(f), b"x").unwrap();
        }
        let catalog = crate::lrcat::tests::catalogue(&dir, &photos);
        let before = std::fs::read(&catalog).unwrap();
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        let opened = list.add(&catalog).unwrap();
        // Three photos there, one gone; the copy isn't shown.
        assert_eq!((opened.photos, opened.missing), (3, 1));
        assert_eq!(opened.folders.len(), 1);
        assert_eq!(opened.folders[0].photos, 3);
        let selects: Vec<_> = opened
            .collections
            .iter()
            .filter(|c| c.name.starts_with("Selects"))
            .collect();
        assert_eq!(selects.len(), 2);
        assert_eq!(
            load(&dir.join("lightroom-catalogues.json")).unwrap().len(),
            1
        );

        list.install();
        let nef = photos.join("2024/IMG_0001.NEF");
        // Read through the sidecar hook, with no sidecar written.
        let text = amb_engine::sidecar_text(&nef).expect("the catalogue's edit");
        let info = amb_protocol::sidecar::read_info(&text);
        assert_eq!(info.rating, Some(4));
        let state = amb_protocol::DevelopState::load(&amb_engine::sidecar_path(&nef)).unwrap();
        assert_eq!(
            state
                .settings()
                .get("Exposure2012")
                .and_then(|v| v.as_f64()),
            Some(0.5)
        );
        assert!(!amb_engine::sidecar_path(&nef).exists());

        // An edit here goes through the protocol into a sidecar, keeping
        // the catalogue's edit and metadata; from then on the sidecar wins.
        let sidecar = amb_engine::sidecar_path(&nef);
        amb_protocol::edit::run_compact(&amb_protocol::edit::EditRequest {
            sidecar: &sidecar,
            commands: "con=+40",
            out: None,
            dry_run: false,
            ai_ok: true,
        })
        .unwrap();
        let state = amb_protocol::DevelopState::load(&sidecar).unwrap();
        assert_eq!(
            state
                .settings()
                .get("Exposure2012")
                .and_then(|v| v.as_f64()),
            Some(0.5)
        );
        assert_eq!(
            state
                .settings()
                .get("Contrast2012")
                .and_then(|v| v.as_f64()),
            Some(40.0)
        );
        let ours = amb_engine::sidecar_text(&nef).unwrap();
        assert_eq!(amb_protocol::sidecar::read_info(&ours).rating, Some(4));
        assert!(ours.contains("Harbour"), "the catalogue's title kept");

        // The catalogue is never written.
        assert_eq!(std::fs::read(&catalog).unwrap(), before);
        amb_presets::linked::set_source(None);
        list.remove(&catalog).unwrap();
        assert!(
            load(&dir.join("lightroom-catalogues.json"))
                .unwrap()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder with one photo, `photos/2024/a.dng`, and its path resolved.
    fn one_photo(name: &str) -> (PathBuf, PathBuf) {
        let dir = crate::lrcat::full_path(&crate::lrcat::tests::temp(name)).unwrap();
        let photo = dir.join("photos/2024/a.dng");
        std::fs::write(&photo, b"x").unwrap();
        (dir, photo)
    }

    #[test]
    fn a_photo_is_found_by_a_relative_path() {
        let (dir, photo) = one_photo("relative");
        let catalog = dir.join("Rel.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        list.add(&catalog).unwrap();
        // From the folder the tests run in (not changed: other tests run too)
        // up to the root. To another drive on Windows there is no such path.
        let here = crate::lrcat::full_path(&std::env::current_dir().unwrap()).unwrap();
        let up: PathBuf = here.ancestors().skip(1).map(|_| "..").collect();
        let below: PathBuf = photo
            .components()
            .filter(|c| matches!(c, std::path::Component::Normal(_)))
            .collect();
        let relative = amb_engine::sidecar_path(&up.join(below));
        if relative.parent().is_some_and(Path::is_dir) {
            assert!(list.lookup(&relative).is_some(), "{}", relative.display());
        }
        assert!(list.lookup(&relative.with_file_name("b.xmp")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_photo_is_found_through_a_link_to_its_folder() {
        let (dir, photo) = one_photo("linked-folder");
        let catalog = dir.join("Link.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        list.add(&catalog).unwrap();
        std::os::unix::fs::symlink(dir.join("photos"), dir.join("link")).unwrap();
        assert!(list.lookup(&dir.join("link/2024/a.xmp")).is_some());
        assert!(list.lookup(&dir.join("link/2024/b.xmp")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_photo_is_found_when_the_catalogue_names_a_link() {
        let (dir, photo) = one_photo("catalogue-link");
        let catalog = dir.join("Named.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        std::os::unix::fs::symlink(dir.join("photos"), dir.join("link")).unwrap();
        // Lightroom was given the photos through the link.
        let db = rusqlite::Connection::open(&catalog).unwrap();
        let root = format!("{}/", dir.join("link/2024").display());
        db.execute("UPDATE AgLibraryRootFolder SET absolutePath = ?1", [root])
            .unwrap();
        drop(db);
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        assert_eq!(list.add(&catalog).unwrap().photos, 1);
        assert!(list.lookup(&dir.join("link/2024/a.xmp")).is_some());
        assert!(list.lookup(&amb_engine::sidecar_path(&photo)).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_list_is_an_error_and_stays_as_it_is() {
        let dir = std::env::temp_dir().join(format!("amb-lightroom-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let photos = dir.join("photos");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        let catalog = crate::lrcat::tests::catalogue(&dir, &photos);
        let file = dir.join("lightroom-catalogues.json");
        std::fs::write(&file, b"{ not json").unwrap();
        assert!(load(&file).is_err());
        let list = Catalogues::new(file.clone());
        assert!(list.add(&catalog).is_err());
        assert!(list.remove(&catalog).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_catalogues_copy_is_as_old_as_its_photo_not_its_file() {
        let dir = std::env::temp_dir().join(format!("amb-lightroom-touch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        for f in ["IMG_0001.NEF", "beach.jpg", "old.NEF"] {
            std::fs::write(photos.join("2024").join(f), b"x").unwrap();
        }
        let catalog = crate::lrcat::tests::catalogue(&dir, &photos);
        let nef = photos.join("2024/IMG_0001.NEF");
        let sidecar = amb_engine::sidecar_path(&nef);
        std::fs::write(&sidecar, b"ours").unwrap();
        let ours = amb_presets::linked::file_stamp(&sidecar).unwrap().1;
        let now = std::time::SystemTime::now();
        let unix = now
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        // Lightroom launched later and touched the file, but not this photo.
        let touch = |secs_from_now: f64| {
            let db = rusqlite::Connection::open(&catalog).unwrap();
            db.execute(
                "UPDATE Adobe_images SET touchTime = ?1",
                [unix + secs_from_now - 978_307_200.0],
            )
            .unwrap();
            drop(db);
            let file = std::fs::File::options().write(true).open(&catalog).unwrap();
            file.set_modified(now + Duration::from_secs(7200)).unwrap();
        };
        let linked_time = |catalog: &Path| {
            let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
            list.add(catalog).unwrap();
            list.lookup(&sidecar)
                .expect("the photo is in the catalogue")
                .modified
        };
        // The photo's last change is older than our sidecar: ours wins
        // (the sidecar's time is not before the catalogue copy's).
        touch(-3600.0);
        assert!(ours >= linked_time(&catalog));
        // Lightroom changed the photo after our sidecar: its copy wins.
        touch(3600.0);
        assert!(ours < linked_time(&catalog));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Z1-50 (review 4): the kept connection is opened `immutable=1`, so
    /// SQLite keeps its pages for the connection's life and never sees
    /// Lightroom's writes; until a reopen swaps it, a read mixes old pages
    /// with new ones. Here a photo's edit comes back empty.
    #[test]
    fn a_catalogue_written_under_the_kept_connection_still_reads_right() {
        let dir = crate::lrcat::tests::temp("kept");
        let folder = dir.join("photos/2024");
        let files: Vec<PathBuf> = (0..3000)
            .map(|i| {
                let p = folder.join(format!("p{i}.dng"));
                std::fs::write(&p, b"x").unwrap();
                p
            })
            .collect();
        let catalog = dir.join("Kept.lrcat");
        crate::lrcat::write_sample(&catalog, &files).unwrap();
        let list = Catalogues {
            file: dir.join("lightroom-catalogues.json"),
            kept: Mutex::new(HashMap::new()),
            look: Duration::from_secs(3600),
            list: Mutex::new((None, Vec::new())),
        };
        list.add(&catalog).unwrap();
        let sidecar =
            |i: usize| amb_engine::sidecar_path(&crate::lrcat::full_path(&files[i]).unwrap());
        assert!(
            list.lookup(&sidecar(0))
                .unwrap()
                .xmp
                .contains("Exposure2012")
        );
        // Lightroom writes: every photo's settings grow, the pages move.
        let rw = rusqlite::Connection::open(&catalog).unwrap();
        rw.execute(
            "UPDATE Adobe_imageDevelopSettings SET text = 's = { Exposure2012 = 1, Pad = \"' || hex(randomblob(400)) || '\", }'",
            [],
        )
        .unwrap();
        drop(rw);
        let missed = (0..files.len())
            .step_by(100)
            .filter(|&i| {
                !list
                    .lookup(&sidecar(i))
                    .is_some_and(|l| l.xmp.contains("Exposure2012"))
            })
            .count();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(missed, 0, "photos whose edit came back empty");
    }

    /// Z1-51 (review 4): the first open of a listed catalogue isn't marked
    /// as running, so every thread that asks before it ends opens the whole
    /// catalogue too.
    #[test]
    fn the_first_open_is_done_once_when_many_ask() {
        let dir = std::env::temp_dir().join(format!("amb-lightroom-herd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        for f in ["IMG_0001.NEF", "beach.jpg", "old.NEF"] {
            std::fs::write(photos.join("2024").join(f), b"x").unwrap();
        }
        let catalog =
            crate::lrcat::full_path(&crate::lrcat::tests::catalogue(&dir, &photos)).unwrap();
        let file = dir.join("lightroom-catalogues.json");
        save(&file, std::slice::from_ref(&catalog)).unwrap();
        // Remove this line to run on a commit before 09fc615 (no hook).
        slow::HOOKS.lock().unwrap().push((catalog.clone(), 300, 0));
        let list = Catalogues::new(file);
        let got: Vec<Arc<Opened>> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..4)
                .map(|_| s.spawn(|| list.get(&catalog).unwrap()))
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        slow::HOOKS.lock().unwrap().retain(|e| e.0 != catalog);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            got.iter().all(|o| Arc::ptr_eq(o, &got[0])),
            "each thread opened the catalogue itself"
        );
    }
}
