// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalogue: an index of what the library knows about each photo, so
//! big folders open quickly and every photo seen can be searched at once.
//!
//! The photos' sidecars stay the library (docs/design/library.md). The
//! catalogue only remembers what was read from them and from the raw's
//! header (capture time, camera, lens, exposure), keyed by path and checked
//! against the file sizes and modified times of the photo and its sidecar:
//! anything changed, by us or by another app, is read again when a folder is
//! shown or indexed (`records`). Search, smart collections and `all` answer
//! from the rows as last indexed, without looking at the files, so they can
//! lag a change made elsewhere until the next index (the editor re-indexes
//! the library folders when its window gets focus). Deleting the catalogue
//! loses nothing; it is rebuilt as folders are shown, and the library
//! folders (`roots`) are indexed in the background.
//! Photos on a drive that isn't plugged in stay listed, marked offline.
//!
//! One SQLite file in the editor's config folder (`catalog.sqlite`).

use amb_presets::linked::file_stamp;
use amb_protocol::sidecar::{self, PhotoInfo};
use rayon::prelude::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

mod prints;
mod query;
mod search;
#[cfg(test)]
mod tests;

pub use prints::Print;
pub use query::{Entry, Query};

/// Bumped when what is stored changes; an older catalogue is emptied.
/// `Record`, `Shot` or `PhotoInfo` changed shape? Raise this and update
/// `RECORD_GOLDEN` in `tests.rs` (a test fails until you do).
const VERSION: i64 = 4;

/// What the raw's header says about the shot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// "YYYY-MM-DD HH:MM:SS".
    pub captured: Option<String>,
    /// "NIKON D750": make and model, the make left out when the model
    /// starts with it.
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    /// f-number.
    pub aperture: Option<f64>,
    /// Seconds.
    pub shutter: Option<f64>,
    /// Millimetres.
    pub focal: Option<f64>,
    /// Where the camera's GPS says it was taken: latitude, longitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_gps: Option<[f64; 2]>,
}

/// What the library shows of a photo: its sidecar's rating, label,
/// keywords and so on, whether it has an edit, and the shot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub info: PhotoInfo,
    pub edited: bool,
    pub shot: Shot,
}

/// Sizes and modified times (nanoseconds) of a photo and its sidecar (-1
/// when there is none); a record is current while these match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: i64,
    pub modified: i64,
    pub sidecar_size: i64,
    pub sidecar_modified: i64,
}

fn stamp(photo: &Path) -> Option<Stamp> {
    let (size, modified) = file_stamp(&amb_engine::source_path(photo))?;
    let (sidecar_size, sidecar_modified) = amb_engine::sidecar_stamp(photo).unwrap_or((-1, -1));
    Some(Stamp {
        size,
        modified,
        sidecar_size,
        sidecar_modified,
    })
}

/// Read a photo's record from its files, without the catalogue.
pub fn read(photo: &Path) -> Record {
    let text = amb_engine::sidecar_text(photo);
    let info = text.as_deref().map(sidecar::read_info).unwrap_or_default();
    let edited = text
        .as_deref()
        .and_then(|t| amb_presets::xmp::parse_crs(t).ok())
        .is_some_and(|s| !s.is_empty());
    let shot = amb_engine::raw::read_metadata(&amb_engine::source_path(photo))
        .map(|(_, m)| shot_of(&m))
        .unwrap_or_default();
    Record { info, edited, shot }
}

