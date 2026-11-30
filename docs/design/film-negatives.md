# Film negatives

Status: v1 implemented (`crates/amb-engine/src/negative/`), with the paper curve of model v2 (2026-11-23) as an option. It turns a camera scan of a colour or black-and-white negative into a positive, with an auto mode, built-in film stock looks and full manual control. Everything is settable from presets and sidecars.

Lightroom has no negative conversion; photographers buy the Negative Lab Pro plug-in for it. So these settings live in **our own XMP namespace**: `amb:` = `http://ns.ambrotype.org/develop/1.0/`. The URI changes with the product name before the first public release (see legal.md). Lightroom ignores the tags. Whether it keeps them when it rewrites a sidecar (Save Metadata) is still to be checked in the Lightroom trial.

## Settings

| Tag | What it does |
|---|---|
| `amb:NegativeConvert` | Turn the conversion on. |
| `amb:NegativeType` | `color` (default), `bw`, or `positive` for slide film: the same model on log transmittance instead of density, so nothing is inverted; there is no film base, and the levels take out the light's colour (`amb negative analyze --slides`). |
| `amb:NegativeAuto` | **Auto** (default True) measures the levels and midtone for every photo, inside its crop, or the metering area if one is drawn. False uses the stored levels and midtone; missing ones come from the fixed density range below, so every frame of a roll is printed the same way (a frame exposed a stop more prints a stop brighter). |
| `amb:NegativeAutoDensity`, `amb:NegativeAutoGrade` | With Auto (2026-10-31, off by default): **Auto Density** meters the print's brightness only on the parts with detail and pulls it part-way to a typical print; **Auto Grade** measures the contrast there and pulls it part-way to the film's usual range (`amb:NegativeRange`), never narrower than the detail (holds) nor more than twice as wide. See below. |
| `amb:NegativeRange` | With Auto off and no stored levels: green's density range above the base that spans the print (default 1.0, ours). Red and blue keep the share of it measured on the photo. Slides, which have no base, measure their levels instead. |
| `amb:NegativeCastRemoval` | **Cast removal**, 0–100 (default 0): moves the measured levels of red and blue so the frame's greys come out grey, read at five levels instead of assumed at the ends. Stored levels already have it (Freeze, Sync). Does nothing on black-and-white film. |
| `amb:NegativeExpired` | **Expired film**: also matches red and blue to green along the grey axis, at a shadow, a midtone and a highlight level (the crossover). Measured, or stored in `amb:NegativeCrossoverRed/Blue` (three numbers each) by Freeze and Sync. Does nothing on black-and-white film. |
| `amb:FilmStock`, `amb:FilmStockAmount` | The look and its strength (0–100). `amb negative stocks` lists them. |
| `amb:FilmBaseRed/Green/Blue` | Film base (orange mask) transmittance. Picked on the photo (**Pick base**), stored by Freeze, or measured from the whole scan when missing, with Auto on or off. |
| `amb:NegativeDensityLow*/High*` | Per-channel shadow and highlight densities above the base (the levels). |
| `amb:NegativeMeterLeft/Top/Right/Bottom` | The part of the crop Auto measures, as fractions (0 to 1, default the whole crop) of the cropped photo; drawn with **Meter area** in the Film Negative panel (Alt-click: the whole crop again). Only measuring uses it, so it does nothing with Auto off or stored levels. The film base is still measured on the whole scan. It is an axis-aligned box of the cropped photo, so after a straighten or perspective correction it is the box of the straightened photo, not of the raw frame. Like the crop it is kept in the photo's stored orientation, so turning the photo turns the box with it; the editor turns what you draw into that (`meter_area`). Like the crop, it belongs to one photo and is left out of saved presets. |
| `amb:NegativeMidtone` | Which point of the range becomes 18 % grey. |
| `amb:NegativeExposure` | Print exposure in EV. |
| `amb:NegativeContrast` | Paper grade, ±100. |
| `amb:NegativeCyanRed`, `amb:NegativeMagentaGreen`, `amb:NegativeYellowBlue` | Colour balance, ±100. |
| `amb:NegativeToe`, `amb:NegativeShoulder` | Shadow and highlight roll-off, ±100. |
| `amb:NegativeSaturation` | Saturation, ±100. |
| `amb:PaperCurve` | Print on the paper curve (model v2, below) instead of step 4. Off by default, and off converts exactly as before. |
| `amb:Paper` | `glossy-neutral` (default), `matte-neutral` or `warm-fibre`. |
| `amb:PaperGrade` | Grade 0–5 (default 2), fractional allowed. Ignored with split grade. |
| `amb:PaperSplitGrade`, `amb:PaperSoftExposure`, `amb:PaperHardExposure` | Split grade: a grade 0 and a grade 5 exposure, each −3..+3 EV (more = darker). |
| `amb:PaperPreflash` | 0–100 % of the paper's threshold exposure, added everywhere. |

