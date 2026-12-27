// SPDX-License-Identifier: GPL-3.0-or-later
//! Collage templates for the editor: the built-ins (amb-export's
//! `data/collage-templates.json`, read-only) and the user's own (kept in the settings file), plus rendering a
//! collage: each photo developed with its own edits, placed, then exported.
//! A collage can be saved as a project file (`.ambcollage`) to reopen later.

use amb_export::collage::{Canvas, Placement, Template};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateEntry {
    /// `builtin:<n>` or `custom:<n>`; empty for a new one.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(flatten)]
    pub template: Template,
    /// The hub template it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::hub::HubSource>,
}

pub fn builtin() -> Vec<TemplateEntry> {
    amb_export::collage::builtin_templates()
        .into_iter()
        .enumerate()
        .map(|(i, template)| TemplateEntry {
            id: format!("builtin:{}", i + 1),
            builtin: true,
            template,
            source: None,
        })
        .collect()
}

pub fn all(custom: &[TemplateEntry]) -> Vec<TemplateEntry> {
    let mut out = builtin();
    out.extend(
        custom
            .iter()
            .filter(|t| t.id.starts_with("custom:") && t.template.validate().is_ok())
            .cloned(),
    );
    out
}

/// Add a template of the user's (or update one with the same id). Returns its id.
pub fn upsert(custom: &mut Vec<TemplateEntry>, t: &TemplateEntry) -> Result<String, String> {
    let mut t = t.clone();
    t.template.name = t.template.name.trim().to_string();
    if t.template.name.is_empty() {
        return Err("a template needs a name".into());
    }
    t.template.validate()?;
    t.builtin = false;
    if let Some(existing) = custom.iter_mut().find(|c| !t.id.is_empty() && c.id == t.id) {
        *existing = t.clone();
        return Ok(t.id);
    }
    let next = custom
        .iter()
        .filter_map(|c| c.id.strip_prefix("custom:")?.parse::<u64>().ok())
        .max()
        .map_or(1, |n| n + 1);
    t.id = format!("custom:{next}");
    custom.push(t.clone());
    Ok(t.id)
}

pub fn remove(custom: &mut Vec<TemplateEntry>, id: &str) -> Result<(), String> {
    if id.starts_with("builtin:") {
        return Err("built-in templates can't be deleted".into());
    }
    let before = custom.len();
    custom.retain(|c| c.id != id);
    if custom.len() == before {
        return Err(format!("no template {id}"));
    }
    Ok(())
}

/// One cell's photo and how it sits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellPhoto {
    pub path: Option<String>,
    #[serde(default)]
    pub placement: Placement,
}

// ---------------------------------------------------------------- project files

pub const PROJECT_FORMAT: &str = "ambrotype-collage-project/1";
pub const PROJECT_EXTENSION: &str = "ambcollage";

/// A saved collage: the layout, the photo in each cell and how it sits, the
/// tray and the export choices. Photos are referred to, never copied: by
/// their full path and by a path relative to the project file, so a folder
/// holding both can be moved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub format: String,
    pub template: Template,
    /// One per cell; `null` for an empty cell.
    pub cells: Vec<Option<ProjectCell>>,
    #[serde(default)]
    pub tray: Vec<PhotoRef>,
    /// The export choices (format, quality, colour space), as the editor keeps them.
    #[serde(default)]
    pub export: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectCell {
    #[serde(flatten)]
    pub photo: PhotoRef,
    #[serde(default)]
    pub placement: Placement,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoRef {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative: Option<String>,
}

/// `to` relative to the folder `from`, when it is inside it or a sibling
/// folder (at most two levels up).
fn relative_to(from: &Path, to: &Path) -> Option<String> {
    let mut up = 0;
    let mut base = from;
    loop {
        if let Ok(rest) = to.strip_prefix(base) {
            let mut parts: Vec<String> = vec!["..".into(); up];
            parts.extend(
                rest.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned()),
            );
            return Some(parts.join("/"));
        }
        if up == 2 {
            return None;
        }
        base = base.parent()?;
        up += 1;
    }
}

impl PhotoRef {
    fn new(path: &str, dir: &Path) -> PhotoRef {
        PhotoRef {
            path: path.to_string(),
            relative: relative_to(dir, Path::new(path)),
        }
    }

    /// Where the photo is now: next to the project as it was, or at its full path.
    fn resolve(&self, dir: &Path) -> String {
        self.relative
            .as_deref()
            .map(|r| dir.join(r))
            .filter(|p| p.is_file())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| self.path.clone())
    }
}

