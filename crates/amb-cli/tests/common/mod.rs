// SPDX-License-Identifier: GPL-3.0-or-later
//! Source-reading helpers the guard tests share: blanking comments and
//! strings, and a Rust file's production lines (docs/codestyle.md §3, §12).
// Each test binary uses only part of this.
#![allow(dead_code)]

/// `src` with comments, strings and character literals blanked, their line
/// breaks kept, so the braces left are the code's (as tools/code-metrics.py).
pub fn quiet(src: &str, rust: bool) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match literal_end(b, i, rust) {
            Some(end) => {
                out.extend(b[i..end].iter().filter(|&&c| c == b'\n'));
                i = end;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where the comment or literal that starts at `i` ends, if one starts there.
pub fn literal_end(b: &[u8], i: usize, rust: bool) -> Option<usize> {
    let at = |from: usize, s: &[u8]| b[from..].starts_with(s);
    let past = |from: usize, s: &[u8]| {
        b[from..]
            .windows(s.len())
            .position(|w| w == s)
            .map_or(b.len(), |p| from + p + s.len())
    };
    // A quoted literal from its opening quote at `q`, with `\` escapes.
    let quoted = |q: usize, multiline: bool| {
        let mut j = q + 1;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 2,
                b'\n' if !multiline => return None,
                c if c == b[q] => return Some(j + 1),
                _ => j += 1,
            }
        }
        multiline.then_some(b.len())
    };
    if at(i, b"//") {
        return Some(past(i, b"\n") - usize::from(b[..past(i, b"\n")].ends_with(b"\n")));
    }
    if at(i, b"/*") {
        return Some(past(i + 2, b"*/"));
    }
    if !rust {
        return match b[i] {
            b'`' => quoted(i, true),
            b'\'' | b'"' => quoted(i, false),
            _ => None,
        };
    }
    let word_before = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
    let raw = if at(i, b"br") { i + 2 } else { i + 1 };
    if !word_before && (at(i, b"r") || at(i, b"br")) {
        let hashes = b[raw..].iter().take_while(|&&c| c == b'#').count();
        if b.get(raw + hashes) == Some(&b'"') {
            let close: Vec<u8> = std::iter::once(b'"')
                .chain(std::iter::repeat_n(b'#', hashes))
                .collect();
            return Some(past(raw + hashes + 1, &close));
        }
    }
    let q = if at(i, b"b\"") || at(i, b"b'") {
        i + 1
    } else {
        i
    };
    match b[q] {
        b'"' => quoted(q, true),
        // A character literal ('x', '\n'), not a lifetime ('a).
        b'\'' if b.get(q + 1) == Some(&b'\\') => (b.get(q + 3) == Some(&b'\'')).then_some(q + 4),
        b'\'' => {
            let len = match b.get(q + 1)? {
                c if *c < 0x80 => 1,
                c if *c >= 0xF0 => 4,
                c if *c >= 0xE0 => 3,
                _ => 2,
            };
            (*b.get(q + 1)? != b'\'' && b.get(q + 1 + len) == Some(&b'\'')).then_some(q + 2 + len)
        }
        _ => None,
    }
}

/// The lines of `text` without its `#[cfg(test)]` items. An item is the
/// attribute line, the attribute lines after it, then one line ending in `;`
/// or everything up to the brace that closes it (counted on quieted text, so
/// braces, and a `#[cfg(test)]` inside a string, don't count). Lines come back as written.
pub fn production_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let q = quiet(text, true);
    let quiet_lines: Vec<&str> = q.lines().collect();
    assert_eq!(lines.len(), quiet_lines.len(), "quiet() changed the lines");
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !quiet_lines[i].trim_start().starts_with("#[cfg(test)]") {
            out.push(lines[i]);
            i += 1;
            continue;
        }
        i += 1;
        while i < lines.len() && quiet_lines[i].trim_start().starts_with("#[") {
            i += 1;
        }
        if i >= lines.len() {
            break;
        }
        if quiet_lines[i].trim_end().ends_with(';') {
            i += 1;
            continue;
        }
        let (mut depth, mut started) = (0i64, false);
        while i < lines.len() {
            let l = quiet_lines[i];
            depth += l.matches('{').count() as i64 - l.matches('}').count() as i64;
            started |= l.contains('{');
            i += 1;
            if started && depth <= 0 {
                break;
            }
        }
    }
    out
}
