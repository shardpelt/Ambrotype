// SPDX-License-Identifier: GPL-3.0-or-later
//! The lens correction that Nikon Z, Olympus / OM, Panasonic and Fujifilm raws
//! carry: the distortion the camera removes in its own JPEGs. Lightroom always
//! applies it, also with its lens corrections off. (Sony's is in [`crate::sony`].)
//!
//! The tags are known from the files; each formula was fitted to where Lightroom
//! Classic 16 puts the picture (2026-12-13, one lens per maker, median error in
//! pixels of a 1024-pixel picture):
//! - Nikon (Z 6 with the Z 24-70mm f/4 S, 0.09): the radius comes from
//!   1 + k1 r + k2 r² + k3 r³ times itself, over a zoom the file gives too.
//! - Olympus (E-M1 II, 0.02): 1 + k1 r² + k2 r⁴ + k3 r⁶, over the zoom 1 / s.
//! - Panasonic (GH5, 0.03): the same with even powers, but from the raw's
//!   radius to the corrected one.
//! - Fujifilm (X-T3, 0.10): a table of percentages by radius, linear in r²,
//!   zoomed to fill the frame.
//!
//! In all of them r = 1 is the corner of the sensor's picture. The colour
//! fringe and vignetting tags beside them are not used yet.

use std::path::Path;

use amb_lens::model::MAX_KNOTS;
use amb_lens::{Correction, Distortion, Frame, Source};

use crate::tiff_tags::Tiff;

const SUB_IFDS: u16 = 0x014a;
const EXIF_IFD: u16 = 0x8769;
const MAKER_NOTE: u16 = 0x927c;
/// Nikon's `NEFInfo`, in the raw image's IFD, and its distortion record.
const NIKON_NEF_INFO: u16 = 0xc7d5;
const NIKON_DISTORTION: u16 = 0x0005;
/// Olympus's `ImageProcessing` IFD and its distortion numbers.
const OLYMPUS_PROCESSING: u16 = 0x2040;
const OLYMPUS_DISTORTION: u16 = 0x150a;
/// Panasonic's `DistortionInfo`: 16 signed words.
const PANASONIC_DISTORTION: u16 = 0x0119;
/// Fujifilm's raw IFD and its `GeometricDistortionParams`.
const FUJI_IFD: u16 = 0xf000;
const FUJI_DISTORTION: u16 = 0xf00b;

/// Lightroom's zoom for a Nikon lens over the one in the file: what its
/// renders of the one lens measured are still enlarged by.
const NIKON_ZOOM: f64 = 1.0012;
/// What a Fujifilm table's radii are multiplied by: r = 1 lies a little past
/// the corner in Lightroom's renders.
const FUJI_RADIUS: f64 = 1.0 / 0.985;
/// Scales a real lens stays well within; others are a damaged file.
const SCALES: std::ops::RangeInclusive<f64> = 0.5..=2.0;

/// A maker's distortion: how much further out than `r` (1 at the corner) the
/// raw shows what belongs at `r`, and the zoom that goes with it.
struct Built {
    maker: &'static str,
    scale: Box<dyn Fn(f64) -> f64>,
    /// `None`: just enough to fill the frame.
    zoom: Option<f64>,
}

/// The distortion correction a raw of these makers carries, for the developed
/// photo `width` × `height` placed `at` in the sensor image; `None` for other
/// files, or for a lens that needs none.
pub fn correction(
    path: &Path,
    at: crate::dng_opcodes::Placement,
    width: usize,
    height: usize,
) -> Option<Correction> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let built = match ext.as_str() {
        "nef" | "nrw" => nikon(path),
        "orf" | "ori" => olympus(path),
        "rw2" => panasonic(path),
        "raf" => fuji(path),
        _ => None,
    }?;
    let mut scale = [1.0; MAX_KNOTS];
    for (i, s) in scale.iter_mut().enumerate() {
        *s = (built.scale)(i as f64 / (MAX_KNOTS - 1) as f64);
    }
    if !scale.iter().all(|s| SCALES.contains(s))
        || built.zoom.is_some_and(|z| !SCALES.contains(&z))
        || scale.iter().all(|s| (s - 1.0).abs() < 1e-6)
    {
        return None;
    }
    let (sw, sh) = (
        at.stage.0.max(2) as f64 - 1.0,
        at.stage.1.max(2) as f64 - 1.0,
    );
    let (w, h) = ((width.max(2) - 1) as f64, (height.max(2) - 1) as f64);
    let frame = Frame::Dng {
        cx: (sw / 2.0 - at.origin.0 as f64) / w,
        cy: (sh / 2.0 - at.origin.1 as f64) / h,
        unit: sw.hypot(sh) / 2.0 / w.max(h),
    };
    Some(Correction {
        source: Source::Embedded,
        description: format!("Built-in ({})", built.maker),
        file: None,
        distortion: Some((
            Distortion::Knots {
                n: MAX_KNOTS,
                scale,
            },
            frame,
        )),
        tca: None,
        vignetting: None,
        zoom: built.zoom,
    })
}

