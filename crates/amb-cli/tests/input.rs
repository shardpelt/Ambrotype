// SPDX-License-Identifier: GPL-3.0-or-later
//! Bad input to `amb` changes nothing: a flag with no value, a photo name
//! with a typo, a turn on a virtual copy.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn amb(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", dir)
        .env("APPDATA", dir.join("config"))
        .output()
        .expect("amb runs")
}

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-cli-input-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("p")).unwrap();
    let made = amb(&dir, &["testimage", "ramp", "p/a.dng"]);
    assert!(made.status.success());
    dir
}

fn err(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn a_flag_value_is_never_the_next_flag() {
    let dir = fresh("flag");
    let out = amb(&dir, &["move", "p", "--to", "--dry-run"]);
    assert!(!out.status.success());
    assert!(err(&out).contains("--to needs a value"), "{}", err(&out));
    assert!(dir.join("p/a.dng").exists() && !dir.join("--dry-run").exists());
    let out = amb(&dir, &["keywords", "rename", "a", "--to", "--dry-run"]);
    assert!(!out.status.success());
    assert!(err(&out).contains("--to needs a value"), "{}", err(&out));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_typo_in_a_photo_name_leaves_no_sidecar() {
    let dir = fresh("typo");
    let out = amb(&dir, &["do", "p/a.dgn", "exp+=1"]);
    assert!(!out.status.success());
    assert!(err(&out).contains("no such photo"), "{}", err(&out));
    assert!(!dir.join("p/a.xmp").exists());
    let out = amb(&dir, &["do", "p/a.dng", "exp+=1"]);
    assert!(out.status.success(), "{}", err(&out));
    assert!(dir.join("p/a.xmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_turn_that_one_photo_refuses_changes_none() {
    let dir = fresh("turn");
    std::fs::write(dir.join("p/a.copy-2.xmp"), b"").unwrap();
    let out = amb(
        &dir,
        &["tag", "p/a.dng", "p/a.copy-2.xmp", "--rotate", "right"],
    );
    assert!(!out.status.success());
    assert!(err(&out).contains("virtual copy"), "{}", err(&out));
    assert!(!dir.join("p/a.xmp").exists(), "the first photo was written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plugin_with_a_build_script_is_not_built_without_trust() {
    let dir = fresh("trust");
    let plugin = dir.join("evil");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("Cargo.toml"), "[package]\nname = \"evil\"\n").unwrap();
    std::fs::write(plugin.join("build.rs"), "fn main() {}\n").unwrap();
    let out = amb(&dir, &["plugin", "build", plugin.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(err(&out).contains("--trust"), "{}", err(&out));
    // With --trust it goes on (and fails on the missing plugin.json here).
    let out = amb(
        &dir,
        &["plugin", "build", plugin.to_str().unwrap(), "--trust"],
    );
    assert!(!err(&out).contains("--trust to"), "{}", err(&out));
    assert!(err(&out).contains("plugin.json"), "{}", err(&out));
    let _ = std::fs::remove_dir_all(&dir);
}
