// SPDX-License-Identifier: GPL-3.0-or-later
//! The undo history: snapshot steps, the in-memory cap, and a history read
//! from a sidecar that nobody here wrote.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use amb_presets::Value;
use amb_protocol::state::{MAX_SNAPSHOT_NAME, MAX_SNAPSHOTS};
use amb_protocol::{Command, DevelopState};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "amb-history-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn set(name: &str, value: serde_json::Value) -> Command {
    Command::SetParam {
        name: name.into(),
        value,
    }
}

fn save(name: &str) -> Command {
    Command::SaveSnapshot { name: name.into() }
}

fn names(s: &DevelopState) -> Vec<String> {
    s.snapshots().iter().map(|s| s.name.clone()).collect()
}

#[test]
fn snapshot_save_replace_rename_and_delete_undo_and_redo() {
    let mut s = DevelopState::new();
    s.execute(&set("Exposure2012", json!(1.0))).unwrap();
    s.execute(&save("A")).unwrap();
    assert_eq!(names(&s), ["A"]);
    s.execute(&Command::Undo).unwrap();
    assert!(s.snapshots().is_empty());
    s.execute(&Command::Redo).unwrap();
    assert_eq!(names(&s), ["A"]);

    // Saving over a name replaces it, and Undo brings the old one back.
    s.execute(&set("Exposure2012", json!(2.0))).unwrap();
    s.execute(&save("A")).unwrap();
    let new = |s: &DevelopState| s.snapshots()[0].settings["Exposure2012"].as_f64();
    assert_eq!(new(&s), Some(2.0));
    s.execute(&Command::Undo).unwrap();
    assert_eq!(new(&s), Some(1.0));
    s.execute(&Command::Redo).unwrap();
    assert_eq!(new(&s), Some(2.0));

    s.execute(&Command::RenameSnapshot {
        name: "A".into(),
        to: "B".into(),
    })
    .unwrap();
    assert_eq!(names(&s), ["B"]);
    s.execute(&Command::Undo).unwrap();
    assert_eq!(names(&s), ["A"]);
    s.execute(&Command::Redo).unwrap();

    s.execute(&Command::DeleteSnapshot { name: "B".into() })
        .unwrap();
    assert!(s.snapshots().is_empty());
    s.execute(&Command::Undo).unwrap();
    assert_eq!(names(&s), ["B"]);
    // An unchanged save is no step.
    let steps = s.undo_stack().len();
    s.execute(&save("B")).unwrap();
    assert_eq!(s.undo_stack().len(), steps);
}

