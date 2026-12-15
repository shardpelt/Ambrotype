// SPDX-License-Identifier: GPL-3.0-or-later
//! Checksums: each photo's SHA-256 kept in the catalogue's `checksums`
//! table, with the size and modified time it had. A file whose size and
//! time are the same but whose bytes differ was damaged (bit rot, a bad
//! copy): no app that edits a file leaves its date alone.

use super::{now_secs, photo_files, reachable, sha256_file};
use crate::catalog::Catalog;
use amb_presets::linked::file_stamp;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How many photos are checked before their results are written, in one transaction.
const BATCH: usize = 200;
const SECONDS_PER_DAY: i64 = 86_400;

/// What to check.
#[derive(Debug, Clone, Default)]
pub struct VerifyOptions {
    /// Only these folders and their subfolders; empty: every catalogued photo.
    pub folders: Vec<PathBuf>,
    /// Leave out files checked in the last this many days (0: check all).
    pub only_older_than_days: u32,
}

/// What a check found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    /// Files read and compared or stored.
    pub checked: usize,
    /// First time seen: checksum stored.
    pub new: usize,
    /// Size or modified time changed (an edit by some app, not damage): checksum stored again.
    pub changed: usize,
    /// Bytes the same size and date but different: damaged, or unreadable.
    pub damaged: Vec<PathBuf>,
    /// The file is gone from a folder that can be reached.
    pub missing: Vec<PathBuf>,
    /// Left out because checked recently (`only_older_than_days`).
    pub skipped: usize,
    /// Left out because their folder can't be reached (a drive not plugged in).
    pub offline: usize,
    /// Bytes read.
    pub bytes: u64,
    /// Stopped before the end.
    pub stopped: bool,
    /// Folders that couldn't be read: their photos were not checked.
    pub unreadable: usize,
}

/// One photo's change to the table.
enum Write {
    /// Store this size, time and checksum.
    Store(PathBuf, i64, i64, String),
    /// Same file again: only when it was checked.
    Touch(PathBuf),
}

/// Check the files of the library against the checksums kept. Never
/// writes to a photo or sidecar; hashing happens without the catalogue
/// locked, and results are written `BATCH` photos at a time.
pub fn verify(
    cat: &Catalog,
    opts: &VerifyOptions,
    progress: &dyn Fn(usize, usize),
    stop: &AtomicBool,
) -> Result<VerifyReport, String> {
    let (files, unreadable) = photo_files(cat, &opts.folders);
    let total = files.len();
    let mut report = VerifyReport {
        unreadable,
        ..VerifyReport::default()
    };
    let min_age = i64::from(opts.only_older_than_days) * SECONDS_PER_DAY;
    progress(0, total);
    for (b, batch) in files.chunks(BATCH).enumerate() {
        let mut writes = Vec::new();
        for (i, file) in batch.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                report.stopped = true;
                break;
            }
            check_one(cat, file, min_age, stop, &mut report, &mut writes);
            progress(b * BATCH + i + 1, total);
        }
        store(cat, &writes)?;
        if report.stopped {
            break;
        }
    }
    Ok(report)
}

fn check_one(
    cat: &Catalog,
    file: &Path,
    min_age: i64,
    stop: &AtomicBool,
    report: &mut VerifyReport,
    writes: &mut Vec<Write>,
) {
    let Some((mut size, mut modified)) = file_stamp(file) else {
        if reachable(file) {
            report.missing.push(file.to_path_buf());
        } else {
            report.offline += 1;
        }
        return;
    };
    let known = known(cat, file);
    if let Some(k) = &known {
        if min_age > 0 && now_secs() - k.checked < min_age {
            report.skipped += 1;
            return;
        }
    }
    // A file written while it is read is read again, once.
    let mut sha = sha256_file(file, stop);
    if let Ok(Some(_)) = sha {
        if file_stamp(file) != Some((size, modified)) {
            if let Some(s) = file_stamp(file) {
                (size, modified) = s;
            }
            sha = sha256_file(file, stop);
        }
    }
    let sha = match sha {
        Ok(Some(s)) => s,
        Ok(None) => {
            report.stopped = true;
            return;
        }
        Err(_) => {
            // It is there but can't be read through: as bad as damaged.
            report.damaged.push(file.to_path_buf());
            return;
        }
    };
    report.checked += 1;
    report.bytes += size.max(0) as u64;
    let store = Write::Store(file.to_path_buf(), size, modified, sha.clone());
    match known {
        None => {
            report.new += 1;
            writes.push(store);
        }
        Some(k) if (k.size, k.modified) != (size, modified) => {
            report.changed += 1;
            writes.push(store);
        }
        Some(k) if k.sha256 == sha => writes.push(Write::Touch(file.to_path_buf())),
        // Keep the old checksum, so it stays damaged on the next check.
        Some(_) => report.damaged.push(file.to_path_buf()),
    }
}

/// What the catalogue kept for `file`.
pub(super) fn known(cat: &Catalog, file: &Path) -> Option<super::Known> {
    cat.with_db(|db| {
        db.prepare_cached("SELECT size, modified, sha256, checked FROM checksums WHERE path = ?1")
            .ok()?
            .query_row([file.display().to_string()], |r| {
                Ok(super::Known {
                    size: r.get(0)?,
                    modified: r.get(1)?,
                    sha256: r.get(2)?,
                    checked: r.get(3)?,
                })
            })
            .optional()
            .ok()
            .flatten()
    })
}

fn store(cat: &Catalog, writes: &[Write]) -> Result<(), String> {
    if writes.is_empty() {
        return Ok(());
    }
    let now = now_secs();
    cat.with_db(|db| {
        let tx = db.transaction().map_err(|e| e.to_string())?;
        for w in writes {
            match w {
                Write::Store(p, size, modified, sha) => tx.execute(
                    "INSERT OR REPLACE INTO checksums (path, size, modified, sha256, checked)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![p.display().to_string(), size, modified, sha, now],
                ),
                Write::Touch(p) => tx.execute(
                    "UPDATE checksums SET checked = ?2 WHERE path = ?1",
                    params![p.display().to_string(), now],
                ),
            }
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    })
}
