// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic calibration targets, generated in linear ProPhoto (the synthetic
//! DNG's camera space). See docs/research/05 §18.2 for what each one measures.

use crate::dng::{
    LinearImage, PROPHOTO_TO_XYZ_D50, SRGB_TO_XYZ_D50, apply3, invert3_or_identity, mul3,
};

pub const NAMES: &[&str] = &[
    "ramp",
    "hue",
    "edges",
    "colorchecker",
    "negative",
    "dust",
    "flat",
    "noise",
    "lights",
    "keystone",
    "eyes",
    "hdr-under",
    "hdr-mid",
    "hdr-over",
];

pub fn generate(name: &str) -> Option<LinearImage> {
    Some(match name {
        "ramp" => ramp(),
        "hue" => hue_grid(),
        "edges" => edges(),
        "colorchecker" => colorchecker(),
        "negative" => negative(),
        "dust" => dust(),
        "flat" => flat(),
        "noise" => noise(),
        "lights" => lights(),
        "keystone" => keystone(),
        "eyes" => eyes(),
        _ => bracket(name)?,
    })
}

/// The HDR brackets' exposures, in stops from the middle one, and the
/// middle one's shutter time in seconds (written into the DNG, as an HDR
/// merge reads it).
const BRACKETS: [(&str, f64); 3] = [("hdr-under", -2.0), ("hdr-mid", 0.0), ("hdr-over", 2.0)];
const BRACKET_SHUTTER: f64 = 1.0 / 125.0;

/// A pattern's shutter time, for the ones that are a bracket.
pub fn exposure_time(name: &str) -> Option<f64> {
    let (_, stops) = BRACKETS.iter().find(|(n, _)| *n == name)?;
    Some(BRACKET_SHUTTER * 2f64.powf(*stops))
}

/// The flat target's grey (linear): a grey card's 18 % reflectance.
const FLAT_GREY: f64 = 0.18;

fn fill(img: &mut LinearImage, x0: u32, y0: u32, w: u32, h: u32, rgb: [f64; 3]) {
    for y in y0..(y0 + h).min(img.height) {
        for x in x0..(x0 + w).min(img.width) {
            img.set(x, y, rgb);
        }
    }
}

