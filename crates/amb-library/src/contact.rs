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
    let source = amb_engine::source_path(photo);
    let img = amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let img = amb_engine::raw::downscale(&img, long_edge);
    let develop = amb_engine::matching::develop_plain(&crate::look::photo_settings(photo)?);
    let developed = amb_engine::pipeline::render(&img, &develop);
    Ok(amb_export::geometry::orient(
        &developed,
        img.metadata.orientation,
    ))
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
    developed_rgb(photo, edge as usize).ok()
}

/// `photo` developed with its edit about `edge` pixels on its long side
/// ([`small`]), upright, as 8-bit sRGB.
pub fn developed_rgb(photo: &Path, edge: usize) -> Result<image::RgbImage, String> {
    srgb8(&small(photo, edge)?)
        .ok_or_else(|| format!("{}: could not be developed", photo.display()))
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

/// Write the sheets for `photos` to `out` (`name-001.jpg`, … when there is
/// more than one page) with `export`; the pages written. When `out` ends in
/// `.pdf` the pages go into that one file instead, each a full-page picture.
pub fn write(
    photos: &[PathBuf],
    sheet: &Sheet,
    export: &amb_export::ExportSettings,
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    if photos.is_empty() {
        return Err("no photos for the contact sheet".into());
    }
    let per = sheet.per_page().max(1);
    let pages = photos.len().div_ceil(per);
    // Developed at about twice the frame's size, for a sharp print.
    let edge = (sheet.width / sheet.columns.max(1) * 2).clamp(256, 2048);
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    let as_pdf = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let mut written = Vec::new();
    let mut pdf_pages = Vec::new();
    for (p, chunk) in photos.chunks(per).enumerate() {
        let developed: Vec<_> = chunk.par_iter().map(|path| small(path, edge)).collect();
        let mut page = sheet.page(p + 1, pages, chunk.len());
        for (i, (path, img)) in chunk.iter().zip(developed).enumerate() {
            let label = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            page.place(i, &img?, &label, p * per + i + 1);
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
        let path = if pages == 1 {
            out.to_path_buf()
        } else {
            out.with_file_name(format!("{stem}-{:03}.{ext}", p + 1))
        };
        amb_export::export(&page.image, &Default::default(), export, &path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
    }
    if as_pdf {
        write_pdf(&pdf_pages, out)?;
        written.push(out.to_path_buf());
    }
    Ok(written)
}
