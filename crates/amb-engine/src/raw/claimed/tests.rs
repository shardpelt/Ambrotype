// SPDX-License-Identifier: GPL-3.0-or-later
//! Small made-up files of each container, with a huge and a normal size.

use super::*;

const SHORT: u16 = 3;
const LONG: u16 = 4;
const ASCII: u16 = 2;
/// A side that no camera has, where the field holds 32 bits or 16.
const HUGE: usize = 100_000;
const HUGE16: usize = 65_535;

/// A TIFF tag: number, type, count and value bytes.
type Tag = (u16, u16, u32, Vec<u8>);

fn long(tag: u16, v: usize) -> Tag {
    (tag, LONG, 1, (v as u32).to_le_bytes().to_vec())
}

fn short(tag: u16, v: usize) -> Tag {
    (tag, SHORT, 1, (v as u16).to_le_bytes().to_vec())
}

fn text(tag: u16, v: &str) -> Tag {
    let mut bytes = v.as_bytes().to_vec();
    bytes.push(0);
    (tag, ASCII, bytes.len() as u32, bytes)
}

/// A little-endian TIFF with one IFD at `at`, after `gap` bytes.
fn tiff_file(magic: u16, gap: &[u8], mut tags: Vec<Tag>) -> Vec<u8> {
    tags.sort_by_key(|t| t.0);
    let at = 8 + gap.len();
    let mut out = b"II".to_vec();
    out.extend(magic.to_le_bytes());
    out.extend((at as u32).to_le_bytes());
    out.extend(gap);
    let mut after = at + 2 + tags.len() * 12 + 4;
    let mut values = Vec::new();
    out.extend((tags.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        if value.len() <= 4 {
            out.extend(&value);
            out.extend(std::iter::repeat_n(0, 4 - value.len()));
        } else {
            out.extend((after as u32).to_le_bytes());
            after += value.len();
            values.extend(value);
        }
    }
    out.extend([0; 4]);
    out.extend(values);
    out
}

fn plain(w: usize, h: usize) -> Vec<u8> {
    tiff_file(42, &[], vec![long(256, w), long(257, h)])
}

fn rw2(w: usize, h: usize) -> Vec<u8> {
    tiff_file(
        85,
        &[],
        vec![
            short(2, w),
            short(3, h),
            short(0x0a, 12),
            short(0x2d, 4),
            text(0x10f, "Panasonic"),
            text(0x110, "DMC-GH4"),
            long(0x111, 0),
        ],
    )
}

fn kdc(w: usize, h: usize) -> Vec<u8> {
    tiff_file(42, &[], vec![long(0xfd00, w), long(0xfd01, h)])
}

fn iiq_file(w: usize, h: usize) -> Vec<u8> {
    // Maker notes at byte 8: 8 bytes, the IFD's place, then the IFD.
    let mut notes = vec![0; 8];
    notes.extend(12u32.to_le_bytes());
    notes.extend(2u32.to_le_bytes());
    notes.extend([0; 4]);
    for (tag, v) in [(0x108, w), (0x109, h)] {
        for field in [tag, 4, 4, v] {
            notes.extend((field as u32).to_le_bytes());
        }
    }
    tiff_file(42, &notes, vec![text(0x10f, "Phase One")])
}

/// A RAF whose size is in the Fuji IFD, or in the RAF directory.
fn raf_file(w: usize, h: usize, directory: bool) -> Vec<u8> {
    let mut out = b"FUJIFILMCCD-RAW ".to_vec();
    out.resize(108, 0);
    let at = out.len() as u32;
    if directory {
        out[92..96].copy_from_slice(&at.to_be_bytes());
        out.extend(1u32.to_be_bytes());
        for v in [0x100, 4, h, w] {
            out.extend((v as u16).to_be_bytes());
        }
    } else {
        out[100..104].copy_from_slice(&at.to_be_bytes());
        out.extend(tiff_file(42, &[], vec![long(0xf001, w), long(0xf002, h)]));
    }
    out
}

fn boxed(kind: &[u8; 4], parts: &[Vec<u8>]) -> Vec<u8> {
    let body = parts.concat();
    let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(body);
    out
}

fn cr3_file(w: usize, h: usize) -> Vec<u8> {
    let zeros = |n: usize| vec![0; n];
    let mut cmp1 = zeros(8);
    cmp1.extend((w as u32).to_be_bytes());
    cmp1.extend((h as u32).to_be_bytes());
    cmp1.extend(zeros(20));
    let craw = boxed(b"CRAW", &[zeros(82), boxed(b"CMP1", &[cmp1])]);
    let stbl = boxed(
        b"stbl",
        &[
            boxed(b"stsd", &[zeros(8), craw]),
            boxed(b"stts", &[zeros(8)]),
            boxed(b"stsc", &[zeros(8)]),
            boxed(b"stsz", &[zeros(12)]),
        ],
    );
    let minf = boxed(b"minf", &[boxed(b"dinf", &[]), stbl]);
    let mdia = boxed(
        b"mdia",
        &[
            boxed(b"mdhd", &[zeros(22)]),
            boxed(b"hdlr", &[zeros(4)]),
            minf,
        ],
    );
    let trak = boxed(b"trak", &[boxed(b"tkhd", &[zeros(4)]), mdia]);
    [
        boxed(b"ftyp", &[b"crx ".to_vec(), zeros(4), b"crx ".to_vec()]),
        boxed(b"moov", &[boxed(b"mvhd", &[zeros(20)]), trak]),
        boxed(b"mdat", &[]),
    ]
    .concat()
}

fn crw_file(w: usize, h: usize) -> Vec<u8> {
    let mut out = b"II".to_vec();
    out.extend(14u32.to_le_bytes());
    out.extend(b"HEAPCCDR");
    // The heap: the sensor's info, then a directory of one entry.
    for v in [0, w, h] {
        out.extend((v as u16).to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(0x1031u16.to_le_bytes());
    out.extend(6u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(6u32.to_le_bytes());
    out
}

fn x3f_file(w: usize, h: usize) -> Vec<u8> {
    let mut out = b"FOVb".to_vec();
    out.extend([0; 4]);
    for v in [0, 0, 1, 35, w, h, 0] {
        out.extend((v as u32).to_le_bytes());
    }
    let dir = out.len() as u32;
    out.extend(b"SECd");
    out.extend(0x0002_0000u32.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    out.extend(8u32.to_le_bytes());
    out.extend(28u32.to_le_bytes());
    out.extend(b"IMA2");
    out.extend(dir.to_le_bytes());
    out
}

fn mrw_file(w: usize, h: usize) -> Vec<u8> {
    let mut out = b"\0MRM".to_vec();
    out.extend(40u32.to_be_bytes());
    out.extend(b"\0PRD");
    out.extend(24u32.to_be_bytes());
    out.extend([0; 8]);
    out.extend((h as u16).to_be_bytes());
    out.extend((w as u16).to_be_bytes());
    out.resize(48, 0);
    out
}

fn ari_file(w: usize, h: usize) -> Vec<u8> {
    let mut out = b"ARRI".to_vec();
    out.resize(0x14, 0);
    out.extend((w as u32).to_le_bytes());
    out.extend((h as u32).to_le_bytes());
    out
}

fn qtk_file(w: usize, h: usize) -> Vec<u8> {
    let mut out = b"qktk".to_vec();
    out.resize(544, 0);
    out.extend((h as u16).to_be_bytes());
    out.extend((w as u16).to_be_bytes());
    out
}

#[test]
fn a_huge_size_is_found_before_a_decoder_reserves_for_it() {
    assert_eq!(oversized(&plain(4, 4)), None);
    assert_eq!(oversized(&plain(HUGE, HUGE)), Some((HUGE, HUGE)));
    assert_eq!(oversized(b"FUJIFILMCCD-RAW"), None);
}

/// The file with a huge size is caught, with a camera's size it isn't, and
/// no cut-off copy of either, or garbage behind its magic, panics.
fn check(file: impl Fn(usize, usize) -> Vec<u8>, huge: usize, found: (usize, usize)) {
    let big = file(huge, huge);
    assert_eq!(oversized(&big), Some(found));
    let normal = file(6000, 4000);
    assert_eq!(oversized(&normal), None);
    for end in 0..normal.len() {
        assert_eq!(oversized(&normal[..end]), None, "cut at {end}");
        // A cut huge file may still be caught; it must not panic.
        oversized(&big[..end.min(big.len())]);
    }
    for fill in [0x00, 0x7f, 0xff] {
        let mut garbage = normal[..normal.len().min(16)].to_vec();
        garbage.resize(2000, fill);
        oversized(&garbage);
    }
}

#[test]
fn every_containers_size_is_read() {
    check(rw2, HUGE16, (HUGE16, HUGE16));
    check(kdc, HUGE, (HUGE + 80, HUGE + 70));
    check(iiq_file, HUGE, (HUGE, HUGE));
    check(|w, h| raf_file(w, h, false), HUGE, (HUGE, HUGE));
    check(|w, h| raf_file(w, h, true), HUGE16, (HUGE16, HUGE16));
    check(cr3_file, HUGE, (HUGE, HUGE));
    check(crw_file, HUGE16, (HUGE16, HUGE16));
    check(x3f_file, HUGE, (HUGE, HUGE));
    check(mrw_file, HUGE16, (HUGE16, HUGE16));
    check(ari_file, HUGE, (HUGE, HUGE));
    check(qtk_file, HUGE16, (HUGE16, HUGE16));
}

#[test]
fn a_fuji_picture_too_wide_to_turn_is_refused() {
    // Under the pixel cap, but turned 45° it would reserve 10^16 values.
    let side = 200_000_000;
    assert_eq!(
        oversized(&raf_file(200_000_000, 1, false)),
        Some((side, side))
    );
}

fn open_error(name: &str, bytes: &[u8]) -> String {
    let path = std::env::temp_dir().join(format!("amb-{name}-{}", std::process::id()));
    std::fs::write(&path, bytes).expect("the temp folder is writable");
    let size = crate::raw::raw_size(&path);
    let e = crate::raw::load(&path).err().map(|e| e.to_string());
    std::fs::remove_file(path).expect("the test made this file");
    let e = e.expect("the open is refused");
    assert_eq!(size.is_some(), e.contains("too large"), "{size:?}: {e}");
    e
}

/// A CR2 whose lossless JPEG frame claims `side` × `side` values.
fn cr2(side: u16) -> Vec<u8> {
    let mut frame = vec![0xFF, 0xD8, 0xFF, 0xC3, 0, 11, 14];
    frame.extend(side.to_be_bytes());
    frame.extend(side.to_be_bytes());
    frame.extend([1, 0, 0x11, 0]);
    // No Huffman tables: only the frame and the scan's start.
    frame.extend([0xFF, 0xDA, 0, 8, 1, 0, 0, 1, 0, 0]);
    tiff_file(
        42,
        &frame,
        vec![
            text(0x10f, "Canon"),
            text(0x110, "Canon EOS 5D Mark III"),
            long(0x111, 8),
            long(0xc5d8, 1),
        ],
    )
}

#[test]
fn a_cr2s_huge_frame_is_refused_before_decoding() {
    let e = open_error("cr2-huge", &cr2(u16::MAX));
    assert!(e.contains("larger than the picture"), "{e}");
}

#[test]
fn an_rw2_claiming_a_huge_size_is_refused_before_decoding() {
    let e = open_error("rw2-huge", &rw2(HUGE16, HUGE16));
    assert!(e.contains("too large"), "{e}");
}
