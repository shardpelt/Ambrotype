# Driving Ambrotype from an AI or a script

Ambrotype edits photos the way Lightroom does: as a non-destructive recipe of Camera Raw settings (`crs:` tags such as `Exposure2012` or `SplitToningShadowHue`) stored in an XMP sidecar next to the raw file. Features Lightroom lacks (e.g. film negative conversion) use our own `amb:` tags (e.g. `amb:NegativeConvert`, `amb:FilmStock`), which work with the same commands. An AI assistant edits a photo by changing those settings through the **same validated, undoable commands** a human's slider moves produce. It never paints pixels.

This guide covers what works **today, through the `amb` command-line tool**. The same commands are available to your own AI app through the MCP server, `amb mcp` ([mcp.md](mcp.md)). Inside the editor, the assistant panel lets your own model (API key or a local model) do the same ([assistant.md](assistant.md)).

Related files (all built into `amb` too: `amb docs` lists them, `amb docs NAME` prints one, `amb docs --to DIR` writes them out):
- [../FEATURES.md](../FEATURES.md): what the app can do, by what a user wants, with where each feature is in the app and its `amb` command. Look there first for "how do I…" questions.
- [core.md](core.md): the **core card**, a few hundred tokens: the compact edit syntax and the most used settings with their ranges. Read it first. `amb ref` prints it; `amb ref GROUP` prints one group's settings, one line each.
- [settings-reference.md](settings-reference.md): every setting, with its range, default, Ambrotype render status and a description. It is generated from the code (`amb settings reference`, or `--json` for machine use).
- `amb protocol schema`: JSON Schema of the commands and queries below.
- [ui-layouts.md](ui-layouts.md): making editor layouts and themes ("looks") for the user, e.g. "knobs instead of sliders, a warm theme".
- [custom-interface.md](custom-interface.md): writing a whole new front end for the user (HTML, CSS, JavaScript) that replaces the editor's window and calls the same commands.
- [plugins.md](plugins.md): making a plugin for the user ("a button that warms skin tones"): sandboxed WebAssembly that returns these same commands.
- [film-recipes.md](film-recipes.md): turning a camera film recipe the user found online into settings with the Film recipe plugin.
- Connect an AI app can also start an agent to change the editor itself (layouts, themes, plugins) instead of editing photos: pick "to change the editor" beside its Start button.
- [/llms.txt](../../llms.txt): index for language models.

## The short way (fewest tokens)

```sh
amb ref                                         # the core card
amb stats IMG_0001.NEF                          # numbers instead of a picture
amb do IMG_0001.NEF "exp=+0.4 con+=15 hl=-30" --dry-run
amb do IMG_0001.NEF "exp=+0.4 con+=15 hl=-30"
```

`amb do` takes the photo (or its `.xmp`) and a compact line. It is one undoable step, like `amb edit`, and prints only the net changes:

```
Exposure2012 0→+0.4
Contrast2012 0→+15
Highlights2012 0→-30
saved IMG_0001.xmp
```

| Item | Command |
|---|---|
| `Name=v` | `set_param` (a number, `true`/`false`, or text; quote text with spaces: `CameraProfile="Camera Vivid"`) |
| `Name+=d`, `Name-=d` | `adjust_param` |
| `reset:Name`, `reset:group`, `reset:all` | `reset_param`, `reset_group`, `reset_all` |
| `preset:PATH[@amount]` | `apply_preset` |
| `sky:Name=v,Name=v` | `add_mask` sky with those sliders, e.g. `sky:exp=-0.5,sat=10` (a new mask each time); `subject:`, `background:` and `people:` the same for those masks |
| `snap:NAME`, `load:NAME` | `save_snapshot`, `apply_snapshot` |
| `undo`, `redo` | `undo`, `redo` |

Names are the `crs:` names in any case, or the short names on the core card (`exp`, `con`, `hl`, `sh`, ...). Masks, spots and point curves need the JSON commands below. `amb edit --brief` gives the same short report for JSON commands.

`amb stats` develops the photo small (with its edit, or `--preset`) and prints a few lines: CIE L* percentiles, the share of clipped shadows and highlights, the midtone colour cast (a* positive is magenta, b* positive is warm) and mean chroma. Use it to check an edit; render a picture only when the numbers can't answer.

```
684x460
L* p1 26 p5 27 p25 31 p50 78 p75 89 p95 94 p99 97, mean 65
clipped: shadows 0.0%, highlights 19.1% (R 19.1 G 0.0 B 0.0)
midtone cast a* +9.8 b* +10.2 (warm, magenta); chroma 32
```

