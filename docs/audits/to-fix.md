# Audit findings to fix

Every open finding from the audits, one row each. The report a row names has the case, the fix and the test to add. To fix one: take the row, set its Status to `in progress` with your branch, fix it with a test that fails on the old code (AGENTS.md), then set it to `fixed <commit>`. A row that turns out wrong becomes `not a bug: <why>`. Fixed rows stay until the next audit round, then go.

Groups: **Must** (bug, security, data loss, breaks at the expected load), **Should** (risky code without a test, real slowness, duplication, code that should not exist), **Nice**.

Report key: **R1** = [2026-11-30-library-protocol-gui.md](2026-11-30-library-protocol-gui.md) (slices A, B), **R2** = [2026-11-30-S1.md](2026-11-30-S1.md), **R3** = [2026-11-30-S2.md](2026-11-30-S2.md), **R4** = [2026-11-30-S3.md](2026-11-30-S3.md). IDs from R2 on are `<slice>-<number in its report>`.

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
| S1-1 | Must | open | A preset or catalogue can make a sidecar that no program can read | `crates/amb-protocol/src/state/plan.rs:207-211` | R2 |
| S1-2 | Must | open | One agent call can make a photo that hangs the editor every time it opens | `crates/amb-protocol/src/masks/fields.rs:515-529` | R2 |
| S1-3 | Must | open | Deleting 100 photos or more fails on Windows, and may "succeed" with files left | `crates/amb-library/src/files.rs:376-394` | R2 |
| S1-4 | Should | open | Reading a catalogue of 100k photos holds several GB in memory | `crates/amb-library/src/lrcat.rs:173-205` | R2 |
| S1-5 | Should | open | Flat and near-flat photos are all "similar", and chains join unrelated photos | `crates/amb-library/src/duplicates.rs:278-288` | R2 |
| S1-6 | Should | open | Bursts are broken when two cameras shoot together | `crates/amb-library/src/duplicates.rs:196-207` | R2 |
| S1-7 | Should | open | Grouping 100k photos is quadratic in two places | `crates/amb-library/src/duplicates.rs:213-227` | R2 |
| S1-8 | Should | open | Hashing reads the whole library when raws have a fixed size | `crates/amb-library/src/duplicates.rs:83-91` | R2 |
| S1-9 | Should | open | Eject may try to unmount a disk that is not removable | `crates/amb-library/src/import/eject.rs:88-91` | R2 |
| S1-10 | Should | open | Windows eject reports success when nothing was ejected | `crates/amb-library/src/import/eject.rs:36-43` | R2 |
| S1-11 | Should | open | Migration keeps an old sidecar and drops the catalogue's newer edits without saying which | `crates/amb-library/src/lrcat.rs:456-462` | R2 |
| S1-12 | Should | open | "Guess by look" compares every unplaced photo with every placed one | `crates/amb-library/src/places.rs:104-110` | R2 |
| S1-13 | Should | open | Writing place names can replace a sidecar that could not be read | `crates/amb-library/src/places.rs:424-437` | R2 |
| S1-14 | Should | open | One unreadable photo cancels the whole contact sheet | `crates/amb-library/src/contact.rs:83-91` | R2 |
| S1-15 | Should | open | Two watermark names can overwrite each other, and delete can reach outside the folder | `crates/amb-library/src/watermarks.rs:45` | R2 |
| S1-16 | Should | open | The published command schema rejects commands the program accepts | `crates/amb-protocol/src/schema.rs:123-128` | R2 |
| S1-17 | Should | open | Text from a command can hold characters XML 1.0 forbids | `crates/amb-protocol/src/convert.rs:159-166` | R2 |
| S1-18 | Should | open | Zero f-number counts as "wide open" in Insights | `crates/amb-library/src/insights/advice.rs:338-352` | R2 |
| S1-19 | Should | open | The GPX reader accepts positions that are not on Earth | `crates/amb-library/src/gpx.rs:38-44` | R2 |
| S1-20 | Should | open | The lens database installer has no size limit on unpacking, and keeps stale files | `crates/amb-library/src/lensdb.rs:137-141` | R2 |
| S2-1 | Must | open | A bulk job stops at the first bad photo, and the page is told nothing changed | `crates/amb-gui/src/commands/library.rs:192-196` | R3 |
| S2-2 | Must | open | Another writer's snapshots are dropped at the next Save | `crates/amb-gui/src/session/mod.rs:483-500` | R3 |
| S2-3 | Must | open | A size preset or collage template can ask for a picture too big for memory, and the editor aborts | `crates/amb-gui/src/sizes.rs:13` | R3 |
| S2-4 | Should | open | The open photo's lens profile goes stale after the lens database is downloaded | `crates/amb-gui/src/session/render.rs:19-31` | R3 |
| S2-5 | Should | open | A tiny image or tiny crop panics in the 100% view and poisons the session lock | `crates/amb-gui/src/session/render.rs:237-240` | R3 |
| S2-6 | Should | open | Long jobs have no Stop, and a second start runs alongside the first | `crates/amb-gui/src/commands/batch.rs:10-133` | R3 |
| S2-7 | Should | open | Whole-library payloads cross the IPC in one message | `crates/amb-gui/src/commands/catalog.rs:146-154` | R3 |
| S2-8 | Should | open | Seconds of compute run with the session lock held | `crates/amb-gui/src/commands/select.rs:36` | R3 |
| S2-9 | Should | open | Keyword edits read the whole catalogue once per keyword and copy `kw::apply` | `crates/amb-gui/src/commands/keywords.rs:22-36` | R3 |
| S2-10 | Should | open | The commands of this slice have almost no tests | `commands/batch.rs` | R3 |
| S2-11 | Should | open | Progress events are sent for every photo, with no throttle | `crates/amb-gui/src/commands/batch.rs:80-82` | R3 |
| S2-12 | Nice | open | A style's Amount is not clamped | `crates/amb-gui/src/commands/styles.rs:81-97` | R3 |
| S2-13 | Nice | open | A folder that can't be watched is silently not watched | `crates/amb-gui/src/commands/library.rs:129-132` | R3 |
| S2-14 | Nice | open | Encoding a preview drops the encoder's error and narrows the size to 16 bits | `crates/amb-gui/src/session/render.rs:533-541` | R3 |
| S2-15 | Nice | open | The same upsert and remove code is written three times, and ids are reused | `crates/amb-gui/src/borders.rs:84-111` | R3 |
| S2-16 | Nice | open | Near-copies in this slice | `commands/batch.rs:24-32` | R3 |
| S3-1 | Must | open | The assistant can send your API key to any host | `crates/amb-gui/src/assistant.rs:61-66` | R4 |
| S3-2 | Must | open | One bad field in `settings.json`, or an unplugged drive, wipes the user's settings | `crates/amb-gui/src/config.rs:7-12` | R4 |
| S3-3 | Must | open | Quitting with a failed save loses the open photo's edits without a word | `crates/amb-gui/src/main.rs:245-250` | R4 |
| S3-4 | Must | open | Long commands hold the session lock; the window freezes | `crates/amb-gui/src/commands/presets.rs:608-614` | R4 |
| S3-5 | Must | open | The background worker has no panic guard; one odd raw stops it and the Index button for the rest of the session | `crates/amb-gui/src/background.rs:64-99` | R4 |
| S3-6 | Should | open | `preset_submit` reads any file and puts it in a GitHub link | `crates/amb-gui/src/commands/presets.rs:441-461` | R4 |
| S3-7 | Should | open | Sharing to the hub has no server-side gate | `crates/amb-gui/src/commands/settings.rs:346-369` | R4 |
| S3-8 | Should | open | The background thumbnail fill re-checks the whole library every 30 minutes and retries bad files for ever | `crates/amb-gui/src/background.rs:137-155` | R4 |
| S3-9 | Should | open | "Save as preset" silently overwrites a preset of the same name | `crates/amb-gui/src/preset_files.rs:121-129` | R4 |
| S3-10 | Should | open | A preview image next to a preset hides the preset; the scan is quadratic | `crates/amb-gui/src/preset_files.rs:375-396` | R4 |
| S3-11 | Should | open | "Apply to many photos" writes a sidecar for a photo that is not there | `crates/amb-gui/src/library.rs:247-257` | R4 |
| S3-12 | Should | open | Smart collections parse the whole catalogue once per folder | `crates/amb-gui/src/library.rs:113-118` | R4 |
| S3-13 | Should | open | An assistant request that fails half-way hides the edits it already made | `crates/amb-gui/src/assistant.rs:383` | R4 |
| S3-14 | Should | open | AI-free is set late, inside the config-folder branch | `crates/amb-gui/src/main.rs:175-202` | R4 |
| S3-15 | Should | open | In AI-free mode the assistant still uploads the photo to a cloud AI (owner question) | `crates/amb-gui/src/commands/assistant.rs:100-118` | R4 |
| S3-16 | Should | open | Commands that write or open a page-supplied path | `crates/amb-gui/src/commands/collage.rs:186-224` | R4 |
| S3-17 | Nice | open | User-made looks and setups are written in place, and two setup names can share a file | `crates/amb-gui/src/looks/mod.rs:442` | R4 |
| S3-18 | Nice | open | Start-up failures only reach stderr | `crates/amb-gui/src/folder.rs:113-115` | R4 |
| S3-19 | Nice | open | One unreachable folder fails the whole multi-folder grid | `crates/amb-gui/src/library.rs:47-63` | R4 |
| S3-20 | Nice | open | Three copies of parts that exist | see the report | R4 |

