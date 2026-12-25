// SPDX-License-Identifier: GPL-3.0-or-later
//! Three kinds of file rawler 0.8.0 reads for ever, refused before it gets
//! them: a cut-off JPEG-like raw, a CRW that names its directories over and
//! over, and a TIFF (or a CR3's inside) whose directories go round. Every rawler parser starts
//! from [`source`]. Other crafted files still get through and can hang it or
//! take all memory (Z1-180, docs/research/watchlist.md).

use crate::Error;
use rawler::bits::Endian;
use rawler::formats::jfif::Jfif;
use rawler::formats::tiff::IFD;
use rawler::rawsource::RawSource;
use std::collections::HashSet;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// Reads at the end of the file before a parse is taken to be going round
/// (a parse that ends makes a few).
const MAX_EMPTY_READS: u32 = 1000;

/// How deep rawler follows a CRW's directories into each other.
const CIFF_DEPTH: usize = 10;

/// Directories one CRW names, counted each time (no camera writes 20).
const MAX_CIFF_DIRS: usize = 256;

/// Open a raw for rawler.
pub(super) fn source(path: &Path) -> Result<RawSource, Error> {
    let src = RawSource::new(path).map_err(|e| Error::Decode(e.to_string()))?;
    let why = if endless_jfif(src.buf()) {
        "it ends before its picture does."
    } else if endless_ciff(src.buf()) {
        "its directories are named over and over."
    } else if circular_tiff(src.buf()) || circular_cr3(src.buf()) {
        "its directories go round in a circle."
    } else {
        return Ok(src);
    };
    Err(Error::Decode(format!("Couldn't read this raw file: {why}")))
}

/// Unwinds out of a parser that keeps reading past the end.
struct Tripwire<'a> {
    file: Cursor<&'a [u8]>,
    empty: u32,
}

impl Read for Tripwire<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        if n == 0 && !buf.is_empty() {
            self.empty += 1;
            if self.empty > MAX_EMPTY_READS {
                // Not `panic!`: no message for what is caught here.
                std::panic::resume_unwind(Box::new(()));
            }
        }
        Ok(n)
    }
}

impl Seek for Tripwire<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

/// Whether rawler's JPEG parser never comes back: after an APP1 segment it
/// can't read it tries again, for ever once the file has ended. Its own
/// parser is run, so nothing else is refused.
fn endless_jfif(bytes: &[u8]) -> bool {
    if !matches!(bytes.get(..4), Some([0xFF, 0xD8, 0xFF, 0xE1])) {
        return false;
    }
    let mut tripped = Tripwire {
        file: Cursor::new(bytes),
        empty: 0,
    };
    let parse = std::panic::AssertUnwindSafe(|| {
        let _ = Jfif::parse(&mut tripped);
    });
    // Any other panic is rawler's to meet again, where it is caught.
    std::panic::catch_unwind(parse).is_err() && tripped.empty > MAX_EMPTY_READS
}

/// Whether a TIFF's chain of directories comes back to one already read:
/// rawler follows it until memory is gone. Each step is rawler's own reader,
/// so the next directory is the one rawler goes to.
fn circular_tiff(bytes: &[u8]) -> bool {
    let endian = match bytes.get(..2) {
        Some(b"II") => Endian::Little,
        Some(b"MM") => Endian::Big,
        _ => return false,
    };
    let number = |at: usize, len: usize| match endian {
        Endian::Little => le(bytes, at, len),
        Endian::Big => bytes
            .get(at..at + len)
            .map(|b| b.iter().fold(0, |n, &v| n << 8 | usize::from(v))),
    };
    // Plain TIFF, Panasonic's and Olympus's two.
    if !matches!(number(2, 2), Some(42 | 85 | 21330 | 20306)) {
        return false;
    }
    let Some(mut next) = number(4, 4).and_then(|n| u32::try_from(n).ok()) else {
        return false;
    };
    let walk = std::panic::AssertUnwindSafe(|| {
        let mut file = Cursor::new(bytes);
        let mut seen = HashSet::new();
        while next != 0 {
            if !seen.insert(next) {
                return true;
            }
            // Where rawler stops with an error, so does this.
            match IFD::new(&mut file, next, 0, 0, endian, &[]) {
                Ok(ifd) if !ifd.entries.is_empty() => next = ifd.next_ifd,
                _ => break,
            }
        }
        false
    });
    std::panic::catch_unwind(walk).unwrap_or(false)
}

/// The start of a CR3 that is looked through for its info boxes: they come
/// before the pictures.
const CR3_HEAD: usize = 1 << 20;

