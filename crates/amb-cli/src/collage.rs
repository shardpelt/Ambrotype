// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb collage`: photos on a layout's canvas (moved whole out of library.rs).

use crate::*;

/// Raws kept between reading a photo's shape and developing it: bounds the
/// memory when there are many photos (the rest are read again).
const KEPT_RAWS: usize = 16;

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
    // Raws read for their shape are kept (a few) for the develop that follows.
    let kept = std::cell::RefCell::new(BTreeMap::new());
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
        let mut kept = kept.borrow_mut();
        if kept.len() < KEPT_RAWS {
            kept.insert(path.to_string(), img);
        }
        Ok(aspect)
    };
    // Each photo developed with its own edit, upright.
    let develop = |path: &str| -> Result<amb_engine::buffer::Image, String> {
        let input = Path::new(path);
        let source = amb_engine::source_path(input);
        let kept_raw = kept.borrow_mut().remove(path);
        let mut img = match kept_raw {
            Some(img) => img,
            None => {
                amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?
            }
        };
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
        return print_json(&serde_json::to_value(&report.pages).map_err(|e| e.to_string())?);
    }
    for page in &report.pages {
        println!(
            "wrote {} ({} x {}, {} photo(s))",
            page.file.display(),
            page.width,
            page.height,
            page.photos
        );
    }
    match report.errors.first() {
        Some(e) => Err(e.clone()),
        None => Ok(()),
    }
}
