// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading and writing a state: XMP, JSON, the history in a sidecar.

use super::*;

impl DevelopState {
    // ---- persistence -------------------------------------------------------

    /// Parse an XMP packet (sidecar or preset) into a fresh state, with the
    /// edit history stored in it when that history ends at these settings
    /// (if another app changed them since, it no longer fits and is dropped).
    pub fn from_xmp_str(text: &str) -> Result<Self, Error> {
        let preset = Preset::parse_xmp(text).map_err(|e| Error::Load(e.to_string()))?;
        let mut state = Self::from_settings(preset.settings);
        if let Some(history) = sidecar::read_history(text) {
            state.restore_history(&history);
        }
        // An edit with no history of ours (an older version, another app):
        // History starts at it, not at the photo's original.
        if state.undo.is_empty() && state.redo.is_empty() {
            state.trimmed = amb_presets::process::changes_look(&state.settings);
        }
        if let Some(snapshots) = sidecar::read_snapshots(text) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&snapshots) {
                state.restore_snapshots(&json);
            }
        }
        Ok(state)
    }

    /// Take the stored history if it is ours and ends at the current settings.
    fn restore_history(&mut self, text: &str) {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        let fits = json.get("version").and_then(|v| v.as_u64()) == Some(1)
            && json.get("settings").and_then(|v| v.as_str()) == Some(&fingerprint(&self.settings));
        if !fits {
            return;
        }
        let stack = |key: &str| -> Option<Vec<HistoryEntry>> {
            json.get(key)?
                .as_array()?
                .iter()
                .map(|e| entry_from_json(e).ok().and_then(checked_entry))
                .collect()
        };
        if let (Some(undo), Some(redo)) = (stack("undo"), stack("redo")) {
            self.undo = undo;
            self.redo = redo;
            self.trimmed = json.get("trimmed").and_then(|v| v.as_bool()) == Some(true);
        }
    }

    /// The history as stored in a sidecar (JSON text), `None` when there is
    /// none. It carries a fingerprint of the settings as they will read back
    /// from the sidecar, and keeps the newest steps within [`HISTORY_BUDGET`].
    fn history_for_sidecar(&self) -> Option<String> {
        if self.undo.is_empty() && self.redo.is_empty() {
            return None;
        }
        let written = Self::from_settings(
            Preset::parse_xmp(&self.to_xmp())
                .map(|p| p.settings)
                .unwrap_or_default(),
        );
        let mut budget = HISTORY_BUDGET;
        let mut keep = |entries: &[HistoryEntry]| -> Vec<serde_json::Value> {
            // Newest (last) first, then back in order.
            let mut kept: Vec<serde_json::Value> = Vec::new();
            for e in entries.iter().rev() {
                let json = serde_json::to_value(e).unwrap_or_default();
                let size = json.to_string().len();
                if size > budget {
                    break;
                }
                budget -= size;
                kept.push(json);
            }
            kept.reverse();
            kept
        };
        let undo = keep(&self.undo);
        let redo = keep(&self.redo);
        let trimmed = self.trimmed || undo.len() < self.undo.len();
        let json = serde_json::json!({
            "version": 1,
            "settings": fingerprint(&written.settings),
            "trimmed": trimmed,
            "undo": undo,
            "redo": redo,
        });
        Some(json.to_string())
    }

    /// The settings as a standalone XMP packet, naming the current process
    /// version when they name none, as a sidecar does (so the history's
    /// fingerprint matches what the sidecar reads back as).
    pub fn to_xmp(&self) -> String {
        let named = amb_presets::process::with_current(&self.settings);
        let settings = named.as_ref().unwrap_or(&self.settings);
        amb_presets::xmp_writer::write_packet(settings, amb_presets::is_signed_tag)
    }

    /// JSON form: `{"format": "ambrotype-develop-state", "version": 1,
    /// "settings": {...}, "history": {"undo": [...], "redo": [...]}}`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "format": "ambrotype-develop-state",
            "version": 1,
            "settings": self.settings,
            "history": { "undo": self.undo, "redo": self.redo },
            "snapshots": self.snapshots,
        })
    }

    /// Read the JSON form. A bare settings object (as printed by
    /// `amb preset dump` under "settings") is accepted too.
    pub fn from_json_str(text: &str) -> Result<Self, Error> {
        let json: serde_json::Value =
            serde_json::from_str(text).map_err(|e| Error::Json(format!("invalid JSON: {e}")))?;
        let obj = json
            .as_object()
            .ok_or_else(|| Error::Json("state must be a JSON object".into()))?;
        let settings_json = match obj.get("settings") {
            Some(s) => s
                .as_object()
                .ok_or_else(|| Error::Json("\"settings\" must be an object".into()))?,
            None => obj,
        };
        let mut settings = BTreeMap::new();
        for (name, v) in settings_json {
            settings.insert(name.clone(), convert::value_from_saved(name, v)?);
        }
        let history = obj.get("history");
        let stack = |key: &str| -> Result<Vec<HistoryEntry>, Error> {
            let Some(items) = history.and_then(|h| h.get(key)) else {
                return Ok(Vec::new());
            };
            let items = items
                .as_array()
                .ok_or_else(|| Error::Json(format!("history.{key} must be an array")))?;
            items.iter().map(entry_from_json).collect()
        };
        let mut state = DevelopState {
            settings,
            undo: stack("undo")?,
            redo: stack("redo")?,
            ..DevelopState::default()
        };
        state.restore_snapshots(&json);
        Ok(state)
    }

    /// Load from a file: `.json` uses the JSON form, anything else is read as
    /// XMP (sidecars, presets, files with an embedded XMP packet, .lrtemplate).
    pub fn load(path: &Path) -> Result<Self, Error> {
        let at = |e: String| Error::Load(format!("{}: {e}", path.display()));
        if has_extension(path, "json") {
            let text = std::fs::read_to_string(path).map_err(|e| at(e.to_string()))?;
            return Self::from_json_str(&text).map_err(|e| at(e.to_string()));
        }
        if has_extension(path, "xmp") {
            // A sidecar: with its stored history. A Lightroom catalogue
            // opened in place may know it better (`amb_presets::linked`).
            let text = match amb_presets::linked::read(path).map_err(|e| unread(path, e))? {
                Some(t) => t,
                None => std::fs::read_to_string(path).map_err(|e| at(e.to_string()))?,
            };
            return Self::from_xmp_str(&text).map_err(|e| at(e.to_string()));
        }
        let preset = Preset::from_path(path).map_err(|e| at(e.to_string()))?;
        Ok(Self::from_settings(preset.settings))
    }

    /// [`load`](Self::load) a sidecar, or a new state when there is none
    /// (and no Lightroom catalogue opened in place knows its photo).
    pub fn load_or_new(path: &Path) -> Result<Self, Error> {
        Self::load_or_inside(path, || Ok(None)).map(|(state, _)| state)
    }

    /// [`load_or_new`](Self::load_or_new) for the sidecar of a photo that
    /// may keep an edit inside its own file, as Lightroom writes a DNG's or
    /// a JPEG's. `inside` reads that XMP packet (`amb_library::edit` is the
    /// one place that does); it is asked only when there is no sidecar and
    /// no catalogue that knows the photo. The edit is then the one inside:
    /// started from nothing, the sidecar saved next would hide the photo's
    /// own edit. The packet comes back with it, to save with
    /// ([`save_merged`](Self::save_merged)) so its rating and keywords reach
    /// the new sidecar. A packet that isn't XMP we can read is left alone; a
    /// photo that can't be read is `inside`'s error. A catalogue that may
    /// know the photo and can't be read now is an error too.
    pub fn load_or_inside(
        path: &Path,
        inside: impl FnOnce() -> Result<Option<String>, Error>,
    ) -> Result<(Self, Option<String>), Error> {
        if path.exists() {
            return Ok((Self::load(path)?, None));
        }
        // An error, not "no sidecar", for a link to one that is away.
        match amb_presets::linked::read(path).map_err(|e| unread(path, e))? {
            Some(text) => Self::from_xmp_str(&text)
                .map(|state| (state, None))
                .map_err(|e| Error::Load(format!("{}: {e}", path.display()))),
            None => Ok(Self::inside_or_new(inside()?)),
        }
    }

    /// The edit a photo keeps inside its own file (`inside`: that XMP
    /// packet), with the packet. A new edit, and no packet, when the photo
    /// has none or it isn't XMP we can read: it is left alone.
    pub fn inside_or_new(inside: Option<String>) -> (Self, Option<String>) {
        inside
            .and_then(|text| Some((Self::from_xmp_str(&text).ok()?, Some(text))))
            .unwrap_or_else(|| (Self::new(), None))
    }

    /// Save to `.json` or `.xmp`, both with the history (in the XMP as
    /// `amblib:History`, newest steps first if it is long). When the XMP
    /// file already exists, its non-Camera-Raw metadata (rating, keywords, ...)
    /// is preserved. Writes atomically (temporary file, then rename).
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        self.save_merged(path, None)
    }

    /// Like [`save`](Self::save), but for `.xmp` the non-Camera-Raw metadata
    /// comes from `base` (the XMP text of the sidecar the state was loaded
    /// from) instead of from whatever already exists at `path`. Use it when
    /// writing an edit to a different file, so the photo's own rating,
    /// keywords and history travel with it. `None` behaves like `save`.
    /// A first `.xmp` is refused while a catalogue that may know its photo
    /// can't be read: it would hide the edit there.
    pub fn save_merged(&self, path: &Path, base: Option<&str>) -> Result<(), Error> {
        let text = if has_extension(path, "json") {
            let mut s = serde_json::to_string_pretty(&self.to_json())
                .map_err(|e| Error::Json(e.to_string()))?;
            s.push('\n');
            s
        } else if has_extension(path, "xmp") {
            let history = self.history_for_sidecar();
            let snapshots = self.snapshots_for_sidecar();
            // What a reader sees now: the file, or a Lightroom catalogue
            // opened in place, whose metadata stays.
            let now = || amb_presets::linked::read(path).map_err(|e| unread(path, e));
            let original = match base {
                Some(base) => {
                    if !path.exists() {
                        now()?;
                    }
                    base.to_string()
                }
                None => now()?.unwrap_or_default(),
            };
            let stored = sidecar::Stored {
                history: history.as_deref(),
                snapshots: snapshots.as_deref(),
            };
            sidecar::merge_with_stored(&original, &self.settings, stored)?
        } else {
            return Err(Error::Io(format!(
                "refusing to write {}: develop state is saved only as .xmp or .json",
                path.display()
            )));
        };
        sidecar::write_atomic(path, &text)
    }
}

