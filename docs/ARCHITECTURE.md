# Architecture as built (November 2026)

The target architecture is in [SCOPE.md §9](SCOPE.md). This page describes what exists today.

**Short version:**
- Ambrotype is a Rust **library-first** project. The engine, preset reader, lens database and export are libraries.
- There are two front ends: the `amb` command-line tool and a desktop editor (`amb-gui`, Tauri 2).
- The GUI, the MCP server for AI assistants (`amb mcp`) and the CLI are all clients of the same libraries, through one command protocol, like FFmpeg/libmpv and their players.

## Crates

For the size of the code, run `python3 tools/code-metrics.py`. fmt, clippy and tests run in CI on Linux, Windows, macOS and Windows on ARM; the UI scripts on Linux. Sizes, the crate graph and the size budget: [design/structure.md](design/structure.md).

| Crate | Role | Main modules |
|---|---|---|
| `amb-presets` | Read and write settings, and the tag registry | `masks.rs`, `retouch.rs`, `stocks.rs`, `linked.rs`, `data/tags.json` |
| `amb-protocol` | Typed edit commands for GUI, CLI and AI | commands, queries, `sidecar`, JSON Schema |
| `amb-color` | Colour science | Temperature/Tint ↔ xy, matrices, Bradford adaptation, output colour spaces and generated ICC profiles, reading matrix ICC profiles, sRGB → monitor conversion (`display.rs`) |
| `amb-lens` | Lens profiles | lensfun and Adobe LCP readers, lens matching, interpolation, correction geometry |
| `amb-engine` | Raw decode and develop | The pipeline below; every model constant is in `Calibration` (JSON, fitted later against Lightroom) |
| `amb-ai` | Local AI models | `faces.rs`, `search.rs`, `net/`, `objects.rs`, `remove.rs`, `denoise.rs`, `archive.rs`, `data/models.json` |
| `amb-gpu` | GPU preview and AI kernels | The pipeline's stages as wgpu compute shaders; `nn.rs` |
| `amb-export` | Files out | `dng.rs`, `compare.rs`, `contact.rs`, `paper.rs`, `pdf.rs`, `video.rs`, `embed.rs`, `border.rs`, `collage.rs`, `watermark.rs`, `fonts.rs` |
| `amb-library` | Library operations on folders and sidecars | `edit.rs` (a photo's edit read one way: its sidecar, else the edit a DNG or a rendered image keeps inside its own file, else a new one; settings a Lightroom export marks as already applied are in its pixels and are not its edit; `load`, `run` and `query` for everything that changes or asks about an edit of a photo that isn't open, `inside` for `amb_ops::render::read_edit`), `info.rs` (a photo's rating, label, flag, keywords, place and stack in its sidecar; a first sidecar starts from what the photo keeps inside its own file, so it keeps that edit: `update_info`, `change_info`, `read_to_change`; `read_for_write` is the text any write of a sidecar starts from), `catalog.rs`, `folder.rs`, `lrcat/mod.rs` and `lrcat/sample.rs`, `lightroom.rs`, `files/`, `styles.rs`, `watermarks.rs`, `virtual_copy.rs` (making and finding virtual copies), `flat_fields.rs` (flat-field profiles by name), `keywords/` |
| `amb-ops` | Operations that render photos | `render.rs` (one photo with its sidecar to a file: `Sources` of lens and camera profiles, `read_edit`, `resolve`, `develop`, `photo`, `developed` (the full render, or the master's stop point); the editor's batch and library export, `amb render` and `Session::develop` all use it), `convert.rs`, `replay.rs`, `merge.rs`, `object.rs`, `snap.rs`, `burst.rs`, `cleanup.rs`, `collage.rs` (photos on a layout's pages, shape-fitted: `amb collage` and the editor's batch collage), `print.rs` (photos on pages in a layout, as a PDF: `amb print`, File → Print…), `style.rs`, `dust.rs`, `negative.rs`, `flat_field.rs` (a flat-field profile from a shot of the bare light; `amb flatfield make`), `frames.rs` (a half-frame or strip scan split into frames: the photo keeps frame 1's crop, each other frame is a virtual copy; `amb negative split`), `darkroom/` (`strip.rs`, `ring.rs`, `pick.rs`, `wedge.rs`, `zone.rs`: the test strip, the ring-around, Pick Better's pair, the step wedge and placing a spot in a zone: a photo printed several ways on one sheet), `export_batch.rs` (a folder tree to smaller copies, same structure; `amb render --recursive` and the editor's Batch export) |
| `amb-plugin` | The sandboxed plugin host | `manifest.rs`, `effect.rs`, `photo.rs`, `native.rs`, `fuji.rs` |
| `amb-plugin-sdk` | What plugins are written with; MIT OR Apache-2.0 | `lib.rs` |
| `amb-testkit` | Calibration tooling | Synthetic DNG targets (incl. a scanned negative), the Lightroom slider-sweep kit (its mask steps are made with `amb-protocol`'s mask commands) |
| `amb-cli` | The `amb` tool | `src/mcp.rs`, `src/organise.rs` |
| `amb-gui` | Desktop editor (Tauri 2) | Rust `Session` (open raw, undoable edits via `amb-protocol`, downscaled preview + histogram, sidecar save, export) behind Tauri commands; plain HTML/CSS/JS UI generated from the settings registry |

### `amb-presets`

- XMP (`crs:` Adobe tags plus our `amb:` tags), `.lrtemplate`, and XMP embedded in DNG and JPEG.
- The tag registry (`data/tags.json`).
- `color_grading.rs`: Color Grading's setting names as Lightroom keeps them (the shadow and highlight wheels' hue and saturation are its `SplitToning*` settings), the old `ColorGradeShadowHue`-style names Ambrotype once wrote (read as Lightroom's, by the parsers, the registry and the protocol), and Lightroom's Blending (100 for old split toning).
- `white_balance.rs`: the light sources `WhiteBalance` can name (Daylight to Flash) and the Temperature and Tint Lightroom gives each, the same on every camera. The engine reads a name without numbers by this table (`WhiteBalance::from_settings`); a Temperature or Tint in the settings wins. The protocol writes a light source's numbers when `set_param` sets its name, and makes it Custom when a slider moves (`after_set`).
- `process.rs`: which process version an edit is from (`is_old`: the engine reads an old edit's Basic sliders as today's), and the version a sidecar names when its edit names none (`with_current`: 15.4, as Lightroom Classic 16 writes, so Lightroom reads the edit as we do).
- `files.rs` (`amb_presets::files`): where app-owned files are written atomically (synced temp file, rename) and read for rewriting (only "not found" means no file).
- `finder_tags.rs`: a photo's keywords as the Mac's Finder tags (an extended attribute, a binary property list), called where info is written (`amb_library::info`, the editor's session) and where `amb-export` writes a file.
- Preset Amount scaling.
- AI-free mode (`ai_free.rs`): the process-wide switch, `check()` and `check_use()` (a model that only looks, `Use::Looks`, passes), `GATED_HOOKS` and `LOOKING_HOOKS`, and `left_out()` naming the AI parts an edit holds. The registry marks AI settings (`"ai": true`) and AI mask and spot kinds (`ai_mask_kinds`, `ai_mask_subtypes`, `ai_spot_kinds`) in `data/tags.json`. Design and rules: [design/ai-free.md](design/ai-free.md).
- The mask model (`masks.rs`): Lightroom's correction tags, slider units, parts.
- Spots (`retouch.rs`) and red eyes (`red_eye.rs`: `RedEyeInfo`'s strings, with the fields we don't read kept).
- `linked.rs`: where a sidecar's text comes from when a Lightroom catalogue is opened in place (the newer of the file and the catalogue's copy).

### `amb-protocol`

- Edit commands:
  - `set/adjust/reset_param`, `reset_group`, `reset_all`, `apply_preset`, `set_film_stock` (a stock's id, grain and glow in one step; reads `amb_presets::stocks`).
  - Mask commands: `add/set/paint/remove/duplicate/move_mask`, `list_masks`.
  - Spot commands: `add/set/remove_spot`, `list_spots`.
  - Red eye commands (`red_eyes.rs`): `add/set/remove_red_eye`, `list_red_eyes`.
  - Snapshots: `save/apply/rename/delete_snapshot`, `list_snapshots`. Each is one undo step (the history entry holds the whole list before and after); at most 50 per photo. The in-memory history is capped at 64 MB (`MAX_HISTORY_BYTES`); a history read from a sidecar has each step's name and value checked.
  - Undo and redo. Grouped commands (a plugin's, a preset's) are one undo step.
- While AI-free mode is on, `refuse_ai` refuses every command that would add an AI setting, mask part or spot (presets, snapshots, undo and redo too).
- Queries, and the JSON Schema.
- The sidecar merge keeps foreign metadata. The edit history and snapshots are stored in it (`amblib:History`, `amblib:Snapshots`). Text going into XML passes `amb_presets::xml::escape`, the one place that drops what XML 1.0 forbids.
- The AI settings reference.

### `amb-ai`

- Every model load, download and run calls `amb_presets::ai_free::check()` first (`check_use` for the tasks that only look, `LOOKING_TASKS`: search and faces), and the engine hooks for models that change pixels act as absent while AI-free mode is on ([design/ai-free.md](design/ai-free.md)); `amb-library` saves the setting (`ai_free.rs`, a damaged file means on) and `amb-engine` names what an edit leaves out (`ai_free.rs`).
- Faces and eyes (`faces.rs`): YuNet, its three grids decoded to boxes and eye points.
- Smart search (`search.rs`):
  - CLIP and SigLIP 2 models, each of an image half, a text half and a tokenizer.
  - Our own byte-pair tokenizer for both kinds.
  - Photos and words become unit vectors.
- Subject, Background and People masks:
  - A list of freely licensed models to install (`data/models.json`), the user's choice per task, and their own ONNX models.
  - Run on the GPU (`net/`): tract's simplified graph is walked layer by layer, each layer with a kernel in `amb_gpu::nn` on the GPU and the rest with tract on the CPU.
  - Small models, and all models when there is no GPU, run with `tract` on all cores.
  - Downloaded from their authors and checked by sha256. Results are kept per photo fingerprint.
  - Registered with `amb_engine::subject` by the editor and `amb` ([design/masks.md](design/masks.md)).
- AI Remove (`remove.rs`):
  - Big-LaMa, or MI-GAN for speed (its pixels are bytes, `input.pixels`).
  - Fills content-aware spots.
  - Registered with `amb_engine::retouch::set_inpainter` ([design/spot-removal.md](design/spot-removal.md)).
- AI Denoise (`denoise.rs`):
  - RawNIND's UtNet2 networks (GPL-3.0 or CC BY 4.0), from darktable-ai's model archive (`archive.rs` takes the files out of the zip).
  - Bayer: the sensor's samples, packed R, G, G, B at half size, in place of our demosaic; others (X-Trans): linear Rec.2020 after it.
  - 512-pixel tiles overlapping by 64, each scaled back to its input's brightness, blended with a feather.
  - Registered with `amb_engine::raw_denoise::set_raw_denoiser`; `amb_ops::denoise` writes the result as `<name>-Denoised.dng` with the photo's edit. `amb denoise`, the library's AI Denoise….

### `amb-gpu`

- The develop pipeline's stages as wgpu compute shaders, run from an `amb_engine::plan::Plan`.
- Stages without a kernel run on the CPU in between.
- `tables.rs`: the LUT, highlight roll-off and a camera profile's tables (`shaders/tables.wgsl`; the plans are `amb_engine::table_plans`).
- `fringe.rs`: Defringe and filling a lens correction's blank edges (`shaders/fringe.wgsl`, `blank.wgsl`; the plan's `Step::Defringe`, `Step::BlankFill`); a profile's tone curve (`Step::ProfileCurve`) is in `tables.rs`.
- `warp.rs`: stage 0's resample (lens corrections, Transform, crop) from the plan's `WarpPlan` (`shaders/warp.wgsl`; the plan is `amb_engine::lens::plan_camera`, the map `lens::LensMap`).
- Equivalence tests against the CPU pipeline ([design/gpu.md](design/gpu.md)).
- `nn.rs`: tensors and AI model layers, for `amb-ai`:
  - Convolution as a tiled matrix product, and transposed convolution.
  - Matrix products by strides.
  - Element-wise operations, copies and padding.
  - Reductions, softmax, RMS norm, max pooling and gather.

### `amb-export`

- Formats: JPEG, PNG, TIFF, WebP, AVIF, EXR and JPEG XL.
- Colour spaces, resize, output sharpening, EXIF, and the JPEG size limit.
- A smaller copy beside any export (`small_copy`): NAME-small.jpg under a size, as sharp as fits, with fewer pixels only below quality 85.
- Floating-point linear DNG for merged photos (`dng.rs`).
- A before/after web page with both photos inside (`compare.rs`; `amb share`, File → Share Before and After…).
- Contact sheets as film strips or a grid (`contact.rs`):
  - Filled by `amb_library::contact`.
  - `amb contact`, the library's Contact sheet….
  - With a `.pdf` output the pages go into one PDF (`amb_library::contact::write`).
- Paper sizes and print layouts as data (`paper.rs`, `data/papers.json`, `data/print-layouts.json`): one table for contact sheets and printing.
- Every file `amb-export` writes (pictures, DNG, MP4, PDF) goes through `amb_presets::files::write_atomic`; `amb_ops::output::refuse_own_files` keeps an operation from writing over its sources.
- Our own PDF writer (`pdf.rs`): pages of JPEGs and Helvetica text, PDF 1.4, no dependency; written whole or not at all.
- AV1 video in our own MP4 writer (`video.rs`, rav1e) for Edit Replay:
  - Frames come from `amb_ops::replay`.
  - `amb replay`, File → Export Edit Replay….

### `amb-library`

The library:

- The catalogue (`catalog.rs`): a SQLite index, in the config folder, of what was read from each photo's sidecar and raw header. It is checked against file sizes and modified times, so it can't go stale and can be deleted. `find` narrows with SQL (`catalog/search.rs`: rating, camera, lens, dates, and an FTS5 trigram table `photos_text` for free text; `Query::matches` still decides) and `smart::from_catalog` answers a smart collection from it for folders `index` read whole (the `indexed` table). `amb catalog`.
- Which files in a folder are photos (`folder.rs`).
- Keywords as a tree (`keywords/`): `parse_path`, the tree with counts, rename, move and remove on every sidecar (`Edit`), and synonyms in the config folder's `keywords.json` that `Query::with_synonyms` expands. The sidecar holds the paths as `PhotoInfo::keyword_paths` (`lr:hierarchicalSubject`). `amb keywords`, `commands/keywords.rs`, `ui/library/keyword-tree.js`.
- Library safety (`safety/`): SHA-256 checksums in the catalogue's `checksums` table (never dropped with the cache), `verify` for silent corruption, `check_backup` against a backup folder, `space` from the catalogue's rows, and weekly copies of the catalogue file in `backups/` (`VACUUM INTO`, newest 5 kept). Writes only that table and that folder, never a photo. `amb safety`, Organise ▾ → Check library… (`ui/library/safety.js`, `commands/safety.rs`).
- Import (`import/`):
  - Copy from a card or folder into dated folders, renamed from templates, with companions and duplicate checks.
  - Move instead of copy, picking photos, Stop, and eject (`import/eject.rs`: the system's own tool).
  - `amb import`, the editor's Import dialog.
- Collections (`collections.rs`) as small JSON files.
- Moving from Lightroom Classic (`lrcat/mod.rs` and `lrcat/sample.rs`):
  - Reads a `.lrcat` read-only and immutable with SQLite.
  - Writes each photo's sidecar from the catalogue's develop settings, XMP and library tables, and its collections as ours.
  - `amb lrcat import`, the library's From Lightroom….
- A catalogue opened in place (`lightroom.rs`):
  - The catalogues are listed, and each is read again when its file changes.
  - It answers `amb_presets::linked` for every sidecar read. A catalogue that can't be read now is "none" for display and an error for a photo's first sidecar (`linked::read`).
  - `amb lrcat open`, the Folders panel's Lightroom section, `ui/library/lightroom.js`.
- Places from GPX tracks (`gpx.rs`).
- Duplicates and bursts (`duplicates.rs`), its measurements kept in the catalogue.
- Moving, renaming and deleting photos with their companions, the trash, and finding photos moved outside the app (`files/`; carrying out a move is `files/moving.rs`).
- The library folders (`roots.rs`) and smart collections (`smart.rs`).
- Smart search over files (`search.rs`):
  - Each photo's vector is kept in the catalogue's `vectors` table until the file changes.
  - Ranked against words or another photo.
  - `amb search`, the library's Smart and Find similar photos.

Operations on photos:

- Raws to JPEGs (`convert.rs`):
  - The camera's own JPEG inside the raw via `raw::embedded_preview`, or Auto, or Match look to an edited photo, or a saved style (`style::apply_one`), solved small and exported full size.
  - `amb convert`, the library's Convert raws….
- An object selected (`object.rs`, `Selection`):
  - A mask on the frame from the object selector or the Subject model, its edge snapped to the photo's by a colour guided filter (`snap.rs`).
  - The shadow it casts (`shadow_of`): darker than round it, grown from where it stands. `set_shadow` takes it along.
  - `select_words`: what's named.
    - Found by asking the object selector about a coarse grid and the middles of the windows the search model finds most like the words (refined twice).
    - Each thing found is scored by the search model with what's round it greyed (`amb_ai::search::Words`: the words against what else a photo might be, as a softmax).
    - A smaller thing inside the best one is preferred, and as-good ones apart from it are added.
  - `remove`, `move_by` (a clone, then a Remove spot that leaves it alone) and `mask_dabs` (a distance transform's dabs for a brush mask).
  - Select object in `ui/tools/select.js`.
- An object in a box to one Remove spot (`object.rs`):
  - A click or a box is asked of the object selector (`amb_engine::subject::select`, SAM 2.1 tiny in `amb-ai/src/objects.rs`: the encoder once per photo, the decoder per click).
  - For a box without it, the Subject model on just the box.
  - Its outline is covered by dabs.
  - The Spot panel's Remove object….
- Red and pet eyes (`red_eye.rs`, over `amb_engine::red_eye`): the pupil at a point to an `add_red_eye` command; `amb red-eye`, the Red eye tool. [design/red-eye.md](design/red-eye.md).
- Dust and hairs to heal spots (`dust.rs`, over `amb_engine::dust`):
  - `amb dust`, the Spot panel's Find dust.
  - `area_image` and `along_image` look harder in a box or along a stroke (`find_in`, `find_along`, `GUIDED_DUST`); `amb dust --area`, `--along`; the Spot panel's Alt-drag and Find in stroke.
  - [design/dust.md](design/dust.md).
- Film negative rolls (`negative/`):
  - The analysis is frozen into settings, for one frame, or a roll is grouped into scenes by light with odd frames kept (`roll`), through `pipeline::negative_analysis`.
  - `amb negative analyze` and `amb negative sync`, the library's Sync negative roll….
  - `negative/frames.rs`: `find` gives the frames of a half-frame or strip scan from the border map `negative/frame.rs` shares with `detect_frame`; `amb_ops::frames` writes the crops and makes the copies with `amb_library::virtual_copy` (the editor's Split into frames…, `ui/develop/split-frames.js`).
- Look matching on files (`look.rs`; `amb match`).
- Explaining Auto and Match look: `amb_engine::matching::explain` turns the look before, the look aimed for and the look reached into one `Reason` per changed setting, with words from `crates/amb-engine/data/explain.json`; `MatchResult::reasons` carries them to `amb --explain` and `--json`, and the editor's "Why these changes" card (`ui/develop/explain.js`).
- Styles: a saved look that fits itself to each photo. `amb_library::styles` keeps Match look's target (the references' `LookStats`, with a tone / colour focus) as a JSON file in the config folder's `styles/`; `amb_ops::style` solves each photo's own settings to reach it, blended at an Amount, one undo step per photo. `amb style`.
- Flat-field: `amb_engine::flat_field` holds a profile (a grid of per-channel gains over the whole sensor, loaded and cached like a LUT, `amb:FlatField`) and applies it to the camera RGB at the top of `camera_stage` (the stage's input is a corrected copy, so crop, regions and preview copies agree; the GPU's deferred warp is off while it is set); `amb_ops::flat_field::make` measures one from a bare-light shot, `amb_library::flat_fields` keeps them by name in the config folder's `flat-fields/`; `amb flatfield`, `commands/flatfield.rs` and `ui/develop/flat-field.js` are glue.
- Watermarks: `amb_library::watermarks` keeps a named `amb_export::watermark::Watermark` as a JSON file (and its logo PNG beside it) in the config folder's `watermarks/`; the Watermark maker (`ui/dialogs/watermark-maker.js`, `commands/watermarks.rs`: its live preview is the export code path on the open photo) and `amb watermark` / `amb render --watermark NAME` read and write them.
- HDR merge into a DNG next to the brackets, panorama merge with lens corrections first, and focus stacking (`merge.rs`, over `amb_engine::merge`, `amb_engine::pano` and `amb_engine::focus`):
  - `amb merge hdr` / `amb merge pano` / `amb merge focus`, the library's Merge to HDR… / Merge to Panorama… / Focus stack….
  - [design/hdr-merge.md](design/hdr-merge.md), [design/panorama.md](design/panorama.md), [design/focus-stacking.md](design/focus-stacking.md).
- Best in a burst (`burst.rs`):
  - Each photo's sharpness on its faces or its sharpest part, and how open the eyes are, from faces found by `amb_engine::subject::faces` (YuNet in `amb-ai/src/faces.rs`).
  - Then ranked against the burst's other photos.
  - The library's Best in each burst, `ui/library/bursts.js`.
- Clean up (`cleanup.rs`): duplicates and bursts from `amb_library::duplicates`, bursts ranked by `burst.rs`, then blurry (against a floor and the shoot's middle sharpness), eyes closed and black or white frames; photos picked or rated are left out. `amb cleanup`, the library's Clean up…, `ui/library/cleanup.js`.
- `replay.rs` and `contact.rs` fill `amb-export`'s video and contact sheets (see `amb-export` above).

### `amb-cli`

The `amb` commands, by kind:

- Editing: `do` (the compact edit syntax), `edit`, `query`, `auto`, `match` (look matching, `amb_engine::matching`), `fuji`, `dust`, `negative`.
- The library and files: `import`, `catalog`, `info`, `tag`, `place`, `duplicates`, `search`, `lrcat` (`import`, `open`, `close`, `list`, `sample`), and `move`, `rename`, `sort`, `trash`, `keywords`, `collection` (`src/organise.rs`).
- Files out: `render`, `convert`, `merge` (`hdr`, `pano`, `focus`), `collage`, `contact`, `replay`, `share`, `slideshow` (opens the editor).
- AI, MCP and plugins: `mcp` (the MCP server, `src/mcp.rs`; its tool list `src/mcp_tools.rs`; paths limited to the library by `src/mcp_paths.rs`; tool calls run beside the reader, one render at a time and calls on one file in the order sent, `src/mcp_calls.rs`, and `notifications/cancelled` stops a child and an edit before it writes), `ref` (the AI core card), `protocol schema`, `settings reference`, `models`, `plugin` (makes, builds, checks and runs plugins), `editor` (drives the open editor over its agent control port, `src/editor_control.rs`).
- Measuring and tooling: `preset`, `stats`, `lens`, `profile`, `sweep`, `testimage`, `calibration`.

## Data flow of `amb render photo.nef out.jpg --preset look.xmp`

```
raw file ──rawler──▶ CameraImage (camera RGB, white = 1, per-channel clip levels, + metadata: lens, EXIF, orientation;
                     a DNG's gain maps applied, its warp and vignette opcodes kept as the photo's own lens correction,
                     or a maker's distortion tags: Sony's, amb-engine/src/sony.rs, or Nikon's,
                     Olympus's, Panasonic's and Fujifilm's, maker_lens.rs)
         (rawler decodes; we demosaic: RCD for Bayer in amb-engine/src/rcd.rs, our Markesteijn port for X-Trans in amb-engine/src/xtrans.rs)
         (then partly clipped highlights rebuilt from their other channels: amb-engine/src/highlights.rs)
JPEG/PNG/TIFF/WebP ──raster.rs──▶ CameraImage too: the image's RGB made linear by its ICC profile
         (sRGB if none), `rendered` set: relative white balance, no base tone curve, no default sharpening;
         the edits go to `photo.jpg.xmp`
         (every decoder call runs under `guarded` in amb-engine/src/decode.rs, so a panic on a crafted file is an error; a picture past `MAX_DECODE_PIXELS` is refused from its header first)
preset/sidecar ──amb-presets──▶ settings map (crs:/amb: tags) ──▶ DevelopSettings
                                       │ (lens profile resolved via amb-lens)
                                       │ (`from_settings` reads every number through `num`: finite, clamped to the registry's range)
                                       ▼
amb-engine pipeline (linear float RGB, rayon-parallel passes over one buffer):
  0  Lens Corrections (vignetting, CA, distortion), Upright + Transform, crop: one resampling pass
     (on the GPU path a kernel, from a grid of the map: lens/warp.rs, amb-gpu's warp.rs)
     (Upright found from the photo's lines on a ≤1024 px lens-corrected copy, upright.rs; or, when the
      sidecar keeps Lightroom's own matrix for the mode, `UprightTransform_N`, that one: transform.rs)
     → film negative conversion (optional; the film base from the whole scan, the levels inside the crop;
       with the paper curve, negative/paper.rs, a print's reflectance, and no base look in step 3)
     → Fade Restoration (optional, amb:FadeRestore, fade.rs: levels and midtones per channel in log, inside the crop)
  1  clipped channels → neutral, white balance (the camera's own channels scaled) + forward matrix (× Calibration primaries)
     → linear ProPhoto → our look's hue, saturation and value table, or the camera profile's (`camera_colour.rs`, `profile/`)
     → a look's table and curve, when the edit names one of Adobe's raw looks or a Camera Matching profile (looks.rs, data/looks.json)
     (a camera profile, profile.rs: its matrices, hue/sat map, exposure offset, look table)
     → Exposure → Calibration shadow tint → Defringe
     → spot removal (heal, clone and AI Remove, retouch/) → red eye and pet eye (red_eye/) → masks drawn (alpha per mask, mask/; polygon parts mask/polygon.rs, Auto mask strokes guided by the OkLab image in brush.rs)
     → local Exposure, Temp, Tint
  2  Dehaze (then local Dehaze) → glow: Lightroom's (Glow, GlowStyle …, glow/styled.rs), then ours: halation, bloom, diffusion, motion, streak (amb:Halation … amb:GlowSoftness, glow/) → highlight roll-off (amb:HighlightRolloff, rolloff.rs)
     → Texture / Clarity, then the masks' (a local Laplacian filter on the log of scene light, local/)
     → Point Color (point_color.rs) → HSL or the B&W mix, Saturation, Vibrance (mixer.rs) → post-crop vignette (effects/vignette.rs)
  3  base look (or the camera profile's tone curve) → Highlights/Shadows (local: guided-filter base) → Contrast, Whites, Blacks (global curve)
     → local tone sliders
  4  local Hue, Saturation and Color
  5  Color Grading (grading.rs) → parametric + point curves
     → a .cube LUT (amb:LUT, lut.rs)
  6  noise reduction → sharpening (then local Noise, Sharpness)
  7  grain → mask overlay (editor; painted after the scopes) → paint blank lens areas
                                       ▼
amb-export: orient upright → resize (Lanczos-3, linear) → output colour space
            → transfer curve → output sharpening → 8/16/32-bit → encoder + ICC + EXIF
```

`AMB_TIMING=1` prints each render stage's time to stderr (e.g. `render 3495 ms: dehaze 363, highlights/shadows 393, …`).

Speed today: a 24 MP raw with a typical edit renders in about 3.5 s on a 4-core CPU, plus about 2.5 s to decode it and write a full-size JPEG. Most of that is the CPU pipeline. The editor's preview and full-size exports (Export, Convert raws, `amb render`) can run on the GPU (`amb-gpu`, [design/gpu.md](design/gpu.md)), with the CPU as fallback; the 100% view stays on the CPU.

**The flat master** (`pipeline::render_master`) is the pass `measure_globals` stops at: the photo after stage 2 (glow and highlight roll-off), scene-linear ProPhoto, nothing after. `amb-export`'s `master.rs` writes it as a 16-bit TIFF, linear or ACEScct (`MasterCurve`), with an ICC profile of ProPhoto's primaries and the curve (`OutputSpace::icc_profile_table` in `amb-color`; the colorants carry the log curve's scale of about 222). `ExportSettings.master` selects it and `amb_ops::render::developed` renders for it (on the CPU).

**Region renders** (`pipeline::render_region`, for the editor's 100% view) develop only a rectangle of the output, with a margin as wide as the edit's filters reach (each spatial stage reports its reach: `local::reach`, `detail::noise_reduction_reach` and so on), started on a multiple of 64 pixels so subsampled filters see the same blocks. Every stage works on a `buffer::Tile`: it knows where its buffer sits in the full output, so the vignette, grain, masks and spots are placed and filter radii scaled as in the full render. A spot writing into the region pulls in what it reads (its ring and its donor, `retouch::footprints`). What the full render measures over the whole photo (`pipeline::Globals`: a film negative's levels, a faded print's levels, the haze estimates, Clarity's coarse levels, the colours under colour range samples) comes from `measure_globals`, a render of a 1600 px copy (colour samples from small full-size renders around them). The region then matches the same part of the full render to about 1e-6, except: haze and negative levels come from the small copy (a fraction of a percent), and noise reduction measures the noise on the region. A 24 MP 100% view takes about 3 s in a debug build, against about 33 s for the full render it replaces. While a slider moves, the 100% view shows a draft: the same window rendered from a reduced copy (about half a megapixel) with the measurements of the crop on screen, enlarged until the full-size crop arrives (`Session::region_draft`).

## Export (amb-export)

| Format | Bit depths | Colour profile | EXIF | Notes |
|---|---|---|---|---|
| JPEG | 8 | ICC | yes | quality, 4:4:4/4:2:2/4:2:0 (auto 4:4:4 at q≥90), progressive, optimised Huffman, **file-size limit** |
| PNG | 8, 16 | ICC | yes | |
| TIFF | 8, 16, 32 float | ICC | yes (Exif and GPS directories) | LZW, with the horizontal predictor for 8 and 16-bit (`tiff_file.rs`) |
| WebP | 8 | ICC | yes | lossless only (lossy needs libwebp) |
| AVIF | 8 | sRGB, Display P3, Rec. 2020 (CICP codes, no ICC) | yes | quality, speed |
| OpenEXR | 32 float | linear, unclipped | n/a | for compositing/HDR work |

- **Colour spaces:** sRGB, Display P3, Adobe RGB (1998)-compatible, ProPhoto RGB and Rec. 2020.
  - The ICC profiles are generated by us, so no profile files are shipped. They're checked with LittleCMS.
- **Resize to fit:** long edge, short edge, width, height, W×H, megapixels or percent. "Don't enlarge" is the default.
- **Output sharpening:** for screen, matte or glossy paper, at low, standard or high.
- **Metadata:** all, all except location, copyright only, or none. Exports are rotated upright and tagged orientation 1.
- **Not planned:**
  - HEIC/HEIF, because of HEVC patent licensing; AVIF covers modern HDR-capable delivery.
  - PSD; TIFF covers the Photoshop round trip.
- **Later:**
  - Lossy JPEG XL, and JPEG XL with an ICC profile and metadata (lossless sRGB JPEG XL exists).
  - Lossy WebP.
  - HDR AVIF/JXL.
  - DNG of the developed image.
  - Text watermarks in other fonts.
  - Export presets in the CLI (the editor has them).
  - Gamut mapping, instead of the current hard clip.

## The desktop editor (amb-gui, v1)

- **Shell:** Tauri 2, with the system webview (WebView2, WKWebView, WebKitGTK). The UI in `crates/amb-gui/ui/` is plain HTML/CSS/JS with no build step or npm. The window opens where and as big as it was left (`tauri-plugin-window-state`).
- **Where things are:**
  - Rust: `src/main.rs` holds startup; the app state is in `src/state.rs` and the saved settings in `src/config.rs`: one `Config` behind `AppState::prefs` (read with `prefs`, change with `change_prefs`, which saves). Every command is registered in `handler` in `src/commands/mod.rs`. The Tauri commands themselves are in `src/commands/`, one file per area: `appearance`, `assistant`, `batch`, `catalog`, `collage`, `connect`, `export`, `features`, `files`, `hub`, `language`, `library`, `menu`, `models`, `photo`, `places`, `plugins`, `preset_edit`, `presets`, `preview`, `sample`, `select`, `settings`, `tools` (plus `mod.rs`). Long jobs take a guard from `src/jobs.rs` (one running copy per kind, and a Stop flag the duplicates, bursts and Clean up loops read; `stop_job` sets it); progress goes out through `src/progress.rs` (`throttled`, `throttled_named`). Searches that take seconds (find dust, Select Object, Remove object) work on a `Work` copy of the open photo's pixels (an `Arc`) and settings with the session lock released, and are refused if another photo was opened meanwhile. The logic the commands call is in the other `src/` files (`session/`, `preset_files.rs`, `looks/`, `hub/`, …).
  - JS: `ui/core/core.js` (loaded first) holds the shared helpers: `invoke`, `$`, the shared state (`ui`), `toast`, `status`, `askYes`, `el` and the path helpers. `ui/core/photo-row.js` is the sideways row of photos (`photoRow`: wheel, drag-to-scroll, lazy thumbnails, clicks; the filmstrip and the Map's tray use it) and `dragToScroll`; `ui/core/lazy.js` the lazy thumbnail loader (`nearView` says when an element is near the view, `loadQueue` runs loads a few at a time; every thumbnail list uses it); `ui/core/pinch.js` the photo's gestures. `ui/develop/rows.js` holds the slider rows, `ui/develop/history.js` History and snapshots, `ui/develop/photo.js` opening and saving photos, and `ui/core/app.js` `init`, which wires the buttons. The preview loop and 1:1 view are in `preview.js`, the crop panel in `croptool.js`, the Presets panel in `presets.js` and the Export dialog in `export.js`; the other panels and dialogs each have their own file.
  - Monitor colour: `src/monitor.rs` keeps the profile in use (Settings → General: Automatic, Off or a file); the editor's session converts its JPEGs to it as they are encoded (`Session::on_screen`; thumbnails and the assistant's pictures stay sRGB). Linux only: macOS and Windows webviews match colours themselves.
  - Words: `t()` and `plural` in `ui/core/core.js` look the English text up in the chosen language (`ui/core/lang.js` loads it and translates the markup at startup); languages are files in `data/lang/` listed in `src/lang.rs`, and `keys.json` there is the generated table of every text (`tools/lang-table.py`). `zz` marks every text, for `tests/ui/language.js`. Design: [design/language.md](design/language.md).
  - UI tests: `ambrotype --ui-test SCRIPT.js` (`src/uitest.rs`) puts the script into the page, where `ui/core/uitest.js` runs it with its helpers and reports back; exports skip the save dialog. Scripts are in `tests/ui/`.
- **One code path:** the UI only sends `amb-protocol` commands (`set_param`, `apply_preset`, `undo`, …), so it behaves exactly like the CLI and AI clients. Panels and sliders are generated from the settings registry, so they always match the engine.
- **Preview:** rendered from an area-downscaled copy of the raw, at screen size, on the GPU when the edit is covered (`amb-gpu`), else on the CPU. Slider drags render with temporary overrides and don't touch history; release commits one undoable step. Requests are latest-wins, and a drag renders at 0.6× size.
- **AI-free mode:** `ui/dialogs/ai-free.js` and the editor commands `ai_free_get`, `ai_free_set`, `ai_free_info` and `ai_label` (`src/commands/models.rs`; `amb_ops::ai_label` holds the check, `amb ai-label` shows it). The switch is in Settings → AI models and the `ai-free-toggle` key action; one badge in the top bar shows AI-free, or the verdict of `ai_label` ("No AI marks", "AI in edit"), and the Export dialog repeats it; controls that end in a model carry `data-ai` and are turned off in one place (`aiFreeApply`), the mask and spot kinds coming from the registry; a note above the tool panels names what the open edit leaves out. Test: `tests/ui/ai-free.js`.
- **Features:**
  - open (dialog, drag-and-drop, command line)
  - Basic, Tone Curve (parametric), Color Mixer (HSL tabs), Black & White, Color Grading, Detail, Lens Corrections, Transform, Effects, Calibration and Film Negative panels
  - presets list (Lightroom's own folder when present, or added folders) with an Amount slider
  - history, undo/redo (a drag of a curve point or colour wheel, or a WB pick, is one step), before/after, histogram or vectorscope (a switch in the histogram panel; `amb_engine::scopes` counts both from the displayed pixels, `ui/develop/scope.js` draws it)
  - 1:1 view with panning, and the tools that work on the photo:
    - Only the tiles (256 px) the view needs are rendered (`render_region`), and kept until the committed settings change, so panning back is instant.
    - White-balance picker, clipping overlay, point-curve editor (RGB and per channel), colour-grading wheels.
    - Crop and straighten tool: draw a crop corner to corner like a screenshot, then adjust; aspect lock, size presets ([design/crop.md](design/crop.md)).
    - Mask tool (`ui/tools/masks.js`, `ui/tools/mask-draw.js`, `ui/tools/mask-panel.js`): linear, radial, brush, luminance and colour range masks with add/subtract/intersect and local sliders, drawn on the photo through `mask_frame`'s map ([design/masks.md](design/masks.md)).
    - Red eye (`ui/tools/red-eye.js`): red eyes and pet eyes; a click finds the pupil (`red_eye_at`), a drag gives it. [design/red-eye.md](design/red-eye.md).
    - Spot removal (`ui/tools/spots.js`): heal and clone spots with a suggested donor, and Remove spots filled by AI Remove (`spot_source`). Find dust adds a heal spot per speck and hair (`find_dust`); Alt-drag a box and Find in stroke look harder where pointed (`find_dust_in`, `find_dust_along`, `ui/tools/spots-dust.js`). [design/spot-removal.md](design/spot-removal.md), [design/dust.md](design/dust.md).
  - Guided Upright: guides drawn on the photo, which the Transform sliders straighten ([design/transform.md](design/transform.md)).
  - film negatives ([design/film-negatives.md](design/film-negatives.md)): Pick base, the base measured on the whole scan, the levels inside the crop, Auto off (every frame printed alike on a fixed density range), Expired film and Cast removal along the greys, and the paper curve (grades, split grade, preflash).
  - film base picker (`pick_film_base`: Pick base in the Negative panel; a click on clear film between frames sets `FilmBase*`, Alt-click forgets it; the WB picker shares `Session::shown_patch`, which follows the crop)
  - darkroom readouts (`negative_readout`: the range and the clipping at the scan, and with a point the density and zone there, `pipeline::negative_readout` over `negative/readout.rs`, read on the session's preview-size copy; Conversion section of the Negative panel, `ui/develop/darkroom.js`)
  - zone overlay (View → Zone overlay, `ui/develop/darkroom.js`: the preview's pixels by zone, drawn over it with `previewSample` / `previewPixels` / `placeOverPreview` from `ui/develop/zones.js`)
  - metering box (`meter_area`, `meter_area_shown`: Meter area in the Negative panel, `ui/develop/meter.js`; a box dragged on the photo as shown is kept in the stored orientation like the crop, `amb_export::geometry::stored_box`)
  - crop Level (the angle from the photo's long lines, `guide_lines`), guide lines the rotation snaps to, and crop to the view when zoomed in (`ui/tools/croptool.js`)
  - copy the photo to the clipboard (right-click on the photo: `copy_image`, an edited render through the clipboard plugin; `copy_text` for text)
  - right-column tabs (`.column-tabs` in `ui/looks/columns.js`, the chosen tab kept per layout in localStorage `amb.tabs`); the status bar is off unless Settings → General turns it on, and notes then show briefly over the photo (`#status-note`)
  - size presets (built-in for social sites and print, plus custom) for the crop aspect and exact-size export
  - **looks:** the toolbar, side columns and panels come from a layout file and the colours from a theme.
    - `src/looks/` validates (`check.rs`), stores and keeps setups (`setups.rs`) for them.
    - `ui/looks/layout.js` renders them (the columns, in `columns.js`; the Appearance dialog, in `looks-dialog.js`).
    - `ui/develop/controls.js` has the knob, bar, number, toggle and segmented controls.
    - `ui/looks/editor.js` (with `editor-keys.js` and `editor-inspector.js`) is editor mode, which edits a draft of the layout and re-renders it.
    - `ambrotype --check-look FILE...` validates layout and theme files (what AI assistants use, [ai/ui-layouts.md](ai/ui-layouts.md)).
    - Toolbar icons are our own line drawings (`ui/core/icons.js`); a layout with `"toolbar_style": "words"` (Beginner) shows words on every button.
    - Side columns are resized by dragging their inner edge: widths are kept per layout in the page's local storage (`colWidths` in `ui/looks/columns.js`).
    - A column scrolls as one: block headings stick and fold (`amb.fold.<block>`), a strip at its foot names the blocks below the fold, and History stays docked at the foot, outside any column tabs (`ui/looks/blocks.js`, `ui/looks/layout.js`). The presets block is a grid of previews from `preset_thumbnails`, made as tiles come into sight (`ui/develop/preset-grid.js`).
    - A layout with `"chrome": "hidden"` (Minimalism) hides the bars and slides the columns in over the photo from the window's edges (`applyChrome` in `ui/looks/columns.js`).
  - **slideshow:** `ui/library/slideshow.js`. Two image layers on black; each photo's large edited thumbnail (`bigImage`, cached with the library's), the next one fetched while the current shows; CSS classes give the change effect. Full screen through the `window_fullscreen` command
  - **second window:** `ui/viewer.html` with `ui/viewer/viewer.js`, a Tauri window labelled `viewer` opened by the `second_window` editor command (`crates/amb-gui/src/commands/window.rs`; the capability lists it). The main window's side is `ui/core/second-window.js`: `secondRefresh` (debounced 150 ms) sends `viewer-refresh` `{ mode, path, open, rating }` from where a settled preview is drawn, `photoChanged`, the library's selection and the task switch. The viewer draws with the same `preview` command (Develop) or `thumbnail` / `edited_thumbnail` (library) at its own size, so it needs no session of its own; closing it from either side sends `second-window-closed`. It loads only `core.js`, `lang.js` and `viewer.js` (`every_ui_script_is_loaded_once` knows)
  - **before / after split:** `ui/develop/split.js`. The "before" half keeps the crop, geometry and lens corrections, so both halves line up.
  - **side by side:** `ui/develop/side-by-side.js` (side, filled, or above and below). The zoomed view fills After's half (`photoArea` in `ui/develop/preview.js`); each After crop is followed by a Before crop at the same place, and Before is placed by what it shows (`sbs.before`), so the halves stay matched while it renders.
  - **follows outside edits:** `sidecar_watch` (`notify`) watches the open photo's sidecar; a change by another app or an AI agent over MCP is loaded as one undo step.
  - **tasks:** `ui/core/tasks.js` draws the task bar (Library, Develop, Film, Collage, then task plugins; what earns a tab: [design/tabs.md](design/tabs.md)).
    - Library opens the library, Collage the collage maker (back to the task you were in when it closes).
    - The others switch to a built-in layout, or the one the user picked in that task (localStorage `amb.tasks`).
    - Develop's Classic layout holds what were the Color and Retouch tabs: the Retouch tools under Quick fixes, a Colour tab of panels; tool blocks fold by their heading.
  - **custom interfaces:** `src/interface.rs` serves a folder with an `index.html` on the `ambui` scheme (`ambui://localhost/`, `http://ambui.localhost/` on Windows), only files inside it.
    - Tauri treats the app's own schemes as local, so the page calls the same commands.
    - Settings → General picks it: `set_interface` navigates the window and puts up a small menu with a way back. The open photo comes along through `take_initial_path`, and `open_photo` on the open photo keeps its session.
    - Installed ones live in `<config>/interfaces/`; `--builtin-ui` ignores the choice.
    - Guide: [ai/custom-interface.md](ai/custom-interface.md).
  - **connect an AI app:** `ui/dialogs/connect.js` (Help → Connect an AI App…) shows `amb mcp` with the path found by `commands/connect.rs` (next to the editor, else on the PATH) and the setup for the apps in `ui/ai-apps.json`; `open_terminal` opens the system's terminal in the open photo's folder with `amb` first on the PATH, and with an app's `agent` command starts that agent there, told where the built-in guides are (`amb_protocol::guides`, written to the app's data folder; also `amb docs` and the MCP resources)
  - **agents drive the editor:** `src/agent_control.rs` (off unless `Config::agent_control`): one thread on 127.0.0.1 and a free port, one JSON line per connection with the token from `<config>/agent-control.json` (0600, `amb_library::agent_control_file`); a request becomes the `agent-request` event, `ui/core/agent-control.js` answers via `agent_reply` (`actions` from `KEY_ACTIONS` + `menuItemOn`, `run` through `menuRunAction` as the menu does, `state`; `AGENT_DENY` lists what is refused). Client: `crates/amb-cli/src/editor_control.rs` (`amb editor`, MCP `editor_actions`, `editor_run`, `editor_state`). [design/ai-control.md](design/ai-control.md)
  - **Speed Edit:** `ui/develop/speed-edit.js` (Ctrl+drag changes the last slider `rows.js` noted).
  - **quick zoom:** `ui/develop/quickzoom.js` (box zoom, the loupe, peek on hover).
    - A right-drag box sets `ui.zoom.box`; `zoomScale` in `ui/develop/preview.js` turns it into a scale, and the zoomed view renders a region at 100% (at most 4096 px a side) that the page scales to fit.
    - The loupe asks `region` for a small square at 100% around the pointer, showing the preview enlarged until it arrives.
    - The box can be turned off in Settings (kept in the page's local storage, like the menu bar).
  - **teaching by showing:** `ui/help/teach.js`.
    - After an undo or redo (a History click, Ctrl+Z, or the arrow keys with History focused) the controls that step changed glow and slide to their value.
    - Help → Watch an edit replays the sample's History with a ghost cursor (`watchFlow`); any key or click stops it.
    - Holding Ctrl (⌘) shows each toolbar button's and task's key.
    - On a photo with no edit yet, Exposure, Highlights, Shadows, Temp and Vibrance glow faintly.
    - Help → Open the sample photo (or the empty screen's button) downloads a CC0 Nikon D750 raw from raw.pixls.us into `sample/` in the settings folder, checks its sha256, and adds an edit with one History step per slider (`commands/sample.rs`, `data/sample/d750.xmp`).
    - Hovering a task shows a sketch of its layout (`ui/core/tasks.js`).
    - A "?" by each setting (`ui/help/help.js`) shows its description on hover and, on click, a card with the `coach` text from `descriptions.json` (how it shows in a photo, when to raise or lower it), passed through `schema.rs`.
      - Words in it that are terms in `ui/basics.json` link to Photography basics (`ui/help/basics.js`): hover for a line, click to open the guide.
      - Tone and colour terms also light up their pixels on the preview (`ui/develop/zones.js`, computed in the page from the preview JPEG).
      - The guide's drawings are SVG from `ui/help/figures.js`.
  - **yes-or-no questions:** `askYes` in `ui/core/core.js` (the dialog plugin's message box). The page's own `confirm()` can't be used: the dialog plugin replaces it with a call that fails, so it never asks (a test keeps it out)
  - **hub:**
    - `src/hub/` reads a hub's `index.json` (https, or file:// for testing), checks each look file against its sha256, validates it and saves it as one of the user's looks. A plugin's or interface's other files are listed with their own sha256, and an interface holds only web files.
    - It also builds the GitHub link for submitting a look.
    - `ui/dialogs/hub.js` is the Browse dialog, with previews drawn from the looks' own data.
    - The hub repo is `Ambrotypehq/ambrotype-hub`. The app's built-in looks and starter presets are a copy of some of its items in `data/hub/` (`tools/sync-hub.py`), and the hub shows those as built in.
  - **settings and keyboard shortcuts:**
    - `ui/core/keys.js` has one table of actions with default keys; it runs the shortcuts, writes the toolbar tooltips and drives the Settings dialog (keyboard map, rebinding, clash checks). Only the user's changes are stored (`src/keys.rs`, in the settings file).
    - `ui/core/menu.js` builds the menu bar from the same table (`MENU_BAR`).
    - `ui/core/search.js` (Ctrl+K) searches that table with the settings, panels, presets and looks.
      - It sets a numeric setting from its name and a number ("exposure 0.7").
      - It finds what people want to do in docs/FEATURES.md (built in by `src/commands/features.rs`): a "How to" shows where it is, with buttons for the commands, panels, settings and buttons it names in bold.
    - `src/commands/menu.rs` puts the menu bar up (macOS always; Windows and Linux when Settings → General asks, kept in the webview's storage) and sends a chosen item back as a `menu` event.
    - The built-in layouts and themes are copies of the hub's, in `crates/amb-gui/data/hub/looks/` (`tools/sync-hub.py` copies them); the user's own are files in the config folder. Format: [ai/ui-layouts.md](ai/ui-layouts.md).
  - rating (keys 1–5), pick/reject flags (P, X, U) and keywords:
    - Flags are `amblib:Flag`, plus `xmp:Rating="-1"` for an unrated reject.
    - They are written to the sidecar at once (`amb_protocol::sidecar::with_info`: `xmp:Rating`, `dc:subject`, keeping `lr:hierarchicalSubject` paths in step).
  - rotate and flip (Ctrl+[ and Ctrl+], `ui/develop/info.js` `turnPhotos`): the turn is `tiff:Orientation` in the sidecar, as Lightroom writes it (`PhotoInfo::orientation`, through `library_set_info`'s `rotate`/`flip`). `amb_engine::orientation` composes turns and flips, and `raw::load` and the embedded previews apply the sidecar's orientation over the camera's, so everything that shows or exports a photo turns it. Pixels, crops, masks and spots stay in the stored orientation.
    - They are embedded in exports: XMP in JPEG/PNG/TIFF/WebP and IPTC keywords in JPEG (`amb-export/src/embed.rs`, added to the finished file), plus EXIF Rating and XPKeywords.
    - `amb render --rating 4 --keywords "a, b"` does the same from the command line.
  - filmstrip: the raws in the open photo's folder (`ui/develop/filmstrip.js`).
    - `src/folder.rs`: natural name order, ratings and edit state from the sidecars.
    - Thumbnails come from the camera's embedded preview via `amb_engine::raw::embedded_thumbnail`, cached on disk in the app's cache folder.
    - Opening another photo saves unsaved edits of the current one first.
  - long size lists (crop aspect, export size) use a drop-down with collapsible groups (`ui/core/picker.js`, layered over the native select): common sizes open, sites collapsed
  - file names from a template for batch exports (Import's tokens: `{name}`, `{seq}`, the capture date, `{camera}`; `amb render --out-dir --name` too)
  - preset choice "Apply to the original, not on top" (`#preset-from-original`): on, a preset replaces the look (crop, spots, masks, geometry and a negative's conversion stay); off, presets add up.
  - presets: hover to preview, ☆ to star as a favourite (shown first), right-click to apply only some setting groups (`apply_preset` `include_groups`)
  - export presets (the dialog's choices under a name, in the app's settings) and Resize by long or short edge, width, height, megapixels or percent
  - watermarks on export: text (GNU FreeSans Bold, bundled) or a PNG logo, in one of nine places, with size, opacity and a shadow (`amb_export::watermark`; `amb render --watermark`)
  - borders on export:
    - Presets (built-in and yours) with width, a deeper bottom, colour or the photo's own colour, keyline, rounded corners, "whole photo inside" for exact sizes, and a caption line from the photo's metadata (`border::caption_text`).
    - A live preview in the export dialog.
    - Captions and text watermarks pick a font from `amb-export/src/fonts.rs` (the editor loads the same files, `font_data`).
    - The editor's Frame panel (`ui/develop/frame.js`) draws the border with CSS around the preview and the text as an overlay, outside the edit, and fills the export dialog's Border and Watermark from it.
  - LUTs: Basic → Profile → LUT applies a `.cube` file with an amount (`amb:LUT`, `lut.rs`, [design/luts.md](design/luts.md)).
  - plugins:
    - `crates/amb-plugin` loads a plugin folder (`plugin.json` + `plugin.wasm`), checks it (no imports but the old `amb.log`, refused on Windows x64; log lines come back with the output), and runs it in the `wasmi` interpreter with an instruction budget and a 64 MB memory cap (a pixel effect's strip: up to 256 MB, by its size).
    - The input is JSON (settings, parameters, a seed, and with permission camera facts and statistics of a ~512 px render, `amb_plugin::photo`); the output is edit commands, limited to set/adjust/reset.
    - The editor runs them as one undo step (`run_plugin` in `src/commands/plugins.rs`; the list, approvals per fingerprint, install and sharing are in `src/plugins.rs`; the dialog is `ui/dialogs/plugins.js`).
    - Built-in plugins (Auto tone, Random look, Film recipe, Duotone, Light leak, Holographic, Hue trip, Paint, Tilt-shift, and the Trippy task) are embedded from `plugins/` (`amb_plugin::BUILTIN`). The built-in effects also run natively (`native.rs`: the same crates linked in, on all cores, only for the built-in module itself), a user's plugin always in the sandbox.
    - Effect plugins (`amb_plugin::effect`) export `amb_effect` instead:
      - The edit keeps them in `amb:Effects`.
      - The engine renders them after the LUT (`amb_engine::plugin_effects`, a CPU step in the GPU preview; an amount past 100 pushes the change further, and `where` (`Place`) keeps it to the highlights, midtones, shadows or a colour).
      - They go through a resolver the editor and `amb` register: colour effects as a 33³ table and pixel effects in strips.
      - `ui/develop/fx.js` draws them in the Effects panel.
    - `ui/help/tips.js` shows tips from the features list (while busy, and as search and filter hints; used commands skipped).
    - `ui/help/camsim.js` is Help → Camera simulator (a drawn scene through a pinhole camera; nothing edited).
    - `ui/tools/trip.js` has Trip me and the effect setter task tools use.
    - Task plugins (`"kind": "task"`, no module: a layout and tools, [design/plugin-kinds.md](design/plugin-kinds.md)) join the task bar (`ui/core/tasks.js`; their layouts as `plugin:<id>`, checked by `looks::check_layout`). Trippy is one (`plugins/trippy`).
    - Recipes (named parameter sets) come from the manifest or are saved in the app's config.
    - `amb_plugin::fuji` reads a pasted Fujifilm-style recipe into Film recipe's parameters, kept to its sensor generation's settings (the white balance shift is its own setting, `amb:WBShiftRed`/`Blue`), and runs it on an empty edit for a preset (Presets → Fuji recipe…, `fuji_recipe` in `src/commands/presets.rs`; `amb fuji`).
    - `amb plugin` in the CLI makes, builds, checks and runs them.
  - save as preset (`preset_files::save_preset`):
    - The open photo's settings minus the photo-specific groups (crop, local, retouch, transform, metadata, lens blur), written as a Lightroom-style `.xmp` preset into `<config>/presets/<group>/`, which the presets list always includes.
    - Save to… writes it anywhere (`save_preset_to`).
    - Share to the hub opens a pre-filled submission (`preset_submit`).
    - Show file reveals it (`reveal_file`).
    - The presets list skips a photo's own sidecar in a preset folder (`is_photo_sidecar`).
  - library (`ui/library/library.js`, `ui/library/library-grid.js`, `ui/library/library-actions.js`, `src/library.rs`; [design/library.md](design/library.md)):
    - The Folders panel (`ui/library/folders.js`): library folders from `amb-library::roots`, indexed in the background by `src/background.rs` (the loop: index, then thumbnails ahead; `commands/catalog.rs` has the manual Index); offline folders listed from the catalogue.
    - A folder as a grid, with a compare view for culling (`ui/library/cull.js`).
    - File care (`ui/library/organise.js`, `commands/files.rs`, `amb-library::files`): moves and renames with companions, the trash, finding moved photos, keywords and metadata templates.
    - Duplicates and bursts (`ui/library/duplicates.js`, `amb-library::duplicates`, its measurements kept in the catalogue).
    - Timeline and Map views (`ui/library/browse.js`, the Map's drag and zoom in `ui/library/map-touch.js`, shared with the place picker; places from GPX tracks by `amb-library::gpx` and guessed from placed photos by `amb-library::places` (`ui/library/guess-places.js`), set by `commands/places.rs`; pins drag in `ui/library/map-pins.js`; place names (city, state, country: `PhotoInfo`'s fields, `sidecar/write/names.rs`) are looked up by `amb-library::places::add_names` (`ui/library/place-names.js`, `amb place --names`)).
    - Insights view (`ui/library/insights.js`): how the photos shown were shot; its buckets come from `amb-library::insights`, which `amb insights` also uses. Timeline and Insights zoom through `ui/library/browse-zoom.js` (`wirePinchZoom`, a scale per view).
    - An Import dialog (`ui/library/import.js`, `amb-library::import`).
    - Collections (`ui/library/collections.js`, `amb-library::collections`, kept in the config folder).
    - Virtual copies (sidecars `IMG.copy-N.xmp`; `amb_engine::virtual_copy_of` / `source_path`).
    - Photos are read from the sidecars (ratings, `xmp:Label` colour labels, keywords) and the raw headers (capture time, camera, lens, exposure, in parallel) through the catalogue (`folder::catalog`), which also gives All photos (the Folders | All photos switch) and a Rated photos view.
    - A JPEG shot with a raw is one photo with the raw (`library_twin_jpegs`); Filter → File: JPEG only lists them, and Raw | JPEG (`cullComparePair` in `ui/library/cull.js`) is Compare with the two; its raw is always our render, never the camera's picture inside the file.
    - Stars in the filmstrip.
    - Develop or Esc opens the library's chosen photo (`leaveLibrary`).
    - Batch rating/label/keyword changes (the open photo's through its session).
    - Paste settings as `reset_group` + `apply_preset` (the source sidecar, limited to the chosen groups), the open photo as one undo step.
    - Batch export through the export dialog.
    - Edited thumbnails are rendered and cached until the sidecar changes (`folder::edited_thumbnail`), also for the filmstrip.
  - collage maker (`ui/collage/collage.js` and `ui/collage-*.js`, a full-window dialog; [design/collage-and-borders.md](design/collage-and-borders.md)):
    - Free layouts (frames moved, resized, turned and stacked by hand) are composited with a turned, soft-edged resample over what is beneath.
    - Collages save as `.ambcollage` project files (`collages::save_project` / `open_project`: photo paths full and relative).
    - Layouts (`ambrotype-collage/1`) are validated, laid out and composited by `amb-export/src/collage.rs` (cover fit with pan, zoom and quarter turns, rounded corners, a page planner that matches photo shapes to cell shapes).
    - `src/collages.rs` renders each photo from its raw with its sidecar edits (`Session::render_upright`, one photo at a time) into the canvas, then exports it; batches write numbered pages.
    - The canvas preview mirrors the Rust layout maths in JS and shows the photos' edits (`edited_thumbnail`).
    - The open photo's unsaved edits are saved before a collage export.
  - saved preset folders, and a feedback button that opens a pre-filled GitHub issue, or an email to ambrotypeapp@gmail.com for people without a GitHub account, or copies the report
  - save the XMP sidecar, keeping other metadata
  - export dialog
  - soft proofing (`OutputSpace::soft_proof`, set on the session with `set_proof`): previews and the 100% view clipped to an export space, with the colours beyond it marked
  - edit in another app (`edit_in` in `src/commands/export.rs`): a TIFF next to the photo (`session::edit_copy_path`, Lightroom's `-Edit` names), opened with the app chosen in Settings (or the system's default)
- **Not yet:** see [GAPS.md](GAPS.md) §2.

## What does not exist yet

- **A native GPU viewport.** The editor is complete (above), but previews are developed on the GPU and still sent to the page as JPEGs. All remaining gaps are listed in [GAPS.md](GAPS.md).
- GPU versions of spot removal and masks (they run as CPU steps inside the GPU preview), and caching per stage (region renders exist for the 100% view).
- Reading Lightroom's own Guided Upright guides ([design/transform.md](design/transform.md)).
- Adobe-like colour per camera: without a camera profile (DCP) on the computer, the tone is our fit to Lightroom's (`amb-engine`'s `base_curve.rs`), and so is the colour (`camera_colour.rs`, numbers in `data/camera-colour.json`): one hue, saturation and value table for every camera, and for ten cameras an exposure, two colour and two forward matrices.
- Masks, crop and spots from the assistant panel ([ai/assistant.md](ai/assistant.md)).