After the conversion, every regular setting works on the **positive**. Temperature/Tint, Exposure, the tone curve, HSL and colour grading behave normally, which avoids the inverted-slider confusion of converting in Lightroom. White balance reads 5500 K / 0 for the balanced conversion and shifts relative to that.

## How it works (model v1, ours)

On camera RGB, after Lens Corrections and before white balance:

1. **Film base:** divide by the base colour, so unexposed film becomes 1, and take density D = −log10(transmittance).
   - Measured on the whole scan, not the crop, since the rebate between frames is usually outside it. It is the median of the brightest 0.3 % of unclipped samples: the rebate if it's in the scan, else the thinnest shadows.
   - **Bare light** (2026-10-28): sprocket holes, or a gap between film and holder, can be brighter than the base without clipping. Film can't be brighter than its base, so the brightest area counts as bare light when a flat area at least 0.1 D denser in every channel lies along most of its edge (holes sit inside the rebate), and, on colour film, that area is orange against it (0.2 D denser in blue than in red). The base is then that area. A dark picture edge beside the rebate is neither all around it nor orange against it.
2. **Levels:** per channel, map D_low → 0 (deepest shadow) and D_high → 1 (brightest highlight).
   - Auto uses the 0.2 % and 99.8 % percentiles inside the crop, ignoring a 5 % border for the film holder. Crop to frame first, so the holder and rebate don't count.
   - Auto off without stored levels: D_low = 0.05 and green's D_high = 0.05 + the density range, with the midtone in the middle of the range (ours). Red and blue get the share of that range they have on the photo: on the scans we tried, blue spans only 0.2–0.5 of green's range, so a fixed share for every film turned prints yellow. The idea of a fixed range with Auto off comes from negaflow ([research/16](../research/16-film-scan-apps-survey.md)).
   - **Expired film** reads the grey axis at three levels of green (0.25, 0.5, 0.75, each ±0.15): the most common colour of the pixels there, as (red − green, blue − green). Each of red and blue then gets a curve through those points and the ends (0 and 1 stay put), so its neutral lands on green's, within ±0.18 and always rising. Faded film is usually off in an S, too dense in the shadows and too thin in the highlights, which one midtone bend can't fix.
   - This removes the orange mask's colour and balances the dye layers. It assumes the deepest shadows and brightest highlights are close to neutral, which is true of most scenes; when it isn't (a sunset, a lamp), Cast removal helps, or freeze good values from another frame.
   - **Auto Density and Auto Grade** (2026-10-31, ours, after the published idea of metering on detail: US 5,724,456 and US 4,731,671, both expired). A block has detail when its density differs from its four neighbours' by at least 0.02 D on average and it is in the busier half of the frame; with fewer than 5 % such blocks nothing changes. Auto Density: the midtone is the detail's median, moved 70 % of the way from the fixed midtone. Auto Grade: per layer, the levels are the detail's 0.5 % and 99.5 % percentiles, widened or narrowed about their middle so green's range moves 60 % of the way from `amb:NegativeRange` to the measured one, kept between the measured range and twice it. On test scenes: the same subject under a small or a large sky moved 3.65 stops with plain Auto and 0 with Auto Density; a foggy frame's texture went from 3.97 stops to 2.03 with Auto Grade. Not yet tried on real scans.
   - **Cast removal** (2026-10-29, ours) reads the greys at five levels of green (0.15 to 0.85, each ±0.08). At each, the colours that at least 3 % of its pixels share are candidates. The greys are the straight line (a lift and a slope per layer against green) that the most pixels' candidates agree with, within 0.04: greys of one cast line up, a coloured sky sits off the line at its own level. The levels of red and blue then move by the slider's share of that line. With fewer than two agreeing levels, or greys covering under 10 % of the frame (a night scene), nothing changes. The idea of balancing along the greys comes from NegPy ([research/16](../research/16-film-scan-apps-survey.md)).
