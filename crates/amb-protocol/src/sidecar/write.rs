// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a sidecar: merging an edit and the photo's info into what is there, keeping what we don't know.

use super::{
    DC_NS, DC_TEXTS, EXIF_NS, Flag, LIBRARY_NS, LR_NS, PhotoInfo, XMP_NS, normal_path, parse_place,
    xmp_coordinate,
};
use crate::Error;

pub(super) mod names;
use amb_presets::Value;
use amb_presets::xmp::{AMB_NS, CRS_NS, RDF_NS};
use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use std::collections::BTreeMap;
use std::path::Path;

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The namespace URI and local name of a raw `prefix:local` name.
fn resolve<'a>(
    name: &'a str,
    namespaces: &'a BTreeMap<String, String>,
) -> (Option<&'a str>, &'a str) {
    match name.split_once(':') {
        Some((prefix, local)) => (namespaces.get(prefix).map(String::as_str), local),
        None => (None, name),
    }
}

/// The qualified name of a verbatim element's start tag.
fn element_name(xml: &str) -> &str {
    let rest = xml.trim_start().trim_start_matches('<');
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    &rest[..end]
}

/// The namespace URI and local name of a verbatim element: its prefix is
/// looked up in the Description's declarations, then on the element itself.
fn element_ns(xml: &str, namespaces: &BTreeMap<String, String>) -> (Option<String>, String) {
    let name = element_name(xml);
    let (uri, local) = resolve(name, namespaces);
    if uri.is_some() {
        return (uri.map(str::to_string), local.to_string());
    }
    let prefix = name.split_once(':').map_or("", |(p, _)| p);
    let decl = format!("xmlns:{prefix}=\"");
    let inline = xml.find(&decl).and_then(|i| {
        let rest = &xml[i + decl.len()..];
        rest.find('"').map(|j| rest[..j].to_string())
    });
    (inline, local.to_string())
}

