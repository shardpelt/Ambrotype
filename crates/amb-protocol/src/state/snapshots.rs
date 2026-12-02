// SPDX-License-Identifier: GPL-3.0-or-later
//! Snapshots: named copies of the settings, kept in the sidecar.

use super::*;

/// Most snapshots a photo keeps (each is a full copy of the settings, and all
/// go into the sidecar).
pub const MAX_SNAPSHOTS: usize = 50;
/// Longest snapshot name, in characters.
pub const MAX_SNAPSHOT_NAME: usize = 200;

impl DevelopState {
    /// The snapshots, in the order they were made.
    pub fn snapshots(&self) -> &[Snapshot] {
        &self.snapshots
    }

    /// Take another writer's snapshots as they are (not an edit: no history
    /// step), for a session that read their sidecar again.
    pub fn adopt_snapshots(&mut self, snapshots: Vec<Snapshot>) {
        self.snapshots = snapshots;
    }

    pub(super) fn snapshot(&self, name: &str) -> Result<&Snapshot, Error> {
        self.snapshots
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| Error::InvalidValue {
                name: "snapshot".into(),
                reason: format!("no snapshot named {name:?}"),
            })
    }

    /// Save, rename or delete a snapshot (the caller makes the undo step).
    pub(super) fn manage_snapshot(&mut self, cmd: &Command) -> Result<String, Error> {
        let clean = |name: &str| -> Result<String, Error> {
            let name = name.trim();
            if name.is_empty() {
                return Err(Error::InvalidValue {
                    name: "snapshot".into(),
                    reason: "a snapshot needs a name".into(),
                });
            }
            if name.chars().count() > MAX_SNAPSHOT_NAME {
                return Err(Error::InvalidValue {
                    name: "snapshot".into(),
                    reason: format!("a snapshot name is at most {MAX_SNAPSHOT_NAME} characters"),
                });
            }
            Ok(name.to_string())
        };
        Ok(match cmd {
            Command::SaveSnapshot { name } => {
                let name = clean(name)?;
                let settings = self.settings.clone();
                match self.snapshots.iter_mut().find(|s| s.name == name) {
                    Some(s) => {
                        s.settings = settings;
                        format!("updated snapshot {name:?}")
                    }
                    None => {
                        if self.snapshots.len() >= MAX_SNAPSHOTS {
                            return Err(Error::InvalidValue {
                                name: "snapshot".into(),
                                reason: format!(
                                    "a photo keeps at most {MAX_SNAPSHOTS} snapshots; delete one first"
                                ),
                            });
                        }
                        self.snapshots.push(Snapshot {
                            name: name.clone(),
                            settings,
                        });
                        format!("saved snapshot {name:?}")
                    }
                }
            }
            Command::RenameSnapshot { name, to } => {
                let to = clean(to)?;
                self.snapshot(name)?;
                if to != *name && self.snapshots.iter().any(|s| s.name == to) {
                    return Err(Error::InvalidValue {
                        name: "snapshot".into(),
                        reason: format!("there is already a snapshot named {to:?}"),
                    });
                }
                let s = self.snapshots.iter_mut().find(|s| s.name == *name);
                s.expect("checked above").name = to.clone();
                format!("renamed snapshot {name:?} to {to:?}")
            }
            Command::DeleteSnapshot { name } => {
                self.snapshot(name)?;
                self.snapshots.retain(|s| s.name != *name);
                format!("deleted snapshot {name:?}")
            }
            _ => unreachable!("not a snapshot command"),
        })
    }

    /// The snapshots as stored in a sidecar (JSON text), `None` when there are none.
    pub(super) fn snapshots_for_sidecar(&self) -> Option<String> {
        (!self.snapshots.is_empty())
            .then(|| serde_json::json!({ "version": 1, "snapshots": self.snapshots }).to_string())
    }

    /// Read stored snapshots (a bad one is skipped; past [`MAX_SNAPSHOTS`] the
    /// rest are left out, and a long name is cut).
    pub(super) fn restore_snapshots(&mut self, json: &serde_json::Value) {
        let Some(items) = json.get("snapshots").and_then(|v| v.as_array()) else {
            return;
        };
        for snap in parse_snapshots(items) {
            if self.snapshots.len() < MAX_SNAPSHOTS
                && !self.snapshots.iter().any(|s| s.name == snap.name)
            {
                self.snapshots.push(snap);
            }
        }
    }
}

/// Snapshots from stored JSON items: the first [`MAX_SNAPSHOTS`], a bad one
/// skipped, a long name cut.
pub(super) fn parse_snapshots(items: &[serde_json::Value]) -> Vec<Snapshot> {
    let mut out = Vec::new();
    for item in items.iter().take(MAX_SNAPSHOTS) {
        let name = item.get("name").and_then(|n| n.as_str());
        let settings = item.get("settings").and_then(|s| s.as_object());
        let (Some(name), Some(settings)) = (name, settings) else {
            continue;
        };
        let settings: Option<BTreeMap<String, Value>> = settings
            .iter()
            .map(|(k, v)| convert::value_from_saved(k, v).ok().map(|v| (k.clone(), v)))
            .collect();
        if let Some(settings) = settings {
            out.push(Snapshot {
                name: name.chars().take(MAX_SNAPSHOT_NAME).collect(),
                settings,
            });
        }
    }
    out
}
