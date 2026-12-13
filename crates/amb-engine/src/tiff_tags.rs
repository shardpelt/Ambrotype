// SPDX-License-Identifier: GPL-3.0-or-later
//! A small reader of TIFF tags, for what raw files keep beyond what rawler
//! reads: a maker's own lens correction ([`crate::sony`], [`crate::maker_lens`])
//! and full-size JPEG. Sizes are capped, and a damaged file gives `None`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One IFD entry.
pub(crate) struct Entry {
    pub tag: u16,
    pub kind: u16,
    pub count: u32,
    /// The value field: the data itself when it fits in 4 bytes.
    raw: [u8; 4],
}

/// A TIFF's tags, read from the file as they are asked for. Offsets are from
/// `base`, where the TIFF starts in the file.
pub(crate) struct Tiff {
    f: File,
    base: u64,
    little: bool,
    /// IFD0's offset.
    pub first: u32,
}

impl Tiff {
    /// The file's own TIFF (Olympus and Panasonic raws have a number of their
    /// own after the byte order).
    pub fn open(path: &Path) -> Option<Tiff> {
        Tiff::at(path, 0)
    }

    /// The TIFF at `base` in the file (a maker note's, a RAF's).
    pub fn at(path: &Path, base: u64) -> Option<Tiff> {
        let mut t = Tiff {
            f: File::open(path).ok()?,
            base,
            little: true,
            first: 0,
        };
        let head = t.read(0, 8)?;
        t.little = match &head[..4] {
            b"II*\0" | b"IIRO" | b"IIRS" | b"IIU\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        t.first = t.u32_at(&head[4..8]);
        Some(t)
    }

    /// The same bytes with offsets from `base` in the file instead.
    pub fn rebased(self, base: u64) -> Tiff {
        Tiff { base, ..self }
    }

    /// Where an entry's data starts, for data past 4 bytes.
    pub fn offset(&self, e: &Entry) -> u64 {
        u64::from(self.u32_at(&e.raw))
    }

    pub fn u16_at(&self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    }

    pub fn u32_at(&self, b: &[u8]) -> u32 {
        let b = [b[0], b[1], b[2], b[3]];
        if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    }

    pub fn read(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        self.f
            .seek(SeekFrom::Start(self.base.checked_add(off)?))
            .ok()?;
        let mut buf = vec![0; len];
        self.f.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    pub fn entries(&mut self, off: u32) -> Option<Vec<Entry>> {
        let head = self.read(u64::from(off), 2)?;
        let n = self.u16_at(&head);
        if n == 0 || n > 1000 {
            return None;
        }
        let b = self.read(u64::from(off) + 2, usize::from(n) * 12)?;
        Some(
            b.chunks_exact(12)
                .map(|e| Entry {
                    tag: self.u16_at(&e[0..2]),
                    kind: self.u16_at(&e[2..4]),
                    count: self.u32_at(&e[4..8]),
                    raw: [e[8], e[9], e[10], e[11]],
                })
                .collect(),
        )
    }

    pub fn next_ifd(&mut self, off: u32, n: usize) -> Option<u32> {
        let b = self.read(u64::from(off) + 2 + n as u64 * 12, 4)?;
        Some(self.u32_at(&b))
    }

    /// An entry's data (at most 4096 bytes).
    pub fn data(&mut self, e: &Entry, size: usize) -> Option<Vec<u8>> {
        let len = size.checked_mul(e.count as usize)?;
        if len > 4096 {
            return None;
        }
        if len <= 4 {
            Some(e.raw[..len].to_vec())
        } else {
            self.read(u64::from(self.u32_at(&e.raw)), len)
        }
    }

    /// SHORT, LONG or IFD values.
    pub fn values_u32(&mut self, e: &Entry) -> Vec<u32> {
        match e.kind {
            3 => self
                .data(e, 2)
                .map(|b| {
                    b.chunks_exact(2)
                        .map(|c| u32::from(self.u16_at(c)))
                        .collect()
                })
                .unwrap_or_default(),
            4 | 13 => self
                .data(e, 4)
                .map(|b| b.chunks_exact(4).map(|c| self.u32_at(c)).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// SSHORT values.
    pub fn values_i16(&mut self, e: &Entry) -> Option<Vec<i16>> {
        if e.kind != 8 {
            return None;
        }
        let b = self.data(e, 2)?;
        Some(b.chunks_exact(2).map(|c| self.u16_at(c) as i16).collect())
    }

    /// SRATIONAL values (0 for a division by 0).
    pub fn values_srational(&mut self, e: &Entry) -> Option<Vec<f64>> {
        if e.kind != 10 {
            return None;
        }
        let b = self.data(e, 8)?;
        Some(b.chunks_exact(8).map(|c| self.srational(c)).collect())
    }

    /// The SRATIONAL in the first 8 bytes of `b` (0 for a division by 0).
    pub fn srational(&self, b: &[u8]) -> f64 {
        let (n, d) = (self.u32_at(&b[..4]) as i32, self.u32_at(&b[4..8]) as i32);
        if d == 0 {
            0.0
        } else {
            f64::from(n) / f64::from(d)
        }
    }

    /// FLOAT values.
    pub fn values_f32(&mut self, e: &Entry) -> Option<Vec<f32>> {
        if e.kind != 11 {
            return None;
        }
        let b = self.data(e, 4)?;
        Some(
            b.chunks_exact(4)
                .map(|c| f32::from_bits(self.u32_at(c)))
                .collect(),
        )
    }
}
