// SPDX-License-Identifier: GPL-3.0-or-later
//! Print layouts to PDF: photos developed with their edits, placed on
//! pages of a paper size in a layout (one big, four to a page, …), written
//! as one PDF to print from any viewer. Each photo is rendered at the size
//! of its cell at the chosen resolution and embedded as a JPEG.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use amb_export::paper::{Layout, Paper, find_layout, find_paper};
use amb_export::pdf::{PT_PER_MM, PdfImage, PdfPage, PdfText, write_pdf};
use image::imageops::{self, FilterType};
use rayon::prelude::*;
use serde::Serialize;

/// JPEG quality of the embedded photos.
const QUALITY: u8 = 92;
/// Captions: the font size, and the band under a photo they take, in points.
const CAPTION_PT: f64 = 8.0;
const CAPTION_BAND_PT: f64 = 12.0;
/// Helvetica's average letter is about half its size wide; used to cut
/// a long name short.
const CAPTION_CHAR_WIDTH: f64 = 0.5;
/// Fill crops to the cell, so the photo is developed larger than the cell
/// by this much, to have enough for any shape.
const FILL_HEADROOM: f64 = 2.0;
/// The most pixels one cell's picture may have (100 MP, 300 MB as RGB): a
/// 1200 dpi A3 cell would be 280 MP. Past it the photo fails, not the job.
const MAX_CELL_PIXELS: u64 = 100_000_000;
const DPI_RANGE: (u32, u32) = (72, 1200);
const MM_PER_INCH: f64 = 25.4;

#[derive(Debug, Clone)]
pub struct Options {
    pub photos: Vec<PathBuf>,
    /// A paper id (`data/papers.json`).
    pub paper: String,
    pub landscape: bool,
    /// A layout id (`data/print-layouts.json`).
    pub layout: String,
    pub margin_mm: f64,
    pub gap_mm: f64,
    pub dpi: u32,
    /// Crop each photo to fill its cell (else the whole photo fits in it).
    pub fill: bool,
    /// Turn a photo a quarter when its orientation and its cell's differ.
    pub rotate: bool,
    /// The file name under each photo.
    pub captions: bool,
    pub out: PathBuf,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            photos: Vec::new(),
            paper: "a4".into(),
            landscape: false,
            layout: "1-up".into(),
            margin_mm: 10.0,
            gap_mm: 5.0,
            dpi: 300,
            fill: false,
            rotate: true,
            captions: false,
            out: PathBuf::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub pages: usize,
    pub photos: usize,
    pub out: PathBuf,
    /// Photos left out (their cell is empty), with why.
    pub failed: Vec<(PathBuf, String)>,
    /// A line per photo and effect that failed, so its picture lacks it.
    pub not_rendered: Vec<String>,
}

/// A cell on the page, in millimetres from the paper's top-left.
type Rect = [f64; 4];

/// Where each cell of the layout is on the page, in millimetres.
fn cells(o: &Options, paper: &Paper, layout: &Layout) -> Result<Vec<Rect>, String> {
    let (w, h) = if o.landscape {
        (paper.height_mm, paper.width_mm)
    } else {
        (paper.width_mm, paper.height_mm)
    };
    let area = [w - 2.0 * o.margin_mm, h - 2.0 * o.margin_mm];
    if o.margin_mm < 0.0 || o.gap_mm < 0.0 || area[0] <= 0.0 || area[1] <= 0.0 {
        return Err(format!(
            "the margin of {} mm leaves no room on {}",
            o.margin_mm, paper.label
        ));
    }
    Ok(layout
        .rects(area, o.gap_mm)
        .into_iter()
        .map(|[x, y, w, h]| [x + o.margin_mm, y + o.margin_mm, w, h])
        .collect())
}

