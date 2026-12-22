// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use amb_presets::Value;
use amb_protocol::edit::{self, EditRequest};
use amb_protocol::{Command, DevelopState, Error, Query};
use serde_json::json;

fn fixture(name: &str) -> String {
    format!(
        "{}/../amb-presets/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn temp_dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "amb-protocol-{tag}-{}-{}",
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

fn num(state: &DevelopState, name: &str) -> Option<f64> {
    state.get(name).and_then(Value::as_f64)
}

#[test]
fn set_adjust_reset_undo_redo_with_diffs() {
    let mut s = DevelopState::new();

    let o = s.execute(&set("Exposure2012", json!(0.5))).unwrap();
    assert_eq!(o.diff.len(), 1);
    assert_eq!(o.diff[0].name, "Exposure2012");
    assert_eq!(o.diff[0].before, None);
    assert_eq!(o.diff[0].after, Some(Value::Number(0.5)));

    // Adjust from the current value, and from the registry default when unset.
    let o = s
        .execute(&Command::AdjustParam {
            name: "Exposure2012".into(),
            delta: 0.25,
        })
        .unwrap();
    assert_eq!(o.diff[0].before, Some(Value::Number(0.5)));
    assert_eq!(num(&s, "Exposure2012"), Some(0.75));
    s.execute(&Command::AdjustParam {
        name: "ColorGradeBlending".into(),
        delta: 10.0,
    })
    .unwrap();
    assert_eq!(num(&s, "ColorGradeBlending"), Some(60.0)); // default 50

    // Setting the same value again is a no-op and is not recorded.
    let depth = s.undo_stack().len();
    let o = s.execute(&set("Exposure2012", json!("+0.75"))).unwrap();
    assert!(o.diff.is_empty());
    assert_eq!(o.notes, vec!["no change".to_string()]);
    assert_eq!(s.undo_stack().len(), depth);

    let o = s
        .execute(&Command::ResetParam {
            name: "Exposure2012".into(),
        })
        .unwrap();
    assert_eq!(o.diff[0].after, None);
    assert!(s.get("Exposure2012").is_none());

    // Undo the reset, then the blending adjustment.
    let o = s.execute(&Command::Undo).unwrap();
    assert_eq!(o.command, "undo reset_param Exposure2012");
    assert_eq!(o.diff[0].after, Some(Value::Number(0.75)));
    assert_eq!(num(&s, "Exposure2012"), Some(0.75));
    s.execute(&Command::Undo).unwrap();
    assert!(s.get("ColorGradeBlending").is_none());
    assert_eq!(s.redo_stack().len(), 2);

    // Redo re-applies; a new command clears the redo stack.
    let o = s.execute(&Command::Redo).unwrap();
    assert_eq!(o.diff[0].after, Some(Value::Number(60.0)));
    s.execute(&set("Vibrance", json!(10))).unwrap();
    assert!(!s.can_redo());
    assert!(matches!(
        s.execute(&Command::Redo),
        Err(Error::NothingToRedo)
    ));

    // Undo everything back to empty.
    while s.can_undo() {
        s.execute(&Command::Undo).unwrap();
    }
    assert!(s.settings().is_empty());
    assert!(matches!(
        s.execute(&Command::Undo),
        Err(Error::NothingToUndo)
    ));
}

#[test]
fn reset_group_removes_only_that_group() {
    let mut s = DevelopState::new();
    s.execute_all(&[
        set("HueAdjustmentRed", json!(10)),
        set("SaturationAdjustmentBlue", json!(-20)),
        set("Exposure2012", json!(1)),
    ])
    .unwrap();
    let o = s
        .execute(&Command::ResetGroup {
            group: "hsl".into(),
        })
        .unwrap();
    assert_eq!(o.diff.len(), 2);
    assert_eq!(s.settings().len(), 1);
    let err = s
        .execute(&Command::ResetGroup {
            group: "colour_grading".into(),
        })
        .unwrap_err();
    assert!(
        err.to_string().contains("did you mean color_grading"),
        "{err}"
    );
}

#[test]
fn clamping_is_reported() {
    let mut s = DevelopState::new();
    let o = s.execute(&set("Exposure2012", json!(7.5))).unwrap();
    assert_eq!(num(&s, "Exposure2012"), Some(5.0));
    assert_eq!(o.clamped.len(), 1);
    assert_eq!(o.clamped[0].requested, 7.5);
    assert_eq!(o.clamped[0].applied, 5.0);
    assert!(o.clamped[0].to_string().contains("clamped to 5"));

    let o = s
        .execute(&Command::AdjustParam {
            name: "Saturation".into(),
            delta: -250.0,
        })
        .unwrap();
    assert_eq!(num(&s, "Saturation"), Some(-100.0));
    assert_eq!(o.clamped[0].applied, -100.0);
}

#[test]
fn unknown_tags_and_wrong_kinds_are_rejected_helpfully() {
    let mut s = DevelopState::new();
    let err = s.execute(&set("Exposure2021", json!(1))).unwrap_err();
    match &err {
        Error::UnknownTag { suggestions, .. } => assert_eq!(suggestions[0], "Exposure2012"),
        other => panic!("{other:?}"),
    }
    assert!(
        err.to_string().contains("did you mean Exposure2012"),
        "{err}"
    );
    let err = s.execute(&set("Temp", json!(5000))).unwrap_err();
    assert!(err.to_string().contains("Temperature"), "{err}");

    let err = s
        .execute(&set("Exposure2012", json!("bright")))
        .unwrap_err();
    assert!(matches!(err, Error::WrongKind { .. }), "{err:?}");
    let err = s.execute(&set("ConvertToGrayscale", json!(3))).unwrap_err();
    assert!(err.to_string().contains("boolean"), "{err}");
    let err = s
        .execute(&Command::AdjustParam {
            name: "WhiteBalance".into(),
            delta: 1.0,
        })
        .unwrap_err();
    assert!(err.to_string().contains("numeric"), "{err}");
    // Temperature has no default: adjusting an As Shot photo needs an absolute value.
    let err = s
        .execute(&Command::AdjustParam {
            name: "Temperature".into(),
            delta: 500.0,
        })
        .unwrap_err();
    assert!(err.to_string().contains("as-shot"), "{err}");
    assert!(s.settings().is_empty());
}

#[test]
fn temperature_switches_white_balance_to_custom() {
    let mut s = DevelopState::new();
    let o = s.execute(&set("Temperature", json!(6500))).unwrap();
    let names: Vec<&str> = o.diff.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Temperature", "WhiteBalance"]);
    assert_eq!(s.get("WhiteBalance"), Some(&Value::Text("Custom".into())));
    // One undo step reverts both.
    s.execute(&Command::Undo).unwrap();
    assert!(s.settings().is_empty());
}

#[test]
fn a_raw_look_is_picked_by_name_and_kept_as_lightrooms() {
    let mut s = DevelopState::new();
    let o = s
        .execute(&set("CameraProfile", json!("Adobe Monochrome")))
        .unwrap();
    let names: Vec<&str> = o.diff.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["CameraProfile", "ConvertToGrayscale", "Look"]);
    let look = |s: &DevelopState| {
        let l = s.get("Look")?.as_struct()?.get("Name")?;
        l.as_str().map(str::to_string)
    };
    assert_eq!(look(&s).as_deref(), Some("Adobe Monochrome"));
    // A profile of another kind, or none, takes the look away.
    s.execute(&set("CameraProfile", json!("Camera Vivid")))
        .unwrap();
    assert_eq!((look(&s), s.settings().len()), (None, 1));
    s.execute(&set("CameraProfile", json!("Adobe Color")))
        .unwrap();
    assert_eq!(look(&s).as_deref(), Some("Adobe Color"));
    s.execute(&Command::ResetParam {
        name: "CameraProfile".into(),
    })
    .unwrap();
    assert!(s.settings().is_empty());
}

#[test]
fn a_light_source_brings_its_temperature_and_tint() {
    let wb = |s: &DevelopState| {
        s.get("WhiteBalance")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    // As Lightroom's menu does: the name sets both numbers, over any the edit held.
    let mut s = DevelopState::new();
    s.execute_all(&[set("Temperature", json!(4000)), set("Tint", json!(-5))])
        .unwrap();
    let o = s.execute(&set("WhiteBalance", json!("Shade"))).unwrap();
    let names: Vec<&str> = o.diff.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Temperature", "Tint", "WhiteBalance"]);
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(7500.0), Some(10.0))
    );
    assert!(o.notes.iter().any(|n| n.contains("7500")), "{o:?}");
    // One undo step puts the old numbers back.
    s.execute(&Command::Undo).unwrap();
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(4000.0), Some(-5.0))
    );
    assert_eq!(wb(&s).as_deref(), Some("Custom"));

    for source in amb_presets::white_balance::LIGHT_SOURCES {
        let mut s = DevelopState::new();
        s.execute(&set("WhiteBalance", json!(source.name))).unwrap();
        assert_eq!(
            (num(&s, "Temperature"), num(&s, "Tint")),
            (Some(source.temperature), Some(source.tint)),
            "{}",
            source.name
        );
        assert_eq!(wb(&s).as_deref(), Some(source.name));
    }
    // The names with no numbers of their own bring none, and take none away.
    for name in ["As Shot", "Auto", "Custom"] {
        let mut s = DevelopState::new();
        s.execute(&set("WhiteBalance", json!(name))).unwrap();
        assert_eq!((num(&s, "Temperature"), num(&s, "Tint")), (None, None));
        let mut s = DevelopState::new();
        s.execute_all(&[set("Temperature", json!(4000)), set("Tint", json!(-5))])
            .unwrap();
        s.execute(&set("WhiteBalance", json!(name))).unwrap();
        assert_eq!(
            (num(&s, "Temperature"), num(&s, "Tint")),
            (Some(4000.0), Some(-5.0)),
            "{name}"
        );
    }
}

