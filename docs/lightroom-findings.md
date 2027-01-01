# What Lightroom does, what we had, what we do now

Everything the Lightroom Classic 16.0.1 trial (2026-12-02 to 12-07) taught us, by setting. The trial is over and the renders it left are on one computer, so this page must be enough without them. It says **what** Lightroom does, in numbers; [lightroom-trial-plan.md](lightroom-trial-plan.md) §6 Results says how each was measured and which tests hold it, and [GAPS.md](GAPS.md) what is still off.

**How to read it.**
- Everything is black-box measurement ([legal.md](legal.md)): our own charts and raws in, pixels out.
- An error is ΔE00 against Lightroom's render, "median / 95th percentile"; "adds" is the part the setting itself brings. The target is under 2 / 5. "Gain" is how much of Lightroom's change ours makes (1 is the same).
- "Encoded" is the sRGB curve on linear ProPhoto values, unless a row says otherwise. Sizes are in pixels of the photo named.
- `amb testimage ramp chart.dng` (or `colorchecker`, `hue`, `edges`, `flat`, `noise`, `lights`, `keystone`) makes the charts again. Lightroom renders them with the straight tone curve they embed; a raw gets Adobe Standard.
- When an item is fitted, change its row here in the same commit.

## The photo before any setting

| What | Before | Lightroom (measured) | Now |
|---|---|---|---|
| Base tone curve of a raw | A placeholder, 0.7 to 2 stops darker: 7–12 / 11–29 | One curve for all ten cameras (Adobe Standard), given an exposure per camera | Fitted: 0.8–1.5 / 2–4 on seven raws. `crates/amb-engine/src/base_curve.rs` |
| Exposure per camera (stops) | None | E-M1 II +0.65, GH5 +0.13, Z 6 +0.13, A7 III +0.07, a6400 +0.06, 90D −0.03, R6 −0.04, 5D IV −0.06, X-T3 −0.13, K-1 −0.69 | The same. `crates/amb-engine/data/camera-colour.json` |
| A DNG's embedded curve | Ignored | Used when its profile is | Used: charts 0.25–0.54 / 0.6–1.4 (were 2.2–7.4 / 9–10) |
| A Panasonic raw's frame | The whole 4:3 sensor | The crop the raw carries (3:2) | The same, within 1 px |
| Each camera's colour | The matrix our raw reader has: baselines 0.9–2.0 / 2.3–6.6 | Adobe Standard: two colour matrices, two forward matrices and one look for all cameras, below. Camera Matching profiles differ from it by 1.9–3.4 / 4–8 | Fitted: 0.45–1.4 / 1.1–5.5. `camera_colour.rs` |
| White balance away from As Shot | The white adapted (Bradford), green's gain 1: 1.7–6.0 / 3.8–7.3 over the steps | The camera's own channels scaled, the smallest gain exactly 1, then the forward matrix. On a ProPhoto DNG (R, G, B on grey): 2500 K 1.00, 1.43, 3.86; 4500 K 1.00, 1.06, 1.13; 10000 K 1.87, 1.82, 1.00; 15000 K 2.19, 2.14, 1.00; Tint −100 1.32, 1.87, 1.00; Tint +100 1.37, 1.00, 1.48 (at 5500 K) | The same: 0.9–1.7 / 2.8–4.0; grey ramps 3–10 → 0.4–0.8 |
| Adobe's raw looks (Adobe Color, …) | Not rendered: 1.6 / 3.6 (Color), 2.9 / 5.6 (Landscape), 3.0 / 5.0 (Neutral), 1.2 / 2.9 (Portrait), 2.9 / 5.2 (Vivid), 1.5 / 3.8 (Monochrome, as plain black and white) | The same on every camera: a hue, saturation and value table after Adobe Standard's, and a tone curve of their own | 1.0 / 3.0, 1.3 / 3.7, 0.9 / 2.6, 1.0 / 2.8, 1.2 / 3.5, 0.4 / 2.0: the base's own error. `looks.rs`, `data/looks.json` |
| Camera Matching profiles | Not rendered: 1.8–3.5 / 5.1–8.0 | Each camera's own: one fitted on other cameras is worse than none | 0.9–1.6 / 2.8–4.9 on the six cameras rendered |
| White balance in kelvin | – | Our 17 known white points (1800 to 20000 K) read the same, within its 50 K rounding; tint ±30 per 0.01 off the locus | The same. As Shot within 2 % on the ten cameras (four were 220–460 K apart) |

**Colour before any setting.** Camera values → divided by the white (scaled so the smallest gain is 1) → forward matrix, mixed between illuminant A and D65 by 1/T → exposure → the look → the base curve. The look is a table in HSV of linear ProPhoto, the same for all ten cameras. Its shape: every colour loses 6 to 23 % of its saturation, most the yellow-greens (hues 45° to 90°: × 0.77 to 0.9) and least the greens, cyans and blues (× 0.9 to 0.95); pale yellows and greens turn up to 6° one way and pale reds and magentas up to 7° the other, strong cyans and blues 2 to 4° back; strong yellow-greens get up to 10 % brighter. The numbers, with each camera's matrices, are in `crates/amb-engine/data/camera-colour.json`.

