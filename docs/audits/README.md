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

Paused 2026-12-01 at the owner's request; **resumed 2026-12-01** at the owner's word, on branch `ccr-e1e6fbb9-82125b` (merged from `main`; the scheduled task stays off); F16-1 and F18 on `claude/dazzling-johnson-5k8srg`, merged into `main` 2026-12-01. Cards F19–F23 (the Must rows the later scans found: E, A21, A22, U3–U5) done 2026-12-01 on `claude/magical-cerf-iqwr3g`. Cards F24–F34 (the remaining Should rows, grouped by crate and risk) written 2026-12-02 on `claude/cool-wright-niemsw`; their state is in the table below. **Stopped 2026-12-03 at the owner's word** after F24, F25 and F27–F32; that branch, and scan Z1's report from `claude/gracious-fermi-7ixsgq`, were merged into `main` on 2026-12-15 (neither had been). Z1's three Must rows were fixed on 2026-12-15 (`claude/youthful-fermi-s5o28r`), each with a second review round, and F34's engine-test (E1-8, E3-9, E4-4, E4-7, E5-11, E6-6, E7-9, F17-1) and export-test (S5-5, S5-8, X1-3, X1-4, X1-5) groups with them; the reviews added Z1-18 to Z1-22. The rest of F34 was done on 2026-12-16 (`claude/peaceful-fermi-w4gp99`): the GPU tests (E6-7, E7-8), the leftovers (U5-11, U5-12, S6-15c) and the UI test harness (U1-10 to U1-13, U2-8); L3, L4, L5 and U1-6 had been fixed on 2026-12-13 (2e239536) and their rows moved now. The harness now fails a step on an error the editor shows, which found two bugs (Z1-24, Z1-25, fixed); Z1-23 is a known difference, not fixed. The same day `main`'s CI was red at clippy on every OS (a deprecated `fetch_update` on new Rust): fixed in aacc66e. On 2026-12-17 (same branch): reviews 1 and 2 of F34 ([2026-12-17-review-1.md](2026-12-17-review-1.md), [2026-12-17-review-2.md](2026-12-17-review-2.md)); U2-8 and U1-13 fixed in a second round; F26 done (A3, A22-5, A21-15, S7-8, A12); F33 done in six cards (catalogue, Lightroom, duplicates and places, engine pixels, engine file reads, the UI); S1-15 done. Stopped the same day at the account's usage limit, then resumed: Z1-27 (one `lineError` helper in `core.js`, wrapped by `ui/core/uitest.js`) and S6-17's collage move (`amb_ops::collage::run`, shared by `amb collage` and the editor) done. U5-12, Z1-25 (second round), Z1-35 and Z1-36 fixed. Review 3 ([2026-12-17-review-3.md](2026-12-17-review-3.md)) passed seven rows and reopened A3, S6-17 and Z1-27, adding Z1-38 to Z1-42. The reviews after that are in the report key of [to-fix.md](to-fix.md).

**Now (2026-12-27):** everything done so far is on `main`; a security review of it before the merge found nothing. The run was stopped at the usage limit and goes on from `main`, on branch `claude/audit-next` (kept level with `main`); a next merge into `main` needs its own security review and the owner's yes. **Next, in this order:**

   - **a.** Finish cards [F53](2026-12-27-F53.md) (numbers 4 to 8) and [F54](2026-12-27-F54.md) (4 and 5, then row Z1-298 before the tiles of 3, which start from the commit on `claude/brave-tesla-3diwq7`: its message has the numbers); then row Z1-294.
   - **b.** Cold reviews, about 10 rows each, by a reader who built none of it. The next report is number 37 and the next report key R62. First card F51 with U1-3, U3-1, U4-2, U5-1 and F16-3 (press on: two fast ratings no longer wait for each other since 05d1b27; Enter with real keys in every dialog; every edit sent after a wait). Then the finished parts of F53 and F54 (Z1-264, Z1-267, Z1-279, Z1-281, Z1-282, Z1-287, Z1-289, Z1-290, Z1-299). Then Z1-248 to Z1-251, Z1-253, Z1-219, U1-2, F14-3, S1-2, Z1-2, Z1-3 and A22-2. Then Z1-211 to Z1-244, then the fixed Should rows never reviewed. Fix what they find.
   - **c.** The open Nice rows.

   How this came about, and what waits:

