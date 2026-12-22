# Audit findings to fix

Every finding from the audits, one row each, in three tables: **Open** (to fix), **To review** (fixed, waiting for a review in a fresh chat) and **Done** (fixed and reviewed). The report a row names has the case, the fix and the test to add.

How a row moves:

1. **Fix:** take an Open row, set its Status to `in progress <branch>`, fix it with a test that fails on the old code (AGENTS.md), set it to `fixed <commit>` and move the row to To review. A row that turns out wrong becomes `not a bug: <why>` and moves to Done.
2. **Review:** a different chat, which didn't write the fix, tries to break it ([README.md](README.md), "How a fix is reviewed"). It passes: Status `reviewed <commit> (<review report>)`, the row moves to Done. It fails: Status `reopened <round>: <why>`, the row goes back to Open, and each new problem the fix caused becomes a new Open row.
3. **At most two rounds:** a row reopened twice is not fixed a third time by an agent. Its Status becomes `needs owner: <why>`, and it is listed in [WHATS-NEXT.md](../WHATS-NEXT.md) "Waiting on the owner".

Done rows stay, so a later audit can check that the fix held.

Groups: **Must** (bug, security, data loss, breaks at the expected load), **Should** (risky code without a test, real slowness, duplication, code that should not exist), **Nice**.

