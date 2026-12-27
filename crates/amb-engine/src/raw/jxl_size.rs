// SPDX-License-Identifier: GPL-3.0-or-later
//! The size a JPEG XL picture claims in its own header (ISO/IEC 18181-1,
//! SizeHeader), read before rawler: it allocates that much for each tile of a
//! DNG, however small the tile is said to be.

/// What a JPEG XL container starts with.
const CONTAINER: &[u8] = b"\x00\x00\x00\x0cJXL \x0d\x0a\x87\x0a";

/// What a JPEG XL codestream starts with.
const CODESTREAM: &[u8] = &[0xFF, 0x0A];

/// Enough of the codestream for the longest SizeHeader (and its signature).
const HEADER_BYTES: usize = 16;

/// Whether `bytes` is, by its own header, no larger than `width` × `height`. A
/// JPEG XL part whose size can't be read isn't: the decoder might find one.
/// What is no JPEG XL at all is left to the decoder, which refuses it.
pub(super) fn fits(bytes: &[u8], width: u64, height: u64) -> bool {
    let jxl = bytes.starts_with(CONTAINER) || bytes.starts_with(CODESTREAM);
    !jxl || size(bytes).is_some_and(|(w, h)| w <= width && h <= height)
}

/// Width and height of `bytes`, a bare codestream or a container. `None` when
/// there is no header to read.
fn size(bytes: &[u8]) -> Option<(u64, u64)> {
    let stream = if bytes.starts_with(CONTAINER) {
        codestream(&bytes[CONTAINER.len()..])
    } else {
        bytes[..bytes.len().min(HEADER_BYTES)].to_vec()
    };
    let mut bits = Bits {
        bytes: stream.strip_prefix(CODESTREAM)?,
        at: 0,
    };
    let div8 = bits.take(1)? == 1;
    let side = |bits: &mut Bits| {
        if div8 {
            Some(8 * (bits.take(5)? + 1))
        } else {
            let length = [9, 13, 18, 30][bits.take(2)? as usize];
            Some(bits.take(length)? + 1)
        }
    };
    let height = side(&mut bits)?;
    let width = match bits.take(3)? {
        0 => side(&mut bits)?,
        1 => height,
        2 => height * 12 / 10,
        3 => height * 4 / 3,
        4 => height * 3 / 2,
        5 => height * 16 / 9,
        6 => height * 5 / 4,
        _ => height * 2,
    };
    Some((width, height))
}

/// The start of the codestream in a container's boxes: one `jxlc` box, or
/// `jxlp` boxes (each after a 4-byte number) in order. Each step moves on by a
/// box, at least its header, so the search ends with the part.
fn codestream(mut boxes: &[u8]) -> Vec<u8> {
    let mut stream = Vec::new();
    while let (Some(size), Some(kind)) = (boxes.first_chunk::<4>(), boxes.get(4..8)) {
        // 1: the size follows in 8 bytes. 0: to the end of the file.
        let (header, size) = match u32::from_be_bytes(*size) {
            0 => (8, boxes.len() as u64),
            1 => match boxes.get(8..16).and_then(|b| b.try_into().ok()) {
                Some(long) => (16, u64::from_be_bytes(long)),
                None => break,
            },
            short => (8, u64::from(short)),
        };
        let end = usize::try_from(size).map_or(boxes.len(), |s| s.min(boxes.len()));
        let Some(body) = boxes.get(header..end) else {
            // Smaller than its own header.
            break;
        };
        let part = match kind {
            b"jxlc" => body,
            b"jxlp" => body.get(4..).unwrap_or_default(),
            _ => &[],
        };
        stream.extend_from_slice(&part[..part.len().min(HEADER_BYTES)]);
        if stream.len() >= HEADER_BYTES {
            break;
        }
        boxes = &boxes[end..];
    }
    stream
}

