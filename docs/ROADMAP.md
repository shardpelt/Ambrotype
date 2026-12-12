# Roadmap

Everything planned, in the order we mean to do it. What to do right now is in [WHATS-NEXT.md](WHATS-NEXT.md); what is missing or approximate in what already exists is in [GAPS.md](GAPS.md); how to split a file is in [codestyle.md](codestyle.md) §11.

## How to read it

Each section is a table: **Id**, **What**, **Size**, **Tier**, **Ready**, **Notes**.

- **Size:** S a day or two, M about a week, L more.
- **Tier:** who can build it, see [delegation.md](delegation.md): small, medium, large or top.
- **Ready:**
  - `ready`: a recipe ([recipes.md](recipes.md)) or a design doc covers it, so a medium model can start.
  - `brief`: a large model must write a brief first. Notes say what has to be decided.
  - `owner`: waits on the owner. Notes say for what.
- Ids never change and rows are not numbered, so adding a row touches one line.
- Done rows are deleted. The feature goes to [FEATURES.md](FEATURES.md) and one line to WHATS-NEXT's "Recently done".

## State

- **Branch:** `main`. Checks and test runs: [AGENTS.md](../AGENTS.md).
- **Name:** **Ambrotype**. The GitHub repo is `shardpelt/Ambrotype`.
- **Built:** what people can do is in [FEATURES.md](FEATURES.md), how it is built in [ARCHITECTURE.md](ARCHITECTURE.md), and what's missing in [GAPS.md](GAPS.md). Size of the code: run `python3 tools/code-metrics.py`.

## 1. First release (v0.1)

The repo is public, CI is green on every platform, and the `Release` workflow has run by hand ([releasing.md](releasing.md)). Left:

- [ ] Try the editor on the Mac: menu bar (and Interface → Back to the Built-in Interface), library, a custom interface, Connect an AI App… → Open a terminal here, export
- [ ] Try it once on Windows (same list; the terminal opens with `cmd`)
- [ ] Read `docs/release-notes/v0.1.0.md`, tag `v0.1.0`, check the draft release, publish
- [ ] After publishing: README's "no installers yet" becomes a link to the release

After the release: the owner's sample raw replaces the stand-in sample photo (see `sample-raw` in section 5).

## 2. Quick wins

Fastest first.

| Id | What | Size | Tier | Ready | Notes |
|---|---|---|---|---|---|
| `edit-inside-readers` | **The last three places that read a photo's edit from its sidecar only:** a virtual copy made in the library, AI Denoise's copy, and Find dust. On a DNG, JPEG or TIFF that keeps its edit inside the file and has no sidecar, the two copies start with no edit, and Find dust doesn't take the edit's own spots into account | S | medium | ready | Each reads `amb_engine::sidecar_text`: `create_from_sidecar` (`crates/amb-library/src/virtual_copy.rs`), `denoise` (`crates/amb-ops/src/denoise.rs`), `find_file` and `load_with_settings` (`crates/amb-ops/src/dust.rs`). Read through `amb_library::info::read_for_write` instead, as `amb_ops::frames` does: the sidecar's text, else the packet inside. A test per place that fails first. None of the three writes the photo's own sidecar, so nothing is hidden. Read in the code, not run. [GAPS §3](GAPS.md#3-library-and-catalog). Source: 2026-12-06 |
| `readme-screenshots` | **README screenshots again**, with the library (grid, Insights) and a Trippy edit | S | small | owner | Needs the owner's Fujifilm sample photos ([WHATS-NEXT.md](WHATS-NEXT.md)). Source: owner, 2026-11-11 |
| `trippy-past-range` | **Basic's sliders past their ranges in Trippy** (our own extra settings; Lightroom's ranges stay in the sidecar) | S–M | medium | brief | Decide: which sliders, how far, how they are stored. Source: owner, 2026-11-04 |
| `trippy-van-gogh` | **Van Gogh effect in Trippy**: swirling, thick brush strokes that follow the photo's edges (a painterly effect plugin, also in Trip me) | M | medium | brief | Decide: stroke field (flow along edges or a swirl), plugin or engine stage, speed on big photos. Source: owner, 2026-11-30 |

