# AI-free mode

Status: implemented 2026-11-24; its purpose written down 2026-11-30. One switch, **AI-free mode**, for people who must keep an "AI" label off their photos, and who need a switch they can trust.

## The purpose (it decides)

Social platforms label a photo "AI" when an AI model made or changed its pixels, or when its file carries an AI mark (a C2PA manifest, or an IPTC/XMP `DigitalSourceType` such as `trainedAlgorithmicMedia`). They don't tell a small AI edit from a picture an AI made. A label says the picture may not be a record of what happened, so news photographers, for one, have been told to avoid editors whose AI features get their photos labelled. AI-free mode is for them: with it on, a photo edited in Ambrotype doesn't get that label from us.

The promise follows from that: **with AI-free mode on, no AI model makes or changes a photo's pixels, and nothing in an exported file marks it as AI.**

**The purpose decides every case.** For a new feature, a gate or a rule below, ask one question: could this let an AI model make or change the pixels, or put an AI mark in the file? If yes, the mode stops it. If no, the mode allows it, even when a model is involved: a model that only looks at a photo and changes nothing is fine. A rule below that blocks more than that is stricter than the purpose and should be loosened ([GAPS](../GAPS.md)); one that blocks less is a bug.

Code: `crates/amb-presets/src/ai_free.rs` (the switch, `check()`, `left_out()`), `crates/amb-ops/src/ai_label.rs` (the label check; `amb ai-label`), `crates/amb-library/src/ai_free.rs` (the saved file), `crates/amb-engine/src/ai_free.rs` (what an edit leaves out), `crates/amb-gui/ui/dialogs/ai-free.js` (the editor), `crates/amb-cli/src/ai_free.rs` (`amb ai-free`). Guards: `every_model_path_passes_ai_free_mode` in `crates/amb-cli/tests/code_health.rs`, `crates/amb-ops/tests/ai_free.rs`, `crates/amb-cli/tests/ai_free.rs`.

## What the code does today

While the mode is on, no AI model that makes or changes pixels loads, downloads or runs. That holds for the editor, `amb`, the MCP server, the preview, export and batch operations. The models that only look (Smart search, Find similar, the eye finder in Best in each burst) still install and run: they change no pixel and mark no file (card F12, 2026-12-01). It also holds for a photo edited earlier: an edit that already holds an AI part still opens, but that part is left out of the picture and of every export.

The mode never changes an edit. The settings stay in the sidecar as they were; only the render leaves the AI parts out. Turn the mode off and they are back.

## What counts as AI, and what does not

AI is a **learned model**: a neural network trained on data. These are AI here. The first three make or change pixels, so the purpose stops them; the last two only look:

- the Subject, Background and People masks (and what builds on them: Select Object, Describe it, Remove object);
- AI Remove (spots of kind `remove` and `content-aware`);
- AI Denoise, and Lightroom's Enhance settings (`Enhance*`);
- Smart search and Find similar photos (the search model): only looks, to find photos;
- the eye finder in Best in each burst (YuNet): only looks, to pick a frame.

These are **not** AI, and stay on:

- the Sky mask (our own rules on brightness and colour), luminance and colour ranges;
- Auto, Auto tone and Auto white balance (statistics of the photo), Match look, Styles;
- heal and clone, Find dust, lens corrections, Upright, film negative conversion.

Nothing in a heuristic learns from data. If a heuristic is ever replaced by a model, it becomes AI here and gets the gates below.

## Why an AI agent or the assistant is fine

An AI assistant or an MCP client that edits through `amb` commands moves the same settings a person would: exposure, a curve, a mask drawn by hand. The pixels are changed by our own pipeline, which is not a learned model. Labels on social platforms come from generated content and from its metadata, not from who moved a slider. So the mode does not stop an assistant; it stops our models.

The same goes for the assistant's "Show it the photo": a small JPEG goes to a cloud model, which answers with settings. It makes no pixel and writes no mark, so the purpose allows it (decided 2026-11-30).

An assistant can still not add an AI part while the mode is on: those commands are refused (see below).

## The gates

Every way a model could run goes through `amb_presets::ai_free::check()` or the registry's flags:

