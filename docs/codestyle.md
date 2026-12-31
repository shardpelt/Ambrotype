# Code style

How code is written here, so the codebase stays lean while features keep landing. Read it before a change; compare a change against it in review. It is short on purpose: the detail of how the code is built is in [ARCHITECTURE.md](ARCHITECTURE.md), the steps of common changes in [recipes.md](recipes.md).

Each rule says what holds it: **(test)** a test fails, **(lint)** `cargo fmt` or `clippy` fails, **(review)** only a reader catches it. A rule that keeps being broken should become a test, not a longer sentence here.

**Three parts have a file of their own,** so a session loads only what it needs:

| Changing | Read before the first edit |
|---|---|
| Rust | [.claude/rules/rust.md](../.claude/rules/rust.md) (§4 and §12, Safety) |
| the editor's UI | [.claude/rules/ui.md](../.claude/rules/ui.md) (§5) |
| a file that passed its size | [splitting.md](splitting.md) (§11) |

Claude Code loads the first two by itself when it opens a matching file, but only in the folder it was started in. An agent in a worktree, or another tool, opens them itself, and a brief says so.

## 1. Where code goes

A feature is written once, in a library crate. The editor and `amb` are thin: they pass arguments in and show what comes out.

| Part | Goes in | Holds | Never holds |
|---|---|---|---|
| Pixel maths, a pipeline stage | `amb-engine` | pure functions on linear pixels | files, printing, AI models |
| Folders, the catalogue, sidecars, search | `amb-library` | walking, reading and writing photos' info | rendering in bulk, the GPU |
| An operation that renders photos | `amb-ops` | `Options` in, a `Report` out, a `progress` callback | printing, Tauri, argument parsing |
| A change to a photo's edit | `amb-protocol` | a `Command`: one undo step | anything a front end decides |
| An AI model | `amb-ai`, reached through a hook the engine offers; every load and run calls `amb_presets::ai_free::check()` first | loading, tiling, running | pipeline maths, a path round AI-free mode |
| A `amb` command | `crates/amb-cli/src/<area>.rs` | flags to `Options`, the call, text or `--json` out | thresholds, algorithms, file formats |
| An editor command | `crates/amb-gui/src/commands/<area>.rs` | arguments, the call, progress events, the report back | the same |
| What the user sees | `crates/amb-gui/ui/<part>/<feature>.js` | one feature's state, drawing and wiring | ranges, labels and defaults of settings (they come from the registry) |

If the editor can do something `amb` can't (or the other way round), the logic is in the wrong crate. **(review)**

**The example to copy** is Clean up: `crates/amb-ops/src/cleanup.rs` (the logic, its thresholds as named constants, its tests), `crates/amb-cli/src/cleanup.rs` (`amb cleanup`), `library_cleanup` in `crates/amb-gui/src/commands/batch.rs` (glue and the `cleanup-progress` event), `crates/amb-gui/ui/library/cleanup.js` (the dialog), a step in `crates/amb-gui/tests/ui/organise.js`.

## 2. The lists a feature is added to

Most bugs in a new feature are a list someone forgot. These are all of them. Where a test holds a list, forgetting fails the build; add a test for any list that bites twice.

| List | Where | Held by |
|---|---|---|
| Editor commands | `handler` in `crates/amb-gui/src/commands/mod.rs` | test: every `#[tauri::command]` is listed, and the UI calls only listed ones |
| The wire call | the part's wire function (`wireLibrary`, …) or `init` in `crates/amb-gui/ui/core/app.js` | test: every `wire…` function is called |
| The script tag | `crates/amb-gui/ui/index.html` | test: every script is loaded once |
| Key action (search, shortcuts, the menu bar) | `KEY_ACTIONS` in `crates/amb-gui/ui/core/keys.js`, `MENU_BAR` in `menu.js` | test (menu ids) |
| `amb` command | the `match` in `crates/amb-cli/src/main.rs`, `USAGE` in `usage.rs`, `docs/man/amb.1` | test: help, dispatch, man page and FEATURES.md agree |
| Develop setting | `crates/amb-presets/data/tags.json` and what [recipes.md](recipes.md) lists | tests (schema, generated references) |
| Built-in plugin | `BUILTIN` and `native.rs` in `amb-plugin`, the workspace members, the UI's `TRIP_PLUGINS` and `PLUGINS_ELSEWHERE` | test for native against wasm; the UI lists by review |
| AI task and model | `TASKS` and `data/models.json` in `amb-ai` | test |
| AI model path, AI setting, AI mask/spot kind | `ai_free::check()`, the `ai` flags in `tags.json`, `GATED_HOOKS` ([design/ai-free.md](design/ai-free.md)) | test (code_health `every_model_path_passes_ai_free_mode`, amb-ops `tests/ai_free.rs`) |
| AI hook into the engine | `crates/amb-ai/src/hooks.rs`, called by both programs; each hook acts as absent in AI-free mode and is in `GATED_HOOKS` | one function, so they can't differ; test |
| Guide for AI agents | `GUIDES` in `crates/amb-protocol/src/guides.rs` | test |
| Docs | section 8 below | test for the map and links; the rows by review |

