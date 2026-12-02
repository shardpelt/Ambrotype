// SPDX-License-Identifier: GPL-3.0-or-later
//! A small EXIF writer: IFD0, the Exif IFD and the GPS IFD as a little-endian
//! TIFF structure (what JPEG APP1, PNG eXIf, WebP and AVIF carry).

use amb_engine::raw::{Gps, PhotoMetadata, Ratio};

/// Which metadata goes into an export (Lightroom's Export → Metadata choices).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataPolicy {
    /// Camera, lens, exposure, date, creator, copyright and location.
    All,
    /// Everything except GPS location.
    AllExceptLocation,
    /// Copyright and creator only.
    CopyrightOnly,
    /// No EXIF block at all.
    None,
}

impl MetadataPolicy {
    pub fn from_id(id: &str) -> Option<MetadataPolicy> {
        Some(match id.to_ascii_lowercase().as_str() {
            "all" => MetadataPolicy::All,
            "no-location" | "all-except-location" => MetadataPolicy::AllExceptLocation,
            "copyright" | "copyright-only" => MetadataPolicy::CopyrightOnly,
            "none" => MetadataPolicy::None,
            _ => return None,
        })
    }
}

const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;
const SRATIONAL: u16 = 10;
const BYTE: u16 = 1;

/// One field: its tag, TIFF type and count, and its value (little-endian).
pub(crate) struct Entry {
    pub tag: u16,
    pub kind: u16,
    pub count: u32,
    pub data: Vec<u8>,
}

/// The fields of an export's EXIF: the main directory (IFD0), the Exif
/// directory and the GPS directory (without the pointers between them).
pub(crate) struct Dirs {
    pub ifd0: Vec<Entry>,
    pub exif: Vec<Entry>,
    pub gps: Vec<Entry>,
}

/// A text field. Its bytes are UTF-8, as Lightroom and the DNG writer
/// (`dng.rs`) write them: keeping only ASCII turned "Müller" into "Mller"
/// and a name in Cyrillic into nothing, and with "Copyright only" this is
/// the one copy of the credit in the file.
fn ascii(tag: u16, s: &str) -> Entry {
    let mut data: Vec<u8> = s.bytes().filter(|&b| b != 0).collect();
    data.push(0);
    Entry {
        tag,
        kind: ASCII,
        count: data.len() as u32,
        data,
    }
}

fn short(tag: u16, v: u16) -> Entry {
    Entry {
        tag,
        kind: SHORT,
        count: 1,
        data: v.to_le_bytes().to_vec(),
    }
}

fn long(tag: u16, v: u32) -> Entry {
    Entry {
        tag,
        kind: LONG,
        count: 1,
        data: v.to_le_bytes().to_vec(),
    }
}

fn rationals(tag: u16, values: &[Ratio]) -> Entry {
    let data = values
        .iter()
        .flat_map(|(n, d)| n.to_le_bytes().into_iter().chain(d.to_le_bytes()))
        .collect();
    Entry {
        tag,
        kind: RATIONAL,
        count: values.len() as u32,
        data,
    }
}

/// Size of an IFD with its out-of-line values.
fn ifd_len(entries: &[Entry]) -> usize {
    let values: usize = entries
        .iter()
        .filter(|e| e.data.len() > 4)
        .map(|e| e.data.len().next_multiple_of(2))
        .sum();
    2 + 12 * entries.len() + 4 + values
}