1. **Done 2026-12-25:** cold reviews of the last rounds: [24](2026-12-25-review-24.md) (moving photos), [25](2026-12-25-review-25.md) (Convert), [26](2026-12-25-review-26.md) (raws and strokes). What they found is fixed (Z1-194, Z1-196, Z1-198, Z1-202, Z1-203), and Z1-175 with Z1-204 as the owner chose. [Review 27](2026-12-25-review-27.md) of those fixes is done; what it found is fixed too, but Z1-196 waits for the owner.
2. The open Must and Should rows an agent can do: Z1-188 is fixed; S2-7 and E6-8 were measured and need no fix; [L7](2026-12-25-L7.md) (do the tests of F19 to F23 fail without their fix?) is done: five did not, and now do. Z1-248 to Z1-251, Z1-253 and Z1-219 were fixed on 2026-12-26 (S1-2, Z1-2, Z1-3 and A22-2 with them) and wait for a cold review. The four Must rows people can meet and the Should rows after them were built on 2026-12-27 as cards [F50](2026-12-26-F50.md) to [F54](2026-12-27-F54.md) (the table below says how far each is). E7-6 waits for data, Z1-180 and Z1-208 for rawler ([watchlist](../research/watchlist.md)). S4-1, S5-1 (with Z1-140), S8-9, Z1-4, Z1-196, Z1-288 and L12 wait for the owner ([WHATS-NEXT.md](../WHATS-NEXT.md) item 6). To list them: `grep -nE "\| (Must|Should) \| (open|partly|reopened|needs owner|waits)" to-fix.md`.
3. Cold reviews of the other fixed rows that never had one, the Must rows first (groups done: [28](2026-12-25-review-28.md), the library's files; [29](2026-12-25-review-29.md), the editor's session; [30](2026-12-25-review-30.md), `amb`, MCP and writing files; [31](2026-12-25-review-31.md), numbers and text from outside. [32](2026-12-26-review-32.md), the engine's pictures; [33](2026-12-26-review-33.md), the Hub, plugins and agents; [34](2026-12-26-review-34.md), the UI; [35](2026-12-27-review-35.md), the engine; [36](2026-12-27-review-36.md), plugins and lenses. Reviews 33 and 34 were stopped early: U1-2, F14-3, U1-3, U3-1, U4-2, U5-1 and F16-3 still need one, and their "Not checked" says what is left. Never started: S1-2, Z1-2, Z1-3 and A22-2 with their second fix), and of the fixes to what those found (Z1-211 to Z1-244): `grep -cE "\| (Must|Should) \| fixed" to-fix.md` counts them.
4. The open Nice rows.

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
| F24 | **Done 2026-12-02 (cfd1d96, 338690b, dbff9b9, fd5e887, aa0b18c, 25795c5); flat fields keep their slug as name, so A21-17 covers styles only.** Library files and folders: an import that reruns, copies read-only shots, survives an unreadable folder, a folder link and a second import; trash goes on past an error and moves a link, not its target; style names can't overwrite each other; keyword depth capped; AI-free on when there is no settings folder; verify and backup see the raw's JPEG and the sidecars; eject only removable disks and says when nothing was ejected; GPX positions on Earth; the lens database unpack capped; zero f-number not "wide open"; migration names the sidecars it kept | A6, A10, A21-6, A21-7, A21-8, A21-9, A21-10, A21-16, A21-17, A21-18, A21-20, S1-9, S1-10, S1-11, S1-18, S1-19, S1-20 |
| F25 | **Done 2026-12-02 (1a2b690, 0180c68, b234fb2, 93830cd, 18e6090, 6bc1186, aa092ee, 74c590b); A22-12's two-writers test waits for F26.** Protocol history, snapshots and untrusted input: deleting or overwriting a snapshot is an undo step; history and snapshots have a cap; undo checks the stored history; `read_info` and empty elements; XML-illegal characters stripped on write; an AI Remove spot with a source counts as AI; a long setting name can't hang the suggestions; the published schema matches what the program accepts; a stroke past the photo is clipped, not refused; the tests the crate lacks | A9, A22-4, A22-6, A22-7, A22-8, A22-9, S7-9, A22-10, A22-11, A21-19, S1-16, U5-2, A22-12 |
| F26 | **Done 2026-12-17; reviewed in [2026-12-17-review-3.md](2026-12-17-review-3.md): A3 reopened, the rest passed.** Two writers on one file (large tier, its own design note first): the editor, `amb` and an agent on one sidecar; unique temp names everywhere; the catalogue backup | A3, A22-5, A21-15, S7-8, A12 |
| F27 | **Done 2026-12-02 (669c41f, 6647ef6, 41f12af, f6dabbb, be8ebde, 5c81da4, 4d8dc25, d506b9e).** `amb-ops` and export bulk jobs carry on and say what they skipped: split strips, batch export without an edit, a panicking worker, skip-existing and flat names, unreadable subfolders, print, replay sizes, Clean up's offers and its blur measure, film rolls, contact sheets, the smaller copy's limit, metadata that does not fit, fonts and logos parsed once | S4-6, S4-7, S4-8, S4-9, S4-10, S4-11, S4-12, S4-13, S4-14, S4-15, S4-16, S4-17, S1-14, S5-4, S5-6, S5-7 |
| F28 | **Done 2026-12-02 (d4cc5ba, 6de6d0d, 913dc29, 6d0d9dc, 1cfd6ed, 36a87b1, d56267d, 165d089, a20bbab; export and preset paths checked too) except S6-17's collage move and the editor's own GPX match and collage copy.** `amb` and the MCP server: paths an agent names stay inside the library; one "change a photo's info"; duplicates stack and reject; a typo makes no sidecar; guessed places marked as guesses; a flag's value is not the next flag; one bad call doesn't end the server; keyword rename carries on; `--json` matches the text; `plugin build` warns before running build scripts; logic moved from the CLI to the library; the agent-path tests | S6-6, S6-7, S6-8, S6-9, S6-10, S6-11, S6-12, S6-13, S6-14, S6-16, S6-17, S6-18 |
| F29 | **Done 2026-12-02 (90ffc9e, fc59971, 4fd0ba5, cec598c, 6e31016, 00ab07c, d37bc63, 1e8419d) except S2-7 (`catalog_photos` paging, `insights_advice` reading the catalogue) and S2-8 (Match, Auto, Level, Guide lines still under the lock).** The editor's Rust: hub updates swap in place and fetch off rayon's pool; a folder opens without parsing the whole catalogue; lens profile refreshed after a download; tiny crops at 100%; long jobs get Stop and can't start twice; progress throttled; compute out of the session lock; keyword edits read the catalogue once; background fill backs off bad files; "Save as preset" asks before overwriting; preset previews; apply-to-many skips missing photos; the assistant reports edits made before a failure; the commands' tests | B6, B8, A8, S2-4, S2-5, S2-6, S2-7, S2-8, S2-9, S2-10, S2-11, S3-8, S3-9, S3-10, S3-11, S3-12, S3-13 |
| F30 | **Done 2026-12-02 (727babc, b8e941d, c5a3e1c, 8f5bd7e, 75e5a9b, d0cc3a1, b85d5af, db2f327, a1430ef, 7c93c5d, ed1e574) except E6-8 (noise measured once per photo: its own card) and E7-6 (the sensor's full size is not known).** Engine and GPU numbers: brush dab cap; highlight rebuild at zero; copy names unique; colour masks after a crop; Subject and Sky kept apart after a model error; an HDR frame limit; negatives read with their flat field; a partly set group said; white level at or below black; a damaged camera profile; plugin effects' cap and `where`; thin pictures; GPU dispatch size, memory estimate, one bad pixel or failure no longer turns the GPU off, smoothstep, tiled noise, AI layers; lens generations, crop factor and zoom range | E1-7, E2-6, E2-7, E3-5, E3-6, E3-8, E4-2, E4-5, E5-5, E5-6, E5-9, E5-10, E6-2, E6-3, E6-4, E6-5, E6-8, E6-9, E7-4, E7-6, E7-7 |
| F31 | **Done 2026-12-02 (f520e8f, d39607f, 7bea092, 2a25244, abbae8b, 3536a61, ed067a3) except S8-7 for paint and glitch, and S8-9's install list and `isTripPlugin` (`tools/trip.js`).** AI store and plugins: the user's own models checked for shape, size and panics; a custom model's description not trusted; the "install it first" cache; results from a model switched away from; install tests; the Fuji recipe misreads; native code only for built-in folders; whole-photo effects over 4 MP; tilt-shift export matches preview; native-against-wasm with set parameters; task plugin buttons; the Lightroom kit asks and checks arguments; the built-in plugin and build tests | S7-3, S7-4, S7-5, S7-6, S7-7, S7-11, S8-3, S8-4, S8-5, S8-6, S8-7, S8-8, S8-9, S8-10, S8-11, X1-1, X1-2, X1-6 |
| F32 | **Done 2026-12-03 as F32a (cedfb52, 124336d, 60a89d1, b2b461b) and F32b (d5bb64c, ef4d80d, 0029714, 55f3441), U3-12 2f440db; U3-11 left for cleanup, duplicates and guess places.** The editor's UI: handlers added once; late answers into closed dialogs; Escape and Enter where they belong; saves and deletes that ask; drags that cancel; AI-free keys; quick repeated keys and strokes; out-of-date plans; the Map's right-click and pin drag; the collage's front order; the AI-free switch's errors; hub layouts; error text with `##` | U1-4, U1-5, U1-7, U1-14, U1-15, U1-16, U1-17, U2-3, U2-5, U2-9, U2-10, U2-11, U3-5, U3-6, U3-7, U3-8, U3-11, U3-12, U3-13, U3-14, U3-15, U4-4, U4-5, U4-6, U4-7, U4-8, U4-10, U4-11, U4-12, U5-3, U5-4, U5-5, U5-6, U5-7, U5-8, U5-9, U5-10 |
| F33 | **Done 2026-12-17; waits for review.** Load and speed, each measured before and after on a 100k library: collections, the catalogue's stale rows, record shape, lock and Lightroom reopen; duplicates and places grouping; Lightroom memory; preset scans; virtual copies; dust memory; empty masks; cast removal; flat-field copies; panorama memory; profile and lens folder reads; effect plugins; the UI's rows, pictures and keyword search | A7, A21-11, A21-12, A21-13, A21-14, S1-4, S1-5, S1-6, S1-7, S1-8, S1-12, E2-8, E2-9, E3-3, E3-7, E4-3, E4-6, E5-7, E5-8, E7-5, U1-8, U1-9, U2-6, U3-9, U3-10, U4-9, U4-13 |
| F34 | **Done 2026-12-16; every row waits for review.** Tests and leftovers: UI tests that can't fail or skip quietly and the harness that hides why; the UI suite's time and its two flaky scripts; engine, GPU and export tests that can't tell; dead and copied code; the demo page and example interface; the two splits hidden by the old count; the last lock sites | U1-6, U1-10, U1-11, U1-12, U1-13, U2-8, L3, L4, L5, E1-8, E3-9, E4-4, E4-7, E5-11, E6-6, E6-7, E7-8, E7-9, S5-5, S5-8, X1-3, X1-4, X1-5, U5-11, U5-12, S6-15b, S6-15c, F17-1 |
| F35–F45 | **Done 2026-12-23; the last round of each waits for review** ("Now", item 1). F35, F38, F39, F41, F44: moving and importing photos never gives up the only good copy. F36: raws that claim an impossible size. F40, F43: raws read for ever, batches of brush strokes. F37, F42, F45: the MCP server's lanes, Convert and changed edits | A21-5, Z1-19, Z1-20, Z1-142, Z1-143, Z1-148, Z1-150 to Z1-157, Z1-172 to Z1-178, and the rows their reviews added (Z1-181 to Z1-200) |
| [F50](2026-12-26-F50.md) | **Done 2026-12-27; [review 35](2026-12-27-review-35.md) passed all but Z1-257; the rest goes on in F54.** Previews, JPEG XL parts, damaged tone curves and brush spots in the engine | Z1-255 to Z1-257, Z1-259 to Z1-262 |
| [F51](2026-12-27-F51.md) | **Done 2026-12-27; waits for review 37 (started and cut off: nothing found or ruled out yet).** Dialogs, the assistant and views that mix up two photos | Z1-263, Z1-268, Z1-269, Z1-271 to Z1-278 |
| [F52](2026-12-27-F52.md) | **Done 2026-12-27; [review 36](2026-12-27-review-36.md) passed Z1-265, Z1-266, E7-1 and B4; the rest goes on in F53.** Plugin effects' memory and time, lens profiles that fold a photo | Z1-264 to Z1-267 |
| [F53](2026-12-27-F53.md) | **Numbers 1 to 3 done 2026-12-27, waiting for a review; 4 to 8 are open.** Failed effects said everywhere, vignetting on larger sensors, Tilt-shift's sums | Z1-279 to Z1-286 |
| [F54](2026-12-27-F54.md) | **Numbers 1, 2 and the limit of 3 done 2026-12-27, waiting for a review; the tiles of 3, and 4 and 5, are open.** Half-done tiles: branch `claude/brave-tesla-3diwq7`, one commit, not reviewed. JPEG tiles that claim too much, spots that span the photo | Z1-287, Z1-289 to Z1-292 |

F24 and F25 touch different crates and run side by side, each in its own worktree; then F27 and F28, F29 and F30, F31 and F32. F26 and F33 need a large-tier design first. A card that runs out of time leaves its rows `open` and says which in WHATS-NEXT.md.

**Scan order:** every slice done (2026-12-01); later audits look at changes only ("Auditing recent changes").