fn nikon(path: &Path) -> Option<Built> {
    let mut t = Tiff::open(path)?;
    let first = t.entries(t.first)?;
    let subs = t.values_u32(first.iter().find(|e| e.tag == SUB_IFDS)?);
    // "Nikon", a version, then a TIFF of its own.
    let at = subs.into_iter().find_map(|o| {
        let e = t.entries(o)?;
        let info = e.iter().find(|e| e.tag == NIKON_NEF_INFO)?;
        Some(t.offset(info) + 10)
    })?;
    let mut t = Tiff::at(path, at)?;
    let entries = t.entries(t.first)?;
    let e = entries.iter().find(|e| e.tag == NIKON_DISTORTION)?;
    let b = t.data(e, 1)?;
    // Version 0100: three coefficients at 20, 28 and 36, the zoom at 64.
    if !b.starts_with(b"0100") || b.len() < 72 {
        return None;
    }
    let [k1, k2, k3, zoom] = [20, 28, 36, 64].map(|o| t.srational(&b[o..o + 8]));
    let zoom = (1.0 + zoom) * NIKON_ZOOM;
    Some(Built {
        maker: "Nikon",
        // The radius counts in the corrected picture, zoomed.
        scale: Box::new(move |r| {
            let r = r * zoom;
            1.0 + r * (k1 + r * (k2 + r * k3))
        }),
        zoom: Some(zoom),
    })
}

fn olympus(path: &Path) -> Option<Built> {
    let mut t = Tiff::open(path)?;
    let first = t.entries(t.first)?;
    let exif = *t
        .values_u32(first.iter().find(|e| e.tag == EXIF_IFD)?)
        .first()?;
    let exif = t.entries(exif)?;
    let note = t.offset(exif.iter().find(|e| e.tag == MAKER_NOTE)?);
    // The note's offsets count from its own start.
    let mut t = t.rebased(note);
    let head = t.read(0, 12)?;
    let ifd = match &head[..] {
        h if h.starts_with(b"OLYMPUS\0II") => 12,
        h if h.starts_with(b"OM SYSTEM\0\0\0") => 16,
        _ => return None,
    };
    let entries = t.entries(ifd)?;
    let e = entries.iter().find(|e| e.tag == OLYMPUS_PROCESSING)?;
    let sub = u32::try_from(t.offset(e)).ok()?;
    let entries = t.entries(sub)?;
    let e = entries.iter().find(|e| e.tag == OLYMPUS_DISTORTION)?;
    let k = t.values_f32(e)?;
    let &[k1, k2, k3, s] = k.as_slice() else {
        return None;
    };
    let [k1, k2, k3, s] = [k1, k2, k3, s].map(f64::from);
    if s.is_nan() || s <= 0.0 {
        return None;
    }
    Some(Built {
        maker: "Olympus",
        scale: Box::new(move |r| 1.0 + even(r, [k1, k2, k3])),
        zoom: Some(1.0 / s),
    })
}

fn panasonic(path: &Path) -> Option<Built> {
    let mut t = Tiff::open(path)?;
    let first = t.entries(t.first)?;
    let b = t.data(first.iter().find(|e| e.tag == PANASONIC_DISTORTION)?, 1)?;
    if b.len() < 32 {
        return None;
    }
    let word = |i: usize| f64::from(t.u16_at(&b[2 * i..]) as i16) / 32768.0;
    // The low bits of word 7: 1 when the camera corrects.
    if t.u16_at(&b[14..]) & 0xf != 1 {
        return None;
    }
    let (k, zoom) = ([word(8), word(4), word(11)], 1.0 / (1.0 + word(5)));
    // The file maps the raw's radius to the corrected one: turned round here.
    let raw_radius = move |r: f64| {
        let mut d = r;
        for _ in 0..20 {
            d = r / (1.0 + even(d, k));
        }
        d
    };
    Some(Built {
        maker: "Panasonic",
        scale: Box::new(move |r| if r > 0.0 { raw_radius(r) / r } else { 1.0 }),
        zoom: Some(zoom),
    })
}