/// What a photo of `(w, h)` pixels becomes in a box of `(bw, bh)` mm:
/// whether it turns, the size it is drawn at (mm) and the crop of the
/// (turned) photo it shows, as a fraction `[x, y, w, h]`.
fn placement(photo: (u32, u32), cell: (f64, f64), fill: bool, rotate: bool) -> Placement {
    let turn = rotate
        && photo.0 != photo.1
        && cell.0 != cell.1
        && (photo.0 > photo.1) != (cell.0 > cell.1);
    let (pw, ph) = if turn { (photo.1, photo.0) } else { photo };
    let (pa, ca) = (pw as f64 / ph as f64, cell.0 / cell.1);
    if fill {
        let crop = if pa > ca {
            let w = ca / pa;
            [(1.0 - w) / 2.0, 0.0, w, 1.0]
        } else {
            let h = pa / ca;
            [0.0, (1.0 - h) / 2.0, 1.0, h]
        };
        Placement {
            turn,
            size: cell,
            crop,
        }
    } else {
        let size = if pa > ca {
            (cell.0, cell.0 / pa)
        } else {
            (cell.1 * pa, cell.1)
        };
        Placement {
            turn,
            size,
            crop: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Placement {
    turn: bool,
    size: (f64, f64),
    crop: [f64; 4],
}

fn pixels(mm: f64, dpi: u32) -> u32 {
    ((mm / MM_PER_INCH * dpi as f64).round() as u32).max(1)
}

/// One photo developed for a box of `inner` mm, as the embedded picture
/// and where it goes (millimetres from the paper's top-left).
fn render(path: &Path, cell: Rect, o: &Options) -> Result<(PdfImage, Rect, Vec<String>), String> {
    let band = if o.captions {
        CAPTION_BAND_PT / PT_PER_MM
    } else {
        0.0
    };
    let inner = (cell[2], (cell[3] - band).max(1.0));
    let px = (pixels(inner.0, o.dpi), pixels(inner.1, o.dpi));
    if u64::from(px.0) * u64::from(px.1) > MAX_CELL_PIXELS {
        return Err(format!(
            "{}: a cell of {} x {} pixels is too large; lower the resolution",
            path.display(),
            px.0,
            px.1
        ));
    }
    let headroom = if o.fill { FILL_HEADROOM } else { 1.0 };
    let edge = (px.0.max(px.1) as f64 * headroom).ceil() as usize;
    let named = |e: String| {
        let name = path.display().to_string();
        if e.contains(&name) {
            e
        } else {
            format!("{name}: {e}")
        }
    };
    let (rgb, lacks) = amb_library::contact::developed_rgb(path, edge).map_err(named)?;
    let at = placement(rgb.dimensions(), inner, o.fill, o.rotate);
    let rgb = if at.turn {
        imageops::rotate90(&rgb)
    } else {
        rgb
    };
    let (w, h) = rgb.dimensions();
    let [cx, cy, cw, ch] = at.crop;
    let cropped = imageops::crop_imm(
        &rgb,
        (cx * w as f64).round() as u32,
        (cy * h as f64).round() as u32,
        ((cw * w as f64).round() as u32).max(1),
        ((ch * h as f64).round() as u32).max(1),
    )
    .to_image();
    let target = (pixels(at.size.0, o.dpi), pixels(at.size.1, o.dpi));
    let rgb = imageops::resize(&cropped, target.0, target.1, FilterType::Lanczos3);
    let at_mm = [
        cell[0] + (inner.0 - at.size.0) / 2.0,
        cell[1] + (inner.1 - at.size.1) / 2.0,
        at.size.0,
        at.size.1,
    ];
    let pt = at_mm.map(|v| v * PT_PER_MM);
    let image = PdfImage::from_rgb(&rgb, QUALITY, pt).map_err(named)?;
    Ok((image, at_mm, lacks))
}

/// A caption cut to about `width_pt` points.
fn caption(name: &str, width_pt: f64) -> String {
    let room = (width_pt / (CAPTION_PT * CAPTION_CHAR_WIDTH)).floor() as usize;
    if name.chars().count() <= room || room < 4 {
        name.to_string()
    } else {
        let keep: String = name.chars().take(room - 3).collect();
        format!("{keep}...")
    }
}

/// Lay the photos on pages and write the PDF.
pub fn run(o: &Options, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Report, String> {
    if o.photos.is_empty() {
        return Err("no photos to print".into());
    }
    let paper = find_paper(&o.paper).ok_or_else(|| {
        let ids: Vec<_> = amb_export::paper::papers()
            .iter()
            .map(|p| &p.id[..])
            .collect();
        format!("unknown paper {:?} ({})", o.paper, ids.join(", "))
    })?;
    let layout = find_layout(&o.layout).ok_or_else(|| {
        let ids: Vec<_> = amb_export::paper::layouts()
            .iter()
            .map(|l| &l.id[..])
            .collect();
        format!("unknown layout {:?} ({})", o.layout, ids.join(", "))
    })?;
    if !(DPI_RANGE.0..=DPI_RANGE.1).contains(&o.dpi) {
        return Err(format!(
            "the resolution is {} to {} dpi",
            DPI_RANGE.0, DPI_RANGE.1
        ));
    }
    let sources: Vec<&Path> = o.photos.iter().map(PathBuf::as_path).collect();
    crate::output::refuse_own_files(&sources, &o.out)?;
    if !o
        .out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err(format!(
            "{}: print writes a PDF; give a name ending in .pdf",
            o.out.display()
        ));
    }
    let cells = cells(o, paper, layout)?;
    let (pw, ph) = if o.landscape {
        (paper.height_mm, paper.width_mm)
    } else {
        (paper.width_mm, paper.height_mm)
    };
    let total = o.photos.len();
    let done = AtomicUsize::new(0);
    let mut pages = Vec::new();
    let mut failed = Vec::new();
    let mut not_rendered = Vec::new();
    progress(0, total);
    for chunk in o.photos.chunks(cells.len()) {
        let drawn: Vec<_> = chunk
            .par_iter()
            .zip(cells.par_iter())
            .map(|(path, cell)| {
                let r = crate::guard::run(|| render(path, *cell, o));
                progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                r
            })
            .collect();
        let mut page = PdfPage {
            width_pt: pw * PT_PER_MM,
            height_pt: ph * PT_PER_MM,
            ..Default::default()
        };
        for ((path, cell), r) in chunk.iter().zip(&cells).zip(drawn) {
            match r {
                Ok((image, _, lacks)) => {
                    page.images.push(image);
                    not_rendered.extend(lacks);
                }
                Err(e) => {
                    failed.push((path.clone(), e));
                    continue;
                }
            }
            if o.captions {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                let width_pt = cell[2] * PT_PER_MM;
                page.texts.push(PdfText {
                    text: caption(&name.unwrap_or_default(), width_pt),
                    x_pt: cell[0] * PT_PER_MM,
                    y_pt: (cell[1] + cell[3]) * PT_PER_MM - (CAPTION_BAND_PT - CAPTION_PT),
                    size_pt: CAPTION_PT,
                });
            }
        }
        pages.push(page);
    }
    if failed.len() == total {
        return Err(format!(
            "none of the photos could be developed: {}",
            failed[0].1
        ));
    }
    write_pdf(&pages, &o.out)?;
    Ok(Report {
        pages: pages.len(),
        photos: total - failed.len(),
        out: o.out.clone(),
        failed,
        not_rendered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landscape_photo_in_a_portrait_cell_turns_when_asked() {
        let p = placement((300, 200), (100.0, 150.0), false, true);
        assert!(p.turn);
        assert_eq!(p.size, (100.0, 150.0));
        let p = placement((300, 200), (100.0, 150.0), false, false);
        assert!(!p.turn);
        assert_eq!(p.size, (100.0, 100.0 * 2.0 / 3.0));
        // Squares and matching shapes stay as they are.
        assert!(!placement((200, 200), (100.0, 150.0), false, true).turn);
        assert!(!placement((200, 300), (100.0, 150.0), false, true).turn);
    }

    #[test]
    fn fill_crops_the_longer_side() {
        let p = placement((300, 200), (100.0, 100.0), true, true);
        assert_eq!(p.size, (100.0, 100.0));
        assert!((p.crop[2] - 2.0 / 3.0).abs() < 1e-9 && p.crop[3] == 1.0);
        assert!((p.crop[0] - 1.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn captions_are_cut_to_fit() {
        assert_eq!(caption("a.jpg", 200.0), "a.jpg");
        let c = caption("a-very-long-photo-name-indeed.jpg", 40.0);
        assert!(c.ends_with("...") && c.len() < 20, "{c}");
    }

    #[test]
    fn cells_sit_inside_the_margins() {
        let o = Options::default();
        let cs = cells(&o, find_paper("a4").unwrap(), find_layout("4-up").unwrap()).unwrap();
        assert_eq!(cs.len(), 4);
        assert_eq!(cs[0][..2], [10.0, 10.0]);
        let last = cs[3];
        assert!((last[0] + last[2] - 200.0).abs() < 1e-9);
        assert!((last[1] + last[3] - 287.0).abs() < 1e-9);
        let bad = Options {
            margin_mm: 120.0,
            ..o
        };
        assert!(
            cells(
                &bad,
                find_paper("a4").unwrap(),
                find_layout("1-up").unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn five_photos_four_up_make_two_pages() {
        let dir = std::env::temp_dir().join(format!("amb-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let photos: Vec<PathBuf> = (0..5)
            .map(|i| {
                let p = dir.join(format!("p{i}.dng"));
                amb_testkit::dng::write(&p, &img, &Default::default()).unwrap();
                p
            })
            .collect();
        let o = Options {
            photos,
            layout: "4-up".into(),
            dpi: 72,
            captions: true,
            out: dir.join("out.pdf"),
            ..Default::default()
        };
        let seen = AtomicUsize::new(0);
        let r = run(&o, &|_, _| {
            seen.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!((r.pages, r.photos), (2, 5));
        let bytes = std::fs::read(&o.out).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(String::from_utf8_lossy(&bytes).contains("/Count 2"));
        assert!(seen.load(Ordering::Relaxed) >= 5);
        let bad = Options {
            layout: "7-up".into(),
            ..o.clone()
        };
        assert!(run(&bad, &|_, _| {}).unwrap_err().contains("7-up"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_photo_leaves_its_cell_empty_and_is_listed() {
        let dir = std::env::temp_dir().join(format!("amb-print-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        let good = dir.join("good.dng");
        amb_testkit::dng::write(&good, &img, &Default::default()).unwrap();
        let bad = dir.join("bad.dng");
        std::fs::write(&bad, b"not a raw").unwrap();
        let o = Options {
            photos: vec![good, bad.clone()],
            layout: "4-up".into(),
            dpi: 72,
            out: dir.join("out.pdf"),
            ..Default::default()
        };
        let r = run(&o, &|_, _| {}).unwrap();
        assert_eq!((r.pages, r.photos, r.failed.len()), (1, 1, 1));
        assert_eq!(r.failed[0].0, bad);
        assert!(o.out.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cell_past_the_pixel_cap_fails_the_photo() {
        let o = Options {
            dpi: DPI_RANGE.1,
            paper: "a3".into(),
            ..Default::default()
        };
        let e = render(Path::new("x.dng"), [0.0, 0.0, 297.0, 420.0], &o)
            .err()
            .unwrap();
        assert!(e.contains("too large"), "{e}");
    }
}