/// Grey ramp: 64 log-spaced patches from 2^-14 to 1.0 (top), and a smooth linear
/// gradient 0..1 (bottom). Measures tone response: Exposure, Contrast,
/// Whites/Blacks, curves and the global part of Highlights/Shadows.
pub fn ramp() -> LinearImage {
    let (w, h) = (2048, 768);
    let mut img = LinearImage::new(w, h);
    let steps = 64;
    let patch = w / 16;
    for i in 0..steps {
        let stops = -14.0 + 14.0 * f64::from(i) / f64::from(steps - 1);
        let v = 2f64.powf(stops);
        let (col, row) = (i % 16, i / 16);
        fill(&mut img, col * patch, row * 128, patch, 128, [v, v, v]);
    }
    for y in 512..h {
        for x in 0..w {
            let v = f64::from(x) / f64::from(w - 1);
            img.set(x, y, [v, v, v]);
        }
    }
    img
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> [f64; 3] {
    let h = (h.rem_euclid(360.0)) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// Hue × saturation grid (36 hues × 8 saturations) at three brightness levels.
/// Colours are defined in gamma-1.8 ProPhoto, then linearised. Measures
/// HSL/Color Mixer, Vibrance/Saturation, Color Grading and Calibration.
pub fn hue_grid() -> LinearImage {
    let (cols, rows_per_band, bands) = (36u32, 8u32, 3u32);
    let cell = 48;
    let mut img = LinearImage::new(cols * cell, rows_per_band * bands * cell);
    for band in 0..bands {
        let v = [0.35, 0.6, 0.85][band as usize];
        for row in 0..rows_per_band {
            let s = f64::from(row + 1) / f64::from(rows_per_band);
            for col in 0..cols {
                let hue = f64::from(col) * 10.0;
                let encoded = hsv_to_rgb(hue, s, v);
                let linear = encoded.map(|c| c.powf(1.8));
                fill(
                    &mut img,
                    col * cell,
                    (band * rows_per_band + row) * cell,
                    cell,
                    cell,
                    linear,
                );
            }
        }
    }
    img
}

/// Even 18 % grey, as a grey card evenly lit: what a mask's fall-off is
/// measured on (trial plan, part 4 item 7).
pub fn flat() -> LinearImage {
    let (w, h) = (2048, 1536);
    let mut img = LinearImage::new(w, h);
    fill(&mut img, 0, 0, w, h, [FLAT_GREY; 3]);
    img
}

/// Local-contrast targets: checkerboards of several contrasts on dark, mid and
/// bright backgrounds, blurred and hard step edges, and sinusoidal gratings at
/// several frequencies. Measures Clarity, Texture, Dehaze, sharpening and the
/// local (adaptive) part of Highlights/Shadows.
pub fn edges() -> LinearImage {
    let (w, h) = (2048, 1536);
    let mut img = LinearImage::new(w, h);
    // Three background bands with checkerboards of increasing contrast.
    for (band, base) in [0.02, 0.18, 0.7].into_iter().enumerate() {
        let y0 = band as u32 * 384;
        fill(&mut img, 0, y0, w, 384, [base; 3]);
        for (k, contrast) in [1.1, 1.5, 2.0, 4.0].into_iter().enumerate() {
            let x0 = 64 + k as u32 * 480;
            for cy in 0..8 {
                for cx in 0..8 {
                    let light = (cx + cy) % 2 == 0;
                    let v = if light {
                        (base * contrast).min(1.0)
                    } else {
                        base / contrast
                    };
                    fill(&mut img, x0 + cx * 40, y0 + 32 + cy * 40, 40, 40, [v; 3]);
                }
            }
        }
    }
    // Bottom: gratings at 4 frequencies (left) and step edges (right).
    let y0 = 1152;
    for x in 0..1024 {
        let period = [64.0, 16.0, 6.0, 3.0][(x / 256) as usize];
        for y in y0..h {
            let v = 0.18 * (1.0 + 0.5 * (2.0 * std::f64::consts::PI * f64::from(x) / period).sin());
            img.set(x, y, [v; 3]);
        }
    }
    for x in 1024..w {
        for y in y0..h {
            let t = f64::from(x - 1024);
            let hard = if t < 256.0 {
                0.05
            } else if t < 512.0 {
                0.5
            } else {
                0.05
            };
            let soft = 0.05 + 0.45 / (1.0 + (-(t - 768.0) / 12.0).exp());
            img.set(x, y, [if y < y0 + 192 { hard } else { soft }; 3]);
        }
    }
    img
}

/// Approximate X-Rite ColorChecker Classic, from commonly published 8-bit sRGB
/// values (D65). A synthetic stand-in for testing the colour chain; it is NOT a
/// measured reference. Patches in reading order, 6 × 4.
pub const COLORCHECKER_SRGB8: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];

pub fn srgb_decode(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// 8-bit sRGB → linear ProPhoto (D50).
pub fn srgb8_to_prophoto(rgb: [u8; 3]) -> [f64; 3] {
    let linear = rgb.map(|c| srgb_decode(f64::from(c) / 255.0));
    let m = mul3(&invert3_or_identity(&PROPHOTO_TO_XYZ_D50), &SRGB_TO_XYZ_D50);
    apply3(&m, linear)
}

pub fn colorchecker() -> LinearImage {
    let (patch, gap) = (200u32, 24u32);
    let (w, h) = (6 * (patch + gap) + gap, 4 * (patch + gap) + gap);
    let mut img = LinearImage::new(w, h);
    fill(&mut img, 0, 0, w, h, [0.03; 3]);
    for (i, srgb) in COLORCHECKER_SRGB8.iter().enumerate() {
        let (col, row) = (i as u32 % 6, i as u32 / 6);
        let rgb = srgb8_to_prophoto(*srgb).map(|c| c.clamp(0.0, 1.0));
        fill(
            &mut img,
            gap + col * (patch + gap),
            gap + row * (patch + gap),
            patch,
            patch,
            rgb,
        );
    }
    img
}

/// Orange base of the simulated colour negative (scan values, white level 1).
pub const NEGATIVE_BASE: [f64; 3] = [0.82, 0.46, 0.26];

/// A ColorChecker and a grey ramp as a "camera scan" of a colour negative:
/// orange film base, densities growing with log exposure (gamma ~0.6, slightly
/// different per dye layer), and a strip of unexposed rebate along the top and
/// bottom. Test target for film negative conversion (`amb:NegativeConvert`).
pub fn negative() -> LinearImage {
    const GAMMA: [f64; 3] = [0.56, 0.6, 0.64];
    let scene = colorchecker();
    let rebate = 64u32;
    let ramp_h = 96u32;
    let (w, h) = (scene.width, scene.height + ramp_h + 2 * rebate);
    let mut img = LinearImage::new(w, h);
    let expose = |s: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|c| {
            // 0.5 % reflectance sits at the film's base (no density above base).
            let d = GAMMA[c] * (s[c].max(0.005) / 0.005).log10();
            NEGATIVE_BASE[c] * 10f64.powf(-d)
        })
    };
    fill(&mut img, 0, 0, w, h, NEGATIVE_BASE);
    for y in 0..scene.height {
        for x in 0..w {
            let p = scene.get(x, y).map(f64::from);
            img.set(x, y + rebate, expose(p));
        }
    }
    for x in 0..w {
        let v = 0.01 * 100f64.powf(f64::from(x) / f64::from(w - 1)); // 1 %..100 %
        for y in 0..ramp_h {
            img.set(x, scene.height + rebate + y, expose([v; 3]));
        }
    }
    img
}

