# Masks and local adjustments

Status: implemented 2026-10-08. Linear and radial gradients, brush, luminance range and colour range masks, combined by add, subtract and intersect, each mask with its own local sliders. They are read and written as Lightroom's own tags, so masks round-trip with Lightroom Classic 11+ and Camera Raw 14+. The fall-off shapes and slider strengths are ours; Lightroom's are measured (trial, 2026-12-04) and wait for fitting.

Code: `crates/amb-presets/src/masks.rs` (the shared model: tags, slider units, parts), `crates/amb-engine/src/mask/` (drawing and rendering), `crates/amb-protocol/src/masks/` (commands), `crates/amb-gui/ui/tools/masks.js`, `mask-draw.js` and `mask-panel.js` (the tool).

## Lightroom's format

Masks are plain settings: `crs:MaskGroupBasedCorrections` is a list of *corrections*, one per mask in Lightroom's Masks panel. A correction has its local sliders, `CorrectionAmount` (0–1), `CorrectionActive`, `CorrectionName`, `CorrectionSyncID` and `CorrectionMasks`, the list of its *components* in the order they combine. Pre-2021 files keep one list per tool (`GradientBasedCorrections`, `CircularGradientBasedCorrections`, `PaintBasedCorrections`) with the same correction layout, sometimes with a `CorrectionRangeMask` on the whole correction (Lightroom 7–10 range masks). Each list has a panel switch (`Enable…Corrections`).

