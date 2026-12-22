// SPDX-License-Identifier: GPL-3.0-or-later
//! The previews cameras embed in raw files, and the raw's size.

use super::metadata::read_metadata;
use crate::Error;
use crate::decode::guarded;
use std::path::Path;

/// The most values a raw keeps per pixel: 1 for a mosaic, 3 for a linear
/// DNG, 4 for a four-colour one.
const MAX_SAMPLES_PER_PIXEL: usize = 4;

/// A lossless JPEG frame up to this many values (32 MB) is never too large:
/// some cameras store small extra pictures beside a small one.
const MIN_LJPEG_SAMPLES: u64 = 16_000_000;

/// How many of a TIFF-based raw's pictures are looked at for their size
/// (cameras store a handful; a damaged list can go round for ever).
const MAX_IFDS: usize = 32;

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
    header_size(path).map(|h| (h.width, h.height))
}

/// What a raw's header says rawler will allocate for it.
struct Header {
    width: usize,
    height: usize,
    samples: usize,
    /// A tiled DNG's tile width and length: rawler decodes whole tiles, so
    /// it allocates the picture padded up to them.
    tile: Option<(usize, usize)>,
}

/// Refuse a raw whose header claims more pixels than we open, or more
/// samples per pixel than a raw has, before rawler allocates for them.
pub(super) fn check_header(path: &Path) -> Result<(), Error> {
    let Some(h) = header_size(path) else {
        return Ok(());
    };
    crate::decode::check_size(h.width as u64, h.height as u64)?;
    if h.samples > MAX_SAMPLES_PER_PIXEL {
        return Err(Error::Unsupported(format!(
            "This raw file has {} values per pixel; a raw has at most {MAX_SAMPLES_PER_PIXEL}.",
            h.samples
        )));
    }
    let (w, l) = match h.tile {
        Some((tw, tl)) => (padded(h.width, tw)?, padded(h.height, tl)?),
        None => (h.width as u64, h.height as u64),
    };
    let samples = w.saturating_mul(l).saturating_mul(h.samples as u64);
    if samples > crate::decode::MAX_DECODE_SAMPLES {
        return Err(Error::Unsupported(format!(
            "This picture is too large to open ({} × {} pixels, {} values each, stored as {w} × {l}).",
            h.width, h.height, h.samples
        )));
    }
    // A tile holds a tile's values, a strip or a slice at most the picture's.
    let part = h.tile.map_or(samples, |(tw, tl)| {
        (tw as u64 * h.samples as u64).saturating_mul(tl as u64)
    });
    if largest_ljpeg(path) > part.saturating_mul(4).max(MIN_LJPEG_SAMPLES) {
        return Err(Error::Decode(
            "Couldn't read this raw file: a part of it claims to be larger than the picture."
                .into(),
        ));
    }
    Ok(())
}

/// The most values one lossless JPEG frame in the file claims to hold (0
/// without one). rawler allocates that for each tile before it decodes it. A
/// frame's marker can't turn up inside compressed data (there an `FF` is
/// always followed by `00`), but can by chance in data stored another way:
/// only a frame rawler would decode counts (1 to 4 components, 10 to 16 bits).
fn largest_ljpeg(path: &Path) -> u64 {
    let Ok(src) = rawler::rawsource::RawSource::new(path) else {
        return 0;
    };
    let bytes = src.buf();
    let mut largest = 0;
    let mut at = 0;
    while let Some(i) = bytes[at..].iter().position(|&b| b == 0xC3) {
        at += i + 1;
        // After FF C3: length, bits, height, width, components (3 bytes each).
        let (true, Some(f)) = (at > 1 && bytes[at - 2] == 0xFF, bytes.get(at..at + 8)) else {
            continue;
        };
        let two = |i: usize| u64::from(u16::from_be_bytes([f[i], f[i + 1]]));
        let parts = u64::from(f[7]);
        if two(0) == 8 + 3 * parts && (1..=4).contains(&parts) && (10..=16).contains(&f[2]) {
            largest = largest.max(two(3) * two(5) * parts);
        }
    }
    largest
}

/// `side` rounded up to whole tiles of `tile`.
fn padded(side: usize, tile: usize) -> Result<u64, Error> {
    if tile == 0 {
        return Err(Error::Decode(
            "Couldn't read this raw file: its tiles have no size.".into(),
        ));
    }
    Ok((side as u64)
        .div_ceil(tile as u64)
        .saturating_mul(tile as u64))
}

