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
| A2 | `crates/amb-library`, `crates/amb-protocol`, re-read with a file list | ~14k | later, as two slices |
| UI | `crates/amb-gui/ui/` scripts, CSS, HTML | ~59k | later, about 7 slices |
| Engine | `amb-engine`, `amb-gpu`, `amb-lens`, `amb-color`, `amb-testkit` | ~53k | later, bugs first |
