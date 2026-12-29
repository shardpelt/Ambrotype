// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightroom / Camera Raw preset and sidecar reader.
//!
//! Parses `.xmp` presets, XMP sidecars and legacy `.lrtemplate` presets into one
//! lossless model: a sparse map of Camera Raw setting names (the `crs:` local
//! names, e.g. `Exposure2012`) to [`Value`]s. Absent keys mean "not touched by
//! this preset", which is different from "set to the default".

pub mod ai_free;
pub mod amount;
pub mod color_grading;
pub mod curve;
mod embedded;
pub mod files;
pub mod finder_tags;
pub mod limits;
pub mod linked;
pub mod looks;
pub mod lrtemplate;
pub mod masks;
pub mod process;
pub mod red_eye;
pub mod registry;
pub mod report;
pub mod retouch;
pub mod stocks;
pub mod value;
pub mod white_balance;
pub mod xml;
pub mod xmp;
pub mod xmp_writer;

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

pub use embedded::read_embedded_xmp;
pub use value::{Value, curve_points};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("XML error: {0}")]
    Xml(String),
    #[error("not an XMP packet (no rdf:Description found)")]
    NotXmp,
    #[error("lrtemplate parse error at line {line}: {msg}")]
    Lua { line: usize, msg: String },
    #[error("lrtemplate has no value.settings table")]
    NoSettings,
    #[error("file is not valid UTF-8 text")]
    NotText,
    #[error("unrecognised file format")]
    UnknownFormat,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceFormat {
    /// XMP develop preset (`crs:PresetType` or preset header fields present).
    XmpPreset,
    /// XMP without preset header fields: a sidecar or embedded develop settings.
    XmpSidecar,
    /// Legacy Lua-table `.lrtemplate`.
    Lrtemplate,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub format: SourceFormat,
    /// Camera Raw settings keyed by `crs:` local name, in sorted order.
    pub settings: BTreeMap<String, Value>,
}

/// Header fields that identify an XMP file as a preset rather than a sidecar.
const PRESET_MARKERS: &[&str] = &["PresetType", "SupportsAmount", "Group", "Cluster"];

impl Preset {
    /// Parse text, detecting the format from its content.
    pub fn parse(text: &str) -> Result<Preset, Error> {
        let trimmed = text.trim_start_matches('\u{feff}').trim_start();
        if trimmed.starts_with('<') {
            Self::parse_xmp(text)
        } else if trimmed.starts_with("s =")
            || trimmed.starts_with("s=")
            || trimmed.starts_with("return")
            || trimmed.starts_with('{')
            || trimmed.starts_with("--")
        {
            Self::parse_lrtemplate(text)
        } else {
            Err(Error::UnknownFormat)
        }
    }

    pub fn parse_xmp(text: &str) -> Result<Preset, Error> {
        let mut settings = xmp::parse_crs(text)?;
        color_grading::rename_old(&mut settings);
        let is_preset = PRESET_MARKERS.iter().any(|k| settings.contains_key(*k));
        Ok(Preset {
            format: if is_preset {
                SourceFormat::XmpPreset
            } else {
                SourceFormat::XmpSidecar
            },
            settings,
        })
    }

    pub fn parse_lrtemplate(text: &str) -> Result<Preset, Error> {
        let top = lrtemplate::parse(text)?;
        let top = top.as_struct().ok_or(Error::NoSettings)?;
        let value = top
            .get("value")
            .and_then(Value::as_struct)
            .ok_or(Error::NoSettings)?;
        let mut settings = value
            .get("settings")
            .and_then(Value::as_struct)
            .cloned()
            .ok_or(Error::NoSettings)?;
        // Carry the header into the same keys an XMP preset uses.
        let title = top.get("title").or_else(|| top.get("internalName"));
        if let (Some(title), false) = (title, settings.contains_key("Name")) {
            settings.insert("Name".into(), title.clone());
        }
        let uuid = value.get("uuid").or_else(|| top.get("id"));
        if let (Some(uuid), false) = (uuid, settings.contains_key("UUID")) {
            settings.insert("UUID".into(), uuid.clone());
        }
        color_grading::rename_old(&mut settings);
        Ok(Preset {
            format: SourceFormat::Lrtemplate,
            settings,
        })
    }

