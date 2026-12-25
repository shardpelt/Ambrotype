// SPDX-License-Identifier: GPL-3.0-or-later
//! The library: folders, thumbnails, info edits, virtual copies.

use crate::*;
use tauri::Emitter;

/// The raws in the open photo's folder, for the filmstrip.
#[tauri::command]
pub(crate) async fn folder_photos(path: String) -> Res<Vec<folder::FolderPhoto>> {
    tauri::async_runtime::spawn_blocking(move || folder::list(Path::new(&path)))
        .await?
        .map_err(Into::into)
}

/// One photo as the viewer's info panel shows it: the library's record (its
/// rating, label, flag, keywords, title, and the shot from its header) and
/// the file's size.
#[derive(Serialize)]
pub(crate) struct PhotoDetails {
    #[serde(flatten)]
    photo: library::LibraryPhoto,
    bytes: Option<u64>,
}

#[tauri::command]
pub(crate) async fn photo_details(path: String) -> Res<PhotoDetails> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let photo = library::list_paths(std::slice::from_ref(&p))
            .0
            .into_iter()
            .next()
            .ok_or_else(|| format!("{path}: not found"))?;
        let bytes = std::fs::metadata(amb_engine::source_path(&p))
            .ok()
            .map(|m| m.len());
        Ok(PhotoDetails { photo, bytes })
    })
    .await?
}

/// The JPEGs shot with these raws, which the library shows as one photo
/// with the raw (Filter → File: JPEG only lists them).
#[tauri::command]
pub(crate) async fn library_twin_jpegs(paths: Vec<String>) -> Res<Vec<library::LibraryPhoto>> {
    tauri::async_runtime::spawn_blocking(move || {
        let raws: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        library::list_paths(&amb_library::folder::raw_twins(&raws)).0
    })
    .await
    .map_err(Into::into)
}

/// A small JPEG of a raw for the filmstrip (cached in the app's cache folder).
#[tauri::command]
pub(crate) async fn thumbnail(
    path: String,
    edge: Option<u32>,
    edited: Option<bool>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<Response> {
    let cache = app
        .path()
        .app_cache_dir()
        .ok()
        .map(|d| d.join("thumbnails"));
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let edge = edge.unwrap_or(folder::THUMB_EDGE);
        if edited == Some(true) {
            let lens = lens.get().unwrap_or_else(|| empty_lens());
            folder::edited_thumbnail(Path::new(&path), edge, cache.as_deref(), lens)
        } else {
            folder::thumbnail(Path::new(&path), edge, cache.as_deref())
        }
        .map(Response::new)
    })
    .await?
    .map_err(Into::into)
}

/// Watch `dirs` (the library's folders and the filmstrip's) for photos
/// added, removed or renamed, and tell the page ("folder-changed", at most
/// about once a second). Sidecars are ignored, so our own saves don't
/// trigger it. An empty list stops watching.
#[tauri::command]
pub(crate) fn watch_folders(
    dirs: Vec<String>,
    recursive: bool,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    use notify::{EventKind, RecursiveMode, Watcher};
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut slot = locked(&state.folder_watch);
    *slot = None;
    if dirs.is_empty() {
        return Ok(());
    }
    let pending = Arc::new(AtomicBool::new(false));
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        let photos = event
            .paths
            .iter()
            .any(|p| amb_engine::raw::is_raw_path(p) || amb_engine::raster::is_raster(p));
        let relevant = matches!(
            event.kind,
            EventKind::Create(_)
                | EventKind::Remove(_)
                | EventKind::Modify(notify::event::ModifyKind::Name(_))
        );
        if photos && relevant && !pending.swap(true, Ordering::SeqCst) {
            let (app, pending) = (app.clone(), pending.clone());
            std::thread::spawn(move || {
                // Let a copy of many files finish first.
                std::thread::sleep(std::time::Duration::from_millis(900));
                pending.store(false, Ordering::SeqCst);
                use tauri::Emitter;
                let _ = app.emit("folder-changed", ());
            });
        }
    })?;
    let mode = if recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };
    for dir in &dirs {
        // A folder that's gone just isn't watched.
        let _ = watcher.watch(Path::new(dir), mode);
    }
    *slot = Some(watcher);
    Ok(())
}

