// SPDX-License-Identifier: GPL-3.0-or-later
//! `--dry-run`: the commands that act on it are the ones `usage.rs` shows it
//! for; any other command refuses it before doing anything.

#[path = "common/launch.rs"]
mod launch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The command words of the usage entries that mention `--dry-run`.
fn usage_dry_run_words() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/usage.rs"))
        .expect("usage.rs reads");
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("    amb ") {
            let word = rest.split_whitespace().next().unwrap_or_default();
            entries.push((word.to_string(), String::new()));
        }
        if let Some((_, body)) = entries.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    entries
        .into_iter()
        .filter(|(_, body)| body.contains("--dry-run"))
        .map(|(word, _)| word)
        .collect()
}

#[test]
fn usage_shows_dry_run_for_exactly_the_commands_that_act_on_it() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dry_run.rs"))
        .expect("dry_run.rs reads");
    let list = source
        .split("DRY_RUN_COMMANDS: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("the list is there");
    let listed: BTreeSet<String> = list
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    assert_eq!(listed, usage_dry_run_words());
}

/// Every file and folder under `root`, with each file's bytes.
fn snapshot(root: &std::path::Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path.clone());
                all.insert(path, Vec::new());
            } else {
                let bytes = std::fs::read(&path).unwrap();
                all.insert(path, bytes);
            }
        }
    }
    all
}

#[test]
fn a_dry_run_changes_no_file() {
    let dir = std::env::temp_dir().join(format!("amb-cli-dry-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["p", "card", "to"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let image = amb_testkit::patterns::generate("ramp").unwrap();
    for name in ["p/a.dng", "p/b.dng", "card/c.dng"] {
        amb_testkit::dng::write(&dir.join(name), &image, &Default::default()).unwrap();
    }
    std::fs::write(
        dir.join("cmds.json"),
        r#"[{"cmd":"set_param","name":"Exposure2012","value":1}]"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("t.gpx"),
        "<gpx><trk><trkseg><trkpt lat=\"1\" lon=\"2\"><time>2020-01-01T00:00:00Z</time></trkpt>\
         </trkseg></trk></gpx>",
    )
    .unwrap();
    let amb = |args: &[&str]| {
        launch::amb_in(&dir.join("config"))
            .current_dir(&dir)
            // Nothing here may reach the network.
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .args(args)
            .output()
            .expect("amb runs")
    };
    let ok = |args: &[&str]| {
        let out = amb(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Something for each command to work on.
    ok(&["tag", "p/a.dng", "--add", "trip", "--rating", "1"]);
    ok(&["tag", "p/a.dng", "--place", "52.37,4.89"]);
    ok(&["keywords", "synonyms", "trip", "--set", "journey"]);
    ok(&["keywords", "list"]);
    let plugin = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/auto-tone");
    let cases: &[&[&str]] = &[
        &["render", "p/a.dng", "p/b.dng", "--out-dir", "out"],
        &["render", "p", "--out-dir", "out2"],
        &["do", "p/a.dng", "exp=+1"],
        &["edit", "p/a.xmp", "--commands", "cmds.json"],
        &["negative", "split", "p/b.dng", "--frames", "2"],
        &["import", "card", "to"],
        &["tag", "p", "--rating", "3"],
        &["place", "p", "--gpx", "t.gpx", "--replace"],
        &["place", "p", "--guess", "--apply"],
        &["place", "p", "--names"],
        &["cleanup", "p", "--trash"],
        &["cleanup", "p", "--reject"],
        &["move", "p/a.dng", "--to", "to"],
        &["rename", "p", "--name", "x-{seq}"],
        &["sort", "p", "--into", "sorted"],
        &["trash", "p"],
        &["keywords", "rename", "trip", "--to", "travel"],
        &["keywords", "move", "trip", "--under", "Places"],
        &["keywords", "remove", "trip"],
        &["keywords", "synonyms", "trip", "--set", "voyage"],
        &["plugin", "run", plugin, "p/a.dng"],
        &["slideshow", "p"],
    ];
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dry_run.rs"))
        .expect("dry_run.rs reads");
    let list = source.split("DRY_RUN_COMMANDS").nth(1).unwrap();
    let list = list.split("];").next().unwrap();
    for word in list.split('"').skip(1).step_by(2) {
        assert!(
            cases.iter().any(|c| c[0] == word),
            "add a case here for `amb {word} --dry-run`"
        );
    }
    let before = snapshot(&dir);
    for case in cases {
        let said = ok(&[case, &["--dry-run"][..]].concat());
        let after = snapshot(&dir);
        let changed: BTreeSet<_> = (before.keys().chain(after.keys()))
            .filter(|p| before.get(*p) != after.get(*p))
            .collect();
        assert!(changed.is_empty(), "{case:?} changed {changed:?}: {said}");
        if case.contains(&"--names") {
            assert!(said.contains("Would look up names for 1"), "{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_command_that_would_ignore_dry_run_refuses_it() {
    let dir = std::env::temp_dir().join(format!("amb-cli-dry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| {
        launch::amb_in(&dir.join("config"))
            .args(args)
            .output()
            .expect("amb runs")
    };
    let folder = dir.to_str().unwrap();
    for args in [
        vec!["duplicates", folder, "--dry-run"],
        vec!["render", "a.dng", "b.jpg", "--dry-run"],
    ] {
        let out = run(&args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?}");
        assert!(
            err.contains("`--dry-run` is not supported by `amb ")
                && err.contains("nothing was changed"),
            "{err}"
        );
    }
    // One that acts on it still runs (an empty folder: nothing to trash).
    let out = run(&["trash", folder, "--dry-run"]);
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("is not supported"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
