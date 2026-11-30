# Audit findings to fix

Every open finding from the audits, one row each. The report a row names has the case, the fix and the test to add. To fix one: take the row, set its Status to `in progress` with your branch, fix it with a test that fails on the old code (AGENTS.md), then set it to `fixed <commit>`. A row that turns out wrong becomes `not a bug: <why>`. Fixed rows stay until the next audit round, then go.

Groups: **Must** (bug, security, data loss, breaks at the expected load), **Should** (risky code without a test, real slowness, duplication, code that should not exist), **Nice**.

Report key: **R1** = [2026-11-30-library-protocol-gui.md](2026-11-30-library-protocol-gui.md).

| ID | Group | Status | Finding | Where | Report |
|---|---|---|---|---|---|
| A1 | Must | open | A sidecar that can't be read (bad UTF-8, a permission error) counts as absent, and `write_info` writes a fresh one over it: the photo's edit is lost | `crates/amb-presets/src/linked.rs:44`, `crates/amb-library/src/info.rs:21` | R1 |
| A2 | Must | open | A brush stroke with huge coordinates fills `dabs_along`'s inner loop before the `MAX_DABS` check; one agent call hangs the editor or `amb mcp` | `crates/amb-protocol/src/masks/mod.rs:202` | R1 |
| B1 | Must | open | `settings.json` is written with `let _ = std::fs::write`; a cut-off file reads as defaults, and the next save keeps them | `crates/amb-gui/src/config.rs:195` | R1 |
| B2 | Must | open | 89 `.lock()?` in the editor, against codestyle §4: after one panic no photo command works until restart | `crates/amb-gui/src/commands/preview.rs:40` and others | R1 |
| B3 | Must | open | Sync editor commands wait on the UI thread for the session lock that export and Match look hold: the window freezes (not run) | `crates/amb-gui/src/commands/photo.rs:184` | R1 |
| B4 | Must | open | wasm tables are not capped in the plugin sandbox: a plugin can abort the editor (not run) | `crates/amb-plugin/src/lib.rs:424` | R1 |
| B5 | Must | open | `run_plugin` doesn't check the open photo is the same after the run: its changes can land on another photo | `crates/amb-gui/src/commands/plugins.rs:94` | R1 |
| A3 | Should | open | Two writers on one sidecar (editor, `amb`, agent) lose each other's changes; threads share one temp name | `crates/amb-protocol/src/sidecar/write.rs:569` | R1 |
| A4 | Should | open | No `sync_all`: import Move deletes the card's original before its copy is on disk | `crates/amb-library/src/import/run.rs:48` | R1 |
| A5 | Should | open | Seven library writers use a fixed temp name or plain `std::fs::write`; `Synonyms::load` turns bad JSON into an empty list | `crates/amb-library/src/collections.rs:155` and others | R1 |
| A6 | Should | open | Rerunning a cut-off import never copies the sidecar that failed | `crates/amb-library/src/import/plan.rs:105` | R1 |
| A7 | Should | open | Collection add and remove are O(n²) | `crates/amb-library/src/collections.rs:182` | R1 |
| A8 | Should | open | Opening one folder parses the whole catalogue (`Catalog::all()`) | `crates/amb-gui/src/library.rs:85` | R1 |
| A9 | Should | open | Deleting a snapshot adds no undo step | `crates/amb-protocol/src/state/snapshots.rs:56` | R1 |
| A10 | Should | open | Trash stops half-way on an error, and trashes a symlink's target instead of the link | `crates/amb-library/src/files.rs:242` | R1 |
| A11 | Should | open | A keyword rename stops at the first bad sidecar with no list of what changed; `relink` ignores write errors | `crates/amb-library/src/keywords/mod.rs:217` | R1 |
| A12 | Should | open | No tests on the data-loss paths (`files::apply` rollback, unreadable sidecar, failed `write_atomic`, two writers) | `crates/amb-library/src/files.rs:177` | R1 |
| B6 | Should | open | Hub update of an interface or plugin deletes the old copy before the new one is in place | `crates/amb-gui/src/hub/kinds.rs:471`, `crates/amb-gui/src/plugins.rs:254` | R1 |
| B7 | Should | open | Thumbnail cache files are written in place; a cut-off one stays broken | `crates/amb-gui/src/folder.rs:321` | R1 |
| B8 | Should | open | Hub Browse fetches over the network on rayon's pool, stalling previews | `crates/amb-gui/src/hub/mod.rs:405` | R1 |
| B9 | Should | open | `files_apply` and `files_trash` move or trash any path the page sends | `crates/amb-gui/src/commands/files.rs:35` | R1 |
| B10 | Should | open | Plugin id joined to a path unchecked in `open_plugins_folder`, `plugin_share_plan`, `share_plugin` | `crates/amb-gui/src/commands/plugins.rs:294` | R1 |
| A13 | Nice | open | The weekly catalogue backup runs inside `Catalog::open`, and its error is dropped | `crates/amb-library/src/safety/backup.rs:169` | R1 |
| B11 | Nice | open | `save_config` writes the file while holding locks; `config_path` could be a `OnceLock` | `crates/amb-gui/src/config.rs:179` | R1 |
| B12 | Nice | open | Fixed file names in `/tmp`, one a script that is then run | `crates/amb-gui/src/commands/connect.rs:167` | R1 |
| B13 | Nice | open | Three near-copy hub install commands | `crates/amb-gui/src/commands/hub.rs:100` | R1 |

## Codestyle rules proposed

For the owner. Each lands with its guard (a count that may only fall).

| Rule | Seen in | Guard |
|---|---|---|
| An app-owned file is written only through one `atomic_write` (unique temp name, `sync_all`, rename, error shown) | R1, both slices | count of `fs::write(` in production code |
| A read error is not "no file": only `NotFound` means absent | R1 slice A | count of `read_to_string(..).ok()` |
| No `.lock()?` or `.lock().ok()` on shared state: §4's `into_inner` helpers | R1 slice B | their count in `crates/amb-gui/src` |
| A sync editor command takes no session lock | R1 slice B | count of sync commands whose body locks `session` |
| A name from the page passes one `valid_id()` before `dir.join` | R1 slice B | count of `.join(id)` / `.join(name)` on command arguments |
| No `Catalog::all()` outside `catalog/` | R1 slice A | its count |
