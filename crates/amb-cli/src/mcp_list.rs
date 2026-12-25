// SPDX-License-Identifier: GPL-3.0-or-later
//! The `list_photos` tool: one page of a folder's photos, small enough for a
//! client to take.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Photos `list_photos` returns by default, and at most (a page, not the folder).
const LIST_LIMIT_DEFAULT: usize = 200;
/// A page ends early past this many characters of photos (a client takes
/// about 25,000 tokens).
const LIST_PAGE_CHARS: usize = 60_000;
pub(crate) const LIST_LIMIT_MAX: usize = 1000;

pub(crate) fn list_photos(dir: &Path, args: &Value) -> Result<Value, String> {
    let number = |key: &str| args.get(key).and_then(Value::as_u64).map(|n| n as usize);
    let limit = number("limit")
        .unwrap_or(LIST_LIMIT_DEFAULT)
        .clamp(1, LIST_LIMIT_MAX);
    let offset = number("offset").unwrap_or(0);
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    files.sort();
    let is_photo = |p: &Path| amb_engine::raw::is_raw_path(p) || amb_engine::raster::is_raster(p);
    let raw_stems: std::collections::HashSet<String> = files
        .iter()
        .filter(|p| amb_engine::raw::is_raw_path(p))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .collect();
    let all: Vec<&PathBuf> = files
        .iter()
        .filter(|p| {
            let jpeg_of_raw = amb_engine::raster::is_raster(p)
                && p.file_stem()
                    .is_some_and(|s| raw_stems.contains(&s.to_string_lossy().to_lowercase()));
            (is_photo(p) && !jpeg_of_raw) || amb_engine::virtual_copy_of(p).is_some()
        })
        .collect();
    let total = all.len();
    // Sidecars are read for the page only.
    let mut chars = 0;
    let photos: Vec<Value> = all
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|p| {
            let xmp = amb_engine::sidecar_text(p);
            let info = xmp
                .as_deref()
                .map(amb_protocol::sidecar::read_info)
                .unwrap_or_default();
            let edited = xmp
                .as_deref()
                .and_then(|t| amb_presets::xmp::parse_crs(t).ok())
                .is_some_and(|s| !s.is_empty());
            json!({
                "photo": p.display().to_string(),
                "copy_of": amb_engine::virtual_copy_of(p).map(|(raw, _)| raw.display().to_string()),
                "rating": info.rating,
                "label": info.label,
                "flag": info.flag,
                "keywords": info.keywords,
                "edited": edited,
            })
        })
        // The first one always goes, so a page is never empty.
        .take_while(|photo| {
            let first = chars == 0;
            chars += photo.to_string().len();
            first || chars <= LIST_PAGE_CHARS
        })
        .collect();
    let mut page = json!({ "folder": dir.display().to_string(), "total": total, "offset": offset, "photos": photos });
    let next = offset.saturating_add(page["photos"].as_array().map_or(0, Vec::len));
    if next < total {
        page["next_offset"] = next.into();
    }
    Ok(page)
}
