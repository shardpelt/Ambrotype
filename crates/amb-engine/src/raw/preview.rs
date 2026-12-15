// SPDX-License-Identifier: GPL-3.0-or-later
//! The previews cameras embed in raw files, and the raw's size.

use super::metadata::read_metadata;
use crate::Error;
use crate::decode::guarded;
use std::path::Path;

/// The most values a raw keeps per pixel: 1 for a mosaic, 3 for a linear
/// DNG, 4 for a four-colour one.
const MAX_SAMPLES_PER_PIXEL: usize = 4;

/// A small thumbnail from the preview the camera embedded in the raw (no raw
/// decoding, so it's quick), upright and at most `max_edge` pixels on its long
/// side. `None` when the file has no usable preview. It shows the camera's
/// own JPEG rendering, not the edit. A JPEG, PNG, TIFF or WebP is decoded
/// small instead ([`crate::raster::quick_image`]).
pub fn embedded_thumbnail(path: &Path, max_edge: u32) -> Result<Option<image::RgbImage>, Error> {
    // A rendered image is its own preview, decoded small.
    let small = if crate::raster::is_raster(path) {
        crate::raster::quick_image(path, max_edge.max(16))?
    } else {
        let Some(img) = embedded_jpeg(path, false)? else {
            return Ok(None);
        };
        img.thumbnail(max_edge.max(16), max_edge.max(16)).to_rgb8()
    };
    Ok(Some(upright(path, small)))
}

/// The raw's sensor size in pixels, read without decoding it (None for a
/// raster file or what can't be read).
pub fn raw_size(path: &Path) -> Option<(usize, usize)> {
    header_size(path).map(|(w, h, _)| (w, h))
}

/// Refuse a raw whose header claims more pixels than we open, or more
/// samples per pixel than a raw has, before rawler allocates for them.
pub(super) fn check_header(path: &Path) -> Result<(), Error> {
    let Some((w, h, samples)) = header_size(path) else {
        return Ok(());
    };
    crate::decode::check_size(w as u64, h as u64)?;
    if samples > MAX_SAMPLES_PER_PIXEL {
        return Err(Error::Unsupported(format!(
            "This raw file has {samples} values per pixel; a raw has at most {MAX_SAMPLES_PER_PIXEL}."
        )));
    }
    Ok(())
}

/// Width, height and samples per pixel from the raw's header.
fn header_size(path: &Path) -> Option<(usize, usize, usize)> {
    use rawler::decoders::{FormatHint, WellKnownIFD};
    use rawler::tags::TiffCommonTag;
    if crate::raster::is_raster(path) {
        return None;
    }
    guarded("raw file", || {
        let src = rawler::rawsource::RawSource::new(path).ok();
        let size = src.and_then(|src| {
            let decoder = rawler::get_decoder(&src).ok()?;
            if matches!(decoder.format_hint(), FormatHint::DNG) {
                // rawler's DNG decoder ignores `dummy` and decodes every
                // pixel, so the size comes from the raw IFD's tags.
                let ifd = decoder.ifd(WellKnownIFD::Raw).ok()??;
                let tag = |t| ifd.get_entry(t)?.value.get_usize(0).ok()?;
                return Some((
                    tag(TiffCommonTag::ImageWidth)?,
                    tag(TiffCommonTag::ImageLength)?,
                    tag(TiffCommonTag::SamplesPerPixel).unwrap_or(1),
                ));
            }
            let img = decoder
                .raw_image(&src, &rawler::decoders::RawDecodeParams::default(), true)
                .ok()?;
            Some((img.width, img.height, img.cpp))
        });
        Ok(size)
    })
    .ok()
    .flatten()
}

/// The camera's own JPEG inside a raw, as large as it stores one, upright:
/// what the camera would have saved had it been set to JPEG (often full
/// size; on some cameras smaller). `None` when it keeps none.
pub fn embedded_preview(path: &Path) -> Result<Option<image::RgbImage>, Error> {
    Ok(embedded_jpeg(path, true)?.map(|img| upright(path, img.to_rgb8())))
}

/// The larger preview a raw keeps (sharper when scaled down), else its small thumbnail.
/// `largest` also looks for a full-size JPEG rawler doesn't offer (slow to
/// decode: not for thumbnails).
fn embedded_jpeg(path: &Path, largest: bool) -> Result<Option<image::DynamicImage>, Error> {
    guarded("raw file", || embedded_jpeg_unguarded(path, largest))
}

