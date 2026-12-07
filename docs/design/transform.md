# Transform

Status: implemented 2026-10-10. The manual sliders and Upright Auto, Level, Vertical and Full render. Guided (2026-10-12) works our own way; see below. Since 2026-12-06 a Lightroom sidecar's own Upright correction is rendered from the matrix it keeps; see "Lightroom's stored correction".

Code: `crates/amb-engine/src/transform.rs` (the sliders' model, and Lightroom's stored Upright matrix), `crates/amb-engine/src/upright.rs` (finding the Upright correction), composed into the resampling pass in `crates/amb-engine/src/lens/`. The editor's Transform panel (an Upright choice and the sliders) is generated from the registry like the others.

## Tags

| Tag | Range | Ours |
|---|---|---|
| `PerspectiveVertical` | −100..100 | Keystone about the horizontal axis. Negative widens the top: it straightens verticals that lean together in a photo taken looking up. |
| `PerspectiveHorizontal` | −100..100 | Keystone about the vertical axis. Positive makes the right side taller. |
| `PerspectiveRotate` | −10..10 degrees | Turns the photo about its centre. Positive is counter-clockwise, like `CropAngle`. |
| `PerspectiveAspect` | −100..100 | Positive stretches the photo vertically, negative horizontally. The area stays the same. |
| `PerspectiveScale` | 50..150 (default 100) | Scales the photo about its centre. |
| `PerspectiveX`, `PerspectiveY` | −100..100 | Move the photo right and down. ±100 is half the width or height. |
| `EnableTransform` | bool | False turns all of the above off. |
| `CropConstrainToWarp` | bool | Constrain Crop: zooms in until no blank areas remain (shared with the lens corrections). |
| `PerspectiveUpright` | 0..5 | Upright mode: 0 off, 1 Auto, 2 Full, 3 Level, 4 Vertical, 5 Guided. The names are Adobe's (help and Kost); the numbers are Lightroom's renders of each (trial, 2026-12-04) and ExifTool's table. Until 2026-12-04 we read 2 as Level, 3 as Vertical and 4 as Full, so an Upright mode set in Ambrotype before then now shows as another mode. Guided is rendered only from a matrix Lightroom stored for it; without one `amb render` and the editor say it is left off. |
| `UprightTransform_0` to `_5` | text | Lightroom's own correction for each `PerspectiveUpright` value, as a matrix. The one for the photo's mode is rendered instead of ours; see "Lightroom's stored correction". Kept as they are in the sidecar. |
| Other `Upright*` | — | The rest of Lightroom's Upright analysis (focal length, centre, digests). Image-specific and not read. Not reported as missing. |


## Guided Upright (ours)

Lightroom keeps Guided's lines in `UprightFourSegments_*`, which nothing we can read describes, and writing a guess could break Lightroom's files. So our Guided tool doesn't use `PerspectiveUpright` 5:

