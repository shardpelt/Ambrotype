// SPDX-License-Identifier: GPL-3.0-or-later
//! Guard tests: the help text against the dispatch and the features list,
//! and the counts that may only fall (docs/codestyle.md).

mod common;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap()
}

/// A test that starts `amb` on its own forgets a system's settings variable
/// sooner or later, and then reads and writes the settings of whoever runs it.
#[test]
fn every_test_starts_amb_through_the_launcher() {
    let own = concat!("CARGO_BIN_EXE", "_amb");
    let tests = root().join("crates/amb-cli/tests");
    let on_their_own: Vec<_> = std::fs::read_dir(tests)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && std::fs::read_to_string(p).unwrap().contains(own))
        .collect();
    assert!(
        on_their_own.is_empty(),
        "use `launch::amb()` or `launch::amb_in(dir)` (tests/common/launch.rs): {on_their_own:?}"
    );
}

/// The command names of `USAGE`: `amb NAME` at the start of a line, indented four spaces.
fn usage_names() -> BTreeSet<String> {
    read("crates/amb-cli/src/usage.rs")
        .lines()
        .filter_map(|l| l.strip_prefix("    amb "))
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect::<String>()
        })
        .filter(|n| !n.is_empty())
        .collect()
}

#[test]
fn every_usage_command_has_an_arm() {
    let main = read("crates/amb-cli/src/main.rs");
    let missing: Vec<_> = usage_names()
        .into_iter()
        .filter(|n| !main.contains(&format!("\"{n}\"")))
        .collect();
    assert!(
        missing.is_empty(),
        "in the help text but not in main.rs's match: {missing:?}"
    );
}

#[test]
fn every_features_command_is_in_usage() {
    let usage = usage_names();
    let features = read("docs/FEATURES.md");
    let mut missing = BTreeSet::new();
    for part in features.split("`amb ").skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if !name.is_empty() && !usage.contains(&name) {
            missing.insert(name);
        }
    }
    assert!(
        missing.is_empty(),
        "docs/FEATURES.md names `amb` commands the help text lacks: {missing:?}"
    );
}

/// Every `.rs` file under `crates/*/src` and `plugins/*/src`, with its
/// production lines, raw and with comments and literals blanked (all but its `#[cfg(test)]` items; test files have none:
/// `tests/`, `tests.rs` and the editor's `checks.rs`, a module only tests build).
fn production_sources() -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for top in ["crates", "plugins"] {
        for entry in std::fs::read_dir(root().join(top)).unwrap().flatten() {
            let mut dirs = vec![entry.path().join("src")];
            while let Some(d) = dirs.pop() {
                let Ok(read_dir) = std::fs::read_dir(&d) else {
                    continue;
                };
                for e in read_dir.flatten() {
                    let p = e.path();
                    let name = p.to_string_lossy().replace('\\', "/");
                    if p.is_dir() {
                        dirs.push(p);
                    } else if name.ends_with(".rs")
                        && !name.contains("/tests/")
                        && !name.ends_with("/tests.rs")
                        && !name.ends_with("/amb-gui/src/checks.rs")
                    {
                        let text = std::fs::read_to_string(&p).unwrap();
                        let production = common::production_lines(&text);
                        let raw = production.join("\n");
                        let quiet = common::quiet(&raw, true);
                        found.push((name, raw, quiet));
                    }
                }
            }
        }
    }
    found
}

// Lower a limit when you remove some, never raise it.
const ALLOW_LIMIT: usize = 16;
const UNWRAP_LIMIT: usize = 1;

