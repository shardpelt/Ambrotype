// SPDX-License-Identifier: GPL-3.0-or-later
//! Serialise Camera Raw settings back to an XMP packet (sidecar or preset).
//!
//! Simple values are written as attributes on `rdf:Description`, as Lightroom
//! does; sequences, language alternatives and structs are written as elements.
//! Keys of the form `{uri}local` (non-Camera-Raw properties preserved by the
//! reader) get generated namespace prefixes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::value::Value;
use crate::xml::escape;
use crate::xmp::{AMB_NS, AMB_PREFIX, CRS_NS, RDF_NS};

/// Whether `name` can be an XML element or attribute name as we write it:
/// a letter or `_`, then letters, digits, `_`, `.` or `-` (ASCII only).
pub fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Whether a settings key can be written: the name part of `{uri}local`,
/// `amb:Name` or a Camera Raw name is an XML name. A preset, catalogue or
/// plugin can carry any string as a key; one that isn't would make the
/// whole sidecar unreadable, so it is left out.
fn writable_key(key: &str) -> bool {
    let local = match key.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
        Some((_, local)) => local,
        None => key.strip_prefix(AMB_PREFIX).unwrap_or(key),
    };
    is_xml_name(local)
}

/// Format a number the way Camera Raw writes it: no trailing zeros, and an
/// explicit `+` on positive values of signed settings.
pub fn format_number(n: f64, signed: bool) -> String {
    let mut s = format!("{n:.4}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    if signed && n > 0.0 {
        s.insert(0, '+');
    }
    s
}

/// The switches Lightroom writes as `1` and `0` and reads only so: it takes
/// `True` as off (trial, 2026-12-06, Camera Raw 19.0.1). Its other switches
/// (`HasCrop`, `ConvertToGrayscale`…) are `True` and `False`.
const NUMBER_SWITCHES: [&str; 3] = ["AutoLateralCA", "CropConstrainToWarp", "LensProfileEnable"];

struct Writer {
    prefixes: BTreeMap<String, String>,
    signed: fn(&str) -> bool,
}