## Tone

| Setting | Before | Lightroom (measured) | Now |
|---|---|---|---|
| Exposure | Fitted earlier; clipped highlights up to 32 off in the worst 5 % when darkened | – | Within 0.02 encoded from −4 to +4 EV. Darkened clipped highlights 0.7–5.0 in the worst 5 %, the same as with no edit: they were off because the pictures didn't line up and the base curve differed |
| Contrast | Gain 0.62 on the old curve | – | Gain 0.95, adds 1.5 / 3.5; left as it was |
| Highlights | 1.33 times too strong: 0.65 / 3.3 | – | Strength 0.19 at ±100: 0.61 / 2.9, gain 1.02 |
| Shadows | 1.43 times too strong: 1.05 / 4.5 | – | Strength 0.175 at ±100: 0.79 / 3.0, gain 1.00 |
| Whites | Gain 0.35: 8.3 / 9.5 | +100 sends the photo's own highlights to white (from encoded 0.5 to 0.85 by photo, 0.62 on the ramp); −100 brings the top down about 0.1 on every photo | The median of ten raws as a table: 0.28 / 1.2. It doesn't adapt to the photo |
| Blacks | Gain 0.19: 9.0 / 13 | The same on every photo: −100 sends encoded 0.2 to black, +100 lifts black to about 0.1 | The same, as a table: 0.74 / 2.1. `crates/amb-engine/data/whites-blacks.json` |
| Point curve | Right already | Acts on encoded ProPhoto channels; R, G and B curves are read only as a set of four with the master | Within 0.004. Through many points Lightroom's curve isn't our spline |
| Contrast presets of the curve | – | Medium 0,0 32,22 64,56 128,128 192,196 255,255; Strong 0,0 32,16 64,50 128,128 192,202 255,255 | Not offered |
| Refine Saturation | Not read | 100: the curve per channel. 0: all three channels move by one step, the curve's moves weighted 0.30, 0.59, 0.11. Between: a straight blend | The same: 0.14–0.43 / 1.0–1.2 |
| Parametric curve | Half as strong, stopped at its region: up to 0.11 off; then a bell per region, 0.004–0.015 but 0.026 with a split moved | Shadows stops dead at the midtone split and Highlights starts there; Darks and Lights reach from black to white (peaks 0.22 and 0.25 at default). The midtone split keeps 10 away from the two others: shadow split 70 ends Shadows at 65, highlight split 30 starts Highlights at 35. Highlights is Shadows turned round | The same shapes (`Region` in `tone.rs`): 0.002–0.007 at default, 0.007 with a split moved |
| Auto | Highlights and Shadows the wrong way | Below | Mean gap: Exposure 0.23, Contrast 0.8, Highlights 5.8, Shadows 6.1, Whites 7.5, Blacks 9.8, Vibrance 0.9 |
| HDR editing on (16-bit export) | Not built | Darker: the ramp's mean goes from 0.34 to 0.25; `SDRBrightness` acts, `SDRBlend` doesn't | Not built |

**Auto's values** on the ten raws. It never sets white balance, Texture, Clarity or Dehaze. Auto white balance is its own button.

| Raw | Exposure | Contrast | Highlights | Shadows | Whites | Blacks | Vibrance | Saturation | Auto white balance |
|---|---|---|---|---|---|---|---|---|---|
| GH5 (1516) | +0.68 | +5 | −53 | +41 | +13 | −9 | +15 | +1 | 5500 K, +4 |
| E-M1 II (1993) | +0.44 | +7 | −54 | +38 | +50 | −11 | +15 | +1 | 3000 K, +6 |
| A7 III (2414) | −0.60 | +7 | −53 | +33 | +14 | −28 | +15 | +2 | 5700 K, +9 |
| K-1 (2469) | +0.16 | +7 | −61 | +51 | +46 | −23 | +13 | −1 | 7500 K, +3 |
| X-T3 (2783) | −0.43 | +6 | −68 | +54 | +11 | −12 | +13 | −1 | 5400 K, +30 |
| a6400 (3151) | −0.11 | +7 | −59 | +38 | +19 | −36 | +12 | −3 | 7500 K, +15 |
| Z 6 (3581) | −0.12 | +7 | −64 | +39 | +22 | −17 | +15 | −3 | 2850 K, 0 |
| 90D (4650) | +0.22 | +6 | −74 | +51 | +11 | −23 | +13 | −2 | 7500 K, +18 |
| R6 (4662) | +0.56 | +5 | −52 | +38 | +10 | −19 | +15 | −2 | 4550 K, +1 |
| 5D IV (983) | +0.14 | +5 | −62 | +50 | +5 | −17 | +15 | −1 | 6350 K, +7 |

## Colour

