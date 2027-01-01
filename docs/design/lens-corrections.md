# Lens Corrections

Status: v1 implemented (`crates/amb-lens`, `crates/amb-engine/src/lens/`). Every constant is a first guess, to be fitted against Lightroom with the `lens` sweeps (docs/lightroom-trial-plan.md).

## What Lightroom's panel does, and what we render

| Lightroom control | XMP tag(s) | Ours |
|---|---|---|
| Enable Profile Corrections | `LensProfileEnable`, `LensProfileSetup`, `LensProfileName`, `LensProfileFilename`, `LensProfileDigest` | Profile from the user's own Adobe LCP files (preferred: Lightroom's own data), else the lensfun database. Distortion and vignetting. |
| Profile amounts: Distortion, Vignetting (0–200, default 100) | `LensProfileDistortionScale`, `LensProfileVignettingScale` | Distortion: the displacement is scaled linearly. Vignetting: the gain is raised to the power amount/100. |
| (legacy) profile CA amount | `LensProfileChromaticAberrationScale` | Scales the profile's CA displacement. |
| Remove Chromatic Aberration | `AutoLateralCA` | Estimated from the image's own edges (red/blue radial shift, δ(r) = a·r + b·r³). Falls back to the profile's CA model when the image has too few edges. |
| Defringe → Auto | `amb:DefringeAuto` (ours, 2026-11-02) | Removes what lateral CA correction leaves: near high-contrast edges (the Defringe search reach, as at Amount 4), a pixel in a fringe hue (OkLab green to cyan 115–205°, blue to magenta 235–350°) loses the part of its colour that its flat surroundings don't share (their average a, b over three times the reach, edges left out). A blue sky or a green leaf at an edge keeps its colour; on a test edge a purple and a green fringe drop from 0.1 to under 0.006 chroma. Works with the Amount sliders or alone, and with masks. |
| Manual Distortion (−100..100) | `LensManualDistortionAmount` | Lightroom's own map: a point at radius r comes from r·(1 + k(1 − r²)), r = 1 at the corner of the camera's whole sensor; k is 0.4 at +100 and −0.5 at −100, in proportion. Corners fixed, edge midpoints move. Positive corrects barrel distortion, leaving curved blank areas at the edge midpoints. |
| Lens Vignetting Amount / Midpoint | `VignetteAmount`, `VignetteMidpoint` | Up to ±1.5 stops at the corners, rising smoothly from a start radius set by Midpoint. |
| Defringe: Purple/Green Amount (0–20) and Hue ranges (0–100) | `DefringePurple*`, `DefringeGreen*` | At high-contrast edges (OkLab lightness range in a window that widens with Amount), pull chroma towards grey for hues inside the range. |
| Constrain Crop | `CropConstrainToWarp` | Without a crop: scale up until no blank area is left, never down. With one it does nothing: Lightroom stores what it constrained as an ordinary crop ([crop.md](crop.md), question 3). |

Not yet (Transform and Upright are in [transform.md](transform.md)): fisheye profiles, and what the built-in profiles in maker notes hold beyond distortion (see Next).

## Corrections the DNG carries

A DNG can carry its own corrections as opcodes (`OpcodeList2`, `OpcodeList3`; DNG specification, chapter 7). Phones write them for lens shading and distortion, and DNG Converter writes the built-in profiles of Micro Four Thirds and similar raws this way. We read three (`amb_engine::dng_opcodes`):

- **`GainMap`** (lens shading): a grid of gains per CFA colour. Applied when the photo is loaded, after demosaicing: each colour channel gets its maps' gain (the two green maps averaged). Lightroom applies it to the raw data before demosaicing; on smooth maps the two agree.
- **`WarpRectilinear`**: radial and tangential distortion per plane, r = 1 at the corner furthest from the optical centre. With three planes the green one is the distortion and red and blue become lateral CA.
- **`FixVignetteRadial`**: a radial gain.

The last two become the photo's own lens correction (`Source::Embedded`, "Built-in (DNG)"). As in Camera Raw, it is always applied, whether or not Enable Profile Corrections is on, and a matched profile is not used on top. The profile amount sliders still scale it. Other opcodes (bad pixels, `MapPolynomial`, `WarpFisheye`, ...) are skipped. Checked on a Pixel 6 Pro DNG from raw.pixls.us: the dark, cyan corners are gone and nothing is left blank.

### Sony's built-in distortion (2026-11-03)