#[test]
fn counts_may_only_fall() {
    let sources = production_sources();
    let count = |needles: &[&str]| -> Vec<(String, usize)> {
        sources
            .iter()
            .map(|(f, _, t)| {
                (
                    f.clone(),
                    needles.iter().map(|n| t.matches(n).count()).sum::<usize>(),
                )
            })
            .filter(|(_, n)| *n > 0)
            .collect()
    };
    let allows = count(&["#[allow(", "#![allow("]);
    let total: usize = allows.iter().map(|(_, n)| n).sum();
    assert!(
        total <= ALLOW_LIMIT,
        "#[allow] count {total} is past {ALLOW_LIMIT}: fix the cause or use an Options struct. In: {allows:?}"
    );
    let unwraps = count(&[".unwrap()"]);
    let total: usize = unwraps.iter().map(|(_, n)| n).sum();
    assert!(
        total <= UNWRAP_LIMIT,
        "bare unwrap() count {total} is past {UNWRAP_LIMIT}: return the crate's Error, or expect(\"why it can't fail\"). In: {unwraps:?}"
    );
}

/// AI-free mode ([`amb_presets::ai_free`]) promises no model touches a photo
/// by any path. Two source checks keep that true when code is added:
///
/// 1. Every engine hook setter (`pub fn set_…` in `amb-engine`) is listed in
///    `GATED_HOOKS` or, for a model that only looks, `LOOKING_HOOKS`, and
///    the engine files that call the hooks keep their gates (a count of
///    `ai_free::` uses).
/// 2. Model loading is only in `amb-ai`, and in each of its files the places
///    that load a model (`model_for_path(`) or fetch one (`ureq::`) are no
///    more than that file's `ai_free::check` calls. A new load site without a
///    gate (or a new file with one) fails here. The table below lists the
///    load sites by file, so a new site is a conscious edit.
#[test]
fn every_model_path_passes_ai_free_mode() {
    let sources = production_sources();

    let uses = |files: &[(String, String)], file: &str, needle: &str| -> usize {
        files
            .iter()
            .filter(|(f, _)| f.ends_with(file))
            .map(|(_, t)| t.matches(needle).count())
            .sum()
    };

    // 1. Hooks. (Whole files: `subject.rs` has a test-only function before
    // its setters, which `production_sources` would cut at.)
    let whole = |krate: &str| -> Vec<(String, String)> {
        let mut files = Vec::new();
        let mut dirs = vec![root().join(format!("crates/{krate}/src"))];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("tests.rs") {
                    files.push((
                        p.to_string_lossy().replace('\\', "/"),
                        std::fs::read_to_string(&p).unwrap(),
                    ));
                }
            }
        }
        files
    };
    let engine_files = whole("amb-engine");
    let mut setters = BTreeSet::new();
    for (_, text) in &engine_files {
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("pub fn set_") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                setters.insert(format!("set_{name}"));
            }
        }
    }
    // The plugin resolver resolves effects; it runs no model.
    setters.remove("set_resolver");
    let listed: BTreeSet<String> = amb_presets::ai_free::GATED_HOOKS
        .iter()
        .chain(amb_presets::ai_free::LOOKING_HOOKS)
        .map(|h| h.rsplit("::").next().unwrap_or(h).to_string())
        .collect();
    assert_eq!(
        setters, listed,
        "engine hook setters and amb_presets::ai_free::GATED_HOOKS (with LOOKING_HOOKS) differ: gate the new hook at call time and list it"
    );
    for (file, at_least) in [
        ("subject.rs", 4),
        ("retouch/inpaint.rs", 1),
        ("raw_denoise.rs", 2),
    ] {
        let n: usize = engine_files
            .iter()
            .filter(|(f, _)| f.ends_with(file))
            .map(|(_, t)| t.matches("ai_free::").count())
            .sum();
        assert!(
            n >= at_least,
            "amb-engine/src/{file} should check AI-free mode at least {at_least} times, has {n}"
        );
    }

    // 2. Model loading.
    for (file, text, _) in &sources {
        if !file.contains("/amb-ai/src/")
            && (text.contains("model_for_path(") || text.contains("tract_onnx::onnx()"))
        {
            panic!(
                "{file} loads a model outside amb-ai; models go through amb-ai (and its ai_free checks)"
            );
        }
        if !file.contains("/amb-gpu/src/") && !file.contains("/amb-ai/src/net/") {
            assert!(
                !text.contains(".nn()"),
                "{file} opens the GPU's neural-network session; only amb-ai's net may"
            );
        }
    }
    // (file, model load sites): the whole list.
    let sites = [
        ("model.rs", 1),
        ("remove.rs", 1),
        ("objects.rs", 1),
        ("faces.rs", 1),
        ("denoise.rs", 1),
        ("search.rs", 1),
    ];
    let loads = |text: &str| text.matches("model_for_path(").count();
    let ai_files = whole("amb-ai");
    let total: usize = ai_files.iter().map(|(_, t)| loads(t)).sum();
    assert_eq!(
        total,
        sites.iter().map(|(_, n)| n).sum::<usize>(),
        "amb-ai loads models somewhere not in this table: add the site (and its ai_free::check) here"
    );
    for (file, n) in sites {
        assert_eq!(uses(&ai_files, file, "model_for_path("), n, "{file}");
    }
    for (file, text) in &ai_files {
        let gates = text.matches("ai_free::check").count();
        let paths = loads(text) + text.matches("ureq::").count();
        assert!(
            gates >= paths,
            "{file}: {paths} model load or download sites but {gates} ai_free::check calls"
        );
    }
    // The single runner and loader.
    assert!(
        uses(&ai_files, "net/mod.rs", "ai_free::check") >= 2,
        "amb-ai's net::build and Net::run must both check AI-free mode"
    );
}

