# Audit 2026-11-30: library, protocol, editor (Rust), plugin host

A dated snapshot: it stays as written. Open findings are rows in [GAPS.md](../GAPS.md) §16; fix those rows, not this file.

Read-only audit with the ponytail-audit method: two slices, each one medium-tier session, then the lead checked the must-fix findings against the code. Nothing was built or run. Load assumed: one person on a desktop, a library of 100k+ photos, the editor, `amb` and AI agents (MCP) on the same folder at once; editor-command arguments, hub content and plugins are untrusted.

- **Slice A:** `crates/amb-library`, `crates/amb-protocol` (~21k lines).
- **Slice B:** `crates/amb-gui/src` (Rust), `crates/amb-plugin`, `crates/amb-plugin-sdk` (~15k lines).
- **Lead check:** A1, A2, B1, B2, B5 confirmed by reading. B3 holds, but its cause is not the one the slice gave (see B3). B4 not run.
- **Cost:** about 455k tokens over 9 minutes.

## Must fix

**A1. A sidecar that can't be read gets overwritten.** `crates/amb-presets/src/linked.rs:44-49` reads with `read_to_string(..).ok()`, so invalid UTF-8, a permission error or a network-drive error counts as "no sidecar". `write_info` (`crates/amb-library/src/info.rs:21-28`) then builds a fresh sidecar and `write_atomic` replaces the real one: the photo's edit, history and snapshots are gone. `change_info` (`info.rs:154`) and the keyword batch (`keywords/mod.rs:217`) do the same. Fix: if the sidecar exists, is not empty, and can't be read, return an error and write nothing (as `DevelopState::save_merged` in `crates/amb-protocol/src/state/files.rs:206` already does). Test with a sidecar holding 0xFF bytes.

**A2. A brush stroke with big coordinates hangs the process.** `dabs_along` (`crates/amb-protocol/src/masks/mod.rs:202-226`, also used by `spots.rs:159`) fills the inner `for i in 1..n` loop before it checks `MAX_DABS`. `check_stroke` (`masks/mod.rs:237`) only checks that numbers are finite. An agent sending `[[0,0],[1e9,1e9]]` runs the editor or `amb mcp` out of memory. Fix: check `MAX_DABS` inside the inner loop; reject points outside 0..1 (small margin) in `check_stroke` and `spots.rs:149`. Test with that stroke.

**B1. A crash can wipe the settings.** `crates/amb-gui/src/config.rs:195-206` writes `settings.json` with `let _ = std::fs::write`. A cut-off file parses as defaults on the next start, and the next change saves those defaults: presets, shortcuts and plugin approvals are lost without a word. Fix: write atomically and show the error; a file that exists but doesn't parse is renamed to `settings.json.bad` and the user told. Test with a truncated file.

**B2. One panic stops every save until restart.** 89 `.lock()?` sites in `crates/amb-gui/src` (e.g. `commands/preview.rs:40`, `export.rs:293`, `photo.rs:184`) break [codestyle.md](../codestyle.md) §4. A panic in the engine while the photo's session is locked poisons it; after that every photo command fails. `export.rs:~284` hides a poisoned lock with `.ok()` and drops the photo's tags. Fix: `AppState` helpers that lock with `unwrap_or_else(|e| e.into_inner())`, used at all sites. Test that poisons the mutex, then calls a command.

**B3. The window freezes while long work holds the photo's lock.** 152 editor commands are sync, and Tauri 2 runs a sync command on the UI thread. The long holders are already async: `export` (`commands/export.rs:273`), `match_look` (`presets.rs:74`), `auto_settings`, `watermark_preview`. But they hold `state.session` while they render. A sync command that takes the same lock (`execute` in `photo.rs:184`, `caption_preview`, the `tools.rs` commands) then waits on the UI thread. Fix: `#[tauri::command(async)]` on the sync commands that take the session lock. Not confirmed by running.

**B4. A plugin can ask for a huge table and kill the editor.** `crates/amb-plugin/src/lib.rs:424-431` caps memory but not tables, so `(table 4000000000 funcref)` should make wasmi allocate tens of GB. A plugin with no permissions runs without a prompt (`commands/plugins.rs:89`). Fix: `.table_elements(10_000).tables(1).memories(1)` on the limits builder; a test beside `memory_is_capped`. Not run.

