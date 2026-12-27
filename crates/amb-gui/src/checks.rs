// SPDX-License-Identifier: GPL-3.0-or-later
//! Guard tests: the lists a feature is added to, and the old idioms whose
//! counts may only fall (docs/codestyle.md).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn gui_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// Every file under `dir` with this extension, as (path from `dir`, text).
fn files_under(dir: &Path, ext: &str) -> Vec<(String, String)> {
    let mut dirs = vec![dir.to_path_buf()];
    let mut found = Vec::new();
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == ext) {
                let rel = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                found.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// Every file under `crates/amb-gui/ui/` with this extension: (path from `ui/`, text).
fn ui_text(ext: &str) -> Vec<(String, String)> {
    files_under(&gui_root().join("ui"), ext)
}

/// Every `.rs` file under `crates/amb-gui/src/`: (path from `src/`, text).
fn src_text() -> Vec<(String, String)> {
    files_under(&gui_root().join("src"), "rs")
}

/// The names `#[tauri::command]` marks, in every source file.
fn declared_commands() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (_, text) in src_text() {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if !matches!(
                line.trim(),
                "#[tauri::command]" | "#[tauri::command(async)]"
            ) {
                continue;
            }
            let decl = lines[i + 1..]
                .iter()
                .find(|l| {
                    let t = l.trim_start();
                    !t.starts_with("#[") && !t.starts_with("//")
                })
                .expect("a function after #[tauri::command]");
            let after_fn = decl
                .split("fn ")
                .nth(1)
                .expect("`fn` after #[tauri::command]");
            let name: String = after_fn
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            names.insert(name);
        }
    }
    names
}

/// The last path part of each entry of `tauri::generate_handler![ ... ]`.
fn handler_commands() -> BTreeSet<String> {
    let text = std::fs::read_to_string(gui_root().join("src/commands/mod.rs")).unwrap();
    let list = text
        .split("tauri::generate_handler![")
        .nth(1)
        .expect("generate_handler! in commands/mod.rs")
        .split(']')
        .next()
        .unwrap();
    list.lines()
        .map(|l| l.split("//").next().unwrap_or_default())
        .flat_map(|l| l.split(','))
        .map(|e| e.trim().rsplit("::").next().unwrap_or_default().to_string())
        .filter(|e| !e.is_empty())
        .collect()
}

#[test]
fn every_tauri_command_is_in_the_handler() {
    let declared = declared_commands();
    let listed = handler_commands();
    let missing: Vec<_> = declared.difference(&listed).collect();
    let extra: Vec<_> = listed.difference(&declared).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "add to `handler` in src/commands/mod.rs: {missing:?}; listed but not a #[tauri::command]: {extra:?}"
    );
}

