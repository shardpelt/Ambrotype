// SPDX-License-Identifier: GPL-3.0-or-later
//! Files the program did not write: a sidecar it can't read is an error, and
//! is left as it is.

use amb_protocol::{Command, DevelopState};
use serde_json::json;

#[test]
fn a_sidecar_that_is_not_utf8_is_an_error_and_is_not_overwritten() {
    let dir = std::env::temp_dir().join(format!("amb-untrusted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.xmp");
    let bytes = b"<x:xmpmeta \xff\xfe not text".to_vec();
    std::fs::write(&path, &bytes).unwrap();
    let e = DevelopState::new().save(&path).unwrap_err().to_string();
    assert!(e.contains("a.xmp"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_value_too_deep_to_read_back_is_refused() {
    let cap = amb_presets::limits::MAX_VALUE_DEPTH;
    let list = |levels: usize| (1..levels).fold(json!(["x"]), |v, _| json!([v]));
    let table = |levels: usize| (1..levels).fold(json!({"A": "x"}), |v, _| json!({ "A": v }));
    let set = |value| Command::SetParam {
        name: "LensBlur".into(),
        value,
    };
    let mixed = |levels: usize| json!({ "A": list(levels - 1) });
    let mut st = DevelopState::new();
    let e = st.execute(&set(mixed(cap + 1))).unwrap_err();
    assert!(e.to_string().contains("nested at most"), "{e}");
    assert_eq!(st, DevelopState::new());
    // At the cap, also in a snapshot and in the history, the sidecar written
    // is read back.
    let dir = std::env::temp_dir().join(format!("amb-deep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.xmp");
    for value in [mixed(cap), table(cap)] {
        let mut st = DevelopState::new();
        st.execute(&set(value)).unwrap();
        st.execute(&Command::SaveSnapshot {
            name: "deep".into(),
        })
        .unwrap();
        st.execute(&set(json!({ "A": "y" }))).unwrap();
        st.save(&path).unwrap();
        let back = DevelopState::load(&path).unwrap();
        assert_eq!(back.undo_stack(), st.undo_stack());
        assert_eq!(back.snapshots(), st.snapshots());
        assert_eq!(back.get("LensBlur"), st.get("LensBlur"));
    }
    // An edit that already holds a deeper one opens and can still be changed.
    let deeper = format!(r#"{{"settings": {{"LensBlur": {}}}}}"#, mixed(cap + 4));
    let mut st = DevelopState::from_json_str(&deeper).unwrap();
    st.execute(&Command::SetParam {
        name: "Exposure2012".into(),
        value: json!(1),
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
