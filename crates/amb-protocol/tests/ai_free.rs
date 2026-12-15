// SPDX-License-Identifier: GPL-3.0-or-later
//! AI-free mode at the command door: every path that changes the settings
//! refuses to bring an AI part in. (`amb-ops/tests/ai_free.rs` runs the
//! engine side.)

use amb_presets::ai_free;
use amb_protocol::{Command, DevelopState, parse_commands};

fn cmds(json: &str) -> Vec<Command> {
    parse_commands(json).unwrap()
}

fn run(s: &mut DevelopState, json: &str) -> Result<(), amb_protocol::Error> {
    for c in cmds(json) {
        s.execute(&c)?;
    }
    Ok(())
}

fn refused(r: Result<(), amb_protocol::Error>) {
    let e = r.expect_err("an AI part was let in").to_string();
    assert!(e.contains(ai_free::MESSAGE), "{e}");
}

const SUBJECT: &str = r#"{"cmd":"add_mask","kind":"subject"}"#;

#[test]
fn snapshot_redo_group_preset_and_mask_switch_cannot_bring_an_ai_part_in() {
    let _lock = ai_free::test_lock();

    // apply_snapshot of a snapshot that holds a Subject mask.
    let mut s = DevelopState::new();
    run(&mut s, SUBJECT).unwrap();
    run(&mut s, r#"{"cmd":"save_snapshot","name":"ai"}"#).unwrap();
    run(&mut s, r#"{"cmd":"remove_mask","mask":0}"#).unwrap();
    ai_free::set(true);
    refused(run(&mut s, r#"{"cmd":"apply_snapshot","name":"ai"}"#));
    assert!(s.settings().get("MaskGroupBasedCorrections").is_none());

    // redo of a step that added one.
    ai_free::set(false);
    let mut s = DevelopState::new();
    run(&mut s, SUBJECT).unwrap();
    run(&mut s, r#"{"cmd":"undo"}"#).unwrap();
    ai_free::set(true);
    refused(run(&mut s, r#"{"cmd":"redo"}"#));

    // execute_grouped: the whole group is refused and nothing is left behind.
    let mut s = DevelopState::new();
    let group = cmds(&format!(
        r#"[{{"cmd":"set_param","name":"Exposure2012","value":1}},{SUBJECT}]"#
    ));
    let e = s.execute_grouped("group", &group).unwrap_err().to_string();
    assert!(e.contains(ai_free::MESSAGE), "{e}");
    assert!(s.settings().is_empty() && !s.can_undo());

    // apply_preset of a file with an AI setting.
    ai_free::set(false);
    let mut ai = DevelopState::new();
    run(
        &mut ai,
        r#"{"cmd":"set_param","name":"EnhanceDenoiseVersion","value":"1"}"#,
    )
    .unwrap();
    let dir = std::env::temp_dir().join(format!("amb-protocol-aifree-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let preset = dir.join("ai.xmp");
    std::fs::write(&preset, ai.to_xmp()).unwrap();
    ai_free::set(true);
    let apply = Command::ApplyPreset {
        path: preset.to_string_lossy().into_owned(),
        amount: 100.0,
        include_groups: None,
        exclude_groups: None,
    };
    let e = DevelopState::new().execute(&apply).unwrap_err().to_string();
    assert!(e.contains(ai_free::MESSAGE), "{e}");
    std::fs::remove_dir_all(&dir).ok();

    // set_mask active:true on an AI mask that was switched off.
    ai_free::set(false);
    let mut s = DevelopState::new();
    run(&mut s, SUBJECT).unwrap();
    run(
        &mut s,
        r#"{"cmd":"set_mask","mask":0,"values":{"active":false}}"#,
    )
    .unwrap();
    ai_free::set(true);
    refused(run(
        &mut s,
        r#"{"cmd":"set_mask","mask":0,"values":{"active":true}}"#,
    ));
}

#[test]
fn a_remove_spot_is_ai_whatever_source_it_stores() {
    let _lock = ai_free::test_lock();
    ai_free::set(true);
    let mut s = DevelopState::new();
    refused(run(
        &mut s,
        r#"{"cmd":"add_spot","at":[0.5,0.5],"kind":"remove","source":[0.2,0.2]}"#,
    ));

    // One that exists (made with the mode off) is named, with or without a source.
    ai_free::set(false);
    run(
        &mut s,
        r#"{"cmd":"add_spot","at":[0.5,0.5],"kind":"remove","source":[0.2,0.2]}"#,
    )
    .unwrap();
    assert_eq!(ai_free::ai_parts(s.settings()), ["AI Remove spot"]);
    run(
        &mut s,
        r#"{"cmd":"set_spot","spot":0,"values":{"source":null}}"#,
    )
    .unwrap();
    assert_eq!(ai_free::ai_parts(s.settings()), ["AI Remove spot"]);
    run(
        &mut s,
        r#"{"cmd":"set_spot","spot":0,"values":{"source":[0.3,0.3]}}"#,
    )
    .unwrap();
    assert_eq!(ai_free::ai_parts(s.settings()), ["AI Remove spot"]);

    // A heal spot turned into Remove is refused while the mode is on.
    let mut s = DevelopState::new();
    run(
        &mut s,
        r#"{"cmd":"add_spot","at":[0.5,0.5],"source":[0.2,0.2]}"#,
    )
    .unwrap();
    ai_free::set(true);
    refused(run(
        &mut s,
        r#"{"cmd":"set_spot","spot":0,"values":{"kind":"remove"}}"#,
    ));
}