#[test]
fn the_ui_calls_only_registered_commands() {
    let listed = handler_commands();
    let mut scripts = ui_text("js");
    scripts.extend(files_under(&gui_root().join("tests/ui"), "js"));
    let mut unknown = BTreeSet::new();
    for (file, text) in &scripts {
        for part in text.split("invoke(").skip(1) {
            let part = part.trim_start();
            if let Some(rest) = part.strip_prefix('"') {
                let name = rest.split('"').next().unwrap_or_default();
                if !listed.contains(name) {
                    unknown.insert(format!("{name} (in {file})"));
                }
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "the UI calls commands the handler doesn't list: {unknown:?}"
    );
}

#[test]
fn every_wire_function_is_called() {
    let scripts = ui_text("js");
    let mut uncalled = Vec::new();
    for (file, text) in &scripts {
        for line in text.lines() {
            let rest = line
                .strip_prefix("async function ")
                .or_else(|| line.strip_prefix("function "));
            let Some(rest) = rest.filter(|r| r.starts_with("wire")) else {
                continue;
            };
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let uses: usize = scripts.iter().map(|(_, t)| word_count(t, &name)).sum();
            if uses < 2 {
                uncalled.push(format!("{name} (in {file})"));
            }
        }
    }
    assert!(
        uncalled.is_empty(),
        "wire functions nobody calls (call it from the part's wire function or `init` in core/app.js): {uncalled:?}"
    );
}

/// How often `word` appears in `text` as a whole identifier.
fn word_count(text: &str, word: &str) -> usize {
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    text.match_indices(word)
        .filter(|(i, _)| {
            let before = text[..*i].chars().next_back();
            let after = text[i + word.len()..].chars().next();
            !before.is_some_and(ident) && !after.is_some_and(ident)
        })
        .count()
}

// The old idioms, as they stand. Lower a limit when you remove some, never
// raise it: the helper in the message does the same job.
const OBJECT_ASSIGN_LIMIT: usize = 0;
const INNER_HTML_LIMIT: usize = 0;
const INLINE_STYLE_LIMIT: usize = 0;
const TOP_LEVEL_LET_LIMIT: usize = 0;
const TOAST_STRING_LIMIT: usize = 0;
const LOCAL_STORAGE_LIMIT: usize = 0;
const CREATE_ELEMENT_LIMIT: usize = 0;
const RETURN_VALUE_LIMIT: usize = 0;
const LINE_ERROR_LIMIT: usize = 0;
// Comparisons and toasts that still spell out `String(e)`; an error line takes the error itself.
const STRING_ERROR_LIMIT: usize = 7;
/// A list spread into a call's arguments: Windows' engine throws past about
/// 125,000, so no list that grows with the library. These are all small.
const SPREAD_ARGS_LIMIT: usize = 16;

#[test]
fn old_idioms_may_only_fall() {
    let scripts = ui_text("js");
    let count = |needle: &str, skip: &str| -> usize {
        scripts
            .iter()
            .filter(|(f, _)| f != skip)
            .map(|(_, t)| t.matches(needle).count())
            .sum()
    };
    let page = std::fs::read_to_string(gui_root().join("ui/index.html")).unwrap();
    let top_level_let: usize = scripts
        .iter()
        .map(|(_, t)| t.lines().filter(|l| l.starts_with("let ")).count())
        .sum();
    let checks = [
        (
            "Object.assign(document.createElement(",
            count("Object.assign(document.createElement(", ""),
            OBJECT_ASSIGN_LIMIT,
            "`el` from core.js",
        ),
        (
            "innerHTML",
            count("innerHTML", ""),
            INNER_HTML_LIMIT,
            "`textContent`, or `el` with children",
        ),
        (
            "style=\" in index.html",
            page.matches("style=\"").count(),
            INLINE_STYLE_LIMIT,
            "a `class` in the stylesheet",
        ),
        (
            "top-level let",
            top_level_let,
            TOP_LEVEL_LET_LIMIT,
            "a `const` state object",
        ),
        (
            "toast(String(",
            count("toast(String(", ""),
            TOAST_STRING_LIMIT,
            "`showError`",
        ),
        (
            "localStorage outside core/core.js",
            count("localStorage", "core/core.js"),
            LOCAL_STORAGE_LIMIT,
            "`store`",
        ),
        (
            "document.createElement( outside core/core.js",
            count("document.createElement(", "core/core.js"),
            CREATE_ELEMENT_LIMIT,
            "`el` from core.js",
        ),
        (
            ".returnValue outside core/core.js",
            count(".returnValue", "core/core.js"),
            RETURN_VALUE_LIMIT,
            "`askDialog`, which resets it on every open",
        ),
        (
            ".textContent = String(e) / t(String(e)) / tError(String(e)) outside core/core.js",
            count(".textContent = String(", "core/core.js")
                + count(".textContent = t(String(", "core/core.js")
                + count(".textContent = tError(", "core/core.js"),
            LINE_ERROR_LIMIT,
            "`lineError`",
        ),
        (
            "String(e) / String(err) outside core/core.js",
            count("String(e)", "core/core.js") + count("String(err)", "core/core.js"),
            STRING_ERROR_LIMIT,
            "`lineError` or `showError`, which take the error itself",
        ),
        (
            "a list spread into push, Math.max, Math.min or String.fromCharCode",
            count(".push(...", "")
                + count("Math.max(...", "")
                + count("Math.min(...", "")
                + count("String.fromCharCode(...", ""),
            SPREAD_ARGS_LIMIT,
            "a loop",
        ),
    ];
    let mut problems = Vec::new();
    for (idiom, now, limit, helper) in checks {
        if now > limit {
            problems.push(format!(
                "{idiom}: {now} uses, limit {limit}. Use {helper} instead; the count may only fall"
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

/// Every script runs in strict mode, so a typo makes an error, not a global
/// (docs/codestyle.md §11: SPDX line, what it holds, then "use strict").
/// A syntax error in one script stops the page, and every UI test with it,
/// and only those tests (in CI) would see it. Node parses each script where
/// it is installed (CI has it); without it this check says so and passes.
#[test]
fn every_script_parses() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node is not installed: the UI scripts' syntax is not checked");
        return;
    }
    // The editor's scripts are classic scripts; the UI tests' are run as the
    // body of an async function, so they parse as modules (top-level await).
    let mut scripts: Vec<(String, String, &str)> = ui_text("js")
        .into_iter()
        .map(|(f, t)| (format!("ui/{f}"), t, "commonjs"))
        .collect();
    scripts.extend(
        files_under(&gui_root().join("tests/ui"), "js")
            .into_iter()
            .map(|(f, t)| (format!("tests/ui/{f}"), t, "module")),
    );
    let mut broken = Vec::new();
    for (file, text, kind) in &scripts {
        let mut node = Command::new("node")
            .args([&format!("--input-type={kind}"), "--check"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        node.stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        let out = node.wait_with_output().unwrap();
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr);
            let line = why.lines().find(|l| l.contains("Error")).unwrap_or("");
            broken.push(format!("{file}: {line}"));
        }
    }
    assert!(broken.is_empty(), "scripts that don't parse: {broken:#?}");
}

#[test]
fn every_script_is_strict() {
    let loose: Vec<String> = ui_text("js")
        .into_iter()
        .filter(|(_, t)| !t.lines().any(|l| l == "\"use strict\";"))
        .map(|(f, _)| f)
        .collect();
    assert!(
        loose.is_empty(),
        "add \"use strict\"; after the header comment of: {}",
        loose.join(", ")
    );
}

// Copies of shared parts, as they stand. Lower a limit when you remove some,
// never raise it: use the part named in the message.
const INTERSECTION_OBSERVER_LIMIT: usize = 0;
const OVERFLOW_ROW_LIMIT: usize = 1;
/// Wheel listeners of their own: the brush size in masks, select and spots,
/// the loupe's magnification and the photo row's sideways scroll. A zoom
/// goes through `wirePinchZoom`, so every zoom answers the same.
const WHEEL_LISTENER_LIMIT: usize = 5;

#[test]
fn copies_of_shared_parts_may_only_fall() {
    let observers: usize = ui_text("js")
        .iter()
        .filter(|(f, _)| f != "core/lazy.js")
        .map(|(_, t)| t.matches("new IntersectionObserver(").count())
        .sum();
    // Rules with a sideways scroll whose selector is not `.photo-row`.
    let css = std::fs::read_to_string(gui_root().join("ui/style.css")).unwrap();
    let rows = css
        .split('}')
        .filter_map(|chunk| chunk.rsplit_once('{'))
        .filter(|(head, body)| {
            let after_brace = head.rsplit('{').next().unwrap_or_default();
            let selector = after_brace.rsplit("*/").next().unwrap_or_default().trim();
            body.contains("overflow-x: auto") && selector != ".photo-row"
        })
        .count();
    let wheels: usize = ui_text("js")
        .iter()
        .filter(|(f, _)| f != "core/pinch.js")
        .map(|(_, t)| t.matches(r#"addEventListener("wheel""#).count())
        .sum();
    let checks = [
        (
            r#"addEventListener("wheel" outside core/pinch.js"#,
            wheels,
            WHEEL_LISTENER_LIMIT,
            "`wirePinchZoom` from core/pinch.js",
        ),
        (
            "new IntersectionObserver( outside core/lazy.js",
            observers,
            INTERSECTION_OBSERVER_LIMIT,
            "`nearView` or `loadQueue` from core/lazy.js",
        ),
        (
            "overflow-x: auto in a rule other than .photo-row",
            rows,
            OVERFLOW_ROW_LIMIT,
            "`photoRow` from core/photo-row.js",
        ),
    ];
    let mut problems = Vec::new();
    for (copy, now, limit, part) in checks {
        if now > limit {
            problems.push(format!(
                "{copy}: {now} found, limit {limit}. Use {part} instead; the count may only fall"
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

/// The table of the app's words is generated; a stale one fails here, as for the man page.
#[test]
fn language_table_is_current() {
    let root = gui_root().join("../..");
    let run = std::process::Command::new("python3")
        .arg(root.join("tools/lang-table.py"))
        .arg("--check")
        .output();
    let Ok(out) = run else {
        eprintln!("python3 not found: the language table was not checked");
        return;
    };
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The mask panel's own sliders take their ranges from the protocol's table
/// (`amb_protocol::masks::FIELD_RANGES` through `maskRange`), not from
/// numbers typed in the script.
#[test]
fn mask_panel_ranges_come_from_the_protocol() {
    let panel = std::fs::read_to_string(gui_root().join("ui/tools/mask-panel.js")).unwrap();
    for r in amb_protocol::masks::FIELD_RANGES {
        assert!(
            panel.contains(&format!("maskRange(\"{}\")", r.key)),
            "mask-panel.js builds no slider from maskRange(\"{}\")",
            r.key
        );
        let typed = format!("label: \"{}\", min", r.label);
        assert!(
            !panel.contains(&typed),
            "mask-panel.js types the range of {}: use maskRange(\"{}\")",
            r.label,
            r.key
        );
    }
}

/// Names in `docs/FEATURES.md` that the app builds from parts, so no file
/// holds them whole.
const FEATURE_NAMES_ALLOWED: &[&str] = &[
    // connect.js: `Start ${app.name} here`, with the agent's name.
    "start … here",
];

/// Every **bold** name right of a `→` in `docs/FEATURES.md` (before its
/// `amb` command) is something the app shows: a label in the UI's files,
/// the editor's code, the settings registry, the hub copy or a plugin's
/// manifest. A renamed button then fails here instead of in a reader's hands.
#[test]
fn features_name_things_the_app_has() {
    let repo = gui_root().join("../..");
    let mut corpus = String::new();
    for ext in ["js", "html", "json"] {
        for (_, t) in ui_text(ext) {
            corpus.push_str(&t);
        }
    }
    for (_, t) in src_text() {
        corpus.push_str(&t);
    }
    for dir in ["crates/amb-presets/data", "crates/amb-gui/data"] {
        for (_, t) in files_under(&repo.join(dir), "json") {
            corpus.push_str(&t);
        }
    }
    for entry in std::fs::read_dir(repo.join("plugins")).unwrap() {
        if let Ok(t) = std::fs::read_to_string(entry.unwrap().path().join("plugin.json")) {
            corpus.push_str(&t);
        }
    }
    let corpus = corpus.to_lowercase();
    let features = std::fs::read_to_string(repo.join("docs/FEATURES.md")).unwrap();
    let mut missing = Vec::new();
    let mut checked = 0;
    for line in features.lines() {
        if !line.starts_with("- **") {
            continue;
        }
        let Some((_, right)) = line.split_once('→') else {
            continue;
        };
        let right = right.split("`amb ").next().unwrap_or_default();
        for bold in right.split("**").skip(1).step_by(2) {
            let name = bold.to_lowercase();
            let name = name.trim().trim_end_matches(['…', '.', ':']).trim();
            checked += 1;
            if !corpus.contains(name) && !FEATURE_NAMES_ALLOWED.contains(&name) {
                missing.push(bold.to_string());
            }
        }
    }
    assert!(
        checked > 200,
        "only {checked} names found: has FEATURES.md changed shape?"
    );
    assert!(
        missing.is_empty(),
        "docs/FEATURES.md names what the app doesn't show (use the label the app shows): {missing:?}"
    );
}

/// How many lines above a deleting call its `askYes` may sit (the handler's start).
const ASK_WITHIN_LINES: usize = 12;

/// Every delete the UI can make (files to the trash, a saved preset, style,
/// collection, template, …) asks first with `askYes`, a few lines above the
/// call, so neither a slip nor an AI agent driving the editor deletes without
/// the person saying yes. The commands that delete: a name with `delete` or
/// `trash` in it, and these four (`ai_model_remove` is reached through
/// `modelAction`; `import_run` deletes the card's originals after a Move).
#[test]
fn every_delete_asks_first() {
    const ALSO: [&str; 4] = [
        "remove_plugin",
        "remove_library_folder",
        "ai_model_remove",
        "import_run",
    ];
    let mut silent = Vec::new();
    for (path, text) in ui_text("js") {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            // `modelAction("…")` passes a command name on to `invoke`.
            let Some(at) = line
                .find("invoke(\"")
                .map(|a| a + 8)
                .or_else(|| line.find("modelAction(\"").map(|a| a + 13))
            else {
                continue;
            };
            let name: String = line[at..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                .collect();
            if !(name.contains("delete") || name.contains("trash") || ALSO.contains(&name.as_str()))
            {
                continue;
            }
            let from = i.saturating_sub(ASK_WITHIN_LINES);
            if !lines[from..=i].iter().any(|l| l.contains("askYes(")) {
                silent.push(format!("{path}:{} {name}", i + 1));
            }
        }
    }
    assert!(
        silent.is_empty(),
        "these delete without asking (askYes) first: {silent:?}"
    );
}

/// The system's own Quit item ends the app without `ExitRequested`, so a
/// failed save of the open photo couldn't hold it back (review 29).
#[test]
fn quit_in_the_menu_is_our_own() {
    for (file, text) in src_text() {
        let used = text.contains(concat!("PredefinedMenuItem", "::quit"));
        assert!(!used, "{file}: use commands::menu::quit");
    }
}
