// SPDX-License-Identifier: GPL-3.0-or-later
//! Develop state: a sparse Camera Raw settings map with undo/redo history.

mod files;
mod plan;
mod query;
mod snapshots;
pub use snapshots::{MAX_SNAPSHOT_NAME, MAX_SNAPSHOTS};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use amb_presets::color_grading;
use amb_presets::looks;
use amb_presets::registry::{Registry, TagInfo};
use amb_presets::white_balance;
use amb_presets::{Preset, Value};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::command::{Command, Query};
use crate::convert::{self, Clamp};
use crate::{Error, masks, red_eyes, sidecar, spots};

/// One setting's change. `None` means "not set" (the default applies).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub name: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// One undoable step.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryEntry {
    pub label: String,
    pub changes: Vec<Change>,
    /// Set by a snapshot step: the whole snapshot list before it. Undo puts it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots_before: Option<Vec<Snapshot>>,
    /// The whole snapshot list after the step. Redo puts it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots_after: Option<Vec<Snapshot>>,
}

/// About how many bytes a value holds: a node is 32, text adds its length.
fn value_bytes(v: &Value) -> usize {
    32 + match v {
        Value::Text(t) => t.len(),
        Value::Seq(items) => items.iter().map(value_bytes).sum(),
        Value::Alt(pairs) => pairs.iter().map(|(a, b)| a.len() + b.len() + 48).sum(),
        Value::Struct(map) => map.iter().map(|(k, v)| k.len() + value_bytes(v)).sum(),
        Value::Number(_) | Value::Bool(_) => 0,
    }
}

fn snapshots_bytes(list: &Option<Vec<Snapshot>>) -> usize {
    list.iter().flatten().map(|s| s.bytes()).sum()
}

impl Snapshot {
    fn bytes(&self) -> usize {
        self.name.len()
            + self
                .settings
                .iter()
                .map(|(k, v)| k.len() + value_bytes(v))
                .sum::<usize>()
    }
}

impl HistoryEntry {
    fn bytes(&self) -> usize {
        let changes: usize = self
            .changes
            .iter()
            .map(|c| {
                c.name.len()
                    + c.before.as_ref().map_or(0, value_bytes)
                    + c.after.as_ref().map_or(0, value_bytes)
            })
            .sum();
        self.label.len()
            + changes
            + snapshots_bytes(&self.snapshots_before)
            + snapshots_bytes(&self.snapshots_after)
    }