3. **Film stock look**, in these normalised log units:
   - per-channel contrast (colour crossover)
   - dye crosstalk
   - shadow and highlight tints
   - saturation
   - or a black-and-white channel mix

   It is blended by the stock amount.
4. **Back to scene-linear:** the midtone lands on 18 % grey, over a scene range of 2.2 decades × contrast. Toe and shoulder compress the ends.

Based on the published idea of darktable's `negadoctor` (density, Dmin, paper response), written from scratch. All constants are in the `negative` section of `amb calibration defaults`.

## Paper curve (model v2, ours)

With `amb:PaperCurve` on, step 4 prints on a modelled paper instead (`crates/amb-engine/src/negative/paper.rs`). Steps 1–3 are unchanged.

1. **Print exposure.** Per channel, e = (v − midtone) × 1.0 decade × stock contrast × 2^(Contrast/100), with Toe and Shoulder bending it as in v1, plus Print exposure × log10 2. The paper's log exposure is x = x_mid − e: a brighter scene part lets less light through the negative. The 1.0 decade is ours, so a normal negative fits grade 2.
2. **The paper's curve** is a logistic in density, a toe, a straight line and a shoulder:
   D(x) = Dmin + (Dmax − Dmin) / (1 + e^(−g·x)).
   The slope g is solved so the curve's **ISO R** is the grade's: 100 × the log-exposure range between Dmin + 0.04 (the threshold) and Dmin + 0.9 × (Dmax − Dmin). That gives g = (logit 0.9 − logit(0.04 / (Dmax − Dmin))) / (R / 100). x_mid is where the plain print has reflectance 0.18.
3. **Output:** the print's reflectance against paper white, R = 10^−(D − Dmin): paper white is 1.0, the print's mid-grey 0.18, the deepest black 10^−(Dmax − Dmin).
4. **Split grade:** two emulsions, grade 0 and grade 5, each shifted by its exposure (EV × log10 2). The density is their mean, so the print still reaches Dmax, and with both exposures at 0 its contrast lies between grade 0's and grade 5's. More soft exposure darkens mostly the highlights, more hard exposure the shadows.
5. **Preflash:** H_total = H + p × H_threshold, per emulsion (H_threshold gives Dmin + 0.04). It adds tone to the lightest parts and leaves the shadows, where H is far larger, as they were.
6. **Colour** uses the same curve per channel, as colour paper does. On black-and-white prints a paper's image tone adds density per channel, growing with density (warm fibre: red −0.02, green +0.01, blue +0.06 at Dmax).

| Grade | 0 | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| ISO R | 140 | 120 | 100 | 80 | 60 | 40 |

| Paper | Dmax | Dmin | Image tone |
|---|---|---|---|
| `glossy-neutral` | 2.10 | 0.05 | neutral |
| `matte-neutral` | 1.60 | 0.07 | neutral |
| `warm-fibre` | 2.00 | 0.06 | warm (B&W only) |