/// What the raw's header says about its size.
fn header_size(path: &Path) -> Option<Header> {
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
                let tile = ifd
                    .has_entry(TiffCommonTag::TileOffsets)
                    .then(|| {
                        Some((
                            tag(TiffCommonTag::TileWidth)?,
                            tag(TiffCommonTag::TileLength)?,
                        ))
                    })
                    .flatten();
                return Some(Header {
                    width: tag(TiffCommonTag::ImageWidth)?,
                    height: tag(TiffCommonTag::ImageLength)?,
                    samples: tag(TiffCommonTag::SamplesPerPixel).unwrap_or(1),
                    tile,
                });
            }
            // `dummy` still reserves room for the size the header claims.
            if let Some((width, height)) = oversized(src.buf()) {
                return Some(Header {
                    width,
                    height,
                    samples: 1,
                    tile: None,
                });
            }
            let img = decoder
                .raw_image(&src, &rawler::decoders::RawDecodeParams::default(), true)
                .ok()?;
            Some(Header {
                width: img.width,
                height: img.height,
                samples: img.cpp,
                tile: None,
            })
        });
        Ok(size)
    })
    .ok()
    .flatten()
}

/// The first picture past the size we open among those a TIFF-based raw
/// lists (`None` too for a raw of another kind, whose size only its own
/// decoder knows).
fn oversized(bytes: &[u8]) -> Option<(usize, usize)> {
    use rawler::formats::tiff::{GenericTiffReader, reader::TiffReader};
    use rawler::tags::TiffCommonTag;
    let tiff = GenericTiffReader::new_with_buffer(bytes, 0, 0, Some(MAX_IFDS)).ok()?;
    tiff.find_ifds_with_tag(TiffCommonTag::ImageWidth)
        .into_iter()
        .filter_map(|ifd| {
            let tag = |t| ifd.get_entry(t)?.value.get_usize(0).ok()?;
            Some((
                tag(TiffCommonTag::ImageWidth)?,
                tag(TiffCommonTag::ImageLength)?,
            ))
        })
        .find(|&(w, h)| crate::decode::check_size(w as u64, h as u64).is_err())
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

    // TIFF tags the tests rewrite.
    const IMAGE_WIDTH: u16 = 256;
    const IMAGE_LENGTH: u16 = 257;
    const STRIP_OFFSETS: u16 = 273;
    const SAMPLES_PER_PIXEL: u16 = 277;
    const ROWS_PER_STRIP: u16 = 278;
    const STRIP_BYTE_COUNTS: u16 = 279;
    const PLANAR_CONFIGURATION: u16 = 284;
    const TILE_WIDTH: u16 = 322;
    const TILE_LENGTH: u16 = 323;
    const TILE_OFFSETS: u16 = 324;
    const TILE_BYTE_COUNTS: u16 = 325;

    /// A 4 × 4 testkit DNG, whose header the tests then rewrite.
    fn small_dng() -> Vec<u8> {
        encode(&LinearImage::new(4, 4), &DngOptions::default())
    }

    /// Where `tag`'s entry is: the testkit writes one IFD, at offset 8.
    fn entry_at(bytes: &[u8], tag: u16) -> usize {
        let count = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        (0..count)
            .map(|i| 10 + 12 * i)
            .find(|&p| u16::from_le_bytes([bytes[p], bytes[p + 1]]) == tag)
            .expect("the testkit DNG has this tag")
    }

    /// Set `tag`'s inline value (a SHORT or a LONG).
    fn set(bytes: &mut [u8], tag: u16, value: u32) {
        let at = entry_at(bytes, tag);
        let short = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]) == 3;
        if short {
            let v = u16::try_from(value).expect("a SHORT tag's value fits 16 bits");
            bytes[at + 8..at + 10].copy_from_slice(&v.to_le_bytes());
        } else {
            bytes[at + 8..at + 12].copy_from_slice(&value.to_le_bytes());
        }
    }

    /// Give the entry of tag `from` the number `to`, keeping its value.
    fn retag(bytes: &mut [u8], from: u16, to: u16) {
        let at = entry_at(bytes, from);
        bytes[at..at + 2].copy_from_slice(&to.to_le_bytes());
    }

    fn save(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("amb-{name}-{}.dng", std::process::id()));
        std::fs::write(&path, bytes).expect("the temp folder is writable");
        path
    }

    fn open_error(name: &str, bytes: &[u8]) -> String {
        let path = save(name, bytes);
        let e = crate::raw::load(&path).err().map(|e| e.to_string());
        std::fs::remove_file(path).expect("the test made this file");
        e.expect("the open is refused")
    }

    #[test]
    fn a_dngs_size_comes_from_its_header() {
        let path = save("dng-size", &small_dng());
        assert_eq!(raw_size(&path), Some((4, 4)));
        assert!(crate::raw::load(&path).is_ok());
        std::fs::remove_file(path).expect("the test made this file");
    }

    #[test]
    fn a_dng_claiming_a_huge_size_is_refused_before_decoding() {
        // Just past the cap, with no pixels for it: decoding would
        // allocate 2.4 GB before failing.
        let mut bytes = small_dng();
        set(&mut bytes, IMAGE_WIDTH, 20_001);
        set(&mut bytes, IMAGE_LENGTH, 20_000);
        let path = save("dng-huge", &bytes);
        assert_eq!(raw_size(&path), Some((20_001, 20_000)));
        std::fs::remove_file(path).expect("the test made this file");
        let e = open_error("dng-huge", &bytes);
        assert!(e.contains("too large"), "{e}");
    }

    #[test]
    fn a_dng_claiming_too_many_samples_per_pixel_is_refused() {
        let mut bytes = small_dng();
        set(
            &mut bytes,
            SAMPLES_PER_PIXEL,
            MAX_SAMPLES_PER_PIXEL as u32 + 1,
        );
        let e = open_error("dng-samples", &bytes);
        assert!(e.contains("values per pixel"), "{e}");
    }

    #[test]
    fn a_dng_with_more_samples_than_the_cap_is_refused() {
        // Under the pixel cap, but four values a pixel pass the samples
        // cap: decoding would allocate 3 GB before failing.
        let mut bytes = small_dng();
        set(&mut bytes, IMAGE_WIDTH, 20_000);
        set(&mut bytes, IMAGE_LENGTH, 19_000);
        set(&mut bytes, SAMPLES_PER_PIXEL, 4);
        let e = open_error("dng-many-samples", &bytes);
        assert!(e.contains("too large"), "{e}");
    }

    /// The small DNG stored as one tile of `side` × `side`.
    fn tiled_dng(side: u32) -> Vec<u8> {
        let mut bytes = small_dng();
        retag(&mut bytes, STRIP_OFFSETS, TILE_OFFSETS);
        retag(&mut bytes, STRIP_BYTE_COUNTS, TILE_BYTE_COUNTS);
        set(&mut bytes, ROWS_PER_STRIP, side);
        retag(&mut bytes, ROWS_PER_STRIP, TILE_WIDTH);
        set(&mut bytes, PLANAR_CONFIGURATION, side);
        retag(&mut bytes, PLANAR_CONFIGURATION, TILE_LENGTH);
        bytes
    }

    #[test]
    fn a_dngs_tile_padding_counts_toward_the_cap() {
        // The rewrite makes a real tiled DNG: one that fits opens.
        let path = save("dng-tiled", &tiled_dng(4));
        let opened = crate::raw::load(&path);
        std::fs::remove_file(path).expect("the test made this file");
        assert!(opened.is_ok(), "{:?}", opened.err());
        // A 4 × 4 picture in one 20032-pixel-square tile: rawler would
        // allocate the whole tile (2.4 GB).
        let e = open_error("dng-big-tile", &tiled_dng(20_032));
        assert!(e.contains("too large"), "{e}");
        let e = open_error("dng-no-tile", &tiled_dng(0));
        assert!(e.contains("tiles have no size"), "{e}");
    }

    #[test]
    fn a_tile_claiming_more_than_the_picture_is_refused() {
        // The header of a lossless JPEG frame of 65,535 x 65,535 values:
        // decoding its tile would allocate 8 GB first.
        let mut bytes = small_dng();
        bytes.extend([0xFF, 0xD8, 0xFF, 0xC3, 0, 11, 14]);
        bytes.extend([0xFF, 0xFF, 0xFF, 0xFF, 1, 0, 0x11, 0]);
        let e = open_error("ljpeg-huge", &bytes);
        assert!(e.contains("larger than the picture"), "{e}");
        // The same bytes as rawler would never decode them: chance, no frame.
        for (from_end, value) in [(9, 8), (4, 9)] {
            let mut chance = bytes.clone();
            let at = chance.len() - from_end;
            chance[at] = value;
            if from_end == 4 {
                // Nine components need a length to match.
                chance[at - 6] = 8 + 3 * 9;
            }
            let path = save("ljpeg-chance", &chance);
            let opened = crate::raw::load(&path);
            std::fs::remove_file(path).expect("the test made this file");
            assert!(opened.is_ok(), "{:?}", opened.err());
        }
        // One of the picture's own size is fine.
        let at = bytes.len() - 8;
        bytes[at..at + 4].copy_from_slice(&[0, 4, 0, 4]);
        let path = save("ljpeg-fits", &bytes);
        let opened = crate::raw::load(&path);
        std::fs::remove_file(path).expect("the test made this file");
        assert!(opened.is_ok(), "{:?}", opened.err());
    }

    #[test]
    fn a_huge_size_is_found_before_a_decoder_reserves_for_it() {
        let mut bytes = small_dng();
        assert_eq!(oversized(&bytes), None);
        set(&mut bytes, IMAGE_WIDTH, 100_000);
        set(&mut bytes, IMAGE_LENGTH, 100_000);
        assert_eq!(oversized(&bytes), Some((100_000, 100_000)));
        assert_eq!(oversized(b"FUJIFILMCCD-RAW"), None);
    }
}