| Setting | Before | Lightroom (measured) | Now |
|---|---|---|---|
| White balance presets | Rendered As Shot | Fixed numbers on every camera: Daylight 5500 K +10, Cloudy 6500 +10, Shade 7500 +10, Tungsten 2850 0, Fluorescent 3800 +21, Flash 5500 0. A Temperature in the file wins over the name | The same. `amb_presets::white_balance` |
| Temperature, Tint | Right strength | – | Gain 1.02–1.15; adds 1.5–2.3 near daylight, 3.6–5.6 at the ends (the camera's colour) |
| Saturation | OkLab chroma: 2.7 / 4.9, gain 1.16 | Scales the distance from the luminance (0.288 R + 0.712 G, linear ProPhoto) by 1 + slider, before the raw's tone curve | The same: 0.02 / 0.5 on the chart; on raws −100 is 0.7–1.8 off Lightroom's render (was 6.7), gain 0.83–0.95 |
| Vibrance | A third as strong: 10–12 / 14 added at ±100 on raws | Another shape: by value and saturation; + holds back on skin, hues 0° to 43°. After Saturation, before the tone curve | A table (below): 0.27–0.5 / 1.3 on the chart; on raws 2.9 / 5.8 at +100 (gain 1.08), 6.0 / 9.0 at −100 (gain 0.85), most of it the base colour's own difference |
| HSL bands | OkLCh bands at guessed hues: Purple 6–8 / 15–34, the others under 2.2 / 8 | Bands at 0, 30, 55, 95, 160, 230, 275 and 330° of linear ProPhoto's hue, a smoothstep between two; before the tone curve | The same: worst step on the chart 2.7 p95, gain 0.88–1.3; on raws the worst p95 fell from 30–40 to 17–22, the usual one is 0.3 |
| Color Grading, split toning | OkLab wheels: 4–8 / 10–15, gain 0.09–0.5 | One curve per channel in linear ProPhoto; formulas in §6 Results 6b | The same: 0.02–0.5 median, gain 0.98–1.02. `crates/amb-engine/src/grading.rs` |
| Calibration, Hue and Saturation | Turned about grey in ProPhoto: 1.6–3.3 / 3.1–7.6 at ±100 on raws, saturation up at 0.4 of Lightroom's | One matrix per slider on scene-linear ProPhoto, before the base look, proportional to the slider, white kept. On the charts, at +100: Hue moves 0.33 of a primary to the next one and takes 0.33 from the other; Saturation takes 0.40 of it out of the other two. On raws the same with primaries [1.57 −0.27 −0.30; −0.38 1.70 −0.32; −0.42 −0.29 1.70] (columns) | 1.1–1.8 / 2.4–4.5; charts 0.5–0.7 (setting adds 0.03–0.2). `crates/amb-engine/src/primaries.rs` |
| Calibration, Shadow Tint | Green ∓0.35 stops in the shadows: 3.5 / 5.8 at ±100 | The photo's black raised per channel: x − a·x/(x + 0.045) in scene light, a at +100 0.022 in green and 0.005 in red, at −100 0.019 in red and 0.023 in blue; half at 50. a differs 2–3 times between photos (0.011 to 0.04), and is 0 on a linear DNG | The same, one a for all photos: 2.2 / 4.3 |
| B&W mix | 5.8 / 25, gain 0.88 | A grey by hue: value × (1 − S × table); the mix adds S × gain × slider^power per band, with a soft toe at black | The same: 0.46 / 3.7, gain 0.98–1.02 |
| Point Color | Not built | Works on the hue, saturation and brightness of linear ProPhoto; rule and fall-offs below | Adds 0.01 / 0.02–0.56, gain 0.99–1.07 (not rendered, it missed up to 9 p95) |

**The colour sliders' rule** (fitted on 864 chart colours and 30,000 pixels of ten raws; hue, saturation S and value V of linear ProPhoto, before the raw's tone curve; the order is bands, Saturation, Vibrance):

- **Hue ±100** turns a band 0.9 of the way to the next or previous band's centre, at least 30°.
- **A band's Saturation −** scales the colour round (highest + lowest) / 2. **+** raises 1 − S to the power 1 / (1 − k), k = 0.375 × (1 + 0.197 S²) × V^−0.198 at 100.
- **A band's Luminance and Vibrance** change the highest and the lowest channel by a table over V (0.03 to 1) and S (0 to 1), at −100, −50, 50 and 100: `RESPONSE` in `crates/amb-engine/src/mixer.rs`.
- **Vibrance +** holds back 0.64 − 0.28 × slider of itself on hues 0° to 43°, fading out to 300° and 60°.
- **B&W:** the grey of a full colour every 10° of hue is `GREY` (0.72 of its value lost at red, 0.04 at yellow, 0.23 at green, 0.43 at cyan, 0.92 at blue, 0.8 at magenta). The bands' gain and power are `GREY_MIX`.

## Presence, effects, detail