**No base look after a print.** Every other raw gets our base look (a filmic S) after the conversion. A print is already display-referred: its curve has its own toe and shoulder, and a second S on top would double them. So with the paper curve on, the base look is linear (`DevelopSettings::paper_print`, used by the CPU render and the GPU preview's plan alike). Exposure, the tone curve, HSL and the rest still work on the print's values.

What is ours: the logistic form, the grade table (from the ranges paper datasheets commonly print), the 1.0-decade negative range, split grade as a mean of two emulsions, and the three papers, which are generic and match no product. Curves fitted from public datasheets are still to do ([GAPS.md](../GAPS.md)).

## Fade Restoration (ours)

For a faded print or slide, scanned or photographed (usually a JPEG or TIFF): `amb:FadeRestore` (0-100, 0 off), in the Film tab's Film Negative panel. It runs on camera RGB right after a negative conversion (if one ran), in `crates/amb-engine/src/fade.rs`.

1. Measured inside the crop, on a copy averaged to about 250,000 samples (`FADE_SAMPLES`), leaving out 3 % at each edge (`border`) for a print's border or a slide's mount.
2. Per channel, in log10 of linear: the 0.2 % and 99.8 % percentiles are its black and white (`low_pct`, `high_pct`). A channel spanning under 0.05 decades is left alone, and then no saturation is given back.
3. Each channel is stretched between them to t in 0..1; red's and blue's midtones are bent to green's by a gamma kept within 0.8-1.25 (`gamma_min`, `gamma_max`). The midtone is the median of t over the least coloured quarter of the samples (`neutral_share`, colour = max − min of t): a fade casts everything alike, so these are still the scene's greys, and a pink blanket stays pink. The levels themselves assume the darkest and brightest parts are near neutral.
4. t^gamma goes back to linear between 0.004 and 0.90 (`black`, `white`), straight in log, so a fade that squeezed the density range evenly comes back exactly.
5. A quarter more saturation around each pixel's grey (`saturation`), then the result is mixed with the photo by the amount.

On a raw it runs on camera RGB before white balance, so set the white balance after restoring; JPEG and TIFF scans, already balanced, are the main use.

A region render takes the measurement from the whole photo's (`Globals`). On a synthetic print faded in log (blacks to 0.08, white to 0.6, red and blue unevenly, 40 % of the colour gone) the mean log error to the original falls from 0.60 to 0.024. Not yet tried on real faded prints. All constants are in the `fade` section of `amb calibration defaults`.

## Tried on real scans (2026-10-28)

Eight frames from the BlueNeg dataset ([research/16](../research/16-film-scan-apps-survey.md) has the source): four from a Fuji 400 roll, four from a Kodak Gold 100 roll whose blue layer has faded, scanned on a Plustek OpticFilm 8200i to 16-bit DNGs, with the lab prints of the time to compare.

- The DNGs open and convert; a 68 MP frame takes about 23 s to render from the command line.
- The scans are cropped to the picture, so there is no rebate: the base is the thinnest shadow.
- **Auto** gives a usable picture on every frame, a little cooler and more contrasty than the old prints (which have yellowed).
- **Sync negative roll** is better than Auto on the night frame (a black sky instead of grey) and keeps a roll alike.
- **Fixed range** first came out strongly yellow: one share per layer for all films was wrong. With the shares measured per photo it is usable, with a slight green-cyan tint on some daylight frames that Sync or the colour balance sliders take out.
- **Cast removal** (2026-10-29), on two frames downloaded again: on the daylight airport frame it warms the bluish Auto result toward the lab print (pink clouds); the night frame has too few greys, so it is left as it was (without that check it turned the black sky green). A synthetic sunset (greys under an orange sky) goes from a strong cast to none.
- **Expired film** first did almost nothing: one midtone bend, clamped, matching the layers' average. Matching red and blue to green at three levels takes out the blue-purple shadows and yellow-green sky of the faded roll, and leaves the intact roll almost as it was.

## Film stocks

The stocks are our own looks:
- **Colour:** Neutral, Warm Portrait 400, Pastel Portrait 160, Vivid 100, Golden 200, Everyday 400, Cinema Tungsten 500T, Cinema Daylight 50D.
- **B&W:** Classic 400, Fine 100, High Contrast, Red Filter, Orthochromatic.

Each stock brings its grain and glow: picking one (`set_film_stock`, or `set_param amb:FilmStock`) also sets `GrainAmount`, `GrainSize`, `GrainFrequency`, `amb:Halation`, `amb:Bloom` and `amb:GrainFilm` from its row in `TEXTURES` (`crates/amb-presets/src/stocks.rs`; `amb negative stocks` lists them). The values are ours, set by each stock's character. Cinema Tungsten 500T glows most (halation 30); the B&W stocks have no halation, which is the red-layer glow of colour film. Picking a stock replaces hand-set grain and glow. Presets and sidecars that store `amb:FilmStock` keep their own grain and glow.

They are described by character and **named generically on purpose**: no manufacturer trademarks, and no claim to match a specific film. Measured stock profiles (from scans of real film shot with a reference target) could be added later as data.

## Workflow

```sh
amb testimage negative neg.dng                       # a synthetic scanned negative to try it on
amb render scan.dng out.jpg --preset auto-neg.xmp    # preset with amb:NegativeConvert=True (+ amb:FilmStock)
amb negative analyze frame01.nef frame02.nef … --out roll.xmp   # the "Auto" button, frozen: roll median
amb render frame05.nef out.jpg --preset roll.xmp     # same base/levels for the whole roll
amb negative stocks                                  # list the looks
```

- `amb edit` / the AI protocol set any `amb:` setting like a Camera Raw one, with validation and clamping (`set_param amb:FilmStock vivid-100`).
- In the editor, Film Negative → **Pick base**: click the clear film between frames (before Crop to frame, or with the crop off). Alt-click measures it from the scan again. To give a roll one base: pick it on one frame, Copy settings, then Paste settings → Film negative on the others (Auto stays on, so each frame keeps its own levels).
- In the editor, Film Negative → **Crop to frame** crops away the rebate and the holder's edges (`negative::detect_frame`: border is near the film base, nearly black or clipped; each side moves in while most of its row or column is border, plus 0.5 % for the soft edge). **Freeze** stores the analysis the open frame shows now, with Auto off (one undo step). In the library, **Sync negative roll…** analyses the selected frames as Auto would (each with its crop and any picked base) and gives them one conversion (`amb_ops::negative::roll`; `amb negative sync` does the same, `amb negative analyze` gives raws without sidecars the median). It asks how:
  - **Scenes** (on): frames are grouped by the colour of their light, read as the red and blue highlight levels against green (log ratios within 0.2). Each group gets its own median. On the BlueNeg test, one Yokohama roll stays one scene, and Hong Kong by day and Disney at night split.
  - **Odd frames** (on): a frame whose levels sit more than 0.35 density (about two stops) from its group's baseline keeps its own analysis.
  - **Baseline**: the frame in focus in the library, if it is among the selected, is its group's baseline instead of the median.
  - **Own brightness** ("lock bounds"): frames share the base and levels, each keeps its own midtone.

  These rules and numbers are ours.

## Splitting a scan into frames

A half-frame pair or a strip shot in one go becomes one photo per frame (2026-11-30; `negative/frames.rs`, `amb_ops::frames`, Film Negative → Split into frames…, `amb negative split`).

- **Border** is `detect_frame`'s: a block of the scan (about 250 000 blocks) is border when it is near the film base, nearly black or clipped (`negative/frame.rs`, `Border`). The rebate along the long sides is trimmed first, then each column (row, for a tall scan) along the long side gets the share of it that is border. A run of columns at least 85 % border (`GAP_SHARE`) is a gap; a run at either end is the scan's edge, not a gap.
- **Half-frame:** the gap nearest the middle, searched in the middle 30 % of the long side (`HALF_SEARCH`); with none, the exact middle. Two frames, each trimmed on its short sides as `detect_frame` trims.
- **Strip:** with the count known, frames are placed at an even pitch (frame plus gap) fitted by least squares to the gaps found, each gap taken to be the nearest of the count's gaps, so a faint gap (the photo running into it) does not lose a frame. Without it, the count is the content's length plus a gap over the median spacing of the gaps found (at least one more than the gaps; one gap makes two frames, none one). A frame that is over 90 % border (`UNEXPOSED`) is an unexposed end and is dropped.
- **The edit:** crops are fractions of the scan as stored, found on the 1600 px copy a render measures on, and written as `HasCrop` and `CropLeft/Top/Right/Bottom` (angle 0). The photo gets frame 1, each other frame a virtual copy with the photo's edit and keywords. A photo that is a virtual copy, or has copies, is refused. The editor makes the copies from the open edit (unsaved steps included) and crops the open photo as one undo step.
- **Not done:** a frame tilted in the holder (the crop has no angle yet), and frames the gaps of which are not at the border colour (a holder with a bright bar).
## Flat-field (ours, 2026-11-30)

A copy stand or light panel is brighter in the middle, and a lens vignettes. Shoot the bare light (no film), and `amb flatfield make` (or Film Negative → Scan → Flat-field → Make from a shot…) measures it: the shot is decoded to sensor-linear light, averaged into a grid of 64 cells on the long side (by area, so each cell's centre is exact), blurred once over the inner cells, and each cell's gain is the brightest cell's value over its own, per channel, at most 8. A shot whose brightest cell averages under 0.05 is too dark, and one with more than a tenth of its cells over 0.98 is clipped; both are refused in words (`flat_field.rs`: `MIN_LEVEL`, `CLIP_LEVEL`, `CLIP_SHARE`, `MAX_GAIN`).

The profile is JSON (`version`, grid `width` and `height`, `gains`) in the config folder's `flat-fields/`; `amb:FlatField` holds its path, like `amb:LUT`. The engine applies it first, to the camera RGB of the whole sensor, before Lens Corrections, the crop and the conversion, so it works on any scan. Between cells the light (1 / gain) is interpolated, and past the outer cell centres it continues the last two cells' line; the grid is laid over the whole frame in fractions, so a small preview copy, a region render and the full render agree (tests: a vignetted light comes out within 1 %, a region equals the full render). A profile that can't be read is reported like a missing LUT.

## Channel bleed (ours, 2026-11-30)

A scan's dye layers and filters cross-talk: a saturated green leaves a trace in the red record. That crosstalk adds in density, so six settings (`amb:BleedRG`, `RB`, `GR`, `GB`, `BR`, `BG`, percent, −50 to 50, default 0) act on the densities D = −log10(T / base): `D_r' = D_r − (RG·D_g + RB·D_b) / 100`, and likewise for green and blue (`negative/bleed.rs`). The first letter is the layer corrected, the second the one that bleeds into it. The diagonal is implied (1), so the film base (D = 0) stays the base. The matrix runs in the conversion (`Conversion::apply`, before the levels) and in the density samples the analysis measures (`samples_grid`), so Auto's levels, cast removal and crossover see the corrected densities. With every term 0 nothing runs and the bytes are the same. Slides have no bleed. Stored levels (Auto off) belong to the bleed they were measured with: change the bleed, then freeze again.

There is no per-film table of terms and no measuring from a colour chart yet: we have no measured data ([GAPS.md](../GAPS.md)).

## Darkroom aids

Readouts that tell you what a scan holds, so you can fix the scan before the print (`negative/readout.rs`, `pipeline::negative_readout`; the editor's `negative_readout` reads the session's preview-size copy, never the full raw).

- **Range and clipping** (2026-11-24): the Conversion section shows each layer's range, the levels' high minus low in density decades, and the share of the metered scan with any layer at 0.995 of the sensor's white (`SCAN_CLIP`). The share is counted on the scan block-averaged to about 250 000 samples, inside the metering box if one is drawn. Above 0.5 % it turns to the warning colour: rescan a stop darker, or lower the scanner's exposure. `amb negative analyze` prints both per frame.
- **Density and zone under the pointer** (2026-11-24): density is the mean over a 5 × 5 block of −log10(T / base), per layer. The zone is the printed value's: the converted block's mean (the mean of its layers) in linear light, zone = clamp(round(log2(L / 0.18)) + 5, 0, 10). One stop per zone, V is 18 % grey (Ansel Adams' zone system). The editor asks when the pointer has rested 120 ms on the photo in the Film task; it does not while zoomed in, split or picking. `amb negative probe FILE --at X,Y` reads the sidecar and develops a 1024-pixel copy.
- **Zone overlay** (2026-11-24, any photo): View → Zone overlay (Shift+Z) paints the preview, in the page, by each pixel's zone: its luma, to linear light by the inverse sRGB curve, to a zone as above, in a fixed 11-colour ramp (`ZONE_COLOURS`, dark blue through grey at V to red at X). It reads the preview, not the raw, so on a negative it shows the print as converted. Not saved.
- **Test strip** (2026-11-24): the photo cut into 7 vertical bands, left to right, each rendered with the print's exposure a third of a stop apart, centred on the current value and held to the registry's range (steps past the range are dropped). The exposure is `amb:PaperSoftExposure` with the paper curve and split grade on (more is darker), else `amb:NegativeExposure` with the conversion on, else `Exposure2012`; `--setting` steps another number. Each band is a cell that carries its setting's new value; the editor applies it as one undo step. Film Negative → Test strip…, the `test-strip` key action, `amb negative strip FILE --out SHEET.png` (`amb_ops::darkroom::test_strip`, `ui/develop/print-aids.js`).
- **Ring-around** (2026-11-24, converted negatives only): a 3 × 3 sheet of whole prints with a 4 px gap, 400 px cells: the middle as now, going round from the top left a step (15 slider units) more red, yellow, green, then darker, more cyan, blue, magenta, then lighter (a third of a stop). Positive Cyan/Red, Magenta/Green and Yellow/Blue are more red, green and blue; yellow, cyan and magenta are the negative side. Lighter and darker move the exposure setting above, the right way round for each (paper's Soft exposure is the other way). Film Negative → Ring-around…, the `ring-around` key action, `amb negative ring FILE --out SHEET.png` (`amb_ops::darkroom::ring_around`).
- **Place a spot in a zone** (2026-11-24, any photo): right-click the photo → Place this spot in a zone…, then a zone 0 to X. The photo is rendered at 512 px (`PLACE_SIZE`); the spot is the mean of the 5 × 5 block (`PROBE_BLOCK`) at the click, its 8-bit sRGB luma to linear light as the zone overlay reads it, and its zone is log2(L / 0.18) + 5, not rounded. The exposure (the strip's setting, or `--setting`) is searched inside its registry range, in the direction that prints lighter: the end of the range that moves the zone towards the target brackets it, then false position, until the spot is within 0.1 zone (`ZONE_TOLERANCE`) or after 10 renders (`MAX_RENDERS`). The pipeline's tone curve is not one stop per zone (a 3 % grey takes about 2 stops to go from II to V; highlights take more), which is why it measures instead of computing. If the range ends short, the end value is used and `reached` is false. Nothing is saved: the editor applies `changes` as one undo step. `amb negative place FILE --at X,Y --zone N` (`amb_ops::darkroom::place_in_zone`).
- **Peek at the negative** (2026-11-24, converted negatives): Shift+N, View → Peek at Negative, or the Peek button in the Film Negative panel shows the scan as it is. The session turns `amb:NegativeConvert` off in the one place renders take their settings (`effective_settings`: preview, 100 % view and its draft), so no render path differs; nothing is saved, no undo step, and a new photo starts with it off.
- **Pick Better** (2026-11-26, any photo): two whole prints side by side (600 px each, a 4 px gap), the setting a step down (A) and up (B), held to its range. The first step is 2/3 stop for the exposure settings, else a tenth of the registry range. The editor runs the rounds: each pick takes that print's value and halves the step; after three picks, or Same, the next setting (`pick_settings`: the exposure, then `amb:NegativeContrast` and the three colour balances on a converted negative; `Exposure2012`, `Contrast2012`, `Highlights2012`, `Shadows2012`, `Vibrance` otherwise). Later rounds print with the earlier picks in. Done applies every moved setting as one undo step. `amb negative pick FILE --out SHEET.png` (`amb_ops::darkroom::pick_pair`, `ui/develop/pick-better.js`).
- **Step wedge** (2026-11-26, converted negatives): a Stouffer-style transmission wedge, 21 steps at 0.05 + 0.15·i density over the film base, printed through the photo's own conversion. The photo's analysis (film base, levels, midtone, crossover) is measured on a 1024 px copy as a render measures it (`pipeline::negative_analysis`), then stored as settings with Auto off (`amb_ops::negative::frozen`), so the wedge is printed with them and never measured itself; Auto Density, Auto Grade, the metering box and cast removal then do nothing. Each patch's camera RGB is the base × 10^−D, on a synthetic image with the photo's matrices and white. Only the print's settings are kept (`amb:Negative*`, `amb:Paper*`, `amb:FilmBase*`, `amb:FilmStock*`, white balance): crop, geometry, masks and grain belong to the photo. Denser steps print lighter, as in the enlarger. A step is marked white when the middle half of its patch averages 254 or more in every channel, black at 1 or less. `amb negative wedge FILE --out SHEET.png` (`amb_ops::darkroom::step_wedge`).

## Next

The Film lab track in [ROADMAP.md](../ROADMAP.md) has the order. In short:

- Per-film layer shares for Auto off (now one set for every colour film).
- Scan quality helpers: straight scratches and an infrared channel for dust (specks and hairs are found since 2026-10-29: [dust.md](dust.md)).
- Measured stock profiles, and a way for users to share them as data.
- Paper curves fitted from public datasheets.