/// What the editor sends to save: cells and tray by full path.
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectIn {
    pub template: Template,
    pub cells: Vec<CellPhoto>,
    #[serde(default)]
    pub tray: Vec<String>,
    #[serde(default)]
    pub export: serde_json::Value,
}

/// Write a project file.
pub fn save_project(path: &Path, p: &ProjectIn) -> Result<(), String> {
    p.template.validate()?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let project = Project {
        format: PROJECT_FORMAT.into(),
        template: p.template.clone(),
        cells: p
            .cells
            .iter()
            .map(|c| {
                c.path.as_ref().map(|path| ProjectCell {
                    photo: PhotoRef::new(path, dir),
                    placement: c.placement,
                })
            })
            .collect(),
        tray: p.tray.iter().map(|t| PhotoRef::new(t, dir)).collect(),
        export: p.export.clone(),
    };
    let text = serde_json::to_string_pretty(&project).map_err(|e| e.to_string())? + "\n";
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// A project as the editor opens it: paths resolved, and the photos that
/// can't be found.
#[derive(Debug, Clone, Serialize)]
pub struct OpenedProject {
    pub path: String,
    pub template: Template,
    pub cells: Vec<Option<(String, Placement)>>,
    pub tray: Vec<crate::folder::FolderPhoto>,
    pub export: serde_json::Value,
    pub missing: Vec<String>,
}

pub fn open_project(path: &Path) -> Result<OpenedProject, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let p: Project = serde_json::from_str(&text)
        .map_err(|e| format!("{}: not a collage file: {e}", path.display()))?;
    if p.format != PROJECT_FORMAT {
        return Err(format!(
            "{}: \"format\" must be \"{PROJECT_FORMAT}\"",
            path.display()
        ));
    }
    p.template.validate()?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut missing = Vec::new();
    let mut found = |r: &PhotoRef| {
        let at = r.resolve(dir);
        if !Path::new(&at).is_file() && !missing.contains(&at) {
            missing.push(at.clone());
        }
        at
    };
    let cells = p
        .cells
        .iter()
        .take(p.template.cells.len())
        .map(|c| c.as_ref().map(|c| (found(&c.photo), c.placement)))
        .collect();
    let tray: Vec<std::path::PathBuf> = p.tray.iter().map(|t| found(t).into()).collect();
    Ok(OpenedProject {
        path: path.display().to_string(),
        template: p.template,
        cells,
        tray: crate::folder::describe(tray),
        export: p.export,
        missing,
    })
}

/// A collage's page is exported at the canvas size, with no border of its own.
fn page_settings(settings: &amb_export::ExportSettings) -> amb_export::ExportSettings {
    let mut settings = settings.clone();
    settings.resize = amb_export::Resize::None;
    settings.border = None;
    settings
}

