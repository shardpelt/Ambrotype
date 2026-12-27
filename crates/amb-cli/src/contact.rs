// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb contact`: contact sheets, the photos small on pages to print.

use std::collections::BTreeMap;
use std::path::Path;

use amb_export::contact::{Sheet, Style, paper};

use crate::render::export_settings;

/// Contact sheets of the photos named (folders: the photos in them) at `out`.
pub(crate) fn contact(
    args: &[&str],
    out: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<String, String> {
    let photos = crate::organise::photos(args)?;
    let mut sheet = Sheet::default();
    if let Some(s) = options.get("--style") {
        sheet.style =
            Style::from_name(s).ok_or_else(|| format!("bad --style {s:?} (film, plain)"))?;
        if sheet.style == Style::Plain {
            sheet.columns = 5;
        }
    }
    if let Some(c) = options.get("--columns") {
        sheet.columns = c
            .parse()
            .ok()
            .filter(|c| (1..=20).contains(c))
            .ok_or_else(|| format!("bad --columns {c:?} (1 to 20)"))?;
    }
    if let Some(p) = options.get("--paper") {
        (sheet.width, sheet.height) =
            paper(p).ok_or_else(|| format!("bad --paper {p:?} (see amb print --list)"))?;
    }
    if options.contains_key("--landscape") {
        (sheet.width, sheet.height) = (sheet.height, sheet.width);
    }
    sheet.title = options
        .get("--title")
        .map(|t| t.to_string())
        .unwrap_or_default();
    // A PDF takes its pages as JPEGs; the export settings matter for images.
    let mut export = if out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        amb_export::ExportSettings::new(amb_export::Format::Jpeg)
    } else {
        export_settings(out, options)?
    };
    export.resize = amb_export::Resize::None;
    let sources: Vec<&Path> = photos.iter().map(|p| p.as_path()).collect();
    let files = amb_library::contact::files(photos.len(), &sheet, out);
    amb_ops::output::refuse_own_outputs(&sources, &files, export.small_copy.is_some())?;
    let written = amb_library::contact::write(&photos, &sheet, &export, out)?;
    let pages = &written.pages;
    if json {
        return serde_json::to_string_pretty(&serde_json::json!({
            "pages": pages,
            "failed": written.failed,
            "not_rendered": written.not_rendered,
            "photos": photos.len(),
            "per_page": sheet.per_page(),
            "width": sheet.width,
            "height": sheet.height,
        }))
        .map_err(|e| e.to_string());
    }
    Ok(pages
        .iter()
        .map(|p| format!("wrote {}", p.display()))
        .collect::<Vec<_>>()
        .join("\n")
        + &format!(
            "\n{} photo(s), {} a page ({} × {} px, 300 dpi){}",
            photos.len(),
            sheet.per_page(),
            sheet.width,
            sheet.height,
            crate::render::lacking(&written.not_rendered)
        )
        + &written
            .failed
            .iter()
            .map(|(p, why)| format!("\nleft out: {} ({why})", p.display()))
            .collect::<String>())
}