## Auto

`amb fuji RECIPE.txt [PHOTO] [--sensor X-Trans IV] [--out PRESET.xmp] [--apply]` recreates a pasted Fujifilm-style recipe as settings, with notes on what it left out ([film-recipes.md](film-recipes.md)).

`amb contact PHOTO|DIR... --out sheet.jpg [--style film|plain] [--columns N] [--paper a4|letter|8x10] [--title T]` makes contact sheets at 300 dpi.

`amb convert PHOTO|DIR... --to FOLDER [--look camera|auto|like:PHOTO] [--no-edits] [--best-of-bursts]` turns raws into JPEGs: camera (default) is what the camera would have saved, auto is each photo's Auto, like:PHOTO matches all to one edited photo. Auto and like keep their settings in the raws' sidecars. `--best-of-bursts` converts only the best of each burst (as `amb duplicates` ranks them). Converting again into the same folder leaves out the photos converted the same way already; another look, size or quality gives new files (`-2`, `-3`), and no file there is written over.

`amb replay PHOTO --out replay.mp4 [--long-edge N] [--no-captions]` writes Edit Replay: a short AV1 MP4 of the photo's edit from its History, each step easing in and named.

`amb share PHOTO --out page.html` writes one web page with the photo before and after its edit and a bar to drag (both photos inside the file).

`amb dust SCAN.dng` finds dust and short hairs on a film scan and shows them as heal spots; `--apply` adds them as one undo step, `--json` lists them. It leaves long straight scratches, busy areas and faint specks alone; `--line X0,Y0,X1,Y1` (photo fractions, drawn roughly) heals a straight scratch along that line.

