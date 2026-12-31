# Splitting a file

When a file passes its size ([codestyle.md](codestyle.md) §3), split it in its own commit, and change nothing the app does.

- **Move, don't rewrite.** Cut and paste whole items unchanged, with their doc comments, attributes and the comment lines above them. The only edits: `mod` and `use` lines; visibility (`pub(super)` or `pub(crate)` where the compiler asks, never plain `pub` unless the item already was); `include_str!` and `include_bytes!` paths; the Tauri handler list; `<script>` tags in `index.html`.
- **Names stay:** public items, Tauri commands, setting names, localStorage keys, CSS classes, element ids, event names and file formats. Sidecars, saved settings, plugins, hub items and tests depend on them.
- **Fix what names the moved code:** `grep -rn "old/path.rs" docs AGENTS.md README.md crates tools` and correct each mention (`docs/recipes.md` is checked by a test). Take a split file off `OVER_BUDGET` in `crates/amb-cli/tests/code_size.rs`; the test says when.
- **Tests unchanged in count:** compare `cargo test -p CRATE`'s "N passed" before and after.

## Rust

**A file into a folder:**
- `git mv src/foo.rs src/foo/mod.rs` first, so git keeps its history.
- Then cut each part into `src/foo/<part>.rs`, and add `mod <part>;` near the top of `mod.rs`.
- Paths from outside stay the same: in `mod.rs`, `pub use <part>::{Name, …};` for each item other files use. Add the re-export where the compiler says an item isn't found; don't change the callers.
- A new file starts with `// SPDX-License-Identifier: GPL-3.0-or-later`, then a `//!` line or two saying what it holds, then `use super::*;` (and any `use` lines the compiler asks for).

**Methods of one type can live in several files.**
- Each file gets its own `impl Type { … }` block.
- Child modules see their parent's private fields and functions, so nothing needs to become public for that.
- A private helper used by two of the new files moves to `mod.rs` as `pub(super)`.

**Tests:**
- A `#[cfg(test)] mod tests { … }` block moves to `foo/tests.rs`, without the `mod tests {` wrapper.
- In `mod.rs`, write `#[cfg(test)] mod tests;`. In `tests.rs`, `use super::*;` still works.

**Data files:** `include_str!("../data/x.json")` in `src/foo.rs` becomes `include_str!("../../data/x.json")` in `src/foo/mod.rs`.

## UI

The editor's scripts are plain `<script>` files sharing one global scope, loaded in the order of `index.html`.

- **Where a new file loads:** add its `<script src="…">` tag right after the file it came from. Two exceptions:
  - `core.js` loads first;
  - `app.js` stays last, because its last line starts the app, so files split out of `app.js` load just before it.
- **What runs while loading:** code outside functions (a top-level `const x = …` or a call) runs when its file loads. It may only use names from files loaded before it.
  - When you move a section, check its top-level lines.
  - If one uses a name from a file that loads later, or if the file it came from uses one of the section's names in its own top-level lines, keep that line where it was.
- **Each top-level name is declared once** across all files; a test checks.
- A new file starts as [.claude/rules/ui.md](../.claude/rules/ui.md) says.
- Cut whole sections, from one `// ---------------------------------------------------------------- name` line to the next, with the marker line.
