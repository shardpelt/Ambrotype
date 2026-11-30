// SPDX-License-Identifier: GPL-3.0-or-later
//! Flat-field profiles for the Film Negative panel: the saved ones, a picker
//! for the shot of the bare light, and making a profile from it
//! (`amb_ops::flat_field`).

use crate::*;
use amb_library::flat_fields::{self, SavedFlatField};

/// The saved profiles, by name.
#[tauri::command]
pub(crate) fn flat_fields_list() -> Vec<SavedFlatField> {
    flat_fields::editor_dir()
        .map(|d| flat_fields::list(&d))
        .unwrap_or_default()
}

/// Pick the photo of the bare light source.
#[tauri::command]
pub(crate) async fn pick_flat_shot(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("A shot of the bare light: no film, bright but not clipped")
        .add_filter("Photos", &folder::photo_extensions())
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// Make a profile from `shot` and save it as `name`.
#[tauri::command]
pub(crate) async fn make_flat_field(shot: String, name: String) -> Res<SavedFlatField> {
    let dir = flat_fields::editor_dir().ok_or("no config folder for the flat-field profiles")?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(amb_ops::flat_field::make_and_save(
            Path::new(&shot),
            &name,
            &dir,
        )?)
    })
    .await?
}