fn embedded_jpeg_unguarded(
    path: &Path,
    largest: bool,
) -> Result<Option<image::DynamicImage>, Error> {
    let src = rawler::rawsource::RawSource::new(path).map_err(|e| Error::Decode(e.to_string()))?;
    let decoder = rawler::get_decoder(&src).map_err(|e| Error::Decode(e.to_string()))?;
    let params = rawler::decoders::RawDecodeParams::default();
    let found = match decoder.preview_image(&src, &params) {
        Ok(Some(img)) => Some(img),
        _ => decoder.thumbnail_image(&src, &params).ok().flatten(),
    };
    // A larger JPEG in the file's IFDs (Sony's full-size one).
    let larger = largest
        .then(|| crate::sony::largest_jpeg(path))
        .flatten()
        .and_then(|b| {
            use image::ImageDecoder;
            let mut d =
                image::ImageReader::with_format(std::io::Cursor::new(b), image::ImageFormat::Jpeg)
                    .into_decoder()
                    .ok()?;
            let (w, h) = d.dimensions();
            crate::decode::check_size(u64::from(w), u64::from(h)).ok()?;
            d.set_limits(crate::decode::image_limits()).ok()?;
            image::DynamicImage::from_decoder(d).ok()
        })
        .filter(|j| {
            found.as_ref().is_none_or(|f| {
                u64::from(j.width()) * u64::from(j.height())
                    > u64::from(f.width()) * u64::from(f.height())
            })
        });
    Ok(larger
        .or(found)
        .filter(|i| i.width() >= 32 && i.height() >= 32))
}

/// An embedded preview turned as the raw says it was held, or as its
/// sidecar says once it was turned in the library.
fn upright(path: &Path, small: image::RgbImage) -> image::RgbImage {
    let orientation = crate::orientation::from_sidecar(path)
        .unwrap_or_else(|| read_metadata(path).map(|(_, m)| m.orientation).unwrap_or(1));
    use image::imageops::{flip_horizontal, flip_vertical, rotate90, rotate180, rotate270};
    match orientation {
        2 => flip_horizontal(&small),
        3 => rotate180(&small),
        4 => flip_vertical(&small),
        // As amb_export::geometry::orient: 5 mirrors then turns 270°, 7 90°.
        5 => rotate270(&flip_horizontal(&small)),
        6 => rotate90(&small),
        7 => rotate90(&flip_horizontal(&small)),
        8 => rotate270(&small),
        _ => small,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_testkit::dng::{DngOptions, LinearImage, encode};

    /// A small DNG whose header then says `tags` (tag, value) instead.
    fn patched_dng(name: &str, tags: &[(u16, u32)]) -> std::path::PathBuf {
        let mut bytes = encode(&LinearImage::new(4, 4), &DngOptions::default());
        let count = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        for &(tag, value) in tags {
            let at = (0..count)
                .map(|i| 10 + 12 * i)
                .find(|&p| u16::from_le_bytes([bytes[p], bytes[p + 1]]) == tag)
                .unwrap();
            let short = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]) == 3;
            if short {
                bytes[at + 8..at + 10].copy_from_slice(&(value as u16).to_le_bytes());
            } else {
                bytes[at + 8..at + 12].copy_from_slice(&value.to_le_bytes());
            }
        }
        let path = std::env::temp_dir().join(format!("amb-{name}-{}.dng", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_dngs_size_comes_from_its_header() {
        let path = patched_dng("dng-size", &[]);
        assert_eq!(raw_size(&path), Some((4, 4)));
        assert!(crate::raw::load(&path).is_ok());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_dng_claiming_a_huge_size_is_refused_before_decoding() {
        // Just past the cap, with no pixels for it: decoding would
        // allocate 2.4 GB before failing.
        let path = patched_dng("dng-huge", &[(256, 20_001), (257, 20_000)]);
        assert_eq!(raw_size(&path), Some((20_001, 20_000)));
        let e = crate::raw::load(&path).err().unwrap().to_string();
        assert!(e.contains("too large"), "{e}");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_dng_claiming_too_many_samples_per_pixel_is_refused() {
        let path = patched_dng("dng-samples", &[(277, MAX_SAMPLES_PER_PIXEL as u32 + 1)]);
        let e = crate::raw::load(&path).err().unwrap().to_string();
        assert!(e.contains("values per pixel"), "{e}");
        std::fs::remove_file(path).unwrap();
    }
}