#[test]
fn a_slider_moved_under_a_light_source_makes_it_custom() {
    let wb = |s: &DevelopState| {
        s.get("WhiteBalance")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    // As in Lightroom: the name no longer says what the numbers are.
    let mut s = DevelopState::new();
    s.execute(&set("WhiteBalance", json!("Daylight"))).unwrap();
    let o = s.execute(&set("Temperature", json!(5200))).unwrap();
    assert_eq!(wb(&s).as_deref(), Some("Custom"));
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(5200.0), Some(10.0))
    );
    assert!(o.notes.iter().any(|n| n.contains("Custom")), "{o:?}");

    // A name with no numbers, as a Lightroom preset leaves it: the slider
    // that didn't move keeps the light source's number.
    let named = || {
        let mut m = std::collections::BTreeMap::new();
        m.insert("WhiteBalance".to_string(), Value::Text("Tungsten".into()));
        DevelopState::from_settings(m)
    };
    let mut s = named();
    s.execute(&set("Tint", json!(8))).unwrap();
    assert_eq!(wb(&s).as_deref(), Some("Custom"));
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(2850.0), Some(8.0))
    );
    let mut s = named();
    s.execute(&Command::AdjustParam {
        name: "Tint".into(),
        delta: 5.0,
    })
    .unwrap();
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(2850.0), Some(5.0))
    );
    let mut s = named();
    s.execute(&Command::AdjustParam {
        name: "Temperature".into(),
        delta: 150.0,
    })
    .unwrap();
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(3000.0), Some(0.0))
    );

    // Settings copied from a photo replay in name order, the name last: the
    // numbers come out as they went in.
    let mut s = DevelopState::new();
    s.execute_all(&[
        set("Temperature", json!(5200)),
        set("Tint", json!(10)),
        set("WhiteBalance", json!("Custom")),
    ])
    .unwrap();
    assert_eq!(
        (num(&s, "Temperature"), num(&s, "Tint")),
        (Some(5200.0), Some(10.0))
    );
}

#[test]
fn legacy_tags_get_a_note() {
    let mut s = DevelopState::new();
    let o = s.execute(&set("Contrast", json!(20))).unwrap();
    assert!(o.notes.iter().any(|n| n.contains("Contrast2012")), "{o:?}");
}

#[test]
fn transactions_roll_back_on_error() {
    let mut s = DevelopState::new();
    s.execute(&set("Vibrance", json!(5))).unwrap();
    let before = s.clone();
    let err = s
        .execute_all(&[set("Exposure2012", json!(1)), set("Nope", json!(1))])
        .unwrap_err();
    assert!(
        err.to_string().starts_with("command 1 (set_param Nope)"),
        "{err}"
    );
    assert_eq!(s, before);
}

