---
paths:
  - "**/*.rs"
---

# Rust

Sections 4 and 12 of [docs/codestyle.md](../../docs/codestyle.md), which holds what every change needs.

## 4. Rust

- **Errors:** return the crate's `Error`. No `unwrap()`. `expect("why this can't fail")` only for something the code itself guarantees, never for what a file, a user, a client or the network sent. **(test: the count of bare `unwrap()` outside tests may only fall)**
- **Messages** are for the person at the screen: what happened and what to do, in plain words ("AI Denoise works on raws, not on JPEG, TIFF or other rendered images").
- **Locks:** a lock that a panic elsewhere may have poisoned is taken with `unwrap_or_else(|e| e.into_inner())`; in the editor that is `locked(&mutex)` and `AppState::session()` (`state.rs`). Editor state goes through `AppState`'s methods (`prefs`, `change_prefs`); never hold two of its locks at once. **(test: the count of `.lock()?` and `.lock().ok()` may only fall)**
- **Many arguments** become an `Options` struct with `Default`. `#[allow(...)]` needs a reason in a comment. **(test: the count of `#[allow]` may only fall)**
- **Long work** takes `progress: &dyn Fn(usize, usize)` (done, total) and returns a `Report` that derives `Serialize`, so `--json` and the editor show the same thing. Progress from Rust is `throttled` (`crates/amb-gui/src/progress.rs`) in the editor and `line` (`crates/amb-cli/src/progress.rs`) in `amb`.
- **Visibility:** `pub(crate)` unless another crate uses it.
- **Numbers with meaning** are named constants at the top of the file, with their unit and where the value comes from.
- **Every file** starts with the SPDX line and a `//!` header saying what it holds and why. Comments say why, not what.
- **Dependencies:** ask the owner before adding one. Shared ones are declared once, in the workspace.
- **The engine depends on nothing above it.** What it needs from above (AI models, plugins) it gets through a hook that the programs install.

## 12. Safety

The rest of the code style keeps the code lean; this section keeps people's photos, edits and settings safe. Most of what the audits found ([docs/audits/to-fix.md](../../docs/audits/to-fix.md)) breaks one of these rules. Each guard is a count that may only fall, in `crates/amb-cli/tests/code_health.rs`: old code is fixed over time, new code adds none.

- **A file the app owns is written atomically:** to a temp file with a unique name beside it, synced, then renamed over the old one; never with `std::fs::write` or straight into the final name. That holds for sidecars, settings, collections, presets, looks, caches and exports alike, and a failed write reaches the person. The helper is `amb_presets::files::write_atomic` (and `files::read_existing` for the read). **(test: the count of `fs::write(` may only fall)**
- **A read error is not "no file":** when the app reads a file it may write back, only `ErrorKind::NotFound` means there is none. Any other error (bad bytes, no permission, a network drive gone) is returned, never turned into an empty or default value that the next save writes over the real file. **(test: the count of `read_to_string(…)` followed by `.ok()` may only fall)**
- **A job over many photos carries on:** each photo's error goes into the `Report`, and the loop goes on to the next photo; no `?` on a per-photo step inside the loop. The report says which photos changed and which failed. **(test: the count of `?` inside loops over `paths` or `photos` may only fall)**
- **A size from outside has a cap:** a size, count, length or nesting depth that comes from a file, the hub, the page, a plugin or an agent is checked against a named `MAX_…` constant before anything is allocated or looped over. A picture's area is capped, not only its sides. **(review; each cap gets a test with a value past it)** A file named by a sidecar, preset or agent is read with `amb_presets::files::read_limited`.
- **A name or path from outside is checked once:** a name or path from the page, an agent, an index or the network passes one check (a plain id, or a path that stays inside its folder) before it is joined, read, written, opened or deleted. **(test: the count of `.join(id)` and `.join(name)` in the editor and `amb` may only fall)**
- **A photo's edit is read one way:** through `amb_library::edit` (`load`, `run`, `query`): the sidecar when there is one, else the edit a DNG or a rendered image keeps inside its own file, else a new edit. Code that loads or changes an edit by the sidecar's path alone starts from nothing on such a photo, and the sidecar it writes then hides the photo's own edit. Code that writes a sidecar's text itself (splitting a scan into frames) starts from `amb_library::info::read_for_write`: the same text, and an error for a sidecar that can't be read. **(test: the count of `load_or_new(` and `amb_protocol::edit::run…` outside `amb-protocol` and `amb_library::edit` is zero)**
- **A photo's info is changed one way:** through `amb_library::info` (`update_info`, `change_info`, or `read_to_change` then `write_info`). The first sidecar of a photo that keeps an edit inside its own file starts from that packet, so the edit stays, and the change is made to the rating and keywords inside. `read_info` is the sidecar only, for showing: info built from it and written back drops what is inside. **(review)**
- **No long work under the photo's lock:** a command that runs for more than a moment doesn't hold `state.session` while it works, and a sync editor command doesn't take it at all, because Tauri runs those on the UI thread. **(test: the count of sync editor commands that use `session` may only fall)**