**B5. Running a plugin can edit the wrong photo.** `run_plugin` (`crates/amb-gui/src/commands/plugins.rs:94-116`) locks the session, drops it, runs the wasm, locks again and applies the commands without checking the open photo is the same. Open another photo during the run and the commands land on it. Fix: keep the path from the first lock and refuse if it changed, as `with_photo` in `commands/assistant.rs` does. Test.

## Should fix

**A3. Two writers on one sidecar lose each other's changes.** Read, merge, write with no lock and no check before the rename (`crates/amb-protocol/src/sidecar/write.rs:569-584`, `edit.rs:50-73`, `amb-library/src/info.rs:21`). The temp name `.<name>.amb-tmp-<pid>` is shared by threads of one process. Fix: a short advisory lock (`std::fs::File::lock` on a `.lock` beside the sidecar), or re-stat before the rename and merge again once; a thread id in the temp name.

**A4. Files are deleted before their copy is on disk.** No `sync_all` anywhere: import Move (`crates/amb-library/src/import/run.rs:48-62`, `:136`) deletes the card's original right after copying; a cross-drive move (`files.rs:200-204`) the same; sidecars are renamed unsynced. Fix: `File::sync_all()` before the rename, and before the original is removed.

**A5. Seven more writers are not safe.** `collections.rs:155`, `smart.rs:362`, `roots.rs:50`, `lightroom.rs:66` use a fixed temp name `<file>.json.tmp`; `styles.rs:68`, `keywords/mod.rs:368`, `flat_fields.rs:32` call `std::fs::write` (all `crates/amb-library/src/`). `Synonyms::load` (`keywords/mod.rs:355`) turns bad JSON into "no synonyms", so the next save wipes the list. Fix: one `atomic_write(path, bytes)` (unique temp name, sync, rename) used everywhere, `sidecar::write_atomic` included; `Synonyms::load` returns an error on bad JSON.

**A6. Rerunning a cut-off import never copies the missing sidecar.** `import/plan.rs:105-115` marks a photo imported when its raw matches, so a sidecar that failed to copy (disk full) is never copied; a failed copy leaves its `.amb-import` temp file (`run.rs:48`). Fix: skip only when every file of the photo matches; remove the temp file on failure.

**A7. Collection add and remove are O(n²).** `collections.rs:182-186`, `:194` call `contains` per photo: adding 50,000 to a collection of 50,000 freezes for minutes. Fix: a `HashSet` built once.

**A8. Opening one folder parses the whole catalogue.** `Catalog::all()` (`catalog/mod.rs:445`) is called from `crates/amb-gui/src/library.rs:85`, `:149`, `smart.rs:253`, `keywords/mod.rs:202`, `catalog/search.rs:112`. Fix: `Catalog::entries_in(folder, subfolders)` from the SQL `paths_under` already has; query per folder in `smart::from_catalog`.

**A9. Deleting a snapshot can't be undone.** `crates/amb-protocol/src/state/snapshots.rs:56-59` adds no history step, against the protocol's promise that every edit is undoable. Fix: record snapshot changes as history entries.

**A10. Trash stops half-way and follows symlinks.** `files.rs:242-244` returns at the first error with part of a photo trashed; `linux_trash` (`:254`) canonicalizes, so a symlinked NAS original is trashed, not the link. `move_file` leaves the file in both places when removing the source fails. Fix: `symlink_metadata`, trash the link; collect per-file errors as `apply` does with `Done`.

**A11. A keyword rename stops at the first bad sidecar.** `keywords/mod.rs:217-232` returns `Err` after changing part of the library, with no list of what changed; `collections::relink` (`collections.rs:226-244`) ignores write errors. Fix: carry on, collect errors in the report.

**A12. No tests on the data-loss paths.** None for `files::apply`'s rollback, `write_info` with an unreadable sidecar, `write_atomic` failing, or two writers.

**B6. An update deletes the old copy before the new one is in place.** `crates/amb-gui/src/hub/kinds.rs:471-473` (interfaces) and `plugins.rs:254-263` (plugins) run `remove_dir_all` then rename or copy. Fix: move the old one aside, swap, delete it only on success.