/// Serialise one IFD that starts at `offset` in the TIFF stream.
fn write_ifd(out: &mut Vec<u8>, entries: &mut [Entry], offset: usize) {
    entries.sort_by_key(|e| e.tag);
    debug_assert_eq!(out.len(), offset);
    let mut value_at = offset + 2 + 12 * entries.len() + 4;
    let mut values = Vec::new();
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for e in entries.iter() {
        out.extend_from_slice(&e.tag.to_le_bytes());
        out.extend_from_slice(&e.kind.to_le_bytes());
        out.extend_from_slice(&e.count.to_le_bytes());
        if e.data.len() <= 4 {
            let mut inline = e.data.clone();
            inline.resize(4, 0);
            out.extend_from_slice(&inline);
        } else {
            out.extend_from_slice(&(value_at as u32).to_le_bytes());
            values.extend_from_slice(&e.data);
            if e.data.len() % 2 == 1 {
                values.push(0);
            }
            value_at += e.data.len().next_multiple_of(2);
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    out.extend_from_slice(&values);
}

/// The photo's rating and keywords, written with the full metadata policies:
/// EXIF Rating / RatingPercent and XPKeywords (read by Windows and many
/// photo apps; Lightroom reads them from the XMP sidecar instead).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub rating: Option<u8>,
    pub keywords: Vec<String>,
    /// Colour label ("Red", ...): XMP only (`xmp:Label`), as Lightroom exports it.
    pub label: Option<String>,
    /// Title (XMP `dc:title`) and caption (`dc:description`, EXIF
    /// ImageDescription), with the full policies.
    pub title: Option<String>,
    pub caption: Option<String>,
    /// Creator (`dc:creator`, EXIF Artist; several separated by "; ") and
    /// copyright (`dc:rights`, EXIF Copyright), with every policy but None;
    /// they replace the camera's own Artist and Copyright.
    pub creator: Option<String>,
    pub copyright: Option<String>,
    /// Where it was taken (latitude, longitude), when set in the sidecar:
    /// replaces the camera's GPS, with the full policy.
    pub place: Option<(f64, f64)>,
}

/// The most bytes of a caption in the EXIF: its block is one JPEG segment
/// of 65,533 bytes, and the rest of the block needs room.
const MAX_EXIF_CAPTION: usize = 60_000;

/// `tags` with the caption cut to [`MAX_EXIF_CAPTION`] bytes (on a
/// character), and a warning when it was.
pub(crate) fn capped_caption(tags: &Tags, warnings: &mut Vec<String>) -> Tags {
    let mut tags = tags.clone();
    if let Some(c) = tags.caption.as_mut().filter(|c| c.len() > MAX_EXIF_CAPTION) {
        let mut end = MAX_EXIF_CAPTION;
        while !c.is_char_boundary(end) {
            end -= 1;
        }
        c.truncate(end);
        warnings.push(format!(
            "caption cut to {MAX_EXIF_CAPTION} bytes in the file's EXIF"
        ));
    }
    tags
}

/// Signed degrees as EXIF GPS: the hemisphere and degrees, minutes, seconds.
fn gps_of((lat, lon): (f64, f64)) -> Gps {
    let dms = |v: f64| {
        let a = v.abs();
        let (d, m) = (a.trunc(), (a.fract() * 60.0).trunc());
        let s = ((a * 3600.0) - d * 3600.0 - m * 60.0).max(0.0);
        [
            (d as u32, 1),
            (m as u32, 1),
            ((s * 10000.0).round() as u32, 10000),
        ]
    };
    Gps {
        latitude: ((if lat < 0.0 { "S" } else { "N" }).into(), dms(lat)),
        longitude: ((if lon < 0.0 { "W" } else { "E" }).into(), dms(lon)),
        altitude: None,
    }
}

fn given(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// The EXIF TIFF block for an export (orientation is always 1: exports are
/// rotated upright). `None` when the policy writes no metadata.
pub fn build(meta: &PhotoMetadata, policy: MetadataPolicy) -> Option<Vec<u8>> {
    build_with_tags(meta, policy, &Tags::default())
}

/// The exported file's own facts, which strict EXIF readers expect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Output {
    pub width: u32,
    pub height: u32,
    /// The output colour space is sRGB (EXIF ColorSpace 1; otherwise
    /// "uncalibrated", with the ICC profile saying which).
    pub srgb: bool,
    /// A JPEG (YCbCr): adds the two tags EXIF requires for one.
    pub jpeg: bool,
}

/// Pixels per inch written as the file's resolution (Lightroom's export
/// default).
pub const RESOLUTION_PPI: u32 = 240;

/// [`build`], with the photo's rating and keywords.
pub fn build_with_tags(
    meta: &PhotoMetadata,
    policy: MetadataPolicy,
    tags: &Tags,
) -> Option<Vec<u8>> {
    build_export(meta, policy, tags, None)
}

/// [`build_with_tags`] for a file of `output`'s size and colour space: also
/// the resolution, pixel size, ColorSpace and the Exif and FlashPix
/// versions.
pub fn build_export(
    meta: &PhotoMetadata,
    policy: MetadataPolicy,
    tags: &Tags,
    output: Option<Output>,
) -> Option<Vec<u8>> {
    let Dirs {
        mut ifd0,
        mut exif,
        mut gps,
    } = export_dirs(meta, policy, tags, output)?;
    // Layout: header, IFD0, Exif IFD, GPS IFD. Pointer entries are 4 bytes inline.
    let pointers = usize::from(!exif.is_empty()) + usize::from(!gps.is_empty());
    let ifd0_len = ifd_len(&ifd0) + 12 * pointers;
    let exif_at = 8 + ifd0_len;
    let gps_at = exif_at + if exif.is_empty() { 0 } else { ifd_len(&exif) };
    if !exif.is_empty() {
        ifd0.push(long(0x8769, exif_at as u32));
    }
    if !gps.is_empty() {
        ifd0.push(long(0x8825, gps_at as u32));
    }
    let mut out = b"II*\0".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes());
    write_ifd(&mut out, &mut ifd0, 8);
    if !exif.is_empty() {
        write_ifd(&mut out, &mut exif, exif_at);
    }
    if !gps.is_empty() {
        write_ifd(&mut out, &mut gps, gps_at);
    }
    Some(out)
}

