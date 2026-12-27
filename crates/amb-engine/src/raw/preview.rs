// SPDX-License-Identifier: GPL-3.0-or-later
//! The previews cameras embed in raw files, and the raw's size.

use super::claimed::oversized;
use super::jxl_size;
use super::metadata::read_metadata;
use crate::Error;
use crate::decode::guarded;
use rawler::decoders::{Decoder, FormatHint, WellKnownIFD};
use rawler::formats::tiff::{IFD, reader::TiffReader};
use rawler::rawsource::RawSource;
use rawler::tags::TiffCommonTag;
use std::path::Path;

/// The most values a raw keeps per pixel: 1 for a mosaic, 3 for a linear
/// DNG, 4 for a four-colour one.
const MAX_SAMPLES_PER_PIXEL: usize = 4;

/// A lossless JPEG frame up to this many values (32 MB) is never too large:
/// some cameras store small extra pictures beside a small one.
const MIN_LJPEG_SAMPLES: u64 = 16_000_000;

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
    header_size(path)
        .ok()
        .flatten()
        .map(|h| (h.width, h.height))
}

/// What a raw's header says rawler will allocate for it.
struct Header {
    width: usize,
    height: usize,
    samples: usize,
    /// A tiled DNG's tile width and length: rawler decodes whole tiles, so
    /// it allocates the picture padded up to them.
    tile: Option<(usize, usize)>,
    /// The most values a lossless JPEG frame in the file claims.
    frame: u64,
}

/// What a TIFF directory says rawler will allocate for its picture. `frame`
/// is the most its lossless JPEG frames claim.
fn ifd_header(ifd: &IFD, frame: u64) -> Option<Header> {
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
    Some(Header {
        width: tag(TiffCommonTag::ImageWidth)?,
        height: tag(TiffCommonTag::ImageLength)?,
        samples: tag(TiffCommonTag::SamplesPerPixel).unwrap_or(1),
        tile,
        frame,
    })
}

/// Refuse a raw whose header claims more pixels than we open, or more
/// samples per pixel than a raw has, before rawler allocates for them.
pub(super) fn check_header(path: &Path) -> Result<(), Error> {
    let Some(h) = header_size(path)? else {
        return Ok(());
    };
    h.check()
}

impl Header {
    /// The checks on what a directory claims: the photo's and a preview's.
    fn check(&self) -> Result<(), Error> {
        crate::decode::check_size(self.width as u64, self.height as u64)?;
        if self.samples > MAX_SAMPLES_PER_PIXEL {
            return Err(Error::Unsupported(format!(
                "This raw file has {} values per pixel; a raw has at most {MAX_SAMPLES_PER_PIXEL}.",
                self.samples
            )));
        }
        let (w, l) = match self.tile {
            Some((tw, tl)) => (padded(self.width, tw)?, padded(self.height, tl)?),
            None => (self.width as u64, self.height as u64),
        };
        let samples = w.saturating_mul(l).saturating_mul(self.samples as u64);
        if samples > crate::decode::MAX_DECODE_SAMPLES {
            return Err(Error::Unsupported(format!(
                "This picture is too large to open ({} × {} pixels, {} values each, stored as {w} × {l}).",
                self.width, self.height, self.samples
            )));
        }
        // A tile holds a tile's values, a strip or a slice at most the picture's.
        let part = self.tile.map_or(samples, |(tw, tl)| {
            (tw as u64 * self.samples as u64).saturating_mul(tl as u64)
        });
        if self.frame > part.saturating_mul(4).max(MIN_LJPEG_SAMPLES) {
            return Err(part_too_large());
        }
        Ok(())
    }
}

fn part_too_large() -> Error {
    Error::Decode(
        "Couldn't read this raw file: a part of it claims to be larger than the picture.".into(),
    )
}

