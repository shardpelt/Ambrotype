// SPDX-License-Identifier: GPL-3.0-or-later
//! Collage pages: photos developed one at a time, matched to a layout's cells
//! by shape, placed on the canvas and written as one file per page. Shared by
//! `amb collage` and the editor's batch export; each passes in how a photo is
//! developed, because that differs (the editor's open session, `amb`'s flags).

use amb_engine::buffer::Image;
use amb_export::collage::{self, Canvas, Placement, Template};
use amb_export::{ExportSettings, Format};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Develops one photo (by path) to an upright picture; with it, a line per
/// effect that failed, so the picture lacks it.
pub type Develop<'a> = dyn Fn(&str) -> Result<(Image, Vec<String>), String> + 'a;
/// Width / height of one photo (by path), upright, before its crop.
pub type Measure<'a> = dyn Fn(&str) -> Result<f64, String> + 'a;

/// Aspect used for a photo whose shape isn't known (or is not a number).
const UNKNOWN_ASPECT: f64 = 1.5;

pub struct Options<'a> {
    pub template: Template,
    pub photos: Vec<String>,
    /// Each photo's width / height. Empty: `measure` is asked, but only when
    /// there are at least as many photos as cells (fewer fill in order).
    pub aspects: Vec<f64>,
    pub measure: Option<&'a Measure<'a>>,
    /// Indexes into `photos`: one page per group instead of photos in order.
    pub groups: Option<Vec<Vec<usize>>>,
    pub export: ExportSettings,
    /// The file written; a second page and later are `<stem>-002.<ext>`.
    pub out: PathBuf,
    /// Number a single page too (`<stem>-001.<ext>`), as the editor does.
    pub always_number: bool,
    pub develop: Option<&'a Develop<'a>>,
    /// Set to end after the photo under way: the page it is on isn't
    /// written, the pages before it are kept.
    pub stop: Option<&'a AtomicBool>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            template: collage::builtin_templates().swap_remove(0),
            photos: Vec::new(),
            aspects: Vec::new(),
            measure: None,
            groups: None,
            export: ExportSettings::new(Format::Jpeg),
            out: PathBuf::new(),
            always_number: false,
            develop: None,
            stop: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    pub photos: usize,
    /// A line per photo and effect that failed, so the page lacks it.
    pub not_rendered: Vec<String>,
}

/// The pages written, and a line for each page that failed (the others are kept).
#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub pages: Vec<Page>,
    pub errors: Vec<String>,
}

/// Make the pages. `progress(done, total)` counts photos over all pages.
pub fn run(opts: &Options, progress: &dyn Fn(usize, usize)) -> Result<Report, String> {
    let develop = opts.develop.ok_or("collage: no way to develop a photo")?;
    let template = &opts.template;
    template.validate()?;
    let n = template.cells.len();
    let mut shape_errors = Vec::new();
    let pages = if let Some(groups) = &opts.groups {
        let aspects = aspects(opts, &mut shape_errors)?;
        collage::group_pages(template, &aspects, groups)
    } else if opts.photos.len() < n {
        vec![
            (0..n)
                .map(|i| (i < opts.photos.len()).then_some(i))
                .collect(),
        ]
    } else {
        collage::pages(template, &aspects(opts, &mut shape_errors)?)
    };
    if pages.is_empty() {
        return Err("no group has enough photos for this layout".into());
    }
    let total: usize = pages.iter().map(|p| p.iter().flatten().count()).sum();
    let stem = opts.out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = opts.out.extension().unwrap_or_default().to_string_lossy();
    let name = |i: usize| {
        if pages.len() == 1 && !opts.always_number {
            opts.out.clone()
        } else {
            opts.out
                .with_file_name(format!("{stem}-{:03}.{ext}", i + 1))
        }
    };
    let sources: Vec<&Path> = opts.photos.iter().map(Path::new).collect();
    let files: Vec<PathBuf> = (0..pages.len()).map(name).collect();
    crate::output::refuse_own_outputs(&sources, &files, opts.export.small_copy.is_some())?;
    let mut report = Report {
        errors: shape_errors,
        ..Report::default()
    };
    let mut done = 0;
    let stopped = || opts.stop.is_some_and(|s| s.load(Ordering::Relaxed));
    for (i, page) in pages.iter().enumerate() {
        let file = files[i].clone();
        let mut not_rendered = Vec::new();
        let made = (|| {
            let mut canvas = Canvas::new(template).map_err(|e| e.to_string())?;
            for (cell, photo) in page.iter().enumerate() {
                let Some(p) = photo else { continue };
                if stopped() {
                    return Ok(false);
                }
                let (img, lacks) = develop(&opts.photos[*p])?;
                for line in lacks {
                    // A photo in two cells is said once.
                    if !not_rendered.contains(&line) {
                        not_rendered.push(line);
                    }
                }
                canvas
                    .place(cell, &img, &Placement::default())
                    .map_err(|e| e.to_string())?;
                done += 1;
                progress(done, total);
            }
            amb_export::export(&canvas.image, &Default::default(), &opts.export, &file)
                .map(|_| true)
                .map_err(|e| format!("{}: {e}", file.display()))
        })();
        match made {
            Ok(false) => break,
            Ok(true) => report.pages.push(Page {
                file,
                width: template.width,
                height: template.height,
                photos: page.iter().flatten().count(),
                not_rendered,
            }),
            Err(e) => report.errors.push(e),
        }
    }
    Ok(report)
}