fn fuji(path: &Path) -> Option<Built> {
    // A RAF's header names where its raw TIFF starts, at byte 100.
    let at = {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(100)).ok()?;
        let mut b = [0u8; 4];
        f.read_exact(&mut b).ok()?;
        u64::from(u32::from_be_bytes(b))
    };
    let mut t = Tiff::at(path, at)?;
    let first = t.entries(t.first)?;
    let sub = *t
        .values_u32(first.iter().find(|e| e.tag == FUJI_IFD)?)
        .first()?;
    let entries = t.entries(sub)?;
    let v = t.values_srational(entries.iter().find(|e| e.tag == FUJI_DISTORTION)?)?;
    // A number we don't know, then as many radii as percentages.
    let n = v.len().checked_sub(1)? / 2;
    if n < 2 || v.len() != 2 * n + 1 {
        return None;
    }
    let mut knots = vec![(0.0, 0.0)];
    knots.extend((1..=n).map(|i| ((v[i] * FUJI_RADIUS).powi(2), v[i + n] / 100.0)));
    if !knots.windows(2).all(|p| p[0].0 < p[1].0) {
        return None;
    }
    Some(Built {
        maker: "Fujifilm",
        scale: Box::new(move |r| 1.0 + crate::math::points(&knots, r * r)),
        zoom: None,
    })
}

