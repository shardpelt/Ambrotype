// SPDX-License-Identifier: GPL-3.0-or-later
//! Making virtual copies: a second edit of a photo, kept as its own sidecar
//! (`amb_engine::new_virtual_copy_path` names it). One home, so the editor,
//! `amb` and operations that split a scan into frames make them alike.

use amb_presets::Value;
use amb_protocol::sidecar::{self, PhotoInfo};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Make a virtual copy of `photo` with `settings` (its edit as it is now)
/// and its keywords, but not its rating, label or flag, as in Lightroom.
/// Returns the copy's path (its sidecar).
pub fn create(
    photo: &Path,
    settings: &BTreeMap<String, Value>,
    keywords: Vec<String>,
) -> Result<PathBuf, String> {
    let copy = amb_engine::new_virtual_copy_path(photo);
    let info = PhotoInfo {
        keywords,
        ..PhotoInfo::default()
    };
    let text = sidecar::merge_with_info("", settings, Some(&info)).map_err(|e| e.to_string())?;
    sidecar::write_atomic(&copy, &text).map_err(|e| e.to_string())?;
    Ok(copy)
}

/// A virtual copy of `photo` with the edit and keywords saved in its sidecar.
pub fn create_from_sidecar(photo: &Path) -> Result<PathBuf, String> {
    let text = amb_engine::sidecar_read(photo)
        .map_err(|e| format!("{}: {e}", amb_engine::sidecar_path(photo).display()))?;
    let settings = text
        .as_deref()
        .and_then(|t| amb_presets::xmp::parse_crs(t).ok())
        .unwrap_or_default();
    let keywords = text
        .as_deref()
        .map(sidecar::read_info)
        .unwrap_or_default()
        .keywords;
    create(photo, &settings, keywords)
}

/// The virtual copies of `photo` that exist (their sidecars), in number order.
pub fn copies_of(photo: &Path) -> Vec<PathBuf> {
    // A bare file name has an empty parent: that is the current folder.
    let dir = photo
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let (source, n) = amb_engine::virtual_copy_of(&p)?;
            (source.file_name() == photo.file_name()).then_some((n, p))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}
