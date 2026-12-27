// SPDX-License-Identifier: GPL-3.0-or-later
//! Contact sheets of photo files (`amb contact`, the library's Contact
//! sheet…): each photo developed small with its own edit, laid out by
//! [`amb_export::contact`], page by page.

use std::path::{Path, PathBuf};

use amb_export::contact::{PAPER_DPI, Sheet};
use amb_export::pdf::{PdfImage, PdfPage, write_pdf};
use rayon::prelude::*;

/// A photo developed small with its own edit (crop included; no lens or
/// camera profiles, which a contact sheet doesn't need), upright.
pub fn small(photo: &Path, long_edge: usize) -> Result<amb_engine::buffer::Image, String> {
    Ok(small_said(photo, long_edge)?.0)
}

/// [`small`], and the effects that failed, so the picture lacks them.
fn small_said(
    photo: &Path,
    long_edge: usize,
) -> Result<(amb_engine::buffer::Image, Vec<String>), String> {
    let source = amb_engine::source_path(photo);
    let img = amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let img = amb_engine::raw::downscale(&img, long_edge);
    let develop = amb_engine::matching::develop_plain(&crate::look::photo_settings(photo)?);
    let developed = amb_engine::pipeline::render(&img, &develop);
    let lacks = amb_engine::plugin_effects::failures_of(photo, &develop.effects);
    let upright = amb_export::geometry::orient(&developed, img.metadata.orientation);
    Ok((upright, lacks))
}

/// A preview of `photo` about `edge` pixels on its long side, upright, in
/// sRGB: the camera's embedded one (a rendered image decoded small), or
/// when the file has none, the photo developed small with its edit
/// ([`small`]). `None` when neither can be read.
pub fn preview(photo: &Path, edge: u32) -> Option<image::RgbImage> {
    if let Some(img) = amb_engine::raw::embedded_thumbnail(photo, edge)
        .ok()
        .flatten()
    {
        return Some(img);
    }
    developed_rgb(photo, edge as usize).ok().map(|d| d.0)
}

/// `photo` developed with its edit about `edge` pixels on its long side
/// ([`small`]), upright, as 8-bit sRGB, and the effects that failed.
pub fn developed_rgb(photo: &Path, edge: usize) -> Result<(image::RgbImage, Vec<String>), String> {
    let (img, lacks) = small_said(photo, edge)?;
    let rgb = srgb8(&img).ok_or_else(|| format!("{}: could not be developed", photo.display()))?;
    Ok((rgb, lacks))
}

/// A working-space image as 8-bit sRGB.
pub fn srgb8(img: &amb_engine::buffer::Image) -> Option<image::RgbImage> {
    let bytes = amb_engine::output::to_srgb(img)
        .iter()
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect();
    image::RgbImage::from_raw(img.width as u32, img.height as u32, bytes)
}

/// JPEG quality of the pages in a PDF sheet.
const PDF_QUALITY: u8 = 92;

/// What [`write`] made.
#[derive(Debug, Default, serde::Serialize)]
pub struct Written {
    pub pages: Vec<PathBuf>,
    /// Photos that could not be developed: their frame is left empty.
    pub failed: Vec<(PathBuf, String)>,
    /// A line per photo and effect that failed, so the sheet lacks it.
    pub not_rendered: Vec<String>,
}

fn is_pdf(out: &Path) -> bool {
    out.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// The files [`write`] makes at `out` for a sheet of `photos` photos: one PDF
/// or image, else numbered pages.
pub fn files(photos: usize, sheet: &Sheet, out: &Path) -> Vec<PathBuf> {
    let pages = photos.div_ceil(sheet.per_page().max(1));
    if is_pdf(out) || pages == 1 {
        return vec![out.to_path_buf()];
    }
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    (1..=pages)
        .map(|p| out.with_file_name(format!("{stem}-{p:03}.{ext}")))
        .collect()
}

/// Write the sheets for `photos` to `out` (`name-001.jpg`, … when there is
/// more than one page) with `export`; the pages written. When `out` ends in
/// `.pdf` the pages go into that one file instead, each a full-page picture.
/// A photo that can't be developed leaves its frame empty and is listed in
/// [`Written::failed`]; the sheet carries on.
pub fn write(
    photos: &[PathBuf],
    sheet: &Sheet,
    export: &amb_export::ExportSettings,
    out: &Path,
) -> Result<Written, String> {
    if photos.is_empty() {
        return Err("no photos for the contact sheet".into());
    }
    let per = sheet.per_page().max(1);
    let pages = photos.len().div_ceil(per);
    // Developed at about twice the frame's size, for a sharp print.
    let edge = (sheet.width / sheet.columns.max(1) * 2).clamp(256, 2048);
    let names = files(photos.len(), sheet, out);
    let as_pdf = is_pdf(out);
    let mut written = Written::default();
    let mut pdf_pages = Vec::new();
    for (p, chunk) in photos.chunks(per).enumerate() {
        let developed: Vec<_> = chunk
            .par_iter()
            .map(|path| small_said(path, edge))
            .collect();
        let mut page = sheet.page(p + 1, pages, chunk.len());
        for (i, (path, img)) in chunk.iter().zip(developed).enumerate() {
            let label = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match img {
                Ok((img, lacks)) => {
                    page.place(i, &img, &label, p * per + i + 1);
                    written.not_rendered.extend(lacks);
                }
                Err(e) => written.failed.push((path.clone(), e)),
            }
        }
        if as_pdf {
            let rgb = srgb8(&page.image).ok_or("the page could not be drawn")?;
            let (w_pt, h_pt) = (
                sheet.width as f64 / PAPER_DPI * 72.0,
                sheet.height as f64 / PAPER_DPI * 72.0,
            );
            pdf_pages.push(PdfPage {
                width_pt: w_pt,
                height_pt: h_pt,
                images: vec![PdfImage::from_rgb(
                    &rgb,
                    PDF_QUALITY,
                    [0.0, 0.0, w_pt, h_pt],
                )?],
                texts: Vec::new(),
            });
            continue;
        }
        let path = names[p].clone();
        amb_export::export(&page.image, &Default::default(), export, &path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        written.pages.push(path);
    }
    if as_pdf {
        write_pdf(&pdf_pages, out)?;
        written.pages.push(out.to_path_buf());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_photo_leaves_its_frame_empty_and_is_listed() {
        let dir = std::env::temp_dir().join(format!("amb-contact-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.dng");
        let img = amb_testkit::patterns::generate("colorchecker").unwrap();
        amb_testkit::dng::write(&good, &img, &Default::default()).unwrap();
        let bad = dir.join("bad.dng");
        std::fs::write(&bad, b"not a raw").unwrap();
        let sheet = Sheet {
            width: 600,
            height: 400,
            columns: 2,
            style: amb_export::contact::Style::Plain,
            title: String::new(),
        };
        let export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        let out = dir.join("sheet.jpg");
        let w = write(&[bad.clone(), good], &sheet, &export, &out).unwrap();
        assert_eq!(w.pages, vec![out.clone()]);
        assert!(out.is_file());
        assert_eq!(w.failed.len(), 1);
        assert_eq!(w.failed[0].0, bad);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
