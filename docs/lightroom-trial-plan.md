# Lightroom trial: what to do, step by step

A month of Lightroom Classic is our one chance to gather **ground truth**: Lightroom's renders of known pictures at known settings, and the facts of its interface. The renders stay usable after the subscription ends, so the month is for batch capture, not for exploring.

**Rule 1: build the kit before subscribing.** Each day of the month should be spent mostly waiting on exports.

Most of the month is two clicks per batch: **Import** a kit folder, then **Export** it with a saved export preset. The pictures come with settings already attached (an `.xmp` sidecar per file, or settings inside a DNG), so Lightroom applies them on import. Only part 4 is done by hand.

## Can Claude click through it?

Yes, for the parts done by hand, using computer use in the **Claude desktop app** on the computer that runs Lightroom:
- Turn on Settings → This computer → Computer use in the app (it's off by default), then ask in a chat there.
- In a claude.ai chat in a browser, the composer's + menu may offer Devices: pick your computer there before sending.
- You approve each app it may use. Lightroom gets full access; a browser only read access.
- Claude sees the screen and clicks like a person, so it's slow. It suits part 4 (reading slider ranges, drawing a mask, saving a sidecar), not thousands of exports.

The batches don't need it: two clicks each, or one command of our own Lightroom Classic plug-in, which also reads every slider's range ("The plug-in" below).

## Short version

1. Before: build `amb`, run the kit script, shoot the own-photos list, set up a drive.
2. Day 1, on the free 7-day trial: install, write down versions, set preferences, make the export presets, add our plug-in, run **0-check** by hand and with the plug-in, and check the results.
3. Then subscribe and run the batches: **1a, 1b, 2, 3, 4, 6**, about a day of exports in all, and later **7, 8, 9** (profiles, Transform, masks), with the plug-in.
4. By hand: interface facts, Auto, preset Amount, profiles, masks, red eye, Point Color, Upright, our `amb:` tags.
5. Copy the exports to two drives, then cancel.

## 1. Before you subscribe

### The kit

On the computer that will run Lightroom, from the repo:

```sh
cargo build --release -p amb-cli
tools/lightroom-kit/make-kit.sh /Volumes/Kit/lr-kit
```

It downloads ten CC0 raws from raw.pixls.us (about 260 MB, checked against their SHA-256) and writes one folder per session. On Windows, run it in Git Bash.

- **Put the kit on an APFS (Mac) or NTFS (Windows) drive, not exFAT.** The raws in a session are then hard links to the ten downloads and cost no space. On exFAT every step is a full copy: 2-real alone would be about 150 GB.
- Each folder has a `manifest.csv` listing every file with its settings. Keep it; the fitting reads it.

| Folder | Pictures | Files | Kit size |
|---|---|---:|---:|
| `0-check` | The Sony foliage raw and the synthetic grey ramp, the tone sliders only | 134 | 0.6 GB |
| `1a-synthetic` | Synthetic grey ramp, hue × saturation grid and colour chart, every global slider | 1,845 | about 16 GB |
| `1b-synthetic-detail` | Synthetic edge and frequency pattern: Texture, Clarity, Dehaze, sharpening, noise reduction, grain | 83 | 1.5 GB |
| `2-real` | All ten raws, every global slider | 6,150 | links only |
| `3-real-detail` | The Nikon still life and the Canon chart in snow: the detail sliders | 166 | links only |
| `4-lens` | All ten raws: distortion, vignetting, lens profile amounts, defringe | 470 | links only |
| `6-interaction` | The first two raws (the Sony foliage and the Pentax river): five pairs of coupled sliders, each a 5 × 5 grid | 252 | links only |
| `7-profiles` | The three chart raws and three real ones (2414 foliage, 4662 terracotta, 3581 tungsten): Adobe Standard, four or five Camera Matching profiles per maker, the Adobe Raw profiles, and Artistic 01, Modern 01, Vintage 01 and B&W 01 at Amount 0, 50, 100, 150 and 200 | 194 | links only |
| `8-transform` | The Canon roofs (4650), the Panasonic chart (1516) and the synthetic edge pattern: Vertical, Horizontal, Aspect, X and Y at −100, −50, 50 and 100, Rotate ±5 and ±10, Scale 50 to 150, and Upright 1 to 4 | 99 | about 0.6 GB |
| `9-masks` | Synthetic flat 18 % grey, ramp, colour chart and edges, each step one mask made with our mask commands: linear gradients, radials at Feather 0 to 100 and a luminance range, at −1 EV; every local slider at +50 (Exposure +1 EV) over the whole frame | 104 | 1.4 GB |

**The ten raws** (`tools/lightroom-kit/raws.tsv`, all CC0):

| File | Camera | Shows |
|---|---|---|
| 2414.ARW | Sony A7 III | Bare trees and a pine, overcast: foliage, fine branches |
| 2469.PEF | Pentax K-1 | River, mountains, blue sky with clouds |
| 3151.ARW | Sony A6400 | Sea with two ships, grey sky |
| 4650.CR3 | Canon EOS 90D | Town roofs under a dull sky |
| 3581.NEF | Nikon Z 6 | Indoor still life in tungsten light |
| 2783.RAF | Fujifilm X-T3 | Saturated product shot (X-Trans) |
| 4662.CR3 | Canon EOS R6 | Terracotta figures: oranges, skin-like tones |
| 983.CR2 | Canon EOS 5D Mark IV | Colour chart in snow, blue sky |
| 1516.RW2 | Panasonic GH5 | Colour chart and grey scale on wood |
| 1993.ORF | Olympus E-M1 II | Colour chart held in a hand, dim light |

### Your own photos (shoot these yourself)

The CC0 set has no portrait, night or backlit scene, and some tests need a particular shot. Raw files from your camera (CR2/CR3/NEF/ARW/RAF..., not DNG), in a folder `5-own/`:

| Shot | For |
|---|---|
| A portrait in daylight (yourself is fine) | Skin in profiles and presets |
| A grey card or plain wall, evenly lit | Mask falloff |
| A portrait with flash and red eyes; a pet's eyes with flash | How Lightroom stores red eye and pet eye |
| A night street with lights | Highlights, noise |
| A backlit scene (into the sun) | Highlights, Dehaze |
| A building shot tilted upwards; a straight horizon taken crooked | Upright and Transform |
| A brick wall or tiles, square on, with each lens you own | Lens profiles and distortion |
| Three brackets, ±2 EV, on a tripod; one more set handheld | HDR merge |
| Any raw from your camera with a negative's sidecar from `amb negative analyze` next to it | Whether Lightroom keeps our `amb:` tags |

### The drive

- Keep Lightroom's catalogue and Camera Raw cache on the fastest internal drive.
- With two external drives, use one for the kit and one for exports, so reads and writes don't fight.
- The exports come to about 80 GB (table in part 3). Keep a copy of them on a second drive at the end.
- **On a Mac:** keep it plugged in and awake during long exports (`caffeinate -dis`). See [desktop-setup.md](desktop-setup.md#macos-on-apple-silicon-m1-and-later-with-an-external-ssd).

### Which plan

- Start with Adobe's **7-day free trial** to run 0-check.
- Then the **monthly, no-commitment** plan. "Annual, billed monthly" charges a fee to cancel early. Check the terms when you subscribe.

## 2. Day 1: set up and check

1. **Versions.** Help → System Info: write down the Lightroom Classic version and Camera Raw version. In Develop, Settings → Process Version: write down the current one.
2. **A new catalogue** for the measurements only: File → New Catalog, on the internal drive.
3. **Preferences** (Lightroom Classic → Settings on a Mac, Edit → Preferences on Windows):
   - Presets: Raw Defaults = Adobe Default; no auto tone.
   - Performance: Use Graphics Processor = Auto (write down what it says).
4. **Catalog Settings → Metadata:** turn **off** "Automatically write changes into XMP", so Lightroom never rewrites the kit's sidecars.
5. **Import settings,** used for every folder: Add (not Copy), Build Previews = Minimal, no smart previews, Develop Settings = None, Metadata = None, no keywords.
6. **Three export presets.** In File → Export, set these, then Add (bottom left) to save each by name:

   | Preset | Format | Size | Used for |
   |---|---|---|---|
   | `amb full TIFF16` | TIFF, ZIP compression, ProPhoto RGB, 16 bits | Not resized | 0-check, 1a, 1b, 3, own photos |
   | `amb 1024 TIFF16` | the same | Long edge 1024 px | 2-real |
   | `amb full JPEG` | JPEG, quality 95, sRGB | Not resized | 4-lens |

   In all three: Rename To = Filename (the names must match `manifest.csv`), Output Sharpening off, Metadata = All Metadata with Remove Person Info and Remove Location Info unticked (Lightroom ticks both by default), no watermark, After Export = Do nothing, export to a folder named after the session (for example `lr-out/0-check`).
7. **Run 0-check.** Import `0-check`, select all (Ctrl/⌘+A), Export with `amb full TIFF16`.
8. **Check it.** In Develop, open `2414__Exposure2012_p1.ARW`: Exposure should read +1.00. Open `ramp__Contrast2012_m100.dng`: Contrast should read −100. If they read 0, the sidecars weren't read: stop and ask.
9. **Add the plug-in:** File → Plug-in Manager → Add, and choose `tools/lightroom-kit/ambrotype-kit.lrplugin` from the repo. Its commands are under File → Plug-in Extras.
10. **Run 0-check with the plug-in too:** File → Plug-in Extras → Run a kit session…, choose the `0-check` folder, and change Into to `lr-out/0-check-plugin`. It shows the files it will make; Run.
11. Tell Claude where `lr-out` is. We compare the two 0-check runs with each other and with `amb render`, and confirm the kit and the plug-in work before you subscribe.

### Day 1 as run (2026-12-02, Windows 11)

- Lightroom Classic 16.0.1 (build 202611171809), Camera Raw 19.0.1 (2795); a new photo gets process version 15.4. Graphics processor: Auto, "limited acceleration" (Radeon RX 570).
- The first 0-check read 0 for every swept setting: the kit's files named no process version, so Lightroom took them as a process 2003 edit (a raw's 2012 settings dropped, a DNG left on process 5.0). The kit now writes `ProcessVersion` 15.4 (`amb-testkit`'s `baseline()`); a newer Lightroom may give new photos a newer one: check step 8 again.
- After that, every one of 0-check's 132 steps held the value asked (read from the catalogue), and the by-hand and plug-in exports were identical, pixel for pixel at a 256 px comparison.
- 1a's plug-in log showed 108 steps "settings differ": Lightroom has no `ColorGradeShadowHue`/`Sat` or `ColorGradeHighlightHue`/`Sat`; it keeps those wheels' hue and saturation in the `SplitToning*` settings, and takes a file with split toning but no Color Grading setting as old split toning (Blending 100). The kit now sweeps the `SplitToning*` names and writes `ColorGradeBlending` 50 in every file; the 120 steps were made again. Ambrotype itself now reads and writes Lightroom's names too, and Lightroom's Blending rule.
- The batches ran with the plug-in the same night: 1a, 1b, 2-real, 3-real-detail, 4-lens and 6-interaction, 9,100 exports in all with 0-check, every manifest row exported and every step logged "ok" (75 GB in the owner's `lr-out`). 2-real took about 1¾ hours.
- Lightroom found a lens profile for four of the ten raws: 2414 (Sony FE 16-35mm F2.8 GM), 3151 (Sony E 18-135mm), 4662 (Canon RF 70-200mm F2.8 L) and 983 (Sigma 24-70mm F2.8 EX DG HSM); none named for 1516, 1993, 2469, 2783, 3581 and 4650.
- `amb render` read a DNG's own edit only from a sidecar, so the synthetic DNGs rendered without their settings; it now reads the edit inside a DNG, as Lightroom does.

## 3. The batches

For each folder, either:
- **With the plug-in** (once 0-check showed it matches): File → Plug-in Extras → Run a kit session…, choose the folder, Run. It picks the export preset for the folder and exports into `lr-out/<folder>` beside the kit. It adds only one photo per raw to the catalogue, so 2-real needs ten photos, not 6,150. If it stops, run it again: it skips what's exported.
- **By hand:** Import it, select all, Export with its preset into `lr-out/<folder>`. One folder at a time; remove it from the catalogue (select all, Remove) before the next, so the catalogue stays small.

| Folder | Export preset | Exports | Export size | Note |
|---|---|---:|---:|---|
| `1a-synthetic` | `amb full TIFF16` | 1,845 | about 18 GB | Small pictures; quick |
| `1b-synthetic-detail` | `amb full TIFF16` | 83 | about 2 GB | |
| `2-real` | `amb 1024 TIFF16` | 6,150 | 15–25 GB | The longest batch: a few hours |
| `3-real-detail` | `amb full TIFF16` | 166 | about 25 GB | Full size, so sharpening and noise can be measured |
| `4-lens` | `amb full JPEG` | 470 | about 7 GB | Before exporting, note which raws Lightroom found a lens profile for (Lens Corrections → Profile) |
| `5-own` | `amb full TIFF16` | your shots | | At default settings, as a baseline |
| `6-interaction` | `amb 1024 TIFF16` | 252 | about 1 GB | Quick: about a quarter of an hour. Per raw, 5 pairs × 25 grid points + a baseline. Each pair is one slider against the other at −100, −50, 0, 50, 100 (Exposure at −2, −1, 0, 1, 2): Highlights × Whites, Shadows × Blacks, Contrast × Exposure, Vibrance × Saturation, Texture × Clarity |
| `7-profiles` | `amb 1024 TIFF16` | 194 | about 0.6 GB | With the plug-in only, after remembering the looks (part 4, item 4) |
| `8-transform` | `amb 1024 TIFF16` | 99 | about 0.2 GB | |
| `9-masks` | `amb full TIFF16` | 104 | about 50 MB | Synthetic DNGs only: they carry their masks, which the SDK can't set on a raw |

The grid points of `6-interaction` are named for both settings (`2414__Highlights2012_m100__Whites2012_p50`), and `manifest.csv` has the second in its `extra` column. A coupled control can't be fitted from single-slider sweeps; these show the coupling.

## 4. By hand

Save every sidecar asked for: select the photo, Metadata → Save Metadata to File, and keep the `.xmp`. Keep screenshots in `lr-out/ui/`.

1. **Every slider's range, default and step.** Select one of the ten raws, then File → Plug-in Extras → Read the Develop sliders… and save `lr-out/ui/sliders.csv`. It writes each Develop setting's lowest and highest value, default, and how far one step moves it, and puts each slider back. By hand only: what double-clicking a slider does. Adobe's documentation leaves most of these out.
2. **Auto.** On each of the ten raws, press Auto (Basic panel) and save the sidecar. That shows what Auto writes.
3. **Preset Amount.** Apply five to ten presets at Amount 0, 25, 50, 75, 100, 150 and 200; export each. It measures Adobe's undocumented Amount maths.
4. **Profiles:** the `7-profiles` session, with the plug-in. Lightroom takes a profile's look from a plug-in only whole, as it holds one itself, so first teach the plug-in each look the session uses: on any photos outside the kit, pick Adobe Color, Neutral, Landscape, Portrait, Vivid and Monochrome, Artistic 01, Modern 01, Vintage 01 and B&W 01 by hand (Develop → Basic → Profile, Browse… for the creative ones), one per photo, select those photos and run File → Plug-in Extras → Remember the selected photos' profiles. Then run the session. A look not remembered is logged "no profile" and skipped.
5. **Calibration.** On the chart raws: each primary's Hue and Saturation at −100, −50, +50 and +100, and Shadow Tint ([design/calibration.md](design/calibration.md)).
6. **Point Color.** One photo with two or three Point Color swatches; save the sidecar. It shows how `PointColors` is stored.
7. **Masks** ([design/masks.md](design/masks.md) open questions):
   - On a flat grey picture (a grey card or plain wall, evenly lit, from your camera): a linear and a radial gradient at a few known Feather values, to measure the falloff.
   - Luminance and colour range masks on the ramp and the hue grid.
   - Each local slider at +50 beside its global one.
   - A radial turned +30°, and a short brush stroke with part erased; save the sidecar.
8. **Red eye and pet eye** on your flash portraits; save the sidecar. It shows how `RedEyeInfo` is stored.
9. **Upright** on the building shot: each mode (Auto, Level, Vertical, Full), saving the sidecar each time. Then each Transform slider at −100, −50, +50 and +100 on the brick wall ([design/transform.md](design/transform.md)).
10. **HDR.** Merge your brackets with Photo Merge → HDR (Auto Tone off). Also merge them with `amb merge hdr` and import our DNG. Export both at default settings ([design/hdr-merge.md](design/hdr-merge.md)).
11. **Our `amb:` tags.** Import the raw with the negative's sidecar, change one slider, Metadata → Save Metadata to File, and check whether the `amb:` lines are still in the `.xmp`.
12. **Your presets.** Apply every preset you own to the ten raws and export with `amb 1024 TIFF16`. This becomes the end-to-end test of preset rendering. Dropped in this trial: the owner has no presets (2026-12-04).

### By hand as run (2026-12-03)

The tasks that need none of the owner's photos, done by Claude driving Lightroom. Notes and sidecars are in `lr-out/ui/` (`findings.md` has every number).

- **Process version.** Sidecars without `ProcessVersion`, imported: Lightroom dropped the 2012 settings only when the file also had a setting old processes had (`Sharpness`, `LuminanceSmoothing`); with only 2012 names, or with a version, it kept them. Our sidecars now name 15.4 when the edit names none.
- **1, ranges.** `sliders.csv`, 146 settings. They match the registry (Brightness −150..150, Sharpness 0..150) except Temperature (1500..50000) and the hues (0..360), both taken over on 2026-12-04; the Defringe hue limits it reports are the partner slider ∓ 10. Lightroom 16 also has the Glow settings and `ReshapeAmount` ([GAPS.md](GAPS.md) section 10).
- **2, Auto** on the ten raws (`auto/`): it sets Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance and Saturation, never white balance, Texture, Clarity or Dehaze.
- **3, preset Amount**, Lightroom's own Style: Vintage presets on 983 at 0 to 200 (`amount/`): each number scales from the setting's default, rounds half away from zero and is clamped; hues, Balance, Blending and Grain Size are not scaled; curves blend toward the straight line; the photo's own value is replaced. Ours does the same since 2026-12-04 (`amb_presets::amount`; [GAPS.md](GAPS.md) section 10).
- **6, Point Color** on 4662 (`pointcolor-4662.xmp`): 19 numbers per swatch, plus `ColorVariance`.
- **7, masks**, without the grey card (`work/2414-masks.xmp`): a radial's Top/Left/Bottom/Right are its box's corners after the turn and `Angle` turns clockwise (we read it wrong; fixed the same day); local Exposure is stored as the panel value / 4, as we have it; brush erasing is a stroke of value 0, as we read it; no `.acr` file; a colour range's clicks are `PointModels` lines ([design/masks.md](design/masks.md) open questions).
- **11, `amb:` tags** (`ambtags/`): after a change and Save Metadata to File, every `amb:` setting and `amblib:History` was still there.
- 5, calibration, needs no hand task: the 2-real and 1a batches already hold every primary's Hue and Saturation and Shadow Tint at the signed steps, on the ten raws (the three charts among them) and the synthetic charts.
- Left: the mask fall-offs and local strengths (grey card), and the tasks that need the owner's photos (8, 9, 10, 12). Profiles (4), the mask fall-offs and strengths (7) and the Transform sliders and Upright modes (9) were done the next day with kit sessions (below).

### Profiles as run (2026-12-04)

- **How a plug-in sets a profile** (a probe, `lr-out/ui/profiles/probe.txt`): Lightroom holds a profile as `CameraProfile` plus a `Look` table (name, UUID, Amount and the profile's parameters). Given a look by name, or name and UUID, it drops it; given the whole table as it holds one, it takes it. `Look = {}` removes the look; `CameraProfile` alone leaves the old look on top. So the kit's sidecars name the look (`<crs:Look>` with Name and Amount), and the plug-in takes the rest from looks remembered from Lightroom (`RememberLooks.lua`). Picking Adobe Monochrome or B&W 01 by hand turns black and white on, as the kit's sidecars ask.
- **`7-profiles`:** 194 exports (612 MB), every manifest row exported and logged "ok" (`lr-out/7-profiles`).
- **The batches render on Adobe Standard.** A raw whose sidecar names no `CameraProfile` is imported as Adobe Standard with no look (`Look = {}` in the catalogue), not Adobe Color (the raw default when there is no sidecar): five of the six `__baseline` exports here are identical, pixel for pixel, to the same raw's Adobe Standard export, and so is 2-real's 983 baseline. The sixth, the Nikon Z 6, gets its newest, "Adobe Standard v2", while the kit's step names "Adobe Standard" (v1). So all the batches (0-check to 6-interaction) are on Adobe Standard; the fitting must use that base.
- **Profile Amount** (Artistic 01, Modern 01, Vintage 01; mean difference from Adobe Standard, 0..1): Amount 0 is almost Adobe Standard (0.001), and the change grows about linearly with Amount up to 200 (Vintage 01 on 1516: 0.012, 0.022, 0.033, 0.043 at 50, 100, 150, 200; Modern 01 grows a little faster). Lightroom keeps it as the look's `Amount`, 1 = 100 %. Fitting it is part of `fit-preset-amount`.

### Transform and masks as run (2026-12-04)

Two more kit sessions, run with the plug-in (`make-kit.sh` writes them, from the `transform` and `masks` sweeps).

- **`8-transform`:** 99 exports, all "ok" (`lr-out/8-transform`). Every step differs from its baseline: the SDK sets these sliders and Upright, and Lightroom solves Upright on export.
- **Upright's numbers are 1 Auto, 2 Full, 3 Level, 4 Vertical** (5 Guided), not the 2 Level, 3 Vertical, 4 Full we had. On 4650, 2 squares every line and leaves white corners, 3 barely changes the photo (its horizon is level), and 1 and 4 straighten the verticals. ExifTool's table agrees. Ambrotype reads and writes Lightroom's numbers since 2026-12-04; an Upright mode set in Ambrotype before then now shows as another mode.
- **`9-masks`:** 104 exports, all "ok"; Lightroom kept every mask (the plug-in checks each one's name).
- **Linear fall-off:** the same shape at both widths. The share of the full effect at each tenth of the way from Zero to Full: 0.02, 0.08, 0.17, 0.29, 0.43, 0.59, 0.74, 0.87, 0.96. Ours is close (0.47 at the middle).
- **Radial fall-off** (r = 1 on the ellipse): Feather 0 is a hard edge at 1. With feather the soft edge reaches past the ellipse: Feather 25 is half at r = 0.88 and still 0.11 at 1.05; Feather 50 is half at 0.8; Feather 100 half at 0.53, 0.09 at 1.05. Ours ends exactly at 1 and is narrower (Feather 50 half at 0.74, 100 at 0.48).
- **Luminance range** 25–75 (full from 35 to 65): on the ramp, full from encoded 0.27 to 0.41, partial at 0.51, none from 0.60. So Lightroom's brightness scale is not ours: flat 18 % grey got 0.42 of the −1 EV there, while ours selects it fully.
- **Each local slider against its global step** (the local step's change measured along the global step's, on the ramp, chart and edges): Texture 1.00, Whites 0.97, Highlights 1.1, Clarity 1.17, Shadows 1.2, Exposure +1 EV 1.25–1.32, Dehaze 1.3, Sharpness 0.83, Noise 0.84, Contrast 0.65–0.70, Saturation 0.24 (on the chart), and Blacks 5 to 7 (far stronger locally). Temperature, Tint, Moire, Defringe and Color change the picture but have no global step in the kit to compare with.
- Not measured: colour range masks (Lightroom's samples can't be written), how masks stack, and Upright's stored matrices (`UprightTransform_0..5`: the session's photos, back at their baseline, hold none, and a hand check was cut short).
- **Audit A21-2** on this catalogue opened in place: a photo rated in Ambrotype kept its rating after Lightroom rated another photo.
- Left: the tasks that need the owner's photos (8 red eye, 9 Upright on a building of theirs, 10 HDR, the `5-own` batch), copying `lr-out` to two drives, and the fitting.

### Second round as run (2026-12-05)

What the first batches left out, as kit sessions (`make-kit.sh`; `amb-testkit`'s `second.rs` and `masks.rs` `more()`), run with the plug-in. Each was compared with `amb render` of the same files: the change from the baseline in Lightroom against ours (gain 1 = the same size; the rest of ours, relative to Lightroom's change, says whether the shape matches). The scripts that compare stay outside the repo; only findings go in.

- **New sessions.** `10-tone-colour` (point curves, R/G/B curves, parametric splits, the B&W mixer, Point Color: 177), `11-detail-effects` (the sharpen and noise sub-sliders, vignette style and shape, grain size and frequency, Lightroom 16's Glow: 252), `12-crop-wb` (crop angles, the white balance presets on the ten raws: 159), `13-masks-spots` (two masks overlapping, a luminance range after Exposure, masks with distortion, Transform or a crop, local sliders at other strengths, heal and clone spots: 88), `14-upright` (Transform and Upright on a synthetic leaning facade whose answer is known: 33), `15-hand` (stand-ins for the hand tasks: red and pet eyes, an HDR bracket of three, the facade) and `16-own` (the owner's own photos, copied to `KIT/own` first: a building, flash portraits, baselines; each Upright mode and white balance preset). New synthetic targets: `noise`, `lights`, `keystone`, `eyes`, `hdr-under`/`-mid`/`-over` (`amb testimage`; the brackets carry their shutter time). The owner's photo albums hold no exposure brackets, so HDR is measured on the synthetic bracket only.
- **R/G/B point curves: Lightroom reads them only as a set of four.** A red curve alone, or with only the master curve, is dropped (probe `10b-probe`); with all four it is read. Lightroom writes all four. Our sidecars, presets and DNGs held only the curves that were changed, so a curve edited in Ambrotype on one channel was lost in Lightroom. Fixed the same day: `amb_presets::xmp_writer` writes the missing ones straight. With that (`10c-redo`), our R/G/B curves match Lightroom's (gain 1.00 to 1.04).
- **Point Color: Lightroom drops a swatch whose sampled colour can't be.** The kit's first swatches (a red of saturation 0.7 at luminance 0.5) were dropped; Lightroom's own two from 4662 were read, and so are swatches whose sampled red is at luminance 0.2, green at 0.4 and blue at 0.1 (probe: saturation 0.5 at 0.5 is dropped too; one swatch alone and hue 0 are fine). So the sampled luminance isn't HSL lightness: it looks like a brightness with a gamut check, which the Point Color build must match. Lightroom's effect is now rendered for nine swatches on the hue grid, the chart and the ramp (`10c-redo`); we don't render Point Color yet.
- **Point curves:** a lift, a fade and a brightening match (gain 0.94 to 1.03, shape close); an S curve is 1.1 to 1.2 times Lightroom's, and a six-point wave only 0.4 to 0.65 of it, with a different shape: Lightroom's curve through many points is not our natural cubic spline.
- **Parametric splits don't match.** With a region at 80, moving its split changes the picture far less in ours: the midtone split at 20 to 80 with Darks 80 makes 4 to 48 % of Lightroom's change, the shadow split at 10 and the highlight split at 90 about 6 to 24 %. Lightroom's Darks region reaches across the whole ramp (still +0.06 in the highlights, encoded) and it copes with a midtone split below the shadow split; ours barely moves.
- **B&W mixer:** the grey conversion and every band move the right way, at 0.8 to 1.0 of Lightroom's change on the hue grid and 0.9 to 1.3 on the chart, with a different shape (the rest 0.2 to 0.7): needs fitting, as GAPS says.
- **What the SDK shows:** `getDevelopSettings` names `UprightTransformCount` (6) but never the matrices, and holds no `Temperature` for the synthetic DNGs.
- **Driving Lightroom:** the Profile Browser's Close button ignores clicks from computer use, so the hand Upright check moved into the plug-in's log; the folder picker takes clicks only (no typed path).
- **Detail and effects (`11`):** our sharpening is far weaker than Lightroom's, our noise-reduction sub-sliders stronger, and our grain grows with Size where Lightroom's finest grain is the strongest; the numbers are in [GAPS.md](GAPS.md#7-detail-and-effects) §7. Lightroom 16's Glow is rendered for when we read it.
- **White balance presets (`12`, `16-own`):** Lightroom sets each named preset's Temperature and Tint (fixed numbers, found in the third round); ours render As Shot when the file holds only the name (GAPS). Seen on six of the kit's raws and seven of the owner's.
- **Masks and spots (`13`, probe `13s-spots`).** Local Highlights and Shadows rendered nothing in ours: the mask's tone curve left them out. Fixed the same day: they run the local operator through the mask, in the right direction, strength unfitted. Lightroom showed none of our spots: it needs `Seed` and the ellipse's `Alpha`, `CenterValue` and `PerimeterValue`, which we now write; with them (`13s-spots`) it draws our heal and clone spots. Lightroom moves masks with the distortion correction and Transform, and its luminance range sees Exposure differently; ours don't yet (GAPS).
- **Transform and Upright (`14-upright`),** measured from the facade's edges. Rotate's and Y's signs were the opposite of ours, X and Y ±100 move 0.75 of the frame (ours 0.5) and Aspect ±100 is a ratio of 1.2 (ours 2); all four fixed the same day. Lightroom's Vertical and Horizontal aren't linear, and our Upright Auto and Level fall short of Lightroom's ([design/transform.md](design/transform.md)).
- **Hand tasks on stand-ins (`15-hand`).** A red eye and a pet eye placed in Lightroom on the synthetic `eyes` target give the `RedEyeInfo` format ([design/spot-removal.md](design/spot-removal.md)). Spots placed there all came out content-aware, as the Heal and Clone buttons ignore computer use's clicks, so one heal and one clone spot are left for the owner: on `KIT/15-hand/eyes.dng` in Lightroom, then Ctrl+S. The Remove tool's first-use panel can switch on "Use generative AI", which sends the photo to Adobe: keep it off.
- **HDR (`15-hand`, probes `15h-merge`, `15h-wl`, `15h-cmp`).** Lightroom merged the synthetic bracket only with Auto Align off, and writes DNG 1.7 with JPEG XL, which we can't read. Our merged DNG lost everything above white in Lightroom: three forms of one merge (`15h-wl`) showed a raised `WhiteLevel` with `BaselineExposure` keeps it, so ours write that since the same day and our reader applies it. Rendered by Lightroom with the same settings (`15h-cmp`), Lightroom's merge holds the window about 1 stop lower against the room than the scene has; ours keeps the scene's range ([design/hdr-merge.md](design/hdr-merge.md)).
- **Synthetic steps take their settings from the DNG's own XMP:** the plug-in applies nothing to them, so a probe's setting goes in the file (as `15h-cmp`'s did); setting one by hand failed twice, as keys typed with no field focused fire Library shortcuts (Exposure came out 0 and −0.1).
- **Driving Lightroom, more:** its segmented buttons (Red Eye or Pet Eye, Heal, Clone) often ignore computer use's clicks (a slow press switched to Pet Eye once; Heal and Clone never); a red eye needs a drag of about 85 pixels; Shift+Q makes a luminance-range mask.
- Left: the owner's heal and clone spots, copying `lr-out` to two drives, and the fitting.

### Third round as run (2026-12-06)

Read from Lightroom's catalogue: a copy of `amb-measure.lrcat` with its `-wal` and `-shm` files, opened with sqlite, shows a change within seconds. Library's Quick Develop sets a white balance on many photos at once, and its menus take clicks.

- **White balance presets are fixed numbers,** the same on all ten kit raws: Daylight 5500 K and tint +10, Cloudy 6500 and +10, Shade 7500 and +10, Tungsten 2850 and 0, Fluorescent 3800 and +21, Flash 5500 and 0. So a preset name alone is a table lookup: `amb_presets::white_balance`, rendered since 2026-12-06 (what is left is in GAPS). Session `12-crop-wb` shows which wins when a photo holds both: the plug-in set each name on the ten raws; the four that already held their As Shot Temperature and Tint (`kit-log.csv`: GH5, E-M1 II, A7 III, 5D IV) kept them and rendered exactly As Shot, the other six rendered the light source. So the numbers win over the name, and ours does the same. Our renders of the six move as Lightroom's do, 1.1 to 1.5 times as far on the large moves (GAPS).
- **Lightroom's Auto white balance** on the ten kit raws, for fitting ours: 1516 5500 K and +4, 1993 3000 and +6, 2414 5700 and +9, 2469 7500 and +3, 2783 5400 and +30, 3151 7500 and +15, 3581 2850 and 0, 4650 7500 and +18, 4662 4550 and +1, 983 6350 and +7.
- **As Shot:** the catalogue holds Lightroom's As Shot Temperature and Tint. Against ours, four cameras are 220 to 460 K apart (GAPS has them); the GH5, Nikon Z 6 and our synthetic DNG agree.
- **Crop:** the kit's crops had taken (the SDK doesn't report `HasCrop`, which read as "didn't take"). The catalogue's cropped sizes and our renders against Lightroom's settle the angle's sign and the corners: ours match ([design/crop.md](design/crop.md)). Where a turned box leaves the photo, Lightroom pulls it inside; ours doesn't yet.
- **Upright's matrices** are in the catalogue for the owner's raws (the kit set their modes through the SDK): six 3×3 matrices, one per mode ([design/transform.md](design/transform.md)). Lightroom's Upright buttons ignore computer use's clicks, as its other segmented buttons do.
- **`17-probes`** (`KIT/17-probes`, made by a scratch script, run the same day; all 30 ok). The plug-in leaves each source at its baseline at the end, so the states in between were read from the catalogue's history steps (`Adobe_libraryImageDevelopHistoryStep`), and Lightroom stores As Shot and Upright only once it has shown or analysed a photo:
  - **As Shot:** 17 synthetic DNGs at known white points (1800 to 20000 K, 0.01 and 0.02 off the locus at 5000 and 2500 K; `wb-points.csv`) read the same in Lightroom and in `amb render`, within Lightroom's 50 K rounding (1794 against our 1797 at 1800 K; tint ±30 per 0.01, the same sign). So our Kelvin conversion is Lightroom's, and the cameras' As Shot gap is their matrices.
  - **Upright:** set through the SDK on a DNG, no matrices were stored; selecting and showing `14-upright`'s Upright photos stored them. Session `17b-upright` then showed Lightroom renders from the stored matrix ([design/transform.md](design/transform.md)).
  - **Medium and Strong Contrast:** setting `ToneCurveName2012` alone left the points straight and the render unchanged. The point sets themselves weren't read: the Tone Curve's mode buttons ignore clicks.
  - **`True` against `1`:** Lightroom read `LensProfileEnable` and `AutoLateralCA` as on from `1` and as off from `True`. It writes those two and `CropConstrainToWarp` as `1` and `0`, its other switches as `True` and `False`. Our writer wrote `True` for all; fixed the same day (`NUMBER_SWITCHES` in `crates/amb-presets/src/xmp_writer.rs`).
  - **Snapshots:** after Save Metadata, `amblib:Snapshots` was still in the sidecar, unchanged.
- **Last batch** (2026-12-06 and 07). Collected and saved, not yet compared with ours: notes in `lr-out/ui/last`, renders in `lr-out/18-last`, `lr-out/18h-colour`, `lr-out/18h-colour-base` and the five `lr-out/19…` folders.
  - **Process versions** (Settings → Process Version, read from the history steps): Version 1 is `5.0`, 2 `5.7`, 3 `6.7`, 4 `10.0`, 5 `11.0`, 6 (Current) `15.4`. A file that says 12.0, 13.0, 14.0 or 15.0 is held as 11.0, and one that says 16.0 as 15.4.
  - **Medium and Strong Contrast** (the owner chose them on `15-hand/eyes.dng`): Medium is the points 0,0 32,22 64,56 128,128 192,196 255,255; Strong is 0,0 32,16 64,50 128,128 192,202 255,255.
  - **Guided Upright** as stored (two guides drawn by the owner): `PerspectiveUpright` 5, `UprightFourSegmentsCount` 2, each `UprightFourSegments_N` one guide as `x1,y1,x2,y2` in fractions of the photo, the matrix in `UprightTransform_5`, and `UprightGuidedDependentDigest` ([design/transform.md](design/transform.md)).
  - **Heal and Clone spots by hand** (the owner's; `eyes-after-hand.xmp`): `SpotType` `heal` or `clone`, `SourceState` `sourceAutoComputed`, `Method` `gaussian`, `HealVersion` 2, `Opacity` 1, `Feather` 0, `Seed` 2; a click is a `Mask/Ellipse`, a stroke a `Mask/Paint` with `Radius`, `Flow`, `CenterWeight` and `Dabs`. Ours are written the same but for `HealVersion`, which we leave out ([design/spot-removal.md](design/spot-removal.md)).
  - **`18-last`** (70 synthetic DNGs from a scratch script, all ok): Rotate, Vertical and Horizontal at more values, pairs of Transform sliders, Upright with sliders, a crop with Transform, Constrain Crop (on as `1`, on as `True`, off), turned crop boxes that leave the photo, and each process version written in the file. What Lightroom held for each after reading it is in `18-last-catalogue.txt`. The Constrain Crop rows show no crop there, so only the renders can answer them.
  - **A turned crop box that leaves the photo** is rewritten when Lightroom reads it (2048×1365 target). The full frame became 0.034 to 0.966 on both axes at +3° (1981×1330), 0.082 to 0.918 at +10° (1909×967), 0.099 to 0.901 at +20° (1963×595), and 0.142 to 0.858 at −10° (1254×1339). At +10°: the box 0.1,0,0.9,1 became 0.103,0.004,0.897,0.996; 0,0.2,1,0.8 became 0.043,0.226,0.957,0.774; the quarter 0,0,0.5,0.5 moved to 0.049 to 0.549 across; 0.5,0.5,1,1 moved to 0.451 to 0.951 across; 0.4,0.1,0.9,0.6, which fits, stayed. The box 0.3 to 0.7 at 45° showed as not cropped.
  - **Colour range masks** (`18h-colour`: three copies of the colour chart, one click on its red patch, the mask's Exposure +1, which is stored as `LocalExposure2012` 0.25). Refine goes from 1 to 100 (0 is refused) and is stored as `ColorAmount` = (Refine − 1) / 99. At Refine 1 only that patch rose (1.03 stops; every other patch 0.00). At 50 like colours rose in part: light red 0.78, magenta 0.48, dark skin 0.29, orange 0.20. At 100 nearly all rose, the grey frame by 0.4 stops. The sample was stored as `0.458602 0.970421 0.604534 0.417925 0.621318 0` for a patch of linear ProPhoto 0.242, 0.071, 0.046. The per-patch table and the masks as stored are in `18h-colour-masks.txt`.
  - **Settings Lightroom 16 writes that our registry doesn't name** (its sidecars against `tags.json`): `CurveRefineSaturation` (the point curve's Refine Saturation, 0 to 100, default 100), `ReshapeAmount` and its own `Glow` (both rendered in `11-detail-effects`), the bookkeeping `AutoToneDigest`, `AutoToneDigestNoSat` and `LensProfileIsEmbedded`, and inside a mask `LocalCurveRefineSaturation`, `LocalGlow`, the twelve `LocalColorGrade…` settings and `RangeMaskMapInfo`.
  - **Five probe sessions** (2026-12-07: `19-refine`, `19b-grade`, `19c-order`, `19d-local`, `19e-local`; 139 steps from scratch scripts, all ok). What Lightroom held for each, and a first look at each render, are in `19-refine.txt` and `19cde-probes.txt`. The masks are one gradient that covers the frame.
    - **Refine Saturation** at 100, 50 and 0 under an S curve and a brightening curve, on the chart and the hue grid. At 100 the S curve raises the chart's mean saturation from 0.37 to 0.42; at 0 it stays near 0.375.
    - **A mask's own curve:** Lightroom reads `MainCurve` as we do, a list of `x, y` points from 0 to 255, and through a full mask renders it as the same global curve, pixel for pixel. Points written 0 to 1 are dropped. A `RedCurve` alone is kept (the global R, G and B curves are only read as a set of four). `LocalCurveRefineSaturation` acts as the global one.
    - **Colour grading in a mask** is held in whole numbers: hue in degrees, Sat 0 to 100, Lum −100 to 100, Blending 0 to 100 (default 50), Balance −100 to 100. A fraction is rounded (0.5 became 0). Rendered: each range's hue at Sat 50, the midtones at 100, each Lum at 50, and a split tone at three Blending and three Balance values.
    - **Hue, Grain and Glow in a mask are fractions** (`LocalHue`, `LocalGrain`, `LocalGlow`): whole numbers were dropped. `LocalHue` runs from −1 to 1 for −180° to 180° (−1 and 1 render the same). Rendered: Hue at six values, Grain and Glow at 0.25, 0.5 and 1. `LocalPointColors` takes a swatch written as the global `PointColors` are, and renders it.
    - **Grain:** the global grain repeats exactly. Two copies of one DNG, and the render of the same bytes made two days earlier, are the same pixel for pixel, and no `GrainSeed` is stored. Grain in a mask doesn't repeat: each photo gets its own `GrainSeed` when it is read, and two copies of one file differ (at the same strength).
    - **HDR editing** switched on in the file (`HDREditMode` 1) is read, with `HDRMaxValue` 2.3. The 16-bit export changes (darker: the ramp's mean 0.34 became 0.25); `SDRBrightness` 50 changes it again, `SDRBlend` 100 doesn't.
    - **Exposure under a profile's look** (the raw 983, full size): Exposure ±1 and ±2 alone and under Vintage 01, ±1 under Modern 01, for the order question in [design/camera-profiles.md](design/camera-profiles.md). Rendered, not analysed.
  - **Lens Blur** switched on by hand on a synthetic ramp, for its format (`lensblur-by-hand.xmp`): a `LensBlur` block (`Active`, `BlurAmount` 50, `BokehShape`, `HighlightsBoost`, `CatEyeAmount`, `FocalRange` as four numbers and more) and a `DepthMapInfo` block of digests.
  - **Double-click:** on a slider's name or on its knob it puts that slider back to its default (Temp and Tint go back to the As Shot numbers, and the menu goes on saying Custom). On a group's name (Tone) it puts the whole group back, as one history step named Reset Settings.
  - Computer use: a mask in the Masks panel and a mask's number field each need a second click before they take, and so may a panel's header; Shift+J makes a colour range mask; never press Ctrl+A unless a field shows as being edited; the HDR button ignores clicks, as the other segmented buttons do.
- Left: the fitting, which includes comparing this last batch with ours. Lightroom was closed on 2026-12-07 and its catalogue copied (Finish as run, below).
- A slip on the way: keys typed when the folder filter hadn't taken focus selected every photo and rated them (Ctrl+A, 1, 5); Edit → Undo, step by step, put the ratings back. Click into a field and check it has focus before typing.

## 5. Finish

1. Re-run anything that failed.
2. Check each `lr-out/<folder>` has as many files as its `manifest.csv` has rows.
3. Copy `lr-out` to two drives.
4. Cancel the subscription.

The fitting (matching our sliders to these renders) runs afterwards on your computer, offline, from `lr-out` and the manifests. Only fitted numbers go into the repo.

### Finish as run (2026-12-07): what is kept, and what it is for

Everything that needs the Lightroom program is collected, and Lightroom was closed for the last time. The check of step 2 passed: 10,765 manifest rows in 32 sessions, each with its export (`lr-out/ui/scripts/finish_check.py`). None of what follows is in the repo: Adobe's renders stay private ([legal.md](legal.md)).

| Kept | Where | Why |
|---|---|---|
| Lightroom's renders, a folder per kit session, each with the plug-in's `kit-log.csv` | `D:\lr-out` (84 GB), and a second copy in `E:\lr-out-copy` | The fitting compares ours with these |
| The kit: every session's files and its `manifest.csv` (which says what each render is), the ten raws, and copies of the owner's photos (`own`) | `E:\lr-kit` (33 GB) | Our side of each comparison is rendered from these |
| Notes, the sidecars Lightroom wrote, the slider table | `lr-out/ui` (`findings.md`, `sliders.csv`, `auto/`, `amount/`, `profiles/`, `last/`) | Every number in this plan comes from them |
| The scratch scripts that built the probe sessions and compared renders | `lr-out/ui/scripts` (`README.txt`) | The fitting can start from them |
| Lightroom's catalogue, closed (3,304 photos, 22,394 history steps) | `lr-out/catalogue/amb-measure.lrcat` | What Lightroom held for each photo: history steps, Upright's matrices, As Shot. Also a real Lightroom 16 catalogue to try `.lrcat` import on (`lrcat-real-catalogues`) |

The folders in `lr-out` that end in `-amb` are our own renders of the same sessions: `amb render` makes them again. Not needed any more: Lightroom itself, the catalogue in `Pictures\Lightroom` with its previews, and the Camera Raw cache.

What each session is for:

| Sessions | Hold | Roadmap item |
|---|---|---|
| `0-check`, `1a-synthetic`, `1b-synthetic-detail`, `2-real`, `3-real-detail`, `6-interaction` | Every global slider's sweep, and pairs of sliders | `fit-model-constants` |
| `4-lens` | Lens corrections | `fit-model-constants` (lens) |
| `7-profiles`, `19c-order` | Adobe's profiles and looks at several Amounts; Exposure under a look | `base-look`, `fit-preset-amount` |
| `8-transform`, `14-upright`, `17b-upright`, `18-last`, `16-own`, the crops of `12-crop-wb` | Transform, Upright, crop | `fit-transform-crop` |
| `9-masks`, `13-masks-spots`, `13s-spots`, `18h-colour`, `19b-grade`, `19d-local`, `19e-local` | Masks: fall-offs, each local setting, range masks, grading, curves, Hue, Grain and Glow in a mask; heal and clone spots | `fit-model-constants` (masks), `lr16-settings` |
| `10-tone-colour`, `10b-probe`, `10c-redo`, `19-refine` | Point and parametric curves, Refine Saturation, the B&W mixer, Point Color | `fit-model-constants` (tone), `point-color`, `lr16-settings` |
| `11-detail-effects` | Sharpening, noise reduction, grain, vignette, Lightroom's Glow, `ReshapeAmount` | `fit-model-constants`, `glow-styles`, `lr16-settings` |
| `12-crop-wb`, `17-probes` | White balance presets, As Shot | [GAPS §4](GAPS.md#4-raw-decoding-and-colour) |
| `15-hand`, `15h-merge`, `15h-wl`, `15h-cmp` | Red and pet eye, heal and clone by hand, HDR merge | `red-eye`; [design/hdr-merge.md](design/hdr-merge.md) |
| `ui/auto`, `ui/amount` | What Auto writes; preset Amount | `fit-auto`; `fit-preset-amount` |

Not collected, and out of reach without Lightroom:

- Our panorama merge's DNG was never opened in Lightroom (no overlapping raws were at hand). Adobe's free DNG Converter can still say whether it reads.
- What Lightroom itself writes when HDR editing is switched on with its button (the button ignored clicks; a file that says `HDREditMode` 1 was read).
- Lightroom's AI masks for people parts and depth ranges: none was made in this trial.
- Presets of the owner's (they have none), and brackets from a camera for HDR (the albums hold none).

## 6. Fitting

The trial's renders against ours, on the owner's computer, from `D:\lr-out` and `E:\lr-kit`. Nothing of them goes in the repo; only fitted numbers do. One item of ROADMAP §5 at a time: measure, change the constants, render again and compare, a test that holds the fit, the docs, a commit; each item's result goes under Results below.

**How it is measured** (scripts in `lr-out/ui/scripts/fit`, with a `README.txt`):
- `render.sh SESSION OUTDIR [GREP] [options]` renders a session's rows with `amb render` as the plug-in exported them (TIFF, 16 bit, ProPhoto; `--long-edge 1024` where Lightroom's were 1024 px). Our renders go in `lr-out/<session>-amb`; a session whose `-amb` folder is older than 2026-12-06's fixes is rendered again into `<session>-amb-1209`.
- `fitcmp.py SESSION OUT.csv` gives each row's visible error in ΔE00 (at most 512 px on the long edge; `--full` for detail): `de` all of it (Lightroom's render against ours), `sl` the part the setting adds (Lightroom's baseline plus our change from our baseline, against Lightroom's render), `lr` the size of Lightroom's own step, `gain` how much of Lightroom's change ours makes (1 = the same). `fitsum.py` sums a CSV up per setting. Results: `lr-out/ui/fit/*.csv`.
- `geo18.py LR AMB` gives how far a geometric render lands from Lightroom's, in Lightroom's pixels (median of 96 px patches, found by phase correlation).
- The yardstick is the target ROADMAP `owner-decisions` proposes: median ΔE00 under 2, p95 under 5. A ΔE00 of 1 is about the smallest difference one sees side by side.
- Build: `amb.exe` from `main` at `f1ebac54`, 2026-12-09, built with the CRT workaround (Build Tools still lack `lib` and `include`).

**Found on the way** (2026-12-09):
- **`2-real`: from the Vibrance steps on, every step is at 5500 K and Tint +150.** The white balance group (Temperature, then Tint, the last step Tint +150 at 5500 K) comes before Vibrance in each raw's rows, and the plug-in could not put As Shot back afterwards (the baseline names no Temperature to restore). So in Lightroom's renders, 532 of each raw's 615 steps (Vibrance, Saturation, Texture, Clarity, Dehaze, the parametric curve, HSL, Color Grading, calibration, vignette, grain) carry that cast: on all ten raws, `GrainAmount` 5 is the `Tint_p150` render to ΔE 0.0, and 13 to 26 from the baseline. The log says "ok", as the plug-in only checks the step's own setting. They are still usable: compare those steps with `SOURCE__Tint_p150` as their baseline, and render ours with `Temperature=5500` and `Tint=+150` added. The tone steps before (Exposure to Blacks) and the white balance steps are clean. Not affected: the synthetic sessions (the plug-in applies nothing to them) and the sessions with no white balance step. In `12-crop-wb` the crop steps come after the white balance presets, so they carry the last preset's colour (geometry is unaffected).
- **Lightroom wrote its settings back into the kit's synthetic DNGs** (`E:\lr-kit`; the files are dated by the sessions' runs). So `amb render` of a kit DNG reads what Lightroom held, not what the kit wrote: a turned crop box that leaves the photo is already Lightroom's pulled-in box, and a value Lightroom dropped (a whole-number `LocalGlow`) is gone. Comparing those sessions tests how we render Lightroom's settings; the kit's own values are in each `manifest.csv`'s `extra` column, for checking how we handle them (render with a sidecar that holds them).
- `15-hand` has no Lightroom render with the red eye fixed (it was exported before the eyes were placed), so `red-eye` can be built to the format, not fitted.
- **Our base render of a raw is darker than Lightroom's Adobe Standard** (the ten `2-real` baselines): at the median, Lightroom's is 0.7 to 1.0 stop brighter on seven cameras, 2.0 stops on the Olympus E-M1 II, and the same (−0.1) on the Pentax K-1. That looks like a baseline exposure per camera, which we don't apply (the Olympus gap may be our decoding as well: to check). On our own synthetic DNGs (no baseline exposure) the opposite: our placeholder curve is too bright in the midtones (scene 0.18 to 0.35: +0.10 to +0.12 encoded) and too dark in the shadows (−0.03).
- **The Panasonic GH5's raw renders 4:3 here and 3:2 in Lightroom** (1516: 1024×768 against 1024×683): Lightroom applies the crop the raw itself carries; we don't.
- **Transform X and Y on a 3:2 raw (fixed 2026-12-11, Results item 3):** on the 4:3 targets (`edges`, the facade) our X and Y land within 0.7 px of Lightroom's; on the Canon 90D's 3:2 raw (4650, `8-transform`) ±50 is 21 to 31 px off and ±100 42 to 63 px (of 1024), in proportion: the offset's scale depends on the frame's shape in Lightroom, not in ours.
- **Upright Vertical from Lightroom's stored matrix is 12.5 px off** (`18-last`, `PerspectiveUpright` 4 with `UprightTransform_4` in the file), where Auto from its matrix matched within 0.05 px (`17b-upright`, again today 0.06 px). Which matrix, or what Lightroom adds for mode 4, is to find.
- **Our Auto is not Lightroom's in kind** (`amb auto --tone --wb` on the ten kit raws against `ui/auto`): Lightroom's Auto always pulls Highlights down (−52 to −74) and Shadows up (+33 to +54), sets Contrast +5 to +7 and Vibrance +12 to +15; ours sets Highlights +4 to +29, Shadows mostly down, Contrast −44 to +27 and Vibrance 0. Mean gap: Highlights 72, Shadows 54, Contrast 18, Vibrance 14, Whites 11, Blacks 11, Exposure 0.36, Temperature 1,322 K (Lightroom's Auto white balance: Third round as run).
- On our synthetic DNGs our Temperature and Tint move far less than Lightroom's (gain 0.34 and 0.15, `1a-synthetic`); on the real raws 0.77 and 0.76 (`2-real`).
- **Lens profiles (`4-lens`):** Lightroom used its own profiles, ours lensfun's (no `.lcp` here); lensfun has the Sony, Canon EF-S and RF lenses, not the 5D Mark IV's "24-70mm". On the Sony a6400 (3151) our render doesn't change with `LensProfileDistortionScale` or `LensProfileVignettingScale` at all (gain 0, cause to find); on the Canons the gain is 0.1–0.9. With the profile's scale set, Lightroom's render of 2414 and 983 has another size than ours (983: 505×336 against 480×320 at 512 px), so those rows weren't compared.
- `geo18.py` measures up to about 40 px at 1024 (its 96 px patches): Manual Distortion ±100 on the real raws lands past that and gives no patches, so its offset there is "over 40 px".
- **Whites and Blacks (2026-12-11, `wbfit.py`, `wbtable.py`):** Lightroom's Blacks is the same on every raw (−100 sends encoded luminance 0.2 to black, +100 lifts black to about 0.1); its Whites−100 too (the top comes down about 0.1). Its Whites+ adapts to the photo: +100 sends the photo's own highlights to white, at encoded 0.5 to 0.85 (0.62 on the ramp). Ours was a weak y⁴ push (Whites +100 moved 0.62 by 0.03, Lightroom's by 0.35). Ours now uses the median response of the ten raws as a table (Results, item 2).
- **Auto (2026-12-11):** Lightroom's Auto makes four moves on every photo (median Contrast +6, Highlights −60, Shadows +40, Vibrance +15) and sets Exposure, Whites and Blacks per photo. With those moves fixed, the targets refitted (black L* 3 at 0.4 of the way, middle 50 at 0.75, white 88 at 0.75, both ways) and Whites and Blacks costlier in the search, the mean gap to its ten Auto results is Exposure 0.23, Contrast 0.8, Highlights 5.8, Shadows 6.1, Whites 7.5, Blacks 9.8, Vibrance 0.9 (before: 0.36, 18, 72, 54, 11, 11, 14).
- Grain can't be fitted pixel by pixel: ours and Lightroom's are different noise, so the gain is 0 even when the look matches. Fit its strength and grain size from statistics (the standard deviation and the spectrum of the change), not ΔE.
- **`ReshapeAmount` is geometry, not a look** (2026-12-12): 50 and 100 bend the whole frame into a barrel with white corners (`11-detail-effects`, the `flat` and `edges` targets); it belongs with Transform (item 10).

### Where we stand (2026-12-09)

What each item needs, and how far off ours is today. ΔE00 is "median / p95"; "adds" is the error the setting itself adds (`sl`), "base" the error before any setting. Pixels are Lightroom's, at 1024 px on the long edge unless said.

| Item | Sessions | Script | What to measure | Ours now |
|---|---|---|---|---|
| `base-look` | `2-real` and `7-profiles` baselines, `1a` baselines, `0-check` | `fitcmp.py`; a curve from the ramp (scene-linear from `amb render --look linear`) | A base tone curve (synthetic ramp and chart's greys), a baseline exposure per camera (the ten raws), then each camera's colour (Adobe Standard, the Camera Matching profiles) | Base 7–12 / 11–29 on nine raws (Pentax 1.5 / 2.2); synthetic ramp 2.2 / 9.2, chart 6.5 / 9.8, flat grey 9.3. Camera Matching profiles add 1.9–3.4 / 4–8 (not rendered) |
| `fit-auto` | `ui/auto` (ten raws) | `amb auto --json` against the sidecars | Auto's targets for each slider | Highlights and Shadows the wrong way; mean gap 72 and 54 slider units (above) |
| `fit-model-constants`, tone | `2-real` (tone steps, before its white balance group), `1a`, `0-check`, `6-interaction`, `10-tone-colour` | `fitcmp.py` | Exposure's roll-off, Contrast, Highlights, Shadows, Whites, Blacks, point curve, parametric regions | On four raws: Exposure ±2 adds 10.8 / 16 (gain 0.83), Blacks 9.0 / 13 (0.19), Whites 8.3 / 9.5 (0.35), Contrast 4.9 / 8.1 (0.62), Shadows 2.3 / 6.3, Highlights 1.3 / 5.7. Point curves 2–3.3 / 5.5–7.6, parametric Darks 6 / 10 (0.28). Real raws (`2-real`, at `Tint_p150`): parametric Lights 13.8 / 16.5 (0.29), Darks 11.3 / 16.7 (0.30), Highlights 2.3 / 10.7, Shadows 1.0 / 6.4. Pairs of tone settings (`6-interaction`, 40 steps): 3.5 / 8.1 (gain 0.47) |
| `fit-model-constants`, colour | `2-real` (with its stuck white balance), `1a` | `fitcmp.py`, `render-2real-wb.sh` | Temperature and Tint, Vibrance, Saturation, HSL bands, Color Grading, calibration | On `1a`: Color Grading midtone Sat adds 3.8 / 15.6 (gain 0.09), split toning 2–4.5 / 8–11, Global Hue 4.1 / 10.8, HSL up to 7 p95, Temperature 4.5 / 11. On four raws: Temperature 4.5 / 7 (0.77), Tint 3.1 / 4.4 (0.76). On three raws' colour steps (`2-real`, ours rendered with its stuck white balance, against `Tint_p150`): Vibrance adds 11.2 / 14.3 (gain 0.32), Saturation 12.0 / 18.2 (0.84), Color Grading hues 6.4–7.2 / 10–12 and Sat 4.7–5.1 / 6.7–7.7 (0.17–0.46), split toning 2.6–4.7 / 7.5–8.9, HSL Purple 6.3–8.2 / 15–34, other HSL bands under 2.2 / 8 (Lightroom's own change is near 0 there), calibration 2.3–4.8 / 4.5–6.5 |
| `fit-model-constants`, presence and effects | `1a`, `1b`, `2-real`, `3-real-detail`, `11-detail-effects` | `fitcmp.py --full` | Texture, Clarity, Dehaze, vignette, grain | `1b`: Dehaze adds 4.1 / 21 (gain 0.56), vignette 1.1 / 11, Clarity 0.6 / 5.8 (0.18), Texture 0.2 / 1.1 (0.30); `1a`: Dehaze 4.9 / 18.9, vignette 1.8 / 12.8. Real raws (`2-real`): Dehaze 10.3 / 17.6 (0.50), vignette 8.7 / 38 (0.64), Clarity 2.5 / 7.8 (0.25), Texture 0.6 / 2.0; at full size (`3-real-detail`) Dehaze 8.5 / 18.9 (0.47), vignette 5.0 / 46 (0.21), Texture 0.8 / 2.7 (0.39). `11`: vignette Style 2.7 / 20, Roundness 3.9 / 12, Midpoint 1.5 / 13, Feather 0.6 / 9 (gain about 1); grain Size and Frequency 5–6 / 14–18 and Amount 0.7 / 2.0 at gain 0, as grain is noise: it is fitted by its statistics, not pixel by pixel |
| `fit-model-constants`, detail | `1b`, `3-real-detail`, `11-detail-effects` | `fitcmp.py --full` | Sharpening (Amount, Radius, Detail, Masking), noise reduction | `1b`: Sharpness 0 / 5.2 at full size (gain 0.17). `11` at full size: sharpening Amount, Radius, Detail and Masking add 0 / 0–2 (gain 0.17–0.25: ours does a quarter of Lightroom's, which is small on the kit's targets); noise reduction 0.06 / 0.2–0.6. Real raws at full size (`3-real-detail`): Sharpness adds 0.6 / 2.5 (gain 0.09), Luminance and Color noise reduction 0.2–0.8 / 0.6–2.2 (0.54–0.75) |
| `fit-model-constants`, masks | `9-masks`, `13-masks-spots`, `13s-spots`, `18h-colour` | `fitcmp.py`, `cc18.py` | Fall-offs, each local setting's strength, the luminance range's scale, colour range samples | Local Blacks adds 7–8 / 9.5 (gain 0.04–0.09), local Temp 5.5–8.9 / 12 (0.4–0.5), local Color 5.5–7 / 9 (1.8–2.1), local Exposure 1.4–7 / 7–12 (0.6–0.7), luminance range on flat grey 22; fall-offs up to 15 p95. Colour range: ours selects nothing, Lightroom's change 0–3 / 12–15. `13-masks-spots`: the masks add 2.1 / 9.7 (gain 0.75); spots and `13s-spots` match (0 / 0) |
| `fit-model-constants`, lens | `4-lens`, `18-last` | `geo18.py`, `fitcmp.py --srgb` | Manual distortion, vignetting, profile amounts, defringe | Manual distortion ±100 lands 51 px off (of 2048, facade); on five raws (`4-lens`) ±50 lands 23–43 px off (of 1024) and adds 8.6 / 38 (gain 0.39); ±100 is past what the patches measure. Profile distortion scale adds 1.9 / 6.6 (gain 0.11), profile vignetting scale 1.7 / 6.8 (0.53); manual vignetting 0.3 / 2.1 (0.97) and defringe (under 0.6 p95) match |
| `fit-transform-crop` | `8-transform`, `14-upright`, `17b-upright`, `18-last`, `16-own`, `12-crop-wb` | `geo18.py` | The tilt's curve, X and Y by frame shape, Upright Auto and Level, mode 4 from its matrix, the crop rule | Vertical and Horizontal ±10: 3–5 px (of 2048), ±25: 8–13, ±75: 31–39; X and Y on 3:2 up to 63 px (of 1024); Upright Vertical from the matrix 12.5 px; Upright from lines on the owner's photos 4–5 px median, up to 74. Rotate, Scale, Aspect and turned crops match (under 1 px) |
| `lr16-settings` | `19-refine`, `19b-grade`, `19d-local`, `19e-local`, `19c-order`, `11-detail-effects` | `fitcmp.py` | Name, keep, then render each | Not rendered, so the error is Lightroom's whole effect: `LocalHue` ±1 adds 33 / 72 (0.1: 5 / 18), mask colour grading up to 15 / 32, `LocalGrain` 1: 3.3 / 9, `LocalGlow` 1: 2.5 / 26, `CurveRefineSaturation` 0: 2.6 / 5; HDR edit mode 4.6 / 19 (base) |
| `point-color` | `10c-redo`, `19d-local`, `10-tone-colour` (B&W) | `fitcmp.py` | Point Color's fall-offs; each B&W band | Point Color: done (Results, 11). B&W mix: done (Results, 11b) |
| `glow-styles` | `11-detail-effects` (glow), `19c-order` | `fitcmp.py --full` | Lightroom's Glow names onto ours, then the look | Ours renders none of Lightroom's `Glow` (gain 0): it adds 3.3 / 15 (`11`, 92 steps) |
| `fit-preset-amount` | `7-profiles`, `19c-order`, `ui/amount` | `fitcmp.py` | Profile Amount (needs our looks first) | Looks aren't rendered: Adobe Color adds 1.1 / 2, Landscape 2.4 / 5, Monochrome 3.2 / 10; creative looks at 100: Artistic 9.5 / 16, Modern 6 / 8, B&W 5.5 / 13, Vintage 2.2 / 4.3, growing about linearly with Amount. Exposure under a look: gain 0.5–0.8 |
| `red-eye` | `15-hand` | none | Build to the format | Done 2026-12-13; the look is ours, no Lightroom render to fit to ([design/red-eye.md](design/red-eye.md)) |

### Order

Done so far: 1 to 13 (Results below; what Lightroom does, by setting, is in [lightroom-findings.md](lightroom-findings.md)). The largest visible error for the effort first. The base look comes first because every other comparison stands on it: most tone and mask errors above are inflated by it, and they are measured again after it.

1. **`base-look`, part 1: a base tone curve and a baseline exposure per camera** (S–M). Every photo; base 7–12 now. A curve fitted to the synthetic ramp, an exposure per camera as a data table; and the GH5's own crop. Then everything below is measured again.
2. **`fit-auto`** (S). Auto's targets are a few constants; ours goes the wrong way on Highlights and Shadows.
3. **`fit-transform-crop` and lens, the quick parts** (S): X and Y by frame shape, Manual Distortion's strength.
4. **Tone sliders** (`fit-model-constants` tone, M): Blacks, Whites, Contrast, Exposure's roll-off, then the parametric regions and point-curve interpolation.
5. **Masks** (M): local Blacks, Temp, Color and Exposure strengths, the luminance range's scale, the fall-offs.
6. **Colour sliders** (M–L): Temperature and Tint, Vibrance, Saturation, Color Grading, HSL, calibration, from `2-real` with its white balance.
7. **Presence and effects** (M): Dehaze, vignette, Clarity, Texture, grain.
8. **`lr16-settings`** (M): name, keep and render mask colour grading, `LocalHue`, Refine Saturation, `LocalGrain`, `LocalGlow`.
9. **`glow-styles`** (M): read Lightroom's Glow onto ours, fit the look.
10. **`fit-transform-crop`, the rest** (M): the tilt's curve, Upright mode 4 from its matrix, Upright Auto and Level from lines, the crop rule.
11. **`point-color` and the B&W mixer** (M).
12. **Detail** (M): sharpening, noise reduction (seen at 100 % only).
13. **`base-look`, part 2, and `fit-preset-amount`** (L): each camera's colour, the Camera Matching profiles, our own looks, then profile Amount.
14. **`red-eye`** (M): done 2026-12-13, built to the format; nothing to fit.

### Results

(One entry per item as it lands: the numbers before and after, the commit.)

**1. `base-look` part 1, the tone curve and an exposure per camera** (2026-12-11). The ramp couldn't give the curve: the kit's DNGs embed a linear `ProfileToneCurve`, which Lightroom honours. So the curve is fitted from the ten `2-real` baselines (Adobe Standard), against our `--look linear` renders of them: Lightroom's output as one curve of our scene value times one exposure per camera, on neutral, smooth pixels (`fitbase2.py`, one camera group as reference, the curve made monotone). The curve can't be told from the exposures, so it is set where the median camera needs no shift; it ends near (1, 1), which agrees. Per camera (stops): E-M1 II +0.65, GH5 +0.15, Z 6 +0.09, A7 III +0.08, a6400 +0.03, 90D 0, R6 −0.03, 5D IV −0.04, X-T3 −0.08, K-1 −0.69; with them every camera's residual is within ±0.05 stop from scene 0.02 up. In the code: `amb-engine`'s `base_curve.rs` (29 knots; on the GPU it is the profile-curve kernel, and the old curve's shader is gone) and `data/camera-exposure.json`, applied in the camera stage like a profile's exposure offset (not to rendered images or negatives).

| Baseline (ΔE00 median / p95) | Before | After |
|---|---|---|
| A7 III (2414) | 11.0 / 13.5 | 0.9 / 2.2 |
| a6400 (3151) | 10.8 / 14.1 | 1.3 / 2.8 |
| 90D (4650) | 7.4 / 12.8 | 1.2 / 2.5 |
| R6 (4662) | 8.9 / 11.4 | 1.0 / 2.2 |
| 5D IV (983) | 7.7 / 12.3 | 0.8 / 3.0 |
| E-M1 II (1993) | 11.3 / 22.9 | 1.5 / 4.3 |
| K-1 (2469) | 1.5 / 2.2 | 1.2 / 3.0 |
| X-T3 (2783) | 7.2 / 19.6 | 2.1 / 17.2 |
| Z 6 (3581) | 12.4 / 29.3 | 3.1 / 29.2 |
| GH5 (1516) | not comparable (4:3 against 3:2) | the same |
| `1a` ramp | 2.2 / 9.2 | 2.8 / 19.3 |
| `1a` hue | 7.4 / 10.2 | 14.5 / 20.4 |
| `1a` chart | 6.5 / 9.8 | 13.5 / 19.2 |

Seven of nine raws are now within the target (median under 2, p95 under 5). The X-T3 and Z 6 keep a high p95 from something other than the tone (GAPS). The synthetic targets got worse because Lightroom used their embedded linear curve and we don't (GAPS; next, with the GH5's crop). Tests: `base_curve`'s `it_holds_lightrooms_measured_curve`, `camera_exposure`'s table test. **1b. A DNG's embedded curve** (2026-12-11): a DNG's `ProfileToneCurve` now stands in for our base curve when the edit names its profile or `Embedded`, or names none and no camera profile is found (`raw/embedded.rs`, `base_curve::embedded`). The `1a` baselines: ramp 0.25 / 0.61, hue 0.39 / 1.41, chart 0.54 / 1.41 (before item 1: 2.2 / 9.2, 7.4 / 10.2, 6.5 / 9.8). Test: `a_dngs_embedded_tone_curve_stands_in_for_ours`; the darkroom zone test's DNG now has no embedded curve, as it tests ours. Measurements on the synthetic sessions before this stood on the wrong curve: measure them again.

**1c. The GH5's own crop** (2026-12-11): a Panasonic RW2 keeps the frame the camera shot in as crop tags (0x2F–0x32), which rawler drops; we apply them when they lie inside the sensor (`raw/panasonic.rs`). The GH5 baseline is 1024×683 like Lightroom's (was 4:3), lands within 1.0 px of it (median, max 1.7, `geo18.py`), and is 2.3 / 7.8 off (now comparable; just over the target). Test: `a_crop_inside_the_sensor_is_kept_and_others_dropped` (the tag reading itself is checked on the trial's raw only: no RW2 is in the repo).

Tests whose numbers stood on the old curve: the auto white balance test's wall is darker (0.2–0.3), the darkroom zone test's 3 % grey takes 1.6 stops to reach zone V (was 2), and the GPU lens-edges test has the 5e-3 limit the crop-and-transform test has, for the same reason (hard edges of the clipped patch, now under a steeper curve).

**2. `fit-auto`, with Whites and Blacks from `fit-model-constants`** (2026-12-11). Auto needed Lightroom's Whites and Blacks first: ours did a third and a fifth of Lightroom's change, so Auto pushed them to ±100. Whites and Blacks are now Lightroom's measured median response on the ten raws (`data/whites-blacks.json`, `wbtable.py`): on all ten raws' twenty steps each, Blacks adds 0.74 / 2.1 (gain 1.03; before, on four raws: 9.0 / 13, gain 0.19) and Whites 0.28 / 1.2 (gain 0.97; before 8.3 / 9.5, gain 0.35). Auto then makes Lightroom's four fixed moves (Contrast +6, Highlights −60, Shadows +40, Vibrance +15), aims its black, middle and white points at L* 3, 50 and 88 (0.4, 0.75 and 0.75 of the way, fitted to the tones Lightroom's Auto reaches when rendered here, `autotarget.py`) and solves Exposure, Whites and Blacks, the last two at a normal move of 20. Mean gap to Lightroom's Auto on the ten raws (`autocmp.py`), before → after: Exposure 0.36 → 0.23, Contrast 18 → 0.8, Highlights 72 → 5.8, Shadows 54 → 6.1, Whites 11 → 7.5, Blacks 11 → 9.8, Vibrance 14 → 0.9. Tests: `whites_and_blacks_hold_lightrooms_measured_move`, `auto_makes_lightrooms_moves_and_sets_the_levels`; changed with the owner's OK: a dark photo's Auto Exposure is over 0.3 (was 0.8; Whites shares the lift, as on the E-M1 II), and `controls_move_the_right_tones` checks Whites and Blacks by where they move most. Left: Whites+ adapts to the photo in Lightroom (GAPS), and the four moves vary a little per photo there.

**3. Transform X and Y by frame shape, and Manual Distortion's strength** (2026-12-11). X and Y: Lightroom's ±50 moves 0.375 of a 4:3 frame and 0.405 of a 3:2 one, on both axes (`xyshift.py`); ours now scales the move with the frame's diagonal over its short side (0.45 × that ratio at ±100). On the 90D's 3:2 raw (4650, `8-transform`) X and Y ±50 and ±100 land 0.01 / 0.13 px off (median / p90, of 1024; before 21 to 63 px); the 4:3 target is unchanged (within 0.9 px). Manual Distortion: Lightroom's map, step against its own baseline on three raws (`distfit.py`), is a division model, source radius r(1 + c)/(1 + c r²), with c in proportion to the slider, 0.406 at +100 and −0.499 at −100; our old form (r(1 + k r²)/(1 + k), 0.15) was a third as strong and symmetric. On five raws (`4-lens`, at 1024) ±10 and ±25 now land within 0.03 to 2.4 px median, ±50 0.2 to 5 (before 23 to 43), −100 1.4 to 7.6 and +100 1.4 to 3.2; the synthetic facade (`18-last`, of 2048) ±100 from 51 to 9 (+100) and 33 (−100). Tests: `rotate_aspect_scale_and_offsets` (X and Y on 3:2 and 4:3), `manual_distortion_moves_as_lightrooms`. Two GPU tests' max gap to the CPU (`lens_edges_are_filled_after_the_gpu_stages`, `crop_straighten_and_transform_warp_on_the_gpu`) grew from under 5e-3 to 1.7e-2 and 9.7e-3, as their stronger distortion stretches the clipped patch's edge more; mean under 1e-4 as before; their limit is 2e-2 now, with the owner's OK.

**4. Tone sliders, part 1** (2026-12-11). All four sliders on the ten raws (`2-real`, `tone4`), added error over the baseline (median / p95) and gain. Exposure: 1.5 / 6.2, gain 1.01; its tone curve is within about 0.02 of Lightroom's at every tone from −4 to +4 EV (`expcmp.py`), and the p95 comes from clipped highlights when darkening (3581 worst; GAPS), so no change. Shadows: ours was 1.43 times as strong (1.05 / 4.5); now 0.175 at ±100 (was 0.25), 0.79 / 3.0, gain 1.00. Highlights: ours 1.33 times (0.65 / 3.3); now 0.19, 0.61 / 2.9, gain 1.02. Contrast: 1.5 / 3.5, gain 0.95; Lightroom's measured luminance curve (median of the ten, as for Whites and Blacks) gave 1.45 / 3.6, gain 0.82, so ours stays: the rest is likely colour. Auto's targets refitted for the new strengths (black L* 2 at 0.43, middle 49 at 0.70, white 89 at 0.78): mean gap Whites 9.8, Blacks 8.8 (were 7.5 and 9.8), the rest unchanged. Test: `shadows_and_highlights_hold_lightrooms_strength`. Left for part 2: the parametric regions and point-curve interpolation (their `2-real` steps carry the stuck white balance, so ours must be rendered with it).

**4b. Tone sliders, part 2: the parametric curve and point curves** (2026-12-12). Lightroom's point curve acts on sRGB-encoded ProPhoto values, as ours: on the ramp (`10-tone-colour`) its control points land exactly and our five curves are within 0.004 rms of its (`rampcurve.py`), so no change. The parametric regions: Lightroom's move per tone on the ten raws, each step against the last white balance step (same balance, no curve; `2-real`), median of the ten. Its Darks and Lights reach well past their regions and are about twice as strong as ours were (peak 0.22 and 0.25 against 0.12). Each region is now a Gaussian bump placed and sized as a fraction of its region, with its own height (`PARAMETRIC_SHAPES`): within 0.004 to 0.015 rms of Lightroom's at ±50 and ±100 (was 0.008 to 0.11), and each moves in proportion to its slider. Rendered with the stuck white balance, the parametric steps add nothing over that balance's own error (4.9–5.2 / 7.9–9.3 against 5.2 / 8.1). With splits moved (the ramp's ten split steps) ours is 0.031 rms off on average (old 0.041): the midtone split now matches (0.02 to 0.05, was 0.07), the shadow split at 40 and 70 and the highlight split at 60 got worse (GAPS). Test: `parametric_regions_move_as_lightrooms`.

**5. Masks** (2026-12-12). Re-rendered `9-masks` (the four synthetic targets, each local slider at +50) on today's engine. Gradients and radial fall-offs already matched (gain 0.8 to 1.0, p95 under 3). Local Temp: Lightroom's +50 on a flat grey (linear there: local Exposure +1 doubles it exactly) scales ProPhoto linear R ×1.18, G ×1.11, B ×0.76, warming mostly by taking blue away and brightening; ours kept luminance (R ×1.13, G ×0.95, B ×0.80). A stronger version of ours made it worse, so local Temp and Tint are now one log gain per channel, linear in the slider, as measured (`flatratio.py`): median / p95 over the four targets, Temp 8.3 / 12 → 0.68 / 6.1, Tint 2.8 / 5.0 → 0.64 / 3.3. Color's toning chroma 0.08 → 0.05: 4–5.6 → 2.8 / 4.8. Local Whites, Blacks, Highlights and Shadows got their own multiple of the global sliders, swept through `--calibration` (`masksweep.sh`): Blacks 2 (5.0 / 6.8 → 1.33 / 4.2), Whites 1.2 (1.46 / 2.1 → 0.83 / 1.4), Highlights 3 (1.48 / 6.1 → 1.13 / 4.6), Shadows 0.6 (1.06 / 4.0 → 0.75 / 3.1). Tests: `local_temp_and_tint_move_grey_as_lightrooms`, `local_tone_sliders_move_as_far_as_lightrooms`. The luminance range isn't one fixed encoding in Lightroom (GAPS), so it stays. On the way: the parametric fit (4b) made the style match let the curve take Exposure's lift (amb-ops' `a_style_from_a_brighter_photo_raises_a_darker_one`); fixed by halving the curve's typical move in the search (65ea340b).

**6. Colour sliders** (2026-12-12). Temperature and Tint on the ten raws (`2-real`, before its stuck white balance): gain 1.02 to 1.15 at every step, so they move as far as Lightroom's; the error they add is 1.5 to 2.3 median near As Shot (4500 to 6500 K, Tint ±25 to ±50) and 3.6 to 5.6 at the ends (2500 K, 15000 K, Tint ±150). That is the camera profile's colour away from daylight (item 13), so no change here. The colour steps after the stuck white balance, against Lightroom's own `Tint_p150` and ours (`render-2real-wb.sh`, `fitcmp.py --base '{src}__Tint_p150'`; Vibrance and Saturation on ten raws, Color Grading and split toning on four), error added and gain: Saturation 2.7 / 4.9 (1.16), so no change; Vibrance 3.7 / 8.2 (0.34); Color Grading midtone Sat 4.1 (0.17), Hue 3.0 (0.25), Lum 1.8 (0.49); global Sat 4.2 (0.64), Lum 2.6 (1.79); split toning shadow Sat 1.9 (0.28). Grading had one tint and one luminance strength for all four wheels, and the midtone wheel reaches only half weight. Each wheel now has its own multiple (`grade_tint_wheels`, `grade_lum_wheels`), swept through `--calibration` on two raws (`colsweep.sh`): tint 2.5, 4, 1.15, 1 and luminance 1, 1, 0.82, 0.6 (shadows, midtones, highlights, global). Median added error before → after: midtone Sat 4.6 → 3.1, midtone Hue 3.5 → 2.2, global Lum 2.3 → 1.05, highlight Lum 1.7 → 1.3, split toning shadow Sat 1.6 → 1.4 and highlight Sat 1.7 → 1.4; the rest within 0.1. Vibrance at 3 times its strength moves as far as Lightroom's but adds more error (5.3 → 6.2), so its shape differs and it stays (GAPS). Test: `grading_wheels_hold_lightrooms_strengths`. Left for later: the HSL bands (Purple 6.3–8.2 / 15–34 before) and calibration.

**7. Presence and effects** (2026-12-12, in progress). After the stuck white balance (as in 6), on four raws, added error (median / p95) and gain: post-crop vignette 1.9 / 20.1 (0.87), Dehaze 4.4 / 11.9 (0.65), Clarity 0.6 / 3.7 (0.20), Texture 0.2 / 1.0 (0.51), grain 0.3 / 1.1 (noise, so its gain says nothing). Vignette: at the corners Lightroom's default style (Highlight Priority) is no exposure change but a blend towards black or white in a 2.2 encoding: −100 is black, +100 white, +25 lifts a linear 0.045 to 0.39 to 0.55 (ours 0.07). Ours now blends by `1 − (1 − amount × mask)^k`, `k` 1.7 darkening and 2.8 lightening, on the CPU and the GPU, and the mask sits further out (Midpoint 0.42 to 1.02, feather width 1.2; was 0.3 to 0.9, 1.0), swept with `secsweep.sh`. After: 2.1 / 9.0, gain 1.00. By step, median / p95: −50 1.9 / 11 → 1.8 / 12, −100 4.0 / 23 → 2.8 / 20, +25 1.1 / 26 → 2.1 / 9, +50 1.8 / 50 → 2.5 / 9, +100 7.9 / 56 → 2.8 / 8. Test: `highlight_priority_corners_move_as_lightrooms`. The feather test now reads the diagonal, since the default's edge passes the sides' middles (owner's OK). Clarity: which filter explains Lightroom's change was fitted offline on its own pairs of renders (`clarfit.py`, `clarneg.py`, `clarcap.py`), then rendered. Negative Clarity now has its own edge threshold (`eps` 0.1, was 0.01), no limit and a midtone weight of power 2, so it softens across strong edges as Lightroom's does; positive keeps its radius with `eps` 0.004 and gain 2.4 (was 0.01 and 1.0), under the same halo limit, as lifting that gained almost nothing. By step, median / p95 and gain: −100 0.79 / 7.0 (0.28) → 0.85 / 4.5 (0.83), −50 0.45 / 4.4 (0.23) → 0.46 / 3.0 (0.69), +50 1.19 / 4.0 (0.15) → 1.21 / 3.6 (0.26), +100 2.33 / 7.9 (0.14) → 2.38 / 7.4 (0.21); all steps 0.61 / 3.4 → 0.64 / 2.9. Test: `negative_clarity_softens_across_edges_as_lightrooms`. Texture is left as it was (0.19 / 0.95, gain 0.5 to 0.6): no set of constants lowered its error. Dehaze: Lightroom's negative side is a tone curve per channel, not a veil: darks are multiplied (about 2 to 5 times at −50 and −100, with no floor under black) and the haze colour stays put. Ours now does `J = F·I·g / (F + I·(g − 1))`, `g` e^1.6 at −100, `F` the airlight, with no exposure compensation, on the CPU and the GPU. By step, median / p95: −10 1.9 / 7.1 → 1.0 / 1.6, −25 4.2 / 13.9 → 2.2 / 3.7, −50 7.1 / 19.5 → 3.8 / 6.7, −75 8.8 / 20.5 → 5.3 / 9.6, −100 9.4 / 21.2 → 6.7 / 13.3; gain 0.47–0.58 → 0.86–1.06. Tests: `adding_haze_lifts_darks_as_lightrooms`; `negative_amount_adds_haze` now measures contrast relative to the mean, since Lightroom's linear spread grows in the darks (`hazespread.py`; owner's OK). The positive side stays as it was: a contrast curve before the haze map, logistic or a power (+100 10 to 22 median, was 7.6), and other constants did no better. Grain, by its statistics (`grainstat.py`, `grainpsd.py`, `grainfit.py`, `grainsize.py`), as two renders never share a pattern: Lightroom adds one Gaussian noise to the sRGB-encoded red, green and blue alike, with one deviation at every tone (black and white included), exactly proportional to Amount. It is two independent noises, `band·(G(s) − G(√2·s))` weighted by `1 − Roughness` and `soft·G(s)` weighted by Roughness (`G` a Gaussian blur); their spectra added that way give the one at Roughness 50 within 1%. `s` = 0.393 px + (0.164 to 1.531 px by Size^1.076) × the photo's linear size over 24 MP's, and `band` = 0.665·s^−0.36, `soft` = 0.12 + 0.199·s at Amount 100: nine measured grains within 0.03 px. Ours was a luminance ratio strongest in the midtones, nearly absent in the darks, and grew stronger with Size where Lightroom's grows weaker. Deviation of the encoded values at Amount 100 on two full-size raws, Lightroom and ours: 30 MP 6.3% and 6.3%, 24 MP 6.6% and 6.6%, neighbouring pixels correlated within 0.01 (before, 30 MP: 0.3% in the darks to 7.9% in the midtones). On the CPU and the GPU; 0.35 s for 24 MP. Tests: `grain_is_as_strong_and_as_large_as_lightrooms`, `grain_is_the_same_on_every_channel_and_at_every_tone`, `shrunken_grain_is_as_soft_as_lightrooms_exports`; six older tests that described our old grain were changed to Lightroom's (owner's OK). Left: positive Dehaze and Clarity (see GAPS); the vignette's other styles, Midpoint, Feather, Roundness and Highlight Contrast against the new mask.

**8. `lr16-settings`** (2026-12-12). Added error (median / p95 ΔE00) on the chart, where Lightroom's own change is in brackets. **Refine Saturation** (`CurveRefineSaturation`, `refine.py`, `refine2.py`): at 100 the curve acts on each sRGB-encoded channel; at 0 all three move by the same step, the curve's moves weighted 0.30, 0.59 and 0.11 (fitted freely, both curves gave 0.30, 0.58–0.60, 0.10–0.11); in between it is a straight blend. S curve 0.14 / 1.0 at 0, 0.43 / 1.0 at 50 (3.5 and 4.0), brightening curve 0.24 / 1.2 at 0 (10.6). A mask's is the same. **Hue in a mask** (`lochue.py` to `lochue3.py`): a turn of the encoded colour about the greys by the slider's angle; 0.14 / 0.8 at 0.1 to 0.38 / 4.8 at ±1 (5 to 33). **Colour grading in a mask** is the global grading, pixel for pixel (eight steps of `19b-grade` against `1a-synthetic`, at most 0.0005 apart), so ours runs the global one's maths through the mask. **Grain in a mask**: the global grain at Amount `g·(1 + 0.343·(1 − g))`, with the default Size and Roughness; at 1 its deviation and neighbour correlation are those our grain model gives a 3 MP photo at Amount 100 (12.8% and 12.2%), but our render of such a small photo is a third as strong (the 24 MP gap in GAPS). Tests: `refine_saturation_keeps_the_colour_as_lightrooms`, `a_masks_hue_turns_colours_as_lightrooms`, `a_masks_colour_grading_is_the_global_one`, `a_masks_refine_saturation_is_the_global_one`, `a_masks_grain_grows_with_its_slider_as_lightrooms`. Left: Lightroom's Glow (item 9) and Point Color (item 11) in a mask, `ReshapeAmount` (item 10). **Found:** on the synthetic charts the global Color Grading is still far off (midtone hue 120 at Sat 50 adds 4.3 / 14.6, the global wheel 6.3 / 13.1, split tones 5 to 8 / 10 to 15): item 6 fitted only its strengths on four raws; its shape is fitted next (6b).

**6b. Color Grading's shape** (2026-12-12). Fitted from `1a-synthetic` and `19b-grade` (`grade1.py` to `grade17.py`), and it came out almost exact: in Lightroom all of Color Grading is **one curve per channel**, in linear ProPhoto. The curves read off the grey ramp give every patch of the colour charts (0.002 to 0.009 ΔE00 median), so nothing depends on a pixel's colour. **Global**: each channel's odds x / (1 − x) are multiplied by those of 0.5 + 0.14 · Sat · (2c − 1) + 0.12 · Lum, with c the wheel hue's red, green or blue (0..1); to 0.0001 of every render. **Midtones**: the same, its logarithm weighted by tone (1 in the middle, 0 at black and white). **Shadows** multiply the channel, **highlights** its distance from white, by 2 · Sat · (c − Y), with Y the hue's luminance (0.288 R + 0.712 G), so a tint keeps the lightness; a shadow tint stops at −0.86 and a highlight one at 0.775, and all three channels then move back by what is over. Darkening the shadows and lightening the highlights is the same move (0.909 and 0.965 at Lum 100); lightening shadows and darkening highlights add or take light by tone. The tone weights are tables of 33 (at Blending 0, 50 and 100; 75 fits as 50 + (1/2)^1.4 of the way). Balance reads the weights at the tone to the power 2.1^(−Balance / 100). In the code: `grading.rs`, run as three curves of 1024 steps on the CPU and the GPU; the OkLab wheels and their strengths (item 6) are gone. Added error after (median / p95 ΔE00; before in brackets), on the charts: midtone Sat 0.22 / 0.8 (4.3 / 15 at 50), global Sat 0.21 / 1.4 (6.3 / 13), shadow tints 0.02 to 0.04 / 0.5 to 1.0, highlight tints 0.12 / 0.3, Lums 0.04 to 0.10 / 0.2; on two raws (median): midtone Sat 0.35 (3.1), Hue 0.18 (2.2), Lum 0.41 (2.0), global Sat 0.33 (4.0), Lum 0.31 (1.05), highlight Lum 0.52 (1.3), split toning 0.05 to 0.34 (1.4). Gain 0.98 to 1.02 throughout. Tests: `wheels_grade_greys_as_lightrooms` (against Lightroom's own numbers; it replaces item 6's `grading_wheels_hold_lightrooms_strengths`, whose strengths no longer exist), `black_white_and_light_past_white_stay`, `balance_moves_the_split`. Left: what wasn't rendered (GAPS).

**9. `glow-styles`, with `LocalGlow` in masks** (2026-12-12). Before: none of Lightroom's `Glow` was read, so a photo missed its whole effect (3.3 / 15 over `11`'s 92 steps, gain 0). Fitted from `11-detail-effects` (`glow5.py` to `glow23.py`) and, for colour, `19e-local`; every style now fits its renders within 0.0003 to 0.0006 of linear light (RMS). **Which light glows:** by the tone t = (R + 2G + B) / 4 in linear ProPhoto, a smoothstep on its sRGB-encoded value, times a boost of 1 + 3.98 · smoothstep(0.719, 0.992, t) near white. The smoothstep runs from 0.434 to 0.784 (Bloom), 0.626 to 0.952 (Halation) and 0.283 to 0.642 (Motion, Streak) at Range 50; Range 0 moves its ends by +0.361 and +0.332, Range 100 by −0.413 and −0.360. **Bloom** adds Amount / 100 times that light blurred by a Gaussian of 32.67 px on a 2048 px long edge (11.54 at Spread 0, 226 at 100), read from a copy a quarter of the size (read at full size, the fit is six times worse). **Halation** is the same at 13.78 px, tinted 1, 0.40, 0.13. **Warmth** multiplies the light by 1.40, 1.12, 0.60 at +100 and 0.70, 0.91, 1.30 at −100. **Motion** carries the light along Direction (0 right, 90 down), falling off as an exponential of 138.4 px, with no blur backwards; across, a Gaussian of 0.66, 3.2 and 6.4 px at Softness 0, 50 and 100; everything outside the photo is black and a pixel's own light is left out. **Streak** is Motion both ways, each at full strength. **Diffusion** mixes in 0.702 · Amount / 100 · smoothstep(0.220, 0.587) of a copy blurred by 16.61 px, whose encoded tones went through smoothstep(0.071, 0.847). **In a mask**, `LocalGlow` 1 is Amount 100. In the code: `glow/styled.rs`, on the CPU (the GPU preview runs it there). Rendered, added error (worst step of each, median / p95 ΔE00): Bloom's amounts, Ranges and Spreads 0.20 / 0.5, Diffusion 0.19 / 0.5, Motion 0.26 / 0.3, Streak 0.46 / 0.5, a mask 0.17 / 2.1; Warmth and Halation 0.08 / 4.8, where tinted light passes white beside an edge. Gain 1.00 to 1.06 (on the flat grey, where Bloom's whole change is under 0.3 ΔE00, 1.3). Tests: `each_style_spreads_light_as_lightrooms` (against Lightroom's own numbers at six points for fourteen settings), `it_is_off_at_zero_and_a_region_matches_the_whole`. **Assumed, not measured:** that sizes follow the photo's long edge (two sizes agree: 2048 and 1368 px), that the quarter-size copy does too, how Spread, Range and Warmth act on the other styles, that a mask takes the photo's style, and the place in the pipeline (GAPS). Our own glow stays, as Film glow.

**10. `fit-transform-crop`, the rest** (2026-12-12). Lightroom's matrix for each Transform step was recovered by fitting a homography between its own renders, step against baseline (`homfit.py`, `hom1.py` to `hom8.py`). Model: [design/transform.md](design/transform.md). On the facade (of 2048, median px, before → after): Vertical and Horizontal ±10 3–5 → 0.03, ±25 8–13 → 0.03, ±75 31–39 → 0.05; pairs of sliders, and seven at once, under 0.1. On the 90D's raw (of 1024): Vertical ±50 2.9 → 0.2, ±100 8 → 1.0, Horizontal ±50 5 → 0.7, ±100 12 → 1.7. `amb render` and the editor loaded the camera's crop factor only for a lens profile, so a Transform never knew the focal length: fixed (test `a_transform_knows_the_photos_focal_length_without_a_lens_profile`). Upright mode 4's 12.5 px is Lightroom solving afresh at export, not ours. Upright found from our lines, placed by Lightroom's rule (16 of its results, 12 within 0.0015 half diagonals): facade Full 48 → 18 px, Level 15 → 7, Vertical 53 → 3.7 (of 1024); 90D Vertical 14.6 → 1.2, Auto 14.7 → 9.9, Level 4.7 → 8.1 (it turns 1.2° where Lightroom finds nothing), Full 25 after (no match before). The crop rule: 12.4 → 0.01 px on six raws at −10°. Tests: `sliders_build_lightrooms_matrices`, `upright_is_placed_as_lightrooms`, `a_turned_crop_that_leaves_the_photo_is_pulled_in_as_lightrooms`, `a_turned_crop_is_pulled_into_the_photo_and_its_size_says_so`. Left (GAPS): the angles Upright finds, photos cropped in the camera (the GH5's), Constrain Crop with distortion, `ReshapeAmount`. The Z 6 (3581) and X-T3 (2783) crops are 14–18 and 3 px off with no turn at all, as their baselines are: their embedded lens corrections.

## The plug-in

`tools/lightroom-kit/ambrotype-kit.lrplugin`, our own code (Lua, Lightroom Classic SDK 6 or later). It runs on your trial, offline, with your own files.

- **Run a kit session…** adds each raw's `__baseline` file to the catalogue once. Then, row by row of `manifest.csv`, it applies that step's sidecar to the photo (and puts back what the step before changed) and exports it under the step's name. Synthetic DNGs carry their settings, so they are added and exported as they are. Every step goes into `kit-log.csv` in the export folder, with any setting Lightroom holds differently from the sidecar (a sign it clamps or ignores it).
- **Read the Develop sliders…** writes the range, default and step of every Develop setting (part 4.1).
- **Remember the selected photos' profiles** keeps each selected photo's look as Lightroom holds it, by name, in the plug-in's preferences, for the profile steps of a session (part 4.4). It reads Lightroom's settings of the photos, never Adobe's files.
- **Tried in Lightroom Classic 16.0.1** (2026-12-02): its 0-check matched the by-hand export exactly, and its export settings are the names Lightroom wrote in the three presets. `lua5.1 tools/lightroom-kit/test-plugin.lua` tests it against a stand-in for Lightroom.
- The SDK documentation is copyrighted ("for informational use"): it was read for names and calls only; nothing is copied from it.
- Not done by it: masks and presets at an Amount. Those stay hand tasks (part 4). Profiles are a session, once their looks are remembered.

## Automating further (options, not decided)

1. **The cloud Lightroom API** (`lr.adobe.io`). Upload a raw once, put a kit sidecar on it (`PUT …/xmp/develop`), ask for a rendition, download, repeat. Limits:
   - It needs an Adobe developer key (partner access may need Adobe's approval) and a signed-in subscription.
   - It uploads the test raws to Adobe (fine for CC0 ones).
   - Its output is 8-bit JPEG from the cloud engine, which may differ from Classic's.

   Check Adobe's developer terms first.
2. **Claude with computer use** for part 4 (above).

**11. `point-color`** (2026-12-12, `pc1.py`–`pc12.py`). **Point Color** was not rendered. Nine swatches on three charts (`10c-redo`) and one in a full mask (`19d-local`) gave the rule: the stored hue is in sixths of the wheel, not radians, and the shifts act on linear ProPhoto's HSV under three fall-offs ([lightroom-findings.md](lightroom-findings.md), Formats). A swatch now adds 0.01 median and 0.02–0.56 p95 (before: up to 9 p95), with 0.99–1.07 of Lightroom's strength; in a mask 0.01 / 0.08. Not in the trial: `ColorVariance`, and a Saturation shift above 0.

**11b. The Color Mixer, the B&W mix, Saturation and Vibrance** (2026-12-13, `mx1.py`–`mx9.py`, `bw1.py`–`bw13.py`, `vb1.py`–`vb3.py`, `rp1.py`–`rp3.py`, `jt2.py`). A fit to the charts alone was wrong on raws: Lightroom does all four before the raw's tone curve, and a chart's curve is straight. Fitted to both together, on linear ProPhoto's hue, saturation and value (the rule: [lightroom-findings.md](lightroom-findings.md), Colour). The raws are compared at `2-real`'s own white balance (5500 K, Tint +150), where our base colour is itself 4 off.

| Setting | Before (median / p95 added, gain) | After |
|---|---|---|
| HSL Hue, Saturation, Luminance (chart) | Purple 6–8 / 15–34, the others under 2.2 / 8 | 0.00 / 1.8, 0.5 and 1.0; worst p95 2.7; gain 0.88–1.3 |
| HSL on raws, ±100 | Worst p95 30, 21 and 40; gain 0.1–0.34 | Worst p95 17, 17 and 22; gain 0.85–0.94 |
| Saturation −100 / +100 on raws | 14.6 / 18.6 (0.71), 2.9 / 5.5 | 10.0 / 14.6 (0.95), 2.5 / 3.9 (0.83). At −100 the render itself is 0.7–1.8 from Lightroom's (6.7 before): the 10 is our base colour's own difference at that tint, which a grey no longer has |
| Vibrance −100 / +100 on raws | 12.4 / 14.3 (0.34), 10.2 / 13.7 (0.23) | 6.0 / 9.0 (0.85), 2.9 / 5.8 (1.08) |
| Vibrance (chart) | 3.7 / 8.2 (0.34) | 0.27–0.50 / 1.3 (0.90–1.01) |
| B&W conversion and mix (chart) | 5.8 / 25 (0.88) | 0.46–0.54 / 3.7–5.0, worst p95 6.8 (0.98–1.02) |

**13a. Built-in lens corrections** (2026-12-13, `al2.py`–`al7.py`, `mn1.py`, `mn2.py`, `vg1.py`, `vg2.py`). Looking for why the Z 6's and X-T3's baselines kept a high p95: Lightroom applies the distortion correction the raw itself carries, with its lens corrections off. Every comparison on those raws so far was partly of pictures that don't line up (the Z 6 by 16 px of 1024, the X-T3 by up to 11, the GH5 1.9, the E-M1 II 1.2); the other five raws line up within 0.02. The four makers' tags are now read. Baselines, before → after: Z 6 3.3 / 29.7 → 2.0 / 6.6, X-T3 2.2 / 18.1 → 1.6 / 6.3, GH5 3.6 / 12.3 → 1.3 / 3.5, E-M1 II 2.0 / 6.3 → 1.4 / 3.7. Left: Nikon's vignetting (GAPS §8).

**13b. `base-look` part 2, each camera's colour** (2026-12-13, `bl1.py`–`bl4.py`, `wbc.py`, `fm1.py`–`fm6.py`). Fitted from each raw's baseline and 16 white balance steps (`2-real`). Two causes, then a fit. **White balance:** on the synthetic ramp Lightroom scales the camera's own channels, with the smallest gain exactly 1, then applies a forward matrix; ours adapted the white and kept green at 1, so a ramp at 15000 K came out 2.1 times darker. With forward matrices made from the calibration matrices we have, Tint ±150 went from about 6 to 1–3.5 on every raw, nothing fitted. **The rest** is one look for all cameras (24 hues × 6 saturations, in scene light) and, per camera, its colour matrices, forward matrices and exposure, fitted together, each held to what we had. Checks: cameras left out of the look's fit, with their own matrices, gain as much at As Shot; five steps left out of a camera's fit come out at 0.6–1.4 against 2–5.7 before; and the matrices give Lightroom's As Shot Temperature, which wasn't in the fit (E-M1 II 3050 K for its 3050, ours was 2819).

Full renders, median of the ten raws, before → after: As Shot 1.3 / 3.6 → 0.9 / 2.8; 2500 K 4.0 / 6.2 → 1.7 / 4.0; 5500 K 2.1 / 4.2 → 1.0 / 3.3; 15000 K 3.3 / 5.9 → 1.2 / 3.3; Tint −150 6.0 / 7.3 → 1.0 / 2.9; Tint +150 4.9 / 7.3 → 1.4 / 3.0. Baselines per camera (median / p95): R6 0.45 / 1.1, 5D IV 0.7 / 2.0, E-M1 II 0.7 / 2.5, 90D 0.7 / 1.8, K-1 0.7 / 1.7, GH5 1.0 / 3.1, a6400 1.0 / 4.2, Z 6 1.0 / 3.1, A7 III 1.4 / 3.9, X-T3 1.4 / 5.5. Synthetic charts: grey ramp 3–10 → 0.4–0.8, hue chart 1–14 → 0.5–2.7. In the code: `camera_colour.rs`, `data/camera-colour.json` (it replaces `camera-exposure.json`), `CameraImage::to_prophoto`. Tests: `raws_take_lightrooms_colours`, `as_shot_reads_as_lightrooms`, `white_balance_scales_the_cameras_channels`. Left: the Camera Matching profiles and Adobe's looks (next), the X-T3 (GAPS).

**13c. Adobe's looks, the Camera Matching profiles and the profile Amount** (2026-12-13, `lk1.py`–`lk8.py`, `7-profiles`). Each look against the same raw's Adobe Standard, both as Lightroom rendered them, taken back through the base curve: a table of 12 hues × 5 saturations and a tone curve. **The raw looks are the same for every camera:** fitted on five of the six raws, the sixth comes out at 0.09–0.8 (median ΔE00; the looks add 0.5–3.2). Monochrome is fitted through our own black and white. **The Camera Matching profiles are each camera's own** (fitted on the others, worse than none), so there is one per camera and name, 26 in all; hues and brightnesses left out of a fit come out at 0.7 for 2.8 without it. **Amount:** the mix is on gamma-encoded values ([lightroom-findings.md](lightroom-findings.md)); only the creative looks have one, and those we can't render.

Full renders, means over the raws, before → after (median / p95): Adobe Color 1.6 / 3.6 → 1.0 / 3.0, Landscape 2.9 / 5.6 → 1.3 / 3.7, Neutral 3.0 / 5.0 → 0.9 / 2.6, Portrait 1.2 / 2.9 → 1.0 / 2.8, Vivid 2.9 / 5.2 → 1.2 / 3.5, Monochrome 1.5 / 3.8 (with black and white on) → 0.4 / 2.0; Camera Standard 2.7 / 5.5 → 1.2 / 3.9, Neutral 2.6 / 5.1 → 1.1 / 3.1, Portrait 3.4 / 6.3 → 1.3 / 3.7, Vivid 3.5 / 7.1 → 1.6 / 4.9, Faithful 2.3 / 5.2 → 0.9 / 2.8, Landscape 3.5 / 8.0 → 1.2 / 4.7, Muted 1.8 / 5.4 → 1.0 / 3.2, Natural 3.2 / 5.8 → 1.1 / 3.6. Adobe Standard itself is 0.9 / 2.6 on these raws. In the code: `looks.rs`, `data/looks.json`, `amb_presets::looks`. Tests: `looks_take_lightrooms_colours`, `a_raw_look_is_picked_by_name_and_kept_as_lightrooms`. Not fitted: the creative looks (four of some fifty rendered, and their tables are Adobe's artwork), Exposure under a look (`19c-order`).

**15. Leftovers: the Calibration panel** (2026-12-13, `ca1.py`–`ca16.py`, `1a-synthetic` and `2-real` at its stuck white balance). On the charts each Hue and Saturation slider is one matrix in linear ProPhoto, to three decimals the same from −100 to +100: Hue moves 0.33 of a primary, Saturation 0.40. On raws it is again one matrix per slider, proportional to it, with other primaries, alike for all ten cameras. Tried and dropped: the camera's own channels after the white balance (right on the charts, the hue sliders 1.5 times too strong on raws). Six raws at ±100, median / p95 of ΔE00, before → after: Red Hue 1.8 / 4.9 → 1.6 / 4.0, Red Saturation 2.4 / 5.3 → 1.3 / 3.2, Green Hue 1.8 / 3.8 → 1.3 / 3.0, Green Saturation 2.9 / 5.1 → 1.3 / 3.1, Blue Hue 1.9 / 4.6 → 1.4 / 4.2, Blue Saturation 2.7 / 5.9 → 1.3 / 3.4. The charts add 0.03–0.2 (were 0.3–3.3). Shadow Tint (`ca4.py`–`ca6.py`, `ca15.py`, `ca16.py`) raises the photo's black in some channels, by an amount that differs two to three times between photos; ours takes the middle. Ten raws, ±100: 3.5 / 5.8 → 2.2 / 4.3, gain 0.3 → 0.95.

**16. Leftovers: Dehaze** (2026-12-13, `dz1.py`–`dz12.py`, `2-real` at its stuck white balance, ten raws at ±10 to ±100). With the transmission free per pixel, one haze colour per photo explains 0.3–0.9 / 1.3–4 at ±50, so the model is right; the rule for both is in [lightroom-findings.md](lightroom-findings.md), Presence. Before → after, median / p95: +25 2.0 / 4.2 → 1.6 / 3.6, +50 3.3 / 7.1 → 2.2 / 5.5, +100 7.5 / 15.6 → 4.2 / 11.4, −25 2.4 / 4.5 → 2.3 / 4.3, −50 4.2 / 7.3 → 3.4 / 6.5, −100 7.2 / 13.3 → 5.2 / 10.2. Our own addition: a haze brighter than 0.7 puts the haze colour 10 % above it when haze is removed, so a bright sky still darkens (adding haze leaves it where it is); no trial raw has one. Test: `transmission_follows_lightrooms`.

**17. Leftovers: Clarity and Texture** (2026-12-13, `cl1.py`–`cl12.py`, `2-real`, `3-real-detail`). One local Laplacian filter explains both settings at both signs ([lightroom-findings.md](lightroom-findings.md), Presence). Built the same day, on the CPU and the GPU (`local-laplacian`): on the ten raws every strength of both is closer, Clarity +100 from 3.67 / 8.39 to 3.16 / 7.45 and −100 from 1.73 / 4.47 to 1.38 / 3.08 ΔE00 (1.58 / 4.08 until its scale was fitted too). At full size (two raws) Clarity gains as much; Texture makes 0.76 to 0.90 of Lightroom's change instead of 0.57 to 0.63, but its error pixel by pixel stays the same (1.3 / 3.5 and 1.5 / 4.0). Our own filter's constants were swept (3,600 sets): the best takes +100 from 3.5 / 7.8 to 3.3 / 7.5, not worth a wider halo.

**12. Detail** (2026-12-13, `3-real-detail` and `11-detail-effects` at full size). Sharpening undoes a blur rather than adding an unsharp mask, and the Luminance slider blends one smoothed picture in; the rules are in [lightroom-findings.md](lightroom-findings.md), Presence. Before → after: sharpening's gain on edges 0.17 → 0.90–1.01, on raw 983 0.09 → 0.75–0.80 (25 to 150 add 0.05–0.80 / 0.22–3.4); Color 5 and 10, gain 0.24 and 0.45 → 0.88–0.96; Color 25 to 100 0.57–0.59 / 2.4 → 0.46–0.52 / 1.7–2.1; Luminance 10 to 100 unchanged in error (0.17–0.24 / 0.36–0.54), its noise now left as Lightroom leaves it. On raw 3581 the lens correction doesn't line up at full size, so its numbers say nothing. Both work in the photo's own pixels, so a preview shows what the export will. Tests: `an_edge_sharpens_as_lightrooms_does`. Left: each camera's own blur and noise ([GAPS §7](GAPS.md#7-detail-and-effects)).

**18. Leftovers: the vignette's styles and shape** (2026-12-13, `vn1.py`–`vn13.py`, `11-detail-effects`, `1a-synthetic`, `2-real` at its stuck white balance). Our blend in display light was the wrong place: in scene light, before the base curve, darkening is one multiplier at every brightness and lightening a share of the way to the sensor's own white. The mask is read off the flat chart at each setting. The rules and tables are in [lightroom-findings.md](lightroom-findings.md), Presence. Ten raws, before → after, median / p95: −100 2.4 / 12.1 → 1.6 / 3.4, −50 2.2 / 5.6 → 1.4 / 3.2, −25 1.7 / 4.1 → 1.3 / 3.0, +25 2.6 / 8.3 → 1.1 / 2.9, +50 2.6 / 9.8 → 1.1 / 2.7, +100 3.2 / 8.4 → 0.9 / 2.6; gains 0.86–1.10 → 0.98–1.02. On the charts every style, shape and Highlight Contrast step adds 0.0–0.4 / 0.3–1.5, where the old one added up to 7.1 / 25.5. Test: `the_vignette_is_lightrooms`. It now runs before the base curve, so tone settings act on the vignetted photo.

**19. Leftovers: moved splits of the parametric curve, and clipped highlights** (2026-12-13, `ps1.py`–`ps9.py`, `1a-synthetic`, `10c-redo`, `2-real` at its stuck white balance). Our bell per region ran on past the midtone split, where Lightroom's Shadows and Highlights stop dead. One bump with a hard end, turned round for the upper half, fits every step: on the ramp's ten moved splits 0.026 → 0.007 rms of encoded luminance. On five raws at the default splits the added error stays level (Darks −50 0.98 → 0.84, Lights +50 1.14 → 0.93, Darks +100 1.72 → 2.02, the others within 0.2). Test: `moved_splits_bend_the_curve_as_lightrooms`. Negative Exposure on clipped highlights (3581, worst 5 % once 14–32) was measured again on all ten raws at −0.5 to −4: 0.7–5.0 p95, as with no edit (0.8–5.2), so nothing was left to change there.

**20. The angles Upright finds: measured, not fitted yet** (2026-12-14, `upang.py`, `upang2.py`, `up_lv.py`, `up_a.py`, `up_b.py`; `16-own`, `8-transform`, `14-upright` and the catalogue's matrices). No code changed. Lightroom's turns were read back from its renders for 21 pictures in all four modes (within about 0.1° of the matrices its catalogue keeps, on the five photos that have them and were solved the same way). What it does:

- **It gives up often, and the same way in every mode.** Of the owner's 17 photos it leaves six alone (five with no near-vertical line our detector finds, or none at all; one with many lines in every direction), and only levels six more, all with almost no near-vertical lines (0.6 half diagonals of them in total at most): Auto, Full and Vertical then give Level's turn. Ours tilts those six by up to 13° in Vertical and 29° in Full.
- **Vertical comes first; Full adds a sideways turn to it.** Full's up-and-down tilt is Vertical's within 0.1° on eight of nine pictures (0.5° on the 90D's), and Level's roll is within 0.2° of Vertical's. So the roll comes from the vertical lines where there are any. The sideways turn is 0 to 25° (two of nine get none).
- **Auto is not a fixed share:** 0.74 to 0.88 of Vertical's tilt where that is 4 to 22°, nothing or a little the other way where it is about 1° or less. Its sideways turn stays within 2.2°.
- **Level follows the longest lines:** on the six, the one longest line alone gives Lightroom's turn within 0.35° (0.01° on two of them); ours averages in the many short ones and is up to 0.5° off.
- **It is not exact itself:** on the synthetic facade it leaves about 1° of lean (tilt 16.3° where its lines ask for about 17.7°), and it turns a perfect grid by 0.14°. Two solves of one photo differ by up to 0.75°. So about 0.5° is as close as ours can be asked to get.

| Degrees: tilt, sideways, roll (clockwise +) | Auto | Full | Level | Vertical | Ours, Vertical | Ours, Full |
|---|---|---|---|---|---|---|
| 90D (4650) | −4.9, 1.1, 0.0 | −5.2, 25.3, 0.2 | 0.0 | −5.6, 0.0 | −6.2, −0.2 | −8.0, 22.2, −0.6 |
| GH5 (1516) | 0.0, −0.1, 0.1 | −0.3, −1.9, 0.2 | 0.1 | −0.3, 0.2 | 7.6, −0.3 | 8.3, −3.9, −0.5 |
| Facade (stored) | 14.3, −0.1, −2.1 | 16.3, 0.7, −1.9 | −2.1 | 16.3, −1.9 | 17.6, −2.4 | 17.7, −1.1, −2.3 |
| Owner's, buildings and rooms | 4.3, −0.7, −0.8 | 5.6, −13.8, −1.1 | −0.8 | 5.6, −0.8 | 4.1, −0.3 | 5.1, −2.4, 0.0 |
| | −0.2, 0.0, 0.2 | −0.9, 0.0, 0.2 | 0.2 | −0.9, 0.2 | 0.7, 0.8 | 0.3, 21.8, 0.9 |
| | −0.5, −0.3, 0.0 | 1.0, −17.1, −1.2 | 0.0 | 1.0, −0.1 | −1.1, −0.9 | −1.8, 19.8, −0.7 |
| | 16.3, 1.5, 0.6 | 22.0, 1.8, 0.8 | 0.5 | 22.0, 0.7 | −8.6, −0.3 | −3.9, 4.4, −1.5 |
| | −0.1, 2.1, −0.2 | 0.9, −8.4, −0.2 | −0.2 | 0.9, −0.2 | −0.3, 0.0 | −0.1, 8.9, 0.1 |

**Next** (done, 21): (1) the rule for giving up and for only levelling, from how much near-vertical line there is; (2) Level from the longest lines; (3) Vertical: `up_b.py` searches line weight, robust width, damping and the share of horizontals on the nine tilted pictures, scored in pixels (its first run was stopped before it gave anything); (4) Full's sideways turn after Vertical, and when it is left at 0; (5) Auto from Vertical. `updump.rs` and `upseg.rs` (in `ui/scripts/fit`, copy them to `crates/amb-ops/examples/` to build, don't commit them) write the planes and lines the Python reads. Nine pictures are few: leave one out when choosing constants.

**21. The angles Upright finds, fitted** (2027-01-01, scratch scripts after `up_b.py`; the pictures of 20). The five steps of 20 are in `upright/mod.rs`; what it does is in [design/transform.md](design/transform.md), "Upright".

- **What fitted:** the mean *absolute* angle the lines are off, not its square, each line weighing its length squared, a penalty on the tilt that grows with the focal length, and one on the roll that levels off (one that kept growing fitted the nine as well, but would have cut a roll of 4° to 2°; none of the nine rolls further than 2.3°). 6,300 tries over the line weight, the range of angles, the robust width, the penalties and the share of horizontals; the constants kept are rounded ones in a flat part, where 20 % more or less of any one costs at most 0.3°. Choosing the constants without a picture and then asking for that picture gives about the same error (mean of half the tilt's error and the roll's: 0.65° against 0.4° with it).
- **When it gives up:** under 1 half diagonal of near-vertical lines, or under a fifth of their weight within 2° of vertical after the best turn, nothing is tilted. Then the horizontal lines level the photo, if the longest is at least half a half diagonal. That is Lightroom's choice on all 12 photos it leaves alone or only levels.

| Degrees off Lightroom's | Before: median, worst | Now: median, worst |
|---|---|---|
| Vertical, tilt (nine pictures Lightroom tilts) | 1.5, 31 | 0.3, 1.8 |
| Vertical, roll | 0.5, 1.0 | 0.25, 0.6 |
| Level on the same nine | 0.4, 1.2 | 0.35, 1.4 |
| Level on the six it only levels | 0.2, 0.5 | 0.1, 0.35 |
| Auto, tilt | 0.7, 18 | 0.6, 1.6 |
| Full, sideways turn | 3.1, 37 | 2.0, 35 |
| The 12 photos it leaves alone or only levels: our tilt in Vertical, our sideways turn in Full | 1.1, 13 and 5.7, 29 | none |

- **Rendered** (`14-upright-amb-0101`, the facade and two raws, 1024 px, `geo18.py`): Vertical lands 0.8 to 3.3 px from Lightroom's (two raws: 14 px before), Auto 2.2 to 5.5 px (14 to 15), Full 7 to 14 px.
- **Full's sideways turn is the weak part.** In two rooms, long lines on one wall ask for about +19°. Lightroom makes no turn in one and turns the other by −17°, away from them. No rule on our lines gives both, so ours squares up the wall. On a third there is hardly a horizontal line within 10°, so ours makes no turn where Lightroom makes −8°.
- **Auto** makes 0.8 of Vertical's tilt, less under about 3°, and no sideways turn (Lightroom's was 2.1° at most).
- **Nine pictures are few.** Nothing more can be learned from the trial's data here; real photos edited in Lightroom with Upright would add to it, since their sidecars keep the matrices.

- **Level has a fit of its own** (`lv2.py` to `lv4.py`), since the crop tool's Level uses it too. Vertical's roll gives up a roll that could as well be a tilt (lines to one side of the picture), and keeps back about 0.4° of any: closer to Lightroom on the nine, but it left a clearly crooked horizon at 0.8° of 6°. Level's fit counts the horizon more, out to 15°, and holds no roll back: made horizons and posts of up to 14° come out within 0.5°, and a building to one side, seen from below, gets no roll it doesn't have. On the nine that costs a little: a median of 0.35° and 1.4° at worst, where Vertical's roll gives 0.25° and 0.6°.
- **Portrait photos** are solved as they are seen, not as they are stored. Whether Lightroom does the same is unmeasured: the two portraits among these pictures have no lines, and it left them alone.
- **What holds it:** the facade and the grid are in the tests with Lightroom's angles; the other pictures can't be, so their rules are held by made lines.

Tests: `the_trials_charts_are_turned_as_lightrooms`, `level_finds_all_of_a_roll`, `a_photo_stored_turned_is_corrected_as_it_is_seen`, `few_or_scattered_vertical_lines_only_level`, `auto_makes_part_of_a_tilt_and_hardly_any_of_a_small_one`.

**22. `fit-transform-crop`, the rest** (2027-01-01; `md2.py`, `md3.py`, `gh5.py`, `reshape4.py`; `4-lens`, `8-transform`, `18-last`, `11-detail-effects`).

- **Manual Distortion has an exact form.** A point at radius r comes from r·(1 + k(1 − r²)), k 0.4 at +100 and −0.5 at −100, in proportion, r = 1 at the corner. Between Lightroom's own renders it leaves under 0.02 px of 1024; the division model of 3 left up to 12.
- **A photo the camera cropped itself** (the GH5's 3:2 from a 4:3 sensor) is distorted and transformed on the whole sensor, which has the same centre. Ours does that too now.
- **Its crop edges are fractions of the whole sensor too** (`12-crop-wb`, eight crops of the GH5). Ours were fractions of the camera's crop, so such a photo opened with the wrong part showing. Lightroom can also show what the camera cropped away: two crops turned by −10° reach past the 3:2 photo, and it fills them from the sensor. We drop those rows on loading, so ours moves such a crop inside the photo (below, and GAPS).
- **Constrain Crop is a crop,** stored like any other ([design/crop.md](design/crop.md), question 3). We zoomed in on top of it; now a photo with a crop is not zoomed.

| Pixels off Lightroom's, of 1024 (median) | Before | Now |
|---|---|---|
| Manual Distortion ±50, five raws | 0.2 to 5 | 0.01 to 0.09; the X-T3 0.05 to 0.3 |
| Manual Distortion ±100 | up to 12 | 0.01 to 0.1; the X-T3 0.2 to 1.0 |
| GH5, X ±50 and Y ±50 | 33 and 10 | 0.01 |
| GH5, Vertical ±50 | 20 | 1.0 |
| GH5, Horizontal ±50 | not measured | 1.2 |
| GH5, the six crops inside the camera's own | 18 to 30 | 0.01 to 0.09 |
| GH5, the two that reach 2 % past it | 22 and 41 | 23 and 92 |
| The facade with Distortion ±100 and Constrain Crop | 4 to 16 | 0.3 |

What is left of Vertical and Horizontal on the GH5 is how the focal length enters, and on the X-T3 (up to 4 px at a corner) probably how its own built-in lens correction meets the slider (GAPS).

**What the kit has no renders for:**

- **`ReshapeAmount`:** it has 50 and 100 on four synthetic 4:3 charts that name no focal length, and nothing else. There it is a barrel with blank corners whose left edge moves in by 63 and 89 px of 2048. That gives no form for other amounts, other shapes of frame or a known focal length, so it is not built.
- **Cameras that crop themselves, other than the GH5:** one photo of one camera. Only Panasonic's RW2 names its crop where we read it.
- **Masks and spots on such a photo:** none, so which frame their places are fractions of is unknown.
- **Upright on such a photo:** rendered, but without the matrix Lightroom stored, so whether the matrix is meant for the crop or the sensor is unknown.
- **Constrain Crop with a lens profile or on a raw:** only the facade was exported with the crop Lightroom made of it.

Tests: `manual_distortion_moves_as_lightrooms`, `manual_distortion_shows_nothing_beyond_the_photo`, `constrain_crop_goes_in_as_far_as_lightrooms_crop`, `a_crop_is_measured_on_the_whole_sensor`, `a_photo_the_camera_cropped_moves_as_its_whole_sensor`, `a_photo_the_camera_cropped_renders_as_its_whole_sensor`, `a_gh5_photo_names_its_whole_sensor`, `transform_warps_before_the_crop_and_constrain_crop_fills`.

**23. What positive Clarity does per photo: a tone curve, and nothing tells it** (2027-01-01, `ca.py`–`cd.py`, Clarity +100 on the ten raws of `2-real`, Lightroom's own `Tint_p150` render as the start, which is that step's baseline, so our base look is out of it). No code changed.

| Model, ΔE00 from Lightroom (median / p95) | Fitted to the photo itself |
|---|---|
| The filter, one strength for all ten | 2.8 / 6.8 |
| The filter, a weight per pyramid level and photo | 2.2 / 5.9 |
| The filter, a strength and a tone curve per photo | 1.1 / 3.5 |
| Weights per level and a tone curve per photo | 1.1 / 3.3 |

So what is left is a tone curve, not another filter. To be of use it must be told from the photo. Each way was fitted on nine photos and tried on the tenth:

| What tells the curve | Tried on a photo it wasn't fitted to |
|---|---|
| One curve for all | 2.7 / 6.8 |
| The photo's histogram | 2.55 to 3.0 (median) |
| Its mean, spread and percentiles | 2.5 / 5.7 at best |
| How Lightroom's tone sliders and Dehaze move the same photo | 2.4 / 6.2 at best (Exposure +1) |

None is worth a rule: with ten photos, a gain of 0.3 to 0.4 in the median, 1.1 in the p95, can be chance. The best strengths are 0.6 to 1.45. It would take some fifty photos at Clarity +100 and a few made ones (one scene at several exposures and contrasts), rendered by Lightroom, so a licence again; the kit has neither.

**24. Lightroom's own catalogue** (2027-01-01, a copy of `catalogue/amb-measure.lrcat`: Lightroom Classic 16, Camera Raw 18, 3,304 photos, six smart collections, no virtual copies, collections or keywords). Planning an import takes 1.3 s, opening in place 2.6 s (3,194 photos in 37 folders; the other 110 files are gone); the catalogue file isn't written to. The settings of the 325 kit photos it holds edits of were compared with the kit's own sidecars. What was wrong, and is right now:

- **Crops were lost.** The catalogue never says `HasCrop`; it has the four edges of a cropped photo only.
- **Sharpening and Color noise reduction at 0 came back as 40 and 25.** The catalogue leaves these two out at 0, as it does the effect amounts whose default is 0. Checked on the kit's rows at 0: the sub-sliders (sharpening and noise Detail, Smoothness, grain Size and Roughness, the vignettes' Midpoint and Feather, Blending) are written.
- **Point Color was dropped:** the catalogue keeps a swatch as a named table, an XMP file as a line of 19 numbers.
- **A point curve went into the sidecar as loose numbers,** which Lightroom wouldn't read (an old `.lrtemplate` preset's curve too); now as points. A mask's curves and Point Color are points and lines in the catalogue already.

Not tried: the import's writing (photos of it lie in the trial's own folders, which stay as they are).

## Storage and legal

- Keep all renders in a **private** place, never in the public repo. They come from your licensed use of Lightroom. Only CC0 inputs and our fitted numbers are committed.
- **Black-box measurement only.** No decompiling, and no copying Adobe profile or lens files into the project ([research/05 §18.5](research/05-processing-algorithms.md)).