**B7. Thumbnail cache files are written in place.** `crates/amb-gui/src/folder.rs:321`, `:359`; the grid and the background fill can write the same key at once, and a cut-off file counts as cached for good. Fix: temp + rename (a bytes variant of `write_atomic`).

**B8. Hub Browse blocks rayon's pool with network waits.** `crates/amb-gui/src/hub/mod.rs:405` fetches up to 500 items in `into_par_iter()`, so previews and exports stall on a slow hub. Fix: a small dedicated pool and a checksum-keyed cache, as `preset_library` has.

**B9. The page can move or trash any file.** `files_apply` and `files_trash` (`crates/amb-gui/src/commands/files.rs:35-58`) take any paths. Fix: require photo, sidecar or companion extensions in `amb_library::files::apply`. Adds weight to the known gap on custom interfaces' reach.

**B10. Plugin id becomes a path unchecked.** `open_plugins_folder`, `plugin_share_plan`, `share_plugin` (`crates/amb-gui/src/commands/plugins.rs:~294-330`) `join(id)` from the page; `share_plugin` with `../shoot` could upload any folder holding a `plugin.json`. Fix: the id check `amb_plugin::find` uses, as one shared helper.

## Nice to have

- **A13.** The weekly catalogue backup runs inside `Catalog::open` (`safety/backup.rs:169-183`) and its error is dropped.
- **B11.** `save_config` (`config.rs:179-206`) writes the file while holding locks; `config_path` could be a `OnceLock`.
- **B12.** Fixed names in `/tmp`: `commands/connect.rs:167` (a script it then runs), `hub/kinds.rs:516`, `commands/watermarks.rs:61`.
- **B13.** `hub_install_collage`, `_sizes`, `_border` are near-copies (`commands/hub.rs:~100-240`).
- Smaller, left out: stack ids in milliseconds (`info.rs:166`); `lrcat::apply` check-then-rename (`lrcat.rs:581`); no cleanup of leftover `.amb-tmp-*`; checksum rows not moved on rename; a percent-decode for non-UTF-8 paths; the agent port's 5 s read timeout.

## Checked and fine

The `ambui://` scheme, hub path and checksum checks, preset delete, look and collection names as paths, the agent-control token, the plugin sandbox's imports, fuel, memory and output caps, and the AI-free gates in `amb-ai`.

## Rules proposed for codestyle.md

Each with a guard (a count that may only fall). Owner to approve.

1. **Atomic writes** (seen in both slices): an app-owned file is written only through one `atomic_write` (unique temp name, `sync_all`, rename, error shown). Guard: count of `fs::write(` in production code.
2. **A read error is not "no file":** only `NotFound` means absent. Guard: count of `read_to_string(..).ok()`.
3. **Locks:** no `.lock()?` or `.lock().ok()` on shared state; §4's `into_inner` helpers. Guard: their count in `crates/amb-gui/src`.
4. **A sync editor command takes no session lock.** Guard: count of sync commands whose body locks `session`.
5. **A name from the page passes one `valid_id()` before `dir.join`.**
6. **No `Catalog::all()` outside `catalog/`.**

## Not read

Slice A: most of `lrcat.rs`, `insights/advice.rs`, `places.rs`, `gpx.rs`, `watermarks.rs`, `lensdb.rs`, `contact.rs`, `duplicates.rs`, `import/eject.rs`, `import/template.rs`, the macOS and Windows trash code, and in `amb-protocol` `convert.rs`, `schema.rs`, `masks/fields.rs`, `state/plan.rs`, `sidecar/write/names.rs`.

Slice B: `session/*`, `collages.rs`, `sizes.rs`, `borders.rs`, `schema.rs`, `lang.rs`, `monitor.rs`, `slideshow.rs`, `keys.rs`, most of `commands/{catalog,batch,library,select,tools,styles,places,keywords}.rs`, the built-in plugins' pixel code.

Not audited at all: `amb-ops`, `amb-export`, `amb-cli`, `amb-ai`, `amb-presets`, `plugins/`, `tools/`, the UI scripts, the engine, GPU, lens and colour crates.
