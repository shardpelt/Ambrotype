// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that rawler 0.8.0 reads for ever: every way in refuses them.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use amb_engine::raw;

/// What `read` gave, or a failure after 5 s.
fn within<T: Send + 'static>(path: &Path, read: fn(&Path) -> T) -> T {
    let (tx, rx) = mpsc::channel();
    let path = path.to_owned();
    std::thread::spawn(move || tx.send(read(&path)));
    rx.recv_timeout(Duration::from_secs(5))
        .expect("the read hangs")
}

fn refused(name: &str, bytes: &[u8]) {
    let dir = std::env::temp_dir().join(format!("amb-endless-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let errors = [
        within(&path, |p| {
            raw::read_metadata(p).err().map(|e| e.to_string())
        }),
        within(&path, |p| raw::load(p).err().map(|e| e.to_string())),
        within(&path, |p| {
            raw::embedded_preview(p).err().map(|e| e.to_string())
        }),
        within(&path, |p| {
            raw::embedded_thumbnail(p, 64).err().map(|e| e.to_string())
        }),
    ];
    for e in errors {
        let e = e.expect("an error");
        assert!(e.contains("Couldn't read this raw file"), "{name}: {e}");
    }
    assert_eq!(within(&path, raw::raw_size), None);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_cut_off_jpeg_like_raw_is_refused() {
    refused("four-bytes.nef", &[0xFF, 0xD8, 0xFF, 0xE1]);
    // An Exif segment rawler can't read, so it takes what follows as another.
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 0x10];
    bytes.extend(b"Exif\0\0XX*\0\x08\0\0\0\xFF\xD9");
    refused("short.nef", &bytes);
    // Cut inside a later segment.
    refused(
        "cut.nef",
        &[0xFF, 0xD8, 0xFF, 0xE1, 0, 2, 0xFF, 0xE1, 0, 40, 1, 2],
    );
}

/// A CRW whose 40 entries all name the directory they are in.
#[test]
fn a_crw_that_holds_itself_is_refused() {
    const ENTRIES: u16 = 40;
    let size = 2 + u32::from(ENTRIES) * 10 + 4;
    let mut bytes = b"II\x1a\0\0\0HEAPCCDR".to_vec();
    bytes.resize(26, 0);
    bytes.extend(ENTRIES.to_le_bytes());
    for _ in 0..ENTRIES {
        bytes.extend(0x300a_u16.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
    }
    bytes.extend(0u32.to_le_bytes());
    refused("loop.crw", &bytes);
}

/// Nine directories, one inside another, each naming the next 40 times:
/// no circle, and 40^8 directories to read.
#[test]
fn a_crw_that_names_its_directories_over_and_over_is_refused() {
    let mut dir = vec![0u8; 6];
    for _ in 1..9 {
        let size = dir.len() as u32;
        dir.extend(40u16.to_le_bytes());
        for _ in 0..40 {
            dir.extend(0x300a_u16.to_le_bytes());
            dir.extend(size.to_le_bytes());
            dir.extend(0u32.to_le_bytes());
        }
        dir.extend(size.to_le_bytes());
    }
    let mut bytes = b"II\x1a\0\0\0HEAPCCDR".to_vec();
    bytes.resize(26, 0);
    bytes.extend(dir);
    refused("shared.crw", &bytes);
}

/// A TIFF's directories that lead back to one already read, in either byte
/// order: the first to itself, and the second to the first.
#[test]
fn a_tiff_whose_directories_go_round_is_refused() {
    // One entry: Make, four bytes of text; then where the next one is.
    let dir = |next: u32| {
        let mut d = vec![1, 0, 0x0f, 1, 2, 0, 4, 0, 0, 0, b'a', b'b', 0, 0];
        d.extend(next.to_le_bytes());
        d
    };
    let mut itself = b"II*\0\x08\0\0\0".to_vec();
    itself.extend(dir(8));
    itself.resize(58, 0);
    refused("self.nef", &itself);
    let mut two = b"IIU\0\x08\0\0\0".to_vec();
    two.extend(dir(26));
    two.extend(dir(8));
    refused("two.rw2", &two);
    let mut big = b"MM\0*\0\0\0\x08".to_vec();
    big.extend([
        0, 1, 1, 0x0f, 0, 2, 0, 0, 0, 4, b'a', b'b', 0, 0, 0, 0, 0, 8,
    ]);
    refused("big.dng", &big);
}

/// The same circle in one of the TIFFs a CR3 keeps its info in.
#[test]
fn a_cr3_whose_info_goes_round_is_refused() {
    let boxed = |name: &[u8], body: &[u8]| {
        let len = 8 + body.len() as u32;
        [&len.to_be_bytes(), name, body].concat()
    };
    let circle = b"II*\0\x08\0\0\0\x01\0\x0f\x01\x02\0\x04\0\0\0ab\0\0\x08\0\0\0";
    // Canon's own box, by its id.
    let mut canon = 0x85c0_b687_820f_11e0_8111_f4ce_462b_6a48_u128
        .to_be_bytes()
        .to_vec();
    canon.extend(boxed(b"CMT1", circle));
    let mut file = boxed(b"ftyp", b"crx \0\0\0\x01crx isom");
    file.extend(boxed(b"moov", &boxed(b"uuid", &canon)));
    refused("round.cr3", &file);
}