#[test]
fn snapshot_steps_survive_a_sidecar_and_old_entries_read_as_before() {
    let dir = temp_dir("snap-steps");
    let path = dir.join("a.xmp");
    let mut s = DevelopState::new();
    s.execute(&set("Exposure2012", json!(1.0))).unwrap();
    s.execute(&save("A")).unwrap();
    s.execute(&Command::DeleteSnapshot { name: "A".into() })
        .unwrap();
    s.save(&path).unwrap();
    let mut back = DevelopState::load(&path).unwrap();
    assert_eq!(back.undo_stack(), s.undo_stack());
    back.execute(&Command::Undo).unwrap();
    assert_eq!(names(&back), ["A"]);
    // A settings step stores no snapshot fields: its JSON is unchanged.
    let json = serde_json::to_value(&s.undo_stack()[0]).unwrap();
    assert!(json.get("snapshots_before").is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn snapshots_are_capped_in_count_and_name() {
    let mut s = DevelopState::new();
    for i in 0..MAX_SNAPSHOTS {
        s.execute(&save(&format!("s{i}"))).unwrap();
    }
    let e = s.execute(&save("one more")).unwrap_err().to_string();
    assert!(e.contains("delete one first"), "{e}");
    // Replacing one that exists is still fine.
    s.execute(&save("s0")).unwrap();
    let long = "x".repeat(MAX_SNAPSHOT_NAME + 1);
    assert!(
        DevelopState::new()
            .execute(&save(&long))
            .unwrap_err()
            .to_string()
            .contains("200")
    );

    // A stored list past the caps is cut.
    let many: Vec<_> = (0..=MAX_SNAPSHOTS)
        .map(|i| json!({"name": format!("s{i}"), "settings": {}}))
        .chain([json!({"name": long, "settings": {}})])
        .collect();
    let text = json!({"format": "ambrotype-develop-state", "settings": {}, "snapshots": many});
    let back = DevelopState::from_json_str(&text.to_string()).unwrap();
    assert_eq!(back.snapshots().len(), MAX_SNAPSHOTS);
    let text = json!({"settings": {}, "snapshots": [{"name": long, "settings": {}}]});
    let back = DevelopState::from_json_str(&text.to_string()).unwrap();
    assert_eq!(back.snapshots()[0].name.chars().count(), MAX_SNAPSHOT_NAME);
}

#[test]
fn a_long_painting_session_keeps_the_history_under_the_cap() {
    let mut s = DevelopState::new();
    for i in 0..300 {
        let y = f64::from(i % 90) / 100.0;
        let points: Vec<[f64; 2]> = (0..40).map(|k| [f64::from(k) / 500.0, y]).collect();
        s.execute(&Command::PaintMask {
            mask: (i > 0).then_some(0),
            part: (i > 0).then_some(0),
            mode: None,
            points,
            size: 0.01,
            feather: 50.0,
            flow: 100.0,
            density: 100.0,
            erase: false,
            dabs: None,
            auto_mask: false,
        })
        .unwrap_or_else(|e| panic!("stroke {i}: {e}"));
    }
    assert!(s.history_trimmed());
    assert!(!s.undo_stack().is_empty());
    // One step may pass the cap alone; the lists as a whole may not by much.
    assert!(s.history_bytes() <= 2 * amb_protocol::state::MAX_HISTORY_BYTES);
}

/// A sidecar with a valid fingerprint and a forged history: Undo must not
/// put an out-of-range value or an unwritable name into the settings.
#[test]
fn a_forged_history_is_not_trusted() {
    let mut s = DevelopState::new();
    s.execute(&set("Exposure2012", json!(1.0))).unwrap();
    // The JSON form is read as given, so it can carry a forged step; saving
    // it as a sidecar gives that step a valid fingerprint.
    let sidecar_with = |change: serde_json::Value| {
        let mut j = s.to_json();
        j["history"]["undo"] = json!([{"label": "x", "changes": [change]}]);
        let forged = DevelopState::from_json_str(&j.to_string()).unwrap();
        let dir = temp_dir("forged");
        let path = dir.join("a.xmp");
        forged.save(&path).unwrap();
        let loaded = DevelopState::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        loaded
    };

    // 1e308 is clamped to the registry range.
    let mut loaded = sidecar_with(json!({"name": "Exposure2012", "before": 1e308, "after": 1.0}));
    assert_eq!(loaded.undo_stack().len(), 1);
    loaded.execute(&Command::Undo).unwrap();
    let e = loaded.get("Exposure2012").and_then(Value::as_f64).unwrap();
    assert!((-5.0..=5.0).contains(&e), "{e}");

    // A name that can't be written drops the history.
    let loaded = sidecar_with(json!({"name": "a b<c", "before": 1, "after": 2}));
    assert!(loaded.undo_stack().is_empty());
}

/// An edit read from a sidecar with no history of ours (an older version,
/// Lightroom): History doesn't start at the photo's original, so it must not
/// say "Original" over a photo that is edited.
#[test]
fn an_edit_without_history_does_not_start_at_the_original() {
    let edited =
        DevelopState::from_settings([("Exposure2012".to_string(), Value::Number(0.7))].into());
    let read = DevelopState::from_xmp_str(&edited.to_xmp()).unwrap();
    assert!(read.history_trimmed());
    // A sidecar with only the process version (no look) is the original.
    let blank = DevelopState::from_xmp_str(&DevelopState::new().to_xmp()).unwrap();
    assert!(!blank.history_trimmed());
    // Nor is a photo nobody touched whose sidecar Lightroom wrote: its file
    // name and every slider at its default.
    let untouched = DevelopState::from_settings(
        [
            ("RawFileName".to_string(), Value::Text("IMG_1.CR3".into())),
            ("Exposure2012".to_string(), Value::Number(0.0)),
            ("Contrast2012".to_string(), Value::Number(0.0)),
        ]
        .into(),
    );
    let read = DevelopState::from_xmp_str(&untouched.to_xmp()).unwrap();
    assert!(!read.history_trimmed());
}

/// Reset all: every setting back to its default, as one undo step.
#[test]
fn reset_all_is_one_undoable_step() {
    let mut s = DevelopState::from_settings(
        [
            ("Exposure2012".to_string(), Value::Number(0.7)),
            ("Vibrance".to_string(), Value::Number(20.0)),
        ]
        .into(),
    );
    s.execute(&Command::ResetAll).unwrap();
    assert!(s.settings().is_empty());
    assert_eq!(s.undo_stack().len(), 1);
    s.execute(&Command::Undo).unwrap();
    assert_eq!(s.settings().len(), 2);
    assert_eq!(
        amb_protocol::compact::parse("reset:all").unwrap(),
        vec![Command::ResetAll]
    );
}