/// A scanned slide of a grainy sky with dust on it: [`DUST_SPECKS`] specks
/// of 1 to 4 pixels' radius, one curved hair, and a straight dark wire right
/// across, which is not dust.
pub fn dust() -> LinearImage {
    let (w, h) = (1200u32, 800u32);
    let mut img = LinearImage::new(w, h);
    let mut seed = 0x2545_f491u32;
    let mut grain = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) - 0.5
    };
    for y in 0..h {
        for x in 0..w {
            let sky = 0.25 + 0.15 * f64::from(y) / f64::from(h);
            let g = 1.0 + 0.05 * grain();
            img.set(x, y, [sky * 0.8 * g, sky * g, sky * 1.2 * g]);
        }
    }
    let mut darken = |x: u32, y: u32| {
        let p = img.get(x, y).map(|v| f64::from(v) * 0.2);
        img.set(x, y, p);
    };
    for (i, &(cx, cy)) in DUST_SPECKS.iter().enumerate() {
        let r = 1 + (i % 4) as i64;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    darken((i64::from(cx) + dx) as u32, (i64::from(cy) + dy) as u32);
                }
            }
        }
    }
    for t in 0..40u32 {
        let (x, y) = (
            600 + t,
            600 + (8.0 * (f64::from(t) / 7.0).sin() + 8.0) as u32,
        );
        darken(x, y);
        darken(x, y + 1);
    }
    for x in 0..w {
        darken(x, 120);
        darken(x, 121);
    }
    img
}

/// A repeatable stream of noise in -0.5..0.5 (xorshift).
fn noise_source(mut seed: u32) -> impl FnMut() -> f64 {
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) - 0.5
    }
}