/// [`build_export`]'s fields, for a file that lays them out itself (TIFF).
pub(crate) fn export_dirs(
    meta: &PhotoMetadata,
    policy: MetadataPolicy,
    tags: &Tags,
    output: Option<Output>,
) -> Option<Dirs> {
    if policy == MetadataPolicy::None {
        return None;
    }
    let full = matches!(
        policy,
        MetadataPolicy::All | MetadataPolicy::AllExceptLocation
    );
    let mut ifd0 = vec![short(0x0112, 1), ascii(0x0131, "Ambrotype")];
    if let Some(a) = given(&tags.creator).or(meta.artist.as_deref()) {
        ifd0.push(ascii(0x013B, a));
    }
    if let Some(c) = given(&tags.copyright).or(meta.copyright.as_deref()) {
        ifd0.push(ascii(0x8298, c));
    }
    if let Some(d) = given(&tags.caption).filter(|_| {
        matches!(
            policy,
            MetadataPolicy::All | MetadataPolicy::AllExceptLocation
        )
    }) {
        ifd0.push(ascii(0x010E, d));
    }
    let mut exif = Vec::new();
    let mut gps = Vec::new();
    if let Some(o) = output {
        ifd0.push(rationals(0x011A, &[(RESOLUTION_PPI, 1)]));
        ifd0.push(rationals(0x011B, &[(RESOLUTION_PPI, 1)]));
        ifd0.push(short(0x0128, 2));
        if !full {
            exif.push(Entry {
                tag: 0x9000,
                kind: UNDEFINED,
                count: 4,
                data: b"0232".to_vec(),
            });
        }
        exif.push(Entry {
            tag: 0xA000,
            kind: UNDEFINED,
            count: 4,
            data: b"0100".to_vec(),
        });
        exif.push(short(0xA001, if o.srgb { 1 } else { 0xFFFF }));
        exif.push(long(0xA002, o.width));
        exif.push(long(0xA003, o.height));
        if o.jpeg {
            // YCbCr positioning "centred", components Y, Cb, Cr.
            ifd0.push(short(0x0213, 1));
            exif.push(Entry {
                tag: 0x9101,
                kind: UNDEFINED,
                count: 4,
                data: vec![1, 2, 3, 0],
            });
        }
    }
    if full {
        if let Some(r) = tags.rating.filter(|r| (1..=5).contains(r)) {
            ifd0.push(short(0x4746, u16::from(r)));
            ifd0.push(short(0x4749, [1, 25, 50, 75, 99][usize::from(r) - 1]));
        }
        if !tags.keywords.is_empty() {
            // XPKeywords: UTF-16LE, ";"-separated, NUL-terminated, as BYTEs.
            let text = tags.keywords.join(";");
            let data: Vec<u8> = text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            ifd0.push(Entry {
                tag: 0x9C9E,
                kind: BYTE,
                count: data.len() as u32,
                data,
            });
        }
        if !meta.make.is_empty() {
            ifd0.push(ascii(0x010F, &meta.make));
        }
        if !meta.model.is_empty() {
            ifd0.push(ascii(0x0110, &meta.model));
        }
        exif.push(Entry {
            tag: 0x9000,
            kind: UNDEFINED,
            count: 4,
            data: b"0232".to_vec(),
        });
        if let Some(t) = meta.exposure_time {
            exif.push(rationals(0x829A, &[t]));
        }
        if let Some(f) = meta.fnumber {
            exif.push(rationals(0x829D, &[f]));
        }
        if let Some(iso) = meta.iso {
            exif.push(short(0x8827, iso.min(65535) as u16));
        }
        if let Some(d) = &meta.date_time_original {
            exif.push(ascii(0x9003, d));
        }
        if let Some(o) = &meta.offset_time_original {
            exif.push(ascii(0x9011, o));
        }
        if let Some((n, d)) = meta.exposure_bias {
            exif.push(Entry {
                tag: 0x9204,
                kind: SRATIONAL,
                count: 1,
                data: n.to_le_bytes().into_iter().chain(d.to_le_bytes()).collect(),
            });
        }
        if let Some(f) = meta.focal_length {
            exif.push(rationals(0x920A, &[f]));
        }
        if let Some(m) = &meta.lens_make {
            exif.push(ascii(0xA433, m));
        }
        if let Some(m) = &meta.lens_model {
            exif.push(ascii(0xA434, m));
        }
        if policy == MetadataPolicy::All {
            let placed = tags.place.map(gps_of);
            if let Some(g) = placed.as_ref().or(meta.gps.as_ref()) {
                gps.push(Entry {
                    tag: 0x0000,
                    kind: BYTE,
                    count: 4,
                    data: vec![2, 3, 0, 0],
                });
                gps.push(ascii(0x0001, &g.latitude.0));
                gps.push(rationals(0x0002, &g.latitude.1));
                gps.push(ascii(0x0003, &g.longitude.0));
                gps.push(rationals(0x0004, &g.longitude.1));
                if let Some((r, alt)) = g.altitude {
                    gps.push(Entry {
                        tag: 0x0005,
                        kind: BYTE,
                        count: 1,
                        data: vec![r],
                    });
                    gps.push(rationals(0x0006, &[alt]));
                }
            }
        }
    }
    Some(Dirs { ifd0, exif, gps })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> PhotoMetadata {
        PhotoMetadata {
            make: "Nikon".into(),
            model: "D750".into(),
            lens_model: Some("SP 35mm f/1.8".into()),
            exposure_time: Some((1, 250)),
            fnumber: Some((18, 10)),
            focal_length: Some((350, 10)),
            iso: Some(400),
            date_time_original: Some("2026:10:05 12:00:00".into()),
            copyright: Some("© Someone".into()),
            orientation: 6,
            gps: Some(Gps {
                latitude: ("N".into(), [(52, 1), (22, 1), (0, 1)]),
                longitude: ("E".into(), [(4, 1), (54, 1), (0, 1)]),
                altitude: Some((0, (10, 1))),
            }),
            ..Default::default()
        }
    }

    /// Minimal reader: tag → (type, count, raw value bytes) for the IFD at `at`.
    fn read_ifd(t: &[u8], at: usize) -> Vec<(u16, u16, u32, Vec<u8>)> {
        let n = u16::from_le_bytes([t[at], t[at + 1]]) as usize;
        (0..n)
            .map(|i| {
                let e = at + 2 + 12 * i;
                let tag = u16::from_le_bytes([t[e], t[e + 1]]);
                let kind = u16::from_le_bytes([t[e + 2], t[e + 3]]);
                let count = u32::from_le_bytes(t[e + 4..e + 8].try_into().unwrap());
                let size = count as usize
                    * match kind {
                        1 | 2 | 7 => 1,
                        3 => 2,
                        4 => 4,
                        _ => 8,
                    };
                let data = if size <= 4 {
                    t[e + 8..e + 8 + size].to_vec()
                } else {
                    let off = u32::from_le_bytes(t[e + 8..e + 12].try_into().unwrap()) as usize;
                    t[off..off + size].to_vec()
                };
                (tag, kind, count, data)
            })
            .collect()
    }

    fn find(ifd: &[(u16, u16, u32, Vec<u8>)], tag: u16) -> Option<Vec<u8>> {
        ifd.iter().find(|e| e.0 == tag).map(|e| e.3.clone())
    }

    #[test]
    fn a_place_from_the_sidecar_replaces_the_cameras() {
        let g = gps_of((-33.8568, 151.2153));
        assert_eq!(g.latitude.0, "S");
        assert_eq!(g.longitude.1[0], (151, 1));
        let back = |dms: [(u32, u32); 3]| {
            dms.iter()
                .zip([1.0, 60.0, 3600.0])
                .map(|((n, d), k)| *n as f64 / *d as f64 / k)
                .sum::<f64>()
        };
        assert!((back(g.latitude.1) - 33.8568).abs() < 1e-6);
        assert!((back(g.longitude.1) - 151.2153).abs() < 1e-6);
        let tags = Tags {
            place: Some((-33.8568, 151.2153)),
            ..Default::default()
        };
        let with = build_with_tags(&meta(), MetadataPolicy::All, &tags).unwrap();
        let without = build_with_tags(&meta(), MetadataPolicy::All, &Tags::default()).unwrap();
        assert_ne!(with, without);
        assert!(with.windows(2).any(|w| w == b"S\0"));
    }

    #[test]
    fn rating_and_keywords() {
        let tags = Tags {
            rating: Some(4),
            keywords: vec!["sea".into(), "zon".into()],
            caption: Some("Low tide".into()),
            creator: Some("Ann".into()),
            ..Default::default()
        };
        let t = build_with_tags(&meta(), MetadataPolicy::AllExceptLocation, &tags).unwrap();
        // The creator replaces the camera's artist; the caption is ImageDescription.
        assert_eq!(find(&read_ifd(&t, 8), 0x013B).unwrap(), b"Ann\0");
        assert_eq!(find(&read_ifd(&t, 8), 0x010E).unwrap(), b"Low tide\0");
        let ifd0 = read_ifd(&t, 8);
        assert!(ifd0.windows(2).all(|w| w[0].0 < w[1].0), "tags sorted");
        assert_eq!(find(&ifd0, 0x4746).unwrap(), 4u16.to_le_bytes());
        assert_eq!(find(&ifd0, 0x4749).unwrap(), 75u16.to_le_bytes());
        let kw = find(&ifd0, 0x9C9E).unwrap();
        let units: Vec<u16> = kw
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(
            String::from_utf16(&units[..units.len() - 1]).unwrap(),
            "sea;zon"
        );
        // "Copyright only" leaves them out, but keeps the creator.
        let t = build_with_tags(&meta(), MetadataPolicy::CopyrightOnly, &tags).unwrap();
        assert!(find(&read_ifd(&t, 8), 0x4746).is_none());
        assert!(find(&read_ifd(&t, 8), 0x010E).is_none());
        assert_eq!(find(&read_ifd(&t, 8), 0x013B).unwrap(), b"Ann\0");
    }

    #[test]
    fn writes_a_readable_exif_block() {
        let t = build(&meta(), MetadataPolicy::All).unwrap();
        assert_eq!(&t[..4], b"II*\0");
        let ifd0 = read_ifd(&t, 8);
        assert!(ifd0.windows(2).all(|w| w[0].0 < w[1].0), "tags sorted");
        assert_eq!(find(&ifd0, 0x010F).unwrap(), b"Nikon\0");
        assert_eq!(find(&ifd0, 0x0112).unwrap(), 1u16.to_le_bytes());
        // Text is written as UTF-8, © included.
        assert_eq!(find(&ifd0, 0x8298).unwrap(), "© Someone\0".as_bytes());
        let exif_at = u32::from_le_bytes(find(&ifd0, 0x8769).unwrap().try_into().unwrap());
        let exif = read_ifd(&t, exif_at as usize);
        let et = find(&exif, 0x829A).unwrap();
        assert_eq!(et, [1u32.to_le_bytes(), 250u32.to_le_bytes()].concat());
        assert_eq!(find(&exif, 0x8827).unwrap(), 400u16.to_le_bytes());
        assert_eq!(find(&exif, 0xA434).unwrap(), b"SP 35mm f/1.8\0");
        let gps_at = u32::from_le_bytes(find(&ifd0, 0x8825).unwrap().try_into().unwrap());
        let gps = read_ifd(&t, gps_at as usize);
        assert_eq!(find(&gps, 0x0001).unwrap(), b"N\0");
        assert_eq!(find(&gps, 0x0002).unwrap().len(), 24);
    }

    #[test]
    fn exports_carry_their_size_resolution_and_colour_space() {
        let out = Output {
            width: 1200,
            height: 800,
            srgb: false,
            jpeg: true,
        };
        for policy in [MetadataPolicy::All, MetadataPolicy::CopyrightOnly] {
            let t = build_export(&meta(), policy, &Tags::default(), Some(out)).unwrap();
            let ifd0 = read_ifd(&t, 8);
            assert!(ifd0.windows(2).all(|w| w[0].0 < w[1].0), "tags sorted");
            let ppi = [RESOLUTION_PPI.to_le_bytes(), 1u32.to_le_bytes()].concat();
            assert_eq!(find(&ifd0, 0x011A).unwrap(), ppi);
            assert_eq!(find(&ifd0, 0x0128).unwrap(), 2u16.to_le_bytes());
            let exif_at = u32::from_le_bytes(find(&ifd0, 0x8769).unwrap().try_into().unwrap());
            let exif = read_ifd(&t, exif_at as usize);
            assert!(exif.windows(2).all(|w| w[0].0 < w[1].0), "tags sorted");
            assert_eq!(find(&exif, 0x9000).unwrap(), b"0232");
            assert_eq!(find(&exif, 0xA000).unwrap(), b"0100");
            assert_eq!(find(&exif, 0xA001).unwrap(), 0xFFFFu16.to_le_bytes());
            assert_eq!(find(&exif, 0xA002).unwrap(), 1200u32.to_le_bytes());
            assert_eq!(find(&exif, 0xA003).unwrap(), 800u32.to_le_bytes());
            assert_eq!(find(&exif, 0x9101).unwrap(), [1, 2, 3, 0]);
        }
    }

    #[test]
    fn names_outside_ascii_keep_every_letter() {
        for name in ["José Müller", "Анна Петрова", "王小明"] {
            let tags = Tags {
                creator: Some(name.into()),
                copyright: Some(format!("© {name}")),
                ..Default::default()
            };
            let t = build_with_tags(&meta(), MetadataPolicy::CopyrightOnly, &tags).unwrap();
            let ifd0 = read_ifd(&t, 8);
            assert_eq!(find(&ifd0, 0x013B).unwrap(), format!("{name}\0").as_bytes());
            assert_eq!(
                find(&ifd0, 0x8298).unwrap(),
                format!("© {name}\0").as_bytes()
            );
        }
    }

    #[test]
    fn policies_limit_what_is_written() {
        let no_loc = build(&meta(), MetadataPolicy::AllExceptLocation).unwrap();
        assert!(find(&read_ifd(&no_loc, 8), 0x8825).is_none());
        let copyright = build(&meta(), MetadataPolicy::CopyrightOnly).unwrap();
        let ifd0 = read_ifd(&copyright, 8);
        assert!(find(&ifd0, 0x8298).is_some());
        assert!(find(&ifd0, 0x010F).is_none() && find(&ifd0, 0x8769).is_none());
        assert!(build(&meta(), MetadataPolicy::None).is_none());
    }

    #[test]
    fn a_long_caption_is_cut_on_a_character_and_said() {
        let tags = Tags {
            caption: Some("é".repeat(40_000)),
            ..Default::default()
        };
        let mut warnings = Vec::new();
        let cut = capped_caption(&tags, &mut warnings);
        let c = cut.caption.unwrap();
        assert!(c.len() <= MAX_EXIF_CAPTION && c.chars().all(|ch| ch == 'é'));
        assert_eq!(warnings.len(), 1);
        let mut none = Vec::new();
        capped_caption(&Tags::default(), &mut none);
        assert!(none.is_empty());
    }
}