    /// Read and parse a file. XMP packets embedded in other files (DNG, JPEG)
    /// are located by their `<x:xmpmeta` marker.
    pub fn from_path(path: &Path) -> Result<Preset, Error> {
        // A sidecar a Lightroom catalogue opened in place knows better.
        let sidecar = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xmp"));
        // The linked text reads the file with no cap, so only a sidecar the
        // catalogue knows may take this way.
        if let Some(text) = sidecar
            .then(|| linked::get(path))
            .flatten()
            .and_then(|_| linked::text(path))
        {
            return Self::parse(&text);
        }
        let text_preset = path.extension().is_some_and(|e| {
            ["xmp", "lrtemplate"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        });
        // A `.xmp` may be a photo's own sidecar, with every brush stroke.
        let cap = if sidecar {
            limits::MAX_PACKET_BYTES
        } else if text_preset {
            limits::MAX_PRESET_BYTES
        } else {
            limits::MAX_EMBEDDED_BYTES
        };
        // A big photo is searched in chunks for its packet, never read whole.
        if !text_preset && std::fs::metadata(path)?.len() > limits::MAX_PRESET_BYTES {
            return match read_embedded_xmp(path)? {
                Some(packet) => Self::parse_xmp(&packet),
                None => Err(Error::NotText),
            };
        }
        let bytes = files::read_limited(path, cap)?;
        if let Ok(text) = std::str::from_utf8(&bytes) {
            return Self::parse(text);
        }
        if let Some(packet) = find_embedded_xmp(&bytes) {
            return Self::parse_xmp(packet);
        }
        Err(Error::NotText)
    }

    /// Serialise the settings as an XMP packet (usable as a sidecar or preset).
    pub fn to_xmp(&self) -> String {
        xmp_writer::write_packet(&self.settings, is_signed_tag)
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.settings.get(name)
    }

    pub fn name(&self) -> Option<&str> {
        self.get("Name").and_then(Value::display_text)
    }

    pub fn group(&self) -> Option<&str> {
        self.get("Group").and_then(Value::display_text)
    }

    pub fn uuid(&self) -> Option<&str> {
        self.get("UUID").and_then(Value::as_str)
    }

    pub fn process_version(&self) -> Option<&str> {
        self.get("ProcessVersion").and_then(Value::as_str)
    }

    /// Whether the preset declares support for the Amount slider. Adobe only
    /// shows the slider when `SupportsAmount` is true.
    pub fn supports_amount(&self) -> bool {
        self.get("SupportsAmount")
            .or_else(|| self.get("SupportsAmount2"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Whether the settings are already in the file's pixels
    /// (`crs:AlreadyApplied`): Lightroom marks the settings it puts in a
    /// JPEG or TIFF it exports that way (measured in the trial; a DNG it
    /// wrote says `False`). They say how the picture was made, so they still
    /// read as a preset; they are not an edit of that file.
    pub fn already_applied(&self) -> bool {
        self.get("AlreadyApplied")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// Whether a tag's range includes negative values (Camera Raw writes `+` on those).
pub fn is_signed_tag(name: &str) -> bool {
    registry::Registry::builtin()
        .lookup(name)
        .and_then(|i| i.min)
        .is_some_and(|min| min < 0.0)
}

/// Locate an XMP packet inside binary data (e.g. a DNG "preset" file sold for
/// Lightroom mobile, or a JPEG with embedded develop settings). A TIFF or
/// DNG says where its packet is, and one whose metadata was written again
/// can still hold the older packet earlier in the file: the named one is
/// the file's edit.
pub fn find_embedded_xmp(bytes: &[u8]) -> Option<&str> {
    tiff_xmp(bytes)
        .and_then(first_packet)
        .or_else(|| first_packet(bytes))
}

/// The first XMP packet in `bytes`, by its `<x:xmpmeta` marker.
fn first_packet(bytes: &[u8]) -> Option<&str> {
    let start = bytes
        .windows(embedded::START.len())
        .position(|w| w == embedded::START)?;
    let len = bytes[start..]
        .windows(embedded::END.len())
        .position(|w| w == embedded::END)?
        + embedded::END.len();
    std::str::from_utf8(&bytes[start..start + len]).ok()
}

/// The bytes a TIFF's first directory names as its XMP packet (tag 700, as
/// bytes). `None` for another kind of file, a TIFF without the tag, or
/// offsets that leave the file.
fn tiff_xmp(bytes: &[u8]) -> Option<&[u8]> {
    const XMP_TAG: u16 = 700;
    /// TIFF's BYTE and UNDEFINED types: a count of them is a count of bytes.
    const BYTE_TYPES: [u16; 2] = [1, 7];
    /// One directory entry: tag, type, count, value or offset.
    const ENTRY_BYTES: usize = 12;
    let little = match bytes.get(..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let b: [u8; 2] = bytes.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| {
        let b: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        let v = if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        };
        usize::try_from(v).ok()
    };
    let directory = u32_at(4)?;
    // At most 65,535 entries, each read checked against the file's length.
    for i in 0..usize::from(u16_at(directory)?) {
        let entry = directory.checked_add(2 + ENTRY_BYTES * i)?;
        if u16_at(entry)? == XMP_TAG {
            if !BYTE_TYPES.contains(&u16_at(entry + 2)?) {
                return None;
            }
            let (len, at) = (u32_at(entry + 4)?, u32_at(entry + 8)?);
            return bytes.get(at..at.checked_add(len)?);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn from_path_refuses_a_huge_or_non_file_preset() {
        let d = std::env::temp_dir().join(format!("amb-preset-big-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // Valid presets but for their size.
        let xmp = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="12"/></rdf:RDF>"#;
        let lua = "s = { value = { settings = { Vibrance = 12 } } }";
        for (name, text, cap) in [
            ("big.xmp", xmp, limits::MAX_PACKET_BYTES),
            ("big.lrtemplate", lua, limits::MAX_PRESET_BYTES),
        ] {
            let big = d.join(name);
            let padding = " ".repeat(cap as usize);
            std::fs::write(&big, format!("{text}{padding}")).unwrap();
            let e = Preset::from_path(&big).unwrap_err().to_string();
            assert!(e.contains("larger than"), "{name}: {e}");
            let _ = std::fs::remove_file(&big);
        }
        assert!(Preset::from_path(&d).is_err());
    }

    #[test]
    fn a_sidecar_past_a_presets_size_is_read() {
        let d = std::env::temp_dir().join(format!("amb-sidecar-big-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("photo.XMP");
        let padding = " ".repeat(limits::MAX_PRESET_BYTES as usize);
        let text = format!(
            r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="12"/>{padding}</rdf:RDF>"#
        );
        std::fs::write(&path, text).unwrap();
        let p = Preset::from_path(&path).unwrap();
        assert_eq!(p.get("Vibrance").unwrap().as_f64(), Some(12.0));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A named pipe as a preset (audit Z1-2): refused at once, never opened.
    /// Reading it whole first waited for a writer forever (and `/dev/zero`
    /// grew memory without end).
    #[cfg(unix)]
    #[test]
    fn from_path_does_not_read_a_pipe_first() {
        let d = std::env::temp_dir().join(format!("amb-preset-pipe-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fifo = d.join("look.cube");
        let _ = std::fs::remove_file(&fifo);
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Preset::from_path(&fifo).is_err());
        });
        let refused = rx.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(
            refused,
            Ok(true),
            "a pipe as a preset should be refused at once"
        );
    }

    use super::*;

    #[test]
    fn detects_formats() {
        let xmp = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
 xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
 <rdf:Description crs:PresetType="Normal" crs:SupportsAmount="True" crs:Exposure2012="0.5"/></rdf:RDF>"#;
        let p = Preset::parse(xmp).unwrap();
        assert_eq!(p.format, SourceFormat::XmpPreset);
        assert!(p.supports_amount());

        let sidecar = xmp.replace(r#"crs:PresetType="Normal" crs:SupportsAmount="True" "#, "");
        assert_eq!(
            Preset::parse(&sidecar).unwrap().format,
            SourceFormat::XmpSidecar
        );

        let lua =
            r#"s = { title = "T", value = { settings = { Exposure2012 = 0.5 }, uuid = "U" } }"#;
        let p = Preset::parse(lua).unwrap();
        assert_eq!(p.format, SourceFormat::Lrtemplate);
        assert_eq!(p.name(), Some("T"));
        assert_eq!(p.uuid(), Some("U"));
    }

    #[test]
    fn settings_already_in_the_pixels_say_so() {
        // Lightroom's attribute form, the element form other writers use,
        // and the two ways to say no.
        let packet = |inner: &str| {
            format!(
                r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">{inner}</rdf:RDF></x:xmpmeta>"#
            )
        };
        let applied = |inner: &str| Preset::parse_xmp(&packet(inner)).unwrap().already_applied();
        assert!(applied(
            r#"<rdf:Description crs:Contrast2012="+100" crs:AlreadyApplied="True"/>"#
        ));
        assert!(applied(
            "<rdf:Description><crs:AlreadyApplied>True</crs:AlreadyApplied></rdf:Description>"
        ));
        assert!(!applied(
            r#"<rdf:Description crs:Contrast2012="+100" crs:AlreadyApplied="False"/>"#
        ));
        assert!(!applied(r#"<rdf:Description crs:Contrast2012="+100"/>"#));
    }

    #[test]
    fn finds_embedded_packet() {
        let mut bytes = vec![0xffu8, 0xd8, 0x00];
        bytes.extend_from_slice(br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="12"/></rdf:RDF></x:xmpmeta>"#);
        bytes.extend_from_slice(&[0x00, 0xff]);
        let packet = find_embedded_xmp(&bytes).unwrap();
        let p = Preset::parse_xmp(packet).unwrap();
        assert_eq!(p.get("Vibrance").unwrap().as_f64(), Some(12.0));
    }

    #[test]
    fn a_tiffs_named_packet_wins_over_an_older_one() {
        // A DNG whose metadata was written again (the Lightroom trial's
        // `kU1swap`): the old packet is still in the file, before the one
        // its directory names.
        let packet = |vibrance: u8| {
            format!(
                r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="{vibrance}"/></rdf:RDF></x:xmpmeta>"#
            )
        };
        let (old, new) = (packet(12), packet(34));
        let vibrance = |bytes: &[u8]| {
            let p = Preset::parse_xmp(find_embedded_xmp(bytes).unwrap()).unwrap();
            p.get("Vibrance").unwrap().as_f64()
        };
        for little in [true, false] {
            let u16_of = |v: u16| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            let u32_of = |v: u32| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            // Header, the old packet, the new one, then the directory.
            let mut bytes = if little {
                b"II*\0".to_vec()
            } else {
                b"MM\0*".to_vec()
            };
            let new_at = 8 + old.len();
            let directory = new_at + new.len();
            bytes.extend(u32_of(directory as u32));
            bytes.extend(old.bytes());
            bytes.extend(new.bytes());
            // Two entries: ImageWidth (256, a LONG), then the XMP (700, BYTEs).
            bytes.extend(u16_of(2));
            for (tag, kind, count, value) in
                [(256, 4, 1, 16), (700, 1, new.len() as u32, new_at as u32)]
            {
                bytes.extend(u16_of(tag));
                bytes.extend(u16_of(kind));
                bytes.extend(u32_of(count));
                bytes.extend(u32_of(value));
            }
            bytes.extend(u32_of(0));
            assert_eq!(vibrance(&bytes), Some(34.0), "little endian: {little}");
            // A packet named outside the file: the first one found, as before.
            let offset = bytes.len() - 8;
            bytes[offset..offset + 4].copy_from_slice(&u32_of(u32::MAX - 4));
            assert_eq!(vibrance(&bytes), Some(12.0), "little endian: {little}");
        }
    }

    /// A temp file named for this process, holding `bytes`.
    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("amb-embedded-{name}-{}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="7"/></rdf:RDF></x:xmpmeta>"#;

    #[test]
    fn read_embedded_xmp_matches_find_embedded_xmp() {
        let mut jpeg = vec![0xffu8, 0xd8, 0x00];
        jpeg.extend_from_slice(PACKET.as_bytes());
        jpeg.extend_from_slice(&[0x00, 0xff]);
        let p = temp_file("jpeg", &jpeg);
        let got = read_embedded_xmp(&p).unwrap();
        assert_eq!(got.as_deref(), find_embedded_xmp(&jpeg));
        assert_eq!(got.as_deref(), Some(PACKET));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_packet_across_a_chunk_boundary_is_found() {
        let mut bytes = vec![b'.'; 1 << 20];
        bytes.truncate((1 << 20) - 3);
        bytes.extend_from_slice(PACKET.as_bytes());
        let p = temp_file("boundary", &bytes);
        assert_eq!(read_embedded_xmp(&p).unwrap().as_deref(), Some(PACKET));
        let _ = std::fs::remove_file(&p);
    }

    /// A TIFF of over 3 MB: its header, a preview's `old` packet, filler past
    /// a chunk, the directory and at the end the `named` packet.
    fn tiff(old: &str, named: &str) -> Vec<u8> {
        let mut bytes = b"II*\0".to_vec();
        let directory = 8 + old.len() + (3 << 20);
        let named_at = directory + 2 + 12 + 4;
        bytes.extend((directory as u32).to_le_bytes());
        bytes.extend(old.bytes());
        bytes.resize(directory, b'.');
        bytes.extend(1u16.to_le_bytes());
        for v in [700u16, 1] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend((named.len() as u32).to_le_bytes());
        bytes.extend((named_at as u32).to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(named.bytes());
        bytes
    }

    #[test]
    fn a_named_packet_over_the_cap_is_an_error_not_an_older_one() {
        let named = format!(
            "<x:xmpmeta>{}</x:xmpmeta>",
            " ".repeat(limits::MAX_PACKET_BYTES as usize)
        );
        let p = temp_file("named-big", &tiff(PACKET, &named));
        assert!(read_embedded_xmp(&p).is_err());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_tiffs_tag_wins_in_a_big_file() {
        let (old, new) = (PACKET.replace("7", "1"), PACKET.replace("7", "2"));
        let bytes = tiff(&old, &new);
        let p = temp_file("tiff", &bytes);
        let got = read_embedded_xmp(&p).unwrap();
        assert_eq!(got.as_deref(), Some(new.as_str()));
        assert_eq!(got.as_deref(), find_embedded_xmp(&bytes));
        // However big the file is: only the directory and the packet are read.
        let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        f.set_len(limits::MAX_EMBEDDED_BYTES + 1).unwrap();
        assert_eq!(read_embedded_xmp(&p).unwrap(), got);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn an_open_packet_is_none_and_a_too_big_one_an_error() {
        let p = temp_file("open", &PACKET.as_bytes()[..PACKET.len() - 4]);
        assert_eq!(read_embedded_xmp(&p).unwrap(), None);
        let mut big = b"<x:xmpmeta>".to_vec();
        big.resize(limits::MAX_PACKET_BYTES as usize + 100, b' ');
        big.extend_from_slice(b"</x:xmpmeta>");
        std::fs::write(&p, &big).unwrap();
        assert!(read_embedded_xmp(&p).is_err());
        // An edit with many brush strokes, past a preset's size, is kept.
        big.clear();
        big.extend_from_slice(b"<x:xmpmeta>");
        big.resize(limits::MAX_PRESET_BYTES as usize + 100, b' ');
        big.extend_from_slice(b"</x:xmpmeta>");
        std::fs::write(&p, &big).unwrap();
        let got = read_embedded_xmp(&p).unwrap();
        assert!(got.is_some() && got.as_deref() == find_embedded_xmp(&big));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_file_over_the_cap_is_refused_and_a_big_photo_reads() {
        let p = temp_file("sparse", b"");
        let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        f.set_len(limits::MAX_EMBEDDED_BYTES + 1).unwrap();
        assert!(read_embedded_xmp(&p).is_err());
        assert!(Preset::from_path(&p).is_err());
        let _ = std::fs::remove_file(&p);
        // Over the preset size, so `from_path` takes the chunked way.
        let mut big = vec![b'.'; limits::MAX_PRESET_BYTES as usize + 10];
        big.extend_from_slice(PACKET.as_bytes());
        let p = temp_file("bigjpg", &big);
        let preset = Preset::from_path(&p).unwrap();
        assert_eq!(preset.get("Vibrance").unwrap().as_f64(), Some(7.0));
        let _ = std::fs::remove_file(&p);
    }
}