/// The `rdf:li` texts of a verbatim element.
fn list_items(xml: &str) -> Vec<String> {
    let mut reader = NsReader::from_str(xml);
    let mut out = Vec::new();
    let mut in_li = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"li" => in_li = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == b"li" => in_li = false,
            Ok(Event::Text(t)) if in_li => {
                out.push(t.unescape().map(|v| v.to_string()).unwrap_or_default())
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Replace the rating and keywords in the collected metadata with `info`.
fn apply_info(foreign: &mut Foreign, info: &PhotoInfo) {
    let info = info.cleaned();
    let ns = foreign.namespaces.clone();
    foreign.attributes.retain(|(name, _)| {
        !matches!(
            resolve(name, &ns),
            (Some(XMP_NS), "Rating" | "Label") | (Some(LIBRARY_NS), "Flag")
        )
    });
    let kept: std::collections::HashSet<String> =
        info.keywords.iter().map(|k| k.to_lowercase()).collect();
    let mut elements = Vec::new();
    let mut old_paths: Vec<String> = Vec::new();
    let mut hier_name: Option<String> = None;
    for e in std::mem::take(&mut foreign.elements) {
        let (uri, local) = element_ns(&e, &ns);
        match (uri.as_deref(), local.as_str()) {
            (Some(XMP_NS), "Rating" | "Label")
            | (Some(DC_NS), "subject")
            | (Some(LIBRARY_NS), "Flag") => {}
            (Some(LR_NS), "hierarchicalSubject") => {
                old_paths = list_items(&e);
                hier_name = Some(element_name(&e).to_string());
            }
            _ => elements.push(e),
        }
    }
    foreign.elements = elements;
    write_paths(foreign, &info, &kept, old_paths, hier_name);
    if let Some(r) = info.rating {
        let p = prefix_for(foreign, XMP_NS, "xmp");
        foreign
            .attributes
            .push((format!("{p}:Rating"), r.to_string()));
    } else if info.flag == Some(Flag::Reject) {
        let p = prefix_for(foreign, XMP_NS, "xmp");
        foreign
            .attributes
            .push((format!("{p}:Rating"), "-1".into()));
    }
    if let Some(flag) = info.flag {
        let p = prefix_for(foreign, LIBRARY_NS, "amblib");
        foreign
            .attributes
            .push((format!("{p}:Flag"), flag.name().into()));
    }
    if let Some(stack) = &info.stack {
        let ns = foreign.namespaces.clone();
        foreign.attributes.retain(|(name, _)| {
            !matches!(resolve(name, &ns), (Some(LIBRARY_NS), "Stack" | "StackTop"))
        });
        let id = stack.id.trim();
        if !id.is_empty() {
            let p = prefix_for(foreign, LIBRARY_NS, "amblib");
            foreign
                .attributes
                .push((format!("{p}:Stack"), id.to_string()));
            if stack.top {
                foreign
                    .attributes
                    .push((format!("{p}:StackTop"), "true".into()));
            }
        }
    }
    if let Some(gps) = &info.gps {
        let ns = foreign.namespaces.clone();
        let is_gps = |l: &str| matches!(l, "GPSLatitude" | "GPSLongitude");
        foreign
            .attributes
            .retain(|(name, _)| !matches!(resolve(name, &ns), (Some(EXIF_NS), l) if is_gps(l)));
        foreign.elements.retain(|e| {
            let (uri, l) = element_ns(e, &ns);
            !(uri.as_deref() == Some(EXIF_NS) && is_gps(&l))
        });
        if let Some((lat, lon)) = parse_place(gps) {
            let p = prefix_for(foreign, EXIF_NS, "exif");
            foreign
                .attributes
                .push((format!("{p}:GPSLatitude"), xmp_coordinate(lat, 'N', 'S')));
            foreign
                .attributes
                .push((format!("{p}:GPSLongitude"), xmp_coordinate(lon, 'E', 'W')));
        }
    }
    if let Some(o) = info.orientation {
        let tiff = amb_presets::xmp::TIFF_NS;
        let ns = foreign.namespaces.clone();
        foreign
            .attributes
            .retain(|(name, _)| resolve(name, &ns) != (Some(tiff), "Orientation"));
        foreign.elements.retain(|e| {
            let (uri, l) = element_ns(e, &ns);
            !(uri.as_deref() == Some(tiff) && l == "Orientation")
        });
        let p = prefix_for(foreign, tiff, "tiff");
        foreign
            .attributes
            .push((format!("{p}:Orientation"), o.to_string()));
    }
    if let Some(label) = &info.label {
        let p = prefix_for(foreign, XMP_NS, "xmp");
        foreign
            .attributes
            .push((format!("{p}:Label"), label.clone()));
    }
    for (local, list) in DC_TEXTS {
        let Some(text) = info.clone().text_mut(local).clone() else {
            continue;
        };
        let ns = foreign.namespaces.clone();
        foreign
            .attributes
            .retain(|(name, _)| resolve(name, &ns) != (Some(DC_NS), local));
        foreign.elements.retain(|e| {
            let (uri, l) = element_ns(e, &ns);
            !(uri.as_deref() == Some(DC_NS) && l == local)
        });
        if text.is_empty() {
            continue;
        }
        let p = prefix_for(foreign, DC_NS, "dc");
        let element = if list {
            let items: String = text
                .split(';')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(|t| format!("<rdf:li>{}</rdf:li>", escape_text(t)))
                .collect();
            format!("<{p}:{local}><rdf:Seq>{items}</rdf:Seq></{p}:{local}>")
        } else {
            format!(
                "<{p}:{local}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></{p}:{local}>",
                escape_text(&text)
            )
        };
        foreign.elements.push(element);
    }
    if !info.keywords.is_empty() {
        let p = prefix_for(foreign, DC_NS, "dc");
        let items: String = info
            .keywords
            .iter()
            .map(|k| format!("<rdf:li>{}</rdf:li>", escape_text(k)))
            .collect();
        foreign.elements.push(format!(
            "<{p}:subject><rdf:Bag>{items}</rdf:Bag></{p}:subject>"
        ));
    }
}

/// Write `lr:hierarchicalSubject`: the info's paths (or the file's, when the
/// info has none), those whose last part is still a keyword, once each.
fn write_paths(
    foreign: &mut Foreign,
    info: &PhotoInfo,
    kept: &std::collections::HashSet<String>,
    old_paths: Vec<String>,
    old_name: Option<String>,
) {
    let from = if info.keyword_paths.is_empty() {
        old_paths
    } else {
        info.keyword_paths.clone()
    };
    let mut seen = std::collections::HashSet::new();
    let paths: Vec<String> = from
        .iter()
        .map(|p| normal_path(p))
        .filter(|p| {
            let leaf = p.rsplit('|').next().unwrap_or("").to_lowercase();
            kept.contains(&leaf) && seen.insert(p.to_lowercase())
        })
        .collect();
    if paths.is_empty() {
        return;
    }
    let items: String = paths
        .iter()
        .map(|p| format!("<rdf:li>{}</rdf:li>", escape_text(p)))
        .collect();
    // Keep the prefix the file had; declare ours when no one has.
    let (name, decl) = match old_name {
        Some(name) => {
            let prefix = name.split_once(':').map_or("", |(p, _)| p);
            let decl = if foreign.namespaces.contains_key(prefix) {
                String::new()
            } else {
                format!(" xmlns:{prefix}=\"{LR_NS}\"")
            };
            (name, decl)
        }
        None => (
            format!("{}:hierarchicalSubject", prefix_for(foreign, LR_NS, "lr")),
            String::new(),
        ),
    };
    foreign
        .elements
        .push(format!("<{name}{decl}><rdf:Bag>{items}</rdf:Bag></{name}>"));
}

/// Our own prefix for `uri` in what we write, unless the sidecar already has one.
fn prefix_for(foreign: &mut Foreign, uri: &str, want: &str) -> String {
    if let Some((p, _)) = foreign.namespaces.iter().find(|(_, u)| u.as_str() == uri) {
        return p.clone();
    }
    let mut p = want.to_string();
    while foreign.namespaces.contains_key(&p) {
        p.push('x');
    }
    foreign.namespaces.insert(p.clone(), uri.to_string());
    p
}

/// Replace the `amblib:<local>` element with `text` (removed when `None`).
fn apply_library_text(foreign: &mut Foreign, local: &str, text: Option<&str>) {
    let ns = foreign.namespaces.clone();
    foreign
        .attributes
        .retain(|(name, _)| resolve(name, &ns) != (Some(LIBRARY_NS), local));
    foreign.elements.retain(|e| {
        let (uri, l) = element_ns(e, &ns);
        !(uri.as_deref() == Some(LIBRARY_NS) && l == local)
    });
    if let Some(text) = text {
        let p = prefix_for(foreign, LIBRARY_NS, "amblib");
        foreign
            .elements
            .push(format!("<{p}:{local}>{}</{p}:{local}>", escape_text(text)));
    }
}

/// What a develop state keeps in the sidecar besides its settings (JSON
/// text each; `None` removes it).
#[derive(Debug, Clone, Copy, Default)]
pub struct Stored<'a> {
    pub history: Option<&'a str>,
    pub snapshots: Option<&'a str>,
}

#[derive(Default)]
pub(super) struct Foreign {
    /// `xmlns:prefix` → URI, from the Description and its ancestors.
    namespaces: BTreeMap<String, String>,
    /// Raw qualified name → unescaped value.
    pub(super) attributes: Vec<(String, String)>,
    /// Verbatim XML of non-crs property elements.
    pub(super) elements: Vec<String>,
}

/// Escape an attribute value. Newlines, carriage returns and tabs become
/// character references, because XML attribute-value normalisation turns raw
/// ones into spaces (XML 1.0 section 3.3.3).
fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#xA;")
        .replace('\r', "&#xD;")
        .replace('\t', "&#x9;")
}

