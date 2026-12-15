// SPDX-License-Identifier: GPL-3.0-or-later
//! `.amb-export.json`: what a batch export made in a folder, and from what.
//! "Skip existing" trusts a file only when this says it came from the same
//! source with the same export settings; a file that is there for any other
//! reason is never written over (the new export takes another name).

use std::collections::BTreeMap;
use std::path::Path;

use amb_export::ExportSettings;

/// File name of the marker, in each folder the export writes into.
pub(crate) const MARKER: &str = ".amb-export.json";
/// The most a marker is read at: a folder of 100k outputs is about 20 MB of
/// JSON; a larger file is not ours, and counts as no marker.
const MAX_MARKER_BYTES: u64 = 64 * 1024 * 1024;

/// How one output was made.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Made {
    /// The photo, as its full path.
    pub source: String,
    /// [`settings_hash`] of the export.
    pub settings: String,
}

/// The records of one folder, by output file name.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Marker {
    files: BTreeMap<String, Made>,
}

impl Marker {
    /// The folder's marker; none, or one that can't be read, records nothing
    /// (so nothing is skipped: the safe side).
    pub fn load(dir: &Path) -> Marker {
        amb_presets::files::read_limited(&dir.join(MARKER), MAX_MARKER_BYTES)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        amb_presets::files::write_atomic(&dir.join(MARKER), &text)
            .map_err(|e| format!("{}: {e}", dir.join(MARKER).display()))
    }

    /// Whether `file` was made from `source` with these settings.
    pub fn knows(&self, file: &str, source: &str, settings: &str) -> bool {
        self.files
            .get(file)
            .is_some_and(|m| m.source == source && m.settings == settings)
    }

    pub fn record(&mut self, file: String, made: Made) {
        self.files.insert(file, made);
    }
}

/// FNV-1a over `text`, 64 bits as 16 hex digits: the same on every machine
/// and version (std's hashers promise neither). Not for security.
pub(crate) fn fnv_hex(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A hash of everything an export is made with.
pub(crate) fn settings_hash(export: &ExportSettings) -> String {
    fnv_hex(&format!("{export:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_tells_settings_apart() {
        assert_eq!(fnv_hex("a"), "af63dc4c8601ec8c");
        let mut a = ExportSettings::new(amb_export::Format::Jpeg);
        let h = settings_hash(&a);
        assert_eq!(h, settings_hash(&a.clone()));
        a.quality = 50;
        assert_ne!(h, settings_hash(&a));
    }

    #[test]
    fn a_marker_round_trips_and_a_bad_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("amb-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Marker::default();
        m.record(
            "a.jpg".into(),
            Made {
                source: "/x/a.nef".into(),
                settings: "1".into(),
            },
        );
        m.save(&dir).unwrap();
        let back = Marker::load(&dir);
        assert!(back.knows("a.jpg", "/x/a.nef", "1"));
        assert!(!back.knows("a.jpg", "/x/a.nef", "2"));
        std::fs::write(dir.join(MARKER), b"{not json").unwrap();
        assert!(!Marker::load(&dir).knows("a.jpg", "/x/a.nef", "1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