/// Whether one of the TIFFs a CR3 keeps its info in (the boxes `CMT1` to
/// `CMT4`) goes round. The boxes are found by name, not by walking them.
fn circular_cr3(bytes: &[u8]) -> bool {
    if bytes.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let head = &bytes[..bytes.len().min(CR3_HEAD)];
    let named = |w: &[u8]| w.starts_with(b"CMT") && matches!(w[3], b'1'..=b'4');
    let mut boxes = head.windows(4).enumerate().filter(|(_, w)| named(w));
    boxes.any(|(at, _)| {
        // The box's length, name included, is written before its name.
        let start = at.saturating_sub(4);
        let len = bytes[start..at]
            .iter()
            .fold(0, |n, &v| n << 8 | usize::from(v));
        let end = (start + len).min(bytes.len());
        bytes.get(at + 4..end).is_some_and(circular_tiff)
    })
}

/// Whether rawler would read more CRW directories than any camera writes.
/// It reads one again each time it is named, ten deep, so a few dozen names
/// of the same one never end.
fn endless_ciff(bytes: &[u8]) -> bool {
    if bytes.get(6..14) != Some(b"HEAPCCDR") {
        return false;
    }
    let mut dirs = 0;
    if let Some(start) = le(bytes, 2, 4) {
        ciff_dirs(bytes, start, bytes.len(), 1, &mut dirs);
    }
    dirs > MAX_CIFF_DIRS
}

/// The little-endian number of `len` bytes at `at`.
fn le(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(len)?)?;
    Some(b.iter().rev().fold(0, |n, &v| n << 8 | usize::from(v)))
}

/// Count the directories rawler reads from the one at `start..end`, as its
/// `CiffIFD::new` walks them. `None` ends the whole walk: past the cap, or
/// where rawler panics and reads no further.
fn ciff_dirs(bytes: &[u8], start: usize, end: usize, depth: usize, dirs: &mut usize) -> Option<()> {
    *dirs += 1;
    if *dirs > MAX_CIFF_DIRS {
        return None;
    }
    let table = start.checked_add(le(bytes, end.checked_sub(4)?, 4)?)?;
    for i in 0..le(bytes, table, 2)? {
        let entry = table + 2 + i * 10;
        let tag = le(bytes, entry, 2)?;
        let (at, size) = match tag & 0xc000 {
            0 => (
                le(bytes, entry + 6, 4)?.checked_add(start)?,
                le(bytes, entry + 2, 4)?,
            ),
            0x4000 => (entry + 2, 8),
            // An error for rawler: it leaves this directory here.
            _ => return Some(()),
        };
        let data_end = at.checked_add(size).filter(|&e| e <= bytes.len())?;
        if matches!(tag & 0x3800, 0x2800 | 0x3000) && depth < CIFF_DEPTH {
            ciff_dirs(bytes, at, data_end, depth + 1, dirs)?;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CRW of `depth` directories, one inside the other.
    fn nested(depth: usize) -> Vec<u8> {
        // The innermost is empty; each other holds the one before it.
        let mut dir = vec![0u8; 6];
        for _ in 1..depth {
            let size = dir.len() as u32;
            let table = size;
            dir.extend(1u16.to_le_bytes());
            dir.extend(0x300a_u16.to_le_bytes());
            dir.extend(size.to_le_bytes());
            dir.extend(0u32.to_le_bytes());
            dir.extend(table.to_le_bytes());
        }
        let mut file = b"II\x1a\0\0\0HEAPCCDR".to_vec();
        file.resize(26, 0);
        file.extend(dir);
        file
    }

    #[test]
    fn only_endless_files_are_tripped() {
        assert!(!endless_ciff(&nested(5)));
        // rawler stops at ten deep, so this ends too.
        assert!(!endless_ciff(&nested(25)));
        // A whole JPEG, and one cut in its picture: both end.
        let whole = [0xFF, 0xD8, 0xFF, 0xE1, 0, 2, 0xFF, 0xD9];
        assert!(!endless_jfif(&whole));
        assert!(!endless_jfif(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, 1]));
        // rawler parses no `FF D8 FF E0` file this way, so none is refused,
        // not even one its parser would go round on.
        let mut jfif = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
        jfif.extend(b"JFIF\0\x01\x02\0\0\x48\0\x48\0\0");
        jfif.extend([0xFF, 0xE1]);
        assert!(!endless_jfif(&jfif));
        assert!(!endless_jfif(&[
            0xFF, 0xD8, 0xFF, 0xE1, 0, 2, 0xFF, 0xDA, 1
        ]));
        assert!(endless_jfif(&whole[..4]));
    }
}