/// The photos' shapes: given, else measured; an unusable one counts as 3:2.
/// A photo that can't be measured is 3:2 too, its error goes in `errors`,
/// and the page that holds it fails at develop (the others are written).
fn aspects(opts: &Options, errors: &mut Vec<String>) -> Result<Vec<f64>, String> {
    let given = if opts.aspects.len() == opts.photos.len() {
        opts.aspects.clone()
    } else {
        let measure = opts
            .measure
            .ok_or("collage: the photos' shapes are not known")?;
        opts.photos
            .iter()
            .map(|p| {
                measure(p).unwrap_or_else(|e| {
                    errors.push(e);
                    UNKNOWN_ASPECT
                })
            })
            .collect()
    };
    Ok(given
        .into_iter()
        .map(|a| {
            if a.is_finite() && a > 0.0 {
                a
            } else {
                UNKNOWN_ASPECT
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(_: &str) -> Result<(Image, Vec<String>), String> {
        Ok((Image::new(40, 30), Vec::new()))
    }

    fn opts<'a>(photos: usize, develop: &'a Develop<'a>, out: &str) -> Options<'a> {
        let mut template = collage::builtin_templates().swap_remove(0);
        template.width = 100;
        template.height = 100;
        Options {
            template,
            photos: (0..photos).map(|i| format!("p{i}")).collect(),
            aspects: vec![1.5; photos],
            out: std::env::temp_dir().join(format!("amb-collage-ops-{}-{out}", std::process::id())),
            develop: Some(develop),
            ..Default::default()
        }
    }

    #[test]
    fn pages_are_named_and_a_failing_page_doesnt_stop_the_rest() {
        let n = collage::builtin_templates()[0].cells.len();
        let calls = std::cell::Cell::new(0);
        let flaky = |p: &str| {
            calls.set(calls.get() + 1);
            if p == "p0" {
                Err("bad photo".to_string())
            } else {
                grey(p)
            }
        };
        let o = opts(2 * n, &flaky, "a.jpg");
        let r = run(&o, &|_, _| {}).unwrap();
        assert_eq!(r.errors, ["bad photo"]);
        assert_eq!(r.pages.len(), 1);
        assert!(r.pages[0].file.ends_with(
            "amb-collage-ops-".to_string() + &std::process::id().to_string() + "-a-002.jpg"
        ));
        let _ = std::fs::remove_file(&r.pages[0].file);
    }

    #[test]
    fn a_photo_that_cant_be_measured_fails_only_its_page() {
        let n = collage::builtin_templates()[0].cells.len();
        let flaky = |p: &str| {
            if p == "p0" {
                Err("p0: unreadable".to_string())
            } else {
                grey(p)
            }
        };
        let measure = |p: &str| flaky(p).map(|_| 1.5);
        let mut o = opts(2 * n, &flaky, "m.jpg");
        o.aspects.clear();
        o.measure = Some(&measure);
        let r = run(&o, &|_, _| {}).unwrap();
        // Told once for the shape, once for the page that holds it.
        assert_eq!(r.errors, ["p0: unreadable", "p0: unreadable"]);
        assert_eq!(r.pages.len(), 1);
        let _ = std::fs::remove_file(&r.pages[0].file);
    }

    #[test]
    fn stop_keeps_the_pages_done_and_starts_no_other_photo() {
        let n = collage::builtin_templates()[0].cells.len();
        let stop = AtomicBool::new(false);
        let calls = std::cell::Cell::new(0);
        let develop = |p: &str| {
            calls.set(calls.get() + 1);
            // Pressed while the second page's first photo develops.
            stop.store(calls.get() == n + 1, Ordering::Relaxed);
            grey(p)
        };
        let mut o = opts(3 * n, &develop, "s.jpg");
        o.stop = Some(&stop);
        let r = run(&o, &|_, _| {}).unwrap();
        assert!(n > 1, "the layout has a photo left on the page");
        assert_eq!((r.pages.len(), calls.get()), (1, n + 1));
        assert_eq!(r.errors, Vec::<String>::new());
        let _ = std::fs::remove_file(&r.pages[0].file);
    }

    #[test]
    fn one_page_keeps_the_given_name() {
        let o = opts(1, &grey, "b.jpg");
        let r = run(&o, &|_, _| {}).unwrap();
        assert_eq!(r.pages[0].file, o.out);
        assert_eq!(r.pages[0].photos, 1);
        let _ = std::fs::remove_file(&o.out);
    }
}
