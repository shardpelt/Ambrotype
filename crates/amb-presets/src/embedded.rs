// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the XMP packet of a big photo (DNG, JPEG, TIFF) without reading
//! the whole file: a TIFF's directory names it, any other file is scanned in
//! chunks. Gives the packet `find_embedded_xmp` finds in the file's bytes.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::{files, find_embedded_xmp, limits};

/// Opens an XMP packet.
pub(crate) const START: &[u8] = b"<x:xmpmeta";
/// Closes an XMP packet.
pub(crate) const END: &[u8] = b"</x:xmpmeta>";
/// Bytes read at a time while looking for a packet.
const XMP_SCAN_CHUNK: usize = 1 << 20;
/// The XMP tag of a TIFF directory, and the size of an entry in it.
const XMP_TAG: u16 = 700;
const ENTRY_BYTES: usize = 12;

/// The XMP packet in the file at `path`, as `find_embedded_xmp` would find it
/// in the file's bytes, holding at most one chunk and one packet at a time.
/// A file that isn't regular or is over `MAX_EMBEDDED_BYTES` is an error.
pub fn read_embedded_xmp(path: &Path) -> std::io::Result<Option<String>> {
    let mut file = files::open_regular(path)?;
    let len = file.metadata()?.len();
    if len > limits::MAX_EMBEDDED_BYTES {
        return Err(files::too_large(path, limits::MAX_EMBEDDED_BYTES));
    }
    if let Some(named) = tiff_named(&mut file, len)? {
        if let Some(packet) = find_embedded_xmp(&named) {
            return Ok(Some(packet.to_string()));
        }
    }
    file.seek(SeekFrom::Start(0))?;
    scan(&mut file)
}

/// The bytes a TIFF's first directory names as its packet (tag 700), when
/// they lie inside the file and are no more than `MAX_PACKET_BYTES`.
fn tiff_named(file: &mut std::fs::File, len: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut head = [0u8; 8];
    if file.read_exact(&mut head).is_err() {
        return Ok(None);
    }
    let little = match head[..4] {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return Ok(None),
    };
    let u32_of = |b: &[u8]| {
        let b: [u8; 4] = b[..4].try_into().expect("slice of 4");
        u64::from(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let u16_of = |b: &[u8]| {
        let b: [u8; 2] = b[..2].try_into().expect("slice of 2");
        if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    };
    let directory = u32_of(&head[4..]);
    // At most 65,535 entries of 12 bytes: under 800 KB.
    let Some(table_end) = directory.checked_add(2) else {
        return Ok(None);
    };
    if table_end > len {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(directory))?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count)?;
    let wanted = u64::from(u16_of(&count)) * ENTRY_BYTES as u64;
    let mut table = Vec::new();
    file.take(wanted).read_to_end(&mut table)?;
    for entry in table.chunks_exact(ENTRY_BYTES) {
        if u16_of(entry) != XMP_TAG {
            continue;
        }
        // TIFF's BYTE and UNDEFINED types: a count of them is a count of bytes.
        if ![1, 7].contains(&u16_of(&entry[2..])) {
            return Ok(None);
        }
        let (count, at) = (u32_of(&entry[4..]), u32_of(&entry[8..]));
        if count > limits::MAX_PACKET_BYTES || at.saturating_add(count) > len {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(at))?;
        let mut named = Vec::new();
        file.take(count).read_to_end(&mut named)?;
        return Ok(Some(named));
    }
    Ok(None)
}

/// The first packet in `file`'s bytes, read in chunks. Before the start
/// marker only the last bytes that could begin one are kept.
fn scan(file: &mut std::fs::File) -> std::io::Result<Option<String>> {
    let mut chunk = vec![0u8; XMP_SCAN_CHUNK];
    let mut window: Vec<u8> = Vec::new();
    let mut start: Option<usize> = None;
    // Where the end marker search resumes (a marker may span two chunks).
    let mut from = 0;
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            return Ok(None);
        }
        window.extend_from_slice(&chunk[..n]);
        if start.is_none() {
            match window.windows(START.len()).position(|w| w == START) {
                Some(at) => {
                    window.drain(..at);
                    start = Some(0);
                    from = 0;
                }
                None => {
                    let keep = window.len().saturating_sub(START.len() - 1);
                    window.drain(..keep);
                    continue;
                }
            }
        }
        if let Some(at) = window[from..].windows(END.len()).position(|w| w == END) {
            let end = from + at + END.len();
            if end as u64 > limits::MAX_PACKET_BYTES {
                return Ok(None);
            }
            return Ok(std::str::from_utf8(&window[..end]).ok().map(String::from));
        }
        if window.len() as u64 > limits::MAX_PACKET_BYTES {
            return Ok(None);
        }
        from = window.len().saturating_sub(END.len() - 1);
    }
}