#[test]
fn apply_preset_with_amount_and_group_filters() {
    let preset = fixture("punchy-teal-orange.xmp");
    let mut s = DevelopState::new();
    s.execute(&set("Exposure2012", json!(1.0))).unwrap();

    // Full strength: preset values land, metadata is not copied.
    let mut full = s.clone();
    let o = full
        .execute(&Command::ApplyPreset {
            path: preset.clone(),
            amount: 100.0,
            include_groups: None,
            exclude_groups: None,
        })
        .unwrap();
    assert_eq!(num(&full, "Contrast2012"), Some(35.0));
    assert_eq!(num(&full, "Exposure2012"), Some(0.2));
    // The fixture uses Ambrotype's old name; it lands as Lightroom's.
    assert_eq!(num(&full, "SplitToningShadowHue"), Some(195.0));
    assert!(full.get("ColorGradeShadowHue").is_none());
    assert!(full.get("Name").is_none() && full.get("PresetType").is_none());
    assert_eq!(
        full.get("ProcessVersion"),
        Some(&Value::Text("15.4".into()))
    );
    assert!(o.diff.iter().any(|c| c.name == "Vibrance"));

    // Half strength scales from the default and replaces the photo's value,
    // rounding half away from zero, as Lightroom does.
    let mut half = s.clone();
    half.execute(&Command::ApplyPreset {
        path: preset.clone(),
        amount: 50.0,
        include_groups: None,
        exclude_groups: None,
    })
    .unwrap();
    assert_eq!(num(&half, "Exposure2012"), Some(0.1)); // 0 -> 0.2, not 1.0 -> 0.2
    assert_eq!(num(&half, "Contrast2012"), Some(18.0)); // 17.5
    assert_eq!(num(&half, "ColorGradeBlending"), Some(60.0)); // not scaled
    assert_eq!(num(&half, "SplitToningShadowHue"), Some(195.0)); // not scaled

    // Only the tone group.
    let mut tone = s.clone();
    tone.execute(&Command::ApplyPreset {
        path: preset.clone(),
        amount: 100.0,
        include_groups: Some(vec!["tone".into()]),
        exclude_groups: None,
    })
    .unwrap();
    assert_eq!(num(&tone, "Highlights2012"), Some(-60.0));
    assert!(tone.get("Vibrance").is_none());
    assert!(tone.get("HueAdjustmentGreen").is_none());
    assert!(tone.get("ProcessVersion").is_none());

    // Everything except HSL and color grading; one undo reverts the whole preset.
    let mut ex = s.clone();
    ex.execute(&Command::ApplyPreset {
        path: preset.clone(),
        amount: 100.0,
        include_groups: None,
        exclude_groups: Some(vec!["hsl".into(), "color_grading".into()]),
    })
    .unwrap();
    assert!(ex.get("HueAdjustmentGreen").is_none());
    assert!(ex.get("SplitToningShadowHue").is_none());
    assert_eq!(num(&ex, "Vibrance"), Some(25.0));
    ex.execute(&Command::Undo).unwrap();
    assert_eq!(ex.settings(), s.settings());

    // Bad amount and bad group are rejected before anything changes.
    assert!(
        s.clone()
            .execute(&Command::ApplyPreset {
                path: preset.clone(),
                amount: 250.0,
                include_groups: None,
                exclude_groups: None,
            })
            .is_err()
    );
    let err = s
        .clone()
        .execute(&Command::ApplyPreset {
            path: preset,
            amount: 100.0,
            include_groups: Some(vec!["tones".into()]),
            exclude_groups: None,
        })
        .unwrap_err();
    assert!(err.to_string().contains("did you mean tone"), "{err}");
}

#[test]
fn xmp_round_trip() {
    let text = std::fs::read_to_string(fixture("sidecar.xmp")).unwrap();
    let mut s = DevelopState::from_xmp_str(&text).unwrap();
    // Loaded values are typed.
    assert_eq!(s.get("Tint"), Some(&Value::Number(8.0)));
    assert_eq!(s.get("HasCrop"), Some(&Value::Bool(true)));
    s.execute_all(&[
        set("Exposure2012", json!(1.25)),
        set("ToneCurvePV2012", json!([[0, 18], [128, 132], [255, 250]])),
        set("Name", json!([["x-default", "My edit"]])),
    ])
    .unwrap();
    let xmp = s.to_xmp();
    assert!(xmp.contains("crs:Exposure2012=\"+1.25\""), "{xmp}");
    let back = DevelopState::from_xmp_str(&xmp).unwrap();
    assert_eq!(back.settings(), s.settings());
}

#[test]
fn json_round_trip_keeps_history() {
    let mut s = DevelopState::new();
    s.execute_all(&[
        set("Exposure2012", json!(0.3)),
        set("ToneCurvePV2012Red", json!([[0, 0], [255, 240]])),
        set("Name", json!([["x-default", "Look"]])),
        set("Vibrance", json!(15)),
    ])
    .unwrap();
    s.execute(&Command::Undo).unwrap();
    let text = serde_json::to_string(&s.to_json()).unwrap();
    let mut back = DevelopState::from_json_str(&text).unwrap();
    assert_eq!(back, s);
    back.execute(&Command::Redo).unwrap();
    assert_eq!(num(&back, "Vibrance"), Some(15.0));
}

#[test]
fn save_and_load_files() {
    let dir = temp_dir("files");
    let mut s = DevelopState::new();
    s.execute(&set("Dehaze", json!(12))).unwrap();
    for name in ["state.json", "state.xmp"] {
        let path = dir.join(name);
        s.save(&path).unwrap();
        let back = DevelopState::load(&path).unwrap();
        // A sidecar names the process version the edit didn't.
        let mut want = s.settings().clone();
        if name.ends_with(".xmp") {
            want.insert("ProcessVersion".into(), Value::Text("15.4".into()));
        }
        assert_eq!(back.settings(), &want, "{name}");
    }
    let err = s.save(&dir.join("photo.dng")).unwrap_err();
    assert!(err.to_string().contains("refusing"), "{err}");
}

