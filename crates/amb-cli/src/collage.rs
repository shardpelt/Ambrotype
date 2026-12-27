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
    use amb_export::collage::{self, Template};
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
    // A photo is decoded for its shape and again to develop it: keeping the
    // decoded raws between the two cost 5x the memory (12 bytes a pixel).
    let measure = |path: &str| -> Result<f64, String> {
        let source = amb_engine::source_path(Path::new(path));
        let img =
            amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        let (w, h) = (img.width as f64, img.height.max(1) as f64);
        let aspect = if (5..=8).contains(&img.metadata.orientation) {
            h / w
        } else {
            w / h
        };
        Ok(aspect)
    };
    // Each photo developed with its own edit, upright.
    let develop = |path: &str| -> Result<(amb_engine::buffer::Image, Vec<String>), String> {
        let input = Path::new(path);
        let source = amb_engine::source_path(input);
        let mut img =
            amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        let own = edit_unless(false, input)?;
        let (settings, _, _) =
            develop_settings(&mut img, own.as_deref(), None, None, None, options)?;
        let developed = amb_engine::pipeline::render(&img, &settings);
        let lacks = amb_engine::plugin_effects::failures_of(input, &settings.effects);
        let upright = amb_export::geometry::orient(&developed, img.metadata.orientation);
        Ok((upright, lacks))
    };
    let report = amb_ops::collage::run(
        &amb_ops::collage::Options {
            template: template.clone(),
            photos: photos.iter().map(|p| p.to_string()).collect(),
            measure: Some(&measure),
            export,
            out: out.to_path_buf(),
            develop: Some(&develop),
            ..Default::default()
        },
        &|_, _| {},
    )?;
    if json {
        print_json(&serde_json::to_value(&report.pages).map_err(|e| e.to_string())?)?;
    }
    for page in report.pages.iter().filter(|_| !json) {
        println!(
            "wrote {} ({} x {}, {} photo(s)){}",
            page.file.display(),
            page.width,
            page.height,
            page.photos,
            crate::render::lacking(&page.not_rendered)
        );
    }
    // stdout stays the list of pages; every error goes to stderr (with
    // --json as one {"errors": [...]} line), and any error exits 1.
    if report.errors.is_empty() {
        return Ok(());
    }
    if json {
        eprintln!("{}", serde_json::json!({ "errors": report.errors }));
    } else {
        report.errors.iter().for_each(|e| eprintln!("{e}"));
    }
    Err(format!("{} page error(s)", report.errors.len()))
}
