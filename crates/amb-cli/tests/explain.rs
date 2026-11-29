// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb auto --explain` and `--json`: the reasons for Auto's changes.

use std::process::Command;

fn amb(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", dir)
        .env("APPDATA", dir.join("config"))
        .output()
        .expect("amb runs");
    assert!(
        out.status.success(),
        "amb {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn auto_explains_its_changes() {
    let dir = std::env::temp_dir().join(format!("amb-cli-explain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    amb(&dir, &["testimage", "colorchecker", "dark.dng"]);
    amb(&dir, &["do", "dark.dng", "exp=-2"]);

    let text = amb(&dir, &["auto", "dark.dng", "--tone", "--explain"]);
    assert!(text.contains("Why these changes:"), "{text}");
    assert!(text.contains("Exposure2012"), "{text}");
    assert!(text.contains("this brightens"), "{text}");
    let plain = amb(&dir, &["auto", "dark.dng", "--tone"]);
    assert!(!plain.contains("Why these changes"), "{plain}");

    let json = amb(&dir, &["auto", "dark.dng", "--tone", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let reasons = json["reasons"].as_array().expect("reasons list");
    assert!(!reasons.is_empty(), "{json}");
    assert!(reasons[0]["values"].is_object());
    let _ = std::fs::remove_dir_all(&dir);
}
