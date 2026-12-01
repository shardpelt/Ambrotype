// SPDX-License-Identifier: GPL-3.0-or-later
//! File care from the library (Organise): moving, renaming and deleting
//! photos with their sidecars and companions (`amb_library::files`),
//! finding photos moved outside the app, and metadata
//! templates. The catalogue and collections follow every move.

use crate::*;
use amb_library::files::{self, Done, Planned, Target};

/// What a move would do, photo by photo, before anything happens.
#[tauri::command]
pub(crate) async fn files_plan(paths: Vec<String>, target: Target) -> Res<Vec<Planned>> {
    tauri::async_runtime::spawn_blocking(move || {
        files::plan(
            &paths.iter().map(PathBuf::from).collect::<Vec<_>>(),
            &target,
        )
    })
    .await?
    .map_err(Into::into)
}

/// What moving did, and where the open photo is now, if it moved.
#[derive(Serialize)]
pub(crate) struct Moved {
    #[serde(flatten)]
    done: Done,
    reopen: Option<String>,
    /// Collections that couldn't be written, one line each.
    collection_errors: Vec<String>,
}

/// What looking for moved photos found, and the collections it couldn't update.
#[derive(Serialize)]
pub(crate) struct FoundMoved {
    found: Vec<(PathBuf, PathBuf)>,
    collection_errors: Vec<String>,
}

/// Carry out a plan (or, given a done move's files reversed, undo it).
/// The open photo's edits are saved first, and it is closed when it moves;
/// the page opens it again from `reopen`.
#[tauri::command]
pub(crate) async fn files_apply(
    plan: Vec<Planned>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<Moved> {
    let slot = state.session.clone();
    let collections = commands::catalog::collections_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || {
        let open = close_if_touched(
            &slot,
            plan.iter().flat_map(|p| p.files.iter().map(|f| &f.0)),
        )?;
        let done = files::apply(&plan);
        let collection_errors = follow(&done.moves, collections.as_deref());
        let reopen = open.map(|o| {
            done.moves
                .iter()
                .find(|(a, _)| *a == o)
                .map_or(o.clone(), |(_, b)| b.clone())
                .display()
                .to_string()
        });
        Ok(Moved {
            done,
            reopen,
            collection_errors,
        })
    })
    .await?
}

/// Move photos and all their files to the system's trash. Returns how many
/// files went, whether the open photo was one of them (it is closed), and
/// the paths refused because they aren't photos' files.
#[tauri::command]
pub(crate) async fn files_trash(
    paths: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Res<(usize, bool, Vec<String>)> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let all: Vec<PathBuf> = photos.iter().flat_map(|p| files::companions(p)).collect();
        let closed = close_if_touched(&slot, photos.iter().chain(&all))?.is_some();
        let (n, refused) = files::trash_checked(&photos)?;
        folder::catalog().forget(&photos);
        Ok((n, closed, refused))
    })
    .await?
}

/// Save and close the open photo when one of `files` is it (or its source
/// file). Returns its path when it was closed.
fn close_if_touched<'a>(
    slot: &Mutex<Option<Session>>,
    files: impl Iterator<Item = &'a PathBuf>,
) -> Res<Option<PathBuf>> {
    let files: std::collections::HashSet<&PathBuf> = files.collect();
    let mut guard = locked(slot);
    let touched = guard.as_ref().is_some_and(|s| {
        files.contains(&s.path) || files.contains(&amb_engine::source_path(&s.path))
    });
    if !touched {
        return Ok(None);
    }
    if let Some(s) = guard.as_mut().filter(|s| s.has_unsaved_edits()) {
        s.save_sidecar()?;
    }
    Ok(guard.take().map(|s| s.path))
}

/// The catalogue and collections follow moved files.
fn follow(moves: &[(PathBuf, PathBuf)], collections: Option<&Path>) -> Vec<String> {
    folder::catalog().forget(&moves.iter().map(|m| m.0.clone()).collect::<Vec<_>>());
    collections.map_or_else(Vec::new, |dir| {
        amb_library::collections::relink(dir, moves).errors
    })
}

/// Photos the catalogue knows whose files are gone from a folder that can
/// be reached (moved or deleted outside the app).
#[tauri::command]
pub(crate) async fn files_missing() -> Res<Vec<String>> {
    tauri::async_runtime::spawn_blocking(|| {
        Ok(folder::catalog()
            .missing()
            .into_iter()
            .map(|(p, _)| p.display().to_string())
            .collect())
    })
    .await?
}

/// Look for the missing photos in `folder` (and its subfolders) by name
/// and size; the ones found are followed there (catalogue, collections).
/// Returns them, old and new.
#[tauri::command]
pub(crate) async fn files_find_moved(folder: String, app: tauri::AppHandle) -> Res<FoundMoved> {
    let collections = commands::catalog::collections_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || {
        let found = files::find_moved(&folder::catalog().missing(), Path::new(&folder));
        let collection_errors = follow(&found, collections.as_deref());
        // Read where they are now, so All photos lists them at once.
        folder::catalog().records(&found.iter().map(|f| f.1.clone()).collect::<Vec<_>>());
        Ok(FoundMoved {
            found,
            collection_errors,
        })
    })
    .await?
}

/// A saved set of metadata to give photos at once (Lightroom's metadata
/// presets): title, caption, creator, copyright and keywords.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct MetadataTemplate {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) title: Option<String>,
    #[serde(default)]
    pub(crate) caption: Option<String>,
    #[serde(default)]
    pub(crate) creator: Option<String>,
    #[serde(default)]
    pub(crate) copyright: Option<String>,
    #[serde(default)]
    pub(crate) keywords: Vec<String>,
}

#[tauri::command]
pub(crate) fn metadata_templates(state: tauri::State<'_, AppState>) -> Res<Vec<MetadataTemplate>> {
    state.prefs(|p| p.metadata_templates.clone())
}

/// Save a template (replacing one with its name), or with no fields but
/// the name, delete it.
#[tauri::command]
pub(crate) fn save_metadata_template(
    template: MetadataTemplate,
    delete: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<MetadataTemplate>> {
    let name = template.name.trim().to_string();
    if name.is_empty() {
        return Err("the template needs a name".into());
    }
    state.change_prefs(|p| {
        let all = &mut p.metadata_templates;
        all.retain(|t| !t.name.eq_ignore_ascii_case(&name));
        if delete != Some(true) {
            all.push(MetadataTemplate { name, ..template });
            all.sort_by_key(|t| t.name.to_lowercase());
        }
    })?;
    metadata_templates(state)
}