#[test]
fn queries() {
    let mut s = DevelopState::new();
    s.execute(&set("Vibrance", json!(20))).unwrap();
    let v = s
        .query(&Query::GetParam {
            name: "Vibrance".into(),
        })
        .unwrap();
    assert_eq!(v["value"], json!(20.0));
    assert_eq!(v["effective"], json!(20.0));
    assert_eq!(v["min"], json!(-100.0));
    let v = s
        .query(&Query::GetParam {
            name: "ColorGradeBlending".into(),
        })
        .unwrap();
    assert_eq!(v["value"], json!(null));
    assert_eq!(v["effective"], json!(50));

    let d = s
        .query(&Query::Describe {
            name: "Exposure2012".into(),
        })
        .unwrap();
    assert_eq!(d["units"], json!("stops"));
    assert!(d["description"].as_str().unwrap().contains("aperture"));

    let set_only = s
        .query(&Query::ListParams {
            group: None,
            only_set: None,
        })
        .unwrap();
    assert_eq!(set_only["params"].as_array().unwrap().len(), 1);
    let hsl = s
        .query(&Query::ListParams {
            group: Some("hsl".into()),
            only_set: None,
        })
        .unwrap();
    // 8 bands × hue, saturation, luminance, and the panel switch.
    assert_eq!(hsl["params"].as_array().unwrap().len(), 25);

    let groups = s.query(&Query::ListGroups).unwrap();
    let presence = groups["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == "presence")
        .unwrap();
    assert_eq!(presence["set"], json!(1));

    assert!(
        s.query(&Query::Describe {
            name: "Vibrence".into()
        })
        .unwrap_err()
        .to_string()
        .contains("Vibrance")
    );
}

#[test]
fn edit_workflow_writes_sidecar_and_keeps_foreign_metadata() {
    let dir = temp_dir("edit");
    let sidecar = dir.join("IMG_0001.xmp");
    std::fs::copy(fixture("sidecar.xmp"), &sidecar).unwrap();
    let cmds = r#"[
        {"cmd": "set_param", "name": "Exposure2012", "value": 0.9},
        {"cmd": "adjust_param", "name": "Contrast2012", "delta": 15},
        {"cmd": "set_param", "name": "Shadows2012", "value": 140}
    ]"#;

    // Dry run: report only.
    let report = edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: cmds,
        out: None,
        dry_run: true,
        ai_ok: true,
    })
    .unwrap();
    assert!(report.written.is_none());
    assert!(report.to_text().contains("dry run: 3 change(s)"));
    let untouched = std::fs::read_to_string(&sidecar).unwrap();
    assert!(untouched.contains("crs:Exposure2012=\"+0.65\""));

    // Real run.
    let report = edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: cmds,
        out: None,
        dry_run: false,
        ai_ok: true,
    })
    .unwrap();
    let text = report.to_text();
    assert!(text.contains("Exposure2012: +0.65 -> +0.9"), "{text}");
    assert!(text.contains("Contrast2012: (unset) -> +15"), "{text}");
    assert!(text.contains("clamped: Shadows2012 = 140"), "{text}");
    assert_eq!(report.written.as_deref(), Some(sidecar.as_path()));
    let json = report.to_json();
    assert_eq!(json["results"][0]["diff"][0]["after"], json!(0.9));

    let written = std::fs::read_to_string(&sidecar).unwrap();
    assert!(written.contains("xmp:Rating=\"4\""), "{written}");
    let state = DevelopState::load(&sidecar).unwrap();
    assert_eq!(num(&state, "Exposure2012"), Some(0.9));
    assert_eq!(num(&state, "Shadows2012"), Some(100.0));
    assert_eq!(num(&state, "CropAngle"), Some(1.2));
    // The history is kept in the sidecar: the three steps, undoable later.
    let labels: Vec<&str> = state
        .undo_stack()
        .iter()
        .map(|h| h.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "set_param Exposure2012",
            "adjust_param Contrast2012 +15",
            "set_param Shadows2012"
        ]
    );

    // A failing batch writes nothing (one step of its own and the three
    // stored ones to undo, then nothing).
    let before = std::fs::read_to_string(&sidecar).unwrap();
    let err = edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: r#"[{"cmd":"set_param","name":"Vibrance","value":5},{"cmd":"undo"},{"cmd":"undo"},{"cmd":"undo"},{"cmd":"undo"},{"cmd":"undo"}]"#,
        out: None,
        dry_run: false,
        ai_ok: true,
    })
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("command 5 (undo): nothing to undo"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), before);

    // --out writes elsewhere, and a missing sidecar starts empty.
    let out = dir.join("copy.json");
    let fresh = dir.join("new.xmp");
    edit::run(&EditRequest {
        sidecar: &fresh,
        commands: r#"{"cmd":"set_param","name":"Texture","value":20}"#,
        out: Some(&out),
        dry_run: false,
        ai_ok: true,
    })
    .unwrap();
    assert!(!fresh.exists());
    assert_eq!(
        num(&DevelopState::load(&out).unwrap(), "Texture"),
        Some(20.0)
    );

    // Queries against the written sidecar.
    let answers = edit::run_queries(
        &sidecar,
        r#"[{"query":"get_param","name":"Exposure2012"},{"query":"list_params"}]"#,
    )
    .unwrap();
    assert_eq!(answers[0]["value"], json!(0.9));
    assert!(answers[1]["params"].as_array().unwrap().len() > 5);
}

// ---- regression tests for review findings ---------------------------------

fn xmp_with(attrs: &str) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" {attrs}/></rdf:RDF></x:xmpmeta>"#
    )
}

#[test]
fn tint_alone_under_as_shot_is_rejected_and_temperature_alone_warns() {
    // Tint without Temperature would be ignored by the renderer.
    let mut s = DevelopState::new();
    let err = s.execute(&set("Tint", json!(20))).unwrap_err();
    assert!(err.to_string().contains("Temperature"), "{err}");
    assert!(s.settings().is_empty());
    let mut s = DevelopState::new();
    s.execute(&set("WhiteBalance", json!("Auto"))).unwrap();
    assert!(s.execute(&set("Tint", json!(20))).is_err());

    // Temperature alone switches to Custom but warns that Tint is now 0.
    let mut s = DevelopState::new();
    let o = s.execute(&set("Temperature", json!(5000))).unwrap();
    assert!(
        o.notes
            .iter()
            .any(|n| n.contains("Tint") && n.contains("as-shot")),
        "{o:?}"
    );
    // Then Tint is fine. In a batch, Temperature has to come first.
    s.execute(&set("Tint", json!(10))).unwrap();
    let mut s = DevelopState::new();
    let err = s
        .execute_all(&[set("Tint", json!(10)), set("Temperature", json!(5000))])
        .unwrap_err();
    assert!(err.to_string().contains("command 0"), "{err}");
    let mut s = DevelopState::new();
    s.execute_all(&[set("Temperature", json!(5000)), set("Tint", json!(10))])
        .unwrap();
    assert_eq!(s.get("WhiteBalance"), Some(&Value::Text("Custom".into())));
}