## 3. Big things

Most important first.

| Id | What | Size | Tier | Ready | Notes |
|---|---|---|---|---|---|
| `glow-styles` | **Glow as Lightroom 16 has it, what is left:** reading Lightroom 16 presets' Glow settings | M | medium | brief | Diffusion, Motion, Streak, Range, Warmth, Direction and Softness exist ([glow/](../crates/amb-engine/src/glow/mod.rs)). Lightroom's names (a preset saved in Lightroom Classic 16.0.1, 2026-12-02): `Glow` (the amount), `GlowStyle` (0 Diffusion, 1 Bloom, 2 Halation, 3 Motion, 4 Streak), `GlowRange`, `GlowSpread`, `GlowWarmth`, `GlowDirection`, `GlowDirectionalSoftness`; Range is off for Halation, and Direction and Directional Softness are on only for Motion and Streak; defaults Range 50, Spread 50, Warmth 0, Direction 0, Directional Softness 50. Decide: how they map onto ours, and the measured look. Source: Lightroom Classic 16, 2026-11-10 ([research/17](research/17-competitors-2026.md) "Recheck 2026-11-19") |
| `lr16-settings` | **Lightroom 16's newer settings:** the point curve's Refine Saturation (`CurveRefineSaturation`), colour grading and Refine Saturation inside a mask, Lightroom's own Glow in a mask, Hue, Grain and Point Color in a mask, and `ReshapeAmount`: name them in the registry, keep them through an edit, then render | M | medium | brief | Their scales and Lightroom's renders: [lightroom-trial-plan.md](lightroom-trial-plan.md) (Last batch). [GAPS §6](GAPS.md#6-local-adjustments-and-retouch), [§10](GAPS.md#10-presets-and-compatibility) |
| `language-table` | **One table for the app's words, and translations:** `t("English text")` looked up per language (as Laravel's JSON language files), markup translated at startup with no keys, a generated table of every text that also shows near-duplicate wording | L | medium | brief | Step 1 (the base) done 2026-11-15, step 2 (the sweep) 2026-11-20; steps 3 and 4 left: [design/language.md](design/language.md). Step 3 is not ready (2026-11-26): errors by code needs a design first (how `CmdError` carries a code and its values, and whether other crates' errors get codes too), and the settings' texts per language wait on `first-language`. Owner, 2026-11-13 |
| `explain-assistant` | **Explain the Assistant's edits:** the AI gives its own why for each change, shown on the Auto/Match look card (`explain.js`) | S | medium | brief | Auto and Match look already explain themselves ([FEATURES.md](FEATURES.md)). Overlaps `ai-coach`: brief them together |
| `agent-drives-ui` | **Agents driving the whole UI**, not only edits (menus, tools, brush strokes), with undo | M | large | brief | Decide: protocol commands for UI actions ([design/ai-control.md](design/ai-control.md)). What LightCraft's MCP does. Source: [research/17](research/17-competitors-2026.md) item 14 |
| `midi-controllers` | **MIDI controllers** for sliders | M | large | brief | Decide: the crate, the mapping file. Hardware consoles (Loupedeck-style). Source: RAWmakase |
| `face-part-masks` | **Face-part masks** (eyes, lips, skin) | M | large | brief | A new AI model: licence check ([own-models.md](own-models.md), `crates/amb-ai/data/models.json`). [design/masks.md](design/masks.md). Source: RapidRAW, watchlist 2026-11-04 |
| `teach-before-after-strip` | **Teach by showing, the rest:** a before/after strip per slider for this photo, on hover | M | medium | brief | [design/future-ideas.md](design/future-ideas.md#tutorial-mode) |
| `first-language` | **The first language file** (`crates/amb-gui/data/lang/<code>.json`): no translation exists yet, only the English tables (`keys.json`, `built-in.json`); the Language row in Settings shows once one does. The photography terms (`crates/amb-gui/ui/basics.json`) go in with it | M | small | owner | Step 4 of [design/language.md](design/language.md). The owner picks the language and who checks it; a small model drafts. Source: owner, 2026-10-20 and 2026-11-25 |
| `ai-coach` | **An optional AI coach** (bring-your-own-AI): explains why a preset looks the way it does, or suggests the next step, with only commands a user can use | M | large | brief | [design/future-ideas.md](design/future-ideas.md#tutorial-mode). Overlaps `explain-assistant`: brief them together |
| `surprise-locks` | **Surprise me, more:** scope to one panel, "mutate" around the current look, film stocks (keeping tone, colours or finish, and a seed, are done) | S–M | medium | brief | [design/future-ideas.md](design/future-ideas.md#randomize-button-surprise-me) |
| `auto-per-slider` | **Auto: Shift-click per slider**, Auto for Vibrance and Saturation, and "Auto in the style of …" via `amb match` | M | large | brief | [design/future-ideas.md](design/future-ideas.md#auto-button). Auto is fitted to Lightroom's (2026-12-11, [lightroom-trial-plan.md](lightroom-trial-plan.md) §6 Results) |
| `usage-insights` | **Usage insights** (opt-in, local counters of panels used, settings not rendered, timings, crashes) and "share usage report" | M | large | brief | [design/future-ideas.md](design/future-ideas.md#feedback-button-and-usage-insights). Decide: the counter file and what is shown before sending |
| `feedback-relay` | **Send feedback straight from the app** (a relay that files the issue) and `amb feedback`; a feedback label set and a monthly triage | M | large | brief | [design/future-ideas.md](design/future-ideas.md#feedback-button-and-usage-insights). Decide: who runs the relay |
| `film-scans-in` | **Scans in:** stitching a large negative | M each | large | brief | Split into five rows when briefed. Source: Film lab track item 8 |
| `film-bw-processes` | **B&W processes and finishing:** lith, cyanotype, Sabattier, chemical toners, edge burn, filed carrier, chroma denoise that keeps edges, a skin chroma ceiling | S–M each | medium | brief | Some as effect plugins ([design/plugin-kinds.md](design/plugin-kinds.md)). Monocard has these, plus developer and agitation, on its papers ([research/17](research/17-competitors-2026.md) "Recheck 2026-11-27"). Source: Film lab track item 11 |
| `film-metadata` | **Film metadata:** stock, camera and development per roll, search terms such as `film:… iso:>=400`, and a hot folder | M | large | brief | Touches the sidecar: decide the tags. Source: Film lab track item 12 |
| `film-print-proof` | **Printer and paper soft proof**, applied once to the composed page | M | large | owner | Needs the user's printer and paper ICC profiles. Source: Film lab track item 10 |
| `library-several-computers` | **A library on a NAS or synced folder** used from more than one machine, each with its own catalogue cache | L | large | brief | Source: Photo manager track item 8 |
| `library-videos` | **Videos:** list and play the clips next to the photos, with ratings and keywords | L | large | brief | Source: Photo manager track item 10 |
| `face-grouping` | **Local face grouping** (people by name), optional, off by default, never uploaded | L | large | brief | Model licence check first. Left out on purpose for now ([GAPS.md](GAPS.md#3-library-and-catalog)). Source: Photo manager track item 5 |
| `share-gallery-export` | **A slideshow as a video or web page, and a static web gallery** from a collection, with music | M | large | owner | [SCOPE.md](SCOPE.md) calls web gallery modules a non-goal for v1: the owner decides. Source: Photo manager track item 9 |
| `tethering` | **Tethered shooting** (libgphoto2) | L | large | brief | Phase 4 item in [SCOPE.md](SCOPE.md) §8; decide the crate and the platform story |
| `plugin-panels` | **Free-form plugin panels and dialogs** (effects get controls from their manifest only), and a JIT for pixel effects | L | large | brief | [design/plugin-kinds.md](design/plugin-kinds.md); [ai/plugins.md](ai/plugins.md) |
| `plugin-data-kinds` | **Data plugins** (presets, LUTs, profiles); recipes shared through the hub; CI that rebuilds hub plugins from source | M | large | brief | [design/plugin-kinds.md](design/plugin-kinds.md); [GAPS.md](GAPS.md#15-platforms-and-packaging) |
| `styles-hub` | **Share styles and watermarks in the hub** (a hub item kind for a style's look and for a saved watermark, as for presets and layouts) | S | medium | brief | Decide: the item's file (a style's JSON; a watermark's JSON plus its logo PNG), how the hub lists it, what a downloaded one shows. [design/customization-and-hub.md](design/customization-and-hub.md); `amb_library::styles`, `amb_library::watermarks` |
| `hub-ratings` | **Hub: ratings and screenshots**, very large layouts without a hand step | M | medium | brief | [design/customization-and-hub.md](design/customization-and-hub.md) §4 |
| `lightroom-layout` | **A layout and theme for people coming from Lightroom Classic:** presets and history on the left, one folded stack on the right in its order, a short toolbar, our own greys | M | medium | owner | The owner decides its name, and whether it comes with `lightroom-keys` as one choice. What a layout file can't say yet and what the theme may not copy: [research/18](research/18-lightroom-classic-interface.md) §6. Built-in layouts and themes are changed in the hub repo. Source: owner, 2026-12-07 |
| `lightroom-keys` | **Lightroom Classic's keys as a choice in Settings** (a shortcut set that ships with the app) | S | medium | brief | Decide: where Search, the viewer, Touch and the loupe go in that set. The keys side by side and the clashes: [research/18](research/18-lightroom-classic-interface.md) §4 and §7. Source: owner, 2026-12-07 |
| `ui-tests-more` | **The UI test scripts on macOS and Windows** (CI runs them on Linux only) | M | medium | ready | [recipes.md](recipes.md) (UI tests); `crates/amb-gui/tests/ui/`. Source: owner, 2026-10-22 |
| `generative-tools` | **Generative fill and expand, relight, face reshaping** | L | large | owner | Large models, outside our niche for now; [SCOPE.md](SCOPE.md) says "not planned" for relight. Owner decides. Source: Rembrandt, RapidRAW, Lightroom |
| `web-build` | **A web build or a self-hosted browser library** | L | top | brief | An architecture decision (engine in WebAssembly, library server). Source: LightCraft, Rembrandt |
| `android-app` | **An Android app** (iOS is effectively impossible under the GPL) | L | top | owner | [research/08](research/08-cross-platform-and-mobile.md); [SCOPE.md](SCOPE.md) §8. Owner decides if and when |

## 4. Gaps worth closing

What is missing or approximate in what exists, most important first. Each Notes cell links its section of [GAPS.md](GAPS.md).

| Id | What | Size | Tier | Ready | Notes |
|---|---|---|---|---|---|
| `gpu-preview-cpu-steps` | **GPU versions of the steps that still run on the CPU inside the GPU preview:** spot removal, masks (and Defringe while masks are on) and the mask stages after each global stage (the LUT, roll-off, a profile's tables and tone curve, Defringe and the lens edges run on the GPU since 2026-11-29) | L | large | brief | [design/gpu.md](design/gpu.md); [GAPS §13](GAPS.md#13-performance-and-gpu). Decide the order by measured cost |
| `gpu-stage-cache` | **Caching per stage** in the GPU preview, and region renders that take their globals from the whole photo, not a 1600 px copy | L | large | brief | [design/gpu.md](design/gpu.md); [GAPS §13](GAPS.md#13-performance-and-gpu) |
| `native-gpu-viewport` | **A native GPU viewport** instead of JPEG previews in the webview | L | top | brief | An architecture decision; wry `build_as_child` is X11-only on Linux. [GAPS §2](GAPS.md#2-ui); [research/08](research/08-cross-platform-and-mobile.md) |
| `gpu-precision` | **fp16 against fp32, storage-texture formats and buffer limits** measured on Intel, AMD, NVIDIA and Apple GPUs | M | large | owner | Needs several GPUs. [GAPS §13](GAPS.md#13-performance-and-gpu) |
| `perf-budgets` | **Benchmark CI and performance budgets** (slider latency, import, export, mask count, catalogue size) | M | large | brief | [GAPS §13](GAPS.md#13-performance-and-gpu); [SCOPE.md](SCOPE.md) §7 |
| `demosaic-choice` | **Demosaic choice** (AMaZE, LMMSE), X-Trans 3-pass, highlight rebuild past two clipped channels, capture sharpening | L | large | brief | [GAPS §4](GAPS.md#4-raw-decoding-and-colour) |
| `raw-support-gaps` | **4-colour CFA sensors, cameras without a colour matrix, a LibRaw fallback in a sandboxed helper**, and a camera-support process (fitted fallback profiles, sample submissions) | L | large | brief | [GAPS §4](GAPS.md#4-raw-decoding-and-colour); [GAPS §1](GAPS.md#1-product-legal-and-process) |
| `input-formats` | **HEIC, AVIF and PSD input**, LUT-based ICC profiles, a raw and its JPEG as two separate photos | M | large | brief | [GAPS §4](GAPS.md#4-raw-decoding-and-colour) |
| `adobe-raw-xmp-profiles` | **Read Adobe Raw `.xmp` profiles** (Adobe Color, the default) and decode Creative profiles (`Look`, `RGBTable`) | L | large | owner | Needs the two facts in Help wanted. [GAPS §10](GAPS.md#10-presets-and-compatibility); [design/camera-profiles.md](design/camera-profiles.md) |
| `base-look` | **Replace the placeholder base look** with fitted per-camera base looks. Part 1, the tone curve and an exposure per camera, is done (2026-12-11); a DNG's embedded curve and a Panasonic raw's own crop too; left: each camera's colour | L | large | owner | The trial's renders are collected (2026-12-07; [lightroom-trial-plan.md](lightroom-trial-plan.md), Finish as run, says which session is for what). [design/camera-profiles.md](design/camera-profiles.md); [GAPS §4](GAPS.md#4-raw-decoding-and-colour) |
| `tone-equaliser` | **Tone equaliser and a native scene-referred mode** (filmic, sigmoid, AgX) | L | large | brief | [GAPS §5](GAPS.md#5-tone-and-colour-models); [SCOPE.md](SCOPE.md) §3 |
| `legacy-tone-tags` | **Render the legacy tone-curve tags, custom white balance without Temperature, and the HDR editing tags** | M | large | brief | Touches presets. [GAPS §4](GAPS.md#4-raw-decoding-and-colour); [GAPS §10](GAPS.md#10-presets-and-compatibility) |
| `masks-unrendered` | **Render Moire, LocalHue, LocalGrain and LocalPointColors inside masks; depth-range masks** | M | large | brief | [GAPS §6](GAPS.md#6-local-adjustments-and-retouch) |
| `masks-ai-quality` | **Better Select Sky (sunset, storm), Select People as separate people, landscape parts** | M | large | brief | [design/masks.md](design/masks.md); [GAPS §6](GAPS.md#6-local-adjustments-and-retouch) |
| `blemish-heal` | **Blemish removal with the heal brush** good enough on real portraits | M | large | brief | A soft edge still mixes some blemish texture. [design/spot-removal.md](design/spot-removal.md); owner, 2026-10-19 |
| `ai-models-gaps` | **Super Resolution, Raw Details and Lens Blur (depth)** as local models, and a permissive-only model manifest with a CI gate | L | large | brief | Licence first: no non-commercial models. [GAPS §6](GAPS.md#6-local-adjustments-and-retouch); [GAPS §7](GAPS.md#7-detail-and-effects) |
| `lens-profiles-more` | **Built-in lens profiles in maker notes** (MFT, Fujifilm X, many compacts), Sony vignetting and CA tags, fisheye profiles | M | large | brief | [design/lens-corrections.md](design/lens-corrections.md); [GAPS §8](GAPS.md#8-lens-and-geometry) |
| `merge-gaps` | **HDR and panorama merge:** rotation and scale in alignment, JPEG brackets, Create stack, Boundary Warp, Fill Edges, opening Lightroom 16's merges (DNG 1.7 with JPEG XL) | L | large | brief | [design/hdr-merge.md](design/hdr-merge.md); [design/panorama.md](design/panorama.md) |
| `export-formats` | **Export gaps:** lossy WebP and JPEG XL, ICC and 10-bit AVIF, DNG of the developed image, HDR AVIF and JXL, gamut mapping, OpenEXR metadata | L | large | brief | [GAPS §11](GAPS.md#11-export); [ARCHITECTURE.md](ARCHITECTURE.md) "Export" |
| `ai-control-gaps` | **AI control gaps:** protocol `list_presets`, Assistant placing masks, crops and spots, a pending diff to Accept, Learn-my-style | L | large | brief | [design/ai-control.md](design/ai-control.md); [GAPS §12](GAPS.md#12-ai-control) |
| `wayland-colour` | **Wayland monitor profiles** (colord), LUT-based monitor profiles, thumbnails in the monitor's profile | M | large | brief | [GAPS §15](GAPS.md#15-platforms-and-packaging); [research/08](research/08-cross-platform-and-mobile.md) |
| `fuzz-and-fidelity-ci` | **Coverage-guided fuzzing** (cargo-fuzz), ICC and raw decoding fuzzed, a pinned `rust-toolchain.toml`, fidelity metrics in CI | M | large | brief | [GAPS §1](GAPS.md#1-product-legal-and-process); [GAPS §14](GAPS.md#14-testing-and-calibration) |
| `governance-docs` | **Governance:** contributor AI-use policy, a no-rug-pull charter, data-safety invariants, a decisions record (`docs/decisions/`) | S | medium | brief | [GAPS §1](GAPS.md#1-product-legal-and-process); [SCOPE.md](SCOPE.md) §10. The owner decides the policy |
| `cli-table` | **`amb` as a table:** its dispatch `match`, usage text, ~140 flags (parsed globally, so any command accepts any flag) and man page from one `COMMANDS` table, with flags per command | M | large | owner | Four hand-synced lists, and a flag is silently accepted by the wrong command. Decided: two steps, the table driving the existing `match`, then flags per command. Open: the shape of the per-command context. Trigger: a flag silently accepted by the wrong command, or `crates/amb-cli/src/main.rs` past its size again |
| `dialog-fragments` | **Dialog markup and CSS per feature:** a fragment `ui/<part>/<feature>.html` per dialog, attached on first open by a `dialog()` helper in `core.js` (the id test reading fragments too), and `ui/<part>/<feature>.css` linked in `index.html`. No build step, no modules | M | medium | owner | `index.html` and `style.css` are touched by over half of feature commits. Not now. Trigger: `index.html` past 3,000 lines, or agents working at once conflict there more than once a week |
| `ui-modules` | **ES modules or a framework for the UI** | L | top | owner | Not now ([design/structure.md](design/structure.md), "Not now"). Trigger: the shared scope causes a bug the unique-name test did not catch |
| `agent-measurement` | **Measure whether the agent maps help:** fresh agents on a fixed task set with and without recipes (rounds A1 and B1 are done) | M | large | brief | [design/agent-navigation.md](design/agent-navigation.md) |

## 5. Waiting on something outside

| Id | What | Size | Tier | Ready | Notes |
|---|---|---|---|---|---|
| `fit-model-constants` | **Fit the model constants to the trial renders** (Whites, Blacks, Shadows, Highlights, the parametric curve, Manual Distortion, the mask sliders, Color Grading's wheels, the vignette's Amount, negative Clarity and Dehaze, and grain done 2026-12-11/12): every `Calibration` section, Highlights/Shadows, tone, HSL, Texture, Clarity, Dehaze, sharpening, noise reduction, grain, vignette, masks, lens, Amount | L | large | owner | The trial's renders are collected (2026-12-07; [lightroom-trial-plan.md](lightroom-trial-plan.md), Finish as run, says which session is for what). Only fitted numbers go in the repo. [GAPS §14](GAPS.md#14-testing-and-calibration) |
| `fit-transform-crop` | **Check the crop's angle sign and corner semantics, Transform signs and strengths, and Upright against Lightroom** | M | large | owner | X and Y by frame shape match Lightroom's since 2026-12-11. The Transform sliders and Upright are rendered (2026-12-04, `8-transform`; 2026-12-05, `14-upright` and `16-own`). Upright's mode numbers follow Lightroom's since 2026-12-04, and Rotate's and Y's signs, the offsets and Aspect since 2026-12-05. Left: the tilt's curve, the focal length, Upright Auto and Level, and the crop. [design/crop.md](design/crop.md); [design/transform.md](design/transform.md) |
| `point-color` | **Point Color** (`PointColors`) and the B&W mixer fit | M | large | owner | The format is known (19 numbers per swatch: trial, 2026-12-03) and Lightroom's renders of nine swatches are in `lr-out/10c-redo`, one in a mask in `lr-out/19d-local`; a swatch whose sampled colour can't be is dropped. [GAPS §4](GAPS.md#4-raw-decoding-and-colour) |
| `fit-preset-amount` | **Measure Preset Amount and profile Amount**, and the tag registry's ranges, defaults and steps | M | large | owner | Preset Amount's maths and the registry's ranges are measured (2026-12-03) and ours match them since 2026-12-04 (`amb_presets::amount`, `tags.json`); the profile Amount is rendered (2026-12-04, `7-profiles`; [lightroom-trial-plan.md](lightroom-trial-plan.md) By hand as run, Profiles as run): left, fitting the profile Amount and the few Amount cases not measured (GAPS). [GAPS §10](GAPS.md#10-presets-and-compatibility) |
| `red-eye` | **Red eye and pet eye** | M | large | owner | The `RedEyeInfo` format is known from a Lightroom sidecar (trial, 2026-12-05), with Lightroom's renders of a red and a pet eye in `lr-out/15-hand`. [design/spot-removal.md](design/spot-removal.md) |
| `preset-corpus` | **Apply every preset the owner has to the ten raws** (an end-to-end preset test) and run `amb preset census` | M | medium | owner | The owner's preset collections are never committed |
| `color-chart-capture` | **A real ColorChecker capture** for colour fitting | S | small | owner | The synthetic chart is approximate. [GAPS §14](GAPS.md#14-testing-and-calibration) |
| `fujifilm-looks-fit` | **Fit the Film recipe looks** to in-camera re-renders of each film simulation | M | large | owner | Needs the owner's Fujifilm camera. [design/film-look-measurement.md](design/film-look-measurement.md) |
| `film-stock-profiles` | **Measured film stock profiles** from scans of real film shot with a reference target, and a way to share them as data | L | large | owner | Needs real film scans. [design/film-negatives.md](design/film-negatives.md) |
| `auto-density-default` | **Make Auto Density and Auto Grade the default** if they look right on a real roll | S | small | owner | The owner tries both switches ([WHATS-NEXT.md](WHATS-NEXT.md)) |
| `dust-infrared` | **Dust from a scanner's infrared channel** (a fourth channel or an `_ir` file) | M | large | owner | Parked until there is a scan with one. [design/dust.md](design/dust.md) |
| `mac-windows-check` | **Try the things only tried on Linux** on a Mac and on Windows: menu bar, trash, custom interfaces, release-build preview times (`AMB_TIMING=1`), GPU export and AI speed (`AMB_GPU=off`, `AMB_AI_GPU=off`) | M | medium | owner | Needs the owner's Macs and Windows machine. [GAPS §2](GAPS.md#2-ui); [GAPS §13](GAPS.md#13-performance-and-gpu) |
| `packaging-rest` | **Windows signing (SignPath), Apple signing secrets, Flatpak, MSIX, a universal DMG, auto-update** | M | medium | owner | Needs the owner's signing accounts and secrets. [releasing.md](releasing.md); [GAPS §15](GAPS.md#15-platforms-and-packaging) |
| `lrcat-real-catalogues` | **Try `.lrcat` import and opening in place on real Lightroom Classic catalogues** of several versions; convert smart collections | M | large | owner | Needs real catalogues. [design/library.md](design/library.md); [GAPS §3](GAPS.md#3-library-and-catalog) |
| `sample-raw` | **The owner's sample raw** replaces the stand-in sample photo | S | small | owner | After v0.1. Spec: a bright sky and deep shadows about 1 stop under, a colour cast with a grey in it, muted and saturated colours, a slightly tilted horizon, no people or private places, GPS stripped, CC0 or CC BY, DNG preferred, under 30 MB. URL and checksum in `crates/amb-gui/src/commands/sample.rs` |
| `counsel-review` | **A lawyer's review before 1.0** (or before donations at scale): purchased-preset seller licences, the DNG SDK licence against the GPL, the patent notes | S | small | owner | Needs counsel. [legal.md](legal.md); [GAPS §1](GAPS.md#1-product-legal-and-process) |
| `trademark-search` | **Trademark searches** (TMview, WIPO, USPTO, EUIPO) for Ambrotype, and own the `amb:` namespace domain | S | small | owner | [SCOPE.md](SCOPE.md) "Name"; [legal.md](legal.md) |
| `owner-decisions` | **Decisions only the owner can make:** the funding model, the fidelity target that defines "compatible" (proposal: median dE00 < 2, p95 < 5 over the top 20 tags), who holds the Lightroom subscription, contacting RapidRAW's maintainer, a usability test with Lightroom switchers, the cloud Lightroom API or computer use for the trial's part 4 | S | small | owner | [GAPS §1](GAPS.md#1-product-legal-and-process); [SCOPE.md](SCOPE.md) §12; [lightroom-trial-plan.md](lightroom-trial-plan.md) |
| `scroll-mode-choice` | **Confirm the side columns scroll as one**, or bring back the switch between one scroll and blocks that each scroll | S | small | owner | The switch was built and removed on 2026-11-10 ("one scroll won"); not recorded as the owner's choice. Source: owner, 2026-11-10 |
| `reddit-threads` | **Paste Reddit threads by hand** for the recheck (our tools cannot read Reddit) | S | small | owner | [research/watchlist.md](research/watchlist.md) |

## Help wanted

Things anyone with the right kit can do; open an issue first so two people don't do the same one.

- **Try the editor on a Mac or Windows machine** and report what feels wrong (the Feedback button opens a pre-filled GitHub issue, or an email without a GitHub account). Most testing so far is on Linux.
- **Run `amb preset census <your preset folders>`** and share the output (setting names and counts only, no preset files). It ranks what to build next.
- **Lightroom samples:** if you have Lightroom, the measurements in [lightroom-trial-plan.md](lightroom-trial-plan.md) let us fit our models (kit: `tools/lightroom-kit/make-kit.sh`). Share only fitted numbers, never Adobe's renders or files.
- **Film simulation references:** raws plus in-camera re-renders with each film simulation, so the Film recipe looks can be fitted ([design/film-look-measurement.md](design/film-look-measurement.md)).
- **Creative and Adobe Raw profiles** (`Look`, `RGBTable`) need two facts: the 85-character alphabet the DNG SDK uses for `Table_<md5>` text, and the names of the `crs:` properties that hold table fingerprints in an Adobe Raw profile `.xmp`. Facts only; copy no table data.

## Working notes

- Parallel agents, the checks to run and the Linux packages the editor needs: [AGENTS.md](../AGENTS.md) and [desktop-setup.md](desktop-setup.md). A debug `target/` grows to about 20 GB.
- Workflows (multi-agent orchestration) need explicit opt-in per session.