/// The error for a sidecar that can't be read, or in its own words for a
/// linked catalogue that can't.
fn unread(path: &Path, e: std::io::Error) -> Error {
    let why = amb_presets::linked::unknown(&e);
    Error::Io(why.unwrap_or_else(|| format!("{}: {e}", path.display())))
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn entry_from_json(json: &serde_json::Value) -> Result<HistoryEntry, Error> {
    let bad = || Error::Json("history entries need \"label\" and \"changes\"".into());
    let label = json.get("label").and_then(|l| l.as_str()).ok_or_else(bad)?;
    let changes = json
        .get("changes")
        .and_then(|c| c.as_array())
        .ok_or_else(bad)?;
    let side = |c: &serde_json::Value, key: &str, name: &str| -> Result<Option<Value>, Error> {
        match c.get(key) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(v) => convert::value_from_saved(name, v).map(Some),
        }
    };
    let changes = changes
        .iter()
        .map(|c| {
            let name = c.get("name").and_then(|n| n.as_str()).ok_or_else(bad)?;
            Ok(Change {
                name: name.to_string(),
                before: side(c, "before", name)?,
                after: side(c, "after", name)?,
            })
        })
        .collect::<Result<_, Error>>()?;
    let snaps = |key: &str| {
        json.get(key)
            .and_then(|v| v.as_array())
            .map(|items| snapshots::parse_snapshots(items))
    };
    Ok(HistoryEntry {
        label: label.to_string(),
        changes,
        snapshots_before: snaps("snapshots_before"),
        snapshots_after: snaps("snapshots_after"),
    })
}

/// Longest setting name a stored history step may carry that the registry
/// doesn't know (a preset's own tag).
const MAX_STEP_NAME: usize = 100;

/// A stored step with every name and value checked the way `set_param`
/// checks them, so a forged sidecar can't put an out-of-range value or an
/// unwritable name into the settings through Undo. `None`: the step is
/// dropped (a history is trusted whole or not at all, so its caller then
/// keeps no history).
fn checked_entry(mut entry: HistoryEntry) -> Option<HistoryEntry> {
    for c in &mut entry.changes {
        let known = Registry::builtin().lookup(&c.name);
        let plain = !c.name.is_empty()
            && c.name.len() <= MAX_STEP_NAME
            && c.name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == ':' || ch == '_');
        if known.is_none() && !plain {
            return None;
        }
        for side in [&mut c.before, &mut c.after] {
            let (Some(info), Some(v)) = (known.as_ref(), side.as_ref()) else {
                continue;
            };
            if matches!(info.kind.as_str(), "number" | "bool" | "enum") {
                let json = serde_json::to_value(v).ok()?;
                *side = Some(convert::value_from_command(info, &json, &mut Vec::new()).ok()?);
            }
        }
    }
    Some(entry)
}
