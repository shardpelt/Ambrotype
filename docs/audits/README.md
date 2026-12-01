# Code audits

Read-only reviews of the code for bugs, security holes, data loss, what breaks at real load, risky code without tests, slow paths, and code to delete. The aim is full coverage: every source file read in full by an audit at least once. This folder is the state between chats; a new session (or a new agent) starts here.

| File | Holds |
|---|---|
| this file | how an audit runs, the brief a slice gets, and the plan |
| [coverage.md](coverage.md) | every source file, its slice, and whether an audit has read it |
| [to-fix.md](to-fix.md) | every finding, one row each: Open, To review, Done |
| `<date>-<slice>.md` | one slice's report, as it came back (dated, never edited after) |
| `<date>-review-<n>.md` | one review round's report ("How a fix is reviewed") |

## How an audit runs

The method is the ponytail-audit skill's: order of importance correct, safe, holds under load, tested, fast, lean; every finding has a `path:line` and a concrete case ("this input leads to this wrong result"); no style taste.

1. **Slices** are explicit file lists of about 8k lines (the plan below), so each file can be read in full. One medium-tier session per slice, at most three at once.
2. **The lead** (the session running the audit) writes each slice's brief from the template below, starts the slices in the background, and waits.
3. **Each slice** writes only its own report file, `docs/audits/<date>-<slice>.md`. It changes no code, runs no cargo, and makes no commits.
4. **The lead then:** checks every must-fix finding against the code; adds each finding as a row in [to-fix.md](to-fix.md); marks the slice's files in [coverage.md](coverage.md) as read (from the report's "Read in full" list), and lists the rest in the plan as left over; collects proposed codestyle rules for the owner; commits.
5. **Load assumed** for every slice: one person on a desktop, a library of 100k+ photos, the editor, `amb` and AI agents (MCP) on the same folder at once. Editor-command arguments, hub content, plugins and files from outside (raws, XMP, catalogues, presets) are untrusted.

A codestyle rule proposed by an audit goes to the owner. It lands together with its guard (a test, usually a count that may only fall), never as prose alone.

## The brief a slice gets

```
Read-only code audit, slice <ID>: <name>. Repo /home/user/Ambrotype.
Change no code. No cargo, no git. Write exactly one file: docs/audits/<date>-<ID>.md.
Read first: the ponytail-audit SKILL.md (method, rules, output format); docs/audits/README.md
(this method and the load to assume); docs/codestyle.md; docs/GAPS.md and docs/audits/to-fix.md
(don't re-report what is listed, unless worse than written).
Files (read every one in full; others only to follow a call): <list>.
Focus first: <the risks that matter most in this slice>.
The report: the SKILL.md format, at most 20 findings, each with path:line and a concrete case;
then "Codestyle candidates" (a problem seen in 2+ places: the rule in one sentence, where seen,
how a grep-based guard test would catch it); then "Read in full" (every file, one per line);
then "Not read" (files of the slice not read in full, and why).
Final message: the report's path and its must-fix titles, in at most 10 lines.
```

## How a fix is reviewed

A fixer's own tests passing is not enough: in this run, scanner Z1 read three fixes cold and found holes in all three (F3b, F13a, F13b). So every fixed row goes to **To review** in [to-fix.md](to-fix.md), and a different chat reviews it. The owner starts one with: **"Review the fixes waiting in docs/audits/to-fix.md."**

The reviewer:

1. Didn't write the fix, and works from the docs and the code only: not the fixer's chat or reasoning. Where it can, it uses a different model than the fixer.
2. Writes its criteria down first, before it opens the diff: for each row, what the finding's case is and what "fixed" must mean. So the bar can't bend to fit the work.
3. Then tries to break the fix:
   - **Does it solve the finding?** Run the report's case, or write a test for it. Look for the same bug in the other callers and sibling paths.
   - **Did it add a problem?** Read the code around the change: new panics, a cap that is too small for real photos, behaviour that changed for other callers, a guard count that rose.
   - **Is the test real?** It fails on the old code (check out the parent commit and run it).
4. Changes no code except a failing test it adds to prove a hole; it commits nothing but its report and to-fix.md.
5. Writes `docs/audits/<date>-review-<n>.md`: per row, passed or failed, with the case. Then moves each row as [to-fix.md](to-fix.md) says: passed to Done, failed back to Open (round noted), new problems as new Open rows. A row reopened twice goes to the owner.
6. Groups rows by card, at most about 10 rows or 2k changed lines per chat, so it reads each in full.

## Auditing recent changes

Once the whole code has been read (the plan below), audits look only at what changed. The owner starts one with: **"Audit the changes since <date or commit>, following docs/audits/README.md."** The lead then:

1. Lists the changed source files: `git diff --stat <since>..main -- crates plugins tools`.
2. Cuts them into slices of about 8k lines (whole files, not only the diff, since a bug often sits next to the change) and adds them to the plan as `C<date>-<n>`.
3. Runs the slices with the brief above, and files the results as in "How an audit runs".
4. Also checks the Done rows whose files changed: does each fix still hold?