/// Commands that take no `--json`, and why. A command that prints data is
/// not here: it passes `json` to its code (an AI agent reads `--json`).
const TEXT_ONLY: &[(&str, &str)] = &[
    ("man", "prints the manual page"),
    (
        "mcp",
        "serves the Model Context Protocol; its output is the protocol",
    ),
    ("ref", "prints a card of text for AI clients"),
    ("testimage", "writes a file; a one-line receipt"),
    ("plugin new", "writes a project; a one-line receipt"),
    (
        "plugin build",
        "builds a module; prints cargo's output, then `plugin check`'s",
    ),
    ("slideshow", "opens a window"),
    ("share", "writes a page; a one-line receipt"),
    ("preset dump", "always prints JSON"),
    ("query", "always prints JSON"),
    ("calibration defaults", "always prints JSON"),
    ("protocol schema", "always prints JSON"),
];

/// The keys (`lens info`, `trash`) of the arms in `main.rs`'s dispatch, each
/// with whether that arm uses `json`.
fn dispatch_arms() -> Vec<(String, bool)> {
    let main = read("crates/amb-cli/src/main.rs");
    let start = main
        .find("let result = match positional.as_slice() {")
        .expect("the dispatch");
    let end = main[start..]
        .find("\n        _ => {")
        .expect("its last arm")
        + start;
    let mut arms: Vec<String> = Vec::new();
    for line in main[start..end].lines().skip(1) {
        if line.starts_with("        [") {
            arms.push(String::new());
        }
        if let Some(arm) = arms.last_mut() {
            arm.push_str(line);
            arm.push('\n');
        }
    }
    let mut out = Vec::new();
    for arm in arms {
        let (head, _) = arm.split_once("=>").expect("an arm has =>");
        // The guard (`if json`) counts as using it, as does the body.
        let mut uses_json = false;
        for (i, _) in arm.match_indices("json") {
            let before = arm[..i].chars().next_back();
            let after = arm[i + 4..].chars().next();
            // A variable `json`, not a word inside a string or `print_json`.
            uses_json |= before.is_some_and(|c| " (\n".contains(c))
                && after.is_some_and(|c| ", )\n;".contains(c));
        }
        // Each `[...]` pattern at the top level of the head.
        let mut depth = 0;
        let mut group = String::new();
        for c in head.chars() {
            match c {
                '[' if depth == 0 => depth = 1,
                '[' => {
                    depth += 1;
                    group.push(c);
                }
                ']' if depth == 1 => {
                    depth = 0;
                    out.extend(group_keys(&group).into_iter().map(|k| (k, uses_json)));
                    group.clear();
                }
                ']' => {
                    depth -= 1;
                    group.push(c);
                }
                _ if depth > 0 => group.push(c),
                _ => {}
            }
        }
    }
    out
}