/// k1 r² + k2 r⁴ + k3 r⁶.
fn even(r: f64, k: [f64; 3]) -> f64 {
    let r2 = r * r;
    r2 * (k[0] + r2 * (k[1] + r2 * k[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the raw shows what belongs at `r` (of the half diagonal), as a
    /// share of `r`, with the zoom.
    fn drawn(b: &Built, r: f64) -> f64 {
        let z = b.zoom.unwrap_or(1.0);
        (b.scale)(r / z) / z
    }

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("amb-maker-lens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn entry(b: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32) {
        b.extend(tag.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(value.to_le_bytes());
    }

    fn header(magic: &[u8; 4]) -> Vec<u8> {
        let mut b = magic.to_vec();
        b.extend(8u32.to_le_bytes());
        b
    }

    /// The trial's GH5 raw: Lightroom takes the middle from 0.9965 and the
    /// corner from 0.9980 of the radius.
    #[test]
    fn panasonics_words_give_lightrooms_geometry() {
        let words: [i16; 16] = [
            23852, 18469, 230, 534, -343, -109, 199, -14079, 189, 168, 434, 117, 3240, 668, 4635,
            -4940,
        ];
        let file = |words: &[i16]| {
            let mut b = header(b"IIU\0");
            b.extend(1u16.to_le_bytes());
            entry(&mut b, PANASONIC_DISTORTION, 7, 32, 26);
            b.extend(0u32.to_le_bytes());
            b.extend(words.iter().flat_map(|w| w.to_le_bytes()));
            b
        };
        let path = write("a.RW2", &file(&words));
        let b = panasonic(&path).unwrap();
        assert!((drawn(&b, 0.01) - 0.9967).abs() < 2e-4);
        assert!((drawn(&b, 1.0) - 0.9978).abs() < 5e-4, "{}", drawn(&b, 1.0));
        // Off in the camera: nothing.
        let mut off = words;
        off[7] &= !0xf;
        let path = write("off.RW2", &file(&off));
        assert!(panasonic(&path).is_none());
    }

    /// The trial's E-M1 II raw.
    #[test]
    fn olympuss_numbers_give_lightrooms_geometry() {
        let k = [-0.007392614f32, 0.008197912, -0.0026901847, 0.9997932];
        // IFD0 at 8 -> Exif at 26 -> the note at 44: its IFD at 12, the
        // processing IFD at 30, the numbers at 48, from the note's start.
        let mut b = header(b"IIRS");
        b.extend(1u16.to_le_bytes());
        entry(&mut b, EXIF_IFD, 4, 1, 26);
        b.extend(0u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        entry(&mut b, MAKER_NOTE, 7, 64, 44);
        b.extend(0u32.to_le_bytes());
        b.extend(b"OLYMPUS\0II\x03\0");
        b.extend(1u16.to_le_bytes());
        entry(&mut b, OLYMPUS_PROCESSING, 13, 1, 30);
        b.extend(0u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        entry(&mut b, OLYMPUS_DISTORTION, 11, 4, 48);
        b.extend(0u32.to_le_bytes());
        b.extend(k.iter().flat_map(|v| v.to_le_bytes()));
        let b = olympus(&write("a.ORF", &b)).unwrap();
        assert!((drawn(&b, 0.0) - 0.9998).abs() < 1e-5);
        assert!((drawn(&b, 1.0) - 0.9979).abs() < 1e-4, "{}", drawn(&b, 1.0));
    }

    /// The trial's Z 6 raw: Lightroom takes the middle from 0.9396 and the
    /// corner from 0.9838 of the radius.
    #[test]
    fn nikons_record_gives_lightrooms_geometry() {
        let mut record = vec![0u8; 84];
        record[..4].copy_from_slice(b"0100");
        for (o, n) in [(20, 19897i32), (28, -12892), (36, 43528), (64, 67736)] {
            record[o..o + 4].copy_from_slice(&n.to_le_bytes());
            record[o + 4..o + 8].copy_from_slice(&(1i32 << 20).to_le_bytes());
        }
        // IFD0 at 8 -> a SubIFD at 26 -> NEFInfo at 44, its TIFF 10 further.
        let mut b = header(b"II*\0");
        b.extend(1u16.to_le_bytes());
        entry(&mut b, SUB_IFDS, 4, 1, 26);
        b.extend(0u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        entry(&mut b, NIKON_NEF_INFO, 7, 120, 44);
        b.extend(0u32.to_le_bytes());
        b.extend(b"Nikon\0\x01\x01\0\0");
        b.extend(header(b"II*\0"));
        b.extend(1u16.to_le_bytes());
        entry(&mut b, NIKON_DISTORTION, 7, 84, 26);
        b.extend(0u32.to_le_bytes());
        b.extend(record);
        let b = nikon(&write("a.NEF", &b)).unwrap();
        assert!((drawn(&b, 0.3) - 0.9427).abs() < 2e-3, "{}", drawn(&b, 0.3));
        assert!((drawn(&b, 0.7) - 0.9585).abs() < 2e-3, "{}", drawn(&b, 0.7));
        assert!((drawn(&b, 1.0) - 0.9838).abs() < 4e-3, "{}", drawn(&b, 1.0));
    }

    /// The trial's X-T3 raw: the picture is zoomed out by 1.5 %, to fill the
    /// frame, and the corner comes from 0.94 of the radius.
    #[test]
    fn fujis_table_gives_lightrooms_geometry() {
        let radii = [
            0.35352, 0.5, 0.61268, 0.70704, 0.79085, 0.8662, 0.93521, 1.0, 1.06056,
        ];
        let percent = [
            -0.46899, -1.19179, -2.00291, -2.89113, -3.87733, -4.99042, -6.24164, -7.56836,
            -8.89507,
        ];
        // The raw TIFF at 104: IFD0 at 8 -> the raw IFD at 26, its table at 44.
        let mut b = vec![0u8; 100];
        b.extend(104u32.to_be_bytes());
        b.extend(header(b"II*\0"));
        b.extend(1u16.to_le_bytes());
        entry(&mut b, FUJI_IFD, 13, 1, 26);
        b.extend(0u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        entry(&mut b, FUJI_DISTORTION, 10, 19, 44);
        b.extend(0u32.to_le_bytes());
        for v in [416.5556].into_iter().chain(radii).chain(percent) {
            b.extend(((v * 1e5) as i32).to_le_bytes());
            b.extend(100_000i32.to_le_bytes());
        }
        let path = write("a.RAF", &b);
        let b = fuji(&path).unwrap();
        assert!(((b.scale)(FUJI_RADIUS) - 0.92432).abs() < 1e-4);
        assert!(((b.scale)(0.5 * FUJI_RADIUS) - 0.98808).abs() < 1e-4);
        let at = crate::dng_opcodes::Placement {
            stage: (6384, 4182),
            origin: (72, 11),
        };
        let c = correction(&path, at, 6240, 4160).unwrap();
        assert!(c.zoom.is_none() && c.distortion.is_some());
        // Other files, and a cut-off one: nothing.
        assert!(correction(&write("a.TIF", b"II*\0"), at, 6240, 4160).is_none());
        assert!(correction(&write("cut.RAF", &[0; 102]), at, 6240, 4160).is_none());
    }
}