/// The raws in a folder (and any `more` folders shown with it), with
/// ratings, labels, keywords and capture times. A folder among several that
/// can't be read is told in a `library-unread` event.
#[tauri::command]
pub(crate) async fn library_list(
    dir: String,
    more: Option<Vec<String>>,
    subfolders: Option<bool>,
    app: tauri::AppHandle,
) -> Res<Vec<library::LibraryPhoto>> {
    tauri::async_runtime::spawn_blocking(move || {
        let dirs: Vec<PathBuf> = std::iter::once(dir)
            .chain(more.unwrap_or_default())
            .map(PathBuf::from)
            .collect();
        let mut unread = Vec::new();
        let photos = library::list_many(&dirs, subfolders.unwrap_or(false), &mut unread)?;
        if !unread.is_empty() {
            let _ = app.emit("library-unread", unread.join("\n"));
        }
        Ok::<_, String>(photos)
    })
    .await?
    .map_err(Into::into)
}

/// The folders inside `dir`, for the library's folder strip.
#[tauri::command]
pub(crate) async fn library_subfolders(dir: String) -> Res<Vec<amb_library::folder::Subfolder>> {
    tauri::async_runtime::spawn_blocking(move || amb_library::folder::subfolders(Path::new(&dir)))
        .await
        .map_err(Into::into)
}

/// Pick a folder for the library.
#[tauri::command]
pub(crate) async fn library_pick_folder(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Show a folder in the library")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[derive(Serialize)]
pub(crate) struct InfoUpdate {
    pub(crate) path: String,
    pub(crate) info: amb_protocol::sidecar::PhotoInfo,
}

/// What `library_set_info` did: the photos that changed, and a line for each
/// that couldn't (one bad sidecar doesn't stop the rest).
#[derive(Serialize)]
pub(crate) struct InfoDone {
    pub(crate) updates: Vec<InfoUpdate>,
    pub(crate) errors: Vec<String>,
}

/// Run `f` on each of `paths` and carry on past a failure: what worked, with
/// its photo, and a line for each photo that failed ("path: why"). The one
/// loop of the bulk commands, so a bad sidecar in the middle never hides the
/// photos that did change.
pub(crate) fn each_photo<T>(
    paths: Vec<String>,
    mut f: impl FnMut(&str) -> Res<T>,
) -> (Vec<(String, T)>, Vec<String>) {
    let (mut done, mut errors) = (Vec::new(), Vec::new());
    for path in paths {
        match f(&path) {
            Ok(v) => done.push((path, v)),
            Err(e) => errors.push(format!("{path}: {}", e.text())),
        }
    }
    (done, errors)
}

/// Rate, label or keyword many photos: each sidecar is written at once (the
/// open photo's through its session, so the editor stays in step).
#[tauri::command]
pub(crate) async fn library_set_info(
    paths: Vec<String>,
    change: library::InfoChange,
    state: tauri::State<'_, AppState>,
) -> Res<InfoDone> {
    let slot = state.session.clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        let (done, errors) = each_photo(paths, |path| change_one(&slot, path, &change));
        InfoDone {
            updates: done
                .into_iter()
                .map(|(path, info)| InfoUpdate { path, info })
                .collect(),
            errors,
        }
    })
    .await?;
    let updates = &done.updates;
    remember_keywords(&state, updates.iter().flat_map(|u| &u.info.keywords));
    Ok(done)
}

/// Put keywords just written first among the recent ones. The photos have
/// them by now, so a settings file that can't be written is only logged.
pub(crate) fn remember_keywords<'a>(
    state: &AppState,
    keywords: impl IntoIterator<Item = &'a String, IntoIter: DoubleEndedIterator>,
) {
    let saved = state.change_prefs(|p| {
        let recent = &mut p.recent_keywords;
        for k in keywords.into_iter().rev() {
            recent.retain(|r| !r.eq_ignore_ascii_case(k));
            recent.insert(0, k.clone());
        }
        recent.truncate(200);
    });
    if let Err(e) = saved {
        eprintln!("recent keywords: {}", e.text());
    }
}