## Codestyle rules proposed

For the owner. Each lands with its guard (a count that may only fall).

| Rule | Seen in | Guard |
|---|---|---|
| An app-owned file is written only through one `atomic_write` (unique temp name, `sync_all`, rename, error shown) | R1 (A, B), R2, R4 | count of `fs::write(` in production code |
| A read error is not "no file": only `NotFound` means absent | R1 (A), R2 | count of `read_to_string(..).ok()` |
| No `.lock()?` or `.lock().ok()` on shared state: §4's `into_inner` helpers | R1 slice B | their count in `crates/amb-gui/src` |
| A command does no long work while it holds `state.session`, and a sync editor command takes no session lock | R1 (B), R3, R4 | count of sync commands whose body locks `session` |
| A name or path from the page passes one check before it is joined, read, written or opened | R1 (B), R4 | count of `.join(id)` / `.join(name)` on command arguments |
| No `Catalog::all()` outside `catalog/` | R1 slice A | its count |
| A name, key or text from outside (preset, catalogue, plugin, command) passes one XML-safe check where the writer builds it | R2 | count of places that format an XML name or text without the check |
| Every list or size a command, file or the hub can make has a named `MAX_` cap, on area as well as sides | R2, R3 | review; a test per cap |
| A command over many photos collects each photo's error and goes on: no `?` inside a loop over photos | R1 (A11), R3 | count of `?` in such loops in `crates/amb-gui/src/commands` |
| Progress from Rust goes through `progress::throttled`, never a bare `emit("…-progress")` | R3 | count of bare progress emits |
| Never `clamp` with a bound from data (it panics when lo > hi): `.min(hi).max(lo)` | R3 | count of `.clamp(` with non-literal bounds |
| A URL's host is compared parsed, never with `starts_with` on the text | R4 | count of `starts_with("http` |
| A failure the user should know about is shown, not `eprintln!` | R4 | count of `eprintln!` in `crates/amb-gui/src` |
| A background thread survives one bad item (`catch_unwind`), and a guard clears any flag it set | R4 | review |
| A saved name that becomes a file name is checked for a clash before writing | R2, R4 | review |
| A shell-out with a list of paths takes them in chunks, and its result is checked by effect | R2 | count of `Command::new` taking a joined path list |
