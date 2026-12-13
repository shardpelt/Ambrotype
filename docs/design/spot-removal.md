# Spot removal (heal and clone)

Status: implemented 2026-10-10. Round heal and clone spots, read and written as Lightroom's own `RetouchAreas`; Lightroom's brushed spots, content-aware and generative fills, and the pre-2018 `RetouchInfo` are read and rendered. AI Remove (our own content-aware fill, Big-LaMa) added 2026-11-02. Red eye is not done yet.

Code: `crates/amb-presets/src/retouch.rs` (the shared model), `crates/amb-engine/src/retouch/` (rendering: `heal.rs`, `inpaint.rs`, and the donor search in `source.rs`), `crates/amb-protocol/src/spots.rs` (commands), `crates/amb-gui/ui/tools/spots.js` (the tool).

## Lightroom's format

Facts from Lightroom-written files, as reported by the autoshade project (MIT, see NOTICE), which read them from a library of real sidecars, and an Adobe forum post showing a heal area:

- **`RetouchAreas`** is a list of areas. Each has `SpotType` (`heal`, `clone`, or `heal_patchmatch` for Lightroom's content-aware fill, with `fill_method="firefly"` when it is generative), `SourceState` (`sourceAutoComputed` or `sourceSetExplicitly`), `Method` (`gaussian`), `Feather` 0..1, `Opacity` 0..1, `Seed`, and its shape in `Masks`.
- **Shape:** a `Mask/Ellipse` component (`X`, `Y` the centre; `SizeX`, `SizeY` half-extents as fractions of the frame's *width*, so a round spot has equal sizes) or `Mask/Paint` brush strokes (the same dab format as brush masks, [masks.md](masks.md)).
- **Donor:** `SourceX` and `OffsetY` are the donor's centre as absolute fractions, despite the second name. Content-aware and generative areas store a search window instead, not a donor, and their pixels are not in the file.
- **`RetouchInfo`** (pre-2018) is a list of strings, `centerX = 0.5, centerY = 0.4, radius = 0.02, sourceState = …, sourceX = 0.6, sourceY = 0.4, spotType = heal` (darktable's importer reads them the same way). We assume its radius is in frame widths too.
- Coordinates are fractions of the uncropped photo in stored orientation, as for masks and the crop. `EnableRetouch` false turns them all off.


## Visualise spots

Spot panel → **Visualise** (A) shows the photo as Sobel edges, white on black, so dust and specks stand out, as Lightroom's Visualize Spots does; the slider raises the threshold so only stronger edges show. It is drawn in the page from the preview (`spots.js`, `drawEdges`), so it costs no render.

## How we render them

Spots run in order on the scene-linear image at the end of the first pipeline stage, before masks are drawn, so range masks see the cleaned photo.

- **Alpha:** a round spot is full inside 1 − `Feather` of its radius and fades to 0 at its edge (smoothstep), times `Opacity`. A brushed spot uses the brush model.
- **Clone:** the donor area copied as it is.
- **Heal:** the donor copied at a whole-pixel offset (so its texture isn't blurred), then matched to the spot's surroundings. In log space, the difference between the spot's surroundings and the donor's (a band just outside the spot, smoothed along it) is carried smoothly across the inside as a membrane (push-pull interpolation), and added. Brightness, colour and curved shading carry over from the whole edge, which a plane (used until 2026-10-22) couldn't do for long brushed strokes; the donor's texture stays. This is ours, not Lightroom's algorithm.
- **No donor** (content-aware, generative, or a spot added without one), and the editor's pick for a new spot: the search follows the spot's own shape, round or brushed. Candidates lie in 24 directions, just clear of the spot along each one and up to 2.5 times further. Each is scored on the band around the spot (log luminance with a small floor, so the noise of near-black areas doesn't swamp it): how far the donor's band differs from the spot's in shape, and a little in level (brightening a much darker donor brings up its noise and faint lines); how far the donor's inside strays from what its own band predicts (an object or a line in the donor); how different its fine texture is; and its distance, counted in the spot's narrowest width (beside a long stroke is near, along it is far). A donor may not overlap the spot. `amb render` and the editor say that content-aware and generative spots are approximated this way when AI Remove's model is not installed.
- A test scores a brushed heal across a curved scar on skin-like texture with rounded shading (`brushed_heal_blends_in`): leftover blemish 0.019 (0.087 before), seam 0.008 (0.027), fine texture kept at 88% (84%).
- Spots work on the cropped image, so a donor outside the crop is clamped to the crop's edge.

## Commands

- `add_spot {at, radius?, kind?, source?, source_auto?, feather?, opacity?}`: a round spot; `kind` heal (default) or clone, `radius` a fraction of the width (default 0.02), `source` the donor centre (searched for at render time when absent), `feather` and `opacity` 0–100.
- `set_spot {spot, values}`: `at`, `radius` (round spots), `source` (`null` to search again), `kind`, `feather`, `opacity`, `active`.
- `remove_spot {spot}`; query `list_spots` (a brushed spot lists its `at`, the middle of its strokes as `set_spot` moves it, and `strokes`, its dab centres thinned to half the brush radius apart).

## The editor

`ui/tools/spots.js`, opened with the Spots button or Q. Click a blemish: the backend's `spot_source` runs the donor search on a small render, and the spot is added with that donor (`sourceAutoComputed`), drawn as a dashed circle joined to the spot. Drag the spot (its donor moves with it) or the donor. The panel has Heal/Clone, Size (% of the width), Feather and Opacity, for the selected spot or the next one; [ and ] or the wheel resize; Delete removes the selected spot; Remove all is one undo step. Dragging on the photo paints a brushed spot instead (`add_spot` with `points`: one `Mask/Paint` stroke in the brush-mask dab format, the brush size and Feather from the panel); its donor is searched for the stroke's own shape (`spot_source` with `points`), and the stroke's centre copies from it, as the engine reads Lightroom's brushed spots. A brushed spot is drawn along its strokes (its source as the same strokes, dashed) and is dragged like a round one: grab it anywhere on its stroke, and its dabs move (`set_spot` with `at`).

## Open questions (for the Lightroom trial)

1. How Lightroom's heal blends (we fit a plane; Lightroom's result is smoother at the edges) and what `Feather` means exactly. Against Lightroom's render of the same spots (trial, 2026-12-05, `13s-spots`), ours make 0.7 to 1.05 of its change for clone and 0.4 to 1.7 for heal, shaped differently. Lightroom's own heal and clone spots, placed by hand (2026-12-06), are written as ours are, with one field more: `SpotType` `heal` or `clone`, `sourceAutoComputed`, `Method` `gaussian`, `HealVersion` 2 (we leave it out, and Lightroom draws ours without it), `Opacity` 1, `Feather` 0, `Seed` 2, a click as a `Mask/Ellipse` and a stroke as a `Mask/Paint`. Its renders of them aren't compared with ours yet. Its Remove spots are content-aware (`heal_patchmatch`, with `Seed` and patch-match fields: `pm_*`, the patch's digest and its target and search boxes in pixels).
2. Whether `RetouchInfo`'s radius is in widths.
3. Answered (trial, 2026-12-05, `13-masks-spots` and the probe `13s-spots`): Lightroom Classic 16 leaves a spot undrawn without `Seed` on the area and `Alpha`, `CenterValue` and `PerimeterValue` on its ellipse. We write them since that day (`Seed` 2 and `Alpha` 0, `CenterValue` 1, `PerimeterValue` 0, as on Lightroom's own spots), and Lightroom draws our heal and clone spots. The patch-match fields aren't needed. A Size of 10 on a 1600×1000 frame is `SizeX` = `SizeY` = 0.016.
4. Whether spots, like brushes, are placed before the lens corrections.
5. Red eye (`RedEyeInfo`) and pet eye: the format, from Lightroom's sidecar of the synthetic `eyes` target (trial, 2026-12-05, `15-hand`). It is a list of strings, one per eye, such as `x = 0.313636, y = 0.302703, width = 0.012908, height = 0.019600, alpha = -0.089710, density = 0.916613, strength = 0.176716, redBias = 0.472549, pupilSize = 0.500000, pupilDarkenAmount = 0.500000, adaptivePupilColor = 0, gammaEncodeCorrection = 1, showPetEyeHighlight = 1, highlightX = 0.591000, highlightY = 0.424000`. `x` and `y` are the eye's centre and `width` and `height` about the pupil's radius, as fractions of the frame's width and height; `pupilSize` and `pupilDarkenAmount` are the two sliders (0.5 at their default, 50). A pet eye has `adaptivePupilColor = 1` (and `redBias` 0.343 in the sample). `alpha`, `density`, `strength` and `redBias` look like what Lightroom's detection found; ours would write its own. No render of the fixed eyes exists (`lr-out/15-hand` was exported before they were placed), so how strong the fix is will be ours.

## AI Remove (2026-11-02)

The panel's **Remove** kind (and `add_spot` with `kind: "remove"`) writes a content-aware spot (`heal_patchmatch`, no donor), as Lightroom's Remove does. Lightroom's own content-aware and generative spots are filled the same way.

- **The model:** Big-LaMa (Apache-2.0, trained on Places2), the "remove" task in Settings → AI models. 208 MB, so it is never downloaded by itself. It runs with tract on the CPU: about 12 s to load once, then about 10 s a spot on 4 cores. Until it is installed, these spots are healed from a searched donor, as before.
- **What it sees** (`retouch::fill_one`): a square box around the spot, 3 radii each way and at least 512 px across, slid inward at the photo's edges so it stays square, brought to 512 × 512 by averaging (a box smaller than the model's size, which a small spot used to give, was blown up and looked nothing like a photo; a larger one was point-sampled and aliased). The 1:1 view's tiles read the whole box (`footprints`), so they fill alike. Brightness is scaled so the box's 99.5th percentile of luminance sits at 1, then sRGB-encoded; the hole is zeroed and marked where the spot's alpha is over 0.01.
- **Back into the photo:** the fill is sampled back bilinearly, decoded and rescaled, and blended by the spot's alpha. The model gives a clean fill, so grain is put back: the spread of the box's fine detail (pixel minus its 3 × 3 mean) outside the hole, as seeded noise.
- **Kept:** the last 16 fills, by a hash of the model's input, so a preview re-render doesn't run it again.
- **Next:** the same network in our own WGSL kernels on the GPU, checked against tract, with the CPU as the fallback.