    pub(crate) fn settings_step(label: String, changes: Vec<Change>) -> Self {
        HistoryEntry {
            label,
            changes,
            snapshots_before: None,
            snapshots_after: None,
        }
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Outcome {
    /// The command's label (for undo/redo: the step that was reverted or re-applied).
    pub command: String,
    /// Settings that changed, sorted by name. Empty when nothing changed.
    pub diff: Vec<Change>,
    /// Numbers pulled back into their registry range.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub clamped: Vec<Clamp>,
    /// Other things worth telling the user (side effects, legacy tags, ...).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// Groups never copied from a preset file: they describe the preset, not an edit.
const PRESET_SKIPPED_GROUPS: &[&str] = &["metadata"];
/// Process-group tags copied from a preset (the rest describe the file's writer).
const PRESET_PROCESS_TAGS: &[&str] = &["ProcessVersion"];
/// Lightroom's own Upright analysis of one photo (`UprightTransform_N`, its
/// digests and estimates) is never copied from a preset or another photo's
/// sidecar: a stored matrix is rendered as it is, so it would give this photo
/// the other one's correction. The mode (`PerspectiveUpright`) is copied, and
/// the photo keeps its own analysis or has it found.
const PRESET_SKIPPED_PREFIX: &str = "Upright";

/// A named copy of the settings, kept with the photo (Lightroom's
/// Snapshots panel).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub name: String,
    pub settings: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DevelopState {
    settings: BTreeMap<String, Value>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    snapshots: Vec<Snapshot>,
    /// The history's first step isn't the photo's original state: older
    /// steps were left out (to keep the sidecar small), or the edit was read
    /// with no history of ours (an older version, another app).
    trimmed: bool,
}

/// Most of a sidecar the stored history may take; older steps are left out
/// past it. Brush strokes store the whole mask before and after, so a long
/// painting session would otherwise grow without bound.
const HISTORY_BUDGET: usize = 512 * 1024;

/// Most memory (bytes, estimated from the values' sizes) the undo and redo
/// lists may hold in the editor; the oldest steps go first, as with
/// [`HISTORY_BUDGET`]. Every command copies the state for a rollback, so an
/// unbounded history made a long painting session slower with each stroke.
pub const MAX_HISTORY_BYTES: usize = 64 * 1024 * 1024;

/// A fingerprint of settings (FNV-1a over their JSON; stable across runs).
fn fingerprint(settings: &BTreeMap<String, Value>) -> String {
    let json = serde_json::to_string(settings).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

impl DevelopState {
    pub fn new() -> Self {
        Self::default()
    }

    /// A state holding `settings` (normalised to typed values), with no history.
    pub fn from_settings(mut settings: BTreeMap<String, Value>) -> Self {
        color_grading::rename_old(&mut settings);
        DevelopState {
            settings: settings
                .into_iter()
                .map(|(k, v)| {
                    let v = convert::normalise(&k, v);
                    (k, v)
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn settings(&self) -> &BTreeMap<String, Value> {
        &self.settings
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.settings.get(name)
    }

    pub fn undo_stack(&self) -> &[HistoryEntry] {
        &self.undo
    }

    pub fn redo_stack(&self) -> &[HistoryEntry] {
        &self.redo
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The history doesn't reach back to the photo's original state (older
    /// steps were left out of the sidecar, or the edit came without them).
    pub fn history_trimmed(&self) -> bool {
        self.trimmed
    }

    // ---- commands ----------------------------------------------------------

    /// Run one command. On error the state is unchanged.
    pub fn execute(&mut self, cmd: &Command) -> Result<Outcome, Error> {
        let outcome = self.execute_step(cmd);
        self.trim_history();
        outcome
    }

    fn execute_step(&mut self, cmd: &Command) -> Result<Outcome, Error> {
        // Setting the film stock by name brings the stock's grain and glow too.
        if let Command::SetParam { name, value } = cmd
            && name == "amb:FilmStock"
            && let Some(id) = value.as_str()
        {
            return self.execute_step(&Command::SetFilmStock { id: id.into() });
        }
        match cmd {
            Command::Undo => {
                if let Some(entry) = self.undo.last() {
                    let mut back = self.settings.clone();
                    for c in &entry.changes {
                        set_or_remove(&mut back, &c.name, c.before.clone());
                    }
                    refuse_ai(&self.settings, &back)?;
                }
                let entry = self.undo.pop().ok_or(Error::NothingToUndo)?;
                for c in &entry.changes {
                    set_or_remove(&mut self.settings, &c.name, c.before.clone());
                }
                if let Some(list) = &entry.snapshots_before {
                    self.snapshots = list.clone();
                }
                let diff = entry
                    .changes
                    .iter()
                    .map(|c| Change {
                        name: c.name.clone(),
                        before: c.after.clone(),
                        after: c.before.clone(),
                    })
                    .collect();
                let outcome = Outcome {
                    command: format!("undo {}", entry.label),
                    diff,
                    clamped: Vec::new(),
                    notes: Vec::new(),
                };
                self.redo.push(entry);
                Ok(outcome)
            }
            Command::Redo => {
                if let Some(entry) = self.redo.last() {
                    let mut again = self.settings.clone();
                    for c in &entry.changes {
                        set_or_remove(&mut again, &c.name, c.after.clone());
                    }
                    refuse_ai(&self.settings, &again)?;
                }
                let entry = self.redo.pop().ok_or(Error::NothingToRedo)?;
                for c in &entry.changes {
                    set_or_remove(&mut self.settings, &c.name, c.after.clone());
                }
                if let Some(list) = &entry.snapshots_after {
                    self.snapshots = list.clone();
                }
                let outcome = Outcome {
                    command: format!("redo {}", entry.label),
                    diff: entry.changes.clone(),
                    clamped: Vec::new(),
                    notes: Vec::new(),
                };
                self.undo.push(entry);
                Ok(outcome)
            }
            Command::SaveSnapshot { .. }
            | Command::RenameSnapshot { .. }
            | Command::DeleteSnapshot { .. } => {
                let before = self.snapshots.clone();
                let note = self.manage_snapshot(cmd)?;
                if before != self.snapshots {
                    self.undo.push(HistoryEntry {
                        label: cmd.label(),
                        changes: Vec::new(),
                        snapshots_before: Some(before),
                        snapshots_after: Some(self.snapshots.clone()),
                    });
                    self.redo.clear();
                }
                Ok(Outcome {
                    command: cmd.label(),
                    diff: Vec::new(),
                    clamped: Vec::new(),
                    notes: vec![note],
                })
            }
            _ => {
                let mut next = self.settings.clone();
                let mut clamped = Vec::new();
                let mut notes = Vec::new();
                self.plan(cmd, &mut next, &mut clamped, &mut notes)?;
                refuse_ai(&self.settings, &next)?;
                let diff = diff_maps(&self.settings, &next);
                let label = cmd.label();
                if diff.is_empty() {
                    notes.push("no change".into());
                } else {
                    self.settings = next;
                    self.undo
                        .push(HistoryEntry::settings_step(label.clone(), diff.clone()));
                    self.redo.clear();
                }
                Ok(Outcome {
                    command: label,
                    diff,
                    clamped,
                    notes,
                })
            }
        }
    }

    /// Take `settings` as they are, as one undo step labelled `label`: an
    /// edit made elsewhere (another app, or an AI agent, writing the
    /// sidecar). Returns the changes (none when nothing differs).
    pub fn adopt(&mut self, settings: BTreeMap<String, Value>, label: &str) -> Vec<Change> {
        let diff = diff_maps(&self.settings, &settings);
        if !diff.is_empty() {
            self.settings = settings;
            self.undo
                .push(HistoryEntry::settings_step(label.to_string(), diff.clone()));
            self.redo.clear();
            self.trim_history();
        }
        diff
    }

    /// Drop the oldest steps while the lists pass [`MAX_HISTORY_BYTES`].
    /// shortcut: walks the kept steps on every push (bounded by the cap), no running total.
    fn trim_history(&mut self) {
        let mut total = 0;
        let mut keep_from = 0;
        for (i, e) in self.undo.iter().enumerate().rev() {
            total += e.bytes();
            if total > MAX_HISTORY_BYTES {
                keep_from = i + 1;
                break;
            }
        }
        total += self.redo.iter().map(HistoryEntry::bytes).sum::<usize>();
        while total > MAX_HISTORY_BYTES && !self.redo.is_empty() {
            total -= self.redo.remove(0).bytes();
            self.trimmed = true;
        }
        if keep_from > 0 {
            self.undo.drain(..keep_from);
            self.trimmed = true;
        }
    }

    /// Bytes the history holds (an estimate).
    pub fn history_bytes(&self) -> usize {
        self.undo
            .iter()
            .chain(&self.redo)
            .map(HistoryEntry::bytes)
            .sum()
    }

    /// Would these commands put the first AI part into an edit that holds
    /// none? The editor asks the person once before it does ([`ai_parts`]).
    /// A command that fails counts as no: the real run reports why.
    ///
    /// [`ai_parts`]: amb_presets::ai_free::ai_parts
    pub fn adds_first_ai_part(&self, cmds: &[Command]) -> bool {
        use amb_presets::ai_free::ai_parts;
        if !ai_parts(self.settings()).is_empty() {
            return false;
        }
        let mut trial = self.clone();
        trial.execute_all(cmds).is_ok() && !ai_parts(trial.settings()).is_empty()
    }

    /// Run several commands as one transaction: if any fails, the state is
    /// left exactly as it was and the error names the failing command.
    pub fn execute_all(&mut self, cmds: &[Command]) -> Result<Vec<Outcome>, Error> {
        let outcomes = self.run_all(cmds);
        self.trim_history();
        outcomes
    }

    fn run_all(&mut self, cmds: &[Command]) -> Result<Vec<Outcome>, Error> {
        let saved = self.clone();
        let mut outcomes = Vec::with_capacity(cmds.len());
        for (i, cmd) in cmds.iter().enumerate() {
            match self.execute_step(cmd) {
                Ok(o) => outcomes.push(o),
                Err(e) => {
                    *self = saved;
                    return Err(Error::InCommand {
                        index: i,
                        label: cmd.label(),
                        source: Box::new(e),
                    });
                }
            }
        }
        Ok(outcomes)
    }

    /// Like [`execute_all`](Self::execute_all), but the commands become a
    /// single undo step labelled `label` (e.g. a colour-wheel drag that sets
    /// hue and saturation, or a white-balance pick). Undo/redo commands are
    /// not allowed inside a group.
    pub fn execute_grouped(
        &mut self,
        label: &str,
        cmds: &[Command],
    ) -> Result<Vec<Outcome>, Error> {
        if cmds
            .iter()
            .any(|c| matches!(c, Command::Undo | Command::Redo))
        {
            return Err(Error::InvalidValue {
                name: label.to_string(),
                reason: "undo/redo cannot be part of a grouped edit".into(),
            });
        }
        let depth = self.undo.len();
        let outcomes = self.run_all(cmds)?;
        if self.undo.len() > depth + 1 {
            // Merge the new steps: first "before" and last "after" per setting.
            let steps: Vec<HistoryEntry> = self.undo.drain(depth..).collect();
            let mut changes: Vec<Change> = Vec::new();
            let snaps = (
                steps.iter().find_map(|s| s.snapshots_before.clone()),
                steps.iter().rev().find_map(|s| s.snapshots_after.clone()),
            );
            for step in steps {
                for c in step.changes {
                    match changes.iter_mut().find(|e| e.name == c.name) {
                        Some(existing) => existing.after = c.after,
                        None => changes.push(c),
                    }
                }
            }
            changes.retain(|c| c.before != c.after);
            changes.sort_by(|a, b| a.name.cmp(&b.name));
            if !changes.is_empty() || snaps.0 != snaps.1 {
                self.undo.push(HistoryEntry {
                    label: label.to_string(),
                    changes,
                    snapshots_before: snaps.0,
                    snapshots_after: snaps.1,
                });
            }
        } else if let Some(last) = self.undo.get_mut(depth) {
            last.label = label.to_string();
        }
        self.trim_history();
        Ok(outcomes)
    }
}

/// Registry info for a settable name, or an error with suggestions.
pub(super) fn known(name: &str) -> Result<TagInfo, Error> {
    Catalog::builtin()
        .lookup(name)
        .ok_or_else(|| Error::UnknownTag {
            name: name.to_string(),
            suggestions: Catalog::builtin().suggest(name),
        })
}

pub(super) fn known_group(group: &str) -> Result<(), Error> {
    let c = Catalog::builtin();
    if c.group(group).is_some() {
        return Ok(());
    }
    Err(Error::UnknownGroup {
        name: group.to_string(),
        suggestions: c.suggest_group(group),
        known: c.groups().iter().map(|g| g.name.clone()).collect(),
    })
}

pub(super) fn group_of(name: &str) -> Option<String> {
    Registry::builtin().lookup(name).map(|i| i.group)
}

/// AI-free mode ([`amb_presets::ai_free`]): a change may not add an AI part
/// (an AI setting, a mask that needs a model, an AI Remove spot). The one
/// check every command passes, so the editor, `amb` and the MCP server hit
/// it alike; it compares what the edit holds before and after, so a preset,
/// a snapshot, an undo or a duplicated mask can't bring one in either.
fn refuse_ai(
    before: &BTreeMap<String, Value>,
    after: &BTreeMap<String, Value>,
) -> Result<(), Error> {
    if !amb_presets::ai_free::on() {
        return Ok(());
    }
    let added = amb_presets::ai_free::added(before, after);
    if added.is_empty() {
        return Ok(());
    }
    Err(Error::AiFree(format!(
        "{} (not done: {})",
        amb_presets::ai_free::MESSAGE,
        added.join(", ")
    )))
}

fn set_or_remove(map: &mut BTreeMap<String, Value>, name: &str, value: Option<Value>) {
    match value {
        Some(v) => {
            map.insert(name.to_string(), v);
        }
        None => {
            map.remove(name);
        }
    }
}

fn diff_maps(before: &BTreeMap<String, Value>, after: &BTreeMap<String, Value>) -> Vec<Change> {
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names
        .into_iter()
        .filter(|n| !convert::same(before.get(*n), after.get(*n)))
        .map(|n| Change {
            name: n.clone(),
            before: before.get(n).cloned(),
            after: after.get(n).cloned(),
        })
        .collect()
}
