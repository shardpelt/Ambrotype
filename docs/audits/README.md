# Code audits

Read-only reviews of the code for bugs, security holes, data loss, what breaks at real load, risky code without tests, slow paths, and code to delete. The aim is full coverage: every source file read in full by an audit at least once. This folder is the state between chats; a new session (or a new agent) starts here.

| File | Holds |
|---|---|
| this file | how an audit runs, the brief a slice gets, and the plan |
| [coverage.md](coverage.md) | every source file, its slice, and whether an audit has read it |
| [to-fix.md](to-fix.md) | every open finding, one row each, for whoever fixes it |
| `<date>-<slice>.md` | one slice's report, as it came back (dated, never edited after) |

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
| X1 | leftovers: the test parts of three `amb-export` files, `crates/amb-gui/build.rs`, `crates/amb-plugin/tests/builtin.rs` | ~2k | done 2026-12-01: [report](2026-12-01-X1.md) |

## Autonomous run (started 2026-11-30)

Paused 2026-12-01 at the owner's request; **resumed 2026-12-01** at the owner's word, on branch `ccr-e1e6fbb9-82125b` (merged from `main`; the scheduled task stays off); F16-1 and F18 on `claude/dazzling-johnson-5k8srg`, merged into `main` 2026-12-01. Cards F19–F23 (the Must rows the later scans found: E, A21, A22, U3–U5) done 2026-12-01 on `claude/magical-cerf-iqwr3g`. Next: a card for the remaining Should rows of [to-fix.md](to-fix.md), grouped like the cards above (not written yet).

The owner asked for the audit and its fixes to go on alone: "keep going, retry after each 5 hour limit, save questions for when I'm back". A scheduled task, "Resume audit and fix run", wakes the session every hour; it does nothing while work runs. Questions and tests only the owner can do go to [WHATS-NEXT.md](../WHATS-NEXT.md) "Waiting on the owner", never into a wait. Delete the scheduled task when this plan is done.

**How it runs.** At most three agents at once: one fixer and up to two scanners.
- **The fixer** works in the main checkout, one card at a time, with `CARGO_TARGET_DIR=$HOME/amb-target-main` under the shared `flock` (AGENTS.md). Each fix comes with a test that fails on the old code, lowers the guard counts it removes (`crates/amb-cli/tests/code_health.rs`), sets its to-fix rows to `fixed <commit>`, and runs the checks of the crates it touched.
- **The lead** reads the report, checks the risky part of the diff, runs the whole workspace's checks every few cards, and pushes.
- **Scanners** are read-only and write only their report. They take slices away from the fixer's files.

**Fix cards, in order** (F13 goes right after F3: it guards against files from outside) (the rows are in [to-fix.md](to-fix.md)):