| Setting | Before | Lightroom (measured) | Now |
|---|---|---|---|
| Texture | Gain 0.5–0.6: 0.19 / 0.95 | The local Laplacian below, on the finest levels only: 0 to 3 and a tenth of 4, counted in the photo's own pixels (the same on a 2048 px chart and on photos 6000–6700 wide, so 0 and half of 1 once those are shrunk to 1024); σ 1 stop, strength 0.57–0.65 × slider/100. Explains 85–94 % of its change at full size | That filter. All of the error, before → after: −100 1.44 / 3.28 → 1.41 / 3.20, +100 1.42 / 3.38 → 1.36 / 3.33; the slider's own: 0.43 / 1.55 → 0.37 / 1.52 and 0.50 / 1.79 → 0.42 / 1.68. Gain 0.61 → 0.96 and 0.83 |
| Clarity, negative | Gain 0.28: 0.79 / 7.0 at −100 | Softens across strong edges. The local Laplacian below on seven levels at full size (0 to 3 at 1024 px), but on `log2(Y + 0.3)`, nearly light itself, and back by the same 0.3: σ 2.5, strength 0.65 at −100 and 0.58 of that at −50. So it keeps the mean light. It leaves deep shadows alone: nothing at Y 0.002, all of it from 0.09, read at the pixel itself; towards white it fades from 0.46 | That filter: −100 1.73 / 4.47 → 1.38 / 3.08 (the slider's own 0.63 / 3.43 → 0.31 / 1.78), −50 1.51 / 3.65 → 1.31 / 2.95. Gain 0.96. Mean light at −100: Lightroom −1.6 % (median of ten raws), ours −2.1 % |
| Clarity, positive | Gain 0.14: 2.33 / 7.9 at +100 | One gain per pixel on luminance in scene light, before the base curve (that alone explains all but 0.4 / 1.6). The gain is the local Laplacian below on every level, σ 1 stop, strength 0.25 / 0.49 / 0.72 / 0.93 at +25 / +50 / +75 / +100: 2.8 / 6.7 on ten raws, where doing nothing is 4.0 / 9.5. The rest is a tone curve of its own per photo, which would take it to 1.1 / 3.5; what sets the curve wasn't found (2027-01-01: not the histogram, its statistics, or how the photo takes other sliders) | That filter, fading out near white: +100 3.67 / 8.39 → 3.16 / 7.45 (the slider's own 3.26 / 7.75 → 2.55 / 6.64), +50 2.33 / 4.88 → 2.14 / 4.56. Gain 0.24 → 0.46 |
| Dehaze, negative | A veil: 9.4 / 21 at −100 | Haze added where there is some, `y = x + (F − x)·c·d / (1 + c·d)` in scene light, c = e^(1.73·amount) − 1, with F and d as below; black stays black | The same: −50 3.4 / 6.5 (was 4.2 / 7.3), −100 5.2 / 10.2 (was 7.2 / 13.3) |
| Dehaze, positive | 3.3 / 7.1 at +50, 7.5 / 15.6 at +100 | `y = F + (x − F) / (1 − w·d)` in scene light, before the base curve. F: one haze colour per photo, the mean of the 2 % haziest pixels, 0.9 of its saturation, always at luminance 0.7. d: the darkest of x / F over a patch of 0.7 % of the short side, smoothed by a guided filter of 6 % of it. w 0.10 / 0.24 / 0.42 / 0.59 / 0.75 at 10 / 25 / 50 / 75 / 100. The darkest channel keeps a share (0.65 to 0.16) of itself. No exposure compensation | The same: +25 1.6 / 3.6, +50 2.2 / 5.5, +100 4.2 / 11.4. `crates/amb-engine/src/dehaze/` |
| Vignette, darkening | Up to 7.9 / 56 as an exposure change; 1.7–2.4 / 4.1–12.1 as a blend to black | The scene's light times one number per distance, alike at every brightness, before the base curve. Priority styles: `(1 − (1 − g^q)·x)^(1/q)`, g = s(1 − a), x = 1 − (1 − M^0.838)^1.313, q 0.736. Paint Overlay: `1 − (1 − s(1 − a))·(1 − s(1 − M))`. a is the amount 0–1, M the mask below, s the sRGB decoding. Highlight Priority also takes about 0.0045 of light off (charts only) | The same, without the 0.0045: 1.3–1.6 / 3.0–3.4 on ten raws, of which the setting 0.4–1.1 |
| Vignette, lightening | 2.6–3.2 / 8.3–9.8 | `x + (W − x)·s(a)·s(M)`, the same in all three styles on grey. W is the light at which the sensor's most raised channel clips: 1 / the smallest of the white balance's neutral × the camera's exposure (2.1 to 5.4 on the ten raws), 1 on a chart | The same: 0.9–1.1 / 2.6–2.9, of which the setting 0.1–0.6 |
| Vignette, Highlight Contrast | Held back a share of the blend | Gives back h of the darkening, by channel: 0 up to a light of 0.175, then a line to 1 at 1, times the slider | The same; Color Priority by luminance (ours: no colour was rendered under it) |
| Vignette, Midpoint, Feather, Roundness | One smoothstep: Roundness −100 up to 2.3 times, the others 0.6–1.7 | Tables below | The same tables |
| Grain | A luminance ratio, nearly none in the darks, stronger with Size | One Gaussian noise on all three encoded channels at every tone, exactly in proportion to Amount, weaker with Size; formulas in §6 Results 7. Repeats exactly for one photo | The same: strength and grain size within 5 % |
| Glow | Not read: 3.3 / 15 missing | The tone (R + 2G + B) / 4 picks the light, boosted near white; formulas in §6 Results 9 | The same: under 0.5 ΔE00 median, gain 1.00–1.06. `crates/amb-engine/src/glow/styled.rs` |
| Sharpening | An unsharp mask: gain 0.09–0.25, 0.6 / 2.5 at full size | On luminance (0.288 R + 0.712 G, sRGB-encoded), one ratio for all channels. It undoes a blur: each frequency × e^(c·(1 − G)), G a Gaussian of sigma Radius, c = Amount/100 × (0.508 + 1.368·(Detail/25)^0.336) × Radius^−0.835, at most 4. The change fades × (L/0.266)^1.275 below L 0.266 and bends into a limit x/(1 + (x/m)^1.591)^(1/1.591), m = min(0.159, 0.706·(1 − L)) brighter, min(0.173, 0.505·(L − 0.107)) darker. Masking m: the gradient blurred by 1.33 px, a smoothstep from 0 to 0.0256·m + 0.094·m^3.8, blurred by 1.5 px | The same: edges 0.90–1.01 of Lightroom's, raw 983 0.75–0.80 (adds 0.05–0.8 / 0.22–3.4 from 25 to 150). The 5D IV is sharpened 10–15 % more than the Z 6, per camera: not followed |
| Noise reduction, Luminance | Adds 0.17–0.24 / 0.37–0.56 | The slider blends in one smoothed picture: 5 → 0.09, 10 → 0.18, 25 → 0.47, 50 → 0.64, 75 → 0.82, 100 → 1. It leaves about 40 % of the noise at 50. Detail: smooths twice as far at 0, half at 100. Contrast does nearly nothing (3 % on edges). On the synthetic noise chart it removes far less than on raws, as if it expected little noise there | The same blend, over two guided filters of 1 and 3 px: gain 0.62–0.80, adds 0.17–0.24 / 0.36–0.54 |
| Noise reduction, Color | Gain 0.24 at 5, 0.45 at 10, 1.03 from 25; adds 0.46–0.59 / 1.6–2.4 | Luminance stays. Half the colour noise is left at these cycles per pixel: 0.11 (slider 5), 0.055 (10), 0.03–0.045 (25), 0.027–0.04 (50), 0.022–0.035 (100); 5–10 % always stays | Radius by the slider to match: gain 0.88–0.96, adds 0.46–0.52 / 1.7–2.1 |
| Detail on a smaller picture | Pixel radii as at full size | – | Radii shrink with the picture (`CameraImage::shrunk`), so a preview shows what the export will |
| A mask's Sharpness and Noise | +50 as the global 50 | +50 Sharpness is the global Amount 40, +50 Noise the global 36 | The same |
| Lens Blur | Not built | Stored as `LensBlur` (`Active`, `BlurAmount` 50, `BokehShape`, `HighlightsBoost`, `CatEyeAmount`, `FocalRange` of four numbers) and `DepthMapInfo` | Not built |