A scheduled task may start it monthly.

## Security pass

Before a merge into `main`, run the `security-review` skill on the branch, and file what it finds here as rows (group Must or Should). Twice a year, or after a big change at a trust boundary (plugins, the hub, MCP, agent control, paths and files from outside), audit those boundaries as their own slice.

## The plan

Line counts from 2026-11-30. Slice IDs match the Slice column of [coverage.md](coverage.md).

| Slice | What | Lines | Status |
|---|---|---|---|
| A | `crates/amb-library`, `crates/amb-protocol` | ~14k | done 2026-11-30, without a "Read in full" list: [report](2026-11-30-library-protocol-gui.md). Its files count as partly read; a re-read with a file list is slice A2 |
| B | the editor's Rust: state, config, hub, plugins and core commands; `crates/amb-plugin/src/lib.rs` | ~6k | done 2026-11-30, same report |
| S1 | files A did not read: `lrcat.rs`, `insights/advice.rs`, `places.rs`, `gpx.rs`, `watermarks.rs`, `lensdb.rs`, `contact.rs`, `duplicates.rs`, `import/eject.rs`, `import/template.rs` (amb-library); `convert.rs`, `schema.rs`, `masks/fields.rs`, `state/plan.rs`, `sidecar/write/names.rs` (amb-protocol) | ~6k | done 2026-11-30: [report](2026-11-30-S1.md) |
| S2 | editor render and tools: `crates/amb-gui/src/session/`, `collages.rs`, `sizes.rs`, `borders.rs`, `schema.rs`, `lang.rs`, `monitor.rs`, `slideshow.rs`, `keys.rs`, `commands/{catalog,batch,library,select,tools,styles,places,keywords}.rs` | ~7k | done 2026-11-30: [report](2026-11-30-S2.md) |
| S3 | the rest of `crates/amb-gui/src` (Rust) that neither B nor S2 has | ~9k | done 2026-11-30: [report](2026-11-30-S3.md) |
| S4 | `crates/amb-ops` | ~7k | done 2026-11-30: [report](2026-11-30-S4.md) |
| S5 | `crates/amb-export` | ~8k | done 2026-11-30: [report](2026-11-30-S5.md) |
| S6 | `crates/amb-cli` (its tests last) | ~12k | done 2026-11-30: [report](2026-11-30-S6.md) |
| S7 | `crates/amb-ai`, `crates/amb-presets` | ~8k | done 2026-11-30: [report](2026-11-30-S7.md) |
| S8 | `plugins/`, `tools/`, the rest of `crates/amb-plugin`, `crates/amb-plugin-sdk` | ~7k | done 2026-11-30: [report](2026-11-30-S8.md) |
| A21 | `crates/amb-library` and the start of `crates/amb-protocol`, re-read with a file list (slice A gave none) | ~8.5k | done 2026-12-01: [report](2026-12-01-A21.md) |
| A22 | the rest of `crates/amb-protocol`, with its tests | ~6k | done 2026-12-01: [report](2026-12-01-A22.md) |
| E1–E7 | `amb-color`, `amb-engine`, `amb-gpu`, `amb-lens`, `amb-testkit`, in path order (Slice column of [coverage.md](coverage.md)) | ~53k | done 2026-11-30: [E1](2026-11-30-E1.md), [E2](2026-11-30-E2.md), [E3](2026-11-30-E3.md), [E4](2026-11-30-E4.md), [E5](2026-11-30-E5.md), [E6](2026-11-30-E6.md), [E7](2026-11-30-E7.md) |
| U1–U5 | the editor's UI scripts, CSS and HTML, its UI tests, `examples/` | ~37k | done 2026-12-01: [U1](2026-12-01-U1.md), [U2](2026-12-01-U2.md), [U3](2026-12-01-U3.md), [U4](2026-12-01-U4.md), [U5](2026-12-01-U5.md) |
| Z1 | the last files: three engine test bodies and the files this run's fixes created | ~1.5k | done 2026-12-01: [report](2026-12-01-Z1.md) |
| X1 | leftovers: the test parts of three `amb-export` files, `crates/amb-gui/build.rs`, `crates/amb-plugin/tests/builtin.rs` | ~2k | done 2026-12-01: [report](2026-12-01-X1.md) |

## Autonomous run (started 2026-11-30)

