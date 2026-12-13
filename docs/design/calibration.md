# Calibration panel

Status: implemented 2026-10-10; Hue and Saturation fitted to Lightroom Classic 16 on 2026-12-13, Shadow Tint still our own.

Code: `crates/amb-engine/src/primaries.rs`, applied with the camera matrix in `crates/amb-engine/src/pipeline/camera.rs`. The editor's Calibration panel is generated from the registry like the others.

## Tags

| Tag | Range | Ours |
|---|---|---|
| `RedHue`, `GreenHue`, `BlueHue` | −100..100 | Turn a primary about the grey axis. Positive moves red toward yellow, green toward cyan, blue toward magenta. ±100 gives 0.33 of it to the next primary and takes 0.33 from the last. |
| `RedSaturation`, `GreenSaturation`, `BlueSaturation` | −100..100 | Move a primary away from grey (positive) or toward it. +100 takes 0.4 of it out of the other two, −100 adds 0.4 to them. |
| `ShadowTint` | −100..100 | Positive adds magenta to the shadows, negative green. ±100 is 0.35 stops on the green channel in the deepest shadows, fading out by scene-linear 0.18. |
| `EnableCalibration` | bool | False turns all of the above off. |

## The model

Measured from Lightroom's renders of our charts and ten raws ([lightroom-trial-plan.md](../lightroom-trial-plan.md) §6, 15). Each Hue and Saturation slider is one matrix on scene-linear ProPhoto colour, after the white balance and before the base look:

1. Each primary is split into grey (1/3, 1/3, 1/3) and its difference from grey. The hue slider adds that difference turned a quarter about the grey axis, times 0.57; the saturation slider adds the difference itself, times 1.2. Both are proportional to the slider, and the sliders' changes add up (several at once were never rendered).
2. Each row's diagonal is set so (1, 1, 1) stays (1, 1, 1): white and greys don't change.
3. On a raw with a camera's base look the primaries are `RAW_PRIMARIES`, one set for all cameras; anywhere else they are ProPhoto's. The matrix folds into the camera matrix, so it costs nothing per pixel.
4. Shadow Tint scales green down (or up) and red and blue the other way by half as much, weighted by a smoothstep from the darkest values to 0.18.

The constants are in `PrimariesStrengths` (the `primaries` section of the calibration file).

## Open questions

1. **What `RAW_PRIMARIES` are.** They are about alike for the ten cameras, and not the primaries of the camera matrix: using those makes the hue sliders half as strong again as Lightroom's. Lightroom rendered these steps at Temperature 5500 and Tint +150 only, so whether they change with the white balance is not known.
2. **Shadow Tint.** Lightroom raises the photo's black per channel instead ([lightroom-findings.md](../lightroom-findings.md)); by how much differs between photos.