- Transform → Upright → **Guided…** shows the photo without crop or Transform. Drag up to four guides along lines that should be vertical or horizontal (each counts as whichever it is closer to); drag an end to adjust, right-click it to remove; Enter applies, Esc cancels.
- `upright::guided` finds the Transform sliders that straighten the guides: Rotate always, Vertical with two or more vertical guides, Horizontal with two or more horizontal ones (a least-squares fit, so more guides than needed are averaged). Aspect, Scale and the offsets stay as they are, since they don't change whether a line is straight.
- One undo step sets Vertical, Horizontal and Rotate, turns Upright off, clears the crop (Alt keeps it, as with the other modes) and keeps the guides in `amb:UprightGuides` so they can be edited again. Lightroom reads the sliders, so the photo opens corrected there too, as a manual Transform.
- Limits: Rotate only goes to ±10°, and Vertical and Horizontal to ±100 (the model's 30° tilt); guides that need more are fitted as far as they go, and the editor says how far off the worst one still is.

## The model (ours, not Adobe's)

The sliders build one homography on the lens-corrected frame, in stored orientation. In order:

1. **Vertical and Horizontal** turn a virtual pinhole camera about the frame's x and y axes: H = K·R·K⁻¹. The camera's focal length is fixed (a 35 mm equivalent of 35 mm, with the frame's diagonal as 35 mm film's). Then the frame centre is moved back to its place at its old local size, so the photo keystones about its centre. ±100 is a 30° turn.
2. **Rotate** about the centre, clockwise for a positive value (Lightroom's, measured 2026-12-05).
3. **Aspect**: the vertical stretch over the horizontal stretch is 1.2^(Aspect/100), at the same area (measured 2026-12-05).
4. **Scale** about the centre.
5. **X and Y** move the photo right and up, ±100 by 0.75 of the width or height (measured 2026-12-05).

The constants and signs live in `TransformStrengths` (the `transform` section of the calibration file).

## Upright (ours, not Adobe's)

Upright finds a correction from the photo's own straight lines, unless the sidecar keeps Lightroom's own for the mode (next section). It comes before the sliders, which apply on top of it, as in Lightroom.

As in Lightroom, picking an Upright mode in the editor clears the manual Transform sliders and the crop in the same undo step; holding Alt keeps the crop (Kost, cited in Q3). Adobe's help describes Full as Level, Vertical and Auto together.

1. **Analysis image.** The photo is shrunk by a whole factor to at most 1024 pixels on the long side, then lens-corrected (so straight lines are straight). The editor and export start from the same full-size photo, so they find the same correction. The editor finds it once per mode and lens setting, not per preview.
2. **Lines.** A small line-segment detector, in the spirit of LSD: a light blur, Sobel gradients on the square root of luminance, then pixels with a strong gradient grow into regions whose edge direction stays within 22.5°. Regions that are long (3% of the long side), thin and well filled become segments.
3. **Fit.** Segments within 25° of vertical or horizontal are candidates. A pinhole camera (focal length from EXIF times the crop factor, or 35 mm) is turned: tilt about the x axis, about the y axis, then roll. First a robust fit from no correction, then least squares on the segments within 2.5°.

| Mode | Turns | Lines used |
|---|---|---|
| Level | roll | horizontals, verticals at half weight |
| Vertical | vertical tilt, roll | verticals, horizontals at 0.3 weight |
| Full | both tilts, roll | both |
| Auto | both tilts, roll | both, with a larger penalty on the tilts, so strong corrections are made only partly |

A small penalty on the tilts in the robust fit keeps a tilt that few lines settle from running away. Too few lines (about two lines a fifth of the frame long) means no correction. The constants are in `UprightStrengths` (the `upright` section of the calibration file).

Full on a building seen at an angle squares up its receding sides, as Lightroom's Full does. That is often a strong change; Auto is the gentler choice.

## Lightroom's stored correction

Lightroom keeps the correction it found for each mode in the photo's settings, and renders from it (question 5). So does Ambrotype since 2026-12-06: when the sidecar (or a DNG's own metadata) holds `UprightTransform_N` for the photo's `PerspectiveUpright` value N, that matrix is the Upright correction, and nothing is found from the photo's lines.

- **The matrix:** nine numbers with commas between them, a 3×3 homography row by row. It takes the uncorrected photo to the corrected one, in fractions of the frame: 0 to 1 across the width and across the height, from the top left corner. The corrected frame has the photo's size. A pixel's centre is at (x + 0.5) / width.
- **Which frame:** the lens-corrected photo in its stored orientation, as our own correction. Checked on photos stored upright only (orientation 1).
- **Checked** on the trial's facade (`17b-upright`, full size, 2048 × 1536): in `amb render` of `kU1` (Auto's matrix) and of `kU1swap` (Level's matrix in Auto's place), the facade's windows are within 0.05 px of where Lightroom's renders have them (42 and 48 windows, by their centres). Our own Auto, found from the lines, was some 50 px off there.
- **Without a matrix** for the mode (a photo edited here, or one Lightroom never analysed), or with one that isn't nine finite numbers with an inverse, the correction is found from the lines as before.
- **The identity** in an Auto, Full, Level or Vertical slot means Lightroom found nothing to correct: the photo is left alone, and nothing is searched.
- **Guided:** `UprightTransform_5` is the identity until guides are drawn, which reads as no matrix. One that isn't the identity is rendered the same way; this has not been checked against a Lightroom render.
- **Stale matrices are not noticed.** Lightroom keeps `UprightDependentDigest` beside them, which says what they were found for (the lens corrections, we suppose); it finds them again when that changes. We don't read it, so a lens correction changed here after Lightroom analysed the photo is rendered with the old matrix ([GAPS.md](../GAPS.md)).
- **The editor** uses the stored matrix of whichever mode is picked, so picking another mode on a Lightroom photo shows Lightroom's correction for it. The matrices stay in the sidecar as they were.
- **Not copied to another photo:** a preset or Paste settings brings the mode over, never the `Upright*` analysis (`apply_preset` leaves those names out), so the other photo keeps its own matrices or has its correction found.

## Pipeline placement