/// The most values one lossless JPEG frame in the file claims to hold (0
/// without one). rawler allocates that for each tile before it decodes it. A
/// frame's marker can't turn up inside compressed data (there an `FF` is
/// always followed by `00`), but can by chance in data stored another way:
/// only a frame rawler would decode counts (1 to 4 components, 10 to 16 bits).
fn largest_ljpeg(bytes: &[u8]) -> u64 {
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

/// What the raw's header says about its size. An error is a file that must
/// not reach rawler's decoder.
fn header_size(path: &Path) -> Result<Option<Header>, Error> {
    if crate::raster::is_raster(path) {
        return Ok(None);
    }
    guarded("raw file", || {
        let src = super::endless::source(path).ok();
        let size = src.and_then(|src| {
            let decoder = rawler::get_decoder(&src).ok()?;
            let frame = largest_ljpeg(src.buf());
            if matches!(decoder.format_hint(), FormatHint::DNG) {
                // rawler's DNG decoder ignores `dummy` and decodes every
                // pixel, so the size comes from the raw IFD's tags.
                let ifd = decoder.ifd(WellKnownIFD::Raw).ok()??;
                if !parts_fit(&ifd, &src) {
                    return Some(Err(part_too_large()));
                }
                return ifd_header(&ifd, frame).map(Ok);
            }
            // `dummy` still reserves room for the size the file claims.
            if let Some((width, height)) = oversized(src.buf()) {
                return Some(Ok(Header {
                    width,
                    height,
                    samples: 1,
                    tile: None,
                    frame,
                }));
            }
            // A lossless JPEG raw reserves for its frame's size.
            if frame > crate::decode::MAX_DECODE_SAMPLES {
                return Some(Err(part_too_large()));
            }
            let img = decoder
                .raw_image(&src, &rawler::decoders::RawDecodeParams::default(), true)
                .ok()?;
            Some(Ok(Header {
                width: img.width,
                height: img.height,
                samples: img.cpp,
                tile: None,
                frame,
            }))
        });
        Ok(size.transpose())
    })
    // A panic in rawler's parsers: left to the open itself.
    .unwrap_or(Ok(None))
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
    let src = super::endless::source(path)?;
    let decoder = rawler::get_decoder(&src).map_err(|e| Error::Decode(e.to_string()))?;
    let params = rawler::decoders::RawDecodeParams::default();
    // rawler allocates what each preview's directory claims: one that
    // claims too much is not asked for.
    let preview = sound_preview(&*decoder, &src, false)
        .then(|| decoder.preview_image(&src, &params).ok().flatten())
        .flatten();
    let found = preview.or_else(|| {
        sound_preview(&*decoder, &src, true)
            .then(|| decoder.thumbnail_image(&src, &params).ok().flatten())
            .flatten()
    });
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

/// Whether rawler may be asked for the preview (or the thumbnail): the
/// directory it would decode claims nothing that [`check_header`] refuses.
/// Only its DNG and NEF decoders build a picture from a directory's claimed
/// size; the others read a JPEG or bytes that are there.
fn sound_preview(decoder: &dyn Decoder, src: &RawSource, thumbnail: bool) -> bool {
    let subfile = |ifd: &IFD| {
        ifd.get_entry(TiffCommonTag::NewSubFileType)
            .map(|e| e.value.force_u32(0))
    };
    match decoder.format_hint() {
        // The directories rawler 0.8's DNG decoder reads.
        FormatHint::DNG => {
            let Ok(Some(root)) = decoder.ifd(WellKnownIFD::Root) else {
                return true;
            };
            let dir = if thumbnail {
                Some(&*root).filter(|d| subfile(d) == Some(1))
            } else {
                root.get_sub_ifd_all(TiffCommonTag::SubIFDs)
                    .and_then(|list| list.iter().find(|d| subfile(d) == Some(1)))
            };
            dir.is_none_or(|d| sound_directory(d, src))
        }
        // Without a JPEG preview, rawler's NEF decoder decodes the first
        // directory. It has no thumbnail.
        FormatHint::NEF if !thumbnail => super::claimed::tiff_reader(src.buf())
            .is_none_or(|t| sound_directory(t.root_ifd(), src)),
        _ => true,
    }
}

fn sound_directory(ifd: &IFD, src: &RawSource) -> bool {
    let Some(parts) = parts_of(ifd, src) else {
        return false;
    };
    let frame = parts.iter().map(|p| largest_ljpeg(p)).max().unwrap_or(0);
    parts_fit(ifd, src) && ifd_header(ifd, frame).is_none_or(|h| h.check().is_ok())
}

/// The bytes of each strip or tile of a directory, as rawler picks them
/// (none when the list is damaged: rawler fails on it too). `None` for parts
/// that add up to far more than the file: they repeat each other, and are not
/// worth scanning, or decoding.
fn parts_of<'a>(ifd: &IFD, src: &'a RawSource) -> Option<Vec<&'a [u8]>> {
    let parts = if ifd.has_entry(TiffCommonTag::StripOffsets) {
        ifd.strip_data(src).map(|(strips, _)| strips)
    } else {
        ifd.tile_data(src)
    }
    .unwrap_or_default();
    let total: usize = parts.iter().map(|p| p.len()).sum();
    (total <= src.buf().len().saturating_mul(2)).then_some(parts)
}