**Paused 2026-12-01 at the owner's request.** The scan is complete: every source file read in full by an audit. The branch was merged into `main` (2f7dd29) after the whole workspace's checks and all 42 UI scripts passed. The scheduled task that resumed it was deleted with the pause. **To go on, in a new chat:** "Continue the audit and fix run from docs/audits/README.md". Next, in order: (1) card F17 (the holes Z1 found in F3b, F13a and F13b: rows Z1-1, Z1-2, Z1-3) with rows L4 and L5 (CI on macOS and Windows); (2) a review chat for the rows in To review ([to-fix.md](to-fix.md); F17's included), as "How a fix is reviewed" says; (3) F14, then the cards below in order, each reviewed before the next merge into `main`. `main`'s CI after the merge: Ubuntu passes (UI tests included); macOS and Windows fail on L4 and L5, tests that never ran there before because clippy failed first.

The owner asked for the audit and its fixes to go on alone: "keep going, retry after each 5 hour limit, save questions for when I'm back". A run in one chat can use a scheduled task that wakes it every hour after a usage limit; a new chat that goes on alone sets up its own. Questions and tests only the owner can do go to [WHATS-NEXT.md](../WHATS-NEXT.md) "Waiting on the owner", never into a wait. Delete that scheduled task when the run pauses or ends.

**How it runs.** At most three agents at once: one fixer and up to two scanners.
- **The fixer** works in the main checkout, one card at a time, with `CARGO_TARGET_DIR=$HOME/amb-target-main` under the shared `flock` (AGENTS.md). Each fix comes with a test that fails on the old code, lowers the guard counts it removes (`crates/amb-cli/tests/code_health.rs`), sets its to-fix rows to `fixed <commit>` and moves them to To review, and runs the checks of the crates it touched. A UI fix attaches a before and after screenshot (Xvfb, [recipes.md](../recipes.md)) to its report.
- **The lead** reads the report, checks the risky part of the diff, runs the whole workspace's checks every few cards, and pushes.
- **Scanners** are read-only and write only their report. They take slices away from the fixer's files.

**Fix cards, in order** (F13 goes right after F3: it guards against files from outside) (the rows are in [to-fix.md](to-fix.md)):

| Card | What | Rows |
|---|---|---|
| F1 | **Done 2026-11-30 (c6fd077).** Never write over a sidecar we can't read; one atomic write (`amb-presets`), used by the library | A1, S1-13, A5, A4, S1-15 (write), A12 (tests) |
| F2 | **Done 2026-11-30 (ed73ae5).** The editor's own files: settings, quit, thumbnails, looks | B1, S3-2, S3-3, B7, S3-17 |
| F3 | **F3a done 2026-12-01 (19f8f9a): the check at the door (as_f64 finite, numbers clamped to the registry in from_settings).** **F3b done 2026-12-01 (ed2d516).** Caps on sizes from outside in the protocol, presets and AI; one check at the door for every number read from a sidecar or preset (finite, clamped to the registry's range), which also closes the engine's NaN, crop and lens rows | A2, S1-2, S7-1, S7-2, E1-2, E1-4, E1-5, E1-6, E2-3, E2-5, E3-1, E3-2, E3-4 |
| F4 | Caps on picture sizes in the editor and export | S2-3, S5-2 |
| F5 | The plugin sandbox and plugin commands | B4, S8-2, B5, B10 |
| F6 | Paths and keys from the page | S3-1, S3-6, S3-16, B9, S3-7 |
| F7 | `amb` and the MCP server; AI-free read fresh | S6-1, S6-2, S6-4, S6-5, S3-14 |
| F8 | Convert and export write safely | S4-1, S4-2, S4-3, S4-5, S5-1 |
| F9 | Locks and the UI thread | B2, B3, S3-4 |
| F10 | Bulk jobs carry on; threads survive one bad item; reload keeps snapshots | S2-1, A11, S3-5, S2-2 |
| F11 | Smaller must-fix: XML-safe names, EXIF text, trash in chunks | S1-1, S1-17, S5-3, S1-3 |
| F12 | AI-free lets models that only look run (the owner's purpose decides) | GAPS row |
| F17 | Holes in this run's own fixes: a DNG decoded whole before its size check, `Preset::from_path`'s unbounded first read, mask caps that multiply to gigabytes; the guard reader's multi-line `#[cfg(test)] const` | Z1-1, Z1-2, Z1-3, Z1 (guard reader row) |
| F16 | AI tools are marked (an "AI" tag from `data-ai`) and the first AI step on a clean photo asks once, so nobody marks a photo as AI unknowingly ([design/ai-free.md](../design/ai-free.md)) | owner's request 2026-12-01 |
| F15 | Dialogs: Escape is always Cancel (a dialog's `returnValue` is reset each time it opens), Enter submits only where it should, and import's Move mode asks first | U3-1, U3-2, U3-3 |
| F14 | A change worked out for one photo names that photo: `run()` and the editor command `execute` carry the photo's path, and the session refuses when another photo is open (the assistant's Undo, info saves, auto flows, crop, preset to a folder) | U1-1, U2-1, U2-2, U2-4, B5 |
| F13 | **F13a done 2026-12-01 (621baa8): decoders guarded, sizes checked, crop clamped, gain maps capped, invert3 safe.** **F13b done 2026-12-01 (e1149c3): read_limited for named files, spots capped, no per-spot photo copy.** Untrusted pictures: a crafted raw, JPEG or TIFF can't crash the program (decoder panics caught, size checked before decoding, crop and active area inside the picture); many spots can't hang a render; a LUT or flat field named in a sidecar is read with a size cap from a regular file only | E5-1, E5-2, E5-3, E5-4, E1-3, E4-1 |

After F12: the remaining Should rows, grouped the same way, a card at a time.

**Scan order:** every slice done (2026-12-01); later audits look at changes only ("Auditing recent changes").