fn xml_err(e: impl std::fmt::Display) -> Error {
    Error::Load(format!("XMP: {e}"))
}

/// Collect the non-Camera-Raw content of the top-level `rdf:Description`s.
pub(super) fn collect_foreign(original: &str) -> Result<Foreign, Error> {
    let text = original.trim_start_matches('\u{feff}');
    let mut reader = NsReader::from_str(text);
    let mut foreign = Foreign::default();
    // Namespace declarations of open elements, innermost last.
    let mut scopes: Vec<Vec<(String, String)>> = Vec::new();
    // Element path of (namespace, local name).
    let mut path: Vec<(Option<String>, String)> = Vec::new();
    // Depth of the top-level Description we are inside, if any.
    let mut in_desc: Option<usize> = None;
    // Start offset and depth of a foreign property being copied.
    let mut copying: Option<(usize, usize)> = None;
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let (ns, event) = reader.read_resolved_event().map_err(xml_err)?;
        let ns = match ns {
            ResolveResult::Bound(n) => Some(String::from_utf8_lossy(n.as_ref()).into_owned()),
            _ => None,
        };
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let is_empty = matches!(event, Event::Empty(_));
                let local = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let mut decls = Vec::new();
                for attr in e.attributes().with_checks(false).flatten() {
                    let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
                    if let Some(prefix) = key.strip_prefix("xmlns:") {
                        let uri = attr.unescape_value().map_err(xml_err)?.into_owned();
                        decls.push((prefix.to_string(), uri));
                    }
                }
                let depth = path.len();
                let parent_is_rdf = path
                    .last()
                    .is_some_and(|(n, l)| n.as_deref() == Some(RDF_NS) && l == "RDF");
                let is_top_desc = in_desc.is_none()
                    && parent_is_rdf
                    && ns.as_deref() == Some(RDF_NS)
                    && local == "Description";
                if is_top_desc {
                    for scope in scopes.iter().chain(std::iter::once(&decls)) {
                        for (p, u) in scope {
                            foreign.namespaces.insert(p.clone(), u.clone());
                        }
                    }
                    for attr in e.attributes().with_checks(false).flatten() {
                        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
                        if key == "xmlns" || key.starts_with("xmlns:") {
                            continue;
                        }
                        let (attr_ns, _) = reader.resolve_attribute(attr.key);
                        let attr_ns = match attr_ns {
                            ResolveResult::Bound(n) => {
                                Some(String::from_utf8_lossy(n.as_ref()).into_owned())
                            }
                            _ => None,
                        };
                        if matches!(attr_ns.as_deref(), Some(CRS_NS | AMB_NS | RDF_NS)) {
                            continue;
                        }
                        let value = attr.unescape_value().map_err(xml_err)?.into_owned();
                        if !foreign.attributes.iter().any(|(k, _)| *k == key) {
                            foreign.attributes.push((key, value));
                        }
                    }
                    if !is_empty {
                        in_desc = Some(depth);
                    }
                } else if in_desc == Some(depth.wrapping_sub(1))
                    && copying.is_none()
                    && !matches!(ns.as_deref(), Some(CRS_NS | AMB_NS))
                {
                    // A direct child property of the Description, not ours.
                    if is_empty {
                        let end = usize::try_from(reader.buffer_position()).unwrap_or(0);
                        foreign.elements.push(text[before..end].trim().to_string());
                    } else {
                        copying = Some((before, depth));
                    }
                }
                if !is_empty {
                    path.push((ns, local));
                    scopes.push(decls);
                }
            }
            Event::End(_) => {
                path.pop();
                scopes.pop();
                let depth = path.len();
                if let Some((start, d)) = copying {
                    if d == depth {
                        let end = usize::try_from(reader.buffer_position()).unwrap_or(0);
                        foreign.elements.push(text[start..end].trim().to_string());
                        copying = None;
                    }
                }
                if in_desc == Some(depth) {
                    in_desc = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(foreign)
}

/// Write `settings` as the Camera Raw content of `original` (an existing XMP
/// sidecar), keeping all of its non-Camera-Raw properties.
pub fn merge(original: &str, settings: &BTreeMap<String, Value>) -> Result<String, Error> {
    merge_with_info(original, settings, None)
}

/// [`merge`], also setting the rating and keywords when `info` is given.
pub fn merge_with_info(
    original: &str,
    settings: &BTreeMap<String, Value>,
    info: Option<&PhotoInfo>,
) -> Result<String, Error> {
    merge_parts(original, settings, info, None)
}

/// [`merge`], with `stored` (edit history and snapshots) in place of what
/// the sidecar had.
pub fn merge_with_stored(
    original: &str,
    settings: &BTreeMap<String, Value>,
    stored: Stored,
) -> Result<String, Error> {
    merge_parts(original, settings, None, Some(stored))
}

/// `stored`: `None` keeps the stored history and snapshots as they are.
fn merge_parts(
    original: &str,
    settings: &BTreeMap<String, Value>,
    info: Option<&PhotoInfo>,
    stored: Option<Stored>,
) -> Result<String, Error> {
    let mut foreign = if original.trim().is_empty() {
        Foreign::default()
    } else {
        collect_foreign(original)?
    };
    if let Some(info) = info {
        apply_info(&mut foreign, info);
        names::write(&mut foreign, &info.cleaned());
    }
    if let Some(stored) = stored {
        apply_library_text(&mut foreign, "History", stored.history);
        apply_library_text(&mut foreign, "Snapshots", stored.snapshots);
    }
    let mut packet = amb_presets::xmp_writer::write_packet(settings, amb_presets::is_signed_tag);
    if foreign.attributes.is_empty() && foreign.elements.is_empty() {
        return Ok(packet);
    }
    // The packet we just wrote has one top-level Description that starts with
    // `<rdf:Description rdf:about=""`; values are escaped, so the first `>`
    // after it ends the start tag.
    const OPEN: &str = "<rdf:Description rdf:about=\"\"";
    let open_at = packet.find(OPEN).ok_or_else(|| xml_err("writer output"))? + OPEN.len();
    let mut extra = String::new();
    let reserved = ["x", "rdf", "crs", "amb", "xml"];
    for (prefix, uri) in &foreign.namespaces {
        if reserved.contains(&prefix.as_str()) || uri == CRS_NS || uri == AMB_NS {
            continue;
        }
        let decl = format!("xmlns:{prefix}=");
        if packet.contains(&decl) {
            continue;
        }
        extra.push_str(&format!("\n    {decl}\"{}\"", escape_attr(uri)));
    }
    for (key, value) in &foreign.attributes {
        extra.push_str(&format!("\n    {key}=\"{}\"", escape_attr(value)));
    }
    packet.insert_str(open_at, &extra);

    if !foreign.elements.is_empty() {
        let tag_end = open_at
            + packet[open_at..]
                .find('>')
                .ok_or_else(|| xml_err("writer"))?;
        let children: String = foreign
            .elements
            .iter()
            .map(|e| format!("   {e}\n"))
            .collect();
        if packet[..tag_end].ends_with('/') {
            // `<rdf:Description .../>` → open it and close it after the children.
            packet.replace_range(
                tag_end - 1..tag_end + 1,
                &format!(">\n{children}  </rdf:Description>"),
            );
        } else {
            let close = packet
                .rfind("</rdf:Description>")
                .ok_or_else(|| xml_err("writer output"))?;
            let line_start = packet[..close].rfind('\n').map_or(close, |i| i + 1);
            packet.insert_str(line_start, &children);
        }
    }
    Ok(packet)
}

/// A sidecar with `info` as its rating and keywords and everything else of
/// `original` (the file as it is on disk) unchanged, develop settings included.
pub fn with_info(original: Option<&str>, info: &PhotoInfo) -> Result<String, Error> {
    let settings = match original {
        Some(text) if !text.trim().is_empty() => {
            amb_presets::xmp::parse_crs(text).map_err(|e| Error::Load(format!("XMP: {e}")))?
        }
        _ => BTreeMap::new(),
    };
    merge_with_info(original.unwrap_or(""), &settings, Some(info))
}

/// Write `text` to `path` via a temporary file in the same directory, so a
/// crash never leaves a half-written sidecar.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), Error> {
    let io = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
    let file_name = path
        .file_name()
        .ok_or_else(|| Error::Io(format!("{}: not a file path", path.display())))?;
    let tmp = path.with_file_name(format!(
        ".{}.amb-tmp-{}",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}
