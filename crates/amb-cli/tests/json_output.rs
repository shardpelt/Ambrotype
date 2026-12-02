// SPDX-License-Identifier: GPL-3.0-or-later
//! `--json` on the commands that used to print only text: each runs on
//! fixtures, and its standard output parses as JSON. (The guard that every
//! command has `--json` or a reason is in `code_health.rs`.)

use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs `amb`; returns its standard output.
fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", dir)
        .env("APPDATA", dir.join("config"))
        .env("AMB_MODELS", dir.join("models"))
        .output()
        .expect("amb runs");
    assert!(
        out.status.success(),
        "amb {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn amb(dir: &Path, args: &[&str]) -> serde_json::Value {
    let text = run(dir, args);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("amb {args:?}: not JSON ({e}): {text}"))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn commands_that_printed_text_print_json() {
    let dir = std::env::temp_dir().join(format!("amb-cli-json-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let amb = |args: &[&str]| amb(&dir, args);

    let plan = amb(&["sweep", "plan", "--json"]);
    assert!(plan["sweeps"].as_array().is_some_and(|s| !s.is_empty()));
    assert!(plan["steps_per_image"].as_u64().unwrap() > 0);

    let guides = amb(&["docs", "--json"]);
    assert!(guides[0]["name"].is_string());

    let layouts = amb(&["collage", "list", "--json"]);
    assert_eq!(layouts[0]["number"], 1);

    let models = amb(&["models", "list", "--json"]);
    assert!(models["models"].is_array());

    let removed = amb(&["models", "remove", "u2netp", "--json"]);
    assert_eq!(removed["removed"], "u2netp");

    let fixtures = root().join("crates/amb-lens/tests/fixtures");
    let matched = amb(&[
        "lens",
        "match",
        "--camera-make",
        "Acme",
        "--camera-model",
        "Mini 2",
        "--lens-model",
        "Zoomar 24-70mm F2.8 Pro | A",
        "--focal",
        "47",
        "--aperture",
        "4",
        "--lens-db",
        fixtures.join("lensfun").to_str().unwrap(),
        "--lcp-dir",
        fixtures.join("lcp").to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(matched["shot"]["camera_make"], "Acme");
    assert_eq!(matched["shot"]["crop_factor"], 1.5);
    assert!(matched["profile"]["source"].is_string());

    run(&dir, &["testimage", "colorchecker", "a.dng"]);
    run(&dir, &["testimage", "ramp", "b.dng"]);
    let profiles = amb(&["profile", "list", "a.dng", "--json"]);
    assert!(profiles["profiles"].is_array());

    let sheet = amb(&["contact", "a.dng", "b.dng", "--out", "sheet.jpg", "--json"]);
    assert_eq!(sheet["photos"], 2);
    assert!(sheet["pages"][0].is_string());

    let collage = amb(&["collage", "1", "a.dng", "b.dng", "--out", "c.jpg", "--json"]);
    assert!(collage[0]["file"].is_string());

    let sample = amb(&["lrcat", "sample", "s.lrcat", "a.dng", "--json"]);
    assert_eq!(sample["photos"], 1);

    let trash = amb(&["trash", "a.dng", "--dry-run", "--json"]);
    assert_eq!(trash["dry_run"], true);
    assert!(trash["files"][0].is_string());

    let kit = amb(&[
        "sweep",
        "generate",
        "--out",
        "kit",
        "--groups",
        "tone",
        "--synthetic",
        "ramp",
        "--json",
    ]);
    assert!(kit["files"].as_u64().unwrap() > 0);

    let plugin = root().join("plugins/duotone");
    let checked = amb(&["plugin", "check", plugin.to_str().unwrap(), "--json"]);
    assert_eq!(checked["ok"], true);
    assert_eq!(checked["id"], "duotone");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn commands_that_change_things_say_so() {
    let dir = std::env::temp_dir().join(format!("amb-cli-json-did-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let amb = |args: &[&str]| amb(&dir, args);
    run(&dir, &["testimage", "colorchecker", "a.dng"]);
    run(&dir, &["testimage", "ramp", "b.dng"]);
    run(&dir, &["lrcat", "sample", "s.lrcat", "a.dng"]);
    std::fs::create_dir_all(dir.join("kit")).unwrap();
    // Commands that change something say so, in JSON too.
    let tagged = amb(&["tag", "a.dng", "--rating", "3", "--dry-run", "--json"]);
    assert_eq!(tagged[0]["dry_run"], true);
    let dupes = amb(&[
        "duplicates",
        "a.dng",
        "b.dng",
        "--json",
        "--catalog",
        "c.sqlite",
    ]);
    assert!(dupes.is_array());
    let found = amb(&[
        "cleanup",
        "a.dng",
        "b.dng",
        "--json",
        "--catalog",
        "c.sqlite",
    ]);
    assert!(found.is_array());
    let added = amb(&["catalog", "add", "kit", "--folders", "f.json", "--json"]);
    assert_eq!(added["folders"].as_array().map(Vec::len), Some(1));
    let removed = amb(&["catalog", "remove", "kit", "--folders", "f.json", "--json"]);
    assert_eq!(removed["folders"].as_array().map(Vec::len), Some(0));
    let forgot = amb(&[
        "catalog",
        "forget",
        "kit",
        "--catalog",
        "c.sqlite",
        "--json",
    ]);
    assert_eq!(forgot["forgot"], 0);
    let col = ["--collections", "coll", "--json"];
    let added = amb(&[&["collection", "add", "mine", "a.dng"], &col[..]].concat());
    assert_eq!(added["photos"], 1);
    let gone = amb(&[&["collection", "remove", "mine", "a.dng"], &col[..]].concat());
    assert_eq!(gone["photos"], 0);
    let deleted = amb(&[&["collection", "delete", "mine"], &col[..]].concat());
    assert_eq!(deleted["deleted"], "mine");
    run(&dir, &["watermark", "save", "mark", "© You"]);
    let shown = amb(&["watermark", "show", "mark", "--json"]);
    assert!(shown.is_object(), "{shown}");
    let deleted = amb(&["watermark", "delete", "mark", "--json"]);
    assert_eq!(deleted["deleted"], "mark");
    run(&dir, &["lrcat", "open", "s.lrcat"]);
    let closed = amb(&["lrcat", "close", "s.lrcat", "--json"]);
    assert!(closed["closed"].is_string(), "{closed}");

    // A convert that failed on a photo says so in its exit status.
    std::fs::write(dir.join("bad.dng"), b"not a raw").unwrap();
    let bad = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(["convert", "bad.dng", "--to", "out", "--json"])
        .current_dir(&dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", &dir)
        .output()
        .unwrap();
    assert!(
        !bad.status.success(),
        "convert exited 0 with a failed photo"
    );
    let report: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert!(!report["errors"].as_array().unwrap().is_empty(), "{report}");
}