**The vignette's mask** M by distance d from the centre: `d = √((u² + v²)/2)`, u and v −1 to 1 from edge to edge, so 1 is the corner.

| d | 0.20 | 0.30 | 0.40 | 0.50 | 0.60 | 0.70 | 0.80 | 0.90 | 0.95 |
|---|---|---|---|---|---|---|---|---|---|
| Midpoint 50, Feather 50 | 0.001 | 0.008 | 0.033 | 0.095 | 0.225 | 0.469 | 0.764 | 0.946 | 0.988 |
| Midpoint 0 | 0.038 | 0.109 | 0.258 | 0.508 | 0.772 | 0.914 | 0.973 | 0.995 | 0.999 |
| Midpoint 100 | 0 | 0 | 0 | 0.001 | 0.006 | 0.024 | 0.066 | 0.161 | 0.357 |
| Feather 100 | 0 | 0.003 | 0.016 | 0.057 | 0.148 | 0.302 | 0.510 | 0.757 | 0.904 |

Feather 0 is a hard edge at 0.7075, where the default is at a half. Roundness +100 takes the plain distance from the centre (a circle through the corners). Roundness −100 is a rounded rectangle: u becomes `max(0, 1 − e/r)`, e the distance from the nearest side in pixels and r 102 on a frame of 2048 × 1536, v the same. Settings in between were not rendered: we move in a line between these.