/// The command keys one pattern names: `"lens", "info", raw` is `lens info`;
/// `kind @ ("move" | "rename")` is `move` and `rename`.
fn group_keys(group: &str) -> Vec<String> {
    let quoted = |s: &str| -> Option<String> {
        let s = s.trim();
        (s.len() > 1 && s.starts_with('"') && s.ends_with('"')).then(|| s[1..s.len() - 1].into())
    };
    if let Some((_, alts)) = group.split_once("@ (") {
        let alts = alts.split(')').next().unwrap_or("");
        return alts.split('|').filter_map(quoted).collect();
    }
    let words: Vec<String> = group.split(',').map_while(quoted).take(2).collect();
    if words.is_empty() {
        Vec::new()
    } else {
        vec![words.join(" ")]
    }
}

#[test]
fn every_command_takes_json_or_says_why_not() {
    let arms = dispatch_arms();
    let has_arm = |key: &str| arms.iter().any(|(k, _)| k == key);
    let takes_json = |key: &str| arms.iter().any(|(k, j)| k == key && *j);
    let text_only = |key: &str| TEXT_ONLY.iter().any(|(k, _)| *k == key);
    let mut bad = BTreeSet::new();
    for line in read("crates/amb-cli/src/usage.rs").lines() {
        let Some(rest) = line.strip_prefix("    amb ") else {
            continue;
        };
        let words: Vec<&str> = rest
            .split_whitespace()
            .take_while(|w| {
                w.starts_with(|c: char| c.is_ascii_lowercase())
                    && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')
            })
            .take(2)
            .collect();
        if words.is_empty() {
            continue;
        }
        let two = words.join(" ");
        let key = [two.as_str(), words[0]]
            .into_iter()
            .find(|k| has_arm(k) || text_only(k));
        match key {
            Some(k) if takes_json(k) || text_only(k) => {}
            Some(k) => {
                bad.insert(k.to_string());
            }
            None => {
                bad.insert(format!("{two} (no arm found)"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "these `amb` commands print data without --json: pass `json` to them in main.rs, or add them to TEXT_ONLY with a reason: {bad:?}"
    );
    for (key, why) in TEXT_ONLY {
        assert!(!why.is_empty(), "{key}: say why");
        assert!(
            has_arm(key),
            "TEXT_ONLY names {key:?}, which has no arm in main.rs"
        );
        assert!(
            !takes_json(key),
            "{key:?} takes --json now: take it off TEXT_ONLY"
        );
    }
}

// ---------------------------------------------------------------- safety
// The counts that hold docs/codestyle.md §12 (atomic writes, read errors,
// bulk jobs, names from outside, sync commands on the session), §4 (locks)
// and §5 (progress). Each may only fall: old code is fixed over time, new
// code adds none. Lower a limit when you remove some, never raise it.
const WRITE_LIMIT: usize = 19;
const READ_OK_LIMIT: usize = 14;
const LOOP_TRY_LIMIT: usize = 24;
const JOIN_LIMIT: usize = 13;
const LOCK_LIMIT: usize = 0;
const SYNC_SESSION_LIMIT: usize = 0;
const PROGRESS_LIMIT: usize = 7;
const EDIT_BY_SIDECAR_LIMIT: usize = 0;

/// `text` with comments and literals blanked, line breaks kept.
fn quieted(text: &str) -> String {
    common::quiet(text, true)
}

/// Lines of `text` from `start` to the one where braces (in `quiet`, the
/// same text quieted) balance after the first `{`, as one string.
fn body_from(quiet_lines: &[&str], start: usize) -> String {
    let (mut depth, mut started) = (0i64, false);
    let mut body = String::new();
    for l in &quiet_lines[start..] {
        depth += l.matches('{').count() as i64 - l.matches('}').count() as i64;
        started |= l.contains('{');
        body.push_str(l);
        body.push('\n');
        if started && depth <= 0 {
            break;
        }
    }
    body
}

/// `read_to_string(` statements (up to 3 lines, to the next `;`) with `.ok()`.
fn read_ok(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let mut n = 0;
    for (i, l) in lines.iter().enumerate() {
        for (at, _) in l.match_indices("read_to_string(") {
            let mut stmt = l[at..].to_string();
            let mut j = i;
            while !stmt.contains(';') && j + 1 < lines.len() && j < i + 2 {
                j += 1;
                stmt.push_str(lines[j]);
            }
            let stmt = stmt.split(';').next().unwrap_or("");
            n += usize::from(stmt.contains(".ok()"));
        }
    }
    n
}

/// `?` followed by `;`, `.`, `)` or `,` in the body of each `for … in … {`
/// loop whose expression names `paths` or `photos`.
fn loop_tries(text: &str) -> usize {
    let quiet = quieted(text);
    let quiet_lines: Vec<&str> = quiet.lines().collect();
    let mut n = 0;
    for (i, l) in quiet_lines.iter().enumerate() {
        let t = l.trim();
        let Some(rest) = t.strip_prefix("for ") else {
            continue;
        };
        let Some((_, expr)) = rest.split_once(" in ") else {
            continue;
        };
        if !expr.ends_with('{') || !(expr.contains("paths") || expr.contains("photos")) {
            continue;
        }
        let body = body_from(&quiet_lines, i);
        n += body
            .as_bytes()
            .windows(2)
            .filter(|w| w[0] == b'?' && b";.),".contains(&w[1]))
            .count();
    }
    n
}

/// The bodies (signature included) of every `fn` in `quiet`, by name.
fn add_fns(quiet: &str, fns: &mut HashMap<String, Vec<String>>) {
    let lines: Vec<&str> = quiet.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        for (at, _) in l.match_indices("fn ") {
            let rest = &l[at + 3..];
            let name: String = rest.chars().take_while(|&c| is_word(c)).collect();
            if !name.is_empty() {
                fns.entry(name).or_default().push(body_from(&lines, i));
            }
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The functions `body` calls with the state or the app: as an argument, or
/// as a method of the state.
fn handed_on(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (open, _) in body.match_indices('(') {
        let before = &body[..open];
        let head = before.trim_end_matches(is_word);
        let name = &before[head.len()..];
        let mut depth = 0;
        let end = body[open..].find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0
        });
        let args = &body[open..open + end.unwrap_or(0)];
        let given = args
            .split(|c| !is_word(c))
            .any(|w| w == "state" || w == "app");
        let method = head.strip_suffix('.').is_some_and(|h| {
            let h = h.trim_end();
            h.ends_with("state") || h.ends_with("state.inner()")
        });
        if !name.is_empty() && (given || method) {
            out.push(name);
        }
    }
    out
}

/// Whether `name`, or anything it hands the state to, takes the photo's lock.
fn takes_session<'a>(
    name: &'a str,
    fns: &'a HashMap<String, Vec<String>>,
    seen: &mut HashSet<&'a str>,
) -> bool {
    seen.insert(name);
    fns.get(name).into_iter().flatten().any(|body| {
        body.contains(".session")
            || handed_on(body)
                .into_iter()
                .any(|next| !seen.contains(next) && takes_session(next, fns, seen))
    })
}

/// Sync `#[tauri::command]` fns (not `async`, not `(async)`) whose body
/// mentions `session`, or hands the state or the app to a function (to any
/// depth) that takes the photo's lock.
fn sync_session(text: &str, fns: &HashMap<String, Vec<String>>) -> usize {
    let quiet = quieted(text);
    let quiet_lines: Vec<&str> = quiet.lines().collect();
    let mut n = 0;
    for (i, l) in quiet_lines.iter().enumerate() {
        if l.trim() != "#[tauri::command]" {
            continue;
        }
        let Some(f) =
            (i + 1..quiet_lines.len().min(i + 6)).find(|&j| quiet_lines[j].contains("fn "))
        else {
            continue;
        };
        if quiet_lines[f].contains("async fn") {
            continue;
        }
        let body = body_from(&quiet_lines, f);
        n += usize::from(
            body.contains("session")
                || handed_on(&body)
                    .into_iter()
                    .any(|next| takes_session(next, fns, &mut HashSet::new())),
        );
    }
    n
}

/// `emit(` calls (found in `quiet`) whose first string literal, read from
/// `raw` on that line or the next two, ends in `-progress"`.
fn progress_emits(raw: &str, quiet: &str) -> usize {
    let raw_lines: Vec<&str> = raw.lines().collect();
    let mut n = 0;
    for (i, l) in quiet.lines().enumerate() {
        for (at, _) in l.match_indices("emit(") {
            let mut text = raw_lines[i][at..].to_string();
            for next in raw_lines.iter().skip(i + 1).take(2) {
                text.push('\n');
                text.push_str(next);
            }
            let rest = &text["emit(".len()..];
            n += usize::from(
                rest.split_once('"')
                    .and_then(|(_, r)| r.split_once('"'))
                    .is_some_and(|(lit, _)| lit.ends_with("-progress")),
            );
        }
    }
    n
}

#[test]
fn safety_counts_may_only_fall() {
    let sources = production_sources();
    let report = |name: &str, limit: usize, hint: &str, per: Vec<(String, usize)>| {
        let per: Vec<_> = per.into_iter().filter(|(_, n)| *n > 0).collect();
        let total: usize = per.iter().map(|(_, n)| n).sum();
        assert!(
            total <= limit,
            "{name} count {total} is past {limit}: {hint}. In: {per:?}"
        );
    };
    let each = |scope: &[&str], f: &dyn Fn(&str, &str) -> usize| -> Vec<(String, usize)> {
        sources
            .iter()
            .filter(|(p, _, _)| scope.is_empty() || scope.iter().any(|s| p.contains(s)))
            .map(|(p, _, quiet)| (p.clone(), f(p, quiet)))
            .collect()
    };
    report(
        "fs::write(",
        WRITE_LIMIT,
        "write a file the app owns atomically (docs/codestyle.md §12)",
        each(&[], &|_, t| t.matches("fs::write(").count()),
    );
    report(
        "read_to_string(..).ok()",
        READ_OK_LIMIT,
        "only NotFound means no file; return other errors (docs/codestyle.md §12)",
        each(&[], &|_, t| read_ok(t)),
    );
    report(
        "? in a loop over paths or photos",
        LOOP_TRY_LIMIT,
        "put each photo's error in the Report and carry on (docs/codestyle.md §12)",
        each(&[], &|_, t| loop_tries(t)),
    );
    report(
        ".join(id) / .join(name)",
        JOIN_LIMIT,
        "check a name from outside once before joining it (docs/codestyle.md §12)",
        each(&["crates/amb-gui/src", "crates/amb-cli/src"], &|_, t| {
            [".join(id)", ".join(&id)", ".join(name)", ".join(&name)"]
                .iter()
                .map(|n| t.matches(n).count())
                .sum()
        }),
    );
    report(
        ".lock()? / .lock().ok() / .lock().map_err( / if let Ok(..lock())",
        LOCK_LIMIT,
        "take a lock with unwrap_or_else(|e| e.into_inner()) (docs/codestyle.md §4)",
        each(&[], &|_, t| {
            t.matches(".lock()?").count()
                + t.matches(".lock().ok()").count()
                + t.matches(".lock().map_err(").count()
                + t.lines()
                    .filter(|l| l.contains("if let Ok(") && l.contains(".lock()"))
                    .count()
        }),
    );
    let mut gui_fns = HashMap::new();
    for (path, _, quiet) in &sources {
        if path.contains("crates/amb-gui/src") {
            add_fns(quiet, &mut gui_fns);
        }
    }
    report(
        "sync editor commands using session",
        SYNC_SESSION_LIMIT,
        "make it `async` or `#[tauri::command(async)]` (docs/codestyle.md §12)",
        each(&["crates/amb-gui/src"], &|_, t| sync_session(t, &gui_fns)),
    );
    report(
        "a photo's edit loaded or changed by its sidecar path alone",
        EDIT_BY_SIDECAR_LIMIT,
        "use amb_library::edit (load, run, query): it also finds the edit a DNG or a          JPEG keeps inside its own file, which a new sidecar would hide (docs/codestyle.md §12)",
        sources
            .iter()
            .filter(|(p, _, _)| {
                !p.contains("crates/amb-protocol/") && !p.ends_with("/amb-library/src/edit.rs")
            })
            .map(|(p, _, quiet)| {
                let n = ["load_or_new(", "load_or_inside(", "amb_protocol::edit::run"]
                    .iter()
                    .map(|n| quiet.matches(n).count())
                    .sum();
                (p.clone(), n)
            })
            .collect(),
    );
    report(
        "-progress events emitted without throttled",
        PROGRESS_LIMIT,
        "emit progress through `throttled` in progress.rs (docs/codestyle.md §5)",
        sources
            .iter()
            .filter(|(p, _, _)| p.contains("crates/amb-gui/src") && !p.ends_with("/progress.rs"))
            .map(|(p, raw, quiet)| (p.clone(), progress_emits(raw, quiet)))
            .collect(),
    );
}

/// The calls that need a guard of their own in `quiet`, and the guards there.
/// Inside a function named `…_unguarded` none do: its callers need one.
fn unguarded_decoders(quiet: &str, decoders: &[&str]) -> (usize, usize) {
    let (mut uses, mut guards, mut inside) = (0, 0, false);
    for line in quiet.lines() {
        let calls = line.matches("_unguarded(").count();
        if line.contains("fn ") {
            inside = calls > 0;
            continue;
        }
        if !inside {
            uses += calls
                + decoders
                    .iter()
                    .map(|d| line.matches(d).count())
                    .sum::<usize>();
        }
        guards += line.matches("guarded(").count() - line.matches("_unguarded(").count();
    }
    (uses, guards)
}

#[test]
fn a_guard_counts_once_and_an_unguarded_function_is_its_callers_to_guard() {
    let count = |s: &str| unguarded_decoders(s, &["open("]);
    let body = "fn load_unguarded() {\nopen(a);\nopen(b);\n}\n";
    assert_eq!(
        count(&format!("{body}fn load() {{\nguarded(load_unguarded())")),
        (1, 1)
    );
    assert_eq!(
        count(&format!("{body}fn load() {{\nload_unguarded()")),
        (1, 0)
    );
    assert_eq!(count("fn a() {\nguarded(open(a));\nopen(b)"), (2, 1));
}

/// A decoder library that panics on a crafted file must end in an error, not
/// take the program (or an export's thread) with it.
#[test]
fn every_picture_decoder_runs_guarded() {
    let decoders = [
        "image::open(",
        "image::load_from_memory",
        "ImageReader::open(",
        "ImageReader::new(",
        "ImageReader::with_format(",
        "jpeg_decoder::Decoder::new(",
        "exif::Reader::new(",
    ];
    let mut open = Vec::new();
    for (path, _, quiet) in production_sources() {
        let (uses, guards) = unguarded_decoders(&quiet, &decoders);
        if uses > guards {
            open.push(format!("{path}: {uses} decoder calls, {guards} guarded"));
        }
    }
    assert!(
        open.is_empty(),
        "wrap them in amb_engine::guarded: {open:#?}"
    );
}
