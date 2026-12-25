// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the XMP packet of a big photo (DNG, JPEG, TIFF) without reading
//! the whole file: a TIFF's directory names it, any other file is scanned in
//! chunks. Gives the packet `find_embedded_xmp` finds in the file's bytes.

use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use crate::{files, limits};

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
/// `None` means the file was read and has none. A read that fails, a packet
/// over `MAX_PACKET_BYTES`, a file that isn't regular and one over
/// `MAX_EMBEDDED_BYTES` with no packet named in a directory are errors: the
/// packet can be the photo's edit, and taken for "none" the next save would
/// hide it.
pub fn read_embedded_xmp(path: &Path) -> std::io::Result<Option<String>> {
    let mut file = files::open_regular(path)?;
    let len = file.metadata()?.len();
    if let Some(named) = tiff_named(path, &mut file, len)? {
        if let Some(packet) = scan(path, &mut named.as_slice())? {
            return Ok(Some(packet));
        }
    }
    if len > limits::MAX_EMBEDDED_BYTES {
        return Err(files::too_large(path, limits::MAX_EMBEDDED_BYTES));
    }
    file.seek(SeekFrom::Start(0))?;
    scan(path, &mut file)
}

/// The error for a packet over `MAX_PACKET_BYTES` in the file at `path`.
fn packet_too_large(path: &Path) -> std::io::Error {
    std::io::Error::new(
        ErrorKind::InvalidData,
        format!(
            "{}: the edit inside it is larger than {} MB",
            path.display(),
            limits::MAX_PACKET_BYTES >> 20
        ),
    )
}

/// The bytes a TIFF's first directory names as its packet (tag 700), when
/// they lie inside the file.
fn tiff_named(path: &Path, file: &mut std::fs::File, len: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut head = [0u8; 8];
    if len < head.len() as u64 {
        return Ok(None);
    }
    file.read_exact(&mut head)?;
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
        if at.saturating_add(count) > len {
            return Ok(None);
        }
        if count > limits::MAX_PACKET_BYTES {
            return Err(packet_too_large(path));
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
fn scan(path: &Path, file: &mut impl Read) -> std::io::Result<Option<String>> {
    let mut chunk = vec![0u8; XMP_SCAN_CHUNK];
    let mut window: Vec<u8> = Vec::new();
    let mut start: Option<usize> = None;
    // Where the end marker search resumes (a marker may span two chunks).
    let mut from = 0;
    loop {
        let n = match file.read(&mut chunk) {
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            n => n?,
        };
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
                return Err(packet_too_large(path));
            }
            // A byte that isn't UTF-8 (an old program's caption) costs that
            // letter, not the edit beside it.
            return Ok(Some(String::from_utf8_lossy(&window[..end]).into_owned()));
        }
        if window.len() as u64 > limits::MAX_PACKET_BYTES {
            return Err(packet_too_large(path));
        }
        from = window.len().saturating_sub(END.len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads one byte string, but its first `faults` reads fail as `kind`.
    struct Faulty<'a>(&'a [u8], usize, ErrorKind);

    impl Read for Faulty<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1 > 0 {
                self.1 -= 1;
                return Err(self.2.into());
            }
            self.0.read(buf)
        }
    }

    #[test]
    fn a_byte_that_is_not_utf8_costs_only_itself() {
        let bytes = b"..<x:xmpmeta>caf\xe9 edit</x:xmpmeta>..";
        let read = scan(Path::new("a.dng"), &mut Faulty(bytes, 0, ErrorKind::Other)).unwrap();
        assert_eq!(
            read.as_deref(),
            Some("<x:xmpmeta>caf\u{fffd} edit</x:xmpmeta>")
        );
    }

    #[test]
    fn an_interrupted_read_goes_on_and_a_failed_one_is_an_error() {
        let bytes = b"..<x:xmpmeta>edit</x:xmpmeta>..";
        let scan = |kind| scan(Path::new("a.jpg"), &mut Faulty(bytes, 2, kind));
        assert_eq!(
            scan(ErrorKind::Interrupted).unwrap().as_deref(),
            Some("<x:xmpmeta>edit</x:xmpmeta>")
        );
        assert!(scan(ErrorKind::TimedOut).is_err());
    }
}
