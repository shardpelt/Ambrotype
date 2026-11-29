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

/// Make `edit` on every photo that has the keyword and can be reached (the
/// open photo through its session), and carry the synonyms along. Returns
/// how many photos changed.
fn edit_everywhere(slot: &Mutex<Option<Session>>, edit: Edit) -> Res<usize> {
    let change = library::InfoChange {
        keyword_edit: Some(edit.clone()),
        ..Default::default()
    };
    let mut n = 0;
    for (path, info) in kw::current(folder::catalog()) {
        if kw::edit_info(&info, &edit).is_some() {
            change_one(slot, &path.display().to_string(), &change)?;
            n += 1;
        }
    }
    kw::follow_synonyms(&edit)?;
    Ok(n)
}

/// Rename or merge keywords (`from`, names or paths, become `to`).
#[tauri::command]
pub(crate) async fn keywords_rename(
    from: Vec<String>,
    to: String,
    state: tauri::State<'_, AppState>,
) -> Res<usize> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut n = 0;
        for f in from {
            n += edit_everywhere(
                &slot,
                Edit::Rename {
                    from: f,
                    to: to.clone(),
                },
            )?;
        }
        Ok(n)
    })
    .await?
}

/// Put a keyword and what is under it under `under` (empty: the top).
#[tauri::command]
pub(crate) async fn keywords_move(
    path: String,
    under: String,
    state: tauri::State<'_, AppState>,
) -> Res<usize> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || edit_everywhere(&slot, Edit::Move { path, under }))
        .await?
}

/// Remove keywords and what is under them from every photo.
#[tauri::command]
pub(crate) async fn keywords_remove(
    paths: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Res<usize> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut n = 0;
        for path in paths {
            n += edit_everywhere(&slot, Edit::Remove { path })?;
        }
        Ok(n)
    })
    .await?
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
