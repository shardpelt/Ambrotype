// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb collage`: photos on a layout's canvas (moved whole out of library.rs).

use crate::*;

/// `amb collage`: photos, each developed with its own sidecar, on a layout's
/// canvas; pages when there are more photos than cells.
pub(crate) fn collage(
    layout: &str,
    photos: &[&str],
    out: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<(), String> {
    use amb_export::collage::{self, Canvas, Placement, Template};
    let builtins = collage::builtin_templates();
    let mut template = if layout.ends_with(".json") {
        let text = std::fs::read_to_string(layout).map_err(|e| format!("{layout}: {e}"))?;
        Template::from_json(&text).map_err(|e| format!("{layout}: {e}"))?
    } else if let Some(t) = layout
        .parse::<usize>()
        .ok()
        .and_then(|n| builtins.get(n.wrapping_sub(1)))
    {
        t.clone()
    } else {
        builtins
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(layout.trim()))
            .cloned()
            .ok_or_else(|| format!("no layout {layout:?}: see amb collage list, or give a .json"))?
    };
    if let Some(size) = options.get("--size") {
        let (w, h) = size
            .split_once(['x', 'X'])
            .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)))
            .ok_or_else(|| format!("bad --size {size:?} (e.g. 1080x1350)"))?;
        (template.width, template.height) = (w, h);
    }
    if let Some(bg) = options.get("--background") {
        template.background = bg.to_string();
    }
    for (flag, slot) in [
        ("--gap", &mut template.gap),
        ("--margin", &mut template.margin),
    ] {
        if let Some(v) = options.get(flag) {
            *slot = v
                .parse()
                .map_err(|_| format!("bad {flag} {v:?} (a percentage)"))?;
        }
    }
    template.validate()?;
    let mut export = export_settings(out, options)?;
    export.resize = amb_export::Resize::None;
    // Each photo developed with its own edit, upright.
    let develop = |path: &str| -> Result<amb_engine::buffer::Image, String> {
        let input = Path::new(path);
        let source = amb_engine::source_path(input);
        let mut img =
            amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        let sidecar = amb_engine::sidecar_path(input);
        let own = sidecar.is_file().then(|| sidecar.display().to_string());
        let (settings, _, _) =
            develop_settings(&mut img, own.as_deref(), None, None, None, options)?;
        let developed = amb_engine::pipeline::render(&img, &settings);
        Ok(amb_export::geometry::orient(
            &developed,
            img.metadata.orientation,
        ))
    };
    let n = template.cells.len();
    let pages = if photos.len() < n {
        // Fewer photos than cells: in order.
        vec![(0..n).map(|i| (i < photos.len()).then_some(i)).collect()]
    } else {
        // The photos' shapes (a quick look at each, without its crop), so
        // they fill the cells that suit them; then page by page.
        let aspects = photos
            .iter()
            .map(|p| {
                let source = amb_engine::source_path(Path::new(p));
                let img = amb_engine::raw::load(&source)
                    .map_err(|e| format!("{}: {e}", source.display()))?;
                let (w, h) = (img.width as f64, img.height.max(1) as f64);
                Ok(if (5..=8).contains(&img.metadata.orientation) {
                    h / w
                } else {
                    w / h
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        collage::pages(&template, &aspects)
    };
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    let mut written = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let mut canvas = Canvas::new(&template).map_err(|e| e.to_string())?;
        for (cell, photo) in page.iter().enumerate() {
            if let Some(p) = photo {
                canvas
                    .place(cell, &develop(photos[*p])?, &Placement::default())
                    .map_err(|e| e.to_string())?;
            }
        }
        let path = if pages.len() == 1 {
            out.to_path_buf()
        } else {
            out.with_file_name(format!("{stem}-{:03}.{ext}", i + 1))
        };
        amb_export::export(&canvas.image, &Default::default(), &export, &path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let used = page.iter().flatten().count();
        if json {
            written.push(serde_json::json!({
                "file": path, "width": template.width, "height": template.height, "photos": used,
            }));
            continue;
        }
        println!(
            "wrote {} ({} x {}, {used} photo(s))",
            path.display(),
            template.width,
            template.height,
        );
    }
    if json {
        return print_json(&serde_json::Value::Array(written));
    }
    Ok(())
}
