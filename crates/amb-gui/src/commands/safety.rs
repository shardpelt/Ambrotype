// SPDX-License-Identifier: GPL-3.0-or-later
//! Check library (library → Organise): verify files, check a backup, and
//! where the space goes (`amb_library::safety`). Progress goes to the page
//! as `safety-progress` ([done, total]); `safety_stop` ends a check after
//! the file under way.

use crate::*;
use amb_library::safety;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set by Stop in the dialog; read between files.
static SAFETY_STOP: AtomicBool = AtomicBool::new(false);

/// Hash the photos of `folders` (all catalogued when empty) and compare
/// them with the checksums kept; photos are never written.
#[tauri::command]
pub(crate) async fn safety_verify(
    folders: Vec<String>,
    older_than_days: u32,
    app: tauri::AppHandle,
) -> Res<safety::VerifyReport> {
    SAFETY_STOP.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let opts = safety::VerifyOptions {
            folders: folders.iter().map(PathBuf::from).collect(),
            only_older_than_days: older_than_days,
        };
        let progress = crate::progress::throttled(&app, "safety-progress");
        Ok(safety::verify(
            folder::catalog(),
            &opts,
            &progress,
            &SAFETY_STOP,
        )?)
    })
    .await?
}

/// Find each photo in the backup folder `root` and compare the bytes.
#[tauri::command]
pub(crate) async fn safety_backup_check(
    root: String,
    folders: Vec<String>,
    app: tauri::AppHandle,
) -> Res<safety::BackupReport> {
    SAFETY_STOP.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        let progress = crate::progress::throttled(&app, "safety-progress");
        Ok(safety::check_backup(
            folder::catalog(),
            &folders,
            Path::new(&root),
            &progress,
            &SAFETY_STOP,
        )?)
    })
    .await?
}

/// Bytes and photos by folder, year and camera, from the catalogue.
#[tauri::command]
pub(crate) async fn safety_space() -> Res<safety::SpaceReport> {
    tauri::async_runtime::spawn_blocking(|| Ok(safety::space(folder::catalog()))).await?
}

/// End the check under way after the file it is on.
#[tauri::command]
pub(crate) fn safety_stop() {
    SAFETY_STOP.store(true, Ordering::Relaxed);
}