/// Render a collage to `out`: each photo developed with its sidecar edits
/// (one at a time), then the canvas exported with `settings` (no resize).
/// `progress(done, total)` is called after each photo.
pub fn render(
    template: &Template,
    cells: &[CellPhoto],
    out: &Path,
    settings: &amb_export::ExportSettings,
    lens: &crate::LensSources,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<amb_export::ExportReport, String> {
    template.validate()?;
    let mut canvas = Canvas::new(template).map_err(|e| e.to_string())?;
    let total = cells.iter().filter(|c| c.path.is_some()).count();
    let mut done = 0;
    let mut not_rendered = std::collections::BTreeSet::new();
    for (i, cell) in cells.iter().enumerate().take(template.cells.len()) {
        let Some(path) = &cell.path else { continue };
        let mut s = crate::session::Session::open(Path::new(path))?;
        let (photo, lacks) = s.render_upright(lens);
        not_rendered.extend(lacks);
        canvas
            .place(i, &photo, &cell.placement)
            .map_err(|e| e.to_string())?;
        done += 1;
        progress(done, total);
    }
    let mut report = amb_export::export(
        &canvas.image,
        &Default::default(),
        &page_settings(settings),
        out,
    )
    .map_err(|e| format!("{}: {e}", out.display()))?;
    report.not_rendered = not_rendered.into_iter().collect();
    Ok(report)
}

/// What `render_batch` made: the pages written, and a line for each page that
/// failed (the others are kept).
#[derive(Debug, Default)]
pub struct BatchPages {
    pub written: Vec<std::path::PathBuf>,
    pub errors: Vec<String>,
    /// A line per photo and effect that failed, so a page lacks it.
    pub not_rendered: Vec<String>,
}

/// Many photos as pages of one layout: `dir/<layout name>-001.<ext>`, ...
/// Photos are matched to cells by shape (`photos` are path and width/height
/// of the upright photo), each placed with the default fit; the pages are
/// made by `amb_ops::collage::run`, as `amb collage` does.
/// `progress(done, total)` is called after each photo, over all pages.
/// Stop (`jobs::COLLAGE`) keeps the pages already written.
/// `groups` (indexes into `photos`): one page per group instead of the
/// photos in order (`amb_export::collage::group_pages`).
pub fn render_batch(
    template: &Template,
    photos: &[(String, f64)],
    groups: Option<&[Vec<usize>]>,
    dir: &Path,
    settings: &amb_export::ExportSettings,
    lens: &crate::LensSources,
    progress: &dyn Fn(usize, usize),
) -> Result<BatchPages, String> {
    let stem: String = template
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let stem = stem.trim_matches('-');
    let stem = if stem.is_empty() { "collage" } else { stem };
    let export = page_settings(settings);
    let develop = |path: &str| -> Result<(amb_engine::buffer::Image, Vec<String>), String> {
        Ok(crate::session::Session::open(Path::new(path))?.render_upright(lens))
    };
    let report = amb_ops::collage::run(
        &amb_ops::collage::Options {
            template: template.clone(),
            photos: photos.iter().map(|(p, _)| p.clone()).collect(),
            aspects: photos.iter().map(|(_, a)| *a).collect(),
            groups: groups.map(<[_]>::to_vec),
            export,
            out: dir.join(format!("{stem}.{}", settings.format.extension())),
            always_number: true,
            develop: Some(&develop),
            stop: Some(crate::jobs::COLLAGE.stop_flag()),
            ..Default::default()
        },
        progress,
    )?;
    let lacks = report.pages.iter().flat_map(|p| p.not_rendered.clone());
    let not_rendered = std::collections::BTreeSet::from_iter(lacks);
    Ok(BatchPages {
        not_rendered: not_rendered.into_iter().collect(),
        written: report.pages.into_iter().map(|p| p.file).collect(),
        errors: report.errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Z1-279: the collage lacks an effect that failed, so both exports say it.
    #[test]
    fn a_collage_says_an_effect_that_failed() {
        use amb_engine::plugin_effects::{Resolved, set_resolver};
        // The same resolver as `session/tests.rs`: it is one for the process.
        set_resolver(std::sync::Arc::new(|_| {
            Ok(Resolved::Pixels(std::sync::Arc::new(|_, _, _, _, _| {
                Err("no luck".into())
            })))
        }));
        let dir = std::env::temp_dir().join(format!("amb-collage-lacks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let effects = amb_presets::Value::Text(r#"[{"plugin":"fails"}]"#.into());
        let settings = std::collections::BTreeMap::from([("amb:Effects".to_string(), effects)]);
        let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
        let photo = dir.join("lacks.dng");
        amb_testkit::dng::write(
            &photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &amb_testkit::dng::DngOptions {
                xmp: Some(&xmp),
                ..Default::default()
            },
        )
        .unwrap();
        let path = photo.display().to_string();
        let mut t = builtin()[0].template.clone();
        t.width = 200;
        t.height = 100;
        let png = amb_export::ExportSettings::new(amb_export::Format::Png);
        let lens = crate::LensSources::default();
        let said = ["lacks.dng: amb:Effects fails (no luck)".to_string()];
        let cell = CellPhoto {
            path: Some(path.clone()),
            placement: Default::default(),
        };
        let cells = [cell.clone(), cell];
        let out = dir.join("one.png");
        let one = render(&t, &cells, &out, &png, &lens, &mut |_, _| {}).unwrap();
        assert_eq!(one.not_rendered, said);
        let photos = vec![(path.clone(), 1.5), (path, 1.5)];
        let many = render_batch(&t, &photos, None, &dir, &png, &lens, &|_, _| {}).unwrap();
        assert_eq!(many.not_rendered, said);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtins_are_valid() {
        let b = builtin();
        assert!(b.len() >= 10);
        for t in &b {
            t.template
                .validate()
                .unwrap_or_else(|e| panic!("{}: {e}", t.template.name));
            // Cells don't overlap (beyond rounding).
            for (i, a) in t.template.cells.iter().enumerate() {
                for c in &t.template.cells[i + 1..] {
                    let ox = (a.x + a.w).min(c.x + c.w) - a.x.max(c.x);
                    let oy = (a.y + a.h).min(c.y + c.h) - a.y.max(c.y);
                    assert!(
                        ox <= 1e-3 || oy <= 1e-3,
                        "{} cells overlap",
                        t.template.name
                    );
                }
            }
        }
    }

    #[test]
    fn a_page_that_fails_doesnt_stop_the_others() {
        let dir = std::env::temp_dir().join(format!("amb-collage-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("ramp.dng");
        amb_testkit::dng::write(
            &photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &Default::default(),
        )
        .unwrap();
        let mut t = builtin()[0].template.clone();
        t.name = "Side by side".into();
        t.width = 200;
        t.height = 100;
        // A folder where page 1 goes: that page can't be written.
        std::fs::create_dir(dir.join("Side-by-side-001.png")).unwrap();
        let photos: Vec<(String, f64)> =
            (0..4).map(|_| (photo.display().to_string(), 1.5)).collect();
        let r = render_batch(
            &t,
            &photos,
            None,
            &dir,
            &amb_export::ExportSettings::new(amb_export::Format::Png),
            &crate::LensSources::default(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert_eq!(r.written.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renders_a_collage_with_edits() {
        let dir = std::env::temp_dir().join(format!("amb-collage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("ramp.dng");
        amb_testkit::dng::write(
            &photo,
            &amb_testkit::patterns::generate("ramp").unwrap(),
            &Default::default(),
        )
        .unwrap();
        let mut t = builtin()[0].template.clone(); // two side by side
        t.width = 400;
        t.height = 200;
        let cells = vec![
            CellPhoto {
                path: Some(photo.display().to_string()),
                placement: Placement::default(),
            },
            CellPhoto {
                path: None,
                placement: Placement::default(),
            },
        ];
        let out = dir.join("collage.png");
        let mut calls = Vec::new();
        let r = render(
            &t,
            &cells,
            &out,
            &amb_export::ExportSettings::new(amb_export::Format::Png),
            &crate::LensSources::default(),
            &mut |d, n| calls.push((d, n)),
        )
        .unwrap();
        assert_eq!((r.width, r.height), (400, 200));
        assert_eq!(calls, [(1, 1)]);
        let img = image::open(&out).unwrap().to_rgb8();
        assert_eq!(
            img.get_pixel(300, 100).0,
            [255, 255, 255],
            "the empty cell shows the background"
        );

        // Three photos in a two-cell layout: two pages, the second half empty.
        t.name = "Side by side".into();
        let photos: Vec<(String, f64)> =
            (0..3).map(|_| (photo.display().to_string(), 1.5)).collect();
        let seen = std::cell::RefCell::new(Vec::new());
        let pages = render_batch(
            &t,
            &photos,
            None,
            &dir,
            &amb_export::ExportSettings::new(amb_export::Format::Png),
            &crate::LensSources::default(),
            &|d, total| seen.borrow_mut().push((d, total)),
        )
        .unwrap();
        let names: Vec<_> = pages
            .written
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["Side-by-side-001.png", "Side-by-side-002.png"]);
        assert_eq!(*seen.borrow(), [(1, 3), (2, 3), (3, 3)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn projects_save_and_reopen_after_a_move() {
        let root = std::env::temp_dir().join(format!("amb-collage-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shoot = root.join("shoot");
        std::fs::create_dir_all(shoot.join("raws")).unwrap();
        let photo = shoot.join("raws/a.dng");
        std::fs::write(&photo, "raw").unwrap();
        let mut t = builtin()[0].template.clone();
        t.free = true;
        t.cells[1].angle = 12.5;
        let p = ProjectIn {
            template: t.clone(),
            cells: vec![
                CellPhoto {
                    path: Some(photo.display().to_string()),
                    placement: Placement {
                        zoom: 2.0,
                        ..Placement::default()
                    },
                },
                CellPhoto {
                    path: None,
                    placement: Placement::default(),
                },
            ],
            tray: vec![photo.display().to_string()],
            export: serde_json::json!({ "format": "png" }),
        };
        let file = shoot.join("summer.ambcollage");
        save_project(&file, &p).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"relative\": \"raws/a.dng\""), "{text}");

        // Move the whole folder: the photo is found next to the project.
        let moved = root.join("moved");
        std::fs::rename(&shoot, &moved).unwrap();
        let o = open_project(&moved.join("summer.ambcollage")).unwrap();
        assert!(o.missing.is_empty(), "{:?}", o.missing);
        let (path, placement) = o.cells[0].clone().unwrap();
        assert_eq!(path, moved.join("raws/a.dng").display().to_string());
        assert_eq!(placement.zoom, 2.0);
        assert!(o.cells[1].is_none());
        assert_eq!(o.template, t);
        assert_eq!(o.tray.len(), 1);
        assert_eq!(o.export["format"], "png");

        // A photo that's gone is reported, not an error.
        std::fs::remove_file(moved.join("raws/a.dng")).unwrap();
        assert_eq!(
            open_project(&moved.join("summer.ambcollage"))
                .unwrap()
                .missing
                .len(),
            1
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