- The Transform comes after the lens corrections and before the crop, as in Lightroom: the crop is drawn on the transformed photo.
- It is part of the single resampling pass: output pixel → crop → transformed frame → inverse homography → lens-corrected frame → zoom → manual distortion → profile distortion → per-channel CA → source. A transformed, cropped, lens-corrected photo is interpolated once.
- The transformed frame has the size of the uncropped photo. Areas the photo no longer covers are blank, filled like the lens pass's.
- Constrain Crop finds the smallest zoom about the centre that leaves no blanks, after the lens's own fill.
- Upright is applied first, then the sliders: H = sliders · Upright, on the lens-corrected frame. Upright is Lightroom's stored matrix or the correction we found, never both.
- Masks and spots use the crop's frame, which is now the transformed frame. Lightroom's side is rendered (trial, 2026-12-05, `13-masks-spots`: a mask with distortion, with Transform and with a crop), to compare.

## Open questions (for the Lightroom trial)

1. **Signs.** Answered (trial, 2026-12-05, session `14-upright`: a synthetic leaning facade whose answer is known, measured by its edges): a positive Rotate turns the photo clockwise and a positive Y moves it up, the opposite of our guesses; Vertical, Horizontal and X were right. Ours follow since that day. Session `8-transform` (2026-12-04) has every slider on two raws and the edge pattern too ([lightroom-trial-plan.md](../lightroom-trial-plan.md)).
2. **Strengths.** Answered for Aspect (±100 is a ratio of 1.2: −100 widens the facade 1.10 times and shortens it 0.91) and the offsets (±50 moves 0.37 to 0.38 of the frame, so ±100 is 0.75), ours since 2026-12-05. Open: the tilt, which isn't linear in Lightroom (Vertical +50 makes 95 % of +100's keystone change and −50 65 % of −100's; ours about half), and the focal length (fixed, or the photo's own, as `UprightFocalLength35mm` hints).
3. **Order** of Rotate, Aspect and Scale against the keystone, and whether Lightroom keeps the centre fixed.
4. **Which frame** the crop, masks and spots refer to once a Transform is set.
5. **Upright.** How close our corrections come to Lightroom's for each mode, and how strong Auto is (Lightroom's four modes are rendered on two raws and the edge pattern in `8-transform`). Whether `UprightTransform_0..5` hold Lightroom's solved transforms (one per mode?); if they do, a Lightroom sidecar could be rendered exactly, without solving. Answered (trial, 2026-12-06): they do, and Lightroom keeps `UprightTransform_0` to `_5` in its catalogue: six 3×3 matrices as text, row by row, one per `PerspectiveUpright` value (0 Off, and 5 Guided without guides, are the identity; 1 Auto, 2 Full, 3 Level, 4 Vertical), beside `UprightFocalLength35mm` (its estimate of the focal length), `UprightCenterNormX`/`Y`, `UprightDependentDigest` and `UprightPreview` true. On photos that needed only a turn they are affine (last row 0 0 1, equal diagonal). Lightroom renders from them, and writes them into the file's XMP (`crs:UprightTransform_N`) on Save Metadata: a copy of the facade whose `UprightTransform_1` was swapped for its `_3` rendered the Level correction in Auto mode, within 0.06 px, and the unchanged copy matched its Auto matrix within 0.4 px at 2048 px (`17b-upright`). Each matrix is a homography from the uncorrected photo to the corrected one, row by row, in coordinates from 0 to 1 across each axis (x over the width, y over the height, from the top left). Lightroom stores them once it has analysed the photo (shown in Develop or selected in Library, or a mode set through the SDK on a raw); a photo exported before that is solved afresh at export, which came out up to about 0.5° from the stored solution (`UprightPreview` true marks one solved on the preview). Lightroom's Upright buttons ignore computer use's clicks. On the synthetic facade (`14-upright`, 2026-12-05) our Full and Vertical match Lightroom's, our Auto removes 31 % of the keystone where Lightroom's removes 77 %, and our Level leaves a little tilt (0.02 against 0.00, in dx/dy). On the owner's 17 photos (`16-own`) Lightroom's Upright left 3 alone that ours corrects. Since 2026-12-06 a stored matrix is rendered ("Lightroom's stored correction"), so these differences are left only for photos without one.
6. Answered (trial, 2026-12-04): the mode numbers are 0 Off, 1 Auto, 2 Full, 3 Level, 4 Vertical, 5 Guided. Guided's lines (trial, 2026-12-06, two guides drawn by hand): `UprightFourSegmentsCount` is how many, and each `UprightFourSegments_N` is one guide as `x1,y1,x2,y2` in fractions of the photo (`0.122820919,0.449936629,0.129952456,0.700887199`). With them Lightroom stored `UprightTransform_5` (`1.105041477,-0.021573437,-0.004286542,0.000000000,1.175788270,-0.044146728,0.000000000,0.083795515,1.000000000` for those two near-vertical guides), `UprightGuidedDependentDigest`, `UprightFocalLength35mm` and `UprightPreview` False. Still open: whether Lightroom takes guides without its digest, so ours still writes sliders.
