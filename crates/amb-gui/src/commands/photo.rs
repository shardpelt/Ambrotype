// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening a photo and editing it: edits, info, the clipboard, lens database.

use crate::*;
use commands::library::remember_keywords;

#[derive(Serialize)]
pub(crate) struct Opened {
    pub(crate) info: session::PhotoInfo,
    pub(crate) state: session::StateInfo,
    /// The sidecar the previous photo's unsaved edits were saved to, if any.
    pub(crate) saved_previous: Option<String>,
}

#[tauri::command]
pub(crate) fn take_initial_path(state: tauri::State<'_, AppState>) -> Option<String> {
    locked(&state.initial_path).take()
}

#[tauri::command]
pub(crate) fn editor_schema() -> Vec<schema::Panel> {
    schema::panels()
}

#[tauri::command]
pub(crate) async fn pick_photo(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Open a photo")
        .add_filter("Photos", &folder::photo_extensions())
        .add_filter("All files", &["*"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// Pick several photos (for the collage maker).
#[tauri::command]
pub(crate) async fn pick_photos(app: tauri::AppHandle) -> Res<Vec<folder::FolderPhoto>> {
    let paths: Vec<PathBuf> = app
        .dialog()
        .file()
        .set_title("Add photos")
        .add_filter("Photos", &folder::photo_extensions())
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect();
    tauri::async_runtime::spawn_blocking(move || folder::describe(paths))
        .await
        .map_err(Into::into)
}

/// Pick a folder and list its raws (for the collage maker).
#[tauri::command]
pub(crate) async fn pick_photo_folder(
    app: tauri::AppHandle,
) -> Res<Option<Vec<folder::FolderPhoto>>> {
    let Some(dir) = app
        .dialog()
        .file()
        .set_title("Add a folder of photos")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || folder::list_dir(&dir).map(Some))
        .await?
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn open_photo(
    path: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<Opened> {
    let slot = state.session.clone();
    let proof = *locked(&state.proof);
    let opened = tauri::async_runtime::spawn_blocking(move || {
        // The photo that's open already (another interface's page asking
        // again) keeps its edits and history.
        if let Some(s) = locked(&slot).as_ref() {
            if s.path == Path::new(&path) {
                let opened = Opened {
                    info: s.info(),
                    state: s.state_info(),
                    saved_previous: None,
                };
                return Ok((opened, s.sidecar.clone()));
            }
        }
        let mut s = Session::open(Path::new(&path))?;
        s.on_screen = true;
        s.set_proof(proof);
        let sidecar = s.sidecar.clone();
        let mut guard = locked(&slot);
        // Moving to another photo keeps the edits: save them first, like
        // Lightroom writing its sidecars as you go.
        let saved_previous = match guard.as_mut() {
            Some(prev) if prev.has_unsaved_edits() => Some(prev.save_sidecar()?),
            _ => None,
        };
        // A bulk job may have written this sidecar since it was read above.
        // One that can't be read now (a Lightroom catalogue is away) doesn't
        // stop the photo from opening: the first save says so.
        let _ = s.reload_sidecar();
        let opened = Opened {
            info: s.info(),
            state: s.state_info(),
            saved_previous,
        };
        *guard = Some(s);
        Ok::<_, String>((opened, sidecar))
    })
    .await??;
    let (opened, sidecar) = opened;
    *locked(&state.sidecar_watch) = watch_sidecar(app, &sidecar);
    Ok(opened)
}

/// Tell the page ("sidecar-changed") when the open photo's sidecar changes
/// on disk; [`reload_sidecar`] then tells our own saves from other writers.
pub(crate) fn watch_sidecar(
    app: tauri::AppHandle,
    sidecar: &Path,
) -> Option<notify::RecommendedWatcher> {
    use notify::{EventKind, RecursiveMode, Watcher};
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = sidecar.parent()?.to_path_buf();
    let target = sidecar.file_name()?.to_os_string();
    let pending = Arc::new(AtomicBool::new(false));
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        let ours = event
            .paths
            .iter()
            .any(|p| p.file_name() == Some(target.as_os_str()));
        let written = matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
        );
        if ours && written && !pending.swap(true, Ordering::SeqCst) {
            let (app, pending) = (app.clone(), pending.clone());
            std::thread::spawn(move || {
                // Let the writer finish.
                std::thread::sleep(std::time::Duration::from_millis(300));
                pending.store(false, Ordering::SeqCst);
                use tauri::Emitter;
                let _ = app.emit("sidecar-changed", ());
            });
        }
    })
    .ok()?;
    watcher.watch(&dir, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

#[derive(Serialize)]
pub(crate) struct Reloaded {
    pub(crate) state: session::StateInfo,
    /// Develop settings that changed.
    pub(crate) changes: usize,
}

/// Take the sidecar's settings, rating and keywords if something else
/// changed it since we read or wrote it. `None` when it is as we left it.
#[tauri::command(async)]
pub(crate) fn reload_sidecar(state: tauri::State<'_, AppState>) -> Res<Option<Reloaded>> {
    let mut guard = state.session();
    let Some(s) = guard.as_mut() else {
        return Ok(None);
    };
    Ok(s.reload_sidecar()?.map(|changes| Reloaded {
        state: s.state_info(),
        changes,
    }))
}

#[derive(Serialize)]
pub(crate) struct Executed {
    pub(crate) state: session::StateInfo,
    pub(crate) notes: Vec<String>,
}

/// Run commands on the open photo. `path`, the photo they were made for, is
/// optional so custom interfaces written before it keep working.
#[tauri::command(async)]
pub(crate) fn execute(
    commands: Vec<Command>,
    group: Option<String>,
    path: Option<String>,
    ai_ok: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Executed> {
    execute_on(
        state.inner(),
        &commands,
        group.as_deref(),
        path.as_deref(),
        ai_ok,
    )
}

/// [`execute`] without Tauri, so a test can call it.
fn execute_on(
    state: &AppState,
    commands: &[Command],
    group: Option<&str>,
    path: Option<&str>,
    ai_ok: Option<bool>,
) -> Res<Executed> {
    let mut guard = state.session();
    let s = guard.as_mut().ok_or("no photo open")?;
    if let Some(path) = path {
        s.ensure_open(path)?;
    }
    // A lone Undo or Redo with nothing to undo is no error here: the page's
    // own idea of what can be undone goes stale (pickers, plugins, an agent's
    // sidecar). `amb` and the protocol keep the error.
    let spare = match commands {
        [Command::Undo] => !s.state.can_undo(),
        [Command::Redo] => !s.state.can_redo(),
        _ => false,
    };
    let outcomes = if spare {
        Vec::new()
    } else {
        s.execute_asking(commands, group, ai_ok.unwrap_or(false))?
    };
    let notes = outcomes
        .iter()
        .flat_map(|o| {
            o.notes
                .iter()
                .cloned()
                .chain(o.clamped.iter().map(|c| c.to_string()))
        })
        .collect();
    Ok(Executed {
        state: s.state_info(),
        notes,
    })
}

#[tauri::command(async)]
pub(crate) fn save_sidecar(state: tauri::State<'_, AppState>) -> Res<String> {
    let mut guard = state.session();
    guard
        .as_mut()
        .ok_or("no photo open")?
        .save_sidecar()
        .map_err(Into::into)
}

#[derive(Serialize)]
pub(crate) struct InfoState {
    pub(crate) info: amb_protocol::sidecar::PhotoInfo,
    /// Keywords used lately, for suggestions.
    pub(crate) recent: Vec<String>,
}

pub(crate) fn info_state(state: &AppState) -> Res<InfoState> {
    let info = state
        .session()
        .as_ref()
        .map(|s| s.info.clone())
        .unwrap_or_default();
    let recent = state.prefs(|p| p.recent_keywords.clone())?;
    Ok(InfoState { info, recent })
}

/// The open photo's rating and keywords.
#[tauri::command(async)]
pub(crate) fn photo_info(state: tauri::State<'_, AppState>) -> Res<InfoState> {
    info_state(state.inner())
}

/// Set the open photo's rating and keywords; they're written to its sidecar
/// at once. `path` is the photo the page's info is about (optional, as for
/// `execute`), and `was` the info it changed: only what differs is written.
#[tauri::command(async)]
pub(crate) fn set_photo_info(
    info: amb_protocol::sidecar::PhotoInfo,
    was: Option<amb_protocol::sidecar::PhotoInfo>,
    path: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Res<InfoState> {
    set_info_on(state.inner(), info, was, path.as_deref())
}

/// [`set_photo_info`] without Tauri, so a test can call it.
fn set_info_on(
    state: &AppState,
    info: amb_protocol::sidecar::PhotoInfo,
    was: Option<amb_protocol::sidecar::PhotoInfo>,
    path: Option<&str>,
) -> Res<InfoState> {
    let saved = {
        let mut guard = state.session();
        let s = guard.as_mut().ok_or("no photo is open")?;
        if let Some(path) = path {
            s.ensure_open(path)?;
        }
        let info = match was {
            Some(was) => amb_library::info::change_onto(&was, &info, &s.info),
            None => info,
        };
        // Only Rotate and Flip turn a photo: a rating or keyword written
        // with the info the page had keeps the turn made since.
        let info = amb_protocol::sidecar::PhotoInfo {
            orientation: s.info.orientation,
            ..info
        };
        s.set_info(&info)?
    };
    remember_keywords(state, &saved.keywords);
    info_state(state)
}

/// The settings `commands` would change on the open photo, as preview
/// overrides; nothing is applied (a preset's look while hovering it).
#[tauri::command(async)]
pub(crate) fn trial_overrides(
    commands: Vec<Command>,
    state: tauri::State<'_, AppState>,
) -> Res<serde_json::Map<String, serde_json::Value>> {
    let guard = state.session();
    let s = guard.as_ref().ok_or("no photo open")?;
    let mut trial = s.state.clone();
    trial.execute_all(&commands)?;
    let before = s.state.to_json()["settings"].clone();
    let after = trial.to_json()["settings"].clone();
    let mut out: serde_json::Map<String, serde_json::Value> = after
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| before.get(k.as_str()) != Some(*v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    // A setting the commands reset shows at its default (a preset applied
    // to the original resets the look first).
    for k in before.as_object().into_iter().flatten().map(|(k, _)| k) {
        if after.get(k.as_str()).is_none() {
            if let Some(d) = amb_presets::registry::Registry::builtin()
                .lookup(k)
                .and_then(|t| t.default)
                .filter(|d| !d.is_null())
            {
                out.insert(k.clone(), d);
            }
        }
    }
    Ok(out)
}

#[derive(Serialize)]
pub(crate) struct LensDbState {
    /// Where a downloaded database goes, and whether one is there.
    pub(crate) dir: Option<String>,
    pub(crate) timestamp: Option<u64>,
    /// Lenses the editor has now (from any database found).
    pub(crate) lenses: Option<usize>,
    /// A UI test is running: nothing is downloaded by itself.
    pub(crate) testing: bool,
}

/// The lens database: what the editor has, and the downloaded one.
#[tauri::command]
pub(crate) fn lens_db_state(state: tauri::State<'_, AppState>) -> LensDbState {
    let dir = amb_library::lensdb::user_dir();
    LensDbState {
        timestamp: dir
            .as_deref()
            .and_then(amb_library::lensdb::installed_timestamp),
        dir: dir.map(|d| d.display().to_string()),
        lenses: state
            .lens
            .get()
            .map(|l| l.db.as_ref().map_or(0, |db| db.lenses.len())),
        testing: crate::uitest::current().is_some(),
    }
}

/// Download lensfun's database (or update it), then load it.
#[tauri::command]
pub(crate) async fn fetch_lens_db(state: tauri::State<'_, AppState>) -> Res<LensDbState> {
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || -> Res<()> {
        amb_library::lensdb::fetch(None, false)?;
        let _ = lens.set(LensSources::load_default());
        Ok(())
    })
    .await??;
    // The open photo's cached lens profile came from the old database.
    if let Some(s) = state.session().as_mut() {
        s.forget_lens();
    }
    Ok(lens_db_state(state))
}

/// Long edge of a photo copied to the clipboard: big enough to paste into a
/// chat, mail or document, small enough to copy at once.
const COPY_EDGE: usize = 3072;

/// Put a photo, with its edit, on the clipboard as a picture (the open
/// photo with its edit as it is now, saved or not). Returns its size.
#[tauri::command]
pub(crate) async fn copy_image(
    app: tauri::AppHandle,
    path: String,
    state: tauri::State<'_, AppState>,
) -> Res<(u32, u32)> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    let rgb = tauri::async_runtime::spawn_blocking(move || -> Res<_> {
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let none = Default::default();
        let jpeg = {
            let mut guard = locked(&slot);
            match guard.as_mut().filter(|s| s.path == Path::new(&path)) {
                Some(s) => {
                    // In sRGB, not the monitor's colours the preview is in.
                    let screen = std::mem::replace(&mut s.on_screen, false);
                    let p = s.preview(COPY_EDGE, &none, false, false, lens);
                    s.on_screen = screen;
                    p.jpeg?
                }
                None => {
                    drop(guard);
                    Session::open(Path::new(&path))?
                        .preview(COPY_EDGE, &none, false, false, lens)
                        .jpeg?
                }
            }
        };
        amb_library::duplicates::decode_jpeg(&jpeg)
            .ok_or_else(|| "couldn't render the photo".to_string())
            .map_err(Into::into)
    })
    .await??;
    let (w, h) = rgb.dimensions();
    let rgba: Vec<u8> = rgb.pixels().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    app.clipboard()
        .write_image(&tauri::image::Image::new_owned(rgba, w, h))
        .map_err(|e| format!("couldn't copy to the clipboard: {e}"))?;
    Ok((w, h))
}

/// Put text (a file's path) on the clipboard.
#[tauri::command]
pub(crate) fn copy_text(app: tauri::AppHandle, text: String) -> Res<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard().write_text(text).map_err(Into::into)
}

/// The camera profiles for the open photo's camera; `None` while the
/// profile folders are still being read.
#[tauri::command(async)]
pub(crate) fn camera_profiles(state: tauri::State<'_, AppState>) -> Res<Option<Vec<String>>> {
    let Some(lens) = state.lens.get() else {
        return Ok(None);
    };
    let guard = state.session();
    Ok(Some(
        guard
            .as_ref()
            .map(|s| s.camera_profiles(lens))
            .unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The editor's state with a synthetic photo open.
    fn with_photo(name: &str) -> (AppState, String) {
        let dir = std::env::temp_dir().join(format!("amb-gui-photo-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.dng");
        amb_testkit::dng::write(
            &path,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &Default::default(),
        )
        .unwrap();
        let _ = std::fs::remove_file(session::sidecar_path(&path));
        let state = AppState::default();
        *state.session() = Some(Session::open(&path).unwrap());
        (state, path.display().to_string())
    }

    #[test]
    fn edits_and_info_for_another_photo_are_refused() {
        let (state, open) = with_photo("refused");
        let other = open.replace("a.dng", "b.dng");
        let edit = [Command::SetParam {
            name: "Exposure2012".into(),
            value: serde_json::json!(0.5),
        }];
        let refused = execute_on(&state, &edit, None, Some(&other), None)
            .err()
            .expect("refused");
        assert_eq!(refused.text(), session::OTHER_PHOTO);
        let info = amb_protocol::sidecar::PhotoInfo {
            rating: Some(5),
            ..Default::default()
        };
        assert!(set_info_on(&state, info.clone(), None, Some(&other)).is_err());
        {
            let guard = state.session();
            let s = guard.as_ref().unwrap();
            assert!(!s.state_info().can_undo, "nothing applied");
            assert_ne!(s.info.rating, Some(5));
        }
        // Named right, or not named (a custom interface), they apply.
        assert!(execute_on(&state, &edit, None, Some(&open), None).is_ok());
        assert!(execute_on(&state, &edit, None, None, None).is_ok());
        let saved = set_info_on(&state, info, None, Some(&open))
            .ok()
            .expect("saved");
        assert_eq!(saved.info.rating, Some(5));
    }

    /// Two quick changes: the page made the second before it heard of the
    /// keyword that came in with the first.
    #[test]
    fn a_second_quick_rating_keeps_what_came_in_with_the_first() {
        use amb_protocol::sidecar::{self, PhotoInfo};
        let (state, open) = with_photo("quick");
        let stars = |n| PhotoInfo {
            rating: Some(n),
            ..Default::default()
        };
        let theirs = PhotoInfo {
            keywords: vec!["theirs".into()],
            ..Default::default()
        };
        let text = sidecar::with_info(None, &theirs).unwrap();
        sidecar::write_atomic(&amb_engine::sidecar_path(Path::new(&open)), &text).unwrap();
        for (was, n) in [(PhotoInfo::default(), 3), (stars(3), 4)] {
            let saved = set_info_on(&state, stars(n), Some(was), Some(&open));
            let info = saved.ok().expect("saved").info;
            assert_eq!(
                (info.rating, info.keywords),
                (Some(n), theirs.keywords.clone())
            );
        }
    }

    /// The rating is in the sidecar, so it isn't reported as failed because
    /// the recent keywords can't go to the settings file.
    #[test]
    fn a_settings_file_that_cant_be_written_does_not_fail_a_rating() {
        let (state, open) = with_photo("settings");
        // Its folder is a file, so nothing can be written there.
        let in_the_way = Path::new(&open).with_file_name("a.dng");
        *locked(&state.config_path) = Some(in_the_way.join("settings.json"));
        let info = amb_protocol::sidecar::PhotoInfo {
            rating: Some(5),
            keywords: vec!["sea".into()],
            ..Default::default()
        };
        let saved = set_info_on(&state, info, None, Some(&open))
            .ok()
            .expect("saved");
        assert_eq!(saved.info.rating, Some(5));
        assert_eq!(saved.recent, ["sea"]);
    }

    #[test]
    fn a_spare_undo_or_redo_is_quiet() {
        let (state, _) = with_photo("spare");
        for cmd in [Command::Undo, Command::Redo] {
            let r = execute_on(&state, &[cmd], None, None, None)
                .ok()
                .expect("quiet");
            assert!(r.notes.is_empty() && !r.state.can_undo && !r.state.can_redo);
        }
        // Not alone, it keeps its error.
        assert!(execute_on(&state, &[Command::Undo, Command::Undo], None, None, None).is_err());
    }
}