impl Writer {
    fn qname(&self, key: &str) -> String {
        match key.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
            Some((uri, local)) => format!("{}:{local}", self.prefixes[uri]),
            None if key.starts_with(AMB_PREFIX) => key.to_string(),
            None => format!("crs:{key}"),
        }
    }

    fn scalar(&self, key: &str, value: &Value) -> Option<String> {
        if NUMBER_SWITCHES.contains(&key) {
            if let Some(on) = value.as_bool() {
                return Some(if on { "1" } else { "0" }.to_string());
            }
        }
        match value {
            Value::Text(s) => Some(s.clone()),
            Value::Number(n) if n.is_finite() => Some(format_number(*n, (self.signed)(key))),
            Value::Number(_) => None,
            Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_string()),
            _ => None,
        }
    }

    /// An `rdf:Seq` of `items`; a list inside a list is a nested `rdf:Seq`.
    fn seq(&self, out: &mut String, key: &str, items: &[Value], indent: usize) {
        let pad = " ".repeat(indent);
        let _ = writeln!(out, "{pad}<rdf:Seq>");
        for item in items {
            match item {
                Value::Struct(map) => {
                    let _ = writeln!(out, "{pad} <rdf:li>");
                    self.description(out, map, indent + 2);
                    let _ = writeln!(out, "{pad} </rdf:li>");
                }
                Value::Seq(inner) => {
                    let _ = writeln!(out, "{pad} <rdf:li>");
                    self.seq(out, key, inner, indent + 2);
                    let _ = writeln!(out, "{pad} </rdf:li>");
                }
                other => {
                    // A number that is not finite has no XML form: left out.
                    if let Some(text) = self.scalar(key, other) {
                        let _ = writeln!(out, "{pad} <rdf:li>{}</rdf:li>", escape(&text, false));
                    }
                }
            }
        }
        let _ = writeln!(out, "{pad}</rdf:Seq>");
    }

    fn element(&self, out: &mut String, key: &str, value: &Value, indent: usize) {
        let pad = " ".repeat(indent);
        let name = self.qname(key);
        match value {
            Value::Seq(items) => {
                let _ = writeln!(out, "{pad}<{name}>");
                let points = curve_as_points(key, items);
                let items = points.as_deref().unwrap_or(items);
                self.seq(out, key, items, indent + 1);
                let _ = writeln!(out, "{pad}</{name}>");
            }
            Value::Alt(items) => {
                let _ = writeln!(out, "{pad}<{name}>\n{pad} <rdf:Alt>");
                for (lang, text) in items {
                    let _ = writeln!(
                        out,
                        "{pad}  <rdf:li xml:lang=\"{}\">{}</rdf:li>",
                        escape(lang, true),
                        escape(text, false)
                    );
                }
                let _ = writeln!(out, "{pad} </rdf:Alt>\n{pad}</{name}>");
            }
            Value::Struct(map) => {
                let _ = writeln!(out, "{pad}<{name}>");
                self.description(out, map, indent + 1);
                let _ = writeln!(out, "{pad}</{name}>");
            }
            scalar => {
                let text = self.scalar(key, scalar).unwrap_or_default();
                let _ = writeln!(out, "{pad}<{name}>{}</{name}>", escape(&text, false));
            }
        }
    }

    fn description(&self, out: &mut String, map: &BTreeMap<String, Value>, indent: usize) {
        let pad = " ".repeat(indent);
        let (simple, complex): (Vec<_>, Vec<_>) = map
            .iter()
            .filter(|(k, v)| writable_key(k) && !matches!(v, Value::Number(n) if !n.is_finite()))
            .partition(|(k, v)| self.scalar(k, v).is_some());
        let _ = write!(out, "{pad}<rdf:Description");
        for (k, v) in &simple {
            let text = self.scalar(k, v).unwrap_or_default();
            let _ = write!(
                out,
                "\n{pad}   {}=\"{}\"",
                self.qname(k),
                escape(&text, true)
            );
        }
        if complex.is_empty() {
            let _ = writeln!(out, "/>");
            return;
        }
        let _ = writeln!(out, ">");
        for (k, v) in complex {
            self.element(out, k, v, indent + 1);
        }
        let _ = writeln!(out, "{pad}</rdf:Description>");
    }
}

