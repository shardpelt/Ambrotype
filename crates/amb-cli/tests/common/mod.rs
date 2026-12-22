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
            b'/' => js_regex_end(b, i),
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
        // '\u{7b}' is longer than the one-letter escapes ('\n').
        b'\'' if b.get(q + 1) == Some(&b'\\') && b.get(q + 2) == Some(&b'u') => {
            let end = b[q + 3..].iter().take(10).position(|&c| c == b'\'')?;
            Some(q + 4 + end)
        }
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

/// Where a JS regex literal that starts at the `/` at `i` ends: a `/` after
/// `( , = : [ ! & | ? { } ;` or first on its line, closed by an unescaped `/`
/// on the same line (a `/` inside `[...]` doesn't close it). Else a division.
fn js_regex_end(b: &[u8], i: usize) -> Option<usize> {
    let prev = b[..i].iter().rev().find(|c| **c != b' ' && **c != b'\t');
    if !matches!(
        prev,
        None | Some(
            b'\n'
                | b'('
                | b','
                | b'='
                | b':'
                | b'['
                | b'!'
                | b'&'
                | b'|'
                | b'?'
                | b'{'
                | b'}'
                | b';'
        )
    ) {
        return None;
    }
    let (mut j, mut class) = (i + 1, false);
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'\n' => return None,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return Some(j + 1),
            _ => {}
        }
        j += 1;
    }
    None
}

/// The lines of `text` without its `#[cfg(test)]` (or `all(test, …)`) items. An item is the
/// attribute line, the attribute, comment and blank lines after it, then
/// lines up to the first where `{ [ (` are closed and the line ends in `;`,
/// `}` or `,` (counted on quieted text, so brackets in strings don't count). Lines come back as written.
pub fn production_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let q = quiet(text, true);
    let quiet_lines: Vec<&str> = q.lines().collect();
    assert_eq!(lines.len(), quiet_lines.len(), "quiet() changed the lines");
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = quiet_lines[i].trim_start();
        if !["#[cfg(test)]", "#[cfg(all(test,"]
            .iter()
            .any(|a| line.starts_with(a))
        {
            out.push(lines[i]);
            i += 1;
            continue;
        }
        i += 1;
        // Comments are blank on the quieted lines, so they skip with the blanks.
        while i < lines.len() && {
            let l = quiet_lines[i].trim_start();
            l.is_empty() || l.starts_with("#[")
        } {
            i += 1;
        }
        let mut depth = 0i64;
        while i < lines.len() {
            let l = quiet_lines[i];
            depth += l.matches(['{', '[', '(']).count() as i64
                - l.matches(['}', ']', ')']).count() as i64;
            i += 1;
            if depth <= 0 && l.trim_end().ends_with([';', '}', ',']) {
                break;
            }
        }
    }
    out
}