A Sony ARW keeps the camera's own lens correction in its raw image's IFD (`amb_engine::sony`). When `DistortionCorrection` (0x7036) is on, its `DistortionCorrParams` (0x7037: a knot count, then the knots) becomes the photo's built-in correction ("Built-in (Sony)", `Distortion::Knots`), applied like a DNG's. Measured, not documented: the knots are evenly spaced from the centre to the corner of the camera's corrected frame (the sensor's, zoomed in by the corner's scale so nothing is blank), and each scales the radius an output pixel comes from by 1 + v / 2^14. On an A6400 with the E PZ 18-105mm at 105 mm (corner value 2156, a 13 % zoom), our render matches the camera's JPEG framing within 0.3 % across the frame. Not used yet: the vignetting (0x7032) and CA (0x7035) tags. The camera's JPEGs from an A7 III and A7R V showed no measurable vignetting correction, so we couldn't confirm their scale.


### Nikon Z, Olympus, Panasonic and Fujifilm (2026-12-13)

These raws carry the distortion their camera removes in its JPEGs, and Lightroom always applies it, also with its lens corrections off. `amb_engine::maker_lens` reads it as the photo's built-in correction. The tags are known; the formulas were fitted to where Lightroom's renders of the trial put the picture. Radii are shares of half the sensor picture's diagonal, `out` is the corrected picture, `raw` the one in the file.

| Maker | Where | Formula | Off by (of 1024 px) |
|---|---|---|---|
| Nikon Z | `NEFInfo` (0xc7d5, raw IFD), tag 5: k at 20, 28, 36, zoom z at 64 | raw = out · (1 + k1 out + k2 out² + k3 out³) / (1.0012 · (1 + z)) | 0.2 px (was 16) |
| Olympus | Maker note, `ImageProcessing` 0x150a: k1, k2, k3, s | raw = u · (1 + k1 u² + k2 u⁴ + k3 u⁶), u = s · out | 0.02 (was 0.6, corner 1.2) |
| Panasonic | 0x0119, words of 1/32768: k = 8, 4, 11, scale 5 | out = raw · (1 + k1 raw² + k2 raw⁴ + k3 raw⁶) / (1 + scale) | 0.01 (was 1.3, corner 1.9) |
| Fujifilm | RAF raw IFD 0xf00b: a number we don't know, the radii (× 1 / 0.985), then as many percentages p | raw = out · (1 + p(out) / 100), linear in out² between the radii, zoomed to fill the frame | 0.2, corner 0.8 (was 2 and 11) |

A correction that names its zoom (`Correction::zoom`) gets it, unless filling the frame needs more.

## A profile that doesn't fit the photo

Both readers drop a sample that blanks, mirrors or folds its own picture (`amb_lens::model::sane` and its two siblings). The photo may need more: a lens measured on a small sensor is read past what was measured on a large one, and what two samples make between them neither has. So `LensCorrections::for_image` checks the finished correction on the photo's own frame (`Correction::on_photo`): distortion, colour fringe and vignetting each. Distortion has to move outward from the centre to the corners and the middles of the sides, and may read no further outside the photo than half its long side, at the profile amount when that is above 100. A part that fails is left out, and the profile's name says "this profile doesn't fit this camera's sensor". What a photo carries itself isn't judged. On lensfun's whole database (0.3.4), at crop 1, 1.5 and 2, nothing is left out on a sensor no larger than the measured one.

## Getting the lensfun database

`amb lens fetch` and the editor's Lens Corrections → **Lens database…** download lensfun's database from its own update server (`https://lensfun.github.io/db/`, `version_2.tar.bz2`, about 0.5 MB), as `lensfun-update-data` does, into `~/.local/share/lensfun/updates/version_2` with its `timestamp.txt`. That folder is searched by default (after `AMB_LENSFUN_DB`), and lensfun and darktable read it too. The editor loads it at once, and offers the download once when it opens a photo and finds no lens profiles at all. `--from FILE` installs a copy downloaded by hand. The data is CC BY-SA 3.0; we don't change it (`amb_library::lensdb`).

## Order in the pipeline

On camera RGB, before white balance and the camera matrix, in the sensor's orientation:

1. Vignetting gains: the profile's (×amount), then the manual vignetting.
2. Lateral CA model: auto-estimated, or the profile's.
3. **One** resampling pass (Catmull-Rom). It composes: fill zoom → manual distortion → profile distortion → per-channel CA offsets for red and blue.

Then, in the working space (scene-linear ProPhoto, after Exposure, spot removal and drawing the masks), Defringe; masks with a local Defringe add to it or hold it back ([masks.md](masks.md)). At the very end, the blank areas are painted `blank_fill` (white, as Lightroom shows them; to verify).

