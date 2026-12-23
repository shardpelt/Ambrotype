// SPDX-License-Identifier: GPL-3.0-or-later
//! Library safety: catch silent corruption (checksums kept in the
//! catalogue), check that a backup holds the photos, show where the space
//! goes, and keep the catalogue file itself backed up.
//!
//! Nothing here writes to a photo or a sidecar. The only writes are to
//! the catalogue's own `checksums` table and to its backup folder.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub mod backup;
mod checksums;
mod proof;
mod space;
#[cfg(test)]
mod tests;

pub use backup::{BackupReport, backup_catalogue, check_backup};
pub use checksums::{VerifyOptions, VerifyReport, verify};
#[cfg(test)]
pub(crate) use proof::bad_disk;
pub(crate) use proof::{Proof, can_prove, sha256_on_disk};
pub use space::{SpaceReport, space};

/// How much of a file is read at a time while hashing.
const CHUNK_BYTES: usize = 1 << 20;

/// SHA-256 of a file as lower-case hex; `Ok(None)` when `stop` was set meanwhile.
pub(crate) fn sha256_file(path: &Path, stop: &AtomicBool) -> std::io::Result<Option<String>> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(Some(hex(&hasher.finalize())))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Seconds since 1970-01-01.
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The photos to look at: those of the catalogue in `folders` (and their
/// subfolders), plus what is on disk there; all of the catalogue when
/// `folders` is empty. Each as the file that holds the pixels (a virtual
/// copy is its original), with the JPEG shot beside a raw and each
/// sidecar that exists (it holds the edit), sorted, once. And how many
/// folders could not be read (their photos are not in the list).
fn photo_files(cat: &crate::catalog::Catalog, folders: &[PathBuf]) -> (Vec<PathBuf>, usize) {
    let mut paths: Vec<String> = Vec::new();
    let mut unreadable = 0;
    if folders.is_empty() {
        paths = cat.with_db(|db| {
            let Ok(mut q) = db.prepare("SELECT path FROM photos") else {
                return Vec::new();
            };
            q.query_map([], |r| r.get::<_, String>(0))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        });
    }
    for f in folders {
        paths.extend(cat.paths_under(f));
        if f.is_dir() {
            match crate::folder::tree_paths_checked(f) {
                Ok((found, skipped)) => {
                    unreadable += skipped.len();
                    paths.extend(found.into_iter().map(|(p, _)| p.display().to_string()));
                }
                Err(_) => unreadable += 1,
            }
        } else if f.is_file() {
            paths.push(f.display().to_string());
        }
    }
    let mut files: std::collections::BTreeSet<PathBuf> = paths
        .iter()
        .map(|p| amb_engine::source_path(Path::new(p)))
        .collect();
    let twins = crate::folder::raw_twins(&files.iter().cloned().collect::<Vec<_>>());
    files.extend(twins);
    files.extend(
        paths
            .iter()
            .map(|p| amb_engine::sidecar_path(Path::new(p)))
            .filter(|p| p.is_file()),
    );
    (files.into_iter().collect(), unreadable)
}

/// Whether the file's folder can be reached (a drive that is unplugged is not "missing").
fn reachable(file: &Path) -> bool {
    file.parent().is_none_or(Path::is_dir)
}

/// What the catalogue has kept for a file: size, modified time, SHA-256, when checked.
struct Known {
    size: i64,
    modified: i64,
    sha256: String,
    checked: i64,
}
