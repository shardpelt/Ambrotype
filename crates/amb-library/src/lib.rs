// SPDX-License-Identifier: GPL-3.0-or-later
//! Library operations that work on folders of photos and their XMP
//! sidecars, shared by the `amb` tool and the editor. The files are the
//! library; the catalogue only remembers what was read from them.

pub mod ai_free;
pub mod catalog;
pub mod collections;
pub mod contact;
pub mod duplicates;
pub mod edit;
pub mod files;
pub mod flat_fields;
pub mod folder;
pub mod gpx;
pub mod import;
pub mod info;
pub mod insights;
pub mod keywords;
pub mod lensdb;
pub mod lightroom;
pub mod look;
pub mod lrcat;
pub mod places;
pub mod roots;
pub mod safety;
pub mod search;
pub mod smart;
pub mod styles;
pub mod virtual_copy;
pub mod watermarks;

use std::path::PathBuf;

/// The editor's config folder, shared by the editor and `amb`:
/// `~/.config/org.ambrotype.editor` on Linux, under
/// `~/Library/Application Support` on macOS and `%APPDATA%` on Windows.
pub fn editor_config_dir() -> Option<PathBuf> {
    let env = |v: &str| {
        std::env::var_os(v)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    let config = if cfg!(windows) {
        env("APPDATA")?
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
    };
    Some(config.join("org.ambrotype.editor"))
}

/// Where the running editor says how to reach its agent control port
/// (`{ "port", "token", "pid" }`), when "Let AI agents drive the editor" is on:
/// the editor writes it, `amb editor` and the MCP tools read it.
pub fn agent_control_file() -> Option<PathBuf> {
    Some(editor_config_dir()?.join("agent-control.json"))
}

/// A file name made from a name people typed: lower case, letters and
/// digits, dashes between words, at most 60 characters; `fallback` when
/// nothing is left. Saved styles and the editor's looks use it.
pub fn slug(name: &str, fallback: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').chars().take(60).collect::<String>();
    if s.is_empty() { fallback.into() } else { s }
}
