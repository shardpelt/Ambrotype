# Red eye and pet eye

Status: implemented 2026-12-13. Read, written and rendered as Lightroom's own `RedEyeInfo`. No Lightroom render of a fixed eye exists (the trial's `15-hand` was exported before its eyes were placed), so the look is ours.

Code: `crates/amb-presets/src/red_eye.rs` (the format), `crates/amb-engine/src/red_eye/` (`mod.rs` renders, `find.rs` finds a pupil), `crates/amb-protocol/src/red_eyes.rs` (commands), `crates/amb-ops/src/red_eye.rs` (from a point to a command), `crates/amb-cli/src/red_eye.rs` (`amb red-eye`), `crates/amb-gui/ui/tools/red-eye.js` (the tool).

No AI model takes part: a pupil is found by its colour and shape. So it works in AI-free mode and leaves no AI mark.

## Lightroom's format

From Lightroom's sidecar of the synthetic `eyes` target (trial, 2026-12-05, `15-hand`). `RedEyeInfo` is a list of strings, one per eye:

`x = 0.313636, y = 0.302703, width = 0.012908, height = 0.019600, alpha = -0.089710, density = 0.916613, strength = 0.176716, redBias = 0.472549, pupilSize = 0.500000, pupilDarkenAmount = 0.500000, adaptivePupilColor = 0, gammaEncodeCorrection = 1, showPetEyeHighlight = 1, highlightX = 0.591000, highlightY = 0.424000`

- `x`, `y`: the eye's centre, in fractions of the uncropped photo as stored. `width`, `height`: about the pupil's radius, as fractions of the photo's width and height.
- `pupilSize`, `pupilDarkenAmount`: the two sliders, 0 to 1 (0.5 is their default, 50).
- `adaptivePupilColor = 1`: a pet eye. `showPetEyeHighlight`, `highlightX`, `highlightY`: its catchlight, and where it is in the pupil's box.
- `alpha`, `density`, `strength`, `redBias`: what Lightroom's detection found, it seems. We don't read them. An eye of ours has the sample's numbers; a change to an eye keeps every field it doesn't touch, and fields we don't know.
- `EnableRedEye` off: no eye is corrected, and the list stays.

## The look

On the scene-linear photo, right after spot removal and before the masks. Its constants are at the top of `mod.rs`.

- **Red eye:** inside the pupil the red is taken out (the light left is green and blue's) and the rest goes darker by Darken: 0 to 3.3 stops. Bright neutral pixels, the flash's catchlight, stay.
- **Pet eye:** the glow has any colour and is often white, so the whole pupil goes dark, 1.5 to 9.5 stops below its glow, and a small catchlight is drawn (can be off).
- **Pupil size** scales the corrected pupil from half to one and a half times the stored one; 50 is as stored.
- **The edge:** just outside the pupil only what has the flash's colour changes. A rim the circle missed goes too, and the iris and skin stay.
- The 1:1 view's tiles read each eye's whole box (`footprints`), as for spots, so they look as the full render does. It is a CPU step in the GPU preview.

## Finding a pupil

`red_eye::find` looks for a patch of the flash's colour around the point: redder than skin or an iris for a red eye, brighter than what is around it for a pet's. The patch must be about as wide as high and fill its ellipse. It looks within 3% of the photo's width, or 1.5 times the radius given. `amb_ops::red_eye` turns it into the command. Where no pupil is found, a circle that was given is used as it is; with only a point, nothing is added.

## Commands

- `add_red_eye {at, size, pet?, pupil_size?, darken?, catchlight?}`: `size` is the pupil's half-width and half-height, in fractions of the photo's width and height.
- `set_red_eye {eye, values}`: `at`, `size`, `pet`, `pupil_size`, `darken` (0 to 100), `catchlight`, `catchlight_at`.
- `remove_red_eye {eye}`; query `list_red_eyes`.
- `amb red-eye PHOTO --at X,Y;X,Y [--pet] [--radius R] [--pupil N] [--darken N] [--no-catchlight] [--apply]`.

## The editor

Shift+E, the Spot panel's **Red eye…**, or Retouch tools. Click an eye to correct it; drag from the pupil's middle to its edge where it isn't found. Drag a corrected eye to move it. The panel has Red eye or Pet eye, Pupil size, Darken and (pet) Catchlight, for the selected eye or the next one. Delete removes the selected eye; Remove all is one undo step.

## Left

- Against Lightroom's look: needs its render of a fixed eye. The trial is over.
- Finding every eye in a photo by itself: today each eye is pointed at.