`amb auto IMG_0001.NEF` shows what Lightroom-style Auto would set: the six tone sliders (from zero, so the result doesn't depend on where they were) and the white balance (marked `Auto`). `--tone` or `--wb` for one of them, `--apply` to make it one undo step. White balance changes only when near-grey covers at least 15% of the photo; otherwise the camera's is kept.

## Matching a look

"Make this look like these photos": `amb match` finds the settings for you, in code, instead of trying sliders one by one.

```sh
amb match IMG_0001.NEF ref1.jpg ref2.jpg              # show the changes
amb match IMG_0001.NEF ref1.jpg ref2.jpg --apply      # apply them as one undoable step
amb match IMG_0001.NEF ref.jpg --parts wb,tone        # only white balance and tone
amb match IMG_0001.NEF ref.jpg --out look.xmp         # also save them as a preset
```

References can be JPEGs (or PNG, TIFF, WebP) or raws, developed with their own edits. It changes white balance, Exposure, Contrast, Highlights, Shadows, Whites, Blacks, the parametric tone curve (Shadows, Darks, Lights, Highlights), Clarity, Texture, Vibrance, Saturation, Color Grading's shadow and highlight tints and the Color Mixer's hue, saturation and luminance per colour (`--parts` wb, tone, curve, detail, color, grading, hsl). The Color Mixer only moves colours that both photos have, and leaves out moves under 5. It measures the look (lightness spread, the colour of shadows, midtones and highlights, colourfulness, local contrast), not the content, so references of other scenes work. Local contrast depends on the scene more than the rest: with references of very different subjects, leave `detail` out. It prints how close it got (`look distance 778 → 2.4`). Review the changes with the user before `--apply`, then fine-tune with `amb do`.

## Safety rules (read first)

These come from [docs/design/ai-control.md](../design/ai-control.md). An assistant driving Ambrotype must follow them.

1. **Optional.** Never assume the user wants AI help; only act when asked.
2. **Only the user's controls.** Change settings with `amb edit` commands. Never modify image pixels, never write raw files, never edit sidecars by hand.
3. **Preview, then apply.** Run `amb edit ... --dry-run` first and show the user the diff ("8 settings changed: ..."). Write only after they accept. Render a preview (`amb render`) when the change is visual.
4. **Ask before anything big or irreversible:** batch edits over many photos, overwriting files you did not create, deleting or moving files, and **sending any image to a cloud model**. Images stay on the machine unless the user picks a cloud model and confirms.
5. **Stay within a step and cost budget** per request, and tell the user what it is.
6. **Keep a visible log.** Show the commands you ran and their arguments (the JSON you passed to `amb edit` is the log).
7. **No AI in correctness paths.** Rendering, preset import and catalog integrity never depend on a model; your job is to orchestrate and explain.

Practical consequences:
- `amb edit` is a transaction: if any command in the list fails, **nothing** is written. Fix the command and rerun the whole list.
- When unsure, write to a new file with `--out` instead of overwriting the sidecar.
- `amb edit` keeps everything in the sidecar that is not a Camera Raw setting (rating, labels, keywords, EXIF copies, history) and writes atomically. With `--out` to another `.xmp`, that metadata is copied from the source sidecar (another photo's sidecar is refused; any other existing file at the `--out` path is replaced, not merged).

## The loop: inspect, edit, render, iterate

### 1. Inspect

```sh
amb preset inspect IMG_0001.xmp            # human-readable summary, grouped
amb preset inspect IMG_0001.xmp --json     # same, as JSON (tag, group, value, render status)
amb preset dump IMG_0001.xmp               # the parsed settings as JSON
amb query IMG_0001.xmp --queries q.json    # protocol queries (below), JSON answers
```

Every `amb` command that prints data takes `--json` (the few that don't print a card, a manual or a one-line receipt; a test lists them).

A setting that is **absent** from the sidecar means "untouched": its default applies (Exposure 0, Contrast 0, ...). White balance is special: with no `WhiteBalance` tag (or `"As Shot"`) the camera's recorded white balance is used, and that value lives in the raw, not the sidecar. `amb render` prints it (`as shot: 5150 K, tint +4`).

### 2. Edit

Write the commands to a file (or pass `-` and pipe them on stdin):

```json
[
  {"cmd": "set_param", "name": "Exposure2012", "value": 0.4},
  {"cmd": "adjust_param", "name": "Contrast2012", "delta": 15},
  {"cmd": "set_param", "name": "ToneCurvePV2012", "value": [[0, 18], [128, 130], [255, 250]]}
]
```

```sh
amb edit IMG_0001.xmp --commands cmds.json --dry-run     # show the diff, write nothing
amb edit IMG_0001.xmp --commands cmds.json               # apply and write the sidecar
amb edit IMG_0001.xmp --commands cmds.json --out alt.xmp # write elsewhere
amb edit IMG_0001.xmp --commands cmds.json --json        # machine-readable diff
```

Text output:

```
set_param Exposure2012
  Exposure2012: +0.65 -> +0.4
adjust_param Contrast2012 +15
  Contrast2012: (unset) -> +15
set_param ToneCurvePV2012
  ToneCurvePV2012: (unset) -> [(0, 18) (128, 130) (255, 250)]
wrote IMG_0001.xmp (3 change(s))
```

If the sidecar does not exist yet, `amb edit` creates it. It starts from an empty edit, or from the edit the photo keeps inside its own file (Lightroom writes a DNG's and a JPEG's edit there), so the new sidecar holds that edit and your change. It writes only `.xmp` or `.json` files and refuses anything else (it will never write into a DNG or JPEG).

### 3. Render a preview

```sh
amb render IMG_0001.CR3 /tmp/preview.jpg --preset IMG_0001.xmp
```

`render` reads the settings from `--preset` (sidecars work too; without it, the photo's own sidecar), prints the as-shot white balance and timing, and lists the settings present that the engine **does not render yet**. Those are still saved and Lightroom will honour them, but the preview will not show them. The **Status** column of the [settings reference](settings-reference.md) shows what renders. If you can look at images, compare the preview with the user's intent or reference photos and iterate. Keep the step budget in mind.

### 4. Presets

Apply a preset (`.xmp`, `.lrtemplate`, or a DNG/JPEG with embedded settings) as an undoable command, optionally at reduced strength or for some groups only:

```json
[{"cmd": "apply_preset", "path": "presets/Warm Matte.xmp", "amount": 60, "exclude_groups": ["white_balance", "crop"]}]
```

- `amount` is a percentage, 0-200 (default 100). As measured in Lightroom Classic 16: each number scales from the setting's default, not from the photo's own value, which the preset replaces (`default + (preset − default) × amount`), rounded half away from zero and clamped to its range; the clamping is reported, as for `set_param`. The Color Grading hues, Balance, Blending, Grain Size are set as the preset has them, and so are Temperature and Tint, which have no fixed default (the result carries a note); tone curves move from the straight line toward the preset's. Other non-numeric settings (profiles, switches) are taken from the preset whenever amount > 0. Auto, lens corrections and geometry (Transform, Upright, crop) are never scaled: they apply at the preset's values at any amount, even 0, as in Lightroom (`amb_presets::amount`).
- Preset values are validated like `set_param` values: out-of-range numbers are clamped (and reported), and values of the wrong kind (text on a slider, an unknown white balance, an enum out of range) are skipped with a note; the rest of the preset still applies.
- `include_groups` / `exclude_groups` take group names from the reference (`tone`, `hsl`, `color_grading`, `white_balance`, ...).
- The preset's own metadata (name, UUID, group, `SupportsAmount`, writer version) is never copied into the photo.

For a quick look without editing anything: `amb render IMG.CR3 out.jpg --preset look.xmp --amount 50`. To see what a preset contains: `amb preset inspect look.xmp`.

### Undo across calls

The history is kept in the sidecar, so `undo` and `redo` work across calls and sessions (`amb do IMG_0001.NEF undo`), unless another app changed the edit since.

Every diff also reports the `before` values, so you can always revert by setting them back.

## Commands

Every command returns a diff: a list of `{name, before, after}` where `null` means unset. Commands are JSON objects tagged by `cmd`:

| Command | Fields | Notes |
|---|---|---|
| `set_param` | `name`, `value` | Numbers are clamped to the range and the clamping is reported. Booleans for switches, strings for text/enum settings, `[[input, output], ...]` (0-255) for point curves. |
| `set_film_stock` | `id` | Picks a film stock (`amb negative stocks`): sets `amb:FilmStock` and the stock's grain, halation and bloom, one undo step. `set_param amb:FilmStock` does the same. |
| `adjust_param` | `name`, `delta` | Numeric settings only. Starts from the current value, or the default when unset. Temperature has no default, so set it absolutely. |
| `reset_param` | `name` | Removes the setting so the default applies. |
| `reset_group` | `group` | Removes every setting of a group, e.g. `"hsl"`. |
| `reset_all` | | Removes every setting: the photo back to its defaults, as one undo step. |
| `apply_preset` | `path`, `amount`?, `include_groups`?, `exclude_groups`? | See above. |
| `add_mask` | `kind`, `mask`?, `mode`?, `values`? | A linear, radial, luminance, color, sky, subject, background or people mask (sky: Lightroom's Select Sky, found by our own rules; subject, background and people: found by a local AI model, see [AI models](#ai-models)); with `mask`, a new part of that mask (`mode` add, subtract, intersect). See [Masks](#masks). |
| `set_mask` | `mask`, `part`?, `values` | A mask's local sliders, `name`, `active`, `amount`; with `part`, that part's geometry, `mode`, `invert`. |
| `paint_mask` | `points`, `mask`?, `part`?, `mode`?, `size`?, `feather`?, `flow`?, `density`?, `erase`? | A brush stroke; without `part`, a new brush part (a new mask without `mask`). |
| `remove_mask` | `mask`, `part`? | A mask, or one part. |
| `duplicate_mask` | `mask` | A copy just after it. |
| `move_mask` | `mask`, `part`?, `to` | A new position in the list, or for one part among the mask's parts (the first part must add). |
| `add_spot` | `at`, `radius`?, `kind`?, `source`?, `feather`?, `opacity`?, `points`? | A round heal (default) or clone spot; with `points` ([x, y] list) a brushed spot along them (`radius` is the brush's, `source` is where the stroke's bounding-box centre copies from); see [Spot removal](#spot-removal). |
| `set_spot` | `spot`, `values` | `at`, `radius`, `source` (null to search again), `kind`, `feather`, `opacity`, `active`. |
| `remove_spot` | `spot` | |
| `add_red_eye` | `at`, `size`, `pet`?, `pupil_size`?, `darken`?, `catchlight`? | Corrects a red eye, or with `pet` a pet's glowing one; `size` is the pupil's half-width and half-height. See [Red eye](#red-eye). |
| `set_red_eye` | `eye`, `values` | `at`, `size`, `pet`, `pupil_size`, `darken`, `catchlight`, `catchlight_at`. |
| `remove_red_eye` | `eye` | |
| `save_snapshot` | `name` | Keeps the current settings as a named snapshot, stored with the photo (replaces one of that name, undoably; at most 50 snapshots). One undo step. Save one before trying a different direction. |
| `apply_snapshot` | `name` | Sets every setting to the snapshot's, as one undoable step. |
| `rename_snapshot` | `name`, `to` | One undo step. |
| `delete_snapshot` | `name` | One undo step. |
| `undo`, `redo` | | One step = one command. The history is kept in the sidecar, so `undo` also reaches steps from earlier sessions (unless another app changed the edit since). |

Validation:
- **Unknown names are rejected** with suggestions: `"Temp"` gives `unknown setting "Temp" (did you mean Temperature, IncrementalTemperature?)`. Some short names *are* valid legacy PV2010 tags (`Exposure`, `Contrast`, `Shadows`, `Clarity`). Using them works, but the result carries a note pointing to the current tag.
- **Wrong kinds are rejected** (e.g. a string for a slider).
- **Side effects match Lightroom.** Setting `Temperature` or `Tint` while white balance is As Shot/Auto also sets `WhiteBalance` to `"Custom"`, in the same undo step; otherwise the new temperature would be ignored. Setting `WhiteBalance` to a light source (`"Daylight"`, `"Cloudy"`, `"Shade"`, `"Tungsten"`, `"Fluorescent"`, `"Flash"`) also sets `Temperature` and `Tint` to Lightroom's numbers for it (5500 K and +10 for Daylight), over any the edit held; setting either slider after that makes it `"Custom"`. `Temperature` alone keeps the photo's as-shot tint, as in Lightroom (Ambrotype renders a missing Tint as the as-shot one). `Tint` alone under As Shot/Auto is rejected (a custom white balance needs a temperature): set Temperature first, in the same batch. For files going to Lightroom, set both, since the as-shot value lives in the raw file. `amb render` prints the as-shot pair (`as shot: 5150 K, tint +4`).
- Use the current-process tags (`Exposure2012`, `Contrast2012`, `Highlights2012`, `Shadows2012`, `Whites2012`, `Blacks2012`, `Clarity2012`), not the legacy ones.

## Queries

`amb query <sidecar> --queries <file|->` takes one query or an array, tagged by `query`:

| Query | Fields | Returns |
|---|---|---|
| `get_param` | `name` | value, default, effective value, range, kind, group, label |
| `describe` | `name` | the above plus description, units, render status |
| `list_params` | `group`?, `only_set`? | without `group`: the settings present; with `group`: every setting of the group |
| `list_groups` | | all groups with labels, descriptions, tag counts and how many are set |
| `list_masks` | | every mask: name, amount, active, local sliders (UI units), parts with kind, mode, invert and geometry |
| `list_spots` | | every spot: kind, position, radius, source, feather, opacity |
| `list_red_eyes` | | every corrected eye: red or pet, position, size, pupil size, darken |
| `list_snapshots` | | every snapshot: name, number of settings, and whether it matches the current settings |

```json
[{"query": "get_param", "name": "Temperature"}, {"query": "list_params", "group": "color_grading"}]
```

## Masks

Masks are Lightroom's own (`MaskGroupBasedCorrections`), so they open in Lightroom. Positions are **fractions of the uncropped photo in its stored (sensor) orientation**: (0, 0) is the top-left of the raw as the camera stored it, before rotation. `amb render` says when a photo is stored turned or mirrored (`stored turned left (shown turned 90° clockwise)`); then convert positions, or check the result on a render. Masks and parts are numbered from 0, as `list_masks` shows them.

```json
[
  {"cmd": "add_mask", "kind": "linear", "values": {"FullX": 0.5, "FullY": 0.0, "ZeroX": 0.5, "ZeroY": 0.45}},
  {"cmd": "set_mask", "mask": 0, "values": {"name": "Sky", "Exposure": -0.7, "Highlights": -40, "Temp": -10}},
  {"cmd": "add_mask", "kind": "luminance", "mask": 0, "mode": "intersect", "values": {"LumRange": [0.4, 0.55, 1, 1]}},
  {"cmd": "add_mask", "kind": "radial", "values": {"Top": 0.3, "Left": 0.35, "Bottom": 0.8, "Right": 0.65, "Feather": 70}},
  {"cmd": "set_mask", "mask": 1, "values": {"Exposure": 0.3, "Clarity": 15}}
]
```

- **Linear:** no effect at `ZeroX/ZeroY`, full at `FullX/FullY` (above: full at the top, fading out at 45% down).
- **Radial:** the ellipse's box (`Top`, `Left`, `Bottom`, `Right`), `Angle` in degrees (clockwise), `Feather` 0-100; the effect is inside unless `"invert": true`. A turned radial's box is its corners after the turn, as Lightroom keeps them (Left may pass Right), so to turn one, send new corners with the `Angle`: the corner's offset from the centre, in pixels, is the half-axes turned by `Angle`.
- **Luminance:** `LumRange` [none below, full from, full to, none above], 0-1 brightness.
- **Color:** `ColorSamples` [[x, y], ...] positions of colours to select, `ColorAmount` (refine) 0-100.
- **Brush:** `{"cmd": "paint_mask", "points": [[0.2, 0.8], [0.4, 0.82]], "size": 0.04}` paints a new brush mask (`size` is the radius as a fraction of the photo's width); add `"mask": 0, "part": 2` to paint more into a brush part, `"erase": true` to erase.
- **Sliders** (`set_mask` without `part`) are in UI units, by label or tag: Exposure (EV, -4..4), Contrast, Highlights, Shadows, Whites, Blacks, Temp, Tint, Texture, Clarity, Dehaze, Saturation, Sharpness, Noise (-100..100); "Color hue" (0-360) and "Color amount" (0-100) tint; Hue (-180..180) turns the colours, Grain (0-100) adds the photo's grain; its own colour grading is "Shadows hue" (0-360), "Shadows saturation" (0-100), "Shadows luminance" (-100..100), the same for Midtones, Highlights and Global, then Blending (0-100, 50) and Balance (-100..100); `amount` 0-100 scales them all.
- **Subject, background, people:** `{"cmd": "add_mask", "kind": "people"}` (or `subject`, `background`). A local model finds them (below); `background` is the subject inverted. People is everyone at once: Lightroom's per-person and face or body parts (eyes, lips, hair…) are kept and reported as not rendered.

## AI models

The subject, background and people masks, and Smart search, come from models that run on the user's computer. Each task (`subject`, `people`, `search`) uses one model; the user, or you, can choose another. Search models are optional and never install by themselves: `clip-b32` (156 MB, the default), `clip-b32-fast` (418 MB, about 4× quicker to index) or `siglip2-base` (690 MB, better).

- `amb models list [--json]`: every model we can install (only freely licensed ones), its licence, size, speed, and whether it's installed and chosen.
- `amb models install ID`, then `amb models use ID`. Bigger models are slower but give finer edges; tell the user the download size and time first.
- `amb models add FILE.onnx --task subject --name NAME --size 1024 [--mean r,g,b --std r,g,b] [--sigmoid|--softmax] [--nhwc] [--channel N] [--invert]`: the user's own ONNX model (square RGB in, a map of the same side out, or one per class). [own-models.md](../own-models.md) has the steps for MediaPipe's people model (hair, skin, clothes), which users convert themselves.
- `amb models remove ID`. The MCP server has the same as the `models` tool.
- `amb search "WORDS" PHOTO|DIR... [--json]` finds photos by what is in them; `amb search --like PHOTO DIR...` finds photos like one. The first search indexes the photos (about 0.7 s each) and keeps their vectors in the catalogue.

### AI-free mode

The user can turn on **AI-free mode**, so that no AI model makes or changes their photos (they use it to keep an AI label off). While it is on, every command that would add an AI part is refused with "AI-free mode is on: no AI model changes your photos. Turn it off in Settings, or with `amb ai-free off`.": Subject, Background and People masks, AI Remove spots, Enhance settings, and presets, snapshots or undo that bring them back. The same goes for `amb denoise` and the model tools that change pixels. `amb search` and the eye finder in bursts only look, so they still run. You may still edit with everything else, since you only move the settings a person would.

- `amb ai-free` says whether the mode is on; check it before you plan a model-based step.
- Never turn it off yourself. Only if the person asks, with `amb ai-free off`.
- An edit that already holds AI parts shows and exports without them; a batch export names what was left out.

## Spot removal

Spots are Lightroom's own `RetouchAreas`. Positions are fractions of the uncropped photo in stored orientation, like masks; `radius` is a fraction of the photo's width (0.01 is 1% of it).

```json
[
  {"cmd": "add_spot", "at": [0.31, 0.12], "radius": 0.012},
  {"cmd": "add_spot", "at": [0.62, 0.48], "radius": 0.02, "kind": "clone", "source": [0.66, 0.48]}
]
```

A heal copies from the source and matches the surroundings; a clone copies as is. Without `source` the engine picks a donor nearby each time it renders; render and look, and give an explicit `source` if it picked badly. `kind: "remove"` makes a Remove spot with no source: AI Remove fills it with what belongs there when its model is installed (Settings → AI models), and heals it from a nearby area otherwise. Lightroom's content-aware and generative spots are filled the same way.

## Red eye

Corrected eyes are Lightroom's own `RedEyeInfo`. Don't guess a pupil's size: point at the eye and let `amb red-eye` find it.

`amb red-eye PHOTO --at 0.31,0.30;0.69,0.30` shows the pupil found at each point (fractions of the uncropped photo in stored orientation); `--apply` corrects them as one step. `--pet` is for a pet's eyes, which glow green, yellow, blue or white. Where no pupil is found, `--radius 0.013` (a fraction of the photo's width) takes a circle as given. An eye already corrected is left alone, so running it again is safe. `--pupil` and `--darken` (0 to 100, 50 is normal) are Lightroom's two sliders. Over MCP, `list_red_eyes` shows them and `add_red_eye` needs the `size`.

## Importing photos

`amb import SOURCE DEST` copies photos from a card or folder into dated folders (`--into "{yyyy}/{yyyy}-{mm}-{dd}"`, the default), optionally renamed (`--rename "{yyyy}{mm}{dd}_{seq}"`), with `--keywords "a, b"` for all. A raw's JPEG and sidecar move with it; photos already there are skipped. Run it with `--dry-run` first and show the user the plan; `--json` gives the plan or the report as JSON.

## Organising photos

The library's work, without the editor (each takes photos or folders; `--json` for machine output; `amb --help` lists every option):

- `amb info PHOTOS` reads ratings, labels, flags, keywords, title, caption, creator, copyright, place and stack. `amb tag PHOTOS --rating 4 --add "beach, sun" --label Red --flag pick --place 52.37,4.89` changes many photos at once (`--remove`, `--title`, `--caption`, `--creator`, `--copyright`; `none` clears a label, flag or place).
- `amb place PHOTOS --gpx TRACK.gpx --offset 2` places photos from a GPS track (the camera clock 2 hours ahead of UTC).
- `amb slideshow PHOTOS|DIR --seconds 5 --shuffle --effect fade|slide|zoom|black|random|none [--window] [--subfolders]` opens the editor straight into a slideshow (full screen unless `--window`).
- `amb duplicates PHOTOS` lists same files, alike pictures and bursts, best first; `--stack` or `--reject` acts on them.
- `amb move PHOTOS --to DIR`, `amb rename PHOTOS --name "trip_{seq}"`, `amb sort PHOTOS --into DIR --by "{yyyy}/{mm}"` and `amb trash PHOTOS` move each photo with its sidecar, JPEG twin and virtual copies. Run them with `--dry-run` first and show the user the plan.
- `amb keywords` lists the catalogue's keywords; `amb keywords rename OLD --to NEW` and `amb keywords remove K` change them everywhere. `amb collection add NAME PHOTOS` and `amb catalog missing` / `relink DIR` do the rest.

## Intent to settings cheat sheet

These are **starting points**. Apply them with `--dry-run`, render, look, and adjust. Use smaller values for subtle requests and larger ones for "much more". Values are Camera Raw slider units; check ranges in the [reference](settings-reference.md). Settings marked *(planned)* are saved and Lightroom honours them, but Ambrotype's preview may not render them yet (see the Status column).

| Intent | Settings |
|---|---|
| **Warmer** | Temperature +300 to +800 K above the current value. If the photo is As Shot, read the as-shot temperature from `amb render` and `set_param` Temperature to the sum; the tint stays as shot. Optional: Tint +3 to +6 on top. Warm the highlights only with SplitToningHighlightHue 40-50, SplitToningHighlightSaturation 10-20. |
| **Cooler** | Temperature -300 to -800 K below the current value (As Shot: as for Warmer, set Temperature then the as-shot Tint). Cool shadows only: SplitToningShadowHue 200-220, SplitToningShadowSaturation 10-20. |
| **Green or magenta cast** | Green cast: Tint +5 to +15. Magenta cast: Tint -5 to -15. If the photo is As Shot, first `set_param` Temperature to the as-shot temperature from `amb render`, then Tint to the as-shot tint plus the correction. Cast only in the shadows: ShadowTint *(planned)*. |
| **Brighter** | Exposure2012 +0.3 to +1.0. If the sky or highlights then clip: Highlights2012 -20 to -50, Whites2012 -5 to -15. |
| **Darker, moodier** | Exposure2012 -0.3 to -0.7, Highlights2012 -20 to -40, Blacks2012 -5 to -15, Vibrance -5 to -15. Optional vignette: PostCropVignetteAmount -15 to -30. |
| **More contrast without crushing blacks** | Contrast2012 +15 to +30, Blacks2012 +5 to +15 (lifts the black point), Shadows2012 +10 to +20, Highlights2012 -10 to -25. Or a gentle S point curve: ToneCurvePV2012 `[[0,0],[64,56],[192,200],[255,255]]`. Midtone punch: Clarity2012 +10 to +20. |
| **Less contrast, softer** | Contrast2012 -10 to -25, Highlights2012 -10, Shadows2012 +10. Dreamy: Clarity2012 -10 to -30, Texture -10 to -20. |
| **Recover a bright sky** | Highlights2012 -40 to -80, Whites2012 -10 to -20, LuminanceAdjustmentBlue -10 to -25, SaturationAdjustmentBlue +5 to +15. Dehaze +10 to +20. |
| **Open up shadows, backlit subject** | Shadows2012 +30 to +60, Blacks2012 +5 to +10, Exposure2012 +0.2 to +0.4, Highlights2012 -20 to -40. |
| **Matte / faded film** | Lift the black point and dim the white point with the curve: ToneCurvePV2012 `[[0,30],[64,70],[192,195],[255,245]]`. Contrast2012 -10 to -20, Saturation -10 to -20, Vibrance +5. Optional cool-shadow tint: SplitToningShadowHue 210, SplitToningShadowSaturation 8. Grain: GrainAmount 15-25, GrainSize 25-35. |
| **Moody teal-orange** | Shadows teal, highlights orange: SplitToningShadowHue 190-200, SplitToningShadowSaturation 20-35, SplitToningHighlightHue 35-45, SplitToningHighlightSaturation 15-25, ColorGradeBlending 50-70. Push greens towards muted teal: HueAdjustmentGreen +20 to +40, SaturationAdjustmentGreen -20 to -40. Deepen blues: SaturationAdjustmentBlue +10 to +20, LuminanceAdjustmentBlue -10 to -20. Mood: Exposure2012 -0.2, Highlights2012 -30, Blacks2012 -10, Saturation -5 to -10, Vibrance +10 to +20. |
| **Brighter, cleaner skin** | Skin lives mostly in the orange band (and some red): LuminanceAdjustmentOrange +10 to +25, LuminanceAdjustmentRed +5. Too orange: SaturationAdjustmentOrange -5 to -15. Raise colour with Vibrance rather than Saturation: Adobe's Vibrance protects skin tones. Smoother skin: Texture -10 to -25. |
| **Punchy landscape** | Vibrance +20 to +35, Highlights2012 -40, Shadows2012 +30, Whites2012 +10, Blacks2012 -10, SaturationAdjustmentBlue +10, LuminanceAdjustmentBlue -10. Clarity2012 +10 to +25 and Dehaze +5 to +15. |
| **Muted, desaturated** | Saturation -15 to -30 with Vibrance 0 to +5 (keeps some colour in muted areas), or Vibrance -20 to -40 for a gentler effect. |
| **Black & white** | ConvertToGrayscale `true`. Darker sky: GrayMixerBlue -20 to -40. Lighter skin: GrayMixerOrange +10 to +20. Then Contrast2012 +15 to +30. |
| **Vignette** | PostCropVignetteAmount -10 to -30 (darker corners), PostCropVignetteFeather 50-80, PostCropVignetteMidpoint 30-50. |
| **Sharper for screen** | Sharpness 40-60, SharpenRadius 1.0, SharpenDetail 25, SharpenEdgeMasking 30-60 (more for portraits, so smooth areas stay smooth). |
| **Less noise (high ISO)** | LuminanceSmoothing 20-40, keep ColorNoiseReduction at 25 or raise it to 40. |
| **Undo a look** | `reset_group` on the groups it touched (`color_grading`, `hsl`, `tone_curve`, ...), or `reset_param` per setting. |

### Worked example

User: *"Make it moodier, teal and orange, but keep the faces natural."*

```json
[
  {"cmd": "adjust_param", "name": "Exposure2012", "delta": -0.2},
  {"cmd": "set_param", "name": "Highlights2012", "value": -30},
  {"cmd": "set_param", "name": "Blacks2012", "value": -10},
  {"cmd": "set_param", "name": "SplitToningShadowHue", "value": 195},
  {"cmd": "set_param", "name": "SplitToningShadowSaturation", "value": 28},
  {"cmd": "set_param", "name": "SplitToningHighlightHue", "value": 40},
  {"cmd": "set_param", "name": "SplitToningHighlightSaturation", "value": 18},
  {"cmd": "set_param", "name": "ColorGradeBlending", "value": 60},
  {"cmd": "set_param", "name": "HueAdjustmentGreen", "value": 30},
  {"cmd": "set_param", "name": "SaturationAdjustmentGreen", "value": -30},
  {"cmd": "set_param", "name": "SaturationAdjustmentOrange", "value": -8},
  {"cmd": "set_param", "name": "Vibrance", "value": 12}
]
```

1. Run it with `amb edit IMG.xmp --commands moody.json --dry-run`. Show the user the 12 changes and why (orange saturation pulled back slightly so the warm highlights do not over-saturate skin).
2. After they accept, run it without `--dry-run`, then `amb render IMG.CR3 /tmp/preview.jpg --preset IMG.xmp`.
3. Iterate with small `adjust_param` steps. Stop at the step budget and summarise what you changed.
