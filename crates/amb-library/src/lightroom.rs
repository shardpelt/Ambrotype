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
//! A catalogue that can't be read now (its drive is away) may hold an edit
//! that a photo's first sidecar would hide. So [`Catalogues::lookup`] is an
//! error for each photo in the folders it had photos in when last read,
//! kept in `lightroom-folders.json` beside the list.
//!
//! The list is the user's, beside the library folders:
//!
//! ```json
//! { "format": "ambrotype-lightroom-catalogues/1", "catalogues": ["/Users/me/Pictures/Lightroom/Lightroom Catalog.lrcat"] }
//! ```
//!
//! Virtual copies aren't shown in place (they are files of ours, so they
//! need From Lightroom…), and smart collections are only named.

use std::collections::{BTreeMap, BTreeSet, HashMap};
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

/// Beside the list: each catalogue and the folders its photos were in when
/// last read.
const FOLDERS_FILE: &str = "lightroom-folders.json";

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
    /// Each photo's record, also one whose file wasn't there (its drive may
    /// come back before the catalogue is read again) (without its texts, which are read from the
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

    /// The photo's two texts ([`crate::lrcat::photo_rows`]), or why they
    /// can't be read now.
    fn rows(&self, photo: &crate::lrcat::Photo) -> Result<Rows, String> {
        match &self.db {
            Some(db) => db.rows(photo),
            None => read_rows(&crate::lrcat::open_db(&self.catalogue)?, photo),
        }
    }

    /// The folders its photos are in, as written and resolved, without those
    /// below another.
    fn top_folders(&self) -> Vec<PathBuf> {
        let all: BTreeSet<&Path> = (self.sidecars.keys())
            .chain(self.resolved.keys())
            .filter_map(|sidecar| sidecar.parent())
            .collect();
        // A folder sorts right before what is below it.
        let mut top: Vec<PathBuf> = Vec::new();
        for folder in all {
            if !top.last().is_some_and(|t| folder.starts_with(t)) {
                top.push(folder.to_path_buf());
            }
        }
        top
    }
}

/// A photo's XMP and its develop settings in the catalogue.
type Rows = (Option<String>, Option<String>);

/// [`crate::lrcat::photo_rows`], with an error when the catalogue no longer
/// gives a row the photo had: without it the text would lack that part.
fn read_rows(db: &rusqlite::Connection, photo: &crate::lrcat::Photo) -> Result<Rows, String> {
    let rows = crate::lrcat::photo_rows(db, photo);
    let lacks = (photo.xmp_row.is_some() && rows.0.is_none())
        || (photo.develop_row.is_some() && rows.1.is_none());
    if lacks && !crate::lrcat::rows_there(db, photo) {
        return Err("it was changed just now, or is damaged".into());
    }
    Ok(rows)
}