fn shot_of(m: &amb_engine::raw::PhotoMetadata) -> Shot {
    let ratio = |r: Option<(u32, u32)>| {
        r.filter(|r| r.1 != 0)
            .map(|(n, d)| f64::from(n) / f64::from(d))
    };
    let make = m.make.trim();
    let model = m.model.trim();
    let camera = if model.to_lowercase().starts_with(&make.to_lowercase()) || make.is_empty() {
        model.to_string()
    } else {
        format!("{make} {model}")
    };
    Shot {
        // EXIF writes "2026:05:04 12:30:00".
        captured: m.date_time_original.as_deref().map(|d| {
            let (date, time) = d.split_once(' ').unwrap_or((d, ""));
            format!("{} {time}", date.replace(':', "-"))
                .trim()
                .to_string()
        }),
        camera: Some(camera).filter(|c| !c.is_empty()),
        lens: m.lens_model.clone().filter(|l| !l.trim().is_empty()),
        iso: m.iso,
        // Adapted lenses write 0/1: not known, not f/0.
        aperture: ratio(m.fnumber).filter(|v| *v > 0.0),
        shutter: ratio(m.exposure_time),
        focal: ratio(m.focal_length).filter(|v| *v > 0.0),
        camera_gps: m.gps.as_ref().and_then(|g| {
            let deg = |(r, dms): &(String, [(u32, u32); 3]), neg: &str| {
                let [d, m, s] = dms.map(|v| ratio(Some(v)));
                let v = d? + m.unwrap_or(0.0) / 60.0 + s.unwrap_or(0.0) / 3600.0;
                Some(if r.trim().eq_ignore_ascii_case(neg) {
                    -v
                } else {
                    v
                })
            };
            let (lat, lon) = (deg(&g.latitude, "S")?, deg(&g.longitude, "W")?);
            // Cameras without a fix write zeros.
            (lat != 0.0 || lon != 0.0).then_some([lat, lon])
        }),
    }
}

impl Record {
    /// Where it was taken: a place set in the sidecar, or the camera's GPS.
    pub fn place(&self) -> Option<[f64; 2]> {
        self.info
            .place()
            .map(|(a, b)| [a, b])
            .or(self.shot.camera_gps)
    }
}

/// A folder the catalogue has photos in, for the folder tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderCount {
    pub folder: PathBuf,
    pub photos: usize,
    /// The folder can't be reached now (a drive not plugged in).
    pub offline: bool,
}

/// What indexing a library folder did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Indexed {
    pub photos: usize,
    /// Read from their files: new, or changed since last time.
    pub read: usize,
    /// Gone from the folder, so no longer listed.
    pub forgotten: usize,
    /// The folder couldn't be reached; nothing was changed.
    pub offline: bool,
    /// Subfolders that couldn't be read: their photos were left as they
    /// were, and the folder is not marked as read whole.
    pub unreadable: usize,
}

/// How many photos are indexed at a time between progress reports.
const INDEX_CHUNK: usize = 500;

/// How many photos the catalogue knows, in how many folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub photos: usize,
    pub folders: usize,
}

pub struct Catalog {
    db: Mutex<Connection>,
    /// The full-text table exists (SQLite built without FTS5 goes without).
    fts: bool,
    /// Where a damaged catalogue file was moved to when this one replaced it.
    damaged: Option<PathBuf>,
    /// Counts the changes this process made to the photos' rows (see [`Catalog::changes`]).
    changes: std::sync::atomic::AtomicU64,
}

/// Whether SQLite says the file is not a catalogue it can read at all.
fn is_damaged(e: &rusqlite::Error) -> bool {
    matches!(
        e,
        rusqlite::Error::SqliteFailure(f, _)
            if matches!(
                f.code,
                rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt
            )
    )
}

