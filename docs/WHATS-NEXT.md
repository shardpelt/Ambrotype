# What's next

A short running list, kept up to date as work lands. Newest decisions first. Everything planned, in order, is in [ROADMAP.md](ROADMAP.md); what's missing is in [GAPS.md](GAPS.md). Projects we researched, and when we last checked them, are in [research/watchlist.md](research/watchlist.md).

## Waiting on the owner

0. **Sample photos from your Fujifilm** (owner, 2026-11-11): a few raws if you have them, JPEGs are fine too (JPEGs show the library, Insights and the look presets well; raws are needed only for the raw pipeline and Convert raws). For the README screenshots and the sample photo.
1. **v0.1.0:** try the editor on a Mac and once on Windows (the list is in ROADMAP.md's v0.1 checklist), then say go: tag, check the draft release, publish, and point the README at it.
2. **Auto Density and Auto Grade on real negatives:** try both switches (Negative panel, beside Auto) on a roll. If they look right, they become Auto's default.
3. **GPU speed:** export a 24 MP raw on the Mac with and without `AMB_GPU=off` (both are tiled or whole as the GPU's memory allows). And AI on the GPU: time Select object's first click and an AI Remove with and without `AMB_AI_GPU=off` (Settings → AI models says where they run).
4. **Your sample raw** to replace the stand-in sample photo, after the release.
5. **A Lightroom 16 preset with Glow** (2026-11-19): in the Lightroom trial, save a preset with Glow on (any style, Range and Warmth moved off their defaults), or one of Adobe's ten Glow presets, and send the `.xmp`. Its setting names let us read Lightroom 16's Glow (`glow-styles`).
6. **The first language** (2026-11-25): which language comes first, and who checks the draft. Every text is ready to translate, but no language file exists yet (`first-language`).
7. **The audit and fix run** (2026-11-30, running on its own, [audits/README.md](audits/README.md)): what it needs from you is listed here as it comes up. To stop it, delete the scheduled task "Resume audit and fix run".
   - **AI-free, a photo that was AI before it came in** ([design/ai-free.md](design/ai-free.md), "Not yet"): a pixel detector can be wrong, so what may a person do about a false "AI"? Should an export of a photo labelled AI keep the source's AI mark instead of dropping it? The switch is one setting today; your idea makes it answer per photo: is that what you want?
   - **Merge into `main`?** All the run's work is on `claude/gracious-fermi-7ixsgq`, each fix checked with its crates' tests. `main`'s CI was already red (Windows clippy, the UI test step's time limit); the branch fixes both. Say if I may merge it into `main`, or merge it yourself.
   - **Faster debug builds for the UI tests?** Each UI script takes about 30 s because the engine runs unoptimised in debug builds (to-fix L3). Optimising `amb-engine`, `amb-color` and `amb-lens` in the dev profile (as `rawler` already is) would make the UI tests and the debug editor much faster, and their compiles slower. Yes or no.
   - **A test only you can do:** with Lightroom's trial, open a real catalogue in place, edit a photo in Ambrotype, then touch another photo in Lightroom: does Ambrotype keep its edit? (to-fix A21-2: the catalogue's file time is compared as a whole.)

## Up next

The order is [ROADMAP.md](ROADMAP.md)'s. The first open rows:

- **The first language file** (`first-language`): once the owner picks the language, a small model drafts `data/lang/<code>.json` (the photography terms with it), a person checks

Not ready yet (need a decision before a brief):

- **Rust's words** (`language-table` step 3): how errors carry a code and their values; the settings' texts per language wait on the first language ([design/language.md](design/language.md))

## Recently done

The newest 15. Older ones are in [CHANGELOG.md](CHANGELOG.md): look there for anything not listed here. When a new line goes in, move the oldest there.