/// Bits from the lowest of each byte up, as JPEG XL packs them.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<u64> {
        let mut value = 0;
        for i in 0..count {
            let byte = self.bytes.get(self.at / 8)?;
            value |= u64::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(value)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A codestream's signature and a SizeHeader of `fields` (value, bits).
    pub(in super::super) fn header(fields: &[(u64, usize)]) -> Vec<u8> {
        let mut out = vec![0xFF, 0x0A];
        let mut at = 0;
        for &(value, count) in fields {
            for i in 0..count {
                if at % 8 == 0 {
                    out.push(0);
                }
                *out.last_mut().expect("pushed above") |= ((value >> i & 1) as u8) << (at % 8);
                at += 1;
            }
        }
        out
    }

    pub(in super::super) fn boxed(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let size = (body.len() as u32 + 8).to_be_bytes();
        [&size[..], kind, body].concat()
    }

    #[test]
    fn a_size_is_read_in_each_form() {
        // Small: eighths, 5 bits each.
        let small = header(&[(1, 1), (31, 5), (0, 3), (15, 5)]);
        assert_eq!(size(&small), Some((128, 256)));
        // Explicit: a selector for 9, 13, 18 or 30 bits, then the side - 1.
        let explicit = header(&[(0, 1), (1, 2), (5999, 13), (0, 3), (2, 2), (99_999, 18)]);
        assert_eq!(size(&explicit), Some((100_000, 6000)));
        let widest = header(&[(0, 1), (3, 2), (999_999, 30), (0, 3), (0, 2), (99, 9)]);
        assert_eq!(size(&widest), Some((100, 1_000_000)));
        // The width as a ratio of the height (300).
        for (ratio, width) in [(1, 300), (2, 360), (3, 400), (4, 450), (5, 533), (7, 600)] {
            let bytes = header(&[(0, 1), (0, 2), (299, 9), (ratio, 3)]);
            assert_eq!(size(&bytes), Some((width, 300)), "ratio {ratio}");
        }
    }

    #[test]
    fn a_containers_codestream_is_found() {
        let stream = header(&[(1, 1), (31, 5), (1, 3)]);
        let kind = boxed(b"ftyp", b"jxl \0\0\0\0jxl ");
        let whole = [CONTAINER, &kind, &boxed(b"jxlc", &stream)].concat();
        assert_eq!(size(&whole), Some((256, 256)));
        // Split over two parts, the first only the signature.
        let part = |n: u8, b: &[u8]| boxed(b"jxlp", &[&[0, 0, 0, n], b].concat());
        let split = [
            CONTAINER,
            &kind,
            &part(0, &stream[..2]),
            &part(1, &stream[2..]),
        ]
        .concat();
        assert_eq!(size(&split), Some((256, 256)));
    }

    #[test]
    fn a_part_whose_size_cant_be_read_does_not_fit() {
        let stream = header(&[(1, 1), (31, 5), (1, 3)]);
        let empty = boxed(b"free", b"").repeat(70);
        // However many boxes come first, the size is found.
        let whole = [CONTAINER, &empty, &boxed(b"jxlc", &stream)].concat();
        assert_eq!(size(&whole), Some((256, 256)));
        assert!(fits(&whole, 256, 256));
        assert!(!fits(&whole, 256, 255) && !fits(&whole, 255, 256));
        // A container without a codestream, one behind a box smaller than its
        // header, and a codestream cut short.
        let short = [CONTAINER, &[0, 0, 0, 7], b"free", &boxed(b"jxlc", &stream)].concat();
        for bytes in [&[CONTAINER, &empty].concat()[..], &short, b"\xff\x0a"] {
            assert!(!fits(bytes, 1 << 40, 1 << 40), "{bytes:?}");
        }
        // No JPEG XL: the decoder's to refuse.
        assert!(fits(b"\xff\xd8\xff", 1, 1) && fits(b"", 1, 1));
    }

    #[test]
    fn what_is_no_header_gives_none() {
        for bytes in [&b""[..], b"\xff", b"\xff\x0a", b"\xff\xd8\xff", CONTAINER] {
            assert_eq!(size(bytes), None, "{bytes:?}");
        }
    }
}
