// SPDX-License-Identifier: GPL-3.0-or-later
//! Text as XML holds it: the one place that escapes it, for sidecars,
//! presets and exports alike.

/// `s` ready to go between tags (`attr` false) or inside a double-quoted
/// attribute value (`attr` true). Characters XML 1.0 forbids (controls other
/// than tab, newline and return; U+FFFE and U+FFFF) are left out: one of them
/// makes Lightroom and exiftool refuse the whole file. In an attribute, tab,
/// newline and return become character references, because a conforming
/// parser turns raw ones into spaces (XML 1.0 section 3.3.3).
pub fn escape(s: &str, attr: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\'' if attr => out.push_str("&apos;"),
            '\t' if attr => out.push_str("&#x9;"),
            '\n' if attr => out.push_str("&#xA;"),
            '\r' if attr => out.push_str("&#xD;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_markup_and_drops_what_xml_forbids() {
        assert_eq!(escape("a<b>&\"'", false), "a&lt;b&gt;&amp;\"'");
        assert_eq!(escape("a<b>&\"'", true), "a&lt;b&gt;&amp;&quot;&apos;");
        assert_eq!(escape("a\u{0C}b\u{1}c\u{fffe}d\u{ffff}e", false), "abcde");
        assert_eq!(escape("a\tb\nc\r", false), "a\tb\nc\r");
        assert_eq!(escape("a\tb\nc\r", true), "a&#x9;b&#xA;c&#xD;");
    }
}