- **Engine hooks** (`GATED_HOOKS` in `amb_presets::ai_free`): the subject finder and selector, the inpainter and the raw denoiser stay installed, and each acts as if absent while the mode is on. The editor can switch at run time. The face finder only looks, so it is in `LOOKING_HOOKS` and runs.
- **`amb-ai`**: every model load, every download and every run calls `check()` first (`model.rs`, `net/`, `store.rs`, `objects.rs`, `remove.rs`, `denoise.rs`). The tasks that only look (`LOOKING_TASKS` in `lib.rs`: search and faces) call `check_use(Use::Looks)` instead, which passes (`search.rs`, `faces.rs`, their downloads in `store.rs`, and `net::build_looking`). Describe it and Select by words use the search model to make a mask, so they keep their own `check()` (`amb-ops`'s `object/words.rs`).
- **`amb-ops`**: Select Object and its words, and AI Denoise, check first.
- **The protocol**: every command that would add an AI setting, an AI mask part or an AI spot is refused with `ai_free::MESSAGE`. That includes presets, snapshots, undo, redo, duplicate and a plugin's grouped commands (`refuse_ai` in `crates/amb-protocol/src/state/mod.rs`). The registry says what is AI (`"ai": true` in `crates/amb-presets/data/tags.json`, and the lists `ai_mask_kinds`, `ai_mask_subtypes`, `ai_spot_kinds`).
- **Render**: AI Remove spots and model mask parts render as nothing (an unsupported part does not fill the frame when inverted).
- **Export**: every export reports what the photo left out as `warnings`: batch (`amb_ops::export_batch`), the editor's single export, Convert raws and `amb render` (its own edit only, not a `--preset`).
- **The editor**: the switch, a badge, AI controls turned off (marked `data-ai`, driven from the registry's lists; `data-ai="looks"`, Smart search, keeps its AI tag and stays on), and a note naming what the open edit leaves out.
- **`amb ai-free [on|off]`**: shows or sets the saved switch.

## The label check

`amb_ops::ai_label::check` answers "will this photo carry something a platform may label AI?" for the editor's badge and Export dialog (`ai_label`) and `amb ai-label`. It sees one thing: the **AI parts the edit holds** (`ai_parts`). With the mode off they go into the export, and the verdict is `ai_in_edit`. With it on they are left out: the verdict is `clear` and `left_out` names them.

What it does not see is the source file's own markers (IPTC/XMP `DigitalSourceType` such as `trainedAlgorithmicMedia`, a C2PA manifest). An export writes **fresh metadata only**: EXIF built from the photo's camera data (`crates/amb-export/src/exif.rs`) and an XMP/IPTC packet of rating, label and keywords (`embed/mod.rs`). Nothing of the source's XMP, IPTC or C2PA is copied, in Convert raws too (the camera's own JPEG is decoded and re-encoded), so a source's markers never reach the file, and the check needs no scan of them.

**The rule: we never hide a provenance marker that is really there, and never write one.** AI-free mode leaves our own AI out; it must not launder anyone else's. Today the rule has a hole: because an export writes fresh metadata, a picture an AI made before it came in loses its mark on the way out and can look clean (see "Not yet" below). If an export ever starts copying source metadata, the check must scan the copied markers (a table of the `DigitalSourceType` values and the C2PA box) and say so in its verdict. A platform may also decide from the pixels, so the badge says "this shows what is in the file", not what a platform will do.

## The saved file and the fail-safe

The setting is saved in `ai-free.json` in the editor's config folder (`amb_library::ai_free`). `amb` and the editor read it at start-up. A missing file means off. A file that exists but cannot be read or parsed means **on**: someone who asked for AI-free photos is trusted over convenience.

## Rules for future work

Every new feature must respect the promise. A guard test fails for the first two; the rest are by review.

1. **Every new model load, download or run calls `amb_presets::ai_free::check()` first** (in `amb-ai`, or `amb-ops` for an operation that renders), or `check_use(Use::Looks)` for a model that only looks, whose task is then in `LOOKING_TASKS`. `every_model_path_passes_ai_free_mode` counts the load sites per file against those calls; a new site means a conscious edit of its table. A model whose output can reach the pixels (a mask, a fill) is never `Looks`, even if it was made to search.
2. **Every new engine hook** (`pub fn set_…` in `amb-engine`) is gated at call time and listed in `GATED_HOOKS`, or in `LOOKING_HOOKS` if it only looks. The test compares the setters with the two lists.
3. **Every new setting, mask kind or spot kind that needs a model is flagged in `tags.json`** (`"ai": true`, or its kind in the `ai_*` lists), so the protocol refuses it and `left_out()` names it. Without the flag the switch has a hole.
4. **A new control that ends in a model gets `data-ai`** (or is built from the registry's lists), so it turns off in the editor. The core still refuses it if the control is missed.
5. **A new AI feature gets a step in `crates/amb-ops/tests/ai_free.rs`**: counting hooks must see zero calls with the mode on and some with it off.
6. **Never turn the mode off for a person.** Only they do, in Settings, or `amb ai-free off`.
7. **Keep the words true**: a label or doc that says "AI" is for a model; a heuristic is not called AI (the Sky mask says so).

## Limits

- A plugin's wasm code cannot be inspected for its own AI: the mode cannot know what a third-party plugin does inside its sandbox ([../GAPS.md](../GAPS.md)).
- A photo that came out of another tool with an AI mark loses the mark in our export (fresh metadata), and the mode can't tell it was AI. See below.

## Not yet: knowing a photo was AI before it came in

The owner's idea (2026-11-30), not built ([GAPS](../GAPS.md)):

- **Detect** whether a photo is AI already: first from its file's marks (a C2PA manifest, an IPTC/XMP `DigitalSourceType`), which needs no model; later from its pixels, which needs a detector model. A detector only looks, so the purpose allows it.
- **Label** the photo with the result, in its sidecar, so the editor, `amb` and agents all see it.
- **A photo labelled AI is never refused; it shows a badge** (the owner, 2026-12-01), so the person knows. A detector can be wrong, so the label is never a verdict. The badge's text says: "This photo may have been made or changed by AI before it came here. We can't promise it wasn't; with AI-free mode on, we promise Ambrotype won't touch it with AI." The switch works as for any photo.
- **The promise is about what we do:** a clean photo edited with AI-free mode on stays clean. Every AI step checks the switch, as today.

- **The export keeps the source's AI mark** (the owner, 2026-12-01: it is honest). A photo whose file says it is AI (`DigitalSourceType`, a C2PA manifest) is exported with that `DigitalSourceType` in its XMP. A C2PA manifest itself can't travel: it is signed over the original bytes, so the export carries the `DigitalSourceType` its assertion names. We still never write a mark of our own.
- **AI-free works per photo** (the owner, 2026-12-01, "for now"): each photo has its own AI-free choice, kept in its sidecar, so a clean photo stays clean wherever it is opened. Today's one switch becomes the setting that applies it to every photo.
- **Should an export with an AI edit carry an AI mark of our own?** (asked 2026-12-01, the owner's call.) Today we never write one, and the editor shows the AI parts instead: the badge says "AI in edit" while the edit holds an AI part, and is worked out again after every change, so undoing the AI step makes it go away (`aiFreeNote` in `crates/amb-gui/ui/dialogs/ai-free.js`, called on every state change). The Export dialog says the same before the file is written. The choice left: write `DigitalSourceType` `compositeWithTrainedAlgorithmicMedia` into an export whose edit holds AI parts, always, never (today), or as a setting ("Mark AI edits in exported files"). With AI-free mode on it never applies: such an export holds no AI part. The suggestion: a setting, on by default, since it is honest and matches what the export of the source's mark (above) does.
- **AI tools are marked, and the first use warns** (card F16 in [audits/README.md](../audits/README.md)): every control that runs a model shows an "AI" tag (from the `data-ai` markers that already turn them off in AI-free mode), and the first AI step on a photo that holds no AI part asks once: "This uses an AI model, and a shared photo with an AI edit may be labelled AI. Go on?" So nobody marks a photo as AI without knowing, as happened to the news photographers.
  **Built (F16):** every `data-ai` control shows an "AI" tag in the theme colour `--ai` (`style.css`). `Session::execute_asking` (`crates/amb-gui/src/session/mod.rs`) answers `ai-ask` when `DevelopState::adds_first_ai_part` says an edit adds the first AI part; `runNow` (`core/app.js`) then calls `aiFreeAsk` (`dialogs/ai-free.js`) and runs it again with `aiOk`. The editor's batches (`apply_to_photos`, `paste_settings`, `styles_apply_batch`), `run_plugin`, `run_plugin_many` and Library Denoise ask too: a batch checks every target with `library::ask_first_ai` before it writes any, and Denoise asks every time. The assistant holds such an edit, and every later one in the same request, and the page asks after its reply (`assistant::Applied::Held`, `assistantRunHeld`); yes runs them as one undo step. `amb edit`, `amb do` and the MCP server's `edit_photo` have no one to ask, so they refuse with `Error::AiAsk` (dry runs too) unless sent with `--ai-ok` or `ai_ok` (`EditRequest::ai_ok`; the owner's decision, 2026-12-01). **Left:** `amb plugin`, Lightroom import and import presets carry `ai_ok` on (an existing edit or a plugin the person ran); the per-photo AI-free choice.
