// SPDX-License-Identifier: GPL-3.0-or-later
//! Backups: checking that a backup folder holds the photos, and keeping
//! copies of the catalogue file itself in `backups/` beside it.

use super::checksums::known;
use super::{photo_files, reachable, sha256_file};
use crate::catalog::Catalog;
use amb_presets::linked::file_stamp;
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// A new catalogue backup is made on opening when the newest is older than this (days).
const BACKUP_EVERY_DAYS: u64 = 7;
/// How many catalogue backups are kept, the newest.
const BACKUPS_KEPT: usize = 5;
const SECONDS_PER_DAY: u64 = 86_400;
/// The folder of backups, beside the catalogue file.
const BACKUP_DIR: &str = "backups";
/// After a failed backup, `auto` waits this long before trying again (hours):
/// a full disk or a read-only folder would otherwise cost a `VACUUM INTO` at every open.
const RETRY_AFTER_HOURS: u64 = 24;
/// What a failed backup left (the error text), in the backup folder.
const LAST_ERROR: &str = "last-error";
/// Subfolders of the catalogue's folder (the editor's config folder, see
/// `catalog::default_path`) whose `.json` files the app can't rebuild.
const CONFIG_SUBFOLDERS: [&str; 4] = ["collections", "flat-fields", "styles", "watermarks"];
/// A config file bigger than this (bytes) is not copied: none of ours is near it.
const MAX_CONFIG_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The most config files copied in one backup.
const MAX_CONFIG_FILES: usize = 10_000;

/// What a backup check found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BackupReport {
    /// Photos with an identical copy in the backup.
    pub found: usize,
    /// No file of that name and size in the backup.
    pub missing: Vec<PathBuf>,
    /// A file of that name and size is there, but its bytes differ (or the original can't be read).
    pub different: Vec<PathBuf>,
    /// Not looked at: their folder can't be reached.
    pub offline: usize,
    pub stopped: bool,
    /// Folders that couldn't be read: their photos were not checked.
    pub unreadable: usize,
}

/// Check that every photo (of `folders`, or all catalogued) has an
/// identical copy anywhere under `backup_root`, found by file name and
/// size, then by SHA-256 against the catalogue's (hashed when it has none
/// current). Writes nothing.
pub fn check_backup(
    cat: &Catalog,
    folders: &[PathBuf],
    backup_root: &Path,
    progress: &dyn Fn(usize, usize),
    stop: &AtomicBool,
) -> Result<BackupReport, String> {
    if !backup_root.is_dir() {
        return Err(format!("{}: not a folder", backup_root.display()));
    }
    let mut index: HashMap<(OsString, u64), Vec<PathBuf>> = HashMap::new();
    index_files(backup_root, &mut index);
    let (files, unreadable) = photo_files(cat, folders);
    let total = files.len();
    let mut report = BackupReport {
        unreadable,
        ..BackupReport::default()
    };
    progress(0, total);
    for (i, file) in files.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        check_one(cat, file, &index, stop, &mut report);
        progress(i + 1, total);
    }
    Ok(report)
}

fn check_one(
    cat: &Catalog,
    file: &Path,
    index: &HashMap<(OsString, u64), Vec<PathBuf>>,
    stop: &AtomicBool,
    report: &mut BackupReport,
) {
    let Some((size, modified)) = file_stamp(file) else {
        if reachable(file) {
            report.missing.push(file.to_path_buf());
        } else {
            report.offline += 1;
        }
        return;
    };
    let name = file.file_name().unwrap_or_default().to_os_string();
    let Some(copies) = index.get(&(name, size.max(0) as u64)) else {
        report.missing.push(file.to_path_buf());
        return;
    };
    // The catalogue's checksum, while the file is as it was then: a
    // damaged original must not make a good backup look bad.
    let sha = match known(cat, file) {
        Some(k) if (k.size, k.modified) == (size, modified) => k.sha256,
        _ => match sha256_file(file, stop) {
            Ok(Some(s)) => s,
            Ok(None) => {
                report.stopped = true;
                return;
            }
            Err(_) => {
                report.different.push(file.to_path_buf());
                return;
            }
        },
    };
    for copy in copies {
        match sha256_file(copy, stop) {
            Ok(Some(s)) if s == sha => {
                report.found += 1;
                return;
            }
            Ok(None) => {
                report.stopped = true;
                return;
            }
            _ => {}
        }
    }
    report.different.push(file.to_path_buf());
}

/// Every file under `dir` by (name, size); links are not followed.
fn index_files(dir: &Path, index: &mut HashMap<(OsString, u64), Vec<PathBuf>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            index_files(&e.path(), index);
        } else if kind.is_file() {
            if let Ok(m) = e.metadata() {
                index
                    .entry((e.file_name(), m.len()))
                    .or_default()
                    .push(e.path());
            }
        }
    }
}