These facts were checked against Lightroom-written files (from the field notes of a project that tested its reader on a corpus of real sidecars and Adobe's bundled presets, read for the format only):

- **Frame.** Coordinates are fractions of the *uncropped* photo in its stored (sensor) orientation, the same frame as the crop corners ([crop.md](crop.md)). Values may leave 0..1.
- **Slider units.** Local sliders are stored as UI value / 100 (`LocalHighlights2012="-0.4"` is −40), except Exposure, stored as EV / 4 (`LocalExposure2012="0.25"` is +1 EV). `LocalToningHue` is in degrees as it is. `LocalHue` is degrees / 180, and the `LocalColorGrade…` settings are whole numbers on the panel's scale.
- **Combination.** Add is `MaskBlendMode="0"` with `MaskValue="1"`. Subtract is `MaskBlendMode="1"` with `MaskValue="0"`. Intersect is subtract with `MaskInverted="true"` (A ∩ B = A − not B). So subtracting an inverted shape *is* intersecting, and our editor shows it that way.
- **Mirrors.** A radial gradient's `Flipped` is always `!MaskInverted`; a range mask's `CorrectionRangeMask.Invert` always equals `MaskInverted`. We write both. Old files without `MaskInverted`: a radial with `Flipped="false"` acts outside the ellipse, as Lightroom 5's radial filter did by default.
- **Kinds** (`What`): `Mask/Gradient` (linear: `ZeroX/ZeroY` where it has no effect, `FullX/FullY` where it is full), `Mask/CircularGradient` (radial: the ellipse's box `Top/Left/Bottom/Right`, after the turn: its corners turned by `Angle`, clockwise, `Feather` 0–100, `Midpoint` 50, `Roundness` 0, `Version` 2), `Mask/Aggregate` (a brush: it carries the combination, and its `Masks` list holds the `Mask/Paint` strokes; older files put strokes straight into `CorrectionMasks`), `Mask/Paint` (a stroke: `Radius`, `Flow`, `CenterWeight` (hardness), `MaskValue` as density, `Dabs`), `Mask/RangeMask` (with `CorrectionRangeMask`: `Type` 1 colour, 2 luminance, 3 depth; `LumRange` as four numbers: none below the first, full from the second to the third, none above the fourth), `Mask/Image` (AI masks: `MaskSubType` 1 subject, 2 sky, 3 people, 0 objects and landscape parts, with `MaskSubCategoryID`).
- **Brush strokes.** `Dabs` is a token list: `r <radius>`, `f <flow>`, `h <hardness>` change the state, `d <x> <y>` stamps a dab. The radius is a fraction of the frame's *width* (a dab is a circle in pixels), and Lightroom spaces dabs 0.2 × the radius apart. Newer Lightroom versions may keep a brush's strokes in the photo's `.acr` file instead (the aggregate then has `MaskBrushTable`, an MD5 key into Brotli-compressed records); we don't read those yet and report them.
- **Ids** are 32 upper-case hex digits; numbers have up to 6 decimals; booleans in masks are `true`/`false`.

The brush facts and the brush model below come from the autoshade project (MIT, see NOTICE), which measured them against 29 controlled Lightroom exports and a library of real sidecars.


## Select Sky (ours)

Lightroom's AI masks keep no pixels in the file, so they have to be found again. Select Sky (`Mask/Image`, `MaskSubType` 2; `add_mask` kind `sky`, the Sky button) is found without a model (`mask::sky_map`):

1. On a grid of at most 128 cells a side, each cell scores by its colour (OkLab of the tone-encoded light: bright, and blue, cyan or grey, i.e. not yellow) times how little its brightness changes against its neighbours.
2. Cells above 0.5 in the top row start a fill through cells above 0.35, so a blue lake or a white wall that doesn't touch the sky is left out.
3. The region grows two cells into sky-coloured cells however textured (sky between branches).
4. Each pixel's alpha is the grid (bilinear) times that pixel's own colour score, so branches and edges against the sky stay sharp.

Select Subject (`MaskSubType` 1; `add_mask` kind `subject`, the Subject button, `subject:exp=0.3` in the compact syntax; 2026-10-15) uses an AI model, run on this computer (`crates/amb-ai`). So do (2026-10-17):

- **Select Background:** the subject part with `MaskInverted` set, as Lightroom writes it (`add_mask` kind `background`, the Background button, `background:`).
- **Select People** (`MaskSubType` 3; kind `people`, the People button, `people:`): everyone in the photo as one mask. Lightroom keeps a part per person and per face or body part (skin, eyes, lips, hair…); those details aren't read yet, so such a part draws everyone.

**Which model** each task (`subject`, `people`) uses is the user's choice: Settings → AI models, `amb models`, or the MCP `ai_models` tool. `crates/amb-ai/data/models.json` lists the models we can install, only those published under a free licence (Apache-2.0, MIT), each with its licence, authors, source, size and sha256; they download from where their authors publish them. Users can also add their own ONNX model (a square RGB photo in, a map of the same side out, or one per class) with its input size, normalisation, layout (NCHW or NHWC), output activation (none, sigmoid, softmax), which map to use and whether to invert it. MediaPipe's multiclass people model works this way once the user converts it to ONNX ([own-models.md](../own-models.md)); we don't host converted copies (owner's choice, 2026-10-19), and `tract` can't run its `.tflite` (no `TRANSPOSE_CONV`). Measured on a 4-core box, per photo: U²-Net small 1.8 s, U²-Net 3.5 s, IS-Net (1024 px) 10.5 s, BiRefNet lite (1024 px) 74 s. The default subject model:

- **The model:** U²-Net, small version ("u2netp", Apache-2.0, by Xuebin Qin et al.; the ONNX file as the rembg project (MIT) publishes it). About 4.6 MB. It isn't in the app: the editor downloads it in the background when it first starts (or the first subject mask does, if that failed) from the hub repo (`models/`), or from rembg's release if that fails, checks its sha256 and keeps it in the config folder's `models/`. A failed download is retried after five minutes, not on every render.
- **Running:** `tract` (pure Rust) on all cores. The photo as it looks (tone-encoded sRGB after exposure and white balance) is shrunk to the model's input size (320 × 320 for U²-Net), and the map that comes back is spread over the photo (bilinear). About 1.5 s on a 4-core Linux box, once per photo: the result is kept by a fingerprint of the picture (bright and dark against its average on a 16 × 16 grid), so sliders, colour and exposure changes reuse it; a new photo or crop runs it again. A tile of the 1:1 view uses the whole photo's map, like the sky's.
- **Edges:** a 320 × 320 map is soft and spills past the subject on a large photo. The spread map is refined against the photo's brightness with a fast guided filter (He and Sun's method: the filter's coefficients are found on a shrunk copy and applied at full size; radius about 1.5 map pixels), then a gentle S-curve firms up the edge. This follows hair and outlines much more closely and adds about 0.7 s on a 24 MP render.
- **Where nothing is registered** (or the model can't be had), a subject mask selects nothing and is listed as not rendered, as before.

A region render (the 100% view) takes the grid from the small render of the whole photo, like colour range targets. It misses orange sunset skies and dark storm clouds, and can take in a pale distant hill that meets the sky; a model would do better (see GAPS).

## Polygon and auto mask (ours)

Lightroom has neither a polygon part nor a known storage for its brush's Auto Mask, so both are ours, kept where Lightroom leaves them alone.

- **Polygon.** A part entry with `What = "Mask/Polygon"`, `amb:Points` (space-separated image fractions `"x1 y1 x2 y2 …"`, stored orientation, like the other geometry) and `amb:Feather` (the soft edge's width, a fraction of the photo's width, 0 to 0.2, default 0.01). Full inside, none outside, a smoothstep across the soft edge centred on the outline; a self-crossing outline fills even-odd. Fewer than 3 points selects nothing, with a note. Lightroom skips the entry, so it sees the mask without that part. Code: `crates/amb-engine/src/mask/polygon.rs`. Command: `add_mask` with `kind: "polygon"`, `values: {"points": [[x, y], …], "feather": 0.01}`.
- **Auto mask.** `paint_mask` with `auto_mask: true` marks the stroke `amb:AutoMask = true`. Each dab's alpha at a pixel is multiplied by exp(−d² / 2σ²), d the colour distance between that pixel and the pixel under the dab's centre, in the OkLab image colour range masks read (× 100, about the scale of CIE ΔE). σ is `AUTO_MASK_SIGMA` in `crates/amb-engine/src/brush.rs`, 12: our guess, to be fitted in the Lightroom trial. Erasing strokes may be auto too. In a 1:1 tile, a dab whose centre is off the tile takes the nearest pixel's colour. Not an AI feature.

## Our model

**Parts.** A *part* is what the editor shows as one mask component. Each brush stroke is its own `Mask/Paint` entry, so consecutive strokes with the same `MaskSyncID` (or, in old files, none) form one brush part. Every other entry is a part on its own.

**Drawing a mask** (an alpha plane the size of the output). Starting from nothing, each part in order:
- Add: alpha = max(alpha, shape × `MaskValue`).
- Subtract or intersect: alpha = alpha × (1 − shape), where an inverted shape is 1 − shape.
- A correction-level range mask (old files) multiplies the result.

Shapes, evaluated per output pixel at its frame position (through the crop's map, so masks stay on the subject when the crop changes):
- **Linear:** smoothstep of the projection between the Zero and Full points, in pixels.
- **Radial:** d = the distance in the ellipse's own axes (1 on the ellipse). Full inside 1 − Feather/100, smoothstep down to 0 at the ellipse. Positive `Angle` turns it clockwise on screen; the half-axes are the corner's offset in pixels turned back by `Angle` (open question 2).
- **Brush** (`crates/amb-engine/src/brush.rs`, the measured model): a dab's falloff is k(ρ) = (1 − ρ^m)^n with ρ the distance over the radius and ln m, ln n cubic in the hardness (soft brushes are nearly gaussian, hard ones nearly a top hat); a dab deposits density × D(flow), D(f) = κf / (1 − f + κf) with κ = 0.1284; dabs combine by screen, α = 1 − Π(1 − deposit·k). Erasing is ours, since how Lightroom stores it is not known: inside an aggregate a stroke with `MaskValue` 0 erases (α × Π(1 − D·k)); in older files a stroke whose zero-ness differs from the part's first stroke erases.
- **Luminance range:** on the photo's perceptual brightness (the base tone look, sRGB-encoded) right after white balance and Exposure, before any local adjustment.
- **Colour range:** Lightroom keeps a clicked sample as a line of `PointModels`: three colour numbers, the sample's x and y as image fractions, and a flag (0 for the first sample, 1 for one added with Shift; measured in the trial, 2026-12-03). The colour numbers' scale isn't known, and dragged areas (`AreaModels`) weren't tried, so we keep our own sample positions in `amb:ColorSamples` (a list of `"x y"` image fractions) inside `CorrectionRangeMask`. The mask is the closest sample's OkLab distance (lightness weighted by ½) through a smoothstep, with the tolerance set by `ColorAmount` (Refine). Lightroom keeps the field it doesn't know; a colour range from Lightroom selects nothing here and is reported.
- **AI, depth and unknown kinds** select nothing, and `amb render` and the editor report them as not rendered yet. Applying them to the whole photo would be worse than leaving them out.

**Local sliders** act right after their global counterparts, through the mask's alpha, scaled by `CorrectionAmount`:

| Stage | Sliders | How |
|---|---|---|
| after white balance and Exposure (scene-linear) | Defringe | above 0, a Defringe of its own (both colours at `MaskStrengths.defringe` × the slider, the global hue ranges) weighted by alpha; below 0, the global Defringe weakened by alpha × the slider |
| after white balance and Exposure (scene-linear) | Exposure, Temp, Tint | gain 2^(EV × alpha); Temp/Tint as red/blue and green gains that keep luminance |
| after global Dehaze | Dehaze | a dehazed copy blended in |
| after the global Glow | Glow (Lightroom) (`LocalGlow`, a fraction), Glow (`amb:LocalGlow`, ours) | a copy with Lightroom's glow at the slider in the photo's own style and shape, then with our Bloom (our global Size, Range and Softness), blended in |
| after the global Texture and Clarity (scene-linear) | Texture, Clarity | a copy through the same local Laplacian filter blended in |
| after the global tone controls | Contrast, Highlights, Shadows, Whites, Blacks | the tone curve with the local values, as a luminance ratio raised to alpha (hue-preserving) |
| after those | Hue; Saturation and Color (toning); Color Grading (`LocalColorGrade…`) | a turn of the encoded colour about the greys, by the slider's angle × alpha; chroma scale and an OkLab tint; the global Color Grading's curves, blended in |
| after sharpening | Sharpness (below 0: a soft blur), Noise | a sharpened, blurred or denoised copy blended in |
| after the global Grain | Grain (`LocalGrain`) | the photo's grain (its Size and Roughness) at the slider, with a pattern of its own for each mask, blended in |

Mask curves (`MainCurve`, `RedCurve`, `GreenCurve`, `BlueCurve`) apply after the global curves, the same way, faded by the mask (`Drawn::apply_curves`); we read them like the global point curve, as Lightroom does (trial, 2026-12-07, `19b-grade`: points from 0 to 255, and through a full mask the same render as the global curve). We also take points written 0 to 1, which Lightroom drops; and Lightroom keeps a `RedCurve` on its own. A mask curve's Refine Saturation (`LocalCurveRefineSaturation`) works as the global curve's.

Not rendered yet (kept in the file, reported): Moire. `LocalPointColors` holds swatches written as the global `PointColors` are, and renders like them. Lightroom's scales (trial, 2026-12-07): `LocalHue` −1 to 1 for −180° to 180°, `LocalGrain` and `LocalGlow` fractions (0.25, 0.5 and 1 were held; whole numbers were dropped, and we ignore them too), colour grading in a mask (`LocalColorGrade…`) in whole numbers ([lightroom-trial-plan.md](../lightroom-trial-plan.md), Last batch). Strengths are in `Calibration.masks` (`MaskStrengths`) for fitting.

**Overlay.** The editor's preview can tint one mask red (`DevelopSettings.masks.overlay`, by its position in `MaskGroupBasedCorrections`), after everything else, as Lightroom's overlay does. The editor asks for the mask itself (`masks.overlay_alpha`) and paints the red on the finished picture after it has measured the histogram and the vectorscope, so the red is never measured; as an outline (`outline_overlay`, Shift+O) only the two-pixel line round the mask, where its weight crosses one half, is red, so the edit inside stays visible; the editor hides the overlay while a develop slider is held; `amb` and the tests get the red from the pipeline.

## Commands

All four are undoable protocol commands (`crates/amb-protocol/src/masks/`), so the editor, the CLI and AI clients make masks the same way. Masks and parts are numbered from 0 as `list_masks` shows them.

- `add_mask {kind, mask?, mode?, values?}`: `kind` linear, radial, luminance or color. Without `mask`, a new mask; with it, a new part of that mask joined by `mode`.
- `set_mask {mask, part?, values}`: without `part`, the local sliders in UI units (by tag, `LocalExposure2012`, or label, `Exposure`), `name`, `active` and `amount` (0–100); with `part`, its geometry (Lightroom's field names: `ZeroX`…, `Top`…, `Angle`, `Feather`, `LumRange`, `ColorSamples`, `ColorAmount`), `mode`, `invert`, `active`, `name`. Geometry is checked (two different linear points; two different radial corners).
- `paint_mask {mask?, part?, mode?, points, size, feather, flow, density, erase?}`: a stroke through `points` (image fractions; gaps filled with dabs 0.2 × the size apart, as Lightroom spaces them). `size` is the radius as a fraction of the photo's width. Without `part` it starts a brush part (a `Mask/Aggregate`), in a new mask without `mask`.
- `remove_mask {mask, part?}`: removing a mask's last part removes the mask.
- `duplicate_mask {mask}`: a copy just after it, "… copy", with new sync IDs.
- `move_mask {mask, to}`: a new position; the panel lists masks in this order. With `part`, one part among the mask's parts: they combine in order, so the first part must add.
- Query `list_masks`: names, amount, active, sliders in UI units, and each part's kind, mode, invert and geometry (for brushes, the stroke and dab counts).

Applying a preset with masks *adds* them to the photo's own (replacing one with the same `CorrectionSyncID`), with the preset Amount scaling their sliders. The old per-tool tags are rendered but not editable with these commands.

## The editor

`ui/tools/masks.js`, opened with the Masks button or M. The panel sits with the crop panel; a canvas over the photo draws the handles. `mask_frame` gives the affine map from the shown (upright, cropped) preview to mask coordinates, so the tool works in every orientation and crop.

- New mask: Linear (L), Radial (Shift+R), Brush (B), Polygon (Shift+L), Luminance, Color. Then draw: a linear from where it is full to where it ends; a radial from the centre out; a brush stroke (Alt erases; [ and ] or the wheel change the size); a colour by clicking it (Shift-click adds samples); a polygon by clicking its corners (click the first one or double-click to close, Backspace takes back a corner). The brush's Auto mask box (A) keeps each stroke to the colour it starts on.
- The selected mask lists its parts, each with its mode (add, subtract, intersect), invert and delete; the same buttons add a part to it. Under them: the part's settings (radial Feather and Angle; luminance From, To and Smoothness; colour Refine and samples; brush stroke count) and the mask's Amount and local sliders, grouped like Lightroom's.
- Dragging a handle (a linear's ends or line, a radial's centre or axis ends) or a slider previews live with an edited copy of the tag as an override; release runs one command, so each change is one undo step with a readable history line ("Mask 2: edit part 1").
- Duplicate, ↑ and ↓ above the parts copy and move the selected mask; dragging a mask's row onto another moves it there too. Each part's own ↑ and ↓ move it among the parts.
- **Effect** above the sliders sets them all at once from a named effect (others go to 0), as Lightroom's Effect menu does: ten of our own (Dodge, Burn, Soften skin, Teeth whitening, Iris enhance, Sharpen detail, Darken sky, Clear haze, Warm light, Cool shadows; `crates/amb-gui/data/mask-effects.json`, our own values) and the user's, saved from a mask with Save… (kept in the app's settings).
- O shows or hides the red overlay of the selected mask; Shift+O draws it as an outline (on by default while drawing). Delete removes the selected part, or the mask with its last part. Esc stops drawing, then leaves.

## Open questions (for the Lightroom trial)

1. Measured, to fit (trial, 2026-12-04, session `9-masks` on flat grey; [lightroom-trial-plan.md](../lightroom-trial-plan.md), Transform and masks as run): a linear gradient's share of the effect at each tenth from Zero to Full is 0.02, 0.08, 0.17, 0.29, 0.43, 0.59, 0.74, 0.87, 0.96, at any width (our smoothstep gives 0.47 at the middle). A radial's soft edge reaches past the ellipse (Feather 25: half at r = 0.88, 0.11 at 1.05; Feather 100: half at 0.53), while ours ends at it and is narrower.
2. Answered (trial, 2026-12-03): a radial's `Angle` turns it clockwise on screen, and its Top/Left/Bottom/Right are the box's corners after the turn (the semi-axes are the corner vector in pixels turned back by `Angle`). Read, drawn and written that way since 2026-12-03; a turned radial Ambrotype saved before then now turns the other way.
3. Answered (trial): erasing is one more `Mask/Paint` stroke in the brush's `Mask/Aggregate` with `MaskValue` 0 and the erase brush's own `Radius`, as we read it.
4. Partly measured (trial, 2026-12-04): a range of 25–75 (full 35–65) is full on the ramp from encoded 0.27 to 0.41 and none from 0.60, and takes flat 18 % grey only partly (0.42), where ours takes it fully: Lightroom's brightness scale is not ours. Original or adjusted photo is still open.
5. Measured, to fit (trial, 2026-12-04): a local +50's change along the global +50's is 1.00 for Texture, about 1 for Whites and Highlights, 1.2 for Clarity and Shadows, 1.3 for Exposure (+1 EV) and Dehaze, 0.83 for Sharpness and Noise, 0.65–0.70 for Contrast, 0.24 for Saturation and 5 to 7 for Blacks.
6. How several masks stack where they overlap (we apply them one after another).
7. Lightroom's colour-range samples: the colour numbers' scale in `PointModels` (the rest is known, see Colour range above), and the `AreaModels` of a dragged area.
8. The frame: Lightroom draws brush masks before the lens corrections (measured by autoshade); we draw every mask on the lens-corrected frame, so with a strong distortion correction a mask lands slightly off. Check radials and gradients too.
9. Answered (trial): Lightroom Classic 16 keeps brush strokes in the XMP (`crs:Dabs`, "d x y" per dab); no `.acr` file was written.