/// Noise as a sensor makes it: three grey bands (dark, 18 %, light) whose
/// noise grows with the signal, each channel its own, and on the right a
/// fine checkerboard that noise reduction should keep. Measures luminance
/// and colour noise reduction and their Detail, Contrast and Smoothness.
pub fn noise() -> LinearImage {
    let (w, h) = (2048u32, 1536u32);
    let mut img = LinearImage::new(w, h);
    let mut grain = noise_source(0x1234_5678);
    for y in 0..h {
        let base = [0.03, FLAT_GREY, 0.5][(y / 512) as usize];
        for x in 0..w {
            let detail = if x >= 3 * w / 4 && (x / 2 + y / 2) % 2 == 0 {
                1.15
            } else {
                1.0
            };
            let v = base * detail;
            // Shot noise grows with the square root of the signal, plus a floor.
            let sigma = 0.004 + 0.03 * v.sqrt();
            let mut rgb = [0.0; 3];
            for c in &mut rgb {
                // Four uniforms make a near-gaussian with this sigma.
                let g = (grain() + grain() + grain() + grain()) * 3f64.sqrt();
                *c = (v + sigma * g).clamp(0.0, 1.0);
            }
            img.set(x, y, rgb);
        }
    }
    img
}

/// Lights in the dark, for Glow: white discs of 2 to 64 pixels' radius on a
/// near-black ground, a bright line and a soft gradient between them.
pub fn lights() -> LinearImage {
    let (w, h) = (2048u32, 1536u32);
    let mut img = LinearImage::new(w, h);
    fill(&mut img, 0, 0, w, h, [0.01; 3]);
    for (i, r) in [2i64, 4, 8, 16, 32, 64].into_iter().enumerate() {
        let (cx, cy) = (160 + 340 * i as i64, 400i64);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    img.set((cx + dx) as u32, (cy + dy) as u32, [1.0; 3]);
                }
            }
        }
    }
    fill(&mut img, 100, 800, w - 200, 4, [1.0; 3]);
    for x in 0..w {
        let v = 0.01 + 0.99 * f64::from(x) / f64::from(w - 1);
        fill(&mut img, x, 1100, 1, 200, [v; 3]);
    }
    img
}

/// A facade seen from below and a little crooked: its verticals lean in
/// toward the top (the top 25 % narrower than the bottom) and the whole is
/// turned 2°. What Upright should straighten, with the answer known.
pub fn keystone() -> LinearImage {
    const LEAN: f64 = 0.25;
    const TURN_DEG: f64 = 2.0;
    let (w, h) = (2048u32, 1536u32);
    let mut img = LinearImage::new(w, h);
    let (sin, cos) = TURN_DEG.to_radians().sin_cos();
    for y in 0..h {
        for x in 0..w {
            // Output position in -1..1 (y down), turned back, then the lean undone.
            let u = (f64::from(x) + 0.5) / f64::from(w) * 2.0 - 1.0;
            let v = (f64::from(y) + 0.5) / f64::from(h) * 2.0 - 1.0;
            let (u, v) = (u * cos + v * sin, -u * sin + v * cos);
            // The facade's width: whole at the bottom (v = 1), 1 - LEAN at the top.
            let sx = u / (1.0 + LEAN * (v - 1.0) / 2.0);
            let sy = v;
            let rgb = if sx.abs() > 0.8 || sy < -0.9 {
                [0.55, 0.6, 0.7] // sky
            } else {
                // Windows: a 6 x 8 grid of dark panes in a light wall.
                let (fx, fy) = ((sx + 0.8) / 1.6 * 6.0, (sy + 0.9) / 1.9 * 8.0);
                let (ix, iy) = (fx.fract(), fy.fract());
                if (0.2..0.8).contains(&ix) && (0.25..0.75).contains(&iy) {
                    [0.04, 0.045, 0.05]
                } else if !(0.03..=0.97).contains(&ix) {
                    [0.12, 0.1, 0.09] // pilasters
                } else {
                    [0.4, 0.34, 0.28]
                }
            };
            img.set(x, y, rgb);
        }
    }
    img
}