fn collect_namespaces(map: &BTreeMap<String, Value>, out: &mut BTreeMap<String, String>) {
    for (key, value) in map {
        if let Some((uri, _)) = key.strip_prefix('{').and_then(|r| r.split_once('}')) {
            let next = format!("ns{}", out.len() + 1);
            out.entry(uri.to_string()).or_insert(next);
        }
        match value {
            Value::Struct(m) => collect_namespaces(m, out),
            Value::Seq(items) => {
                for item in items {
                    if let Value::Struct(m) = item {
                        collect_namespaces(m, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A tone curve kept as a flat list of numbers (an old preset's, or a
/// Lightroom catalogue's), as the `"x, y"` points an XMP file holds; `None`
/// for anything else.
fn curve_as_points(key: &str, items: &[Value]) -> Option<Vec<Value>> {
    let flat = key.starts_with("ToneCurve")
        && !items.is_empty()
        && items.len() % 2 == 0
        && items
            .iter()
            .all(|v| matches!(v, Value::Number(n) if n.is_finite()));
    flat.then(|| {
        items
            .chunks(2)
            .map(|p| {
                let at = |v: &Value| format_number(v.as_f64().unwrap_or(0.0), false);
                Value::Text(format!("{}, {}", at(&p[0]), at(&p[1])))
            })
            .collect()
    })
}

/// The point curves, master first. Lightroom reads a red, green or blue
/// curve only when the file holds all four: alone, or with the master
/// only, it is dropped (trial, 2026-12-05). Lightroom writes all four.
const POINT_CURVES: [&str; 4] = [
    "ToneCurvePV2012",
    "ToneCurvePV2012Red",
    "ToneCurvePV2012Green",
    "ToneCurvePV2012Blue",
];

/// `settings` with the point curves a channel curve needs beside it, each
/// missing one straight; `None` when nothing is missing.
fn with_all_curves(settings: &BTreeMap<String, Value>) -> Option<BTreeMap<String, Value>> {
    let channel = POINT_CURVES[1..].iter().any(|k| settings.contains_key(*k));
    if !channel || POINT_CURVES.iter().all(|k| settings.contains_key(*k)) {
        return None;
    }
    let straight = Value::Seq(vec![
        Value::Text("0, 0".into()),
        Value::Text("255, 255".into()),
    ]);
    let mut out = settings.clone();
    for k in POINT_CURVES {
        out.entry(k.to_string()).or_insert_with(|| straight.clone());
    }
    Some(out)
}

/// Whether any key, at any depth, is in our namespace.
fn uses_amb(map: &BTreeMap<String, Value>) -> bool {
    map.iter()
        .any(|(k, v)| k.starts_with(AMB_PREFIX) || value_uses_amb(v))
}

fn value_uses_amb(v: &Value) -> bool {
    match v {
        Value::Struct(m) => uses_amb(m),
        Value::Seq(items) => items.iter().any(value_uses_amb),
        _ => false,
    }
}

/// Write `settings` as a complete XMP packet. `signed` reports whether a tag's
/// positive values should carry an explicit `+` (cosmetic; parsers accept both).
/// A red, green or blue point curve is written with the other three, so
/// Lightroom reads it.
pub fn write_packet(settings: &BTreeMap<String, Value>, signed: fn(&str) -> bool) -> String {
    let completed = with_all_curves(settings);
    let settings = completed.as_ref().unwrap_or(settings);
    let mut prefixes = BTreeMap::new();
    collect_namespaces(settings, &mut prefixes);
    let writer = Writer { prefixes, signed };

    let mut body = String::new();
    writer.description(&mut body, settings, 2);
    // Put the namespace declarations on the top-level description.
    let mut decls = format!(" rdf:about=\"\"\n    xmlns:crs=\"{CRS_NS}\"");
    if uses_amb(settings) {
        let _ = write!(decls, "\n    xmlns:amb=\"{AMB_NS}\"");
    }
    for (uri, prefix) in &writer.prefixes {
        let _ = write!(decls, "\n    xmlns:{prefix}=\"{}\"", escape(uri, true));
    }
    let body = body.replacen("<rdf:Description", &format!("<rdf:Description{decls}"), 1);

    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"ambrotype\">\n \
         <rdf:RDF xmlns:rdf=\"{RDF_NS}\">\n{body} </rdf:RDF>\n</x:xmpmeta>\n\
         <?xpacket end=\"w\"?>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xmp::parse_crs;

    fn never_signed(_: &str) -> bool {
        false
    }

    #[test]
    fn number_formatting() {
        assert_eq!(format_number(0.35, true), "+0.35");
        assert_eq!(format_number(-12.0, true), "-12");
        assert_eq!(format_number(40.0, false), "40");
        assert_eq!(format_number(-0.0, true), "0");
        assert_eq!(format_number(1.0 / 3.0, false), "0.3333");
    }

    #[test]
    fn round_trips_through_reader() {
        let mut look = BTreeMap::new();
        look.insert("Name".to_string(), Value::Text("Adobe Color".into()));
        look.insert(
            "{http://example.com/ns/}Extra".to_string(),
            Value::Text("x".into()),
        );
        let mut mask = BTreeMap::new();
        mask.insert("What".to_string(), Value::Text("Mask/Gradient".into()));
        mask.insert("ZeroX".to_string(), Value::Number(0.5));
        let mut settings = BTreeMap::new();
        settings.insert("Exposure2012".to_string(), Value::Number(0.35));
        settings.insert(
            "Name".to_string(),
            Value::Alt(vec![("x-default".into(), "A & B".into())]),
        );
        settings.insert(
            "ToneCurvePV2012".to_string(),
            Value::Seq(vec![
                Value::Text("0, 0".into()),
                Value::Text("255, 255".into()),
            ]),
        );
        settings.insert("Look".to_string(), Value::Struct(look));
        settings.insert(
            "GradientBasedCorrections".to_string(),
            Value::Seq(vec![Value::Struct(mask)]),
        );

        let packet = write_packet(&settings, never_signed);
        let back = parse_crs(&packet).unwrap();
        assert_eq!(back["Exposure2012"].as_f64(), Some(0.35));
        assert_eq!(back["Name"].display_text(), Some("A & B"));
        assert_eq!(back["ToneCurvePV2012"], settings["ToneCurvePV2012"]);
        let look = back["Look"].as_struct().unwrap();
        assert_eq!(look["Name"].as_str(), Some("Adobe Color"));
        assert_eq!(look["{http://example.com/ns/}Extra"].as_str(), Some("x"));
        let mask = back["GradientBasedCorrections"].as_seq().unwrap()[0]
            .as_struct()
            .unwrap();
        assert_eq!(mask["ZeroX"].as_f64(), Some(0.5));
    }

    #[test]
    fn a_channel_curve_is_written_with_the_other_three() {
        // Lightroom drops a red curve that comes alone, or with only the
        // master curve (trial, 2026-12-05): it reads the four as a set.
        let mid = Value::Seq(vec![
            Value::Text("0, 0".into()),
            Value::Text("128, 160".into()),
            Value::Text("255, 255".into()),
        ]);
        let mut settings = BTreeMap::new();
        settings.insert("ToneCurvePV2012Red".to_string(), mid.clone());
        let back = parse_crs(&write_packet(&settings, never_signed)).unwrap();
        assert_eq!(back["ToneCurvePV2012Red"], mid);
        for tag in [
            "ToneCurvePV2012",
            "ToneCurvePV2012Green",
            "ToneCurvePV2012Blue",
        ] {
            let points = back.get(tag).and_then(Value::as_seq);
            assert_eq!(
                points.map(|p| p.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
                Some(vec!["0, 0", "255, 255"]),
                "{tag}"
            );
        }
        // A master curve alone is read, and stays alone.
        let mut master = BTreeMap::new();
        master.insert("ToneCurvePV2012".to_string(), mid);
        let back = parse_crs(&write_packet(&master, never_signed)).unwrap();
        assert!(!back.contains_key("ToneCurvePV2012Red"));
    }

    #[test]
    fn keys_and_text_xml_cannot_hold_are_left_out() {
        let mut look = BTreeMap::new();
        look.insert("bad key".to_string(), Value::Number(1.0));
        let mut settings = BTreeMap::new();
        settings.insert("a b<c".to_string(), Value::Number(1.0));
        settings.insert("{http://example.com/ns/}1x".to_string(), Value::Number(1.0));
        settings.insert("amb:x y".to_string(), Value::Bool(true));
        settings.insert("Look".to_string(), Value::Struct(look));
        settings.insert("Exposure2012".to_string(), Value::Number(0.5));
        settings.insert("Name".to_string(), Value::Text("A\u{1}B\u{fffe}\tC".into()));
        let packet = write_packet(&settings, never_signed);
        assert!(!packet.contains("a b") && !packet.contains("1x") && !packet.contains("x y"));
        let back = parse_crs(&packet).unwrap();
        assert_eq!(back["Exposure2012"].as_f64(), Some(0.5));
        assert_eq!(back["Name"].as_str(), Some("AB\tC"));
        assert!(back["Look"].as_struct().is_none_or(|m| m.is_empty()));
    }

    #[test]
    fn ambrotype_properties_round_trip_in_their_own_namespace() {
        let mut settings = BTreeMap::new();
        settings.insert("Exposure2012".to_string(), Value::Number(0.5));
        settings.insert("amb:NegativeConvert".to_string(), Value::Bool(true));
        settings.insert(
            "amb:FilmStock".to_string(),
            Value::Text("warm-portrait-400".into()),
        );
        let packet = write_packet(&settings, never_signed);
        assert!(packet.contains("xmlns:amb=\"http://ns.ambrotype.org/develop/1.0/\""));
        assert!(packet.contains("amb:NegativeConvert=\"True\""));
        assert!(!packet.contains("crs:amb"));
        let back = parse_crs(&packet).unwrap();
        assert_eq!(back["amb:NegativeConvert"].as_bool(), Some(true));
        assert_eq!(back["amb:FilmStock"].as_str(), Some("warm-portrait-400"));
        assert_eq!(back["Exposure2012"].as_f64(), Some(0.5));
        // Without amb: settings, no amb namespace is declared.
        let plain = write_packet(
            &BTreeMap::from([("Exposure2012".to_string(), Value::Number(0.5))]),
            never_signed,
        );
        assert!(!plain.contains("xmlns:amb"));
    }

    #[test]
    fn lightrooms_number_switches_are_written_as_one_and_zero() {
        // Whatever form they came in: typed by the protocol, or `True` as
        // text from a sidecar an older Ambrotype wrote.
        let settings = BTreeMap::from([
            ("LensProfileEnable".to_string(), Value::Bool(true)),
            ("AutoLateralCA".to_string(), Value::Text("True".into())),
            ("CropConstrainToWarp".to_string(), Value::Bool(false)),
            ("HasCrop".to_string(), Value::Bool(true)),
        ]);
        let packet = write_packet(&settings, never_signed);
        assert!(packet.contains("crs:LensProfileEnable=\"1\""), "{packet}");
        assert!(packet.contains("crs:AutoLateralCA=\"1\""), "{packet}");
        assert!(packet.contains("crs:CropConstrainToWarp=\"0\""), "{packet}");
        // Lightroom's other switches stay words.
        assert!(packet.contains("crs:HasCrop=\"True\""), "{packet}");
        let back = parse_crs(&packet).unwrap();
        assert_eq!(back["LensProfileEnable"].as_bool(), Some(true));
        assert_eq!(back["CropConstrainToWarp"].as_bool(), Some(false));
    }

    #[test]
    fn a_flat_curve_is_written_as_points() {
        let numbers = |v: &[f64]| Value::Seq(v.iter().map(|n| Value::Number(*n)).collect());
        let settings = BTreeMap::from([
            (
                "ToneCurvePV2012".to_string(),
                numbers(&[0.0, 0.0, 64.0, 50.0, 255.0, 255.0]),
            ),
            ("Other".to_string(), numbers(&[1.0, 2.0])),
        ]);
        let out = write_packet(&settings, never_signed);
        // Lightroom reads a curve as points only.
        for point in ["0, 0", "64, 50", "255, 255"] {
            assert!(out.contains(&format!("<rdf:li>{point}</rdf:li>")), "{out}");
        }
        assert!(out.contains("<rdf:li>1</rdf:li>"), "{out}");
    }

    #[test]
    fn odd_text_numbers_keys_and_nested_lists_are_written_safely() {
        let mut settings = BTreeMap::new();
        settings.insert("Title".to_string(), Value::Text("a\nb\tc\u{0C}".into()));
        settings.insert("Bad".to_string(), Value::Number(f64::NAN));
        settings.insert("Worse".to_string(), Value::Number(f64::INFINITY));
        settings.insert("a b<c".to_string(), Value::Number(1.0));
        settings.insert(
            "Nested".to_string(),
            Value::Seq(vec![
                Value::Seq(vec![Value::Text("x".into()), Value::Number(f64::NAN)]),
                Value::Text("y".into()),
            ]),
        );
        let out = write_packet(&settings, never_signed);
        // A conforming parser turns a raw newline in an attribute into a space.
        assert!(out.contains("crs:Title=\"a&#xA;b&#x9;c\""), "{out}");
        assert!(!out.contains('\u{0C}') && !out.contains("NaN") && !out.contains("inf"));
        assert!(!out.contains("a b<c"), "{out}");
        // The inner list is written, not an empty item.
        assert!(!out.contains("<rdf:li></rdf:li>"), "{out}");
        assert_eq!(out.matches("<rdf:Seq>").count(), 2, "{out}");
        assert!(out.contains("<rdf:li>x</rdf:li>"), "{out}");
        let back = parse_crs(&out).unwrap();
        assert_eq!(back["Title"], Value::Text("a\nb\tc".into()));
        assert!(!back.contains_key("Bad"));
    }
}