## 3. Size and shape

- A source file has at most 800 lines (Rust, not counting its `#[cfg(test)]` parts) or 700 (UI script). **(test: `crates/amb-cli/tests/code_size.rs`)** A file about to pass it is split along its sections in the same commit (section 11 says how); the limit is not raised.
- A split module becomes a folder with one file per concern; `mod.rs` re-exports, so public paths don't change.
- A function has at most 150 lines, except tables, dispatch and ported algorithms. **(test: `crates/amb-cli/tests/code_size.rs`; the exceptions are `GROWING_FUNCTIONS`, and the older long ones `LONG_FUNCTIONS`, each held to its length; `python3 tools/code-metrics.py` lists the longest)** One that would grow is split into helpers first.
- New code goes in the file that owns its concern. If none does, make a file. Don't grow `main.rs`, `app.js`, `index.html`'s scripts or a file near its limit.
- A helper needed by a second file moves to the shared place (`crates/amb-engine/src/math.rs`, `crates/amb-gui/ui/core/core.js`, or the crate that owns the data) in that commit. It is never copied. **(review)**

## 4. Rust

In [.claude/rules/rust.md](../.claude/rules/rust.md): errors, messages, locks, arguments, visibility, dependencies.

## 5. The UI

In [.claude/rules/ui.md](../.claude/rules/ui.md): one file per feature, the shared helpers and parts, words, deletes, markup, CSS.

## 6. Data, not code

A list that will grow is a data file that code reads, not a `match` or an `if` chain: settings (`tags.json`), their texts (`descriptions.json`), AI models (`models.json`), AI apps (`ai-apps.json`), layouts, themes and presets (the hub), tips and the features list (`FEATURES.md`). A new entry should need no new code. No maker, camera or product gets its own branch in the code when a table row will do.

## 7. Tests

- A new module has tests in the same file. A new `amb` command has a test that runs the built binary (`crates/amb-cli/tests/`). **(review)**
- A UI feature or fix gets a step in `crates/amb-gui/tests/ui/`. A new feature gets its own script there rather than a longer `smoke.js`.
- A rule worth keeping gets a guard: a test that reads the source or the docs and fails when the rule is broken. Counts that "may only fall" are in `crates/amb-gui/src/checks.rs` and `crates/amb-cli/tests/code_health.rs`; lower them in the commit that removes some.
- "Done" means the commands the request names were run, as written ([recipes.md](recipes.md)).

## 8. Docs with the change

| The change | Also update |
|---|---|
| A feature people use | a row in `docs/FEATURES.md`; one line in `docs/WHATS-NEXT.md` "Recently done" (in a run of several tasks the lead writes it: [branches.md](branches.md), rule 4); delete its row from `docs/ROADMAP.md` |
| What exists in the code changed | `docs/ARCHITECTURE.md` |
| A gap closed or found | `docs/GAPS.md` |
| `amb`'s help text | `amb man > docs/man/amb.1` |
| A setting's range, default or text | the two generated references ([AGENTS.md](../AGENTS.md)) |
| A new doc | a row in [docs/README.md](README.md) **(test)** |

One home per fact ([docs/README.md](README.md)). Plain, short sentences. No model names in code or commits.

## 9. Words

- **Setting:** one named value of an edit (`Exposure2012`, `amb:LUTAmount`). **Registry:** the table that defines them (`crates/amb-presets/data/tags.json`).
- **Command:** an `amb_protocol::Command`, one undo step. An editor command (a Tauri command) is something else: say "editor command".
- **Sidecar:** the `.xmp` beside a photo, holding its edit and its info (rating, flag, place).
- **Operation:** a function in `amb-ops` that renders photos and reports.
- **Stage:** one step of the develop pipeline. **Hook:** a function a program installs into the engine.
- **Tab, mode, view, tool, dialog:** [design/tabs.md](design/tabs.md).

## 10. Before you say it's done

1. Is the logic in a library crate, with the editor and `amb` as glue?
2. Is every list in section 2 updated?
3. Did any file pass its size, or any "may only fall" count rise?
4. Are there tests where section 7 asks for them, and did the request's own commands run?
5. Are the docs in section 8 updated, each fact in one place?
6. Does it keep section 12: files written atomically, read errors returned, a bulk job carrying on, sizes and names from outside checked, no long work under the photo's lock?
7. Could the diff be smaller? One pass over it, once. Take out checks for what can't happen or already fails clearly further on, a helper used once, an option nobody asked for, a test that repeats another. Often there is nothing to take out.
8. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## 11. Splitting a file

In [splitting.md](splitting.md): how a file that passed its size is cut up without changing what the app does.

## 12. Safety

In [.claude/rules/rust.md](../.claude/rules/rust.md): what keeps people's photos, edits and settings safe. Atomic writes, read errors, bulk jobs, caps, names from outside, one way to read an edit.
