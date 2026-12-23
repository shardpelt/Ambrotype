// SPDX-License-Identifier: GPL-3.0-or-later
//! Files rawler 0.8.0 reads for ever, refused before it gets them. Every
//! rawler parser starts from [`source`].

use crate::Error;
use rawler::formats::jfif::Jfif;
use rawler::rawsource::RawSource;
use std::collections::HashSet;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// Reads at the end of the file before a parse is taken to be going round
/// (a parse that ends makes a few).
const MAX_EMPTY_READS: u32 = 1000;

/// Nesting of CRW directories no camera writes.
const MAX_CIFF_DEPTH: usize = 20;

/// Open a raw for rawler.
pub(super) fn source(path: &Path) -> Result<RawSource, Error> {
    let src = RawSource::new(path).map_err(|e| Error::Decode(e.to_string()))?;
    let why = if endless_jfif(src.buf()) {
        "it ends before its picture does."
    } else if circular_ciff(src.buf()) {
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
    if !matches!(bytes.get(..4), Some([0xFF, 0xD8, 0xFF, 0xE0 | 0xE1])) {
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

/// Whether a CRW has a directory inside itself, or one nested too deep.
fn circular_ciff(bytes: &[u8]) -> bool {
    if bytes.get(6..14) != Some(b"HEAPCCDR") {
        return false;
    }
    le(bytes, 2, 4).is_some_and(|start| {
        circular_dir(
            bytes,
            (start, bytes.len()),
            &mut Vec::new(),
            &mut HashSet::new(),
        )
    })
}

/// The little-endian number of `len` bytes at `at`.
fn le(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(len)?)?;
    Some(b.iter().rev().fold(0, |n, &v| n << 8 | usize::from(v)))
}

/// `dir` is the directory's start and end; `above` the ones it is inside and
/// `seen` all met so far (each is looked at once). What can't be read is left
/// for rawler to say.
fn circular_dir(
    bytes: &[u8],
    dir: (usize, usize),
    above: &mut Vec<(usize, usize)>,
    seen: &mut HashSet<(usize, usize)>,
) -> bool {
    if above.contains(&dir) || above.len() >= MAX_CIFF_DEPTH {
        return true;
    }
    if !seen.insert(dir) {
        return false;
    }
    let (start, end) = dir;
    let table = end
        .checked_sub(4)
        .and_then(|at| start.checked_add(le(bytes, at, 4)?));
    let Some((table, count)) = table.and_then(|t| Some((t, le(bytes, t, 2)?))) else {
        return false;
    };
    above.push(dir);
    let circular = (0..count).any(|i| {
        let entry = table + 2 + i * 10;
        let Some(tag) = le(bytes, entry, 2) else {
            return false;
        };
        // Sub-directories, where rawler finds their bytes.
        if !matches!(tag & 0x3800, 0x2800 | 0x3000) {
            return false;
        }
        let place = match tag & 0xc000 {
            0 => le(bytes, entry + 6, 4)
                .and_then(|at| at.checked_add(start))
                .zip(le(bytes, entry + 2, 4)),
            0x4000 => Some((entry + 2, 8)),
            _ => None,
        };
        place
            .and_then(|(at, size)| Some((at, at.checked_add(size)?)))
            .filter(|&(_, end)| end <= bytes.len())
            .is_some_and(|sub| circular_dir(bytes, sub, above, seen))
    });
    above.pop();
    circular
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
        assert!(!circular_ciff(&nested(5)));
        assert!(circular_ciff(&nested(25)));
        // A whole JPEG, and one cut in its picture: both end.
        let whole = [0xFF, 0xD8, 0xFF, 0xE1, 0, 2, 0xFF, 0xD9];
        assert!(!endless_jfif(&whole));
        assert!(!endless_jfif(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, 1]));
        assert!(!endless_jfif(&[
            0xFF, 0xD8, 0xFF, 0xE1, 0, 2, 0xFF, 0xDA, 1
        ]));
        assert!(endless_jfif(&whole[..4]));
    }
}