**The local Laplacian behind Texture and Clarity.** One operator explains all three rows above, and since 2026-12-13 it is what ours does (`crates/amb-engine/src/local/`, where the constants are). On `u = log2(Y + 0.001)`, Y the luminance in scene light before the base curve: for each brightness g, remap `r = u + (u − g)·e^(−(u − g)² / 2σ²)`; build the remapped picture's Laplacian pyramid; take each level's coefficient from the remap at the pixel's own Gaussian-pyramid value; what that adds to u's own coefficient, summed over the levels, times the strength, is the pixel's change in stops, the same for R, G and B. Published by Paris, Hasinoff and Kautz (SIGGRAPH 2011), the fast form by Aubry and others (2014). 24 values of g and 5-tap binomial pyramids were enough. For Texture and positive Clarity, encoded values, a cube root, display light and larger offsets in the log all fit worse, and so does a guided filter (2.9 / 7.3 at best, with a strength of its own per photo). What is left of positive Clarity is a shift of tone that differs per photo (midtones up 0.05 to 0.5 stops, highlights down 0.2 to 0.8); a curve of its own per photo describes it on the ten raws (Results 23), yet a flat patch on the charts doesn't move, so Lightroom takes the curve from what is in the photo. Negative Clarity works on `u = log2(Y + 0.3)` instead, and its answer is `(Y + 0.3)·2^change − 0.3`. In plain stops light and dark meet at their geometric mean, which is darker: the same ten raws then lost 4.3 % of their light at −100 where Lightroom's lose 1.6 %, and the dark side of a strong edge (the chart's, 0.25 to 0.74 encoded) rose by 0.03 where Lightroom's rises by 0.09, as ours does now. At +100 neither leaves a rim there (our old filter's was 0.03).

## Masks

| What | Before | Lightroom (measured) | Now |
|---|---|---|---|
| Linear fall-off | Close (0.47 in the middle) | 0.02, 0.08, 0.17, 0.29, 0.43, 0.59, 0.74, 0.87, 0.96 at each tenth from Zero to Full, at any width | Unchanged |
| Radial fall-off | Ends at the ellipse | Table below; the soft edge reaches past the ellipse | Unchanged |
| Luminance range 25–75 | Ours selects flat 18 % grey fully | Full from encoded 0.27 to 0.41, partial at 0.51, none from 0.60; flat grey gets 0.42 of the effect. It sees Exposure, and isn't one fixed encoding | Unchanged |
| Colour range | Selects nothing from its samples | Table below. Refine r is stored as `ColorAmount` (r − 1) / 99 | Not built for its samples |
| Exposure | – | Stored as EV / 4 | The same |
| Temp, Tint | Kept luminance: 8.3 / 12 and 2.8 / 5.0 | +50 Temp on grey: R ×1.18, G ×1.11, B ×0.76; linear in the slider's logarithm | One gain per channel: 0.68 / 6.1 and 0.64 / 3.3 |
| Color | 4–5.6 median | – | 2.8 / 4.8 |
| Blacks, Whites, Highlights, Shadows | 5.0, 1.46, 1.48, 1.06 median | 2, 1.2, 3 and 0.6 times the global slider's effect | The same: 1.33, 0.83, 1.13, 0.75 median |
| Hue | Not read | A turn of the encoded colour about the greys, −1 to 1 for −180° to 180° | The same: 0.14–0.38 / 0.8–4.8 |
| Grain, Glow | Not read | Fractions, 0 to 1. Grain g is Amount 100·g·(1 + 0.343·(1 − g)) at the default Size and Roughness; Glow 1 is Amount 100 | The same |
| Colour grading, curves, Refine Saturation | Grading not read | The global ones, pixel for pixel, through the mask | The same |
| Point Color | – | Written as the global swatches, and the same colour maths | Adds 0.01 / 0.08, gain 1.00 |

**Radial fall-off**, the share of the effect by distance from the centre (1 is the ellipse):

| Feather | 0.05 | 0.15 | 0.25 | 0.35 | 0.45 | 0.55 | 0.65 | 0.75 | 0.85 | 0.95 | 1.05 | 1.15 | 1.25 | 1.35 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 0.98 | 0 | 0 | 0 | 0 |
| 25 | 1 | 1 | 1 | 1 | 0.99 | 0.96 | 0.90 | 0.79 | 0.60 | 0.34 | 0.11 | 0.03 | 0.01 | 0 |
| 50 | 1 | 1 | 0.99 | 0.97 | 0.93 | 0.85 | 0.72 | 0.56 | 0.39 | 0.25 | 0.14 | 0.07 | 0.03 | 0.01 |
| 75 | 0.99 | 0.94 | 0.89 | 0.83 | 0.76 | 0.67 | 0.55 | 0.43 | 0.30 | 0.20 | 0.12 | 0.06 | 0.02 | 0.01 |
| 100 | 0.97 | 0.89 | 0.79 | 0.69 | 0.58 | 0.48 | 0.38 | 0.30 | 0.22 | 0.15 | 0.09 | 0.05 | 0.02 | 0 |

**Colour range**, one click on the chart's red patch (linear ProPhoto 0.242, 0.071, 0.046; stored as `0.458602 0.970421 0.604534`, then its place 0.417925 0.621318 and 0), the mask at Exposure +1: stops gained by each patch, in the chart's reading order.

| Refine | Row 1 | Row 2 | Row 3 | Row 4 (greys) | The dark frame |
|---|---|---|---|---|---|
| 1 | 0 0 0 0 0 0 | 0 0 0.01 0 0 0 | 0 0 **1.03** 0 0 0 | 0 0 0 0 0 0 | 0 |
| 50 | 0.29 0.06 0 0 0 0 | 0.20 0 0.78 0.15 0 0 | 0 0 **1.03** 0 0.48 0 | 0 0 0 0.01 0.02 0 | 0 |
| 100 | 0.70 0.49 0.30 0.27 0.38 0.01 | 0.62 0.35 0.92 0.60 0.03 0.33 | 0.33 0.02 **1.03** 0.10 0.79 0.07 | 0.13 0.17 0.29 0.41 0.45 0.43 | 0.40 |