/// Change one photo's info: through its session when it is the open photo
/// (so the editor stays in step), in its sidecar otherwise.
pub(crate) fn change_one(
    slot: &Mutex<Option<Session>>,
    path: &str,
    change: &library::InfoChange,
) -> Res<amb_protocol::sidecar::PhotoInfo> {
    let path = Path::new(path);
    library::open_or_file(
        slot,
        path,
        |s| {
            let new = change.apply(&change.base(s.info.clone(), path)?);
            s.set_info(&new).map_err(Into::into)
        },
        || library::change_info(path, change).map_err(Into::into),
        |_| {},
    )
}

/// Make a virtual copy of a photo with its edit as it is now (the open
/// photo's unsaved edit included). Returns the copy's path.
#[tauri::command]
pub(crate) async fn create_virtual_copy(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Res<String> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let photo = PathBuf::from(&path);
        let open = {
            let guard = locked(&slot);
            guard
                .as_ref()
                .filter(|s| s.path == photo)
                .map(|s| (s.state.settings().clone(), s.info.keywords.clone()))
        };
        match open {
            Some((settings, keywords)) => library::create_virtual_copy(&photo, &settings, keywords),
            None => amb_library::virtual_copy::create_from_sidecar(&photo),
        }
        .map(|p| p.display().to_string())
    })
    .await?
    .map_err(Into::into)
}

/// Delete a virtual copy (not while it's open in the editor).
#[tauri::command(async)]
pub(crate) fn delete_virtual_copy(path: String, state: tauri::State<'_, AppState>) -> Res<()> {
    let copy = PathBuf::from(&path);
    let open = state.session().as_ref().is_some_and(|s| s.path == copy);
    if open {
        return Err("this copy is open in the editor; open another photo first".into());
    }
    library::delete_virtual_copy(&copy).map_err(Into::into)
}

/// Pick a folder (import source or destination).
#[tauri::command]
pub(crate) async fn pick_folder(app: tauri::AppHandle, title: String) -> Option<String> {
    app.dialog()
        .file()
        .set_title(&title)
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CmdError;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_failing_photo_in_the_middle_does_not_hide_the_others() {
        let paths: Vec<String> = ["a", "bad", "c"].map(String::from).to_vec();
        let (done, errors) = each_photo(paths, |p| {
            if p == "bad" {
                Err(CmdError::from("read-only sidecar"))
            } else {
                Ok(p.len())
            }
        });
        assert_eq!(done, [("a".to_string(), 1), ("c".to_string(), 1)]);
        assert_eq!(errors, ["bad: read-only sidecar"]);
    }

    /// A bulk change of other photos leaves the photo's lock to the others.
    #[test]
    fn a_bulk_change_does_not_hold_the_photos_lock() {
        let dir = std::env::temp_dir().join(format!("amb-gui-bulk-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photos: Vec<String> = (0..200)
            .map(|i| {
                let p = dir.join(format!("{i}.dng"));
                std::fs::write(&p, b"x").unwrap();
                p.display().to_string()
            })
            .collect();
        let slot = Mutex::new(None);
        let change = library::InfoChange {
            rating: Some(3),
            ..Default::default()
        };
        let (started, done) = (AtomicBool::new(false), AtomicBool::new(false));
        let got = std::thread::scope(|scope| {
            let other = scope.spawn(|| {
                let mut got = 0;
                while !done.load(Ordering::SeqCst) {
                    drop(locked(&slot));
                    got += usize::from(started.load(Ordering::SeqCst));
                }
                got
            });
            for photo in &photos {
                started.store(true, Ordering::SeqCst);
                assert!(change_one(&slot, photo, &change).is_ok());
            }
            done.store(true, Ordering::SeqCst);
            other.join().unwrap()
        });
        std::fs::remove_dir_all(&dir).unwrap();
        // Held for the whole of each write, it is free a few thousand times at most.
        assert!(
            got > 100 * photos.len(),
            "the lock was free only {got} times"
        );
    }
}