/// Whether every JPEG XL or lossy JPEG strip or tile of the directory is, by its
/// own header, no larger than the directory says one is.
fn parts_fit(ifd: &IFD, src: &RawSource) -> bool {
    /// Compression values: DNG 1.7's JPEG XL, and JPEG (new-style, lossy).
    const JPEG_XL: usize = 52546;
    const JPEG: [usize; 2] = [7, 34892];
    let tag = |t| ifd.get_entry(t)?.value.get_usize(0).ok()?;
    let compression = tag(TiffCommonTag::Compression);
    let jxl = compression == Some(JPEG_XL);
    if !jxl && !compression.is_some_and(|c| JPEG.contains(&c)) {
        return true;
    }
    let part = if ifd.has_entry(TiffCommonTag::StripOffsets) {
        let height = tag(TiffCommonTag::ImageLength);
        let rows = tag(TiffCommonTag::RowsPerStrip).filter(|_| jxl);
        (
            tag(TiffCommonTag::ImageWidth),
            rows.map_or(height, |r| height.map(|h| h.min(r))),
        )
    } else {
        (
            tag(TiffCommonTag::TileWidth),
            tag(TiffCommonTag::TileLength),
        )
    };
    let (Some(width), Some(height)) = part else {
        return true;
    };
    let (width, height) = (width as u64, height as u64);
    parts_of(ifd, src).is_some_and(|parts| {
        parts.iter().all(|p| {
            if jxl {
                jxl_size::fits(p, width, height)
            } else {
                jpeg_fits(p, width, height)
            }
        })
    })
}