## Geometry

| What | Before | Lightroom (measured) | Now |
|---|---|---|---|
| Transform X, Y | 21–63 px off on 3:2 (of 1024) | ±50 moves 0.375 of a 4:3 frame, 0.405 of a 3:2 one: 0.45 × diagonal / short side at ±100 | 0.01–0.13 px |
| Rotate, Scale, Aspect | Signs and sizes wrong | Rotate clockwise and Y up when positive; Aspect's ratio is 1 + 0.2 · \|a\| / 100 (one over it when negative), the area kept. Order: Upright, Rotate, Vertical and Horizontal, Aspect and Scale, X and Y | Under 0.1 px |
| Vertical, Horizontal | ±10 3–5 px off (of 2048), ±25 8–13, ±75 31–39; before that a 30° camera turn | In half diagonals: 1 / (1 − p·x) along the direction, p 0.6 at ±100, and a stretch along it of 1.0017 at 10, 1.0166 at 25, 1.1074 at 50, 1.3230 at 75, 1.6798 at 100 (35 mm). 32 mm: 1.0789 at 50, 1.5634 at 100. 54 mm (of the whole sensor): p 0.536, 1.2785 and 2.2453. No focal length in the file: 35 mm | 0.03–0.06 px; the 32 mm raw 0.2–1.8 px of 1024 (the formula: [design/transform.md](design/transform.md)) |
| Upright's modes | Numbers mixed up; our own result 18–53 px off on the facade (of 1024) | 1 Auto, 2 Full, 3 Level, 4 Vertical, 5 Guided; it renders from the matrix it stored (`UprightTransform_N`, 3×3 in fractions of the frame), or solves afresh when it has none yet. Each is a pure camera turn (tilt, then roll) for the photo's focal length, 4/3 of half the diagonal (28.8 mm) when unknown; the inner corners' box centred; scaled to fill the frame, or one side only when that would keep under about 0.765 of the photo | The same from a stored matrix (0.05 px). From our own lines: Vertical 1–4 px on two photos, the others 2–25 |
| How Upright finds its turn | Tilts photos with hardly a vertical line, by up to 29° | Few near-vertical lines: every mode only levels, or leaves the photo. Level follows the longest lines. Full is Vertical's tilt and roll plus a sideways turn. Auto: 0.74 to 0.88 of Vertical's tilt from 4° up, about nothing at 1°, sideways under 2.2°. Not exact itself: 16.3° on a facade whose lines ask for about 17.7° | Fitted (2027-01-01): Vertical's tilt within 1.8° (median 0.3°) and roll within 0.6°; the photos it leaves or only levels are the same; Full's sideways turn within 8.4° on seven of nine, 20° and 35° off in two rooms. [lightroom-trial-plan.md](lightroom-trial-plan.md) §6 Results, 21 |
| Guided | – | `UprightFourSegments_N` is a guide as `x1,y1,x2,y2`, the matrix is `UprightTransform_5` | The guides are read |
| Manual Distortion | A third as strong: 23–43 px off at ±50 (of 1024) | Source radius r·(1 + k(1 − r²)), k 0.4 at +100 and −0.5 at −100, in proportion; r = 1 at the corner of the camera's whole sensor, also when the camera cropped the photo (GH5). Constrain Crop beside it stores an ordinary crop and renders nothing itself | Exact (2027-01-01): under 0.02 px |
| Built-in lens corrections | Not read: the Z 6 16 px off (of 1024), the X-T3 2 to 11, the GH5 1.3 to 1.9, the E-M1 II 0.6 to 1.2 | Always applied, also with lens corrections off, on Nikon Z, Olympus, Panasonic and Fujifilm raws; formulas in [design/lens-corrections.md](design/lens-corrections.md). Not on the Sony a6400's. Nikon's vignetting too: corners × 1.21 | 0.01–0.2 px, the X-T3's corner 0.8; not the vignetting. `crates/amb-engine/src/maker_lens.rs` |
| Lens profiles | lensfun's | Its own | Unchanged; on the a6400 our profile's amounts do nothing (to find) |
| A turned crop that leaves the photo | Left as it is (12 px off at −10° on 3:2, of 1024) | Pulled in when read: shrunk about its centre until the upright box round it fits, then moved the least. The full 4:3 frame at +3° becomes 0.034–0.966, +10° 0.082–0.918, +20° 0.099–0.901, −10° 0.142–0.858 | The same to six decimals (0.01 px) |
| `ReshapeAmount` | Not read | A barrel with blank corners. At 100 the middle is 1.09 times larger, at 50 1.06; the left edge moves in by 89 and 63 px of 2048, so it grows as the square root of the slider. Measured on 4:3 charts without a focal length only | Not built |

## Profiles and presets