#[test]
fn edit_out_to_another_xmp_keeps_the_source_metadata() {
    let dir = temp_dir("edit-out");
    let sidecar = dir.join("IMG.xmp");
    std::fs::write(
        &sidecar,
        xmp_with(r#"xmp:Rating="5" crs:Exposure2012="+0.30""#),
    )
    .unwrap();
    let cmds = r#"{"cmd":"set_param","name":"Exposure2012","value":0.5}"#;

    // A new file.
    let alt = dir.join("alt.xmp");
    edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: cmds,
        out: Some(&alt),
        dry_run: false,
        ai_ok: true,
    })
    .unwrap();
    let written = std::fs::read_to_string(&alt).unwrap();
    assert!(written.contains(r#"xmp:Rating="5""#), "{written}");
    assert!(written.contains(r#"crs:Exposure2012="+0.5""#), "{written}");

    // An existing, unrelated file: the source's metadata wins, not the target's.
    let other = dir.join("other.xmp");
    std::fs::write(&other, xmp_with(r#"xmp:Rating="1" crs:Vibrance="+9""#)).unwrap();
    edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: cmds,
        out: Some(&other),
        dry_run: false,
        ai_ok: true,
    })
    .unwrap();
    let written = std::fs::read_to_string(&other).unwrap();
    assert!(written.contains(r#"xmp:Rating="5""#), "{written}");
    assert!(!written.contains(r#"xmp:Rating="1""#), "{written}");
    assert!(!written.contains("Vibrance"), "{written}");
}

#[test]
fn non_finite_numbers_never_enter_the_state() {
    let mut s = DevelopState::from_xmp_str(&xmp_with(r#"crs:Exposure2012="NaN""#)).unwrap();
    assert!(
        !matches!(s.get("Exposure2012"), Some(Value::Number(n)) if !n.is_finite()),
        "{:?}",
        s.get("Exposure2012")
    );
    let o = s.execute(&set("Vibrance", json!(5))).unwrap();
    let names: Vec<&str> = o.diff.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Vibrance"]);
    let o = s
        .execute(&Command::AdjustParam {
            name: "Exposure2012".into(),
            delta: 0.5,
        })
        .unwrap();
    assert!(o.clamped.is_empty(), "{o:?}");
    assert_eq!(s.get("Exposure2012"), Some(&Value::Number(0.5)));
    let back = DevelopState::from_json_str(&s.to_json().to_string()).unwrap();
    assert_eq!(back.settings(), s.settings());

    // Overflow on an unbounded tag is refused.
    let mut s = DevelopState::new();
    s.execute(&set("CropWidth", json!(1.7e308))).unwrap();
    let err = s
        .execute(&Command::AdjustParam {
            name: "CropWidth".into(),
            delta: 1.7e308,
        })
        .unwrap_err();
    assert!(err.to_string().contains("CropWidth"), "{err}");
    assert_eq!(num(&s, "CropWidth"), Some(1.7e308));

    // A preset carrying NaN does not poison the state either.
    let dir = temp_dir("nan-preset");
    let preset = dir.join("nan.xmp");
    std::fs::write(
        &preset,
        xmp_with(r#"crs:Exposure2012="NaN" crs:Vibrance="+10""#),
    )
    .unwrap();
    let mut s = DevelopState::new();
    let apply = Command::ApplyPreset {
        path: preset.to_string_lossy().into_owned(),
        amount: 50.0,
        include_groups: None,
        exclude_groups: None,
    };
    s.execute(&apply).unwrap();
    assert!(s.get("Exposure2012").is_none(), "{:?}", s.settings());
    assert_eq!(num(&s, "Vibrance"), Some(5.0));
    let o = s.execute(&apply).unwrap();
    assert!(o.diff.iter().all(|c| c.name != "Exposure2012"), "{o:?}");
    DevelopState::from_json_str(&s.to_json().to_string()).unwrap();
}

#[test]
fn apply_preset_skips_names_a_sidecar_cannot_hold() {
    let dir = temp_dir("preset-xml-names");
    let preset = dir.join("odd.lrtemplate");
    std::fs::write(
        &preset,
        r#"s = { title = "Odd", type = "Develop", value = { settings = {
            Exposure2012 = 0.5, ["a b<c"] = 1, ["Weird.Name-1"] = 2,
        }, }, }"#,
    )
    .unwrap();
    let mut s = DevelopState::new();
    let o = s
        .execute(&Command::ApplyPreset {
            path: preset.to_string_lossy().into_owned(),
            amount: 100.0,
            include_groups: None,
            exclude_groups: None,
        })
        .unwrap();
    assert_eq!(num(&s, "Exposure2012"), Some(0.5));
    assert!(s.get("a b<c").is_none());
    assert!(o.notes.iter().any(|n| n.contains("a b<c")), "{o:?}");
    // An unknown name that XML can hold is still kept for Lightroom.
    assert_eq!(num(&s, "Weird.Name-1"), Some(2.0));
    // The sidecar written reads back.
    let sidecar = dir.join("odd.xmp");
    s.save(&sidecar).unwrap();
    let back = DevelopState::load(&sidecar).unwrap();
    assert_eq!(num(&back, "Exposure2012"), Some(0.5));
}

#[test]
fn apply_preset_leaves_another_photos_upright_analysis_behind() {
    // Lightroom keeps the Upright correction it found for a photo in that
    // photo's settings, and a stored matrix is rendered as it is. Pasted
    // from another photo's sidecar it would be that photo's correction: the
    // mode comes over, the analysis doesn't.
    let xmp = |settings: &str| {
        format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description {settings}/></rdf:RDF></x:xmpmeta>"#
        )
    };
    let dir = temp_dir("preset-upright");
    let other = dir.join("other.xmp");
    std::fs::write(
        &other,
        xmp(
            r#"crs:PerspectiveUpright="1" crs:PerspectiveVertical="-20" crs:UprightTransform_1="1.2,0,0,0,1.4,0,0,0.25,1" crs:UprightDependentDigest="F7173540FD9FB419BD947A976070F4D2" crs:UprightFocalLength35mm="26.6671""#,
        ),
    )
    .unwrap();
    let paste = Command::ApplyPreset {
        path: other.to_string_lossy().into_owned(),
        amount: 100.0,
        include_groups: Some(vec!["transform".into()]),
        exclude_groups: None,
    };
    // This photo's own analysis stays where a preset is applied on top.
    const OWN: &str = "1,0,0.1,0,1,0,0,0,1";
    let own = xmp(&format!(r#"crs:UprightTransform_1="{OWN}""#));
    let mut s = DevelopState::from_xmp_str(&own).unwrap();
    s.execute(&paste).unwrap();
    assert_eq!(num(&s, "PerspectiveUpright"), Some(1.0));
    assert_eq!(num(&s, "PerspectiveVertical"), Some(-20.0));
    assert_eq!(
        s.get("UprightTransform_1").and_then(Value::as_str),
        Some(OWN)
    );
    assert!(s.get("UprightDependentDigest").is_none());
    assert!(s.get("UprightFocalLength35mm").is_none());
    // Paste settings resets the group first: the mode, and no analysis.
    let mut s = DevelopState::from_xmp_str(&own).unwrap();
    let reset = Command::ResetGroup {
        group: "transform".into(),
    };
    s.execute(&reset).unwrap();
    s.execute(&paste).unwrap();
    assert_eq!(num(&s, "PerspectiveUpright"), Some(1.0));
    assert!(s.settings().keys().all(|k| !k.starts_with("Upright")));
}

#[test]
fn apply_preset_validates_values_and_reports_clamping() {
    let dir = temp_dir("preset-validate");
    let preset = dir.join("wild.xmp");
    std::fs::write(
        &preset,
        xmp_with(
            r#"crs:Vibrance="+80" crs:Exposure2012="+9" crs:Contrast2012="abc" crs:WhiteBalance="Candle" crs:PostCropVignetteStyle="7" crs:Clarity2012="+10""#,
        ),
    )
    .unwrap();
    let mut s = DevelopState::new();
    let o = s
        .execute(&Command::ApplyPreset {
            path: preset.to_string_lossy().into_owned(),
            amount: 200.0,
            include_groups: None,
            exclude_groups: None,
        })
        .unwrap();
    assert_eq!(num(&s, "Exposure2012"), Some(5.0));
    assert_eq!(num(&s, "Vibrance"), Some(100.0));
    assert_eq!(num(&s, "Clarity2012"), Some(20.0));
    assert!(o.clamped.iter().any(|c| c.name == "Vibrance"), "{o:?}");
    assert!(o.clamped.iter().any(|c| c.name == "Exposure2012"), "{o:?}");
    for bad in ["Contrast2012", "WhiteBalance", "PostCropVignetteStyle"] {
        assert!(s.get(bad).is_none(), "{bad}: {:?}", s.get(bad));
        assert!(o.notes.iter().any(|n| n.contains(bad)), "{bad}: {o:?}");
    }

    // Numeric settings with no base (Temperature) are copied unscaled: say so.
    let wb = dir.join("wb.xmp");
    std::fs::write(
        &wb,
        xmp_with(r#"crs:WhiteBalance="Custom" crs:Temperature="3000" crs:Tint="+5""#),
    )
    .unwrap();
    let mut s = DevelopState::new();
    let o = s
        .execute(&Command::ApplyPreset {
            path: wb.to_string_lossy().into_owned(),
            amount: 10.0,
            include_groups: None,
            exclude_groups: None,
        })
        .unwrap();
    assert_eq!(num(&s, "Temperature"), Some(3000.0));
    assert!(
        o.notes
            .iter()
            .any(|n| n.contains("Temperature") && n.contains("unscaled")),
        "{o:?}"
    );
}

#[test]
fn grouped_commands_are_one_undo_step() {
    let mut st = DevelopState::new();
    st.execute_grouped(
        "white balance picker",
        &[
            Command::SetParam {
                name: "WhiteBalance".into(),
                value: json!("Custom"),
            },
            Command::SetParam {
                name: "Temperature".into(),
                value: json!(5600),
            },
            Command::SetParam {
                name: "Tint".into(),
                value: json!(-12),
            },
        ],
    )
    .unwrap();
    assert_eq!(st.undo_stack().len(), 1);
    assert_eq!(st.undo_stack()[0].label, "white balance picker");
    st.execute(&Command::Undo).unwrap();
    assert!(st.settings().is_empty());
    st.execute(&Command::Redo).unwrap();
    assert_eq!(st.settings().len(), 3);
    assert!(st.execute_grouped("x", &[Command::Undo]).is_err());
}

#[test]
fn settings_from_elsewhere_are_one_undo_step() {
    let mut st = DevelopState::new();
    st.execute(&Command::SetParam {
        name: "Exposure2012".into(),
        value: json!(0.5),
    })
    .unwrap();
    st.execute(&Command::Undo).unwrap();
    let mut theirs = std::collections::BTreeMap::new();
    theirs.insert("Saturation".into(), Value::Number(-60.0));
    let changes = st.adopt(theirs.clone(), "Changed outside Ambrotype");
    assert_eq!(changes.len(), 1);
    assert_eq!(st.undo_stack().len(), 1);
    assert!(!st.can_redo());
    // The same settings again: nothing to do.
    assert!(st.adopt(theirs, "again").is_empty());
    assert_eq!(st.undo_stack().len(), 1);
    st.execute(&Command::Undo).unwrap();
    assert!(st.settings().is_empty());
}

#[test]
fn sidecar_keeps_history_and_drops_it_when_another_app_edits() {
    let dir = temp_dir("history");
    let sidecar = dir.join("IMG_0001.xmp");
    std::fs::copy(fixture("sidecar.xmp"), &sidecar).unwrap();
    let mut s = DevelopState::load(&sidecar).unwrap();
    s.execute(&set("Exposure2012", json!(0.5))).unwrap();
    s.execute(&set("Contrast2012", json!(20))).unwrap();
    s.execute_grouped("Look <warm> & \"soft\"", &[set("Vibrance", json!(10))])
        .unwrap();
    s.execute(&Command::Undo).unwrap();
    s.save(&sidecar).unwrap();
    // Saved twice: one history, the foreign metadata still there.
    let s = DevelopState::load(&sidecar).unwrap();
    s.save(&sidecar).unwrap();
    let text = std::fs::read_to_string(&sidecar).unwrap();
    assert_eq!(text.matches("History>").count(), 2, "{text}");
    assert!(text.contains("xmp:Rating=\"4\""), "{text}");

    let back = DevelopState::load(&sidecar).unwrap();
    // The fixture is a Lightroom edit: History starts at it ("Earlier
    // edits"), not at the photo's original.
    assert!(back.history_trimmed());
    let labels = |st: &[amb_protocol::state::HistoryEntry]| -> Vec<String> {
        st.iter().map(|h| h.label.clone()).collect()
    };
    assert_eq!(
        labels(back.undo_stack()),
        ["set_param Exposure2012", "set_param Contrast2012"]
    );
    assert_eq!(labels(back.redo_stack()), ["Look <warm> & \"soft\""]);
    let mut b = back.clone();
    b.execute(&Command::Redo).unwrap();
    assert_eq!(num(&b, "Vibrance"), Some(10.0));
    b.execute(&Command::Undo).unwrap();
    b.execute(&Command::Undo).unwrap();
    b.execute(&Command::Undo).unwrap();
    assert_eq!(
        num(&b, "Exposure2012"),
        Some(0.65),
        "the sidecar's own value"
    );

    // Another app changes a setting: the history no longer fits.
    let edited = text.replace("crs:Exposure2012=\"+0.5\"", "crs:Exposure2012=\"+1.2\"");
    assert_ne!(edited, text, "{text}");
    let other = DevelopState::from_xmp_str(&edited).unwrap();
    assert_eq!(num(&other, "Exposure2012"), Some(1.2));
    assert!(other.undo_stack().is_empty() && other.redo_stack().is_empty());
    assert!(
        other.history_trimmed(),
        "History starts at the other app's edit"
    );
    // A rating changed elsewhere leaves the settings, and the history, alone.
    let rated = text.replace("xmp:Rating=\"4\"", "xmp:Rating=\"2\"");
    assert_eq!(
        DevelopState::from_xmp_str(&rated)
            .unwrap()
            .undo_stack()
            .len(),
        2
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn long_history_keeps_the_newest_steps() {
    let dir = temp_dir("history-long");
    let sidecar = dir.join("IMG_0002.xmp");
    let mut s = DevelopState::new();
    for i in 0..6000 {
        s.execute(&set("Exposure2012", json!(f64::from(i % 400) / 100.0)))
            .unwrap();
    }
    s.save(&sidecar).unwrap();
    let size = std::fs::metadata(&sidecar).unwrap().len();
    assert!(size < 600 * 1024, "{size} bytes");
    let back = DevelopState::load(&sidecar).unwrap();
    assert!(back.history_trimmed());
    let kept = back.undo_stack().len();
    assert!(kept > 1000 && kept < 6000, "{kept}");
    assert_eq!(back.undo_stack().last(), s.undo_stack().last());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn snapshots_save_apply_and_travel_in_the_sidecar() {
    let dir = temp_dir("snapshots");
    let sidecar = dir.join("IMG_0003.xmp");
    std::fs::copy(fixture("sidecar.xmp"), &sidecar).unwrap();
    let mut s = DevelopState::load(&sidecar).unwrap();
    let steps = s.undo_stack().len();
    let snap = |name: &str| Command::SaveSnapshot { name: name.into() };
    s.execute(&snap("  Before  ")).unwrap();
    assert_eq!(s.undo_stack().len(), steps + 1, "saving is an undo step");
    s.execute(&set("Exposure2012", json!(1.5))).unwrap();
    s.execute(&set("Vibrance", json!(30))).unwrap();
    s.execute(&snap("Bright")).unwrap();
    assert!(s.execute(&snap(" ")).is_err());

    // Applying is one undoable step that makes every setting the snapshot's.
    let out = s
        .execute(&Command::ApplySnapshot {
            name: "Before".into(),
        })
        .unwrap();
    assert_eq!(out.command, "apply_snapshot Before");
    assert_eq!(num(&s, "Exposure2012"), Some(0.65));
    assert_eq!(s.get("Vibrance"), None);
    s.execute(&Command::Undo).unwrap();
    assert_eq!(num(&s, "Vibrance"), Some(30.0));
    assert!(
        s.execute(&Command::ApplySnapshot {
            name: "Nope".into()
        })
        .is_err()
    );

    // Update, rename, delete.
    s.execute(&set("Vibrance", json!(40))).unwrap();
    s.execute(&snap("Bright")).unwrap();
    let rename = |name: &str, to: &str| Command::RenameSnapshot {
        name: name.into(),
        to: to.into(),
    };
    assert!(
        s.execute(&rename("Bright", "Before")).is_err(),
        "name taken"
    );
    s.execute(&rename("Bright", "Vivid")).unwrap();
    let list = s.query(&Query::ListSnapshots).unwrap();
    assert_eq!(list["snapshots"][0]["name"], json!("Before"));
    assert_eq!(list["snapshots"][1]["name"], json!("Vivid"));
    assert_eq!(list["snapshots"][1]["current"], json!(true));
    assert_eq!(list["snapshots"][0]["current"], json!(false));

    // Kept in the sidecar, and in the JSON form.
    s.save(&sidecar).unwrap();
    let back = DevelopState::load(&sidecar).unwrap();
    assert_eq!(back.snapshots(), s.snapshots());
    let vivid = &back.snapshots()[1];
    assert_eq!(
        vivid.settings.get("Vibrance").and_then(Value::as_f64),
        Some(40.0)
    );
    let json = DevelopState::from_json_str(&s.to_json().to_string()).unwrap();
    assert_eq!(json.snapshots(), s.snapshots());

    let mut b = back.clone();
    b.execute(&Command::DeleteSnapshot {
        name: "Before".into(),
    })
    .unwrap();
    b.save(&sidecar).unwrap();
    let text = std::fs::read_to_string(&sidecar).unwrap();
    assert_eq!(text.matches("Snapshots>").count(), 2, "{text}");
    assert_eq!(DevelopState::load(&sidecar).unwrap().snapshots().len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn compact_edit_with_a_brief_report() {
    let dir = temp_dir("compact");
    let sidecar = dir.join("photo.xmp");
    std::fs::copy(fixture("sidecar.xmp"), &sidecar).unwrap();
    let req = |commands: &'static str, dry_run| EditRequest {
        sidecar: &sidecar,
        commands,
        out: None,
        dry_run,
        ai_ok: true,
    };
    let dry = edit::run_compact(&req("exp=+0.9 con+=10 sh=140", true)).unwrap();
    assert_eq!(
        dry.to_brief(),
        "Exposure2012 +0.65→+0.9\nContrast2012 0→+10\nShadows2012 0→+100\n\
         ! Shadows2012 = 140 is outside [-100, 100]; clamped to 100\ndry run, not saved"
    );
    // Net changes only: a setting changed twice shows once, one changed
    // back not at all.
    let report = edit::run_compact(&req("con+=10 con+=5 exp=1 exp=0.65", false)).unwrap();
    assert_eq!(report.to_brief(), "Contrast2012 0→+15\nsaved photo.xmp");
    assert_eq!(
        num(&DevelopState::load(&sidecar).unwrap(), "Contrast2012"),
        Some(15.0)
    );
    let err = edit::run_compact(&req("exp+=lots", false)).unwrap_err();
    assert!(err.to_string().contains("not a number"), "{err}");
}

#[test]
fn a_film_stock_brings_its_grain_and_glow_in_one_undo_step() {
    for cmd in [
        Command::SetFilmStock {
            id: "cinema-500t".into(),
        },
        set("amb:FilmStock", json!("cinema-500t")),
    ] {
        let mut st = DevelopState::new();
        let out = st.execute(&cmd).unwrap();
        assert_eq!(out.command, "Film stock: cinema-500t");
        assert_eq!(out.diff.len(), 7);
        assert_eq!(num(&st, "amb:Halation"), Some(30.0));
        assert_eq!(num(&st, "amb:Bloom"), Some(10.0));
        assert_eq!(num(&st, "GrainAmount"), Some(28.0));
        assert_eq!(num(&st, "GrainSize"), Some(34.0));
        assert_eq!(num(&st, "GrainFrequency"), Some(55.0));
        assert_eq!(st.settings().get("amb:GrainFilm"), Some(&Value::Bool(true)));
        assert_eq!(
            st.settings().get("amb:FilmStock"),
            Some(&Value::Text("cinema-500t".into()))
        );
        st.execute(&Command::Undo).unwrap();
        assert!(st.settings().is_empty());
    }
    // Neutral turns grain off.
    let mut st = DevelopState::new();
    st.execute(&Command::SetFilmStock {
        id: "neutral".into(),
    })
    .unwrap();
    assert_eq!(
        st.settings().get("amb:GrainFilm"),
        Some(&Value::Bool(false))
    );
}

#[test]
fn an_unknown_film_stock_is_an_error_naming_the_list() {
    let mut st = DevelopState::new();
    let err = st
        .execute(&Command::SetFilmStock { id: "nope".into() })
        .unwrap_err();
    assert!(err.to_string().contains("amb negative stocks"), "{err}");
    assert!(st.settings().is_empty());
}

#[test]
fn first_ai_part_is_found_before_it_is_added() {
    let ai = set("EnhanceDenoiseLumaAmount", json!(40));
    let mut st = DevelopState::new();
    assert!(!st.adds_first_ai_part(&[set("Exposure2012", json!(0.5))]));
    assert!(st.adds_first_ai_part(std::slice::from_ref(&ai)));
    assert!(st.settings().is_empty(), "the check changes nothing");
    // Already holding one: no second question.
    st.execute(&ai).unwrap();
    assert!(!st.adds_first_ai_part(&[set("EnhanceDenoiseLumaAmount", json!(60))]));
    // A failing command is no.
    assert!(!DevelopState::new().adds_first_ai_part(&[set("NoSuchSetting", json!(1)), ai]));
}

#[test]
fn a_photos_first_ai_part_needs_ai_ok() {
    let dir = temp_dir("ai-ok");
    let sidecar = dir.join("photo.xmp");
    let run = |cmds: &str, dry_run, ai_ok| {
        edit::run_compact(&EditRequest {
            sidecar: &sidecar,
            commands: cmds,
            out: None,
            dry_run,
            ai_ok,
        })
    };
    let ai = "EnhanceDenoiseLumaAmount=40";
    assert!(matches!(run(ai, false, false), Err(Error::AiAsk)));
    assert!(!sidecar.exists());
    assert!(matches!(run(ai, true, false), Err(Error::AiAsk)));
    run(ai, false, true).unwrap();
    assert!(sidecar.exists());
    // The photo now holds an AI part: no second question.
    run("EnhanceDenoiseLumaAmount=60", false, false).unwrap();
    let clean = dir.join("clean.xmp");
    edit::run_compact(&EditRequest {
        sidecar: &clean,
        commands: "Exposure2012=0.5",
        out: None,
        dry_run: false,
        ai_ok: false,
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_snapshot_alone_is_saved() {
    let dir = temp_dir("snap-only");
    let sidecar = dir.join("a.xmp");
    std::fs::copy(fixture("sidecar.xmp"), &sidecar).unwrap();
    let report = edit::run(&EditRequest {
        sidecar: &sidecar,
        commands: r#"{"cmd":"save_snapshot","name":"Before"}"#,
        out: None,
        dry_run: false,
        ai_ok: true,
    })
    .unwrap();
    assert!(report.written.is_some());
    let back = DevelopState::load(&sidecar).unwrap();
    assert!(back.snapshots().iter().any(|s| s.name == "Before"));
}

#[test]
fn colour_grading_uses_lightroom_s_names_and_blending() {
    // Lightroom keeps the shadow and highlight wheels' hue and saturation as
    // split toning; Ambrotype's old names still set them.
    let mut s = DevelopState::new();
    s.execute(&set("ColorGradeShadowHue", json!(220))).unwrap();
    assert_eq!(num(&s, "SplitToningShadowHue"), Some(220.0));
    assert!(s.get("ColorGradeShadowHue").is_none());
    // A wheel on a fresh photo writes Lightroom's default Blending, so the
    // photo doesn't read as old split toning (Blending 100) in Lightroom.
    assert_eq!(num(&s, "ColorGradeBlending"), Some(50.0));
    s.execute(&Command::ResetParam {
        name: "ColorGradeShadowHue".into(),
    })
    .unwrap();
    assert!(s.get("SplitToningShadowHue").is_none());

    // Old split toning keeps the 100 Lightroom blends it at.
    let mut old = DevelopState::from_settings(
        [
            ("SplitToningShadowHue".to_string(), Value::Number(30.0)),
            (
                "SplitToningShadowSaturation".to_string(),
                Value::Number(40.0),
            ),
        ]
        .into(),
    );
    old.execute(&set("SplitToningHighlightSaturation", json!(20)))
        .unwrap();
    assert_eq!(num(&old, "ColorGradeBlending"), Some(100.0));

    // A state with Ambrotype's old names reads as Lightroom's.
    let renamed = DevelopState::from_settings(
        [("ColorGradeHighlightSat".to_string(), Value::Number(15.0))].into(),
    );
    assert_eq!(num(&renamed, "SplitToningHighlightSaturation"), Some(15.0));
    assert!(renamed.get("ColorGradeHighlightSat").is_none());
}

#[test]
fn a_long_batch_of_strokes_does_not_keep_every_mask_list() {
    let points: Vec<[f64; 2]> = (0..100).map(|i| [i as f64 / 100.0, 0.5]).collect();
    let stroke = |mask: Option<usize>| -> Command {
        let mut c = json!({"cmd": "paint_mask", "points": points, "size": 0.05});
        if let Some(m) = mask {
            c["mask"] = json!(m);
            c["part"] = json!(0);
        }
        serde_json::from_value(c).unwrap()
    };
    let mut cmds = vec![set("Exposure2012", json!(1)), stroke(None)];
    cmds.extend((0..150).map(|_| stroke(Some(0))));
    cmds.push(set("Exposure2012", json!(2)));

    let mut st = DevelopState::new();
    let outcomes = st.execute_all(&cmds).unwrap();
    assert_eq!(outcomes.len(), cmds.len());
    // The masks: their last value once, and at most the early ones besides.
    let masks: Vec<_> = outcomes
        .iter()
        .flat_map(|o| &o.diff)
        .filter(|c| c.name == "MaskGroupBasedCorrections")
        .collect();
    assert_eq!(masks.len(), 1, "every step's list was kept");
    assert_eq!(masks[0].before, None);
    assert_eq!(masks[0].after.as_ref(), st.get("MaskGroupBasedCorrections"));
    // A setting changed early and late still adds up to its whole change.
    let exposure: Vec<_> = outcomes
        .iter()
        .flat_map(|o| &o.diff)
        .filter(|c| c.name == "Exposure2012")
        .collect();
    assert_eq!(exposure[0].before, None);
    assert_eq!(exposure.last().unwrap().after, Some(Value::Number(2.0)));

    // As one step it undoes in one, however many strokes it has.
    let mut one = DevelopState::new();
    one.execute_grouped("Paint", &cmds).unwrap();
    assert_eq!(one.undo_stack().len(), 1);
    assert_eq!(one.undo_stack()[0].label, "Paint");
    assert_eq!(one.settings().len(), st.settings().len());
    one.execute(&Command::Undo).unwrap();
    assert!(one.settings().is_empty());
}
