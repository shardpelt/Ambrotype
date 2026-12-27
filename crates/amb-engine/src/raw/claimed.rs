// SPDX-License-Identifier: GPL-3.0-or-later
//! The picture sizes a raw's own bytes claim, container by container, read
//! before rawler: it reserves width × height values from these numbers
//! (even for a size-only `dummy` decode), and a reservation that fails ends
//! the program. Each function reads the field rawler's decoder reads.
//! NKD and MRW stored as a JPEG take their size from rawler's camera table.

use crate::decode::{MAX_DECODE_SAMPLES, check_size, guarded};
use rawler::formats::tiff::{GenericTiffReader, IFD, reader::TiffReader};
use rawler::tags::TiffCommonTag;
use std::io::Cursor;

/// How many of a TIFF-based raw's pictures are looked at for their size
/// (cameras store a handful; a damaged list can go round for ever).
const MAX_IFDS: usize = 32;

type Sizes = Vec<(usize, usize)>;

/// The first size past the one we open among those the file claims.
pub(super) fn oversized(bytes: &[u8]) -> Option<(usize, usize)> {
    [tiff, iiq, raf, cr3, crw, x3f, mrw, ari, qtk]
        .iter()
        .flat_map(|sizes| sizes(bytes))
        .find(|&(w, h)| check_size(w as u64, h as u64).is_err())
}

/// Run one of rawler's parsers, which may panic on a damaged file.
fn parsed(f: impl FnOnce() -> Option<Sizes>) -> Sizes {
    guarded("raw file", || Ok(f()))
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub(super) fn tiff_reader(bytes: &[u8]) -> Option<GenericTiffReader> {
    GenericTiffReader::new_with_buffer(bytes, 0, 0, Some(MAX_IFDS)).ok()
}

/// TIFF-based raws, RW2 and KDC among them.
fn tiff(bytes: &[u8]) -> Sizes {
    use TiffCommonTag::{ImageLength, ImageWidth, KdcLength, KdcWidth, PanaLength, PanaWidth};
    // Width tag, length tag, and what rawler's decoder adds to each.
    const PAIRS: [(TiffCommonTag, TiffCommonTag, usize, usize); 3] = [
        (ImageWidth, ImageLength, 0, 0),
        (PanaWidth, PanaLength, 0, 0),
        (KdcWidth, KdcLength, 80, 70),
    ];
    parsed(|| {
        let tiff = tiff_reader(bytes)?;
        let mut sizes = Sizes::new();
        for (width, length, add_w, add_h) in PAIRS {
            for ifd in tiff.find_ifds_with_tag(width) {
                let tag = |t| ifd.get_entry(t)?.value.get_usize(0).ok()?;
                if let (Some(w), Some(h)) = (tag(width), tag(length)) {
                    sizes.push((w.saturating_add(add_w), h.saturating_add(add_h)));
                }
            }
        }
        Some(sizes)
    })
}

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(b.try_into().ok()?).into())
}

fn le32(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(b.try_into().ok()?)).ok()
}

fn be32(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_be_bytes(b.try_into().ok()?)).ok()
}

/// Phase One: the width and height in the maker notes at byte 8.
fn iiq(bytes: &[u8]) -> Sizes {
    const WIDTH: usize = 0x108;
    const HEIGHT: usize = 0x109;
    parsed(|| {
        // Only these makes reach rawler's IIQ decoder.
        let make = tiff_reader(bytes)?;
        let make = make.get_entry(TiffCommonTag::Make)?.value.as_string()?;
        if !["Phase One", "Phase One A/S", "Leaf"].contains(&make.as_str().trim_end()) {
            return None;
        }
        let notes = 8 + le32(bytes, 16)?;
        let count = le32(bytes, notes)?;
        let (mut width, mut height) = (None, None);
        // Entries of tag, type, byte count and value, 4 bytes each.
        for entry in bytes.get(notes + 8..)?.chunks_exact(16).take(count) {
            if matches!(le32(entry, 4), Some(2 | 4)) {
                match le32(entry, 0) {
                    Some(WIDTH) => width = le32(entry, 12),
                    Some(HEIGHT) => height = le32(entry, 12),
                    _ => {}
                }
            }
        }
        Some(vec![(width?, height?)])
    })
}

/// Fuji: the size in the Fuji IFD, and the one in the RAF directory.
fn raf(bytes: &[u8]) -> Sizes {
    use rawler::decoders::raf::FujiIFD::{
        FujiIFD, RawImageFullHeight as FULL_HEIGHT, RawImageFullWidth as FULL_WIDTH,
    };
    if !bytes.starts_with(b"FUJIFILM") {
        return Sizes::new();
    }
    let mut sizes = parsed(|| {
        // rawler searches both of the file's TIFF structures.
        let first = be32(bytes, 84)?.checked_add(12)?;
        let first = IFD::new_root(&mut Cursor::new(bytes), u32::try_from(first).ok()?);
        let second = u32::try_from(be32(bytes, 100)?).ok()?;
        let second = IFD::new_root_with_correction(
            &mut Cursor::new(bytes),
            0,
            second,
            0,
            10,
            &[FujiIFD.into()],
        );
        let mut sizes = Sizes::new();
        for root in [first, second].into_iter().flatten() {
            for ifd in root.find_ifds_with_tag(FULL_WIDTH) {
                let tag = |t| ifd.get_entry(t)?.value.get_usize(0).ok()?;
                if let (Some(w), Some(h)) = (tag(FULL_WIDTH), tag(FULL_HEIGHT)) {
                    sizes.push((w, h));
                }
            }
        }
        Some(sizes)
    });
    sizes.extend(raf_directory(bytes).unwrap_or_default());
    // A SuperCCD picture is turned 45° into a square about this wide, which
    // is also reserved. Only refuse what no decode may allocate.
    let turned: Sizes = sizes
        .iter()
        .map(|&(w, h)| w.max(h).saturating_add(w.min(h) / 2))
        .filter(|&s| (s as u64).saturating_mul(s as u64) > MAX_DECODE_SAMPLES)
        .map(|s| (s, s))
        .collect();
    sizes.extend(turned);
    sizes
}