- 2026-11-30: **Themes get three corner sizes and their own CSS**: `radius-box` (lists, tiles, cards) and `radius-pop` (dialogs, menus, toasts) beside `radius` (controls), both falling back to it; and a `css` string drawn over the editor's, checked so it can't load files or reach the network ([ai/ui-layouts.md](ai/ui-layouts.md)). Van Gogh uses both.
- 2026-11-30: **Van Gogh layout and theme** (Appearance, Ctrl+L): the photo first with the panels in three tabs (Light, Colour, Finish), and a night-blue, chrome-yellow theme with small corners, no glow or glass and body text over 4.5:1, after the anti-template advice of the unslop-anything skill (MIT). (hub `looks/`, synced in)
- 2026-11-30: **A flat 16-bit master** (`print-layouts`, its last item): Export → Master for other editors (or File → Export Flat Master…, `amb render PHOTO --master log|linear --out X.tif`) writes the photo at the end of stage 2 (`pipeline::render_master`: crop, lens, negative, white balance, Exposure, Dehaze, roll-off; no tone, colour, detail or effects) as a 16-bit TIFF, linear or ACEScct log, ProPhoto, with an ICC profile of the curve (`amb-export`'s `master.rs`). Made on the CPU (the GPU plan has no stop point there); the ICC's 16-bit curve table is coarse in deep shadows, the pixels are exact. Untried in Resolve, Photoshop or Lightroom.
- 2026-11-30: **Split a scan into frames** (`film-scans-in`, part): a half-frame pair or a strip shot in one go becomes one photo per frame; the photo keeps frame 1, each other frame is a virtual copy with the same edit (`negative/frames.rs`, `amb_ops::frames`, `amb negative split`, Film Negative → Split into frames…, `tests/ui/split.js`). Virtual copies are made in `amb_library::virtual_copy`. Left in the row: flat-field, channel bleed, stitching.
- 2026-11-30: **Channel bleed** (`film-scans-in`, part): six `amb:Bleed**` settings (−50 to 50 percent) take dye crosstalk out of a negative's densities, inside the conversion and in the levels' measurement (`negative/bleed.rs`); Film Negative → Channel bleed. No per-film table and no colour-chart measuring yet ([GAPS.md](GAPS.md)).
- 2026-11-30: **Flat-field profiles** (`film-scans-in`, part): a shot of the bare light makes a profile (a 64-cell grid of per-channel gains, `amb_engine::flat_field`, `amb_ops::flat_field`, saved by `amb_library::flat_fields`); `amb:FlatField` evens out any scan in sensor light before the crop, and the same on a region, a preview copy and the full render. `amb flatfield make|list`, Film Negative → Scan → Flat-field, key action "Flat-field" (`ui/develop/flat-field.js`, `tests/ui/scans.js`).
- 2026-11-29: **One renderer** (`one-batch-renderer`): the editor's batch and library export and `amb render` turn a photo and its sidecar into pixels with `amb_ops::render`, so Upright, lens and camera profiles match (`amb render` now applies Upright); a test holds the editor's export and the batch render to the same bytes.
- 2026-11-29: **Defringe, a profile's tone curve and the lens edges on the GPU** (`lens-warp-gpu`, `gpu-preview-cpu-steps` part): three kernels within 3e-7 of the CPU on lavapipe (`amb-gpu`'s `fringe.rs`, `tables.rs`); spot removal and masks are the CPU steps left.
- 2026-11-29: **Polygon mask and Auto mask** (`masks-polygon-auto`): Masks → Polygon (Shift+L) outlines an area by its corners; the brush's Auto mask (A) stops a stroke at colour edges (`mask/polygon.rs`, `brush.rs`, `ui/tools/mask-polygon.js`, steps in `tests/ui/masks.js`).
- 2026-11-29: **Every delete asks first, and an "AI agent on" badge**: the eight deletes that didn't ask (looks, setups, export and border presets, sizes, collage templates, plugin recipes, mask effects) now ask with `askYes`, and a test holds it (`every_delete_asks_first`); a question asked while an agent's action runs says an agent asked; the top bar shows **AI agent on** while agents can drive the editor (a click turns it off); a start with the setting off clears a file a crash left
- 2026-11-29: **Lens warp on the GPU** (`lens-warp-gpu`, part): the GPU preview and exports run stage 0's resample (lens distortion, lateral CA, Transform, crop) as a kernel from a grid of the CPU's map; the CPU keeps about 0.27 s of the 1.25 s per 24 MP ([design/gpu.md](design/gpu.md)). Left: defringe on the GPU.
- 2026-11-29: **Background index and thumbnails** (`library-background-index`): 20 s after start and every 30 minutes, the editor indexes the reachable library folders and makes missing grid thumbnails, newest first, until the cache is 90 % full (`crates/amb-gui/src/background.rs`). Two Settings → General boxes turn each off. The thumbnail cache was already there.
- 2026-11-30: **Glow in masks** (`glow-styles`, part): a Glow slider per mask (Effects, `amb:LocalGlow`, Bloom at the slider, the global Size and Range); our own tag name. Left: reading Lightroom 16 presets' Glow.
- 2026-11-29: **Glow styles** (`glow-styles`, part): Effects → Glow gains Diffusion, Motion and Streak, and Range, Warmth, Direction and Softness (`amb:Diffusion`, `amb:GlowMotion`, `amb:GlowStreak`, `amb:GlowRange`, `amb:GlowWarmth`, `amb:GlowDirection`, `amb:GlowSoftness`); our own model, global. Left: Glow in masks, reading Lightroom 16 presets' Glow.
- 2026-11-29: **Catalogue queries** (`catalog-queries`): the catalogue (version 4) has an FTS5 text table, so `Catalog::find` (search, `amb catalog find`) narrows with SQL before `Query::matches` decides; smart collections over folders `index` read whole are answered from it (`smart::from_catalog`) without walking the disk.