Scaling:
- Profile corrections always scale to exactly fill the frame. Adobe's release notes mention profile auto-scaling.
- Manual distortion keeps the profile's scale, so it can leave blanks, unless Constrain Crop is on and the photo has no crop. Constrain Crop then scales the whole chain to fill, as far in as Lightroom's crop goes.

## Profile data: where it comes from (and the legal line)

Resolution order (`amb_lens::resolve`):

1. **The user's Adobe LCP files, matched by `LensProfileFilename`.** Lightroom and Camera Raw installs keep them in `…/Adobe/CameraRaw/LensProfiles/1.0`.
   - We read them in place, the same way RawTherapee does.
   - We never copy, bundle or upload them: they are Adobe content.
   - When present, this is the most faithful option, because it is Lightroom's own profile.
2. **LCP auto-match** by lens and camera names.
3. **lensfun database** (CC BY-SA 3.0), from a system install, `AMB_LENSFUN_DB`, or `--lens-db DIR`.
   - Lensfun calibrations are independent of Adobe's, so results differ a little from Lightroom: their distortion fits and vignetting measurements are not the same.
   - Shipping the database in our installers later is fine. It is data under its own licence: keep the attribution and the CC BY-SA terms for the data files.
4. Nothing: profile corrections are skipped, and `amb render` says so.

The models:
- **lensfun**: Hugin `poly3`/`poly5`/`ptlens` distortion, with r = 1 at half the short side of the calibration sensor. lensfun's centre normalisation is kept. TCA `linear`/`poly3`; vignetting `pa`, with r = 1 at the half diagonal. Calibrations made on another sensor size are rescaled by crop factor.
- **Adobe Camera Model** (LCP): radial k1–k3 plus tangential distortion, with coordinates normalised by the focal length in units of the image's longest side. CA is modelled as red and blue relative to green (scale factor plus polynomial). Vignetting is radial, with the same normalisation.

Interpolation:
- Distortion and CA: linear in focal length between the two nearest calibrations.
- Vignetting: across focal length and aperture (in stops), using the calibration at the nearest focus distance.

## Using it

- `amb lens info photo.nef` shows the lens metadata and which profile it gets, with the interpolated models.
- `amb lens match --camera-make … --lens-model … --focal …` does the same without a file.
- `amb render` resolves the profile whenever the settings enable profile corrections or Remove CA, and prints it.
- Sources: `--lens-db DIR` / `AMB_LENSFUN_DB` for the lensfun database (e.g. a checkout of lensfun's `data/db`, or `lensfun-update-data`); `--lcp-dir DIR` / `AMB_LCP_DIRS` for LCP folders. Adobe's default folders are searched automatically.

Matching (`amb-lens`):
- Lens names are compared by word overlap, after splitting glued EXIF spellings (`EF24-70mm`, `XF35mmF1.4`).
- The focal-length words must agree.
- Small penalties apply for a different aperture, a different lens maker or an incompatible mount.
- With several calibrations, the largest calibration crop factor at or below the camera's is chosen, as lensfun does.

Checked on real raws with the lensfun database:
- D750 + Tamron SP 35mm f/1.8 → `ptlens`.
- EOS R10 + Sigma 150-600 C → the crop-1.613 calibration.
- Both fill the frame and lift the wide-open corner falloff.

## Open questions for the Lightroom trial

- Lightroom fills blank areas with white, as we do (trial: Manual Distortion +100 leaves white edges, `lr-out/4-lens`). Open: does profile auto-scale also zoom *out* when a profile leaves room (barrel lenses)?
- Profile CA: with Remove CA off, does an LCP's CA model still apply? (`profile_tca_always`, default no.)
- Profile amount semantics: linear displacement for distortion and a gain power for vignetting are guesses.
- The Lens Vignetting stops and Midpoint mapping, and the Defringe hue-slider-to-hue mapping and edge width all need fitting.

## Next

- **The rest of the built-in profiles.** The same raws also hold vignetting and colour fringe numbers, and many compacts store theirs elsewhere. Reading these covers lenses that no database has. (DNGs with opcodes are read since 2026-10-12.)
- Transform and Upright: done, a homography in the same resampling pass ([transform.md](transform.md)).
- Fisheye profiles and projection changes.
- Defringe on the GPU. The resample runs on the GPU since 2026-11-29 ([gpu.md](gpu.md), "Stage 0's resample"); on the CPU it is about 1.25 s for 24 MP on 4 cores.