/// The size entries of the RAF directory (height, then width).
fn raf_directory(bytes: &[u8]) -> Option<Sizes> {
    const MAX_ENTRIES: usize = 4000;
    let mut at = be32(bytes, 92)?;
    let count = be32(bytes, at)?;
    if count > MAX_ENTRIES {
        return None;
    }
    at += 4;
    let mut sizes = Sizes::new();
    for _ in 0..count {
        let (Some(tag), Some(len)) = (be16(bytes, at), be16(bytes, at + 2)) else {
            break;
        };
        if tag == 0x100 {
            if let (Some(h), Some(w)) = (be16(bytes, at + 4), be16(bytes, at + 6)) {
                sizes.push((w, h));
            }
        }
        // As rawler steps: the lists it reads are whole values only.
        at += 4 + match tag {
            0x100 | 0x110 | 0x111 | 0x115 | 0x2ff0 => len / 2 * 2,
            0xc000 => len / 4 * 4,
            _ => len,
        };
    }
    Some(sizes)
}

/// Canon CR3: the frame size in each track's CMP1 box.
fn cr3(bytes: &[u8]) -> Sizes {
    if bytes.get(4..8) != Some(b"ftyp") {
        return Sizes::new();
    }
    parsed(|| {
        let bmff = rawler::formats::bmff::Bmff::new_buf(bytes).ok()?;
        let sizes = bmff.filebox.moov.traks.iter().filter_map(|trak| {
            let cmp1 = trak.mdia.minf.stbl.stsd.craw.as_ref()?.cmp1.as_ref()?;
            Some((cmp1.f_width as usize, cmp1.f_height as usize))
        });
        Some(sizes.collect())
    })
}

/// Canon CRW: the sensor's size.
fn crw(bytes: &[u8]) -> Sizes {
    use rawler::formats::ciff::{CiffIFD, CiffTag};
    if bytes.get(6..14) != Some(b"HEAPCCDR") {
        return Sizes::new();
    }
    parsed(|| {
        let ciff = CiffIFD::new(bytes, le32(bytes, 2)?, bytes.len(), 1).ok()?;
        let info = ciff.find_entry(CiffTag::SensorInfo)?;
        Some(vec![(info.get_usize(1), info.get_usize(2))])
    })
}

/// Sigma X3F: each picture in the directory at the file's end. rawler 0.8.0
/// decodes none of them yet, so nothing is reserved for one today.
fn x3f(bytes: &[u8]) -> Sizes {
    let entries = || {
        if !bytes.starts_with(b"FOVb") {
            return None;
        }
        let dir = bytes.get(le32(bytes, bytes.len().checked_sub(4)?)?..)?;
        let count = le32(dir, 8)?;
        let sizes = dir
            .get(12..)?
            .chunks_exact(12)
            .take(count)
            .filter_map(|entry| {
                if entry.get(8..12) != Some(b"IMA2") {
                    return None;
                }
                let image = bytes.get(le32(entry, 0)?..)?;
                matches!(le32(image, 8)?, 1 | 3).then_some(())?;
                Some((le32(image, 16)?, le32(image, 20)?))
            });
        Some(sizes.collect())
    };
    entries().unwrap_or_default()
}

/// Minolta MRW: the sensor size in the PRD block.
fn mrw(bytes: &[u8]) -> Sizes {
    const PRD: usize = 0x0050_5244;
    let mut sizes = Sizes::new();
    if bytes.get(..4) != Some(b"\0MRM") {
        return sizes;
    }
    let end = be32(bytes, 4).map_or(0, |n| n.saturating_add(8));
    let mut at = 8;
    while at + 20 < end {
        let (Some(tag), Some(len)) = (be32(bytes, at), be32(bytes, at + 4)) else {
            break;
        };
        if tag == PRD {
            if let (Some(h), Some(w)) = (be16(bytes, at + 16), be16(bytes, at + 18)) {
                sizes.push((w, h));
            }
        }
        at = at.saturating_add(len).saturating_add(8);
    }
    sizes
}

/// ARRI: the width and height in the fixed header.
fn ari(bytes: &[u8]) -> Sizes {
    if !bytes.starts_with(b"ARRI") {
        return Sizes::new();
    }
    le32(bytes, 0x14)
        .zip(le32(bytes, 0x18))
        .into_iter()
        .collect()
}

/// Apple QuickTake: the height and width at byte 544.
fn qtk(bytes: &[u8]) -> Sizes {
    if !(bytes.starts_with(b"qktk") || bytes.starts_with(b"qktn")) {
        return Sizes::new();
    }
    be16(bytes, 546).zip(be16(bytes, 544)).into_iter().collect()
}

#[cfg(test)]
mod tests;
