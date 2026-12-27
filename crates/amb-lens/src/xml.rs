// SPDX-License-Identifier: GPL-3.0-or-later
//! A minimal owned XML tree, enough for the lensfun database and LCP files.
//!
//! Namespace prefixes are stripped from element and attribute names (both
//! formats use unambiguous local names), `xmlns` declarations are dropped, and
//! comments, the doctype and processing instructions are skipped.

use amb_presets::limits::{MAX_PROFILE_ATTRIBUTES, MAX_PROFILE_ELEMENTS};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// Deepest nesting read: the recursive walks over the tree (and its drop)
/// would overflow the stack on a crafted file. Real profiles nest under 12.
pub(crate) const MAX_XML_DEPTH: usize = 64;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Element {
    /// Local name, without namespace prefix.
    pub name: String,
    /// Attributes by local name, in document order.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// Concatenated text content (not trimmed).
    pub text: String,
}

impl Element {
    /// Parse a document and return its root element.
    pub fn parse(input: &str) -> Result<Element, String> {
        let input = input.trim_start_matches('\u{feff}');
        let mut reader = Reader::from_str(input);
        // Keep whitespace inside text; callers trim.
        reader.config_mut().trim_text(false);
        let mut stack: Vec<Element> = vec![Element::default()];
        let mut elements = 0;
        loop {
            let event = reader
                .read_event()
                .map_err(|e| format!("at byte {}: {e}", reader.buffer_position()))?;
            if matches!(event, Event::Start(_) | Event::Empty(_)) {
                elements += 1;
                if elements > MAX_PROFILE_ELEMENTS {
                    return Err(format!("more than {MAX_PROFILE_ELEMENTS} elements"));
                }
            }
            match event {
                Event::Start(e) => {
                    if stack.len() > MAX_XML_DEPTH {
                        return Err(format!("nested deeper than {MAX_XML_DEPTH} elements"));
                    }
                    stack.push(start(&e)?)
                }
                Event::Empty(e) => {
                    let el = start(&e)?;
                    top(&mut stack).children.push(el);
                }
                Event::End(_) => {
                    if stack.len() < 2 {
                        return Err("unbalanced end tag".into());
                    }
                    let el = stack.pop().unwrap_or_default();
                    top(&mut stack).children.push(el);
                }
                Event::Text(t) => {
                    // Unknown entities (e.g. HTML ones) are kept verbatim rather than failing.
                    let text = match t.unescape() {
                        Ok(s) => s.into_owned(),
                        Err(_) => String::from_utf8_lossy(&t).into_owned(),
                    };
                    top(&mut stack).text.push_str(&text);
                }
                Event::CData(t) => top(&mut stack).text.push_str(&String::from_utf8_lossy(&t)),
                Event::Eof => break,
                _ => {}
            }
        }
        if stack.len() != 1 {
            return Err("unexpected end of document".into());
        }
        let mut doc = stack.pop().unwrap_or_default();
        match doc.children.len() {
            0 => Err("no root element".into()),
            _ => Ok(doc.children.swap_remove(0)),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Trimmed text content.
    pub fn text(&self) -> &str {
        self.text.trim()
    }

    /// Depth-first search for the first descendant (or self) with this name.
    pub fn find(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }
}

fn top(stack: &mut [Element]) -> &mut Element {
    // The synthetic document root is never popped.
    let n = stack.len();
    &mut stack[n - 1]
}

fn start(e: &BytesStart) -> Result<Element, String> {
    let mut el = Element {
        name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
        ..Element::default()
    };
    for (i, attr) in e.attributes().enumerate() {
        if i == MAX_PROFILE_ATTRIBUTES {
            return Err(format!(
                "<{}> has more than {MAX_PROFILE_ATTRIBUTES} attributes",
                el.name
            ));
        }
        let attr = attr.map_err(|err| err.to_string())?;
        let key = attr.key.as_ref();
        if key == b"xmlns" || key.starts_with(b"xmlns:") {
            continue;
        }
        let value = match attr.unescape_value() {
            Ok(v) => v.into_owned(),
            Err(_) => String::from_utf8_lossy(&attr.value).into_owned(),
        };
        el.attrs.push((
            String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned(),
            value,
        ));
    }
    Ok(el)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_attrs_text_and_entities() {
        let doc = r#"<?xml version="1.0"?>
<!DOCTYPE lensdatabase SYSTEM "lensfun-database.dtd">
<!-- comment -->
<a:root xmlns:a="urn:x" a:k="1 &amp; 2">
  <model>Sigma 150-600mm | C</model>
  <model xml:lang="en">A &lt;b&gt;</model>
  <empty x="y"/>
</a:root>"#;
        let root = Element::parse(doc).unwrap();
        assert_eq!(root.name, "root");
        assert_eq!(root.attr("k"), Some("1 & 2"));
        let models: Vec<_> = root.children_named("model").collect();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].text(), "Sigma 150-600mm | C");
        assert_eq!(models[1].attr("lang"), Some("en"));
        assert_eq!(models[1].text(), "A <b>");
        assert_eq!(root.find("empty").and_then(|e| e.attr("x")), Some("y"));
    }

    #[test]
    fn rejects_broken_documents() {
        assert!(Element::parse("<a><b></a>").is_err());
        assert!(Element::parse("").is_err());
    }

    #[test]
    fn a_file_or_an_element_past_its_cap_is_an_error() {
        let doc = |n: usize| format!("<r>{}</r>", "<a/>".repeat(n - 1));
        assert!(Element::parse(&doc(MAX_PROFILE_ELEMENTS)).is_ok());
        let e = Element::parse(&doc(MAX_PROFILE_ELEMENTS + 1))
            .map(|_| ())
            .unwrap_err();
        assert_eq!(e, "more than 200000 elements");
        let doc = |n: usize| {
            let attrs: String = (0..n).map(|i| format!(" a{i}='1'")).collect();
            format!("<r{attrs}/>")
        };
        assert!(Element::parse(&doc(MAX_PROFILE_ATTRIBUTES)).is_ok());
        let e = Element::parse(&doc(MAX_PROFILE_ATTRIBUTES + 1))
            .map(|_| ())
            .unwrap_err();
        assert_eq!(e, "<r> has more than 256 attributes");
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_stack_overflow() {
        let n = 200;
        let doc = format!("{}{}", "<a>".repeat(n), "</a>".repeat(n));
        let e = Element::parse(&doc).unwrap_err();
        assert!(e.contains("nested deeper"), "{e}");
        let ok = format!(
            "{}{}",
            "<a>".repeat(MAX_XML_DEPTH),
            "</a>".repeat(MAX_XML_DEPTH)
        );
        assert!(Element::parse(&ok).is_ok());
    }
}