/// Whether a baseline, extended or progressive JPEG is, by its own frame
/// header, no larger than `width` × `height` padded up to whole blocks. The
/// decoder rawler uses finds the frame, segment by segment, so a thumbnail
/// inside one isn't taken for the picture. What it can't read (a lossless
/// JPEG: see [`largest_ljpeg`]) it doesn't decode either.
fn jpeg_fits(bytes: &[u8], width: u64, height: u64) -> bool {
    /// The largest block (pixels) most JPEGs are coded in.
    const BLOCK: u64 = 16;
    let Ok(jpeg) = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(bytes)) else {
        return true;
    };
    let (w, h) = image::ImageDecoder::dimensions(&jpeg);
    let padded = |side: u64| side.div_ceil(BLOCK).saturating_mul(BLOCK);
    u64::from(w) <= padded(width) && u64::from(h) <= padded(height)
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
    use crate::raw::jxl_size::tests::boxed;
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

    const NEW_SUBFILE_TYPE: u16 = 254;
    const BITS_PER_SAMPLE: u16 = 258;
    const COMPRESSION: u16 = 259;
    const PHOTOMETRIC: u16 = 262;
    const SUB_IFDS: u16 = 330;

    /// A directory entry holding one SHORT (`kind` 3) or LONG (4).
    fn field(tag: u16, kind: u16, value: u32) -> [u8; 12] {
        let mut e = [0; 12];
        e[..2].copy_from_slice(&tag.to_le_bytes());
        e[2..4].copy_from_slice(&kind.to_le_bytes());
        e[4..8].copy_from_slice(&1u32.to_le_bytes());
        e[8..].copy_from_slice(&value.to_le_bytes());
        e
    }

    /// Append a directory of `entries` and give where it starts.
    fn append_ifd(bytes: &mut Vec<u8>, mut entries: Vec<[u8; 12]>) -> u32 {
        entries.sort_by_key(|e| u16::from_le_bytes([e[0], e[1]]));
        let at = bytes.len() as u32;
        bytes.extend((entries.len() as u16).to_le_bytes());
        bytes.extend(entries.concat());
        bytes.extend([0; 4]);
        at
    }

    /// A picture stored as one strip, as a preview directory's entries.
    fn picture(data_at: u32, len: usize, side: (u32, u32), jpeg: bool) -> Vec<[u8; 12]> {
        vec![
            field(NEW_SUBFILE_TYPE, 4, 1),
            field(IMAGE_WIDTH, 4, side.0),
            field(IMAGE_LENGTH, 4, side.1),
            field(BITS_PER_SAMPLE, 3, 8),
            field(COMPRESSION, 3, if jpeg { 7 } else { 1 }),
            field(PHOTOMETRIC, 3, if jpeg { 6 } else { 2 }),
            field(STRIP_OFFSETS, 4, data_at),
            field(SAMPLES_PER_PIXEL, 3, 3),
            field(ROWS_PER_STRIP, 4, side.1),
            field(STRIP_BYTE_COUNTS, 4, len as u32),
        ]
    }

    /// The small DNG with its picture and `preview` in sub-directories, as
    /// cameras and converters lay them out; `thumb` makes the first
    /// directory a thumbnail.
    fn with_preview(preview: Vec<[u8; 12]>, data: &[u8], thumb: Option<(u32, u32)>) -> Vec<u8> {
        let mut bytes = small_dng();
        let data_at = bytes.len() as u32;
        bytes.extend_from_slice(data);
        let count = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        let raw: Vec<[u8; 12]> = bytes[10..10 + 12 * count]
            .chunks_exact(12)
            .map(|e| e.try_into().expect("12 bytes"))
            .collect();
        let preview = preview
            .into_iter()
            .map(|mut e| {
                if u16::from_le_bytes([e[0], e[1]]) == STRIP_OFFSETS {
                    e = field(STRIP_OFFSETS, 4, data_at);
                }
                e
            })
            .collect();
        let preview_at = append_ifd(&mut bytes, preview);
        let raw_at = append_ifd(&mut bytes, raw.clone());
        let list_at = bytes.len() as u32;
        bytes.extend(raw_at.to_le_bytes());
        bytes.extend(preview_at.to_le_bytes());
        let mut root = raw;
        if let Some(side) = thumb {
            let small = picture(data_at, (side.0 * side.1 * 3) as usize, side, false);
            let tag = |e: &[u8; 12]| [e[0], e[1]];
            root.retain(|e| small.iter().all(|s| tag(s) != tag(e)));
            root.extend(small);
        } else {
            // Not a picture of its own: only the list of the others.
            root.retain(|e| u16::from_le_bytes([e[0], e[1]]) != COMPRESSION);
        }
        let mut subs = field(SUB_IFDS, 4, list_at);
        subs[4] = 2;
        root.push(subs);
        let root_at = append_ifd(&mut bytes, root);
        bytes[4..8].copy_from_slice(&root_at.to_le_bytes());
        bytes
    }

    /// The size of the preview found, and that the photo itself still opens.
    fn preview_of(name: &str, bytes: &[u8]) -> Option<(u32, u32)> {
        let path = save(name, bytes);
        assert_eq!(raw_size(&path), Some((4, 4)));
        let found = embedded_jpeg(&path, true);
        let thumb = embedded_thumbnail(&path, 64);
        std::fs::remove_file(path).expect("the test made this file");
        let found = found.expect("no preview is not an error");
        assert_eq!(found.is_some(), thumb.expect("no error").is_some());
        found.map(|i| (i.width(), i.height()))
    }

    #[test]
    fn a_dngs_normal_preview_gives_its_picture() {
        let plain = vec![90u8; 64 * 48 * 3];
        let bytes = with_preview(picture(0, plain.len(), (64, 48), false), &plain, None);
        assert_eq!(preview_of("prev-plain", &bytes), Some((64, 48)));

        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(64, 48, image::Rgb([200, 40, 40]))
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .expect("a JPEG is written to memory");
        let bytes = with_preview(picture(0, jpeg.len(), (64, 48), true), &jpeg, None);
        assert_eq!(preview_of("prev-jpeg", &bytes), Some((64, 48)));
    }

    #[test]
    fn a_dng_preview_claiming_too_much_is_not_decoded() {
        let data = vec![90u8; 64 * 48 * 3];
        let claims = |width, height, samples| {
            let mut dir = picture(0, data.len(), (width, height), false);
            dir[7] = field(SAMPLES_PER_PIXEL, 3, samples);
            with_preview(dir, &data, None)
        };
        // Each would end the program: rawler reserves what is claimed.
        assert_eq!(preview_of("prev-huge", &claims(100_000, 100_000, 3)), None);
        assert_eq!(preview_of("prev-samples", &claims(64, 48, 60_000)), None);
        // A lossless JPEG frame far past the preview's own size.
        let mut frame = vec![0xFF, 0xD8, 0xFF, 0xC3, 0, 11, 14];
        frame.extend([0xFF, 0xFF, 0xFF, 0xFF, 1, 0, 0x11, 0]);
        let mut dir = picture(0, frame.len(), (64, 48), true);
        dir[5] = field(PHOTOMETRIC, 3, 2);
        let path = save("prev-frame", &with_preview(dir, &frame, None));
        let src = crate::raw::endless::source(&path).expect("the test made this file");
        let decoder = rawler::get_decoder(&src).expect("a DNG");
        assert!(!sound_preview(&*decoder, &src, false));
        std::fs::remove_file(path).expect("the test made this file");
    }

    #[test]
    fn a_bad_dng_preview_falls_back_to_the_thumbnail() {
        let data = vec![90u8; 40 * 40 * 3];
        let huge = picture(0, data.len(), (100_000, 100_000), false);
        let bytes = with_preview(huge, &data, Some((40, 40)));
        assert_eq!(preview_of("prev-fallback", &bytes), Some((40, 40)));
    }

    /// A real JPEG of `side`, its frame header then saying `claim`; `marker` is
    /// the frame's kind (0xC0 to 0xC2).
    fn lossy_jpeg(side: (u32, u32), claim: (u16, u16), marker: u8) -> Vec<u8> {
        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(side.0, side.1, image::Rgb([200, 40, 40]))
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .expect("a JPEG is written to memory");
        let at = jpeg
            .windows(4)
            .position(|w| w == [0xFF, 0xC0, 0, 17])
            .expect("it has a baseline frame");
        jpeg[at + 1] = marker;
        jpeg[at + 5..at + 7].copy_from_slice(&claim.1.to_be_bytes());
        jpeg[at + 7..at + 9].copy_from_slice(&claim.0.to_be_bytes());
        jpeg
    }

    /// `jpeg` with `body` in a segment (a comment) before the others.
    fn with_segment(jpeg: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u16 + 2).to_be_bytes();
        [&jpeg[..2], &[0xFF, 0xFE], &length, body, &jpeg[2..]].concat()
    }

    /// The testkit DNG of 16 × 12 with its pixels as one lossy JPEG.
    fn lossy_dng(jpeg: &[u8], tile: Option<(u32, u32)>) -> Vec<u8> {
        let mut bytes = jxl_dng(jpeg, tile);
        set(&mut bytes, COMPRESSION, 34892);
        bytes
    }

    #[test]
    fn a_lossy_jpeg_dng_opens_and_a_part_larger_than_said_is_refused() {
        // A thumbnail inside a segment, larger than the picture: not its frame.
        let thumb = lossy_jpeg((8, 8), (4000, 4000), 0xC0);
        let small = lossy_jpeg((16, 12), (16, 12), 0xC0);
        for (name, jpeg, tile) in [
            ("lossy-strip", small.clone(), None),
            ("lossy-tile", small.clone(), Some((16, 12))),
            ("lossy-thumb", with_segment(&small, &thumb), Some((16, 12))),
            // Padded to whole blocks, past the picture's 12 rows.
            ("lossy-blocks", lossy_jpeg((16, 16), (16, 16), 0xC0), None),
        ] {
            let path = save(name, &lossy_dng(&jpeg, tile));
            let img = crate::raw::load(&path);
            std::fs::remove_file(path).expect("the test made this file");
            let img = img.unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((img.width, img.height), (16, 12), "{name}");
        }
        // 13,300 x 13,300 claimed: 530 MB for each tile decoded at once.
        for marker in [0xC0, 0xC1, 0xC2] {
            let large = lossy_jpeg((16, 12), (13_300, 13_300), marker);
            for tile in [None, Some((16, 12))] {
                let e = open_error("lossy-big", &lossy_dng(&large, tile));
                assert!(e.contains("larger than the picture"), "{marker:x}: {e}");
            }
        }
    }

    #[test]
    fn a_lossy_preview_larger_than_said_is_not_decoded() {
        let preview = |claim| {
            let jpeg = lossy_jpeg((64, 48), claim, 0xC0);
            let mut dir = picture(0, jpeg.len(), (64, 48), true);
            dir[4] = field(COMPRESSION, 3, 34892);
            preview_of("prev-lossy", &with_preview(dir, &jpeg, None))
        };
        assert_eq!(preview((64, 48)), Some((64, 48)));
        assert_eq!(preview((13_300, 13_300)), None);
    }

    /// A 16 × 12 JPEG XL picture, 16-bit RGB, all 26214: written once with
    /// zune-jpegxl (the exporter's encoder).
    const JXL_16X12: &[u8] = &[
        255, 10, 88, 0, 30, 224, 7, 18, 8, 2, 1, 0, 216, 2, 75, 24, 155, 156, 113, 132, 3, 56, 128,
        3, 56, 32, 74, 192, 57, 5, 1, 0, 32, 68, 128, 8, 16, 1, 34, 64, 132, 255, 255, 63, 248,
        255, 255, 162, 62, 198, 24, 115, 174, 181, 247, 222, 231, 156, 115, 14, 1, 69, 68, 68, 68,
        68, 100, 102, 102, 222, 247, 126, 85, 85, 85, 21, 252, 255, 255, 193, 255, 255, 23, 245,
        49, 198, 152, 115, 173, 189, 247, 62, 231, 156, 115, 8, 40, 34, 34, 34, 34, 34, 51, 51,
        243, 190, 247, 171, 170, 170, 170, 224, 255, 255, 15, 254, 255, 191, 168, 143, 49, 198,
        156, 107, 237, 189, 247, 57, 231, 156, 67, 64, 17, 17, 17, 17, 17, 153, 153, 153, 247, 189,
        95, 85, 85, 85, 5, 255, 255, 127, 240, 255, 255, 69, 125, 140, 49, 230, 92, 107, 239, 189,
        207, 57, 231, 28, 2, 138, 136, 136, 136, 136, 200, 204, 204, 188, 239, 253, 170, 170, 170,
        170, 3, 240, 205, 204, 4, 0, 248, 7, 140, 127, 224, 248, 7, 14,
    ];

    /// The testkit DNG of 16 × 12 with its pixels stored as `jxl`.
    fn jxl_dng(jxl: &[u8], tile: Option<(u32, u32)>) -> Vec<u8> {
        let mut bytes = encode(&LinearImage::new(16, 12), &DngOptions::default());
        set(&mut bytes, COMPRESSION, 52546);
        let at = bytes.len() as u32;
        bytes.extend_from_slice(jxl);
        set(&mut bytes, STRIP_OFFSETS, at);
        set(&mut bytes, STRIP_BYTE_COUNTS, jxl.len() as u32);
        if let Some((width, length)) = tile {
            retag(&mut bytes, STRIP_OFFSETS, TILE_OFFSETS);
            retag(&mut bytes, STRIP_BYTE_COUNTS, TILE_BYTE_COUNTS);
            set(&mut bytes, ROWS_PER_STRIP, width);
            retag(&mut bytes, ROWS_PER_STRIP, TILE_WIDTH);
            set(&mut bytes, PLANAR_CONFIGURATION, length);
            retag(&mut bytes, PLANAR_CONFIGURATION, TILE_LENGTH);
        }
        bytes
    }

    #[test]
    fn a_jpeg_xl_dng_opens_and_a_part_larger_than_said_is_refused() {
        for (name, tile) in [("jxl-strip", None), ("jxl-tile", Some((16, 12)))] {
            let path = save(name, &jxl_dng(JXL_16X12, tile));
            let img = crate::raw::load(&path);
            std::fs::remove_file(path).expect("the test made this file");
            let img = img.expect("a sound JPEG XL DNG opens");
            assert_eq!((img.width, img.height), (16, 12), "{name}");
            assert!(img.rgb.iter().all(|v| *v > 0.1), "{name}");
        }
        // A tile that says 16000 x 16000 in its own header: 1.5 GB each.
        let large = [(0, 1), (1, 2), (7999, 13), (0, 3), (1, 2), (7999, 13)];
        let large = crate::raw::jxl_size::tests::header(&large);
        for (name, tile) in [("jxl-big-strip", None), ("jxl-big-tile", Some((16, 12)))] {
            let e = open_error(name, &jxl_dng(&large, tile));
            assert!(e.contains("larger than the picture"), "{name}: {e}");
        }
        // The same behind 70 empty boxes, and a container with no size to read.
        let start = [
            b"\x00\x00\x00\x0cJXL \x0d\x0a\x87\x0a",
            &boxed(b"free", b"").repeat(70)[..],
        ]
        .concat();
        let behind = [&start[..], &boxed(b"jxlc", &large)].concat();
        for (name, jxl) in [("jxl-boxes", behind), ("jxl-no-size", start)] {
            let e = open_error(name, &jxl_dng(&jxl, Some((16, 12))));
            assert!(e.contains("larger than the picture"), "{name}: {e}");
        }
    }
}