/// What the person is told when `catalogue` can't be read and may have a
/// photo's edit.
fn away(catalogue: &Path, why: &str) -> String {
    let name = catalogue.display().to_string();
    let why = why
        .strip_prefix(name.as_str())
        .and_then(|w| w.strip_prefix(": "))
        .unwrap_or(why);
    format!(
        "Lightroom's edit of this photo may be in {name}, which can't be read now ({why}). Connect its drive, or stop showing the catalogue in Ambrotype."
    )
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
    fn rows(&self, photo: &crate::lrcat::Photo) -> Result<Rows, String> {
        let now = stamp(&self.catalogue);
        let mut g = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if g.1 != now {
            drop(g);
            // Opened outside the mutex; reads meanwhile wait only for the swap.
            let fresh = crate::lrcat::open_db(&self.catalogue)?;
            g = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            if g.1 != now {
                *g = (fresh, now);
            }
        }
        read_rows(&g.0, photo)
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
        } else {
            photos += 1;
            if let Some(dir) = p.photo.parent() {
                *folders.entry(dir.to_path_buf()).or_default() += 1;
            }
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
    /// [`Opened::top_folders`] when it was last read, also by an earlier run
    /// ([`FOLDERS_FILE`]); `None` when that isn't known.
    folders: Option<Vec<PathBuf>>,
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
    list: Mutex<Listed>,
}

/// When the list was last read from its file, and what it said or why it
/// can't be read.
type Listed = (Option<Instant>, Result<Vec<PathBuf>, String>);

impl Catalogues {
    /// The catalogues listed in `file` (see [`default_path`]).
    pub fn new(file: PathBuf) -> Arc<Catalogues> {
        Arc::new(Catalogues::looking(file, LOOK))
    }

    /// [`new`](Self::new), looking at the catalogues' files every `look`.
    fn looking(file: PathBuf, look: Duration) -> Catalogues {
        Catalogues {
            file,
            kept: Mutex::new(HashMap::new()),
            look,
            list: Mutex::new((None, Ok(Vec::new()))),
        }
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
        self.keep(&catalogue, Ok(opened.clone()), self.look);
        Ok(opened)
    }

    /// Stop showing `catalogue`; its photos' sidecars stay as they are.
    pub fn remove(&self, catalogue: &Path) -> Result<(), String> {
        // One that is away has no full path to look up, but its folder may.
        let full = crate::lrcat::full_path(catalogue)
            .or_else(|_| {
                let path = std::path::absolute(catalogue)?;
                Ok(match (path.parent(), path.file_name()) {
                    (Some(dir), Some(name)) => crate::lrcat::full_path(dir)
                        .map_or_else(|_| path.clone(), |dir| dir.join(name)),
                    _ => path,
                })
            })
            .unwrap_or_else(|_: std::io::Error| catalogue.to_path_buf());
        let mut list = load(&self.file)?;
        list.retain(|c| c != catalogue && *c != full);
        save(&self.file, &list)?;
        self.changed();
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.remove(catalogue);
        kept.remove(&full);
        drop(kept);
        for c in [catalogue, &full] {
            self.remember(c, None);
        }
        Ok(())
    }

    /// Keep what a read of `catalogue` gave, and the folders it had photos in.
    fn keep(&self, catalogue: &Path, opened: Result<Arc<Opened>, String>, wait: Duration) {
        let folders = match &opened {
            Ok(o) => {
                let folders = o.top_folders();
                self.remember(catalogue, Some(&folders));
                Some(folders)
            }
            Err(_) => {
                let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
                let before = kept.get(catalogue).and_then(|k| k.folders.clone());
                drop(kept);
                before.or_else(|| self.folders_on_file().remove(catalogue))
            }
        };
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(
            catalogue.to_path_buf(),
            Kept {
                looked: Instant::now(),
                wait,
                reopening: false,
                opened,
                folders,
            },
        );
    }

    /// Each catalogue's folders in [`FOLDERS_FILE`]. A file that can't be
    /// read gives none: any photo may then be in a catalogue that is away,
    /// and the next catalogue read writes the file anew.
    fn folders_on_file(&self) -> BTreeMap<PathBuf, Vec<PathBuf>> {
        amb_presets::files::read_existing(&self.file.with_file_name(FOLDERS_FILE))
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Write `catalogue`'s folders (`None`: it is no longer listed) to
    /// [`FOLDERS_FILE`] when they changed.
    fn remember(&self, catalogue: &Path, folders: Option<&[PathBuf]>) {
        // Two catalogues read at once: the second adds to the first's file.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.folders_on_file();
        if all.get(catalogue).map(Vec::as_slice) == folders {
            return;
        }
        match folders {
            Some(f) => all.insert(catalogue.to_path_buf(), f.to_vec()),
            None => all.remove(catalogue),
        };
        // A failed write only means more photos are refused while the
        // catalogue is away.
        if let Ok(text) = serde_json::to_vec_pretty(&all) {
            let _ =
                amb_presets::files::write_atomic(&self.file.with_file_name(FOLDERS_FILE), &text);
        }
    }

    /// The catalogues listed (the file read again now and then); none while
    /// the list can't be read.
    pub fn listed(&self) -> Vec<PathBuf> {
        self.list().unwrap_or_default()
    }

    /// [`listed`](Self::listed), or why the list can't be read.
    fn list(&self) -> Result<Vec<PathBuf>, String> {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if list.0.is_none_or(|t| t.elapsed() >= LOOK) {
            *list = (Some(Instant::now()), load(&self.file));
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
        self.keep(catalogue, opened.clone(), self.look.max(started.elapsed()));
        drop(first);
        opened
    }

    /// What the catalogues know of the photo whose sidecar is `sidecar`,
    /// however its path is written: as given, else with it resolved (a
    /// relative path, a link to the folder). An error when none of them
    /// knows it and one that can't be read now may, or when the list can't
    /// be read.
    pub fn lookup(&self, sidecar: &Path) -> Result<Option<amb_presets::linked::Linked>, String> {
        let list = self.list()?;
        if list.is_empty()
            || sidecar
                .extension()
                .is_none_or(|e| !e.eq_ignore_ascii_case("xmp"))
        {
            return Ok(None);
        }
        let read: Vec<_> = list.iter().map(|c| (c, self.get(c))).collect();
        let opened = || read.iter().filter_map(|(_, o)| o.as_ref().ok());
        let given = opened().find_map(|o| Some((o, o.sidecars.get(sidecar)?)));
        let mut place = PathBuf::new();
        let found = given.or_else(|| {
            place = crate::files::place(sidecar);
            opened().find_map(|o| Some((o, o.at_place(&place)?)))
        });
        if let Some((o, (photo, modified))) = found {
            let rows = o.rows(photo).map_err(|why| away(&o.catalogue, &why))?;
            return Ok(Some(amb_presets::linked::Linked {
                xmp: crate::lrcat::photo_text_of(photo, &rows).0,
                modified: *modified,
            }));
        }
        for (catalogue, opened) in &read {
            if let Err(why) = opened {
                // A virtual copy is a file of ours: no catalogue has it.
                if self.may_know(catalogue, [sidecar, &place])
                    && amb_engine::virtual_copy_of(sidecar).is_none()
                {
                    return Err(away(catalogue, why));
                }
            }
        }
        Ok(None)
    }

    /// Whether one of `sidecars` is in or below a folder `catalogue` had
    /// photos in when last read; any may be when that isn't known.
    fn may_know(&self, catalogue: &Path, sidecars: [&Path; 2]) -> bool {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let folders = kept.get(catalogue).and_then(|k| k.folders.as_ref());
        folders.is_none_or(|f| {
            f.iter()
                .any(|folder| sidecars.iter().any(|s| s.starts_with(folder)))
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
            assert!(list.lookup(&sidecar).unwrap().is_some());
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
            assert!(list.lookup(s).unwrap().is_none());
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
        let list = Arc::new(Catalogues::looking(
            dir.join("lightroom-catalogues.json"),
            Duration::from_millis(50),
        ));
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
        let report = amb_protocol::edit::run_compact(&amb_protocol::edit::EditRequest {
            sidecar: &sidecar,
            commands: "con=+40",
            out: None,
            dry_run: false,
            ai_ok: true,
        })
        .unwrap();
        assert!(
            report.to_text().contains("edit in the Lightroom catalogue"),
            "{}",
            report.to_text()
        );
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
            assert!(
                list.lookup(&relative).unwrap().is_some(),
                "{}",
                relative.display()
            );
        }
        assert!(
            list.lookup(&relative.with_file_name("b.xmp"))
                .unwrap()
                .is_none()
        );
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
        assert!(list.lookup(&dir.join("link/2024/a.xmp")).unwrap().is_some());
        assert!(list.lookup(&dir.join("link/2024/b.xmp")).unwrap().is_none());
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
        assert!(list.lookup(&dir.join("link/2024/a.xmp")).unwrap().is_some());
        assert!(
            list.lookup(&amb_engine::sidecar_path(&photo))
                .unwrap()
                .is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On Windows a short name (`RUNNER~1`) in the folder's path did the same.
    #[cfg(unix)]
    #[test]
    fn a_catalogue_that_is_away_is_closed_through_a_linked_folder() {
        let (dir, photo) = one_photo("close-link");
        let catalog = dir.join("Trip.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        list.add(&catalog).unwrap();
        std::fs::rename(&catalog, dir.join("unplugged")).unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("link")).unwrap();
        list.remove(&dir.join("link/Trip.lrcat")).unwrap();
        assert!(list.listed().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Z1-214 (review 28): a catalogue whose drive is away was "Lightroom
    /// knows nothing of this photo".
    #[test]
    fn a_catalogue_that_is_away_is_an_error_for_the_photos_in_its_folders() {
        let (dir, photo) = one_photo("away");
        std::fs::create_dir_all(dir.join("photos/2024/trip")).unwrap();
        let (catalog, moved) = (dir.join("Away.lrcat"), dir.join("Elsewhere.lrcat"));
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        let file = dir.join("lightroom-catalogues.json");
        let list = Catalogues::looking(file.clone(), Duration::ZERO);
        list.add(&catalog).unwrap();
        let sidecar = amb_engine::sidecar_path(&photo);
        assert!(list.lookup(&sidecar).unwrap().is_some());
        // One that never read the catalogue (another run), and this one, but
        // not on Windows: it can't move a file this one has open.
        let mut lists = vec![Catalogues::looking(file.clone(), Duration::ZERO)];
        lists.extend(cfg!(unix).then_some(list));
        std::fs::rename(&catalog, &moved).unwrap();
        for list in &lists {
            let e = list.lookup(&sidecar).unwrap_err();
            assert_eq!(
                e,
                format!(
                    "Lightroom's edit of this photo may be in {}, which can't be read now (no such file). Connect its drive, or stop showing the catalogue in Ambrotype.",
                    catalog.display()
                )
            );
            // Another photo there, and one below.
            assert!(list.lookup(&dir.join("photos/2024/b.xmp")).is_err());
            assert!(list.lookup(&dir.join("photos/2024/trip/c.xmp")).is_err());
            // Not in its folders, and a virtual copy (ours alone).
            assert!(list.lookup(&dir.join("photos/d.xmp")).unwrap().is_none());
            let copy = dir.join("photos/2024/a.copy-2.xmp");
            assert!(list.lookup(&copy).unwrap().is_none());
        }
        // Read again: found, and once closed forgotten.
        std::fs::rename(&moved, &catalog).unwrap();
        assert!(lists[0].lookup(&sidecar).unwrap().is_some());
        let folders = dir.join(FOLDERS_FILE);
        assert!(std::fs::read_to_string(&folders).unwrap().contains("2024"));
        lists[0].remove(&catalog).unwrap();
        assert!(lists[0].lookup(&sidecar).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(&folders).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_photo_in_another_catalogue_is_found_while_one_is_away() {
        let (dir, photo) = one_photo("two");
        let (away, here) = (dir.join("Away.lrcat"), dir.join("Here.lrcat"));
        crate::lrcat::write_sample(&away, std::slice::from_ref(&photo)).unwrap();
        crate::lrcat::write_sample(&here, std::slice::from_ref(&photo)).unwrap();
        let file = dir.join("lightroom-catalogues.json");
        let list = Catalogues::new(file.clone());
        list.add(&away).unwrap();
        list.add(&here).unwrap();
        drop(list); // Windows can't remove a file that is open.
        std::fs::remove_file(&away).unwrap();
        let sidecar = amb_engine::sidecar_path(&photo);
        let list = Catalogues::new(file.clone());
        assert!(list.lookup(&sidecar).unwrap().is_some());
        assert!(list.lookup(&dir.join("photos/d.xmp")).unwrap().is_none());
        // Its folders not known (a list from before they were kept): any
        // photo the other doesn't have may be in it.
        std::fs::remove_file(dir.join(FOLDERS_FILE)).unwrap();
        let fresh = Catalogues::new(file);
        assert!(fresh.lookup(&sidecar).unwrap().is_some());
        assert!(fresh.lookup(&dir.join("photos/d.xmp")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_photo_that_comes_back_after_its_catalogue_was_read_is_known() {
        let (dir, photo) = one_photo("photo-back");
        let catalog = dir.join("Back.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        // The photos' drive is away while the catalogue is read.
        std::fs::rename(dir.join("photos"), dir.join("unplugged")).unwrap();
        let list = Catalogues::new(dir.join("lightroom-catalogues.json"));
        let opened = list.add(&catalog).unwrap();
        assert_eq!(
            (opened.photos, opened.missing, opened.folders.len()),
            (0, 1, 0)
        );
        std::fs::rename(dir.join("unplugged"), dir.join("photos")).unwrap();
        let sidecar = amb_engine::sidecar_path(&photo);
        assert!(list.lookup(&sidecar).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_list_is_an_error_for_every_photo() {
        let (dir, photo) = one_photo("bad-list");
        let file = dir.join("lightroom-catalogues.json");
        let sidecar = amb_engine::sidecar_path(&photo);
        assert!(Catalogues::new(file.clone()).lookup(&sidecar).is_ok());
        std::fs::write(&file, "{ not json").unwrap();
        let e = Catalogues::new(file.clone()).lookup(&sidecar).unwrap_err();
        assert!(e.contains(&file.display().to_string()), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Lightroom replaced the photo's settings row since the catalogue was
    /// read: without them the text would be a rating and no edit.
    #[test]
    fn a_row_that_is_gone_is_an_error_not_a_photo_without_an_edit() {
        let (dir, photo) = one_photo("row-gone");
        let catalog = dir.join("Row.lrcat");
        crate::lrcat::write_sample(&catalog, std::slice::from_ref(&photo)).unwrap();
        let list = Catalogues::looking(
            dir.join("lightroom-catalogues.json"),
            Duration::from_secs(3600),
        );
        list.add(&catalog).unwrap();
        let db = rusqlite::Connection::open(&catalog).unwrap();
        db.execute(
            "UPDATE Adobe_imageDevelopSettings SET id_local = id_local + 100",
            [],
        )
        .unwrap();
        drop(db);
        assert!(list.lookup(&amb_engine::sidecar_path(&photo)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn top_folders_leave_out_those_below_another() {
        let (dir, photo) = one_photo("tops");
        let below = dir.join("photos/2024/trip/b.dng");
        let beside = dir.join("photos/2024-more/c.dng");
        for p in [&below, &beside] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let catalog = dir.join("Tops.lrcat");
        crate::lrcat::write_sample(&catalog, &[photo, below, beside]).unwrap();
        let mut found = open(&catalog).unwrap().top_folders();
        found.retain(|f| f.starts_with(&dir));
        assert_eq!(
            found,
            [dir.join("photos/2024"), dir.join("photos/2024-more")]
        );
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
        // Bytes that are no text fail the read itself, not the parse.
        std::fs::write(&file, [0xff]).unwrap();
        assert!(load(&file).is_err());
        assert!(list.add(&catalog).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), [0xff]);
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
                .unwrap()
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
        let list = Catalogues::looking(
            dir.join("lightroom-catalogues.json"),
            Duration::from_secs(3600),
        );
        list.add(&catalog).unwrap();
        let sidecar =
            |i: usize| amb_engine::sidecar_path(&crate::lrcat::full_path(&files[i]).unwrap());
        assert!(
            list.lookup(&sidecar(0))
                .unwrap()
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
                    .unwrap()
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