/// Two pairs of eyes on skin: red pupils, as a flash makes them, and a pet's
/// pale green glow. For the Red Eye and Pet Eye tools (trial plan, part 4
/// item 8), with no one's portrait.
pub fn eyes() -> LinearImage {
    let (w, h) = (1600u32, 1000u32);
    let mut img = LinearImage::new(w, h);
    let skin = srgb8_to_prophoto([224, 172, 140]);
    fill(&mut img, 0, 0, w, h, skin);
    let sclera = srgb8_to_prophoto([235, 232, 228]);
    let iris = srgb8_to_prophoto([90, 62, 40]);
    let catchlight = srgb8_to_prophoto([255, 255, 255]);
    let pairs = [
        (300.0, srgb8_to_prophoto([205, 25, 20])),
        (700.0, srgb8_to_prophoto([190, 245, 170])),
    ];
    for (cy, pupil) in pairs {
        for cx in [500.0, 1100.0] {
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
                    let r = dx.hypot(dy);
                    let rgb = if (dx + 10.0).hypot(dy + 10.0) < 5.0 {
                        catchlight
                    } else if r < 22.0 {
                        pupil
                    } else if r < 45.0 {
                        iris
                    } else if (dx / 110.0).powi(2) + (dy / 55.0).powi(2) < 1.0 {
                        sclera
                    } else {
                        continue;
                    };
                    img.set(x, y, rgb);
                }
            }
        }
    }
    img
}

/// One exposure of a window in a dark room, 10 stops from the room's corner
/// to the sky: the middle bracket clips the sky, the bright one the whole
/// window, and the dark one shows the room near black, as an HDR merge needs.
fn bracket(name: &str) -> Option<LinearImage> {
    let (_, stops) = BRACKETS.iter().find(|(n, _)| *n == name)?;
    let gain = 2f64.powf(*stops);
    let (w, h) = (1536u32, 1024u32);
    let mut img = LinearImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (f64::from(x) / f64::from(w), f64::from(y) / f64::from(h));
            let inside = (0.55..0.9).contains(&u) && (0.15..0.6).contains(&v);
            // Scene light in stops: the room falls off from 2^-3 to 2^-7,
            // the window holds a sky from 2^0 up to 2^3 at its top.
            let stops = if inside {
                3.0 - 3.0 * (v - 0.15) / 0.45
            } else {
                -3.0 - 4.0 * ((u - 0.3).abs() + (v - 0.5).abs())
            };
            let tint = if inside {
                [0.85, 0.95, 1.15]
            } else {
                [1.1, 1.0, 0.85]
            };
            let l = 2f64.powf(stops) * gain * 0.25;
            img.set(x, y, tint.map(|t| (l * t).clamp(0.0, 1.0)));
        }
    }
    Some(img)
}

/// Where [`dust`] puts its specks.
pub const DUST_SPECKS: [(u32, u32); 8] = [
    (100, 300),
    (250, 500),
    (400, 250),
    (520, 700),
    (700, 350),
    (850, 550),
    (1000, 200),
    (1100, 650),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_generate_in_range() {
        for name in NAMES {
            let img = generate(name).unwrap();
            assert!(img.width > 0 && img.height > 0);
            assert!(
                img.data.iter().all(|v| (0.0..=1.0).contains(v)),
                "{name} out of range"
            );
        }
        assert!(generate("nope").is_none());
    }

    #[test]
    fn neutral_srgb_stays_neutral_in_prophoto() {
        let grey = srgb8_to_prophoto([200, 200, 200]);
        let expected = srgb_decode(200.0 / 255.0);
        for c in grey {
            assert!((c - expected).abs() < 2e-3, "{grey:?} vs {expected}");
        }
    }

    #[test]
    fn ramp_is_monotonic_and_spans_14_stops() {
        let img = ramp();
        let first = img.get(0, 0)[0];
        let last = img.get(img.width - 1, 500)[0];
        assert!((f64::from(first) - 2f64.powi(-14)).abs() < 1e-6);
        assert!((f64::from(last) - 1.0).abs() < 1e-6);
        let patch = |i: u32| img.get(i % 16 * (img.width / 16), i / 16 * 128)[0];
        assert!((1..64).all(|i| patch(i - 1) < patch(i)));
    }
}
