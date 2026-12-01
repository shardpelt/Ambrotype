// SPDX-License-Identifier: GPL-3.0-or-later
//! `--dry-run`: the commands that act on it are the ones `usage.rs` shows it
//! for; any other command refuses it before doing anything.

use std::collections::BTreeSet;
use std::process::Command;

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

#[test]
fn a_command_that_would_ignore_dry_run_refuses_it() {
    let dir = std::env::temp_dir().join(format!("amb-cli-dry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_amb"))
            .args(args)
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", dir.join("config"))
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