Report key: **R1** = [2026-11-30-library-protocol-gui.md](2026-11-30-library-protocol-gui.md) (slices A, B), **R2** = [2026-11-30-S1.md](2026-11-30-S1.md), **R3** = [2026-11-30-S2.md](2026-11-30-S2.md), **R4** = [2026-11-30-S3.md](2026-11-30-S3.md), **R5** = [2026-11-30-S4.md](2026-11-30-S4.md), **R6** = [2026-11-30-S5.md](2026-11-30-S5.md), **R7** = [2026-11-30-S6.md](2026-11-30-S6.md), **R8** = [2026-11-30-S7.md](2026-11-30-S7.md), **R9** = [2026-11-30-S8.md](2026-11-30-S8.md), **R10** = [2026-11-30-E1.md](2026-11-30-E1.md), **R11** = [2026-11-30-E2.md](2026-11-30-E2.md), **R12** = [2026-11-30-E3.md](2026-11-30-E3.md), **R13** = [2026-11-30-E5.md](2026-11-30-E5.md), **R14** = [2026-11-30-E4.md](2026-11-30-E4.md), **R15** = [2026-11-30-E6.md](2026-11-30-E6.md), **R16** = [2026-11-30-E7.md](2026-11-30-E7.md), **R17** = [2026-12-01-A21.md](2026-12-01-A21.md), **R18** = [2026-12-01-A22.md](2026-12-01-A22.md), **R19** = [2026-12-01-U1.md](2026-12-01-U1.md), **R20** = [2026-12-01-U2.md](2026-12-01-U2.md), **R21** = [2026-12-01-U3.md](2026-12-01-U3.md), **R22** = [2026-12-01-U4.md](2026-12-01-U4.md), **R23** = [2026-12-01-U5.md](2026-12-01-U5.md), **R24** = [2026-12-01-X1.md](2026-12-01-X1.md), **R25** = [2026-12-01-Z1.md](2026-12-01-Z1.md), **R26** = [2026-12-17-review-2.md](2026-12-17-review-2.md) (review 2 of F34), **R27** = [2026-12-17-review-1.md](2026-12-17-review-1.md) (review 1 of F34), **R28** = [2026-12-17-review-3.md](2026-12-17-review-3.md) (review 3: F26, S1-15, S6-17, Z1-27, round 2), **R29** = [2026-12-17-review-4.md](2026-12-17-review-4.md) (review 4: F33 catalogue, Lightroom, duplicates and places), **R30** = [2026-12-17-review-5.md](2026-12-17-review-5.md) (review 5: round 2 of U5-12 and Z1-25, F33's UI), **R31** = [2026-12-18-review-6.md](2026-12-18-review-6.md) (review 6: F33 engine pixels and engine file reads), **R32** = [2026-12-18-review-7.md](2026-12-18-review-7.md) (review 7: round 2 of A3 and A21-14, Z1-40 to Z1-42), **R33** = [2026-12-18-review-8.md](2026-12-18-review-8.md) (review 8: round 2 of S6-17, Z1-27, U2-6, U4-9), **R34** = [2026-12-18-review-9.md](2026-12-18-review-9.md) (review 9: round 2 of E5-8, E5-7 and E2-8, Z1-66 to Z1-69, U2-6 with Z1-90), **R35** = [2026-12-20-review-10.md](2026-12-20-review-10.md) (review 10: round 3 of E2-8); **R36** = [2026-12-21-review-11.md](2026-12-21-review-11.md) (review 11: round 3 of Z1-25 and Z1-27); **R37** = [2026-12-21-review-12.md](2026-12-21-review-12.md) (review 12: U4-3, L13, Z1-27 round 4, Z1-105); **L** = found by the lead while checking fixes (no report). IDs from R2 on are `<slice>-<number in its report>`, **R38** = [2026-12-21-review-13.md](2026-12-21-review-13.md) (review 13: S6-3, Z1-4, Z1-12, Z1-13)

## Open

| ID | Group | Status | Finding | Where | Report |
|---|---|---|---|---|---|
| A1 | Must | fixed (F1) | A sidecar that can't be read (bad UTF-8, a permission error) counts as absent, and `write_info` writes a fresh one over it: the photo's edit is lost | `crates/amb-presets/src/linked.rs:44`, `crates/amb-library/src/info.rs:21` | R1 |
| A2 | Must | fixed (F3b) | A brush stroke with huge coordinates fills `dabs_along`'s inner loop before the `MAX_DABS` check; one agent call hangs the editor or `amb mcp` | `crates/amb-protocol/src/masks/mod.rs:202` | R1 |
| B1 | Must | fixed (F2) | `settings.json` is written with `let _ = std::fs::write`; a cut-off file reads as defaults, and the next save keeps them | `crates/amb-gui/src/config.rs:195` | R1 |
| B2 | Must | fixed a6184e1 | 89 `.lock()?` in the editor, against codestyle §4: after one panic no photo command works until restart | `crates/amb-gui/src/commands/preview.rs:40` and others | R1 |
| B3 | Must | fixed 1281c19 | Sync editor commands wait on the UI thread for the session lock that export and Match look hold: the window freezes (not run) | `crates/amb-gui/src/commands/photo.rs:184` | R1 |
| B4 | Must | fixed 93fd9bc | wasm tables are not capped in the plugin sandbox: a plugin can abort the editor (not run) | `crates/amb-plugin/src/lib.rs:424` | R1 |
| B5 | Must | fixed f33ea32 | `run_plugin` doesn't check the open photo is the same after the run: its changes can land on another photo | `crates/amb-gui/src/commands/plugins.rs:94` | R1 |
| A3 | Should | reviewed ce4d4d4 (2026-12-18-review-7.md) | Two writers on one sidecar (editor, `amb`, agent) lose each other's changes; threads share one temp name | `crates/amb-protocol/src/sidecar/write.rs:569` | R1 |
| A4 | Should | fixed (F1) | No `sync_all`: import Move deletes the card's original before its copy is on disk | `crates/amb-library/src/import/run.rs:48` | R1 |
| A5 | Should | fixed (F1) | Seven library writers use a fixed temp name or plain `std::fs::write`; `Synonyms::load` turns bad JSON into an empty list | `crates/amb-library/src/collections.rs:155` and others | R1 |
| A6 | Should | fixed cfd1d96 | Rerunning a cut-off import never copies the sidecar that failed | `crates/amb-library/src/import/plan.rs:105` | R1 |
| A7 | Should | reviewed b337c09 (2026-12-17-review-4.md) | Collection add and remove are O(n²) | `crates/amb-library/src/collections.rs:182` | R1 |
| A8 | Should | fixed 90ffc9e | Opening one folder parses the whole catalogue (`Catalog::all()`) | `crates/amb-gui/src/library.rs:85` | R1 |
| A9 | Should | fixed 1a2b690 | Deleting a snapshot adds no undo step | `crates/amb-protocol/src/state/snapshots.rs:56` | R1 |
| A10 | Should | fixed dbff9b9 | Trash stops half-way on an error, and trashes a symlink's target instead of the link | `crates/amb-library/src/files.rs:242` | R1 |
| A11 | Should | fixed b277938 | A keyword rename stops at the first bad sidecar with no list of what changed; `relink` ignores write errors | `crates/amb-library/src/keywords/mod.rs:217` | R1 |
| A12 | Should | reviewed ecee8f5, 497884e (2026-12-17-review-3.md) | No tests on the data-loss paths (`files::apply` rollback, unreadable sidecar, failed `write_atomic`, two writers) | `crates/amb-library/src/files.rs:177` | R1 |
| B6 | Should | fixed cec598c | Hub update of an interface or plugin deletes the old copy before the new one is in place | `crates/amb-gui/src/hub/kinds.rs:471`, `crates/amb-gui/src/plugins.rs:254` | R1 |
| B7 | Should | fixed (F2) | Thumbnail cache files are written in place; a cut-off one stays broken | `crates/amb-gui/src/folder.rs:321` | R1 |
| B8 | Should | fixed cec598c | Hub Browse fetches over the network on rayon's pool, stalling previews | `crates/amb-gui/src/hub/mod.rs:405` | R1 |
| B9 | Should | fixed 037f9a6 | `files_apply` and `files_trash` move or trash any path the page sends | `crates/amb-gui/src/commands/files.rs:35` | R1 |
| B10 | Should | fixed 93fd9bc | Plugin id joined to a path unchecked in `open_plugins_folder`, `plugin_share_plan`, `share_plugin` | `crates/amb-gui/src/commands/plugins.rs:294` | R1 |
| A13 | Nice | open | The weekly catalogue backup runs inside `Catalog::open`, and its error is dropped | `crates/amb-library/src/safety/backup.rs:169` | R1 |
| B11 | Nice | open | `save_config` writes the file while holding locks; `config_path` could be a `OnceLock` | `crates/amb-gui/src/config.rs:179` | R1 |
| B12 | Nice | open | Fixed file names in `/tmp`, one a script that is then run | `crates/amb-gui/src/commands/connect.rs:167` | R1 |
| B13 | Nice | open | Three near-copy hub install commands | `crates/amb-gui/src/commands/hub.rs:100` | R1 |
| S1-1 | Must | fixed c1875b3 | A preset or catalogue can make a sidecar that no program can read | `crates/amb-protocol/src/state/plan.rs:207-211` | R2 |
| S1-2 | Must | fixed (F3b) | One agent call can make a photo that hangs the editor every time it opens | `crates/amb-protocol/src/masks/fields.rs:515-529` | R2 |
| S1-3 | Must | fixed 6e554c8 | Deleting 100 photos or more fails on Windows, and may "succeed" with files left | `crates/amb-library/src/files.rs:376-394` | R2 |
| S1-4 | Should | reviewed e7151df (2026-12-17-review-4.md) | Reading a catalogue of 100k photos holds several GB in memory | `crates/amb-library/src/lrcat.rs:173-205` | R2 |
| S1-5 | Should | reviewed e510342 (2026-12-17-review-4.md) | Flat and near-flat photos are all "similar", and chains join unrelated photos | `crates/amb-library/src/duplicates.rs:278-288` | R2 |
| S1-6 | Should | reviewed acf10da (2026-12-17-review-4.md) | Bursts are broken when two cameras shoot together | `crates/amb-library/src/duplicates.rs:196-207` | R2 |
| S1-7 | Should | reviewed a186a00 (2026-12-17-review-4.md) | Grouping 100k photos is quadratic in two places | `crates/amb-library/src/duplicates.rs:213-227` | R2 |
| S1-8 | Should | reviewed d6ed239 (2026-12-17-review-4.md) | Hashing reads the whole library when raws have a fixed size | `crates/amb-library/src/duplicates.rs:83-91` | R2 |
| S1-9 | Should | fixed aa0b18c | Eject may try to unmount a disk that is not removable | `crates/amb-library/src/import/eject.rs:88-91` | R2 |
| S1-10 | Should | fixed aa0b18c | Windows eject reports success when nothing was ejected | `crates/amb-library/src/import/eject.rs:36-43` | R2 |
| S1-11 | Should | fixed 25795c5 | Migration keeps an old sidecar and drops the catalogue's newer edits without saying which | `crates/amb-library/src/lrcat.rs:456-462` | R2 |
| S1-12 | Should | reviewed 28ef3ac (2026-12-17-review-4.md) | "Guess by look" compares every unplaced photo with every placed one | `crates/amb-library/src/places.rs:104-110` | R2 |
| S1-13 | Should | fixed (F1) | Writing place names can replace a sidecar that could not be read | `crates/amb-library/src/places.rs:424-437` | R2 |
| S1-14 | Should | fixed 4d8dc25 | One unreadable photo cancels the whole contact sheet | `crates/amb-library/src/contact.rs:83-91` | R2 |
| S1-15 | Should | reviewed d6ba4ea (2026-12-17-review-3.md) | Two watermark names can overwrite each other, and delete can reach outside the folder | `crates/amb-library/src/watermarks.rs:45` | R2 |
| S1-16 | Should | fixed 18e6090 | The published command schema rejects commands the program accepts | `crates/amb-protocol/src/schema.rs:123-128` | R2 |
| S1-17 | Should | fixed c1875b3 | Text from a command can hold characters XML 1.0 forbids | `crates/amb-protocol/src/convert.rs:159-166` | R2 |
| S1-18 | Should | fixed 25795c5 | Zero f-number counts as "wide open" in Insights | `crates/amb-library/src/insights/advice.rs:338-352` | R2 |
| S1-19 | Should | fixed aa0b18c | The GPX reader accepts positions that are not on Earth | `crates/amb-library/src/gpx.rs:38-44` | R2 |
| S1-20 | Should | fixed aa0b18c | The lens database installer has no size limit on unpacking, and keeps stale files | `crates/amb-library/src/lensdb.rs:137-141` | R2 |
| S2-1 | Must | fixed 902525d | A bulk job stops at the first bad photo, and the page is told nothing changed | `crates/amb-gui/src/commands/library.rs:192-196` | R3 |
| S2-2 | Must | fixed 0843809 | Another writer's snapshots are dropped at the next Save | `crates/amb-gui/src/session/mod.rs:483-500` | R3 |
| S2-3 | Must | fixed 3c47a7f | A size preset or collage template can ask for a picture too big for memory, and the editor aborts | `crates/amb-gui/src/sizes.rs:13` | R3 |
| S2-4 | Should | fixed 4fd0ba5 | The open photo's lens profile goes stale after the lens database is downloaded | `crates/amb-gui/src/session/render.rs:19-31` | R3 |
| S2-5 | Should | fixed 4fd0ba5 | A tiny image or tiny crop panics in the 100% view and poisons the session lock | `crates/amb-gui/src/session/render.rs:237-240` | R3 |
| S2-6 | Should | fixed 1e8419d (Stop button on Clean up and duplicates; Best in bursts has the flag but no button) | Long jobs have no Stop, and a second start runs alongside the first | `crates/amb-gui/src/commands/batch.rs:10-133` | R3 |
| S2-7 | Should | open (part, 1e8419d: Lightroom and batch-export plans are short; All photos paging and Insights reading the catalogue left) | Whole-library payloads cross the IPC in one message | `crates/amb-gui/src/commands/catalog.rs:146-154` | R3 |
| S2-8 | Should | open (part, 4fd0ba5: find dust, Select Object, Remove object are off the lock; Match, Auto, Level and Guide lines still hold it) | Seconds of compute run with the session lock held | `crates/amb-gui/src/commands/select.rs:36` | R3 |
| S2-9 | Should | fixed fc59971 | Keyword edits read the whole catalogue once per keyword and copy `kw::apply` | `crates/amb-gui/src/commands/keywords.rs:22-36` | R3 |
| S2-10 | Should | fixed fc59971, 4fd0ba5, 1e8419d | The commands of this slice have almost no tests | `commands/batch.rs` | R3 |
| S2-11 | Should | fixed 1e8419d | Progress events are sent for every photo, with no throttle | `crates/amb-gui/src/commands/batch.rs:80-82` | R3 |
| S2-12 | Nice | open | A style's Amount is not clamped | `crates/amb-gui/src/commands/styles.rs:81-97` | R3 |
| S2-13 | Nice | open | A folder that can't be watched is silently not watched | `crates/amb-gui/src/commands/library.rs:129-132` | R3 |
| S2-14 | Nice | open | Encoding a preview drops the encoder's error and narrows the size to 16 bits | `crates/amb-gui/src/session/render.rs:533-541` | R3 |
| S2-15 | Nice | open | The same upsert and remove code is written three times, and ids are reused | `crates/amb-gui/src/borders.rs:84-111` | R3 |
| S2-16 | Nice | open | Near-copies in this slice | `commands/batch.rs:24-32` | R3 |
| S3-1 | Must | fixed 4b04090 | The assistant can send your API key to any host | `crates/amb-gui/src/assistant.rs:61-66` | R4 |
| S3-2 | Must | fixed (F2) | One bad field in `settings.json`, or an unplugged drive, wipes the user's settings | `crates/amb-gui/src/config.rs:7-12` | R4 |
| S3-3 | Must | fixed (F2) | Quitting with a failed save loses the open photo's edits without a word | `crates/amb-gui/src/main.rs:245-250` | R4 |
| S3-4 | Must | fixed cb24df6 | Long commands hold the session lock; the window freezes | `crates/amb-gui/src/commands/presets.rs:608-614` | R4 |
| S3-5 | Must | fixed 2309cf7 | The background worker has no panic guard; one odd raw stops it and the Index button for the rest of the session | `crates/amb-gui/src/background.rs:64-99` | R4 |
| S3-6 | Should | fixed 037f9a6 | `preset_submit` reads any file and puts it in a GitHub link | `crates/amb-gui/src/commands/presets.rs:441-461` | R4 |
| S3-7 | Should | fixed 44ee628 | Sharing to the hub has no server-side gate | `crates/amb-gui/src/commands/settings.rs:346-369` | R4 |
| S3-8 | Should | fixed 6e31016 | The background thumbnail fill re-checks the whole library every 30 minutes and retries bad files for ever | `crates/amb-gui/src/background.rs:137-155` | R4 |
| S3-9 | Should | fixed d37bc63 | "Save as preset" silently overwrites a preset of the same name | `crates/amb-gui/src/preset_files.rs:121-129` | R4 |
| S3-10 | Should | fixed d37bc63 | A preview image next to a preset hides the preset; the scan is quadratic | `crates/amb-gui/src/preset_files.rs:375-396` | R4 |
| S3-11 | Should | fixed 90ffc9e | "Apply to many photos" writes a sidecar for a photo that is not there | `crates/amb-gui/src/library.rs:247-257` | R4 |
| S3-12 | Should | fixed 90ffc9e | Smart collections parse the whole catalogue once per folder | `crates/amb-gui/src/library.rs:113-118` | R4 |
| S3-13 | Should | fixed 00ab07c | An assistant request that fails half-way hides the edits it already made | `crates/amb-gui/src/assistant.rs:383` | R4 |
| S3-14 | Should | fixed 2026-12-01 (346413f) | AI-free is set late, inside the config-folder branch | `crates/amb-gui/src/main.rs:175-202` | R4 |
| S3-15 | Should | not a bug: the owner decided 2026-11-30 that the purpose allows it (no pixels changed, no mark written; [design/ai-free.md](../design/ai-free.md)) | In AI-free mode the assistant still uploads the photo to a cloud AI (owner question) | `crates/amb-gui/src/commands/assistant.rs:100-118` | R4 |
| S3-16 | Should | fixed 037f9a6 | Commands that write or open a page-supplied path | `crates/amb-gui/src/commands/collage.rs:186-224` | R4 |
| S3-17 | Nice | fixed (F2) | User-made looks and setups are written in place, and two setup names can share a file | `crates/amb-gui/src/looks/mod.rs:442` | R4 |
| S3-18 | Nice | open | Start-up failures only reach stderr | `crates/amb-gui/src/folder.rs:113-115` | R4 |
| S3-19 | Nice | open | One unreachable folder fails the whole multi-folder grid | `crates/amb-gui/src/library.rs:47-63` | R4 |
| S3-20 | Nice | open | Three copies of parts that exist | see the report | R4 |
| S4-1 | Must | fixed eee27ea | Convert gives two photos the same output name | `crates/amb-ops/src/convert.rs:133-143` | R5 |
| S4-2 | Must | fixed eee27ea | Convert can put the wrong photo's picture into a file | `crates/amb-ops/src/convert.rs:290-297` | R5 |
| S4-3 | Must | fixed 2fdcd4e | A cut-off JPEG counts as done, for ever | `crates/amb-ops/src/convert.rs:135-141` | R5 |
| S4-4 | Must | fixed 3bc86d8 | A merge loads every frame at full size at the same time | `crates/amb-ops/src/merge.rs:90-96` | R5 |
| S4-5 | Must | fixed 89d2d7c | A merge or denoise can overwrite a file it should not, and leaves a half file when it fails | `crates/amb-ops/src/merge.rs:83-89` | R5 |
| S4-6 | Should | fixed 669c41f | Splitting a strip can stop half done and then refuse to run again, and can erase a sidecar it could not read | `crates/amb-ops/src/frames.rs:180-195` | R5 |
| S4-7 | Should | fixed 669c41f | Batch export silently exports without the edit when a sidecar can't be read | `crates/amb-ops/src/render.rs:58-77` | R5 |
| S4-8 | Should | fixed 6647ef6 | One panic in a worker thread kills the whole batch and loses its report | `crates/amb-ops/src/convert.rs:127-148` | R5 |
| S4-9 | Should | fixed 6647ef6 | "Skip existing" skips files made with other export settings | `crates/amb-ops/src/export_batch.rs:334-349` | R5 |
| S4-10 | Should | fixed 6647ef6 | Flat export names depend on which photos are in this run, so a later run can overwrite an earlier one | `crates/amb-ops/src/export_batch.rs:142-153` | R5 |
| S4-11 | Should | fixed 6647ef6 | Batch export drops unreadable subfolders without a word | `crates/amb-ops/src/export_batch.rs:220` | R5 |
| S4-12 | Should | fixed 41f12af | Print: one bad photo cancels the whole PDF, and all pages sit in memory | `crates/amb-ops/src/print.rs:242-258` | R5 |
| S4-13 | Should | fixed f6dabbb | Edit Replay sizes have no limit in `amb` (and so for an agent) | `crates/amb-ops/src/replay.rs:24-25` | R5 |
| S4-14 | Should | fixed be8ebde | Clean up offers photos for the trash that it never looked at | `crates/amb-ops/src/cleanup.rs:234-252` | R5 |
| S4-15 | Should | fixed 5c81da4 | A film roll analysis loads every frame at full size at once, and one bad frame drops the roll | `crates/amb-ops/src/negative.rs:47-49` | R5 |
| S4-16 | Should | fixed be8ebde | "Blurry" in Clean up is measured against the median of whatever list is passed | `crates/amb-ops/src/cleanup.rs:256-258` | R5 |
| S4-17 | Should | fixed d506b9e | Tests missing for the risky paths of this crate | `crates/amb-ops/src/convert.rs` | R5 |
| S4-18 | Nice | open | Slow first phase shows no progress | `crates/amb-ops/src/cleanup.rs:184` | R5 |
| S4-19 | Nice | open | A guard that the other crates have is missing here: file headers | `crates/amb-ops/src/object/tests.rs:1` | R5 |
| S4-20 | Nice | fixed 4ff85011 | Moving an object by a huge distance can overflow | `crates/amb-ops/src/object/remove.rs:346` | R5 |
| S5-1 | Must | fixed 2fdcd4e | An export is written in place, over any file already there | `crates/amb-export/src/lib.rs:631` | R6 |
| S5-2 | Must | fixed 3c47a7f | One export can ask for any picture size, and the process aborts on the allocation | `geometry.rs:234-256` | R6 |
| S5-3 | Must | fixed 6003b0f | Names with letters outside ASCII are cut in the EXIF, and "Copyright only" has nowhere else for them | `exif.rs:56-66` | R6 |
| S5-4 | Should | fixed d506b9e | The smaller copy can leave a file over its limit, and loosens a small limit | `small.rs:186,192,204-213` | R6 |
| S5-5 | Should | fixed 81c4c9c | Nothing tests that "strip location" removes GPS in every format | `exif.rs:378` | R6 |
| S5-6 | Should | fixed d506b9e | Metadata that does not fit is dropped without a word, or fails the whole export | `embed/mod.rs:156-162,181,346` | R6 |
| S5-7 | Should | fixed d506b9e | A bad font or logo is parsed again for every label and every photo | `watermark.rs:171-175` | R6 |
| S5-8 | Should | fixed 81c4c9c | No test exports a tiny photo through the writers | `lib.rs:742` | R6 |
| S5-9 | Nice | fixed 4ff85011 | The AV1 colour patch trusts the header's own size | `embed/avif.rs:346-357` | R6 |
| S5-10 | Nice | fixed 4ff85011 | MP4 sizes and the picture width wrap silently | `video.rs:300-301,326,350,356` | R6 |
| S5-11 | Nice | fixed 4ff85011; its test only shows that nothing crashes, the old code passes it too | `draw_caption` can write past the canvas edge on a very narrow frame | `border.rs:554-566` | R6 |
| S5-12 | Nice | open | A 32-bit TIFF export copies the whole picture twice | `lib.rs:439` | R6 |
| S6-1 | Must | fixed 2026-12-01 (91309eb) | The export tool can overwrite the original photo | `crates/amb-cli/src/mcp.rs:609-634` | R7 |
| S6-2 | Must | fixed 2026-12-01 (e03a7e4) | `list_photos` has no limit, so a big folder breaks it | `crates/amb-cli/src/mcp.rs:636-685` | R7 |
| S6-3 | Must | fixed again f04b3519: a batch goes through the same queue; calls keep the order that matters (Z1-120, Z1-121, Z1-122). History: reopened 1 (R38): a batch still blocks the server and its cancelled call still writes; calls without the same photo lost their order (Z1-120, Z1-121, Z1-122). History: fixed 5494bbd, 08fde9bf, cf01f4cc: calls run on up to 4 workers, those on one photo in order; `notifications/cancelled` stops a child and an edit before it writes | A slow tool call blocks the whole server, and a call the client gave up on still writes later | `crates/amb-cli/src/mcp.rs:34-57` | R7 |
| S6-4 | Must | fixed 2026-12-01 (d5d3704, 12accda) | `--dry-run` is accepted by every command, and many that write ignore it | `crates/amb-cli/src/main.rs:117-129` | R7 |
| S6-5 | Must | fixed 2026-12-01 (346413f) | AI-free switched on after `amb mcp` started is not seen | `crates/amb-cli/src/main.rs:104` | R7 |
| S6-6 | Should | fixed 1cfd6ed | MCP can read or write any path on the disk | `crates/amb-cli/src/mcp.rs:317-323` | R7 |
| S6-7 | Should | fixed 6d0d9dc, 1cfd6ed | Three copies of "change a photo's info", and they disagree | `crates/amb-cli/src/mcp.rs:687-735` | R7 |
| S6-8 | Should | fixed 6d0d9dc | `duplicates --stack` can join unrelated photos, and `--reject` overwrites the user's flags | `crates/amb-cli/src/organise.rs:307-326` | R7 |
| S6-9 | Should | fixed 6de6d0d | A typo in a photo name creates an orphan sidecar | `crates/amb-cli/src/edit.rs:69-97` | R7 |
| S6-10 | Should | fixed 36a87b1 | `amb place --guess` writes guessed places as facts | `crates/amb-cli/src/places.rs:125-131` | R7 |
| S6-11 | Should | fixed d4cc5ba | A flag's value can be the next flag | `crates/amb-cli/src/main.rs:264-271` | R7 |
| S6-12 | Should | fixed 1cfd6ed | One panic, one bad byte or a closed stderr ends the MCP server | `crates/amb-cli/src/mcp.rs:37` | R7 |
| S6-13 | Should | fixed 913dc29 | Renaming a keyword over 100k photos is quadratic, and stops half-way | `crates/amb-cli/src/keywords.rs:109-119` | R7 |
| S6-14 | Should | fixed d56267d (the full table guard of the report is not written: only the changed commands are run) | `--json` output differs from the text, and the guard doesn't see it | `crates/amb-cli/src/library.rs:201-217` | R7 |
| S6-15 | Should | fixed 2026-11-30 (common::production_lines) | The size and "may only fall" guards stop reading at the first `#[cfg(test)]`, so big files pass | `crates/amb-cli/tests/code_size.rs:56-67` | R7 |
| S6-15b | Should | fixed 2026-12-12 (effects/vignette.rs) | Split `crates/amb-engine/src/effects.rs`: about 984 production lines, past 800, hidden by the old count (on `OVER_BUDGET`) | `crates/amb-engine/src/effects/` | R7 |
| S6-15c | Should | reviewed 483a195 (2026-12-17-review-1.md) | `main` in `crates/amb-gui/src/main.rs` is 173 lines, past 150, hidden by the old count (on `LONG_FUNCTIONS`): split it into helpers | `crates/amb-gui/src/main.rs` | R7 |
| S6-16 | Should | fixed a20bbab, 1cfd6ed | Missing tests on the paths an agent can reach | `crates/amb-cli/tests/mcp.rs` | R7 |
| S6-17 | Should | reviewed c906efd, 3f70244 (2026-12-18-review-8.md). Earlier: GPX match 36a87b1; reopened 1 (2026-12-17-review-3.md) for Z1-38 and Z1-39; the editor's one-page `render` keeps its own loop (decided: explicit placements, one page). Left: Z1-92, Z1-93 | Logic that lives in the CLI but belongs in a library | `crates/amb-cli/src/library.rs:9-131` | R7 |
| S6-18 | Should | fixed 165d089 | `amb plugin build` runs the plugin's own code, outside the sandbox | `crates/amb-cli/src/plugin.rs:155-180` | R7 |
| S6-19 | Nice | open | Near-copies to merge | `crates/amb-cli/src/mcp.rs:485-558` | R7 |
| S6-20 | Nice | open | Two small ones. | `crates/amb-cli/src/share.rs:27-42` | R7 |
| S7-1 | Must | fixed (F3b) | A deeply nested XMP file crashes the editor every time it is read | `crates/amb-presets/src/xmp.rs:160-242` | R8 |
| S7-2 | Must | fixed (F3b) | A long search query hangs the program | `crates/amb-ai/src/search.rs:348-414` | R8 |
| S7-3 | Should | fixed f520e8f | The user's own model can be added for a task whose code assumes a shape, and then panics | `crates/amb-ai/src/store.rs:289-350` | R8 |
| S7-4 | Should | fixed f520e8f | A custom model's description file on disk is trusted | `crates/amb-ai/src/store.rs:38-54` | R8 |
| S7-5 | Should | fixed f520e8f | The user's own ONNX file has no size cap and no panic guard when it loads | `crates/amb-ai/src/store.rs:289-359` | R8 |
| S7-6 | Should | fixed f520e8f | After a failed model load, "install it first" stays for 5 minutes even after it is installed | `crates/amb-ai/src/model.rs:617-650` | R8 |
| S7-7 | Should | fixed f520e8f | AI Remove and Select Object keep results from the model you switched away from | `crates/amb-ai/src/remove.rs:336-345` | R8 |
| S7-8 | Should | reviewed 09c74fc (2026-12-17-review-3.md) (the model file; the archive's files are Z1-33; left-over `.part` files are Z1-41) | A model counts as installed by its file size only, and two programs share one temp name | `crates/amb-ai/src/store.rs:27-36` | R8 |
| S7-9 | Should | fixed 0180c68 | The XMP writer still writes files other readers reject or change, beyond S1-1 and S1-17 | `crates/amb-presets/src/xmp_writer.rs:15-27` | R8 |
| S7-10 | Should | fixed (F3a) | A setting written as `nan` or `inf` reaches the render | `crates/amb-presets/src/value.rs:34` | R8 |
| S7-11 | Should | fixed f520e8f | Install and unpack have no tests for the paths that matter | `crates/amb-ai/src/tests.rs` | R8 |
| S7-12 | Nice | open | The zip reader allocates and inflates by the header's size | `crates/amb-ai/src/archive.rs:140-142` | R8 |
| S7-13 | Nice | open | Small JSON files in the models folder are written in place and read leniently | `crates/amb-ai/src/store.rs:76-80` | R8 |
| S7-14 | Nice | fixed 4ff85011, without a test (it needs a model) | AI Denoise computes `w - ox` before it checks the size | `crates/amb-ai/src/denoise.rs:216-220` | R8 |
| S7-15 | Nice | fixed d458aea7 | The preset reader reads each preset file twice | `crates/amb-presets/src/lib.rs:280-285` | R8 |
| S7-16 | Nice | open | The preset report calls a mask "AI" because of a name the user typed | `crates/amb-presets/src/report.rs:73-90` | R8 |
| S7-17 | Nice | open | Select Object loads one decoder for each number of points and keeps them all | `crates/amb-ai/src/objects.rs:110-117` | R8 |
| S8-1 | Must | fixed 47ff818 | The hub sync script can write outside its folder | `tools/sync-hub.py:45` | R9 |
| S8-2 | Must | fixed 93fd9bc | An effect plugin can run for hours: the "one billion instructions" limit is per call, and an export makes thousands of calls | `crates/amb-plugin/src/effect.rs:142-168` | R9 |
| S8-3 | Should | fixed d39607f | Fuji recipe "DR200 (ISO 400+)" becomes DR400 | `crates/amb-plugin/src/fuji.rs:320-323` | R9 |
| S8-4 | Should | fixed d39607f | "Monochrome Color: WC +2 & MG -1" is read as Color Chrome | `crates/amb-plugin/src/fuji.rs:349` | R9 |
| S8-5 | Should | fixed 7bea092 | A folder can make the editor run built-in native code with its own manifest | `crates/amb-plugin/src/native.rs:16-24` | R9 |
| S8-6 | Should | fixed 7bea092 | A whole-photo plugin effect fails with an unclear error on any photo over about 4 MP | `crates/amb-plugin/src/effect.rs:119-139` | R9 |
| S8-7 | Should | partly fixed 2a25244: tilt-shift only; paint cap and glitch streak taps open (their folders are not on card F31) | The export does not look like the preview for big photos | `plugins/tilt-shift/src/lib.rs` | R9 |
| S8-8 | Should | fixed 7bea092 | The native-against-wasm test compares only default parameters | `crates/amb-plugin/src/tests.rs:347-397` | R9 |
| S8-9 | Should | partly fixed abbae8b: tooltip names the command; install list and `isTripPlugin` (tools/trip.js) open (files not on card F31) | A task plugin can bind a button to any editor action, with no prompt | `crates/amb-gui/ui/core/tasks.js:51-54` | R9 |
| S8-10 | Should | fixed 3536a61 | The Lightroom plug-in changes the user's open catalogue and photo without asking | `tools/lightroom-kit/ambrotype-kit.lrplugin/RunSession.lua:90-98` | R9 |
| S8-11 | Should | fixed 3536a61 | `make-kit.sh` deletes before it checks its arguments | `tools/lightroom-kit/make-kit.sh` | R9 |
| S8-12 | Nice | fixed 0037315e | `film-r.sh` trusts file names from the network | `tools/film-r.sh:19-24` | R9 |
| S8-13 | Nice | open | The SDK casts a byte buffer to `f32` | `crates/amb-plugin-sdk/src/lib.rs:400-404` | R9 |
| S8-14 | Nice | fixed 0037315e | `docs/ai/plugins.md` says Film recipe uses `photo-info`; it does not | `plugins/film-recipe/plugin.json` | R9 |
| S8-15 | Nice | fixed 4ff85011 | A `wasm` name like `C:x.wasm` passes the manifest check | `crates/amb-plugin/src/manifest.rs:344-352` | R9 |
| E1-1 | Must | fixed (F13a) | A broken ICC profile or colour matrix crashes the loader | `crates/amb-color/src/matrix.rs:147` | R10 |
| E1-2 | Must | fixed (F3a) | A crop with huge edges asks for an unbounded picture | `crates/amb-engine/src/crop.rs:455-493` | R10 |
| E1-3 | Must | fixed (F13a) | A linear DNG can hang the loader through a gain map's plane count | `crates/amb-engine/src/dng_opcodes.rs:216-222` | R10 |
| E1-4 | Should | fixed (F3a) | A white balance of 0 K, a negative value or a tiny one gives a NaN or absurd white point | `crates/amb-color/src/temperature.rs:537-553` | R10 |
| E1-5 | Should | fixed (F3a) | One NaN or infinite curve point turns the whole tone curve into NaN | `crates/amb-engine/src/curve.rs:280-317` | R10 |
| E1-6 | Should | fixed (F13a) | DNG opcode numbers are never checked for sense | `crates/amb-engine/src/dng_opcodes.rs:62-83` | R10 |
| E1-7 | Should | fixed 727babc (cap was already in place from F3b; test added) | A brush stroke from a file has no dab cap and a slow inner loop | `crates/amb-engine/src/brush.rs:97-132` | R10 |
| E1-8 | Should | fixed c2e92c4 (+ c87f285, 36633e6) | The same plane helpers are written three times | `crates/amb-engine/src/dehaze/filters.rs:10-36` | R10 |
| E1-9 | Nice | fixed 0037315e | A typo in a calibration file is silently ignored | `crates/amb-engine/src/calibration.rs:213-240` | R10 |
| E1-10 | Nice | fixed 0037315e | Dehaze's blur radius is not capped like Detail's | `crates/amb-engine/src/dehaze/mod.rs:298-300` | R10 |
| E1-11 | Nice | fixed 4ff85011 | `soft_proof` panics on a buffer whose length is not a multiple of 3 | `crates/amb-color/src/space.rs:175` | R10 |
| E1-12 | Nice | fixed 0037315e | `Image::from_fn` with width 0 panics; `Image::new` multiplies unchecked | `crates/amb-engine/src/buffer.rs:126-149` | R10 |
| E1-13 | Nice | open | Luminance noise reduction keeps about 7 full-size planes alive at once | `crates/amb-engine/src/detail/luminance_nr.rs:335-376` | R10 |
| E2-1 | Must | fixed d4b5776 | A focus stack holds every photo in memory at once | `crates/amb-engine/src/focus.rs:89-114` | R11 |
| E2-2 | Must | fixed 013ec75 | A scratch line with coordinates outside the photo hangs, and holds the photo's lock | `crates/amb-engine/src/dust.rs:620-649` | R11 |
| E2-3 | Must | fixed (F3a) | A crop in a sidecar can ask for a picture of any size | `crates/amb-engine/src/lens/camera.rs:231` | R11 |
| E2-4 | Must | fixed 892201b | A flat-field profile with sizes that overflow passes the check, then panics when used | `crates/amb-engine/src/flat_field.rs:157-165` | R11 |
| E2-5 | Must | fixed (F3a) | Lens and Defringe numbers from a sidecar are not clamped, so one number can hang a render or fill it with infinity | `crates/amb-engine/src/lens/defringe.rs:7-17` | R11 |
| E2-6 | Should | fixed 727babc | Highlight rebuild gives up quietly when a ring pixel has a channel at or below zero | `crates/amb-engine/src/highlights.rs:94-96` | R11 |
| E2-7 | Should | fixed b8e941d | Two copies made at the same moment get the same file name | `crates/amb-engine/src/lib.rs:154-157` | R11 |
| E2-8 | Should | reviewed 991877bc (2026-12-20-review-10.md), with Z1-101 fixed after. The folder listing is cached in `virtual_copy_of` itself, keyed by the folder's mtime, so every caller shares it; `RawNamesCache` is gone | Finding the virtual copies of a folder reads the folder again for each copy | `crates/amb-engine/src/lib.rs:100-128` | R11 |
| E2-9 | Should | reviewed 2d69407 (2026-12-18-review-6.md) | The dust search keeps about 44 bytes of working data per pixel alive | `crates/amb-engine/src/dust/mod.rs:149-176` | R11 |
| E2-10 | Nice | open | Tests missing for the edge cases above. | `dust::line` | R11 |
| E2-11 | Nice | fixed 0037315e | One non-finite pixel spoils a whole block after any blur | `crates/amb-engine/src/filters.rs:38-45` | R11 |
| E2-12 | Nice | fixed 0037315e | `gaussian_plan(f32::INFINITY)` overflows and disagrees with `gaussian_reach` | `crates/amb-engine/src/filters.rs:71-77` | R11 |
| E2-13 | Nice | open | Fade Restoration does about 9 `log10`/`powf` calls per pixel in f64 | `crates/amb-engine/src/fade.rs:176-194` | R11 |
| E2-14 | Nice | fixed 0037315e | Calibration constants are not checked, and two can divide by zero or loop for ever | `crates/amb-engine/src/lens/ca.rs:116-117` | R11 |
| E2-15 | Nice | fixed 0037315e | A zero-width window underflows the warp grid | `crates/amb-engine/src/lens/warp.rs:149-150` | R11 |
| E2-16 | Nice | fixed 0037315e | `apply_vignette_in` panics if the tile reaches past the frame | `crates/amb-engine/src/effects/vignette.rs` | R11 |
| E3-1 | Must | fixed b34bd0fa (Z1-3); the strokes of one brush part: Z1-18 | A sidecar can hang or crash the editor with a long mask list | `mask/mod.rs:371-383` | R12 |
| E3-2 | Must | fixed (F3b) | A strip's frame count has no limit | `negative/frames.rs:161-172` | R12 |
| E3-3 | Should | reviewed 0d27206 (2026-12-18-review-6.md) | Empty masks still cost a full-frame pass each, and the effect code is written five times | `mask/apply.rs:121-136` | R12 |
| E3-4 | Should | fixed (F3b) | A LUT file can carry NaN or infinity, and it ends up in the picture | `lut.rs:41-51` | R12 |
| E3-5 | Should | fixed c5a3e1c | Colour masks lose their colour when the crop removes the sample point | `mask/geometry.rs:288-309` | R12 |
| E3-6 | Should | fixed c5a3e1c (error in `Globals.notes`; no program shows it yet) | Subject and Sky maps can swap places after a model error | `mask/geometry.rs:190-250` | R12 |
| E3-7 | Should | reviewed 206587f (2026-12-18-review-6.md) | Colour cast removal is quadratic in the number of colours and written twice | `negative/cast.rs:107-121` | R12 |
| E3-8 | Should | fixed 8f5bd7e (checked after decode; amb-ops decodes first) | An HDR merge has no frame limit | `merge.rs:114-133` | R12 |
| E3-9 | Should | fixed baf55ad | The parsers and edge cases of this slice have almost no tests | `lut.rs:316-338` | R12 |
| E3-10 | Nice | open | The reference's alignment pictures are rebuilt for every other frame | `merge.rs:148-156` | R12 |
| E3-11 | Nice | fixed 0037315e | One non-finite pixel makes a whole look NaN | `matching/stats.rs:109-144` | R12 |
| E3-12 | Nice | open | The LUT cache never lets go of a table | `lut.rs:228-250` | R12 |
| E3-13 | Nice | open | Block averaging drops the right and bottom remainder | `math.rs:280-290` | R12 |
| E3-14 | Nice | open | Plane copies in the soften branch are single-threaded | `mask/apply.rs:435-441` | R12 |
| E3-15 | Nice | open | Curve masks and the overlay copy their plane | `mask/apply.rs:128-134` | R12 |
| E5-1 | Must | fixed (F13a) | A raw with a crop or active area outside the picture panics our loader | `crates/amb-engine/src/raw/mod.rs:299-331` | R13 |
| E5-2 | Must | fixed (F13a) | A panic inside a decoder library is never caught | `raw/mod.rs:88` | R13 |
| E5-3 | Must | fixed bf4d1fd7 (Z1-1); LJPEG tiles and other raws' reserve: Z1-19, Z1-20 | A picture's size is checked nowhere before it is decoded | `raster.rs:31-50` | R13 |
| E5-4 | Must | fixed (F13b) | A sidecar with many spots hangs the render; every spot copies the whole photo | `retouch/mod.rs:88-126` | R13 |
| E5-5 | Should | fixed b85d5af | A white level that is not above the black level gives a NaN or all-black picture | `raw/mod.rs:97-115` | R13 |
| E5-6 | Should | fixed b85d5af | A damaged camera profile can put NaN or infinity into every pixel | `profile.rs:330` | R13 |
| E5-7 | Should | reviewed 7823f30 (2026-12-18-review-9.md) | The first profile lookup reads and parses every `.dcp` under a lock | `profile.rs:719-726` | R13 |
| E5-8 | Should | reviewed 75f2bfa, 5e00fc7 (2026-12-18-review-9.md) | Effect plugins allocate for every pixel and run on one thread | `plugin_effects.rs:236-279` | R13 |
| E5-9 | Should | fixed b85d5af (cap already existed as MAX_EFFECTS = 64; unknown `where` now a note) | The effects list has no cap, and a misspelt `where` quietly applies the effect everywhere | `plugin_effects.rs:115-120` | R13 |
| E5-10 | Should | fixed b85d5af | A very thin picture gives a zero-size copy or a panic, and the code exists twice | `raw/mod.rs:373-398` | R13 |
| E5-11 | Should | fixed d2ce930 | Retouch edges and the decoders have no tests | `retouch/tests.rs` | R13 |
| E5-12 | Nice | fixed 4ff85011 | `rolloff::apply` turns the picture to NaN for a NaN amount | `rolloff.rs:286-290` | R13 |
| E5-13 | Nice | fixed 0037315e | Locks that panic or give up when poisoned | `plan.rs:337` | R13 |
| E5-14 | Nice | open | Upright can be solved again for every tile | `plan.rs:188` | R13 |
| E5-15 | Nice | open | `stats::measure` repeats `stats::lab` | `stats.rs:56-65` | R13 |
| E5-16 | Nice | open | The heal's correction samples the donor three times per band pixel | `retouch/heal.rs:240-250` | R13 |
| E4-1 | Must | fixed (F13b) | A sidecar or preset can make the editor read an endless file, or run any number of effects | `crates/amb-engine/src/pipeline/settings/from_settings.rs:213-234` | R14 |
| E4-2 | Should | fixed d0cc3a1 | Negative readouts read the scan without its flat-field when the photo is not cropped or lens-corrected | `crates/amb-engine/src/pipeline/readout.rs:29-32` | R14 |
| E4-3 | Should | reviewed 1b09e1c (2026-12-18-review-6.md) | A flat-field copies the whole scan three times per render, and again for every colour-range sample | `crates/amb-engine/src/pipeline/camera.rs:232-236` | R14 |
| E4-4 | Should | fixed b90057f | `write_srgb` is dead code that would write badly, and `srgb_oetf` copies a function that exists | `crates/amb-engine/src/output.rs:13-20, 36-68` | R14 |
| E4-5 | Should | fixed d0cc3a1 | A partly set group of settings is dropped without a word | `crates/amb-engine/src/pipeline/settings/from_settings.rs:337-362, 385-387` | R14 |
| E4-6 | Should | reviewed 3157785 (2026-12-18-review-6.md) | The panorama writes the whole cropped canvas in one array, and its cap counts pixels, not bytes | `crates/amb-engine/src/pano/render.rs:91, 262-265, 507` | R14 |
| E4-7 | Should | fixed ffa20ae | Tests are missing for the paths above and for the readouts | `crates/amb-engine/src/negative/tests.rs` | R14 |
| E4-8 | Nice | open | Three per-pixel stages do many `powf`, `log10` and `exp` calls | `crates/amb-engine/src/negative/mod.rs:654-666` | R14 |
| E4-9 | Nice | open | Panorama cost grows with the square of the frame count, and nothing checks the frame set | `crates/amb-engine/src/pano/align.rs:176-179, 443-449` | R14 |
| E6-1 | Must | fixed 4f7278d | A GPU error in the editor preview freezes the photo for good | `crates/amb-gui/src/session/render.rs:112` | R15 |
| E6-2 | Should | fixed ed1e574 | Big convolutions and matrix products overflow the dispatch size | `crates/amb-gpu/src/nn/session.rs:319-327` | R15 |
| E6-3 | Should | fixed 7c93c5d | The memory estimate misses stages, and one failure turns the GPU off for the session | `crates/amb-gpu/src/full.rs:19-26` | R15 |
| E6-4 | Should | fixed 7c93c5d | One NaN or infinite pixel disables the GPU for the whole session | `crates/amb-gpu/src/full.rs:96-100` | R15 |
| E6-5 | Should | fixed a1430ef | GPU smoothstep differs from the CPU's when the edges meet or cross | `crates/amb-gpu/src/shaders/common.wgsl:9-12` | R15 |
| E6-6 | Should | fixed 5aba11f | Two of the engine tests write the same file at the same time | `crates/amb-engine/tests/synthetic_roundtrip.rs:9-20` | R15 |
| E6-7 | Should | reviewed b9797eb (2026-12-17-review-1.md) | The GPU tests pass when there is no GPU | `crates/amb-gpu/src/device.rs:297-305` | R15 |
| E6-8 | Should | open: needs noise tables measured on the small copy and passed into both noise stages (engine detail, plan, GPU kernels); its own card | Tiled exports measure the noise per tile | `crates/amb-gpu/src/full.rs:143-154` | R15 |
| E6-9 | Should | fixed ed1e574 | Some AI layers give wrong answers silently | `crates/amb-gpu/src/shaders/nn.wgsl:84,121,517-519` | R15 |
| E6-10 | Nice | open | X-Trans: negative remainders in the first tile | `crates/amb-engine/src/xtrans.rs:259` | R15 |
| E6-11 | Nice | fixed 0037315e | X-Trans: images 12 and 13 pixels wide or high | `xtrans.rs:59-61` | R15 |
| E6-12 | Nice | open | Every render allocates and clears all its buffers again | `crates/amb-gpu/src/device.rs:111-144` | R15 |
| E6-13 | Nice | open | The NN session never gives memory back until it ends | `crates/amb-gpu/src/nn/session.rs:21-23` | R15 |
| E6-14 | Nice | fixed 0037315e (no test) | `Kernel::dispatch` panics on zero items | `crates/amb-gpu/src/device.rs:270-273` | R15 |
| E6-15 | Nice | open | Dust bench appends forever and checks nothing | `crates/amb-engine/tests/dust_bench.rs:148-166` | R15 |
| E6-16 | Nice | fixed 0037315e | The GPU doc says OpenGL works, the code does not ask for it | `crates/amb-gpu/src/device.rs:30-33` | R15 |
| E7-1 | Must | fixed (F13b) | A deeply nested profile file kills the program | `crates/amb-lens/src/xml.rs:116-173` | R16 |
| E7-2 | Must | fixed (F13b) | Profile files have no size or count limit | `crates/amb-lens/src/lcp.rs:141` | R16 |
| E7-3 | Must | fixed 7bd99df, 57129db | A profile can hold numbers that blank, mirror or fold the photo, and nothing checks them | `crates/amb-lens/src/lcp.rs:105-129` | R16 |
| E7-4 | Should | fixed db2f327 | A different generation of a lens gets the old one's profile | `crates/amb-lens/src/names.rs:552-575` | R16 |
| E7-5 | Should | reviewed 403d3d2 (2026-12-18-review-6.md) | Every photo can re-read the whole Adobe profile folder | `crates/amb-lens/src/lcp.rs:641-650` | R16 |
| E7-6 | Should | open: needs the camera body's full sensor size in pixels, which neither the raw metadata nor lensfun gives | The crop factor is the camera's, not the picture's | `crates/amb-lens/src/lensfun.rs:299-303` | R16 |
| E7-7 | Should | fixed db2f327 | A zoom outside its calibrated range gets the nearest entry, at any distance | `crates/amb-lens/src/interp.rs:292-297` | R16 |
| E7-8 | Should | reviewed b9797eb (2026-12-17-review-1.md) | The GPU warp's "beyond the horizon" branch is never compared with the CPU, and the GPU tests can pass without a GPU | `crates/amb-gpu/src/warp.rs:396-526` | R16 |
| E7-9 | Should | fixed cab1aff | The synthetic dust "curved hair" is half straight | `crates/amb-testkit/src/patterns.rs:286` | R16 |
| E7-10 | Nice | open | A named profile that is broken silently falls back to another | `crates/amb-lens/src/lib.rs:88-96` | R16 |
| E7-11 | Nice | fixed 422ecdd9 (each folder is read once, by its real path) | A symlink loop can fan out | `crates/amb-lens/src/lcp.rs:667-687` | R16 |
| E7-12 | Nice | fixed 422ecdd9 | `Distortion::Knots` can panic in `Display` | `crates/amb-lens/src/model.rs:507` | R16 |
| E7-13 | Nice | open | Stale text and names in the testkit | `crates/amb-testkit/src/lib.rs:32` | R16 |
| E7-14 | Nice | fixed 0037315e | The DNG writer clips quietly | `crates/amb-testkit/src/dng.rs:159-163` | R16 |
| E7-15 | Nice | open | Dead and pass-through code | `crates/amb-lens/src/lib.rs:65-68` | R16 |
| L3 | Should | reviewed 2e239536 (2026-12-17-review-2.md) | CI's Linux "UI test" step times out after 15 minutes on `main`: each of the 41 scripts takes about 30 s, so the suite needs about 20 minutes. Find why each script takes 30 s (an exit that waits on a timeout?) before raising the step's limit | `.github/workflows/` | L |
| L4 | Should | reviewed 2e239536 (2026-12-17-review-1.md) | `darkroom.js` fails about half its runs on `main` (3 of 4 on 9029f06, 1 of 4 with F19–F23): a render that lands while a resting pointer's probe is out bumps `darkroom.seq` in `darkroomRefresh`, so the probe's answer is dropped and the zone and density never show until the pointer moves again. Also a real fault for people: after an edit, the line under a still pointer goes blank. Fix: keep the resting point (`darkroom.at`) and let `darkroomRefresh` read with it | `crates/amb-gui/ui/develop/darkroom.js:63-77`, `:127-143` | L |
| L5 | Should | reviewed 2e239536 (2026-12-17-review-2.md) | `retouch.js` fails on `main` (9029f06) every run: a click with Remove chosen makes no spot within 30 s ("timed out waiting for the Remove spot"). Also `glitch.js` and `trippy.js` stopped without a result in a full suite run under a 300 s limit, and passed alone | `crates/amb-gui/tests/ui/retouch.js:74-80` | L |
| L6 | Should | fixed d900dd7e: every `amb` command opens the catalogue through `organise::open_catalog_at`, which prints the notice | A damaged catalogue is moved aside without a word by every `amb` command but `amb library` (F19 prints `Catalog::damaged_notice()` only there and in the editor): `amb search`, `amb places`, `amb organise` and the catalogue reads in `library.rs` don't say it | `crates/amb-cli/src/search.rs:44`, `places.rs:104`, `organise.rs:64`, `library.rs:711` | L |
| L7 | Should | open | Tests from F19–F23 never run against the old code (new function or new signature): F19 list files (roots, Lightroom list, collections), damaged catalogue, import Move hash check; F20 flat-field sizes and gains, GPU preview refusal (`FAILED` set by hand, the panic path not reached); F21 `frames_fit`, focus holding two frames, `MAX_FRAMES`; F22 `f22.js` path lookup, Map and reset-look steps, and the theme CSS test; F23 `child.rs` tests | the tests named | L |
| L8 | Should | fixed 422ecdd9: limits set from lensfun's own data | F20's lens check `sane()` covers distortion samples only, not TCA or vignetting ones, and takes a 3:2 frame for an ACM profile's corner radius | `crates/amb-lens/src/model.rs` (`sane`) | L |
| L9 | Should | fixed fe2ad49 | Split `crates/amb-engine/src/dust.rs`: 799 production lines of 800 after F20, so the next change to it fails `code_size`; split along its sections first (codestyle §11) | `crates/amb-engine/src/dust.rs` | L |
| L10 | Should | fixed c48a3301: a rendered image's size comes from its header (`raster::size`). A file whose size still can't be read counts nothing | The HDR and panorama memory guard (S4-4) counts nothing for a photo whose size `raw_size` can't read (a `shortcut:` comment): a set of such files is never refused early | `crates/amb-ops/src/merge.rs:45` | L |
| L11 | Should | fixed a2e15cd6: the counting allocator has a test program of its own; the GPU refusal test no longer sets `FAILED` | Test hygiene: F21 installs a `#[global_allocator]` for the whole `amb-engine` test binary (it counts only on the test thread while a flag is set), and F20's GPU test sets and clears the global `FAILED` flag that the other GPU tests in that binary read, so they can take the CPU path while it runs | `crates/amb-engine/src/focus.rs` tests, `crates/amb-gpu/src/full.rs` tests | L |
| L12 | Should | open | A cloud session started outside the repo folder doesn't run `.claude/hooks/session-start.sh`: GTK is missing and clippy on `amb-gui` fails (`gdk-3.0.pc` not found). Run `CLAUDE_CODE_REMOTE=true bash .claude/hooks/session-start.sh` by hand (now in recipes.md) | `.claude/hooks/session-start.sh` | L |
| L13 | Should | reviewed 3cd1ae57 (2026-12-21-review-12.md). History: fixed 3cd1ae57 (`presets_allowed` runs `mcp_paths::allowed` on every `apply_preset` path); review 12 passed: absolute, relative, `..`, a symlink out, `@amount`, a JSON object are refused, and the test fails without the check. An agent can no longer apply a preset from the user's presets folder without `AMB_MCP_ANY_PATH=1`, as `render_preview` already did. Z1-107 is the same hole through `amb:LUT` | MCP `edit_photo`'s `apply_preset` path (JSON `path`, or `preset:PATH` in `do`) skips `mcp_paths::allowed`: an agent can load develop settings from any XMP, lrtemplate or JPEG-with-XMP on disk (no pixels, no file text in errors). Found by the security review of 2026-12-15 | `crates/amb-protocol/src/state/plan.rs:217` | lead |
| A21-1 | Must | fixed 1871f6f | A photo with a garbled capture date crashes every smart collection that has a date rule | `crates/amb-library/src/smart.rs:186-191` | R17 |
| A21-2 | Must | fixed 64537a6, checked on a real catalogue 2026-12-04 | After Lightroom touches its catalogue, Ambrotype's edits on linked photos are hidden and then overwritten | `crates/amb-library/src/lightroom.rs:274-281` | R17 |
| A21-3 | Must | fixed 25c22e0 | A damaged catalogue file is never repaired; the editor loses its saved data each session and `amb` stops working | `crates/amb-library/src/catalog/mod.rs:206-215,228-238` | R17 |
| A21-4 | Must | fixed faccfad | A list file that can't be read counts as empty, and the next add writes over it | `crates/amb-library/src/roots.rs:33-39,56-78` | R17 |
| A21-5 | Must | fixed 866415d | Import "Move" deletes the card's originals after a check that checks nothing | `crates/amb-library/src/import/run.rs:48-52,138-151` | R17 |
| A21-6 | Should | fixed cfd1d96 | Protected or read-only originals can't be imported | `crates/amb-library/src/import/run.rs:48-63` | R17 |
| A21-7 | Should | fixed cfd1d96 | One unreadable folder on the card cancels the whole import plan | `crates/amb-library/src/import/source.rs:24-41` | R17 |
| A21-8 | Should | fixed 338690b | An unreadable subfolder makes the index forget its photos and call the folder "whole" | `crates/amb-library/src/folder.rs:218-226` | R17 |
| A21-9 | Should | fixed cfd1d96, 338690b | A folder link that points up multiplies photos or hangs the index | `crates/amb-library/src/folder.rs:213` | R17 |
| A21-10 | Should | fixed cfd1d96 | Two imports at once damage each other | `crates/amb-library/src/import/run.rs:25-31,43-47,68-71` | R17 |
| A21-11 | Should | reviewed cd3cd0c, b0383d8 (2026-12-17-review-4.md) | Search and smart collections answer from rows that may be old, and the header says they can't be | `crates/amb-library/src/catalog/mod.rs:7-10,441-447,451-481` | R17 |
| A21-12 | Should | reviewed cd3cd0c (2026-12-17-review-4.md) | A change to the saved record's shape silently blanks old rows | `crates/amb-library/src/catalog/mod.rs:35,369,476` | R17 |
| A21-13 | Should | reviewed a063090 (2026-12-17-review-4.md) | The catalogue lock is held while files are stat-ed | `crates/amb-library/src/catalog/prints.rs:29-53,57-76,82-110,113-131` | R17 |
| A21-14 | Should | reviewed 1f8cc5f (2026-12-18-review-7.md) | Reopening a Lightroom catalogue blocks every sidecar read, and keeps all their text in memory | `crates/amb-library/src/lightroom.rs:105-107,250-271,274-285` | R17 |
| A21-15 | Should | reviewed cc30211 (2026-12-17-review-3.md) (its tests don't hold part (a): Z1-40) | The catalogue backup is weaker than it looks | `crates/amb-library/src/safety/backup.rs:249-288` | R17 |
| A21-16 | Should | fixed 338690b | Verify and backup checks skip the raw's JPEG and the sidecars | `crates/amb-library/src/safety/mod.rs:62-92` | R17 |
| A21-17 | Should | fixed fd5e887 (styles; a flat-field profile stores no name to compare, so its slug is its name and it is unchanged) | Two different style names can overwrite each other | `crates/amb-library/src/styles.rs:563-575` | R17 |
| A21-18 | Should | fixed fd5e887 | A keyword path with 100,000 parts overflows the stack | `crates/amb-library/src/keywords/mod.rs:26-32,292-300,305-337` | R17 |
| A21-19 | Should | fixed 93830cd | A very long setting name hangs the error message | `crates/amb-protocol/src/catalog.rs:185-221,252-265` | R17 |
| A21-20 | Should | fixed fd5e887 | AI-free mode reads "off" when there is no settings folder | `crates/amb-library/src/ai_free.rs:13-20` | R17 |
| A22-1 | Must | fixed f8ca91c | `amb edit` and the MCP `edit` tool never save a snapshot-only change | `crates/amb-protocol/src/edit.rs:55-56` | R18 |
| A22-2 | Must | fixed (F3b) | `set_param` can write masks and spots as raw data and skips every mask and spot check | `state/plan.rs:15-20` | R18 |
| A22-3 | Must | fixed d458aea7 (Z1-2) | `apply_preset` opens any path an agent names, with no file-type or size check | `crates/amb-presets/src/lib.rs:129-148` | R18 |
| A22-4 | Should | fixed aa092ee | An AI Remove spot that has a source point is not counted as AI | `crates/amb-presets/src/ai_free.rs:159-160` | R18 |
| A22-5 | Should | reviewed 497884e, 9cdd61d (2026-12-17-review-3.md) | A3, worse than written: the editor saves foreign metadata from a stale copy, and nobody checks the file before the write | `crates/amb-gui/src/session/mod.rs:469-476` | R18 |
| A22-6 | Should | fixed 1a2b690 | The undo history in memory has no cap, and every command copies all of it | `state/mod.rs:67` | R18 |
| A22-7 | Should | fixed 1a2b690 | `save_snapshot` over an existing name destroys the old snapshot with no undo | `state/snapshots.rs:38-42` | R18 |
| A22-8 | Should | fixed 1a2b690 | Snapshots have no count or size limit and sit outside the history budget | `state/snapshots.rs:23-50` | R18 |
| A22-9 | Should | fixed 0180c68 | XML-illegal characters go into the sidecar unchanged: S1-17 is wider than written | `crates/amb-presets/src/xmp_writer.rs:15-27` | R18 |
| A22-10 | Should | fixed 1a2b690 | Undo and redo apply the stored history without checking it | `state/files.rs:27-48` | R18 |
| A22-11 | Should | fixed b234fb2, 93d988c | `read_info` treats an empty element as an open one | `sidecar/read.rs:66-90` | R18 |
| A22-12 | Should | fixed aa092ee, 74c590b (the two-writers test is F26) | The data-loss and untrusted-input paths of this crate have no tests | `tests/protocol.rs` | R18 |
| A22-13 | Nice | fixed 4ff85011 | A foreign attribute with an unknown entity makes every save of that sidecar fail | `sidecar/write.rs:377` | R18 |
| A22-14 | Nice | open | The undo history stores the full local path of a preset in the sidecar | `command.rs` | R18 |
| A22-15 | Nice | open | `write_atomic` drops the sidecar's permissions and replaces a symlinked sidecar | `crates/amb-presets/src/files.rs:28-38` | R18 |
| U1-1 | Must | fixed f33ea32 | An edit made for photo A can land on photo B | `ui/core/app.js:162-187` | R19 |
| U1-2 | Must | fixed 882bbf8 | An agent can switch AI-free mode off | `ui/core/agent-control.js:250-253` | R19 |
| U1-3 | Must | fixed 882bbf8 | CI stops at the first failing UI script, so 19 scripts never run | `.github/workflows/ci.yml:82-84` | R19 |
| U1-4 | Should | fixed cedfb52 | Opening Settings again adds more "Save shortcuts" and "Load shortcuts" handlers | `ui/core/keys.js:563-564` | R19 |
| U1-5 | Should | fixed 882bbf8 (with L2; checked still green) | Cause of L2: `master.js` fails because Resize is switched back on | `ui/dialogs/export.js:128` | R19 |
| U1-6 | Should | reviewed 2e239536 (2026-12-17-review-2.md) | Where the 15 minutes go (L3): not proven, here is what the code shows | `crates/amb-gpu/src/device.rs:29-31` | R19 |
| U1-7 | Should | fixed 124336d | "Bring to front" can move a photo to the wrong frame in a free collage | `ui/collage/collage-free.js:166-177` | R19 |
| U1-8 | Should | reviewed 245d33d (2026-12-17-review-5.md): the memory; Batch's measuring of every photo is Z1-62 | The collage never frees its picture memory, and Batch looks at every photo first | `ui/collage/collage-canvas.js:53-54` | R19 |
| U1-9 | Should | reviewed b83064e (2026-12-17-review-5.md) | A photo row builds a cell for every photo | `ui/core/photo-row.js:154-184` | R19 |
| U1-10 | Should | reviewed 7192b8e (2026-12-17-review-2.md) | UI tests that cannot fail | `tests/ui/dialogs.js:14-15` | R19 |
| U1-11 | Should | reviewed 7192b8e (2026-12-17-review-2.md) | UI tests that skip quietly | `tests/ui/browse.js:47` | R19 |
| U1-12 | Should | reviewed 2e20c46 (2026-12-17-review-2.md) | The test harness passes a script that checked nothing, and hides why a wait failed | `ui/core/uitest.js:16` | R19 |
| U1-13 | Should | reviewed f0c5f54 (2026-12-17-review-3.md), round 2 | A failed script leaves the shared test photo and settings changed | `tests/ui/cleanup.js:14-28` | R19 |
| U1-14 | Should | fixed 60a89d1 | A failed AI-free switch is reported as a success | `ui/dialogs/ai-free.js:104-114` | R19 |
| U1-15 | Should | fixed cedfb52 | The "changed outside Ambrotype" note is never shown | `ui/core/app.js:91` | R19 |
| U1-16 | Should | fixed cedfb52 (core), 60a89d1 (hub), b2b461b (strip) | A hub layout can break the Browse list | `ui/dialogs/hub.js:46-56` | R19 |
| U1-17 | Should | fixed cedfb52 (core.js; `ui/library/import.js` still wraps the text in `t()`) | Error text with `##` in it is cut short | `ui/core/core.js:57` | R19 |
| U1-18 | Nice | open | `agent.running` stays above zero while a flow waits for its dialog | `ui/core/agent-control.js:287-294` | R19 |
| U1-19 | Nice | open | Waits and checks that depend on a sleep | `tests/ui/smoke.js:12` | R19 |
| U1-20 | Nice | open | Two small timing slips | `ui/core/app.js:217-233` | R19 |
| U2-1 | Must | fixed f33ea32 | The assistant's "Undo" button can undo another photo's steps | `ui/dialogs/assistant.js:151-166` | R20 |
| U2-2 | Should | fixed f33ea32 | Edits and rating saves name no photo, and the saved info can be the previous photo's | `ui/develop/info.js:61-88` | R20 |
| U2-3 | Should | fixed b2b461b | Cancelling Match look does not stop it; the late result paints a look that is not applied | `ui/develop/presets.js:371-408` | R20 |
| U2-4 | Should | fixed f33ea32 | "Apply to all photos in the folder" can put one photo's state on another | `ui/develop/presets.js:56-69` | R20 |
| U2-5 | Should | fixed b2b461b | A slow folder list can replace a newer one in the filmstrip | `ui/develop/filmstrip.js:124-136` | R20 |
| U2-6 | Should | reviewed 67fa8ce, 7ab3c8e (2026-12-18-review-9.md) | Filmstrip pictures are never freed | `ui/develop/filmstrip.js:252` | R20 |
| U2-7 | Should | fixed f33ea32 | `run()` never reports failure, so callers announce success | `ui/core/app.js:171-187` | R20 |
| U2-8 | Should | reviewed 27e77da (2026-12-17-review-3.md), round 2 | The UI test harness hides what went wrong | `ui/core/uitest.js:12-20` | R20 |
| U2-9 | Should | fixed 60a89d1 | The AI-free badge and note can show an older answer | `ui/dialogs/ai-free.js:93-100` | R20 |
| U2-10 | Should | fixed b2b461b (wheels; fx.js, touch.js and the log name test left as decided) | Settings' ranges and names are typed into scripts | `ui/develop/wheels.js:252-254` | R20 |
| U2-11 | Should | fixed b2b461b, cedfb52 | Preset library pictures stay from the first photo | `ui/develop/presetlib.js:20` | R20 |
| U2-12 | Nice | open | The Frame writes its whole table on every keystroke and never prunes it | `ui/develop/frame.js:22-28` | R20 |
| U2-13 | Nice | open | The colour wheel's picture cache grows with every size | `ui/develop/wheels.js:48-72` | R20 |
| U2-14 | Nice | open | Scope and Touch read the whole picture again and again | `ui/develop/scope.js:54-76` | R20 |
| U2-15 | Nice | open | Ctrl-drag and Touch can go on after the mouse button is gone | `ui/develop/speed-edit.js:72-75` | R20 |
| U2-16 | Nice | open | Last click does not win when opening photos | `ui/develop/photo.js:38-80` | R20 |
| U2-17 | Nice | open | The vectorscope, Frame and Border previews keep their own copies of Rust maths | `ui/dialogs/borders.js:101-140` | R20 |
| U2-18 | Nice | open | AI-free: the badge's page-wide observer, and a UI that starts "off" when it cannot read the switch | `ui/dialogs/ai-free.js:132-133` | R20 |
| U3-1 | Must | fixed 65905b8 | Escape counts as "OK" in any dialog that was confirmed once before | see the report | R21 |
| U3-2 | Must | fixed 65905b8 | Enter in a field of "Guess places" writes the old guesses | see the report | R21 |
| U3-3 | Must | fixed 65905b8 | Import "Move" deletes the card's originals with no question, and starts selected from last time | see the report | R21 |
| U3-4 | Must | fixed dbfe6b8 | The Map view dies on a big library | see the report | R21 |
| U3-5 | Should | fixed 60a89d1 | Removing an AI model asks nothing, and the delete guard cannot see it | see the report | R21 |
| U3-6 | Should | fixed 60a89d1 | "Save" under an existing name replaces it without a word | see the report | R21 |
| U3-7 | Should | fixed ef4d80d | A right-click on the Map moves the selected photos at once | see the report | R21 |
| U3-8 | Should | fixed cedfb52, 60a89d1 (shortcut, Hub, Plugins recipe name, watermark maker; the smart-collection name and Import keywords in `ui/library/` not checked) | Enter in some text boxes closes the dialog instead of doing what the box is for | see the report | R21 |
| U3-9 | Should | reviewed 93906161, cb90383 (2026-12-17-review-5.md) | Pinch or Ctrl+wheel zoom on the grid scans the whole library for every thumbnail | see the report | R21 |
| U3-10 | Should | reviewed 0cba34a (2026-12-17-review-5.md) | Duplicates and Guess places build every row at once | see the report | R21 |
| U3-11 | Should | fixed 60a89d1 (Hub), bd004d7d (Clean up, Duplicates, Guess places): a closed window's answer or error is dropped. Left: its progress line and its Stop button still show in the window opened after it, until the old search ends | A late answer lands in a dialog that was closed and opened again | see the report | R21 |
| U3-12 | Should | fixed 2f440db | Escape closes Batch export in the middle of a run | see the report | R21 |
| U3-13 | Should | fixed d5bb64c | "Stack all" and "Best, reject the rest" loop with no error handling and no progress | see the report | R21 |
| U3-14 | Should | fixed 60a89d1 (single export; the library export in `ui/library/library-actions.js` stays) | A failed single export shows only a 6-second toast, after its dialog has gone | see the report | R21 |
| U3-15 | Should | fixed 60a89d1 | Installing a model twice, and a failed start that never recovers | see the report | R21 |
| U3-16 | Nice | open | Copied command text can be wrong for a path with `$` in it | `dialogs/connect.js:22` | R21 |
| U3-17 | Nice | open | The folder tree is rebuilt every 30 seconds for ever | `library/folders.js:26-27,268` | R21 |
| U4-1 | Must | fixed 3a51e64 | In the viewer, a rating, reject or turn can land on a photo that is not the one on screen | `ui/library/slideshow.js:173-204` | R22 |
| U4-2 | Must | fixed 9390616 | Rating, labelling or keywording a big selection freezes the editor (quadratic work) | `ui/core/core.js:145-148` | R22 |
| U4-3 | Must | reviewed 6c197b1, 6c43cf21 (2026-12-21-review-12.md). History: fixed 6c197b1, 6c43cf21 (Ctrl+Alt+L, banned functions, and warnings on display, visibility, position: fixed, z-index); review 12 passed: a real Ctrl+Alt+L resets the look with `html` and every dialog hidden, escapes are refused, case, comments and `!important` still warn, and the test fails on the parent. Z1-108 (gaps in the warning) and Z1-109 (the Hub never shows it) are the rest | A theme's own CSS can make the editor unusable, and nothing brings it back | `crates/amb-gui/src/looks/check.rs:502-518` | R22 |
| U4-4 | Should | fixed d5bb64c | Auto-advance: two quick rating keys both land on the first photo | `ui/library/library.js:340-383` | R22 |
| U4-5 | Should | fixed d5bb64c | "Move", "Rename" and "Sort into dated folders" can run an out-of-date plan | `ui/library/organise.js:98-130` | R22 |
| U4-6 | Should | fixed d5bb64c | A metadata template is deleted, or overwritten, with no question | `ui/library/organise.js:286-297` | R22 |
| U4-7 | Should | fixed d5bb64c | "Show" in Check library does not bring the photo into view | `ui/library/safety.js:125-135` | R22 |
| U4-8 | Should | fixed d5bb64c (the collection loaders are not chained through `lib.loadChain`) | A Lightroom collection in the grid is replaced by the old folder on Reload, and keeps the old folder's subfolder tiles | `ui/library/library.js:491-495` | R22 |
| U4-9 | Should | reviewed 5b2609e (2026-12-18-review-8.md). Reopened 1 (2026-12-17-review-5.md): `kwtRender` unticked every keyword when it read the tree again | The Keywords dialog re-reads the whole catalogue on every key, and the search box scans all synonyms for every photo | `ui/library/keyword-tree.js:23-43` | R22 |
| U4-10 | Should | fixed d5bb64c | Bulk loops with no progress, no stop, and errors that are dropped or repeated | `ui/library/library-grid.js:139-152` | R22 |
| U4-11 | Should | fixed ef4d80d | A drag of a pin that stands for many photos rewrites all their places, with no question and no undo | `ui/library/map-pins.js:11-53` | R22 |
| U4-12 | Should | fixed d5bb64c | Insights loses its advice box when the view is drawn again while it is loading | `ui/library/insights.js:253-283` | R22 |
| U4-13 | Should | reviewed e8279c6 (2026-12-17-review-5.md) | Thumbnails: object URLs are dropped without being freed | `ui/library/library-grid.js:453-463` | R22 |
| U4-14 | Nice | open | Shift+arrow never shrinks the selection | `ui/library/library.js:219-229` | R22 |
| U4-15 | Nice | open | CSS: one variable that does not exist, and colours that ignore the theme | `ui/style.css:391` | R22 |
| U4-16 | Nice | open | Drags with no pointer capture or cancel handling | `ui/library/viewer-zoom.js:254-304` | R22 |
| U4-17 | Nice | open | Lightroom move: the Write button keeps an old plan for 400 ms after a field changes | `ui/library/lrcat.js:181-189` | R22 |
| U4-18 | Nice | open | Place search shows an old answer | `ui/library/place-picker.js:296-316` | R22 |
| U5-1 | Must | fixed 11c2b7c | Select object and Guided Upright stay open on the next photo, with the last photo's data | `ui/develop/photo.js:46-48` | R23 |
| U5-2 | Should | fixed 6bc1186 | A brush stroke or spot that leaves the photo, or is long, is refused whole, with a message nobody can act on | `crates/amb-protocol/src/masks/mod.rs:48` | R23 |
| U5-3 | Should | fixed 0029714 | Escape does not cancel a drag in progress; releasing the button then adds the mask or part | `ui/tools/masks.js:168-176` | R23 |
| U5-4 | Should | fixed 55f3441 (no `buttons === 0` check: synthetic test pointers send none) | A drag can be left stuck: three tools have no cancel and none checks the buttons | `ui/tools/spots.js:395-482` | R23 |
| U5-5 | Should | fixed 0029714 (strokes are queued one at a time, not flagged early) | Two quick brush strokes can make two masks | `ui/tools/masks.js:358-396` | R23 |
| U5-6 | Should | fixed 55f3441 | AI-free mode: the buttons are off, but the keys and the saved spot kind still reach AI tools | `ui/tools/select.js:272-290` | R23 |
| U5-7 | Should | fixed 0029714 | Renaming a mask: Escape can still save, and Enter can save twice | `ui/tools/mask-panel.js:78-95` | R23 |
| U5-8 | Should | fixed 0029714 | Double-click "reset" in the mask panel does nothing for most sliders | `ui/tools/mask-panel.js:31-36` | R23 |
| U5-9 | Should | fixed 0029714 | "Add brush part" can paint into an old part | `ui/tools/masks.js:375` | R23 |
| U5-10 | Should | fixed 55f3441 | A click is dropped without a word while the tool is busy | `ui/tools/spots.js:338-340` | R23 |
| U5-11 | Should | reviewed a9c2002 (2026-12-17-review-1.md) | The widgets demo page is broken, and the style it carries is a copy | `ui/widgets-demo.html:56-58` | R23 |
| U5-12 | Should | reviewed 541286e (2026-12-17-review-5.md) | The example interface teaches an edit loop that goes out of order and hides refusals | `examples/interfaces/minimal/app.js:28-29` | R23 |
| U5-13 | Nice | open | The second window keeps an old photo under an error, and an old error under "no photo" | `ui/viewer/viewer.js:52-76` | R23 |
| U5-14 | Nice | open | Strokes keep every pointer sample | `ui/tools/masks.js:282` | R23 |
| U5-15 | Nice | open | Visualise Spots computes on the main thread on every slider tick, and keeps the picture | `ui/tools/spots.js:154-185` | R23 |
| U5-16 | Nice | open | Guided Upright: a failed read of the saved guides is hidden, then overwritten; a failed Apply loses the guides | `ui/tools/guided.js:112-118` | R23 |
| U5-17 | Nice | open | "Trip me" and "Back to normal" depend on a plugin list that may not be loaded | `ui/tools/trip.js:12` | R23 |
| U5-18 | Nice | open | Reset and Level wait for Rust before they take their place in the undo queue | `ui/tools/croptool.js:259` | R23 |
| X1-1 | Should | fixed 7bea092 | The built-in plugin test compares the wrong id | `crates/amb-plugin/tests/builtin.rs:26-32` | R24 |
| X1-2 | Should | fixed 7bea092 | The same test skips a plugin folder that has no readable `plugin.json`, though its header says it fails | `crates/amb-plugin/tests/builtin.rs:3-5` | R24 |
| X1-3 | Should | fixed eed806c | The collage "background" test cannot tell a painted background from an empty canvas | `crates/amb-export/src/collage.rs:631-650` | R24 |
| X1-4 | Should | fixed eed806c | Orientations 2, 4, 5 and 7 (the mirrored ones) are never checked against what EXIF says | `crates/amb-export/src/geometry.rs:430-455` | R24 |
| X1-5 | Should | fixed eed806c | Turn and rotate tests use inputs that look the same turned either way | `crates/amb-export/src/collage.rs:667-707` | R24 |
| X1-6 | Should | fixed ed067a3 | A build can succeed with no starter presets, and the fault is only found by one test, if at all | `crates/amb-gui/build.rs:7-13` | R24 |
| X1-7 | Nice | open | Tests that only say "is an error" do not say which rule fired | `crates/amb-export/src/collage.rs:592-612` | R24 |
| X1-8 | Nice | open | `resize_preserves_flat_fields_and_averages` ignores the green channel, and `resize_targets` skips the other modes | `crates/amb-export/src/geometry.rs:700-715` | R24 |
| X1-9 | Nice | open | The default watermark shadow is never checked for how it looks | `crates/amb-export/src/watermark.rs:480-610` | R24 |
| X1-10 | Nice | open | The logo test sends the colour through identity functions | `crates/amb-export/src/watermark.rs:526-553` | R24 |
| F14-1 | Should | not reproduced 2026-12-01: smoke.js passed alone and after collage, print and organise on one fresh photo and config | A sidecar holding a redo list (steps undone, not redone) can leave the Exposure box out of step with its setting: smoke.js then saw "+0.07" for a setting of 1. Seen while testing F14, not looked into. Again in F6: smoke.js failed ("Undo all … back to the photo as it opened") after collage, print and organise ran on the same config and photo, and passed on fresh ones. Likely tied to U1-13 | `crates/amb-gui/tests/ui/smoke.js` | F14 fixer |
| F4-1 | Should | fixed fa06ed4 | A free collage cell scaled past 512 megapixels (`MAX_PIXELS`) is left out without a word: `Canvas::place` returns nothing, so the collage is made with a hole | `crates/amb-export/src/collage.rs` (`Canvas::place`) | F4 fixer |
| F9-1 | Should | fixed 8516c10 | Locks still cut short by a poisoned mutex and not counted by the guard: `.lock().map_err(..)?` and `if let Ok(..) = x.lock()` in the editor's select.rs, photo.rs, models.rs, menu.rs, settings.rs, connect.rs. Use `locked`, and widen the LOCK_LIMIT count to these forms | `crates/amb-gui/src/commands/` | F9 fixer |
| F6-1 | Nice | fixed 72b29c6, 3f633b7: one `trashPhotos` for Delete and Clean up says how many were refused and always reloads | When Trash refuses some paths (not a photo or its files), the page only toasts the first one and doesn't reload the library view, so the grid can show photos that were trashed beside them | `crates/amb-gui/ui/library/organise.js`, `cleanup.js` (`files_trash`) | F6 fixer |
| F4-2 | Nice | fixed fa06ed4 | `Canvas::new` doesn't check the pixel cap itself; it relies on every caller running `Template::validate` first | `crates/amb-export/src/collage.rs` | F4 fixer |
| F5-1 | Should | fixed 3ffc7ef: a test for fuel over three strips; a margin too big for the strip memory is said before the first strip (was "out of bounds memory access") | Plugin fuel: the runaway test covers one strip, so the budget spent down across strips is untested; with a big margin a strip needs about 6 × margin rows, which can pass the 64 MB strip cap on wide photos | `crates/amb-plugin/src/effect.rs` | F5 fixer |
| F6-2 | Nice | fixed 07a824e | `preset_submit` has tests for what it refuses, none that a real preset passes | `crates/amb-gui/src/commands/presets.rs` | F6 fixer |
| F7-1 | Should | checked 2026-12-01: the MCP test fails on the old code (`tests/mcp.rs:252`); the editor start-up change still untried in the editor | Not proven: the MCP test that AI-free is read fresh was not run against the old code, and the editor's start-up change (AI-free read first) was only compiled, not tried in the editor | `crates/amb-cli/tests/mcp.rs`, `crates/amb-gui/src/main.rs` | F7 fixer |
| F8-1 | Nice | fixed 76776d7: help, FEATURES.md and the man page say merge and denoise refuse an existing file; the export test fails on the old code | The export test that a failed write keeps the old file was not run against the old code. `amb merge --out` and denoise now refuse an existing output file (no overwrite option); check the help text and docs say so | `crates/amb-export/src/lib.rs`, `crates/amb-ops/src/output.rs` | F8 fixer |
| F9-2 | Should | fixed 4678e0e | `surprise` still runs its plugin under the photo's lock (only its renders moved out) | `crates/amb-gui/src/commands/presets.rs` | F9 fixer |
| F10-1 | Should | fixed 279fba7 | `keywords_rename` still has `?` on `edit_everywhere`, so it can stop part-way; `relink` write errors are only printed to stderr (the page says nothing) and that path has no test | `crates/amb-gui/src/commands/keywords.rs`, `crates/amb-library/src/collections.rs` | F10 fixer |
| F10-2 | Should | fixed c884803 | A syntax error in one UI script stops every script, and no Rust check catches it (only the UI tests in CI). F10 shipped one (`done` declared twice in `collage.js`), fixed in the next commit. Guard: parse every script in a check (e.g. `node --check` in CI) or make the UI-test harness fail at once when a script doesn't load | `crates/amb-gui/ui/`, `crates/amb-gui/src/checks.rs` | lead |
| F14-2 | Should | fixed 21e9763, fe4ade1 (run_plugin's check, the same ensure_open, still untested) | The refusals of `execute`, `set_photo_info` and `run_plugin` for another photo have no Rust test (only `same_photo` and the UI script) | `crates/amb-gui/src/commands/photo.rs`, `plugins.rs` | F14 fixer |
| F16-2 | Nice | fixed 479bf45: light themes default to `--ai: #7c3aed`; screenshots checked | Light themes don't set their own `--ai`; the tool-tile tag's final position was not checked by a screenshot | `crates/amb-gui/ui/style.css` | F16 fixer |
| F16-1 | Should | fixed 0787478, 0d0552f, ed4f7b2: the editor's batches, plugins and Denoise ask; the assistant holds the edit and the page asks; `amb` and MCP refuse without `--ai-ok` / `ai_ok` (the owner's decision) | Styles, presets, paste settings, sync and plugins that carry an AI setting still go through `Session::execute` without asking; so do the assistant (its edit errors go back to the model, not the page), library Denoise, `amb` and MCP | `crates/amb-gui/src/commands/{styles,presets,batch,plugins,assistant}.rs` | F16 |
| F14-3 | Must | fixed 8a89158 | `execute` and `set_photo_info` required `path`, so a custom interface (the minimal example, `docs/ai/custom-interface.md`) that sends none got "missing required key path" on every edit; `path` is optional now, checked when given | `crates/amb-gui/src/commands/photo.rs` (`execute`) | L |
| F16-3 | Must | fixed c884803 | UI script `ai-free.js` hangs since F16: its second step adds `EnhanceDenoiseVersion` through `run()`, which now asks "This uses an AI model… Go on?", and nothing answers, so the script ends at the 300 s watchdog with no report (CI's UI step fails). Answer `askYes` in the script, as `ai-mark.js` does; with that, every step passes | `crates/amb-gui/tests/ui/ai-free.js:20` | L |
| F14-4 | Should | fixed c884803 | UI script `photo-switch.js`, step "A is put back", waits for Auto's step on A; but Auto on A followed at once by opening B may be refused (safe) instead of landing on A, and then the step times out. Failed once in three local runs. Reset A whether or not Auto's step landed | `crates/amb-gui/tests/ui/photo-switch.js:38` | L |
| F17-1 | Should | fixed dfe5f77 | Since the lock guard counts every form (`.lock().map_err(`, `if let Ok(..lock())`), five sites outside the editor remain, all cache or log locks: `crates/amb-engine/src/lut.rs`, `profile.rs`, `flat_field.rs`, `crates/amb-plugin-sdk`, `crates/amb-lens/src/lcp.rs`. Take them with `unwrap_or_else(\|e\| e.into_inner())` and lower `LOCK_LIMIT` (9) | `crates/amb-cli/tests/code_health.rs` | lead |
| Z1-1 | Must | fixed bf4d1fd7 | `raw_size` decodes a whole DNG before the size check, so "checked before decoding" is false for DNG | `crates/amb-engine/src/raw/preview.rs:32-49` | R25 |
| Z1-2 | Must | fixed d458aea7 | The new preset size cap is bypassed: `from_path` reads the whole file first, with no limit | `crates/amb-presets/src/lib.rs:136-139` | R25 |
| Z1-3 | Must | fixed b34bd0fa | The mask caps multiply into gigabytes and hours | `crates/amb-presets/src/limits.rs:9-15,22` | R25 |
| Z1-4 | Should | partly fixed 9b3b89f7, that part reviewed (R38): same pixels on 13 kinds of picture, peak at 81 MP 1859 to 1163 MB. Left: the cap itself, for the owner (about 150 M protects memory, but panoramas and scans past it would no longer open), and a lower one for thumbnails | The 400-million-pixel decode cap is too high for what the loader then allocates | `crates/amb-engine/src/decode.rs:13-17` | R25 |
| Z1-5 | Should | fixed c5b79346 | The guard reader drops production code after a `#[cfg(test)]` item with no `;` and no brace on its first line | `crates/amb-cli/tests/common/mod.rs:113-133` | R25 |
| Z1-6 | Should | fixed c5b79346 | `quiet` in JS mode reads a `//` inside a regex as a comment, so a function's length is measured wrongly | `crates/amb-cli/tests/common/mod.rs:50-52` | R25 |
| Z1-7 | Should | fixed 5920d8cf | `MAX_DABS`, `MAX_EFFECTS`, `MAX_POLYGON_POINTS` and `MAX_COLOR_SAMPLES` have no test past the cap in the engine | `crates/amb-engine/src/brush.rs:116` | R25 |
| Z1-8 | Should | fixed 5920d8cf | `average` is tested with one look, which hides every mistake in it | `crates/amb-engine/src/matching/tests.rs:51-58` | R25 |
| Z1-9 | Should | fixed 5920d8cf | The mask-curve test cannot tell sRGB-encoded space from linear space | `crates/amb-engine/src/mask/tests.rs:478-496` | R25 |
| Z1-10 | Should | fixed 5920d8cf | A test named "fall back to defaults" only checks that the output is finite | `crates/amb-engine/src/detail/tests.rs:619-638` | R25 |
| Z1-11 | Should | fixed 5920d8cf (a reach that is a few pixels short, up to about 20, is still not caught) | No test pins `noise_reduction_reach` or `sharpening_reach` | `crates/amb-engine/src/detail/mod.rs:352-415` | R25 |
| Z1-12 | Should | reviewed b2ca61b2 (R38). History: fixed fd3180ca (the XMP search), b2ca61b2: the logo, thumbnails and EXIF run guarded; EXIF of files over 64 MB is read one file at a time (still whole). The logo and thumbnail calls already refused past 512 MB, by the image crate's own limit | Decoders outside `decode.rs` run unguarded and uncapped | `crates/amb-export/src/watermark.rs:294` | R25 |
| Z1-13 | Should | fixed again ad71b2da: an interrupted read is tried again, and a packet past the cap is an error, never an older one. History: reopened 1 (R38): an interrupted read drops the photo's edit, and a named packet past 64 MB gives an older one; both were right before. History: fixed fd3180ca, 849669d9 | `MAX_EMBEDDED_BYTES` (1 GiB) is read whole into memory to find a packet of a few KB | `crates/amb-presets/src/limits.rs:38-40` | R25 |
| Z1-14 | Nice | open | A shadowed `before` makes the "Detail 0" assertion compare with the wrong number | `crates/amb-engine/src/detail/tests.rs:775-797` | R25 |
| Z1-15 | Nice | open | The 129-point LUT arithmetic in `limits.rs` is wrong, and the cap refuses real cubes | `crates/amb-presets/src/limits.rs:31-33` | R25 |
| Z1-16 | Nice | open | `theme-css.js` has a dead guard and no precondition | `crates/amb-gui/tests/ui/theme-css.js:20-21` | R25 |
| Z1-17 | Nice | open | `read_opcodes` has its own `catch_unwind` and drops the panic silently | `crates/amb-engine/src/raw/mod.rs:236-240` | R25 |
| Z1-18 | Should | fixed d0c62a03: `MAX_BRUSH_AREA` (5,000 frames stamped per edit) for masks, and as much again for brushed spots; a mask or spot past it is left out with a note, and `paint_mask` refuses the stroke. `add_spot` doesn't check | The strokes in one brush part have no cap: `MAX_DABS` limits dabs per stroke, not strokes per part, so a crafted sidecar can hang a render with one mask of one part. Found by the review of the Z1-3 fix | `crates/amb-engine/src/brush.rs:116`, `crates/amb-presets/src/masks.rs:470` | R25 |
| Z1-19 | Should | open | An LJPEG-compressed raw (DNG tiles, CR2, others) sizes its buffer from each tile's own SOF header, not from the TIFF tags: a few bytes can claim 65535 x 65535 and allocate gigabytes past every header check. Found by the review of the Z1-1 fix | rawler 0.8.0 `decompressors/ljpeg/mod.rs:36` (`PixU16::new(sof.width*cps, sof.height)`); fix by pre-scanning the SOF against the tile size, or a rawler patch | R25 |
| Z1-20 | Should | open | `raw_size` for non-DNG raws still calls `raw_image(dummy=true)`, which reserves `w*h` (`Vec::with_capacity`) from the header before `check_size`: a 100000² header reserves 20 GB, which aborts on Windows or with strict overcommit. Found by the review of the Z1-1 fix | `crates/amb-engine/src/raw/preview.rs:75`; rawler `pixarray.rs:77,662` | R25 |
| Z1-21 | Nice | open | A polygon mask whose points are all the same, with feather on, gives a soft dot up to 0.5 instead of nothing; a test pins today's behaviour. Found while fixing F34 (E3-9) | `crates/amb-engine/src/mask/` (polygon) | R25 |
| Z1-22 | Nice | open | The engine's own dust test draws its hair with the same cast bug E7-9 fixed in the testkit, so it is half straight | `crates/amb-engine/src/dust/tests.rs:84` | R25 |
| Z1-23 | Nice | open | After a strong Transform the editor's preview shows a black band past the horizon up to two grid cells wider than the export's: the GPU warp interpolates the map's grid and goes black when any of a cell's 4 × 4 nodes is past the horizon, the CPU resamples the exact map. Known; `beyond_the_horizon_matches_the_cpu` pins it. Found while fixing E7-8 | `crates/amb-gpu/src/shaders/warp.wgsl`, `crates/amb-engine/src/lens/warp.rs` | R16 |
| Z1-24 | Should | reviewed 546cdec (2026-12-17-review-2.md) | Renaming, moving or trashing the open photo showed a red "no photo open": the move closes the photo while a preview is still on its way. Found while fixing U2-8 (organise.js) | `crates/amb-gui/ui/library/organise.js` (`applyFiles`, `trashPhotos`) | R20 |
| Z1-25 | Should | reviewed dbee1a1, 7cb65f4 (2026-12-21-review-11.md). History: reopened 2 (2026-12-17-review-5.md). Round 2 decides in `runNow` from `ui.state`, which changes made outside `run` (pickers, Red eye, plugins, an agent's sidecar…) leave stale: Ctrl+Z right after one is dropped. Choose: Rust answers a spare Undo/Redo with a note, or every change of the open photo joins one queue; owner decided 2026-12-18: Rust is the judge; the editor takes a spare Undo or Redo as a quiet no-op, `amb` keeps the error; the UI drops its own check. Third round open; round 3 fixed dbee1a1 (Rust answers a lone spare Undo or Redo quietly; the UI check is gone). Left: a change still in flight when Ctrl+Z is pressed (a white-balance pick) can reach the session after the undo, since both are async commands: negative.js's last step failed 1 of 4 on the lead's runs; owner decided 2026-12-18: the editor's own changes outside `run` (pickers, Red eye, plugins) join its edit queue; fixed 7cb65f4 (`queueEdit` in `core/app.js`, used by `run`; pickers, meter, Red eye, spots, dust, selection and one-photo plugins go through it; negative.js's last step 10 of 10, 1 of 10 failed before). Review 11 passed both: a spare Undo/Redo is quiet in the editor and an error in `amb`; every edit-changing call goes through `run` or `queueEdit`; negative.js 10 of 10 (the parent's UI: 2 of 10 failed). Z1-106 (Nice) is the rest | Ctrl+Z (or Redo) with nothing to undo showed "command 0 (undo): nothing to undo" as an error. Found while fixing U2-8 (negative.js) | `crates/amb-gui/ui/core/keys.js` (`undo`, `redo`) | R20 |
| Z1-26 | Must | fixed 937d56a | `a_read_only_original_imports_and_its_copy_is_writable` used `std::os::unix` without `#[cfg(unix)]`, so Windows didn't build (hidden behind the deprecation that stopped every OS). Found by review 2 | `crates/amb-library/src/import/tests.rs:486` | R26 |
| Z1-27 | Should | reviewed b487940, cd120e71 (2026-12-21-review-12.md). History: reopened 2 (2026-12-18-review-8.md). Round 2 (1ecc12d) moved the eight listed sites to `lineError`, but errors still reach a line through each dialog's own helper (`modelsMessage` ×3, `presetEditError`, `wmkHint`, the place picker's list, the import summary's eject error), which neither the harness nor the guard sees; and the second window lost "Couldn't show this photo:" (Z1-91). Choose: the helpers call `lineError` and a guard counts `String(e)` outside `showError`/`lineError`, or the harness watches marked error lines; owner decided 2026-12-18: every error line carries one shared class and the UI test harness watches for text in it, whatever wrote it. Third round open; round 3 fixed b487940 (`lineError` sets `.line-error`; the harness watches that class; the dialogs' helpers use `lineError` for errors) Round 3 failed (2026-12-21-review-11.md): the class and the harness work, but the Hub dialog's own line (`status(…, true)`, `hub.js:270,319,356`) bypasses `lineError`, so its errors still don't fail a step (Z1-105); no fourth fix by an agent; round 4 (owner's go 2026-12-21) fixed cd120e71; round 4 passed (2026-12-21-review-12.md): the Hub line, its install errors, the assistant and Insights go through `lineError`; each Hub and assistant error fails a step on HEAD and passed on the parent; no command error reaches a dialog line another way. Z1-110 (item check errors shown as plain text) is for the owner | An error shown in a dialog's own line (`withBusy`, `withStop`, about 15 sites) doesn't fail a UI step. Found by review 2 | `crates/amb-gui/ui/core/core.js`, `ui/core/uitest.js` | R26 |
| Z1-28 | Should | fixed 83ff21d | smoke.js "a preset can be duplicated" failed on a slower machine every run: the dialog opened before the step's own Contrast change landed (90e34a4 waited at the wrong place). Found by review 2 | `crates/amb-gui/tests/ui/smoke.js:789-799` | R26 |
| Z1-29 | Should | fixed b3fbe3d4: four real faults in switching language, each with its step; 40 of 40 runs pass, 34 of 50 did with part of the fix. History: failed 1 of 2 alone on 2026-12-17 ("English again: the markup too: expected no marked text left on screen") | language.js failed once in a full UI suite and passed alone. Found by review 2 | `crates/amb-gui/tests/ui/language.js` | R26 |
| Z1-30 | Nice | fixed 27e77da | A step that hangs isn't named when the 300 s limit ends the run. Found by review 2 | `crates/amb-gui/ui/core/uitest.js`, `src/uitest.rs` | R26 |
| Z1-31 | Nice | fixed 27e77da | `until`'s "last error" can be from an earlier try that has since stopped throwing. Found by review 2 | `crates/amb-gui/ui/core/uitest.js` | R26 |
| Z1-32 | Nice | open | `previewSettled` has no time limit and shows nothing while it waits. Found by review 2 | `crates/amb-gui/ui/develop/preview.js` | R26 |
| Z1-33 | Should | fixed 0f305ac (`write_atomic`; `unpack_checks_before_it_keeps_a_file` now lists the folder instead of naming the old `.part`) | A model archive's files are written with `std::fs::write` to a shared `<file>.part` and renamed: two installs at once share it (S7-8's race), and the write isn't synced. Use `write_atomic`; the test `unpack_checks_before_it_keeps_a_file` checks the old `.part` name and needs to change with it. Found while fixing S7-8 | `crates/amb-ai/src/archive.rs:32-34` | R25 |
| Z1-34 | Nice | fixed 2683885 (a miss is dropped when the profile folder's modified time changes) | The lens-profile cache (E7-5) keeps "no profile" for a lens, so an `.lcp` added while the editor runs is found only after a restart. Found while fixing E7-5 | `crates/amb-lens/src/lcp.rs` (`LcpLibrary::find`) | R25 |
| Z1-35 | Should | reviewed 89f8e9e (2026-12-17-review-5.md) | amb-ai's own GPU test helper (`net/tests.rs` `gpu()`) ignores `AMB_REQUIRE_GPU`, so its GPU tests still skip quietly on CI (E6-7's hole). Found by review 1 | `crates/amb-ai/src/net/tests.rs` | R27 |
| Z1-36 | Nice | reviewed 541286e (2026-12-17-review-5.md) | In the example interface, `open()` isn't queued with the edits, so a late edit's state can land on the next photo. Found by review 1 | `examples/interfaces/minimal/app.js` | R27 |
| Z1-37 | Nice | fixed 7e44742 (a failure prints about 800 bytes) | When `beyond_the_horizon_matches_the_cpu` fails it prints about 800 KB. Found by review 1 | `crates/amb-gpu/src/warp.rs` | R27 |
| Z1-38 | Should | reviewed c906efd (2026-12-18-review-8.md) | `amb collage --json` exits 0 and prints only the written pages when a page failed; the error is lost (before S6-17's move it exited 1). Found by review 3 | `crates/amb-cli/src/collage.rs` (the `if json` return) | R28 |
| Z1-39 | Must | reviewed c906efd (2026-12-18-review-8.md): 2540 → 492 MB peak, 16 photos of 12 MP | `amb collage` keeps up to 16 decoded photos (`KEPT_RAWS`) from the shape pass: 2.5 GB peak against 0.5 GB before for 16 photos of 12 MP, about 8.6 GB for 45 MP raws. Cap by bytes, or keep only the shape. Found by review 3 | `crates/amb-cli/src/collage.rs` (`KEPT_RAWS`) | R28 |
| Z1-40 | Nice | reviewed 3e02daf (2026-12-18-review-7.md) | A21-15's tests don't hold part (a): with the fixed `catalog.partial` name and the delete before the rename put back, every `safety::` test passes. Found by review 3 | `crates/amb-library/src/safety/tests.rs` | R28 |
| Z1-41 | Nice | reviewed e4c7357 (2026-12-18-review-7.md) | A model download cut off leaves `<id>.onnx.<pid>.part` (up to 354 MB) that nothing removes; before S7-8 the next install reused the one `.part`. Found by review 3 | `crates/amb-ai/src/store.rs` (`part_path`, `download`) | R28 |
| Z1-42 | Nice | reviewed 6671bec (2026-12-18-review-7.md) | Saving a watermark writes over a file at its slug that doesn't load (a newer format, bad JSON, no permission): S1-15's check is `if let Ok(held)`. Found by review 3 | `crates/amb-library/src/watermarks.rs` (`save`) | R28 |
| Z1-50 | Must | reviewed 1f8cc5f (2026-12-18-review-7.md) | The connection a catalogue opened in place keeps (4f17be4) is `immutable=1`: SQLite never sees Lightroom's writes, so until a reopen swaps it (the look, then the whole reopen) reads mix old and new pages, and photos come back with no edit (30 of 30 in the test); an edit made then starts from nothing. Found by review 4 | `crates/amb-library/src/lightroom.rs:188,321-338`, `crates/amb-library/src/lrcat/mod.rs:339`; test `lightroom::tests::a_catalogue_written_under_the_kept_connection_still_reads_right` (ignored) | R29 |
| Z1-51 | Should | reviewed 1f8cc5f (2026-12-18-review-7.md) | The first open of a listed catalogue isn't marked as running, so every thread that reads a sidecar before it ends opens the whole catalogue too (4 threads, 4 opens; one while the lock was held). Found by review 4 | `crates/amb-library/src/lightroom.rs:291-317`; test `lightroom::tests::the_first_open_is_done_once_when_many_ask` (ignored) | R29 |
| Z1-52 | Should | fixed b5273e62: a frame whose fingerprint has about the same bits in every row is similar only to one taken within 24 hours, not to all of its folder; the test runs now | A plain frame with a smooth gradient (sky, a vignetted wall) passes `MIN_SIMILAR_VARIANCE` and fingerprints like every other such frame: frames months apart in one folder (a camera roll, a folder a year) are one "similar" group. Found by review 4 | `crates/amb-library/src/duplicates.rs:77,405`; test `duplicates::tests::plain_frames_months_apart_in_one_folder_are_not_similar` (ignored) | R29 |
| Z1-53 | Nice | reviewed 1f8cc5f (2026-12-18-review-7.md) | A Lightroom-in-place read builds the sidecar text while it holds the one connection's mutex: 75 µs a read, and 4 threads are no faster than one. Found by review 4 | `crates/amb-library/src/lightroom.rs:325-336` | R29 |
| Z1-54 | Nice | open | Migration's `apply` reads each photo's texts again by row when it writes; a row gone or replaced since the plan gives a sidecar with no develop settings, counted as written, with no error. Found by review 4 | `crates/amb-library/src/lrcat/mod.rs:457-476,657-672` | R29 |
| Z1-55 | Nice | open | Guess by look: an undated photo is compared only with the first 5000 placed photos in list order, and a placed photo with no time is never a candidate for a dated one. Found by review 4 | `crates/amb-library/src/places.rs:114-124` | R29 |
| Z1-56 | Nice | reviewed 516518e (2026-12-18-review-7.md) | `docs/ARCHITECTURE.md` still names `lrcat.rs` after its split into `lrcat/`. Found by review 4 | `docs/ARCHITECTURE.md:24,129` | R29 |
| Z1-62 | Should | fixed 4e88d726: Export pages… is a Stop while it measures and while it renders; pages written are kept. It still reads a thumbnail per photo for the shape (the catalogue doesn't keep sizes) | Collage Batch still fetches and decodes a thumbnail of every photo, only for its shape, before the pages, with no Stop: 100,000 calls for "Collage of every photo shown". The rest of U1-8. Found by review 5 | `crates/amb-gui/ui/collage/collage.js` (`exportBatch`) | R30 |
| Z1-63 | Nice | open | `+N more` in a photo row moves the window by half its size, and the view lands at the new window's far end: about 1000 photos past the one the person was at. Found by review 5 | `crates/amb-gui/ui/core/photo-row.js` (`window`) | R30 |
| Z1-64 | Nice | open | `keepThumbUrl` replaces a key's URL without freeing the old one (two loads of one key in flight). `setPicture`/`dropPicture` have no guard, and five files still revoke by hand. Found by review 5 | `crates/amb-gui/ui/library/library-grid.js` (`keepThumbUrl`) | R30 |
| Z1-65 | Nice | open | The example interface still writes Open and Save errors (and "Saved to …") to `#status`, which the next preview's line replaces. Found by review 5 | `examples/interfaces/minimal/app.js` | R30 |
| Z1-66 | Should | reviewed bab2734 (2026-12-18-review-9.md) | The 120 MP panorama cap (3157785) shrinks an ordinary ten-frame 24 MP panorama by 17% a side (147 to about 101 MP), where the frames and the picture fit in about 5 GB; it counts the canvas before the crop, not what the stitch holds. Found by review 6 | `crates/amb-engine/src/pano/render.rs:93,274`; test `pano::render::tests::ten_24_mp_frames_are_stitched_at_full_size` (ignored) | R31 |
| Z1-67 | Nice | reviewed 3bfec96 (2026-12-18-review-9.md) | The rest of E3-3: Dehaze and the Clarity measure still copy the frame and run a whole pass for a mask that selects nothing (a region render has the Dehaze estimate given and could skip); the Noise and Sharpening settings are still built twice, in `reach` and `apply_detail`. Found by review 6 | `crates/amb-engine/src/mask/apply.rs:172-189,330,439,561-581` | R31 |
| Z1-68 | Nice | reviewed 7823f30 (2026-12-18-review-9.md) | The `.dcp` index reads only the camera and name (d5baaba), so a profile that can't be loaded (no colour matrix) is listed, and a good profile of the same name later in path order is never found. Found by review 6 | `crates/amb-engine/src/profile/find.rs:111-121,144,158`; test `profile::tests::a_profile_that_cant_load_doesnt_hide_a_good_one_of_its_name` (ignored) | R31 |
| Z1-69 | Should | reviewed b13dffd (2026-12-18-review-9.md) | `copies_in` (c764adf) lists a folder again and stats every raw in it even when the folder has no copies: 2000 raws, 4016 `statx` against 2016, 250 ms against 137 ms; a second round trip per raw on a network disk. Found by review 6 | `crates/amb-library/src/folder.rs:276-290`, `crates/amb-engine/src/lib.rs` (`raw_names`) | R31 |
| Z1-80 | Nice | fixed faa125d | `edit::load`'s read error starts with the sidecar's path and `look::photo_settings` adds it again (`x.xmp: x.xmp: Is a directory`); a read error in `Loaded::save` names no file, so a style batch's report doesn't say which photo failed. Found by review 7 | `crates/amb-library/src/edit.rs:131,149`; `crates/amb-library/src/look.rs:18-19` | R32 |
| Z1-90 | Must | reviewed 7ab3c8e (2026-12-18-review-9.md) | `photoRow`'s `window()` and `destroy()` free every `blob:` picture in their cells, but the collage tray, Clean up and Convert raws show URLs that `lib.urls` or `collage.small` keep and hand out again: after × or Group alike in the collage tray, a second Find in Clean up, or a second Convert raws, those rows show blank pictures. U2-6 round 2's fix. Found by review 8 | `crates/amb-gui/ui/core/photo-row.js` (`window`, `destroy`), `ui/collage/collage-tray.js`, `ui/library/cleanup.js`, `ui/library/library-actions.js` | R33 |
| Z1-91 | Nice | fixed f180ebd | The second window's error lost its words: the hint shows the bare command error, not "Couldn't show this photo: …" (Z1-27 round 2). Found by review 8 | `crates/amb-gui/ui/viewer/viewer.js` (`svRender`) | R33 |
| Z1-92 | Nice | fixed 3efc150 (every error on stderr; with `--json` one `{"errors":[…]}` line on stderr, stdout unchanged) | `amb collage` shows only the first failed page's error, and `--json` carries none. Found by review 8 | `crates/amb-cli/src/collage.rs` (`report.errors.first()`) | R33 |
| Z1-93 | Should | fixed 26a42ec (a photo that can't be measured fails only its page) | With at least as many photos as cells, one unreadable photo stops the whole collage before any page: the shape pass measures with `?` (before S6-17 too). Found by review 8 | `crates/amb-ops/src/collage.rs` (`aspects`) | R33 |
| Z1-100 | Nice | open | The panorama's cap loop (build, survey, crop, shrink once) has no test: `ten_24_mp_frames_are_stitched_at_full_size` checks the canvas against the cap number, and `a_canvas_past_the_memory_cap_is_scaled_to_fit_it` only `cap_scale`; a scratch run with the cap at 0.2e6 lands at 0.98 of it. Found by review 9 | `crates/amb-engine/src/pano/render.rs:278-314` | R34 |
| Z1-101 | Should | fixed (lead, after review 10) | On a disk with 1 s or 2 s mtimes, a raw removed or renamed in the same clock step as the folder's listing stayed in the copy cache for good: a hit skipped the racy rule. A hit from a listing in the folder's last clock step now checks the raw still exists; test `a_raw_removed_in_the_listings_clock_step_ends_its_copies`. Found by review 10 | `crates/amb-engine/src/lib.rs` (`cached_raw`) | R35 |
| Z1-102 | Nice | open | While a folder's mtime is in the future, each lookup of an orphan copy lists the folder (300 lookups, 900 raws: 0.324 s, against 0.002 s). Found by review 10 | `crates/amb-engine/src/lib.rs` (`cached_raw`) | R35 |
| Z1-103 | Nice | open | `copies_of_a_folder_match_one_by_one` compares `virtual_copy_of` with itself since `RawNamesCache` went, so it checks nothing. Found by review 10 | `crates/amb-library/src/folder.rs:413` | R35 |
| Z1-104 | Nice | open | Writing the sidecars of a folder's copies one by one lists the folder per copy, as each write changes its mtime (150 raws 0.10 s, 900 raws 1.93 s); the same before E2-8's round 3. Found by review 10 | `crates/amb-engine/src/lib.rs` (`cached_raw`) | R35 |
| Z1-105 | Should | reviewed cd120e71 (2026-12-21-review-12.md). History: fixed cd120e71; review 12 passed: Hub unreachable, a failed link install and a failed ask each fail a step without `expectError` (passed on the parent); the guard holds `String(e)` at 7 | The Hub dialog's error line (`status(…, true)` toggling `.error`) doesn't use `lineError`: a failed install, a failed link install or "can't be reached" doesn't fail a UI step. Same for `assistantMessage("app", String(e))` and `insights.js`'s error text. Route them through `lineError` and guard `String(e)` outside `showError`/`lineError` | `crates/amb-gui/ui/dialogs/hub.js:195-200,270,319,356`, `ui/dialogs/assistant.js:189`, `ui/library/insights.js:114,261` | R36 |
| Z1-106 | Nice | open | `assistant_ask` edits the open photo but isn't queued: a Ctrl+Z pressed while it runs reaches Rust first, and its answer's state then shows the edits as if the undo hadn't happened. Batch commands that include the open photo are the same (out of Z1-25's scope) | `crates/amb-gui/ui/dialogs/assistant.js:150`, `ui/dialogs/plugins.js:243`, `ui/develop/styles.js:111` | R36 |
| Z1-107 | Should | fixed 9b8b3aae: set_param on both settings passes the check, and so do the app's own presets, luts and flat-fields folders. Left: a preset inside the library that itself names a LUT elsewhere still loads it, as it does when a person applies it | An MCP agent names any file through a setting: `edit_photo` with `amb:LUT="/any/file"` (or `amb:FlatField`, or a library preset that sets them) is saved, and the engine reads it with no `mcp_paths::allowed` check; `describe_photo`'s `not_rendered` echoes the first token of a line starting with a digit, `+`, `-` or `.` (`a table entry: "1abc" isn't a number`), says whether a path exists, and `render_preview` draws a readable `.cube` into the pixels. Found by review 12 | `crates/amb-engine/src/pipeline/settings/from_settings.rs:223,234`, `crates/amb-engine/src/lut.rs:50`, `crates/amb-cli/src/mcp.rs:255` | R37 |
| Z1-108 | Nice | open | The theme CSS warning has gaps: `squash_css` takes `/*` inside a quoted string as a comment (`a{content:"/*"} html{display:none} b{content:"*/"}` warns nothing), and `opacity:0`, `transform:scale(0)`, `clip-path`, `pointer-events:none` or a `position:absolute` overlay hide the editor with no warning. Found by review 12 | `crates/amb-gui/src/looks/check.rs:518-540`, `crates/amb-gui/src/looks/mod.rs:240` | R37 |
| Z1-109 | Nice | open | A Hub theme's warnings never reach the person before it is used: the Hub install keeps only errors and "Use now" applies it at once; the warning (which names Ctrl+Alt+L) shows only in Appearance, which such a theme may hide. Found by review 12 | `crates/amb-gui/src/hub/mod.rs:312-319`, `crates/amb-gui/ui/dialogs/hub.js:277-293` | R37 |
| Z1-110 | Nice | open | A Hub item's check error ("Can't be installed: …") and the Appearance dialog's problem list are plain text, while the Plugins dialog shows a plugin's load error with `lineError`: a checker change that breaks a built-in Hub item shows its error and a UI step still passes. Choose one rule for content-check errors. Found by review 12 | `crates/amb-gui/ui/dialogs/hub.js:221`, `ui/looks/looks-dialog.js:138`, `ui/dialogs/plugins.js:136` | R37 |
| Z1-120 | Must | fixed f04b3519: calls that name one file (photo, out, preset, references) wait for each other | Two `export_photo` calls to one new name now run together and both write: the second overwrites the first without `overwrite: true`, which the tool promises not to do (5 of 5; before S6-3's fix the second was refused). Key calls by `out` too | `crates/amb-cli/src/mcp_calls.rs` (`sidecar`), `crates/amb-cli/src/mcp.rs` (`export`) | R38 |
| Z1-121 | Must | fixed f04b3519: editor calls run one at a time in the order sent, and renders sent after them wait | `editor_run` calls sent together reach the editor in any order (19 of 20 runs; 0 of 20 before S6-3's fix): an undo or a rating can land before the edit or on another photo. Give the editor tools one key | `crates/amb-cli/src/mcp_calls.rs` (`sidecar`) | R38 |
| Z1-122 | Should | fixed f04b3519: model calls run one at a time; `choices.json` is written whole, and one that can't be read is an error. Left: an install goes on after a cancel (it only leaves a downloaded model), and the editor and `amb` choosing at the same moment can still lose one | `ai_models use` calls sent together lose choices (19 of 20 runs; 0 of 20 before S6-3's fix): `choose` reads, changes and writes `choices.json` with no lock and plain `fs::write`. An `install` also goes on after a cancel (read, not run) | `crates/amb-ai/src/store.rs:97-159`, `crates/amb-cli/src/mcp.rs` (`ai_models`) | R38 |
| Z1-123 | Must | fixed ad71b2da: a photo that can't be read is an error for every reader of its edit, and nothing is written; a TIFF or DNG of any size gives the packet its directory names, other files are searched up to 4 GB | `edit::inside` turns every read error into "no edit" (`.ok()??`): on a drive error, or for a photo over 1 GiB (a big panorama DNG, a scan), the photo opens with no edit, and the next save writes a sidecar that hides the real one. Older than Z1-13's fix. Return the error; with the packet read by its tag, the 1 GiB limit isn't needed for a TIFF or DNG | `crates/amb-library/src/edit.rs:53`, `crates/amb-presets/src/embedded.rs` (`read_embedded_xmp`) | R38 |
| Z1-124 | Should | fixed f04b3519: a child ends when the server is gone (its stdin closes) | When the AI app ends `amb mcp` by force, its child goes on: `match_look` with `apply` wrote the sidecar 11 s after the server was killed. Let the server write the result itself (S6-3's report asked for that), or end the child with its parent | `crates/amb-cli/src/child.rs`, `crates/amb-cli/src/mcp.rs` (`match_look`) | R38 |
| Z1-125 | Should | open | A watermark logo is capped by its decoded bytes (512 MB), then turned into 16 bytes a pixel: a 117 KB grey PNG takes 1.7 GB, one at the cap about 8 GB. Check its size in pixels first | `crates/amb-export/src/watermark.rs:329-334` | R38 |
| Z1-126 | Nice | open | `every_picture_decoder_runs_guarded` counts `load_unguarded(` as a `guarded(`, so it passes the old `raster.rs` with its unguarded EXIF read. Count whole words, and leave out definitions | `crates/amb-cli/tests/code_health.rs` | R38 |
| Z1-127 | Should | fixed f04b3519: one render at a time | Four full-size renders can now run at once over MCP: one 24 MP export peaks at 1.5 GB, so four take about 6 GB, and more for 60 MP raws (one measured, the rest worked out). Let one or two renders run at a time and keep the other workers for quick calls, which also keeps four slow calls from holding up a fifth | `crates/amb-cli/src/mcp_calls.rs` (`MAX_RUNNING_CALLS`) | R38 |
| Z1-128 | Nice | open | A cancel that lands while an export writes its file leaves `.NAME.amb-tmp-…` in the person's folder | `crates/amb-cli/src/child.rs` (`run_child`) | R38 |
| Z1-129 | Nice | fixed f04b3519: the test holds a slow call and asks for ping meanwhile | `the_reader_keeps_reading_while_a_call_runs` passes on the server before S6-3's fix: use a slow call and check that `ping` is answered first | `crates/amb-cli/tests/mcp.rs` | R38 |

## Codestyle rules proposed

For the owner. Each lands with its guard (a count that may only fall). The adopted ones are in [codestyle.md](../codestyle.md); the rest wait until a fix touches their area.

| Rule | Seen in | Guard |
|---|---|---|
| **Adopted 2026-11-30 (codestyle §12).** An app-owned file is written only through one `atomic_write` (unique temp name, `sync_all`, rename, error shown) | R1 (A, B), R2, R4, R5, R6 (every export writer), R8 | count of `fs::write(` in production code |
| **Adopted 2026-11-30 (codestyle §12).** A read error is not "no file": only `NotFound` means absent | R1 (A), R2, R5 (six more places) | count of `read_to_string(..).ok()` |
| **Adopted 2026-11-30 (codestyle §4).** No `.lock()?` or `.lock().ok()` on shared state: §4's `into_inner` helpers | R1 slice B | their count in `crates/amb-gui/src` |
| **Adopted 2026-11-30 (codestyle §12).** A command does no long work while it holds `state.session`, and a sync editor command takes no session lock | R1 (B), R3, R4 | count of sync commands whose body locks `session` |
| **Adopted 2026-11-30 (codestyle §12).** A name or path from the page passes one check before it is joined, read, written or opened | R1 (B), R4, R7 (MCP tool paths), R9 (paths from an index or the network stay inside their root) | count of `.join(id)` / `.join(name)` on command arguments |
| No `Catalog::all()` outside `catalog/` | R1 slice A | its count |
| A name, key or text from outside (preset, catalogue, plugin, command) passes one XML-safe check where the writer builds it | R2 | count of places that format an XML name or text without the check |
| **Adopted 2026-11-30 (codestyle §12).** Every list or size a command, file or the hub can make has a named `MAX_` cap, on area as well as sides | R2, R3, R5, R6, R8 (text before a loop) | review; a test per cap |
| **Adopted 2026-11-30 (codestyle §12).** A command over many photos collects each photo's error and goes on: no `?` inside a loop over photos | R1 (A11), R3, R5, R7 | count of `?` in such loops in `crates/amb-gui/src/commands` |
| **Adopted 2026-11-30 (codestyle §5).** Progress from Rust goes through `progress::throttled`, never a bare `emit("…-progress")` | R3 | count of bare progress emits |
| Never `clamp` with a bound from data (it panics when lo > hi): `.min(hi).max(lo)` | R3 | count of `.clamp(` with non-literal bounds |
| A URL's host is compared parsed, never with `starts_with` on the text | R4 | count of `starts_with("http` |
| A failure the user should know about is shown, not `eprintln!` | R4 | count of `eprintln!` in `crates/amb-gui/src` |
| A background or worker thread survives one bad item (`catch_unwind`), and a guard clears any flag it set | R4, R5 | review |
| A saved name that becomes a file name is checked for a clash before writing | R2, R4 | review |
| A shell-out with a list of paths takes them in chunks, and its result is checked by effect | R2 | count of `Command::new` taking a joined path list |
| A name made from a photo's file stem in a shared folder (output or temp) goes through `unique_name` | R5 | count of `file_stem()` joined to a folder outside `unique_name` |
| A loop that loads full-size frames holds at most N of them at once | R5 | `par_iter()` near `raw::load(` |
| Sizes and counts in an `Options` struct are checked by the operation, not only by its caller | R5 | review |
| A flag a command does not act on is an error (`--dry-run`, `--apply`) | R7 | a test of usage against the flags each arm reads |
| A photo's info is changed only through `amb_library::info::InfoChange` | R7 | count of `write_info(` outside it |
| A child process has a time limit | R7 | count of `.output()` outside one `run_child` |
| **Adopted 2026-11-30 (codestyle §3).** A guard test that cuts a file at `#[cfg(test)]` cuts only at the test module (today `effects.rs` counts 545 of 1969 lines) | R7 | the cut lives in one shared helper |
| `--json` is checked by running each command with it | R7 | a table in `json_output.rs` |
| A test that starts `amb` sets `HOME` and `XDG_CONFIG_HOME` | R7 | a test over `crates/amb-cli/tests/*.rs` |
| A function that calls itself over an input tree takes a depth cap | R8 | review |
| A cache's key holds everything that changes its result, the chosen model included | R3, R8 | review |
| Numbers parsed from file text pass one finite check | R8 | count of `as_f64()` and `parse::<f` outside it |
| A custom or user-added model or plugin is checked against the contract of the code that uses it | R8, R9 | review |
| A committed `plugin.wasm` is tested against its source for every choice of every parameter | R9 | the native-vs-wasm test |
