// SPDX-License-Identifier: GPL-3.0-or-later
//! A damaged catalogue file: found, put aside and started again. A file
//! SQLite can't open is replaced at once ([`is_damaged`]); damage inside one
//! that still opens is found by a scan ([`check`]), and the file is replaced
//! the next time it is opened ([`replace_marked`]).

use std::path::{Path, PathBuf};

use rusqlite::Connection;

/// Whether SQLite says the file is not a catalogue it can read at all.
pub(super) fn is_damaged(e: &rusqlite::Error) -> bool {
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
pub(super) fn move_aside(path: &Path) -> Result<PathBuf, String> {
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

/// The note a scan leaves beside a catalogue that is damaged inside.
fn marker(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".check");
    PathBuf::from(name)
}

/// What SQLite finds wrong inside the file, if anything.
fn fault(db: &Connection) -> Option<String> {
    match db.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)) {
        Ok(line) => (line != "ok").then_some(line),
        Err(e) => is_damaged(&e).then(|| e.to_string()),
    }
}

/// Look through the whole file for damage (about 30 ms for 100,000 photos).
/// The queries themselves answer "no photos" from a damaged page, so a scan
/// would seem to work and change nothing.
pub(super) fn check(db: &Connection) -> Result<(), String> {
    let Some(fault) = fault(db) else {
        return Ok(());
    };
    let path = Path::new(db.path().unwrap_or_default());
    let noted = amb_presets::files::write_atomic(&marker(path), b"");
    let next = match noted {
        Ok(()) => "Start Ambrotype again, or run the command again, and a new one is made".into(),
        Err(e) => format!("Delete it to have a new one made ({e})"),
    };
    Err(format!(
        "The catalogue {} is damaged ({fault}). {next}. Photos and edits are safe in their sidecars.",
        path.display()
    ))
}

/// Put the catalogue at `path` aside when a scan marked it as damaged and it
/// still is; its new path.
pub(super) fn replace_marked(path: &Path) -> Result<Option<PathBuf>, String> {
    let marker = marker(path);
    if !marker.exists() {
        return Ok(None);
    }
    let damaged = Connection::open(path).is_ok_and(|db| fault(&db).is_some());
    let moved = damaged.then(|| move_aside(path)).transpose()?;
    let _ = std::fs::remove_file(&marker);
    Ok(moved)
}