- **A preset's Amount** scales each number from the setting's default, rounds half away from zero and clamps it; 0 to 200. Hues, Balance, Blending and Grain Size aren't scaled. Curves blend toward the straight line; above 100 they are resampled every 17 levels and extended. The photo's own value is replaced, not blended. Ours does the same (`amb_presets::amount`).
- **A creative look's Amount** mixes the photo without the look and with it on gamma-encoded values (2.2 or sRGB's curve; linear light is 2 to 4 times further off): out = plain + Amount × (looked − plain), past 100 too. So predicted from 0 and 100, 50 is within 0.01–0.13 ΔE00 (median), 150 within 0.01–0.3 and 200 within 0.01–0.6; Modern 01 falls short of it above 100 (0.75 and 1.4). Amount 0 is almost Adobe Standard (0.2–0.8). At 100 they add: Artistic 01 9.5 / 16, Modern 01 6 / 8, B&W 01 5.5 / 13, Vintage 01 2.2 / 4.3. We don't render creative looks. The raw looks have no Amount.
- **No `CameraProfile` in a sidecar** means Adobe Standard with no look, not Adobe Color.
- **Exposure and a look** aren't a plain product in either order (Vintage 01 and Modern 01 at ±1 and ±2 EV).

## How its files behave

- **No `ProcessVersion`** and a setting old versions had too (`Sharpness`, `LuminanceSmoothing`): the 2012 settings are dropped. With only 2012 names they stay. We write 15.4.
- **Process versions:** 1 is `5.0`, 2 `5.7`, 3 `6.7`, 4 `10.0`, 5 `11.0`, 6 `15.4`. A file that says 12.0 to 15.0 is held as 11.0, 16.0 as 15.4.
- **Switches:** `LensProfileEnable`, `AutoLateralCA` and `CropConstrainToWarp` are on only as `1` (not `True`).
- **Whole numbers in `LocalHue`, `LocalGrain`, `LocalGlow`** are dropped, fractions in a mask's grading are rounded, mask curve points run 0 to 255.
- **Our own tags** (`amb:`, `amblib:`) survive Save Metadata to File.
- **A DNG, JPEG or TIFF** keeps its edit inside the file; an export is marked `crs:AlreadyApplied`.
- **Grain in a mask** gets a new `GrainSeed` each time a photo is read; the global grain has none.
- **Red eye** is `RedEyeInfo`, spots need `Seed`, `Alpha`, `CenterValue` and `PerimeterValue` ([design/spot-removal.md](design/spot-removal.md)).
- **Radial masks:** (Left, Top) and (Right, Bottom) are the box's corners after the turn, `Angle` is clockwise. Brush erasing is a stroke of `MaskValue` 0.
- **Point Color** (`PointColors`, one line of 19 numbers per swatch): 1–3 the sampled hue in sixths of the colour wheel (0–6; it was first read as radians), saturation and brightness, all in linear ProPhoto's HSV; 4–6 the shifts as fractions; 7 the range as a fraction; 8–19 three four-point fall-offs, which depend on the sample. Two swatches as stored, with Hue +20, Sat −30, Lum +10, Range 50 and Hue −15, Range 70:
  - `0.352951, 0.684448, 0.203451, 0.2, -0.3, 0.1, 0.5, 0, 0, 0.33, 0.67, 1, 0, 0.5, 0.86, 1, 0, 0.31, 0.67, 1`
  - `1.325340, 0.517528, 0.413391, -0.15, 0, 0, 0.7, 0, 0, 0.33, 0.67, 1, 0, 0.34, 0.70, 1, 0, 0.5, 0.86, 1`
  - Fitted (`pc7.py`–`pc12.py`): at full weight Hue ±100 turns 35°, Saturation scales by 1 + 0.9 × shift (− divides), Luminance by (1 + 0.5 × shift)² (− divides). The weight is the product of three fall-offs (hue, saturation, brightness), each rising as a ramp to the power 1.75.
  - The hue reaches 45.4° each side, flat over 1.1 + 0.195 × range² of the stored ramp. The stored ramps of saturation and brightness widen towards their outer ends by range² (saturation 0.23 below and 0.585 above; brightness 0.571 and 0.109), and brightness is taken to the power 0.577 first.
  - A swatch of all −1 is an empty one.
  - `ColorVariance` is a list beside it, one value per swatch. A swatch whose colour can't exist is dropped: a red of saturation 0.7 at luminance 0.5 was, at 0.2 it wasn't.
- **An HDR merge** is a DNG 1.7 with JPEG XL. A merged DNG of ours keeps its light above white only with a raised `WhiteLevel` and `BaselineExposure`.

## Traps in the renders

- `2-real`: every step from Vibrance on carries 5500 K and Tint +150. Compare it with `SOURCE__Tint_p150`, and render ours with the same.
- Lightroom wrote its settings back into the kit's synthetic DNGs; the kit's own values are in each `manifest.csv`'s `extra` column.
- `15-hand` has no render with the red eye fixed.
- Two renders never share a grain pattern: compare deviation and spectrum, not pixels.
- `flat` shows how a setting treats the photo's edges, `lights` how it treats small lights: Glow needed both.