/// Copy the catalogue into `backups/` beside it as `catalog-YYYY-MM-DD.db`
/// (SQLite's `VACUUM INTO`: a consistent copy while it is in use), and its
/// owner's own files (collections, styles, ...) as `config-YYYY-MM-DD/`;
/// keep the newest few. Returns the catalogue copy's path. A failure is
/// also written to `backups/last-error`, which makes `auto` wait a day.
pub fn backup_catalogue(cat: &Catalog) -> Result<PathBuf, String> {
    let file = cat
        .with_db(|db| db.path().map(PathBuf::from))
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("this catalogue is kept in memory only: nothing to back up")?;
    let dir = file.parent().unwrap_or(Path::new(".")).join(BACKUP_DIR);
    let made = backup_into(cat, &file, &dir);
    let marker = dir.join(LAST_ERROR);
    match &made {
        Ok(_) => {
            let _ = std::fs::remove_file(&marker);
        }
        Err(e) => {
            let _ = amb_presets::files::write_atomic(&marker, e.as_bytes());
        }
    }
    made
}

fn backup_into(cat: &Catalog, file: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days((secs / SECONDS_PER_DAY) as i64);
    let date = format!("{y:04}-{m:02}-{d:02}");
    let target = dir.join(format!("catalog-{date}.db"));
    // Made under a name of this process first, so a half copy is never a
    // backup and two programs never share one.
    let partial = dir.join(format!("catalog-{}.partial", std::process::id()));
    let _ = std::fs::remove_file(&partial);
    let copied = cat
        .with_db(|db| db.execute("VACUUM INTO ?1", [partial.display().to_string()]))
        .map_err(|e| format!("backing up the catalogue: {e}"))
        // `rename` replaces today's copy in one step: it is never gone half way.
        .and_then(|_| {
            std::fs::rename(&partial, &target).map_err(|e| format!("{}: {e}", target.display()))
        });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    let config = file.parent().unwrap_or(Path::new("."));
    copy_config(config, dir, &date, MAX_CONFIG_FILES, MAX_CONFIG_FILE_BYTES)?;
    prune(dir, BACKUPS_KEPT);
    Ok(target)
}

/// Copy the `.json` files of `config` (and of `CONFIG_SUBFOLDERS`) into
/// `dir/config-<date>/`. Built beside it and renamed in, so it is whole or
/// not there; an older folder of the same day (our own copy) is replaced.
pub(super) fn copy_config(
    config: &Path,
    dir: &Path,
    date: &str,
    max_files: usize,
    max_bytes: u64,
) -> Result<(), String> {
    let tmp = dir.join(format!("config-{date}.{}.partial", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let done = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&tmp)?;
        let mut count = 0;
        let mut folders = vec![PathBuf::new()];
        folders.extend(CONFIG_SUBFOLDERS.iter().map(PathBuf::from));
        'all: for sub in folders {
            let Ok(entries) = std::fs::read_dir(config.join(&sub)) else {
                continue;
            };
            for e in entries.flatten() {
                let path = e.path();
                let json = path.extension().is_some_and(|x| x == "json");
                let Ok(meta) = e.metadata() else { continue };
                if !json || !meta.is_file() || meta.len() > max_bytes {
                    continue;
                }
                if count >= max_files {
                    break 'all;
                }
                std::fs::create_dir_all(tmp.join(&sub))?;
                std::fs::copy(&path, tmp.join(&sub).join(e.file_name()))?;
                count += 1;
            }
        }
        let made = dir.join(format!("config-{date}"));
        let _ = std::fs::remove_dir_all(&made);
        std::fs::rename(&tmp, made)
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("backing up the config files: {e}"));
    }
    Ok(())
}

/// Backup on opening: when the newest is older than a week. Quietly
/// does nothing for a catalogue in memory or without photos yet.
pub(crate) fn auto(cat: &Catalog) {
    let Some(file) = cat.with_db(|db| db.path().map(PathBuf::from)) else {
        return;
    };
    if file.as_os_str().is_empty() || cat.stats().photos == 0 {
        return;
    }
    let dir = file.parent().unwrap_or(Path::new(".")).join(BACKUP_DIR);
    if newest_age(&dir)
        .is_some_and(|a| a < Duration::from_secs(BACKUP_EVERY_DAYS * SECONDS_PER_DAY))
    {
        return;
    }
    let failed_lately = std::fs::metadata(dir.join(LAST_ERROR))
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            t.elapsed().unwrap_or_default() < Duration::from_secs(RETRY_AFTER_HOURS * 3600)
        });
    if failed_lately {
        return;
    }
    let _ = backup_catalogue(cat);
}

/// How old the newest backup in `dir` is (`None`: there is none).
fn newest_age(dir: &Path) -> Option<Duration> {
    backups(dir)
        .into_iter()
        .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
        .max()
        .map(|t| t.elapsed().unwrap_or_default())
}

/// The backups in `dir`, oldest first (the date in the name sorts).
pub(super) fn backups(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("catalog-") && n.ends_with(".db"))
        })
        .collect();
    v.sort();
    v
}

/// Delete all but the newest `keep` backups in `dir`.
pub(super) fn prune(dir: &Path, keep: usize) {
    let all = backups(dir);
    for old in all.iter().take(all.len().saturating_sub(keep)) {
        let _ = std::fs::remove_file(old);
    }
    let mut configs: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("config-") && !n.ends_with(".partial"))
        })
        .collect();
    configs.sort();
    for old in configs.iter().take(configs.len().saturating_sub(keep)) {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// The date of a day number (days since 1970-01-01), proleptic Gregorian.
pub(super) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}