/// Move a damaged catalogue (and its `-wal` and `-shm` files) beside itself
/// as `<name>.damaged-<unix seconds>`; the main file's new path.
fn move_aside(path: &Path) -> Result<PathBuf, String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let with = |suffix: &str| {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    let tag = format!(".damaged-{secs}");
    let moved = with(&tag);
    std::fs::rename(path, &moved).map_err(|e| format!("{}: {e}", path.display()))?;
    for extra in ["-wal", "-shm"] {
        let from = with(extra);
        if from.exists() {
            std::fs::rename(&from, with(&format!("{extra}{tag}")))
                .map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    Ok(moved)
}

/// Where the editor keeps its catalogue.
pub fn default_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("AMB_CATALOG").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    Some(
        crate::collections::editor_dir()?
            .parent()?
            .join("catalog.sqlite"),
    )
}

impl Catalog {
    /// Open (or create) the catalogue at `path`.
    pub fn open(path: &Path) -> Result<Catalog, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let fail = |e: rusqlite::Error| format!("{}: {e}", path.display());
        let db = Connection::open(path).map_err(fail)?;
        match Self::setup(db) {
            Ok(cat) => {
                // Best effort: a failed backup never stops the catalogue opening.
                crate::safety::backup::auto(&cat);
                Ok(cat)
            }
            // A file SQLite can't read would fail every open: put it aside
            // and start again. No backup then, so the empty catalogue
            // doesn't push good ones out.
            Err(e) if is_damaged(&e) => {
                let moved = move_aside(path)?;
                let db = Connection::open(path).map_err(fail)?;
                let mut cat = Self::setup(db).map_err(fail)?;
                cat.damaged = Some(moved);
                Ok(cat)
            }
            Err(e) => Err(fail(e)),
        }
    }

    /// The moved damaged file, when this catalogue was started because the
    /// old one couldn't be read.
    pub fn damaged_copy(&self) -> Option<&Path> {
        self.damaged.as_deref()
    }

    /// The line for the person when a damaged file was replaced.
    pub fn damaged_notice(&self) -> Option<String> {
        self.damaged.as_ref().map(|p| {
            format!(
                "The catalogue was damaged; it was moved to {} and a new one started. Photos and edits are safe in their sidecars.",
                p.display()
            )
        })
    }

    /// Run `f` on the connection, for the sibling modules that keep their own tables.
    pub(crate) fn with_db<R>(&self, f: impl FnOnce(&mut Connection) -> R) -> R {
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut db)
    }

    /// A catalogue kept in memory only (tests, or when the file can't be opened).
    pub fn in_memory() -> Catalog {
        Self::setup(Connection::open_in_memory().expect("in-memory SQLite")).expect("schema")
    }

    fn setup(db: Connection) -> Result<Catalog, rusqlite::Error> {
        // Several app windows and the `amb` tool may share it.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let _ = db.pragma_update(None, "journal_mode", "WAL");
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != VERSION {
            // Only a cache: an older layout is simply started again.
            db.execute_batch(
                "DROP TABLE IF EXISTS photos; DROP TABLE IF EXISTS prints;
                 DROP TABLE IF EXISTS photos_text; DROP TABLE IF EXISTS indexed;",
            )?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS photos (
                path TEXT PRIMARY KEY,
                folder TEXT NOT NULL,
                size INTEGER NOT NULL,
                modified INTEGER NOT NULL,
                sidecar_size INTEGER NOT NULL,
                sidecar_modified INTEGER NOT NULL,
                record TEXT NOT NULL,
                captured TEXT,
                camera TEXT,
                lens TEXT,
                rating INTEGER
            );
            -- Folders `index` has read whole: what a query may answer from here.
            CREATE TABLE IF NOT EXISTS indexed (folder TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS prints (
                path TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                modified INTEGER NOT NULL,
                print TEXT NOT NULL
            );
            -- Not a cache: what `crate::safety` knows of each file, kept across
            -- version bumps (never dropped above).
            CREATE TABLE IF NOT EXISTS checksums (
                path TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                modified INTEGER NOT NULL,
                sha256 TEXT NOT NULL,
                checked INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vectors (
                path TEXT NOT NULL,
                model TEXT NOT NULL,
                size INTEGER NOT NULL,
                modified INTEGER NOT NULL,
                vector BLOB NOT NULL,
                PRIMARY KEY (path, model)
            );
            CREATE INDEX IF NOT EXISTS photos_folder ON photos(folder);
            CREATE INDEX IF NOT EXISTS photos_captured ON photos(captured);",
        )?;
        let fts = search::create_text_table(&db);
        db.pragma_update(None, "user_version", VERSION)?;
        Ok(Catalog {
            db: Mutex::new(db),
            fts,
            damaged: None,
            changes: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// The records of `photos`, in order: from the catalogue where the files
    /// haven't changed, read again (in parallel) and stored where they have.
    /// A photo that can't be found gets an empty record.
    pub fn records(&self, photos: &[PathBuf]) -> Vec<Record> {
        self.records_counted(photos).0
    }

    /// As [`Catalog::records`], and how many were read from their files.
    pub(crate) fn records_counted(&self, photos: &[PathBuf]) -> (Vec<Record>, usize) {
        let stamps: Vec<Option<Stamp>> = photos.par_iter().map(|p| stamp(p)).collect();
        let known = self.lookup(photos);
        let mut out: Vec<Option<Record>> = photos
            .iter()
            .zip(&stamps)
            .map(|(p, s)| {
                let (have, record) = known.get(&key(p))?;
                (Some(*have) == *s).then(|| record.clone())
            })
            .collect();
        let missing: Vec<usize> = (0..photos.len()).filter(|&i| out[i].is_none()).collect();
        if missing.is_empty() {
            return (out.into_iter().map(Option::unwrap_or_default).collect(), 0);
        }
        let read_count = missing.len();
        let fresh: Vec<(usize, Record)> =
            missing.par_iter().map(|&i| (i, read(&photos[i]))).collect();
        self.store(
            fresh
                .iter()
                .filter_map(|(i, r)| Some((&photos[*i], stamps[*i]?, r))),
        );
        for (i, r) in fresh {
            out[i] = Some(r);
        }
        (
            out.into_iter().map(Option::unwrap_or_default).collect(),
            read_count,
        )
    }

    /// One photo's record (see [`Catalog::records`]).
    pub fn record(&self, photo: &Path) -> Record {
        self.records(&[photo.to_path_buf()])
            .pop()
            .unwrap_or_default()
    }

    fn lookup(&self, photos: &[PathBuf]) -> HashMap<String, (Stamp, Record)> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut q) = db.prepare_cached(
            "SELECT size, modified, sidecar_size, sidecar_modified, record FROM photos WHERE path = ?1",
        ) else {
            return HashMap::new();
        };
        photos
            .iter()
            .filter_map(|p| {
                let k = key(p);
                let row = q
                    .query_row([&k], |r| {
                        Ok((
                            Stamp {
                                size: r.get(0)?,
                                modified: r.get(1)?,
                                sidecar_size: r.get(2)?,
                                sidecar_modified: r.get(3)?,
                            },
                            r.get::<_, String>(4)?,
                        ))
                    })
                    .optional()
                    .ok()??;
                let record = serde_json::from_str(&row.1).ok()?;
                Some((k, (row.0, record)))
            })
            .collect()
    }

    /// How many times this process has stored, forgotten or replaced photos'
    /// rows: a background job compares it with the last value it saw and
    /// skips its pass when nothing changed. (Another process's changes
    /// aren't counted; the job is then a pass late, not wrong.)
    pub fn changes(&self) -> u64 {
        self.changes.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn changed(&self) {
        self.changes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn store<'a>(&self, rows: impl Iterator<Item = (&'a PathBuf, Stamp, &'a Record)>) {
        self.changed();
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(tx) = db.transaction() else { return };
        {
            let Ok(mut q) = tx.prepare_cached(
                "INSERT OR REPLACE INTO photos
                 (path, folder, size, modified, sidecar_size, sidecar_modified, record, captured, camera, lens, rating)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            ) else {
                return;
            };
            for (path, s, r) in rows {
                let folder = path
                    .parent()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default();
                let Ok(json) = serde_json::to_string(r) else {
                    continue;
                };
                let k = key(path);
                if self.fts {
                    search::forget_text(&tx, &k);
                }
                let _ = q.execute(params![
                    k,
                    folder,
                    s.size,
                    s.modified,
                    s.sidecar_size,
                    s.sidecar_modified,
                    json,
                    r.shot.captured,
                    r.shot.camera,
                    r.shot.lens,
                    r.info.rating,
                ]);
                if self.fts {
                    search::add_text(&tx, &k, &query::search_text(path, &r.info));
                }
            }
        }
        let _ = tx.commit();
    }

    /// Photos whose folder can be reached but whose file is gone (moved or
    /// deleted outside the app), with the size the file had.
    pub fn missing(&self) -> Vec<(PathBuf, i64)> {
        let rows: Vec<(String, String, i64)> = {
            let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let Ok(mut q) = db.prepare("SELECT path, folder, size FROM photos ORDER BY path")
            else {
                return Vec::new();
            };
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        };
        let reachable = reachable(rows.iter().map(|r| r.1.as_str()));
        rows.into_par_iter()
            .filter(|(path, folder, _)| {
                reachable.contains(folder) && !amb_engine::source_path(Path::new(path)).exists()
            })
            .map(|(path, _, size)| (PathBuf::from(path), size))
            .collect()
    }

    /// Every photo in the catalogue, newest first, as last read. The files
    /// aren't looked at (only whether each folder can be reached), so this
    /// stays quick for hundreds of thousands of photos; indexing and showing
    /// a folder keep the records current.
    pub fn all(&self) -> Vec<Entry> {
        self.entries("", Vec::new()).unwrap_or_default()
    }

    /// The photos in `folder` (and its subfolders when `subfolders`), as
    /// [`Catalog::all`] gives them, from one query on the folder column: a
    /// caller that wants one folder doesn't parse the whole catalogue.
    pub fn entries_in(&self, folder: &Path, subfolders: bool) -> Vec<Entry> {
        let (f, prefix) = folder_and_prefix(folder);
        let found = if subfolders {
            self.entries(
                "folder = ?1 OR substr(folder, 1, length(?2)) = ?2",
                vec![f.into(), prefix.into()],
            )
        } else {
            self.entries("folder = ?1", vec![f.into()])
        };
        found.unwrap_or_default()
    }

    /// The photos whose row meets the SQL `condition` (all when empty), in
    /// the order of [`Catalog::all`]; `None` when the query can't run.
    fn entries(&self, condition: &str, args: Vec<rusqlite::types::Value>) -> Option<Vec<Entry>> {
        self.entries_counted(condition, args).map(|(e, _)| e)
    }

    /// As [`Catalog::entries`], and how many rows were left out because
    /// their record doesn't parse (a row from an older shape that `VERSION`
    /// wasn't raised for): a blank record would show as an unrated,
    /// keyword-less photo, which is worse than a missing one.
    pub(crate) fn entries_counted(
        &self,
        condition: &str,
        args: Vec<rusqlite::types::Value>,
    ) -> Option<(Vec<Entry>, usize)> {
        let rows: Vec<(String, String, String)> = {
            let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let filter = if condition.is_empty() {
                String::new()
            } else {
                format!("WHERE {condition}")
            };
            let mut q = db
                .prepare(&format!(
                    "SELECT path, folder, record FROM photos {filter} ORDER BY captured DESC, path"
                ))
                .ok()?;
            q.query_map(rusqlite::params_from_iter(args), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .ok()?
            .collect::<Result<_, _>>()
            .ok()?
        };
        let reachable = reachable(rows.iter().map(|r| r.1.as_str()));
        let total = rows.len();
        let entries: Vec<Entry> = rows
            .into_par_iter()
            .filter_map(|(path, folder, json)| {
                Some(Entry {
                    path: PathBuf::from(path),
                    record: serde_json::from_str(&json).ok()?,
                    offline: !reachable.contains(&folder),
                })
            })
            .collect();
        let skipped = total - entries.len();
        Some((entries, skipped))
    }

    /// The folders with photos, each with how many, sorted by path.
    pub fn folders(&self) -> Vec<FolderCount> {
        let rows: Vec<(String, i64)> = {
            let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let Ok(mut q) =
                db.prepare("SELECT folder, COUNT(*) FROM photos GROUP BY folder ORDER BY folder")
            else {
                return Vec::new();
            };
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        };
        let reachable = reachable(rows.iter().map(|r| r.0.as_str()));
        rows.into_iter()
            .map(|(folder, n)| FolderCount {
                offline: !reachable.contains(&folder),
                folder: PathBuf::from(folder),
                photos: n as usize,
            })
            .collect()
    }

    /// Bring a library folder (and its subfolders) up to date: new and
    /// changed photos are read, photos gone from it are forgotten.
    /// `progress(done, total)` follows along. A folder that can't be
    /// reached (an unplugged drive) is left as it was, its photos offline.
    pub fn index(&self, root: &Path, progress: &dyn Fn(usize, usize)) -> Result<Indexed, String> {
        if !root.is_dir() {
            return Ok(Indexed {
                offline: true,
                ..Default::default()
            });
        }
        let (listed, unreadable) = crate::folder::tree_paths_checked(root)?;
        let paths: Vec<PathBuf> = listed.into_iter().map(|(p, _)| p).collect();
        let mut read = 0;
        progress(0, paths.len());
        for (i, chunk) in paths.chunks(INDEX_CHUNK).enumerate() {
            read += self.records_counted(chunk).1;
            progress(
                (i * INDEX_CHUNK + chunk.len()).min(paths.len()),
                paths.len(),
            );
        }
        let seen: HashSet<String> = paths.iter().map(|p| key(p)).collect();
        let gone: Vec<PathBuf> = self
            .paths_under(root)
            .into_iter()
            .filter(|p| !seen.contains(p))
            .map(PathBuf::from)
            // A folder that couldn't be read hasn't lost its photos.
            .filter(|p| !unreadable.iter().any(|u| p.starts_with(u)))
            .collect();
        self.forget(&gone);
        if unreadable.is_empty() {
            self.mark_indexed(root);
        }
        Ok(Indexed {
            photos: paths.len(),
            read,
            forgotten: gone.len(),
            offline: false,
            unreadable: unreadable.len(),
        })
    }

    /// The sizes and times last seen for `photo`'s files, so caches keyed by
    /// them (thumbnails) still find it while its drive is unplugged.
    pub fn stamp_of(&self, photo: &Path) -> Option<Stamp> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.query_row(
            "SELECT size, modified, sidecar_size, sidecar_modified FROM photos WHERE path = ?1",
            [key(photo)],
            |r| {
                Ok(Stamp {
                    size: r.get(0)?,
                    modified: r.get(1)?,
                    sidecar_size: r.get(2)?,
                    sidecar_modified: r.get(3)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    /// The catalogued photos in `folder` and its subfolders.
    pub(crate) fn paths_under(&self, folder: &Path) -> Vec<String> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let (f, prefix) = folder_and_prefix(folder);
        let Ok(mut q) = db.prepare(
            "SELECT path FROM photos WHERE folder = ?1 OR substr(folder, 1, length(?2)) = ?2",
        ) else {
            return Vec::new();
        };
        q.query_map(params![f, prefix], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    /// Catalogue the photos in `dirs` and their subfolders. Returns how many
    /// photos there are and how many had to be read from their files.
    pub fn scan(&self, dirs: &[PathBuf]) -> Result<(usize, usize), String> {
        let mut paths = Vec::new();
        for d in dirs {
            paths.extend(crate::folder::tree_paths(d)?.into_iter().map(|(p, _)| p));
        }
        let (records, read) = self.records_counted(&paths);
        Ok((records.len(), read))
    }

    /// Forget `photos` (their files stay).
    pub fn forget(&self, photos: &[PathBuf]) {
        if photos.is_empty() {
            return;
        }
        self.changed();
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(tx) = db.transaction() else { return };
        for p in photos {
            if self.fts {
                search::forget_text(&tx, &key(p));
            }
            let _ = tx.execute("DELETE FROM photos WHERE path = ?1", [key(p)]);
        }
        let _ = tx.commit();
    }

    /// Forget every photo in `folder` and its subfolders.
    pub fn forget_folder(&self, folder: &Path) -> usize {
        self.unmark_indexed(folder);
        self.changed();
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let (f, prefix) = folder_and_prefix(folder);
        if self.fts {
            let _ = db.execute(
                "DELETE FROM photos_text WHERE rowid IN (SELECT rowid FROM photos
                 WHERE folder = ?1 OR substr(folder, 1, length(?2)) = ?2)",
                params![f, prefix],
            );
        }
        db.execute(
            "DELETE FROM photos WHERE folder = ?1 OR substr(folder, 1, length(?2)) = ?2",
            params![f, prefix],
        )
        .unwrap_or(0)
    }

    pub fn stats(&self) -> Stats {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let count = |sql: &str| {
            db.query_row(sql, [], |r| r.get::<_, i64>(0))
                .map_or(0, |n| n as usize)
        };
        Stats {
            photos: count("SELECT COUNT(*) FROM photos"),
            folders: count("SELECT COUNT(DISTINCT folder) FROM photos"),
        }
    }
}

fn key(photo: &Path) -> String {
    photo.display().to_string()
}

/// A folder as stored, and the start its subfolders share ("/a" and "/a/").
fn folder_and_prefix(folder: &Path) -> (String, String) {
    let f = folder.display().to_string();
    let sep = std::path::MAIN_SEPARATOR;
    let prefix = format!("{}{sep}", f.trim_end_matches(sep));
    (f, prefix)
}

/// Which of these folders can be reached now, each looked at once.
fn reachable<'a>(folders: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let unique: HashSet<&str> = folders.collect();
    unique
        .into_par_iter()
        .filter(|f| Path::new(f).is_dir())
        .map(str::to_string)
        .collect()
}