| Card | What | Rows |
|---|---|---|
| F1 | **Done 2026-11-30 (c6fd077).** Never write over a sidecar we can't read; one atomic write (`amb-presets`), used by the library | A1, S1-13, A5, A4, S1-15 (write), A12 (tests) |
| F2 | **Done 2026-11-30 (ed73ae5).** The editor's own files: settings, quit, thumbnails, looks | B1, S3-2, S3-3, B7, S3-17 |
| F3 | **F3a done 2026-12-01 (19f8f9a): the check at the door (as_f64 finite, numbers clamped to the registry in from_settings).** **F3b done 2026-12-01 (ed2d516).** Caps on sizes from outside in the protocol, presets and AI; one check at the door for every number read from a sidecar or preset (finite, clamped to the registry's range), which also closes the engine's NaN, crop and lens rows | A2, S1-2, S7-1, S7-2, E1-2, E1-4, E1-5, E1-6, E2-3, E2-5, E3-1, E3-2, E3-4 |
| F4 | **Done 2026-12-01 (3c47a7f).** Caps on picture sizes in the editor and export | S2-3, S5-2 |
| F5 | **Done 2026-12-01 (93fd9bc).** The plugin sandbox and plugin commands | B4, S8-2, B5, B10 |
| F6 | **Done 2026-12-01 (4b04090 keys, 037f9a6 paths, 44ee628 sharing gate).** Paths and keys from the page | S3-1, S3-6, S3-16, B9, S3-7 |
| F7 | **Done 2026-12-01 (91309eb render and export, e03a7e4 list_photos, d5d3704 + 12accda dry-run, 346413f AI-free).** `amb` and the MCP server; AI-free read fresh | S6-1, S6-2, S6-4, S6-5, S3-14 |
| F8 | **Done 2026-12-01 (2fdcd4e, 89d2d7c, eee27ea).** Convert and export write safely | S4-1, S4-2, S4-3, S4-5, S5-1 |
| F9 | **Done 2026-12-01 (a6184e1, 1281c19, cb24df6).** Locks and the UI thread | B2, B3, S3-4 |
| F10 | **Done 2026-12-01 (902525d, b277938, 2309cf7, 0843809).** Bulk jobs carry on; threads survive one bad item; reload keeps snapshots | S2-1, A11, S3-5, S2-2 |
| F11 | **Done 2026-12-01 (c1875b3, 6e554c8, 6003b0f).** Smaller must-fix: XML-safe names, EXIF text, trash in chunks | S1-1, S1-17, S5-3, S1-3 |
| F12 | **Done 2026-12-01.** AI-free lets models that only look run (the owner's purpose decides) | GAPS row |
| F16 | **Done 2026-12-01 (dae3646).** AI tools are marked (an "AI" tag and one shared tint, the theme variable `--ai`, both from `data-ai`; the tint is the owner's idea of 2026-12-01, the tag keeps it readable without colour) and the first AI step on a clean photo asks once, so nobody marks a photo as AI unknowingly ([design/ai-free.md](../design/ai-free.md)) | owner's request 2026-12-01 |
| F15 | **Done 2026-12-01 (65905b8).** Dialogs: Escape is always Cancel (a dialog's `returnValue` is reset each time it opens), Enter submits only where it should, and import's Move mode asks first | U3-1, U3-2, U3-3 |
| F14 | **Done 2026-12-01 (f33ea32).** A change worked out for one photo names that photo: `run()` and the editor command `execute` carry the photo's path, and the session refuses when another photo is open (the assistant's Undo, info saves, auto flows, crop, preset to a folder) | U1-1, U2-1, U2-2, U2-4, B5 |
| F13 | **F13a done 2026-12-01 (621baa8): decoders guarded, sizes checked, crop clamped, gain maps capped, invert3 safe.** **F13b done 2026-12-01 (e1149c3): read_limited for named files, spots capped, no per-spot photo copy.** Untrusted pictures: a crafted raw, JPEG or TIFF can't crash the program (decoder panics caught, size checked before decoding, crop and active area inside the picture); many spots can't hang a render; a LUT or flat field named in a sidecar is read with a size cap from a regular file only | E5-1, E5-2, E5-3, E5-4, E1-3, E4-1 |
| F17 | **Done 2026-12-01; F16-1's assistant, `amb` and MCP too (0d0552f, ed4f7b2), as the owner decided.** Follow-ups of the fix run, safety first (after F12): a check that every UI script parses (one syntax error stops them all); the AI question on every path that can add an AI part; lock forms the guard doesn't count; no plugin run under the photo's lock; keyword rename and relink carry on and show their errors; a Rust test that an edit for another photo is refused; `ai-free.js` answers the AI question, and `photo-switch.js` doesn't hang on a refused Auto | F10-2, F16-1, F9-1, F9-2, F10-1, F14-2, F16-3, F14-4 |
| F18 | **Done 2026-12-01 (fa06ed4, 3ffc7ef, 07a824e, 76776d7, 72b29c6, 3f633b7, 479bf45); F14-1 did not reproduce.** Smaller follow-ups: a collage cell past the cap is said, not skipped; the canvas checks its own size; plugin fuel over many strips and the strip memory cap; trash with refused paths reloads the grid; tests not yet run against the old code, and a real preset passing preset_submit; help text for merge and denoise refusing an existing file; light themes' `--ai`; smoke.js on a reused test photo | F4-1, F4-2, F5-1, F6-1, F6-2, F7-1, F8-1, F14-1, F16-2 |
| F19 | **Done 2026-12-01 (1871f6f, f8ca91c, faccfad, 866415d, 25c22e0, 64537a6).** Library and protocol data safety: a garbled capture date can't crash a smart collection; Lightroom's copy wins only when that photo changed there (its own `touchTime`, not the catalogue file's time); a damaged catalogue is moved aside and started again; a list file that can't be read stops the add instead of being overwritten; import Move compares hashes before it deletes; `amb edit` saves a snapshot-only change | A21-1, A21-2, A21-3, A21-4, A21-5, A22-1 |
| F20 | **Done 2026-12-01 (013ec75, 892201b, 7bd99df, 57129db, 4f7278d).** Untrusted numbers in the engine: a scratch line is clipped to the photo and its pieces capped; a flat field's sizes can't overflow and its gains are bounded; a lens profile sample that blanks, mirrors or folds the photo is dropped; a GPU preview error falls back to the CPU instead of freezing the photo | E2-2, E2-4, E7-3, E6-1 |
| F21 | **Done 2026-12-01 (3bc86d8, d4b5776).** Merges within memory: HDR and panorama refuse early when their frames would not fit a named byte cap; a focus stack loads one frame at a time | S4-4, E2-1 |
| F22 | **Done 2026-12-01 (11c2b7c, 3a51e64, 9390616, dbfe6b8, 6c197b1, f4d0385).** The editor's UI at real load: the viewer's rating, reject and turn land on the photo on screen; a photo is found by path in one step, not a scan (big selections); the Map's bounds without spreading 100k values; a key that brings back the built-in look; Select object and Guided Upright close on the next photo | U4-1, U4-2, U3-4, U4-3, U5-1 |
| F23 | **Done 2026-12-01 (5494bbd, 47ff818).** The MCP server and the hub script: a slow tool call is stopped at a limit, and a call the client gave up on writes nothing; `sync-hub.py` writes only inside its folder | S6-3, S8-1 |

After F19–F23: the remaining Should rows, grouped the same way, a card at a time.

**Scan order:** E1–E7, A21–A22 done; then U1–U5 and X1.
