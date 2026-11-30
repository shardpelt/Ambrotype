// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved flat-field profiles: one JSON file per light setup in the editor's
//! config folder (so `amb` and the editor share them), named by the file's
//! stem. `amb:FlatField` holds the file's path.

use std::path::{Path, PathBuf};

use amb_engine::flat_field::FlatField;

/// A saved profile: its name (the file's stem) and where it is.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SavedFlatField {
    pub name: String,
    pub path: PathBuf,
}

/// The folder the editor keeps its flat-field profiles in.
pub fn editor_dir() -> Option<PathBuf> {
    Some(crate::editor_config_dir()?.join("flat-fields"))
}

/// Write the profile as `<dir>/<slug of name>.json`, replacing one of the
/// same name.
pub fn save(dir: &Path, name: &str, field: &FlatField) -> Result<SavedFlatField, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("give the flat-field profile a name".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let slug = crate::slug(name, "flat-field");
    let path = dir.join(format!("{slug}.json"));
    amb_presets::files::write_atomic(&path, field.to_json().as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(SavedFlatField { name: slug, path })
}

/// The profiles in the folder by name; files that aren't profiles are skipped.
pub fn list(dir: &Path) -> Vec<SavedFlatField> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<SavedFlatField> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter(|p| amb_engine::flat_field::load(p).is_ok())
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some(SavedFlatField { name, path })
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

/// A profile by `.json` path, or by name (any case).
pub fn find(dir: &Path, name_or_path: &str) -> Result<SavedFlatField, String> {
    let as_path = Path::new(name_or_path);
    if name_or_path.to_lowercase().ends_with(".json") && as_path.is_file() {
        let name = as_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Ok(SavedFlatField {
            name,
            path: as_path.to_path_buf(),
        });
    }
    let wanted = crate::slug(name_or_path, "flat-field");
    list(dir)
        .into_iter()
        .find(|s| s.name == wanted)
        .ok_or_else(|| {
            format!(
                "No flat-field profile called “{name_or_path}”. `amb flatfield list` shows them."
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_lists_and_finds_by_name() {
        let dir = std::env::temp_dir().join(format!("amb-flatfields-{}", std::process::id()));
        let light = vec![0.5f32; 20 * 10 * 3];
        let field = FlatField::from_image(&light, 20, 10).expect("a good shot");
        let saved = save(&dir, "Copy Stand 1", &field).expect("saves");
        assert_eq!(saved.name, "copy-stand-1");
        std::fs::write(dir.join("notes.json"), "{}").expect("stray file");
        assert_eq!(list(&dir), vec![saved.clone()]);
        assert_eq!(find(&dir, "COPY STAND 1").expect("found"), saved);
        assert!(find(&dir, "other").is_err());
        assert!(save(&dir, "  ", &field).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
