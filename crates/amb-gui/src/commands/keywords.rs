// SPDX-License-Identifier: GPL-3.0-or-later
//! The Keywords dialog's commands: the tree with counts, rename, merge,
//! move and remove on every photo, and synonyms (`amb_library::keywords`).

use crate::*;
use amb_library::keywords::{self as kw, Edit, Node};
use commands::library::change_one;

/// The keywords as a tree with their counts and synonyms, A to Z.
#[tauri::command]
pub(crate) async fn keywords_tree() -> Res<Vec<Node>> {
    tauri::async_runtime::spawn_blocking(|| {
        let infos = kw::current(folder::catalog());
        Ok(kw::tree(infos.iter().map(|(_, i)| i), &kw::load_synonyms()))
    })
    .await?
}

/// What a keyword change did: photos changed, and a line for each that
/// couldn't be written (the rest are still changed).
#[derive(Default, Serialize)]
pub(crate) struct KeywordsDone {
    pub(crate) changed: usize,
    pub(crate) errors: Vec<String>,
}

/// Make `edits` on every photo that has the keyword and can be reached (the
/// open photo through its session), with one read of the catalogue, and
/// carry the synonyms along. A photo or keyword that fails is listed; the
/// rest are still changed.
fn edit_everywhere(
    slot: &Mutex<Option<Session>>,
    edits: &[Edit],
    progress: &(dyn Fn(usize, usize) + Sync),
) -> KeywordsDone {
    let write = |path: &Path, edit: &Edit| {
        let change = library::InfoChange {
            keyword_edit: Some(edit.clone()),
            ..Default::default()
        };
        change_one(slot, &path.display().to_string(), &change)
            .map(|_| ())
            .map_err(|e| e.text().to_string())
    };
    let mut out = KeywordsDone::default();
    match kw::apply_edits(folder::catalog(), edits, false, &write, progress) {
        Ok(report) => {
            out.changed = report.changed.len();
            out.errors = report.errors;
        }
        Err(e) => out.errors.push(e),
    }
    for edit in edits {
        if let Err(e) = kw::follow_synonyms(edit) {
            out.errors.push(e);
        }
    }
    out
}

/// Rename or merge keywords (`from`, names or paths, become `to`).
/// "keywords-progress" says [photos done, photos].
#[tauri::command]
pub(crate) async fn keywords_rename(
    from: Vec<String>,
    to: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<KeywordsDone> {
    let slot = state.session.clone();
    let edits: Vec<Edit> = from
        .into_iter()
        .map(|from| Edit::Rename {
            from,
            to: to.clone(),
        })
        .collect();
    let progress = crate::progress::throttled(&app, "keywords-progress");
    Ok(
        tauri::async_runtime::spawn_blocking(move || edit_everywhere(&slot, &edits, &progress))
            .await?,
    )
}

/// Put a keyword and what is under it under `under` (empty: the top).
#[tauri::command]
pub(crate) async fn keywords_move(
    path: String,
    under: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<KeywordsDone> {
    let slot = state.session.clone();
    let progress = crate::progress::throttled(&app, "keywords-progress");
    Ok(tauri::async_runtime::spawn_blocking(move || {
        edit_everywhere(&slot, &[Edit::Move { path, under }], &progress)
    })
    .await?)
}

/// Remove keywords and what is under them from every photo.
#[tauri::command]
pub(crate) async fn keywords_remove(
    paths: Vec<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<KeywordsDone> {
    let slot = state.session.clone();
    let edits: Vec<Edit> = paths
        .into_iter()
        .map(|path| Edit::Remove { path })
        .collect();
    let progress = crate::progress::throttled(&app, "keywords-progress");
    Ok(
        tauri::async_runtime::spawn_blocking(move || edit_everywhere(&slot, &edits, &progress))
            .await?,
    )
}

/// Set the other words a keyword is found by (none: remove them).
#[tauri::command]
pub(crate) fn keywords_synonyms(path: String, words: Vec<String>) -> Res<()> {
    kw::set_synonyms(&path, &words).map_err(Into::into)
}

/// Every keyword path's synonyms, for the library's search box.
#[tauri::command]
pub(crate) fn keywords_aliases() -> Res<BTreeMap<String, Vec<String>>> {
    Ok(kw::load_synonyms().synonyms)
}
