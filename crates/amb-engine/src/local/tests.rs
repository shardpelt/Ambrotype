// SPDX-License-Identifier: GPL-3.0-or-later
use super::guided::{frac_box_blur, guided_base};
use super::*;
use crate::filters::gaussian_blur;

const K: LocalStrengths = DEFAULT_STRENGTHS;

/// Half-width of the large shapes Clarity is tried on, as a fraction of the
/// diagonal.
const CLARITY_RADIUS_FRAC: f32 = 0.015;

/// Scale of the medium detail Texture is tried on (pixels at the reference):
/// the two blurs of a plain band, and a gain for it.
const TEXTURE_BAND: [f32; 2] = [1.2, 10.0];
const TEXTURE_BAND_GAIN: f32 = 1.2;

fn lc(texture: f64, clarity: f64) -> LocalContrast {
    LocalContrast { texture, clarity }
}

/// Grey image from an encoded-luminance function.
fn grey(w: usize, h: usize, f: impl Fn(usize, usize) -> f32 + Sync) -> Image {
    Image::from_fn(w, h, |x, y| [srgb_decode(f(x, y)); 3])
}

/// Encoded luminance plane of an image.
fn encoded(img: &Image) -> Vec<f32> {
    img.luminance().into_iter().map(srgb_encode).collect()
}

fn row(img: &Image, y: usize) -> Vec<f32> {
    let l = encoded(img);
    l[y * img.width..(y + 1) * img.width].to_vec()
}

fn std_dev(v: &[f32]) -> f32 {
    let m = v.iter().sum::<f32>() / v.len() as f32;
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
}

/// [`CLARITY_RADIUS_FRAC`] in pixels of a `w × h` image.
fn clarity_radius(w: usize, h: usize) -> f32 {
    scaled_radius(
        CLARITY_RADIUS_FRAC * REFERENCE_DIAGONAL,
        reference_scale(w, h),
    )
}

fn rms_change(a: &Image, b: &Image) -> f32 {
    let (la, lb) = (encoded(a), encoded(b));
    let s: f32 = la.iter().zip(&lb).map(|(x, y)| (x - y) * (x - y)).sum();
    (s / la.len() as f32).sqrt()
}

/// A busy synthetic scene: gradients, sinusoids at several scales, hard-edged
/// rectangles and deterministic pseudo-noise, all in encoded luminance.
fn scene(w: usize, h: usize) -> Image {
    grey(w, h, |x, y| {
        let (xf, yf) = (x as f32, y as f32);
        let mut v = 0.15 + 0.6 * xf / w as f32;
        v += 0.08 * (xf / 37.0).sin() * (yf / 23.0).cos();
        v += 0.04 * (xf / 5.0 + yf / 7.0).sin();
        if (w / 5..w / 3).contains(&x) && (h / 4..h / 2).contains(&y) {
            v += 0.25;
        }
        if (2 * w / 3..4 * w / 5).contains(&x) && (h / 2..3 * h / 4).contains(&y) {
            v -= 0.3;
        }
        let hash = ((x * 7919 + y * 104_729) % 1013) as f32 / 1013.0;
        (v + 0.02 * (hash - 0.5)).clamp(0.0, 1.0)
    })
}

#[test]
fn neutral_is_an_exact_no_op() {
    let mut img = scene(97, 61);
    let before = img.rgb.clone();
    apply(&mut img, &lc(0.0, 0.0), &K);
    assert_eq!(img.rgb, before);
    apply_scaled(&mut img, &lc(0.0, 0.0), &K, 1.0);
    assert_eq!(img.rgb, before);
}

#[test]
fn flat_image_is_unchanged() {
    for v in [0.0, 0.003, 0.18, 0.5, 1.0] {
        for p in [lc(100.0, 100.0), lc(-100.0, -100.0), lc(100.0, -100.0)] {
            for scale in [0.05, 1.0] {
                let mut img = Image::from_fn(64, 48, |_, _| [v; 3]);
                apply_scaled(&mut img, &p, &K, scale);
                let worst = img.rgb.iter().map(|c| (c - v).abs()).fold(0.0, f32::max);
                assert!(worst < 1e-5, "v {v} {p:?} scale {scale}: {worst}");
            }
        }
    }
}

#[test]
fn negative_clarity_softens_across_edges_as_lightrooms() {
    // A step of 0.2 encoded, narrower than the radius: Lightroom's −100
    // removes about two thirds of it in the midtones, without a limit
    // (ours stopped at 0.04); its −50 takes 0.59 of that, on the edges
    // chart's checkers and gratings alike.
    let (w, h) = (1200, 24);
    let bar = |x: usize, _: usize| if x.abs_diff(w / 2) < 4 { 0.6 } else { 0.4 };
    let original = grey(w, h, bar);
    let drop = |amount: f64| {
        let mut out = original.clone();
        apply(&mut out, &lc(0.0, amount), &K);
        0.6 - row(&out, h / 2)[w / 2]
    };
    let (d50, d100) = (drop(-50.0), drop(-100.0));
    assert!((0.07..0.14).contains(&d100), "-100: {d100}");
    assert!((d50 / d100 - 0.59).abs() < 0.05, "-50: {d50}");
}

#[test]
fn clarity_changes_large_scale_local_contrast() {
    // End to end through `apply`: the levels follow the image size.
    let (w, h) = (600, 64);
    let radius = clarity_radius(w, h);
    let tau = std::f32::consts::TAU;
    // What is left of a wave of this period at this Clarity.
    let left = |period: f32, clarity: f64| {
        let wave = |x: usize, _: usize| 0.5 + 0.08 * (tau * x as f32 / period).sin();
        let original = grey(w, h, wave);
        let mut out = original.clone();
        apply(&mut out, &lc(0.0, clarity), &K);
        let amp = |img: &Image| std_dev(&row(img, h / 2)[60..w - 60]);
        amp(&out) / amp(&original)
    };
    let slow = 4.5 * radius;
    let plus = left(slow, 100.0);
    assert!(plus > 1.3, "+100 boosts the undulation: {plus}");
    // −100 takes only the seven finest levels: Lightroom leaves 0.36 of the
    // edges chart's 64 px grating (2.5 % of the diagonal), and what is wider
    // keeps more.
    let medium = left(0.025 * (w as f32).hypot(h as f32), -100.0);
    assert!((medium - 0.36).abs() < 0.15, "-100 flattens it: {medium}");
    let wide = left(slow, -100.0);
    assert!(
        (medium + 0.1..0.9).contains(&wide),
        "{medium}, wider {wide}"
    );

    // A soft large-scale edge: contrast across it grows with +, shrinks with -.
    let edge = |x: usize, _: usize| {
        0.4 + 0.15 / (1.0 + (-(x as f32 - w as f32 / 2.0) / (0.6 * radius)).exp())
    };
    let original = grey(w, h, edge);
    let (lo, hi) = (w / 2 - radius as usize, w / 2 + radius as usize);
    let contrast = |img: &Image| {
        let r = row(img, h / 2);
        r[hi] - r[lo]
    };
    let c0 = contrast(&original);
    let mut plus = original.clone();
    apply(&mut plus, &lc(0.0, 100.0), &K);
    let mut minus = original.clone();
    apply(&mut minus, &lc(0.0, -100.0), &K);
    assert!(contrast(&plus) > 1.15 * c0, "{c0} -> {}", contrast(&plus));
    assert!(contrast(&minus) < 0.9 * c0, "{c0} -> {}", contrast(&minus));
}

#[test]
fn clarity_favours_midtones() {
    // The same small undulation (in stops) around mid-grey, in the shadows
    // and near white. Lightroom's +100 adds 1.5 times as much contrast to the
    // edges chart's 18 % checkers as to its 2 % ones (encoded), and on ten
    // raws 0.45 of the detail in the midtones but 0.04 to 0.16 near white.
    let (w, h) = (400, 32);
    let radius = clarity_radius(w, h);
    let tau = std::f32::consts::TAU;
    let at = |light: f32| {
        let original = Image::from_fn(w, h, |x, _| {
            [light * (0.1 * (tau * x as f32 / (4.0 * radius)).sin()).exp2(); 3]
        });
        let mut out = original.clone();
        apply(&mut out, &lc(0.0, 100.0), &K);
        rms_change(&original, &out)
    };
    let (dark, mid, bright) = (at(0.02), at(0.18), at(0.8));
    assert!(mid > 1.3 * dark, "midtones {mid} vs shadows {dark}");
    assert!(mid > 2.0 * bright, "midtones {mid} vs highlights {bright}");
}

#[test]
fn texture_targets_fine_detail_not_large_shapes() {
    // Lightroom's Texture moves the edges chart's gratings more the finer
    // they are: 0.017, 0.024, 0.038 and 0.065 (encoded) at 64, 16, 6 and 3 px.
    let (w, h) = (128, 128);
    let tau = std::f32::consts::TAU;
    let grating = grey(w, h, |x, y| {
        0.5 + 0.05 * (tau * x as f32 / 24.0).sin() * (tau * y as f32 / 24.0).cos()
    });
    let checker = grey(w, h, |x, y| {
        0.5 + 0.05 * if (x + y) % 2 == 0 { 1.0 } else { -1.0 }
    });
    let large = grey(512, 64, |x, _| 0.5 + 0.05 * (tau * x as f32 / 400.0).sin());
    let effect = |img: &Image, t: f64| {
        let mut out = img.clone();
        apply_scaled(&mut out, &lc(t, 0.0), &K, 1.0);
        rms_change(img, &out)
    };
    for t in [100.0, -100.0] {
        let (g, c, l) = (effect(&grating, t), effect(&checker, t), effect(&large, t));
        assert!(g > 0.01, "texture {t} moves the grating: {g}");
        assert!(c > g, "texture {t}: 1-px checker {c} vs grating {g}");
        assert!(g > 5.0 * l, "texture {t}: grating {g} vs large waves {l}");
    }
    // Positive enhances the grating, negative smooths it.
    let amp = |img: &Image| std_dev(&encoded(img));
    let mut plus = grating.clone();
    apply_scaled(&mut plus, &lc(100.0, 0.0), &K, 1.0);
    let mut minus = grating.clone();
    apply_scaled(&mut minus, &lc(-100.0, 0.0), &K, 1.0);
    let a0 = amp(&grating);
    assert!(amp(&plus) > 1.3 * a0, "{a0} -> {}", amp(&plus));
    assert!(amp(&minus) < 0.6 * a0, "{a0} -> {}", amp(&minus));
}

#[test]
fn negative_texture_keeps_strong_edges() {
    let (w, h) = (128, 16);
    let original = grey(w, h, |x, _| if x < w / 2 { 0.25 } else { 0.75 });
    let mut out = original.clone();
    apply_scaled(&mut out, &lc(-100.0, 0.0), &K, 1.0);
    let (r0, r1) = (row(&original, h / 2), row(&out, h / 2));
    for x in [w / 2 - 2, w / 2 - 1, w / 2, w / 2 + 1] {
        assert!(
            (r1[x] - r0[x]).abs() < 0.03,
            "x {x}: {} -> {}",
            r0[x],
            r1[x]
        );
    }
}

/// Largest excursion (encoded L) outside the original [lo, hi] range.
fn overshoot(img: &Image, lo: f32, hi: f32) -> f32 {
    encoded(img)
        .iter()
        .map(|&v| (v - hi).max(lo - v).max(0.0))
        .fold(0.0, f32::max)
}

/// How far (encoded) +100 Clarity and +100 Texture push each side of a weak or
/// moderate edge in Lightroom, at most: the edges chart's checkers with steps
/// of 0.18 and 0.30. There it is contrast, not a halo.
const LIGHTROOM_PUSH: [f32; 2] = [0.057, 0.027];

/// How much further ours may go.
const PUSH_SLACK: f32 = 0.015;

/// The bound beside a strong edge (0.6 encoded and more). On the chart's,
/// Lightroom's Clarity leaves no rim and its Texture one of 0.037.
const HALO_LIMIT: f32 = 0.03;

#[test]
fn halos_at_hard_edges_stay_bounded() {
    let (w, h) = (1200, 24);
    for (lo, hi) in [
        (0.45, 0.55),
        (0.4, 0.6),
        (0.3, 0.5),
        (0.35, 0.65),
        (0.2, 0.8),
        (0.1, 0.9),
    ] {
        let original = grey(w, h, |x, _| if x < w / 2 { lo } else { hi });
        for scale in [reference_scale(w, h), 0.3, 0.5, 1.0] {
            for p in [lc(100.0, 0.0), lc(0.0, 100.0), lc(100.0, 100.0)] {
                let mut out = original.clone();
                apply_scaled(&mut out, &p, &K, scale);
                let o = overshoot(&out, lo, hi);
                let limit = if hi - lo > 0.5 {
                    HALO_LIMIT
                } else {
                    let [clarity, texture] = LIGHTROOM_PUSH;
                    PUSH_SLACK
                        + clarity * (p.clarity / 100.0) as f32
                        + texture * (p.texture / 100.0) as f32
                };
                assert!(
                    o < limit,
                    "{lo}->{hi} {p:?} scale {scale}: overshoot {o} over {limit}"
                );
            }
        }
    }
    let (w, h) = (512, 24);
    let original = grey(w, h, |x, _| if x < w / 2 { 0.2 } else { 0.8 });
    // For reference: a plain (non edge-aware) unsharp mask of the Texture band.
    let l = encoded(&original);
    let fine = gaussian_blur(&l, w, h, TEXTURE_BAND[0]);
    let coarse = gaussian_blur(&l, w, h, TEXTURE_BAND[1]);
    let naive = l
        .iter()
        .zip(fine.iter().zip(&coarse))
        .map(|(&v, (&f, &c))| v + TEXTURE_BAND_GAIN * (f - c))
        .map(|v| (v - 0.8).max(0.2 - v).max(0.0))
        .fold(0.0, f32::max);
    assert!(naive > 0.1, "naive overshoot {naive}");
}

/// Mean encoded luminance (perceived brightness) hardly moves. Mean linear Y
/// may, because decoding is convex (more contrast in L means a higher linear
/// mean): Lightroom's Texture moves it by up to 2 % on ten raws, its +100
/// Clarity by −4 to +29 %, so that is bounded loosely.
#[test]
fn global_brightness_is_preserved() {
    let original = scene(320, 200);
    let l0 = encoded(&original);
    let mean = |v: &[f32]| v.iter().map(|&x| f64::from(x)).sum::<f64>() / v.len() as f64;
    let y0 = mean(&original.luminance());
    for p in [
        lc(100.0, 0.0),
        lc(-100.0, 0.0),
        lc(0.0, 100.0),
        lc(0.0, -100.0),
        lc(100.0, 100.0),
        lc(-100.0, -100.0),
    ] {
        for scale in [reference_scale(320, 200), 1.0] {
            // Clarity's levels are as large as the photo, so a piece this
            // small at full size has no brightness of its own to keep.
            if scale == 1.0 && p.clarity != 0.0 {
                continue;
            }
            let mut out = original.clone();
            apply_scaled(&mut out, &p, &K, scale);
            let dl = mean(&encoded(&out)) - mean(&l0);
            let dy = mean(&out.luminance()) / y0 - 1.0;
            assert!(dl.abs() < 0.005, "{p:?} scale {scale}: mean L moved {dl}");
            assert!(dy.abs() < 0.08, "{p:?} scale {scale}: mean Y moved {dy}");
            if scale < 0.1 && p.clarity <= 0.0 {
                // At the image's own scale the linear mean barely moves either.
                assert!(dy.abs() < 0.02, "{p:?}: mean Y moved {dy}");
            }
        }
    }
}

#[test]
fn hue_and_saturation_are_preserved() {
    let tint = [0.9f32, 0.45, 0.2];
    let original = Image::from_fn(160, 120, |x, y| {
        let (xf, yf) = (x as f32, y as f32);
        let f = 0.05 + 0.5 * xf / 160.0 + 0.2 * (xf / 9.0).sin() * (yf / 13.0).cos();
        tint.map(|c| c * f.max(0.01))
    });
    let mut out = original.clone();
    apply_scaled(&mut out, &lc(100.0, 100.0), &K, 0.5);
    assert!(
        rms_change(&original, &out) > 0.005,
        "the edit did something"
    );
    let w = luminance_weights();
    for (a, b) in original.rgb.chunks(3).zip(out.rgb.chunks(3)) {
        if w[0] * a[0] + w[1] * a[1] + w[2] * a[2] < RATIO_KNEE_Y {
            continue;
        }
        for c in [0, 2] {
            let (ra, rb) = (a[c] / a[1], b[c] / b[1]);
            assert!((ra - rb).abs() < 1e-4 * ra, "{a:?} -> {b:?}");
        }
    }
}

#[test]
fn extremes_stay_finite_and_in_range() {
    let images = [
        Image::from_fn(40, 30, |_, _| [0.0; 3]),
        Image::from_fn(40, 30, |_, _| [1.0; 3]),
        Image::from_fn(1, 1, |_, _| [0.3, 0.2, 0.1]),
        Image::from_fn(2, 3, |x, y| [x as f32 * 0.5, y as f32 * 0.3, 0.2]),
        Image::from_fn(3, 2, |x, y| [1.0 - x as f32 * 0.4, 0.0, y as f32]),
        scene(37, 23),
        // Out-of-range working values (negative channel, above white).
        Image::from_fn(33, 17, |x, y| {
            [
                (x as f32 / 10.0) - 0.3,
                (y as f32 / 8.0),
                0.5 - (x + y) as f32 / 40.0,
            ]
        }),
    ];
    let sliders = [-1000.0, -100.0, -37.0, 0.0, 55.0, 100.0, 1000.0];
    for img in &images {
        for &t in &sliders {
            for &c in &sliders {
                for scale in [reference_scale(img.width, img.height), 1.0, 3.0] {
                    let mut out = img.clone();
                    apply_scaled(&mut out, &lc(t, c), &K, scale);
                    assert!(
                        out.rgb.iter().all(|v| v.is_finite()),
                        "{}x{} t {t} c {c} scale {scale}",
                        img.width,
                        img.height
                    );
                    // In-range inputs keep their luminance in range.
                    if img.rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
                        for y in out.luminance() {
                            assert!((-1e-6..=1.0 + 1e-5).contains(&y), "Y {y}");
                        }
                    }
                }
            }
        }
    }
    // Black stays black and white stays white.
    for v in [0.0f32, 1.0] {
        let mut img = Image::from_fn(50, 40, |_, _| [v; 3]);
        apply(&mut img, &lc(100.0, 100.0), &K);
        assert!(img.rgb.iter().all(|c| (c - v).abs() < 1e-6));
    }
}

#[test]
fn spatial_scale_follows_image_size() {
    // The same scene at two resolutions gets the same relative change.
    let tau = std::f32::consts::TAU;
    let pattern = |w: usize, h: usize| {
        grey(w, h, move |x, y| {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let edge = if u > 0.6 { 0.15 } else { 0.0 };
            0.35 + edge + 0.06 * (tau * 12.0 * u).sin() * (tau * 5.0 * v).cos()
        })
    };
    let change = |w: usize, h: usize, p: LocalContrast, scale: Option<f32>| {
        let original = pattern(w, h);
        let mut out = original.clone();
        match scale {
            Some(s) => apply_scaled(&mut out, &p, &K, s),
            None => apply(&mut out, &p, &K),
        }
        rms_change(&original, &out)
    };
    // Clarity through `apply` (scale from the image size).
    let (big, small) = (
        change(800, 400, lc(0.0, 100.0), None),
        change(400, 200, lc(0.0, 100.0), None),
    );
    assert!((big / small - 1.0).abs() < 0.15, "clarity {big} vs {small}");
    // Texture at its reference scale and at half of it.
    let (big, small) = (
        change(512, 256, lc(100.0, 0.0), Some(1.0)),
        change(256, 128, lc(100.0, 0.0), Some(0.5)),
    );
    assert!((big / small - 1.0).abs() < 0.2, "texture {big} vs {small}");
}

#[test]
fn headroom_limiter_stays_in_range() {
    // Headroom limiter: slope 1 near zero, never leaves 0..1.
    assert!((headroom_limit(0.5, 0.001) - 0.001).abs() < 1e-6);
    for l in [0.0f32, 0.01, 0.3, 0.9, 0.999, 1.0] {
        for d in [-5.0f32, -0.3, -0.01, 0.01, 0.3, 5.0] {
            let out = l + headroom_limit(l, d);
            assert!((0.0..=1.0).contains(&out), "l {l} d {d} -> {out}");
            assert!(headroom_limit(l, d) * d >= 0.0, "never reverses the change");
        }
    }
}

#[test]
fn deterministic() {
    let original = scene(211, 157);
    let run = || {
        let mut img = original.clone();
        apply_scaled(&mut img, &lc(63.0, -41.0), &K, 0.7);
        img.rgb
    };
    assert_eq!(run(), run());
}

#[test]
fn subsampled_guided_base_matches_full_resolution() {
    // The fast (subsampled) guided filter stays close to the exact one, at
    // Clarity-like and Texture-like radii.
    let (w, h) = (300, 200);
    let l = encoded(&scene(w, h));
    for (radius, eps, low) in [
        (24.0, 0.01, GUIDED_LOW_RES_RADIUS),
        (60.0, 0.01, GUIDED_LOW_RES_RADIUS),
        (10.0, 0.004, 5.0),
    ] {
        let fast = guided_base(&l, w, h, radius, eps, low);
        let exact = crate::filters::guided_filter(&l, &l, w, h, radius as usize, eps);
        let err: Vec<f32> = fast
            .iter()
            .zip(&exact)
            .map(|(a, b)| (a - b).abs())
            .collect();
        let mean_err = err.iter().sum::<f32>() / err.len() as f32;
        let max_err = err.iter().cloned().fold(0.0, f32::max);
        assert!(mean_err < 0.003, "r {radius}: mean abs error {mean_err}");
        assert!(max_err < 0.05, "r {radius}: max abs error {max_err}");
    }
}

/// RMS change (encoded L) away from the image border.
fn interior_rms_change(a: &Image, b: &Image, margin: usize) -> f32 {
    let (la, lb) = (encoded(a), encoded(b));
    let (w, h) = (a.width, a.height);
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for y in margin..h - margin {
        for x in margin..w - margin {
            let d = f64::from(la[y * w + x] - lb[y * w + x]);
            sum += d * d;
            n += 1;
        }
    }
    (sum / n as f64).sqrt() as f32
}

#[test]
fn texture_strength_is_continuous_in_scale() {
    // The same picture (a grating with a 60 px period at the reference)
    // rendered at preview scales, including ones whose box radius is not
    // a whole number of pixels: Texture must act about equally strongly.
    let tau = std::f32::consts::TAU;
    let effect = |scale: f32| {
        let period = 60.0 * scale;
        let n = (6.0 * period).max(64.0) as usize;
        let original = grey(n, n, |x, y| {
            let (u, v) = (x as f32 / period, y as f32 / period);
            0.45 + 0.04 * (tau * u).sin() * (tau * v).cos()
        });
        let mut out = original.clone();
        apply_scaled(&mut out, &lc(100.0, 0.0), &K, scale);
        interior_rms_change(&original, &out, n / 6)
    };
    let reference = effect(1.0);
    for scale in [0.75, 0.6, 0.5, 0.35, 0.3, 0.25, 0.2, 0.15] {
        let e = effect(scale);
        assert!(
            (e / reference - 1.0).abs() < 0.1,
            "scale {scale}: {e} vs {reference} at full size"
        );
    }
}

#[test]
fn preview_matches_downsampled_export() {
    // Texture on a full-size render, box-downsampled by `f`, against
    // Texture on the box-downsampled original at 1/f of the scale.
    let (w, h) = (960, 640);
    let tau = std::f32::consts::TAU;
    let original = grey(w, h, |x, y| {
        let (xf, yf) = (x as f32, y as f32);
        0.45 + 0.03 * (tau * xf / 47.0).sin() * (tau * yf / 61.0).cos()
            + 0.02 * (tau * (xf + yf) / 83.0).sin()
    });
    let shrink = |img: &Image, f: usize| {
        let (wl, hl) = (img.width / f, img.height / f);
        Image::from_fn(wl, hl, |x, y| {
            let mut acc = [0.0f32; 3];
            for dy in 0..f {
                for dx in 0..f {
                    let i = ((y * f + dy) * img.width + x * f + dx) * 3;
                    for (a, &v) in acc.iter_mut().zip(&img.rgb[i..i + 3]) {
                        *a += v;
                    }
                }
            }
            acc.map(|v| v / (f * f) as f32)
        })
    };
    let mut full = original.clone();
    apply_scaled(&mut full, &lc(100.0, 0.0), &K, 1.0);
    for f in [2usize, 3, 4, 5, 6, 7, 8] {
        let small = shrink(&original, f);
        let export = shrink(&full, f);
        let mut preview = small.clone();
        apply_scaled(&mut preview, &lc(100.0, 0.0), &K, 1.0 / f as f32);
        let margin = 60 / f;
        let (e, p) = (
            interior_rms_change(&small, &export, margin),
            interior_rms_change(&small, &preview, margin),
        );
        assert!(
            (p / e - 1.0).abs() < 0.1,
            "1/{f}: preview {p} vs export {e}"
        );
    }
}

#[test]
fn saturated_colours_keep_their_hue_after_clamping() {
    // A saturated ProPhoto blue: mid-grey luminance (full Clarity weight)
    // with one channel near white. Brightening must not push that channel
    // past 1, where the caller's clamp would change the channel ratios.
    let original = Image::from_fn(200, 200, |x, y| {
        let f = 1.0 + 0.15 * ((x as f32 / 6.0).sin() * (y as f32 / 9.0).cos());
        [0.1 * f, 0.1 * f, 0.85 * f]
    });
    let mut out = original.clone();
    apply_scaled(&mut out, &lc(100.0, 100.0), &K, 0.3);
    assert!(
        rms_change(&original, &out) > 0.003,
        "the edit did something"
    );
    for (a, b) in original.rgb.chunks(3).zip(out.rgb.chunks(3)) {
        assert!(b[2] <= 1.0, "{a:?} -> {b:?}");
        let (ra, rb) = (a[2] / a[0], b[2].clamp(0.0, 1.0) / b[0].clamp(0.0, 1.0));
        assert!((ra - rb).abs() < 1e-4 * ra, "{a:?} -> {b:?}");
    }
}

#[test]
fn non_finite_pixels_stay_local() {
    let (w, h) = (600, 400);
    let base = Image::from_fn(w, h, |x, y| {
        [0.2 + 0.1 * ((x as f32 / 7.0).sin() * (y as f32 / 5.0).cos()); 3]
    });
    let bad_px = 200 * w + 300;
    let far = |k: usize| (k % w).abs_diff(300) > 60 || (k / w).abs_diff(200) > 60;
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30] {
        for p in [lc(50.0, 0.0), lc(0.0, 50.0), lc(-80.0, 70.0)] {
            let mut clean = base.clone();
            apply(&mut clean, &p, &K);
            let mut img = base.clone();
            img.rgb[bad_px * 3] = bad;
            let before = img.rgb[bad_px * 3..bad_px * 3 + 3].to_vec();
            apply(&mut img, &p, &K);
            let pixels = img.rgb.chunks(3).zip(clean.rgb.chunks(3)).enumerate();
            for (k, (px, reference)) in pixels {
                if k == bad_px {
                    // The bad pixel itself passes through unchanged.
                    let same = px
                        .iter()
                        .zip(&before)
                        .all(|(a, b)| a == b || (a.is_nan() && b.is_nan()));
                    assert!(same, "{bad} {p:?}: {px:?}");
                    continue;
                }
                assert!(px.iter().all(|v| v.is_finite()), "{bad} {p:?} at {k}");
                if far(k) {
                    // Far from it the result is as without it.
                    let d = (px[1] - reference[1]).abs();
                    assert!(d < 1e-4, "{bad} {p:?} at {k}: {d}");
                }
            }
        }
    }
}

#[test]
fn fractional_box_blur_is_continuous() {
    let (w, h) = (53, 37);
    let p: Vec<f32> = (0..w * h)
        .map(|i| ((i % w) as f32 * 0.37 + (i / w) as f32 * 0.11).sin())
        .collect();
    let max_diff = |a: &[f32], b: &[f32]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    };
    // Whole radii: the same as the shared box blur.
    for r in [1usize, 2, 5, 40] {
        let err = max_diff(
            &frac_box_blur(&p, w, h, r as f32),
            &crate::filters::box_blur(&p, w, h, r),
        );
        assert!(err < 1e-5, "r {r}: {err}");
    }
    // Fractional radii vary continuously, and a constant stays constant.
    let err = max_diff(
        &frac_box_blur(&p, w, h, 2.999),
        &crate::filters::box_blur(&p, w, h, 3),
    );
    assert!(err < 1e-3, "r -> 3: {err}");
    let flat = frac_box_blur(&vec![0.7; w * h], w, h, 2.4);
    assert!(flat.iter().all(|v| (v - 0.7).abs() < 1e-6));
}

#[test]
fn strengths_round_trip_through_json() {
    let k: LocalStrengths = serde_json::from_str(r#"{"clarity_gain": 0.5}"#).unwrap();
    assert_eq!(k.clarity_gain, 0.5);
    assert_eq!(k.texture_gain, DEFAULT_STRENGTHS.texture_gain);
    let round: LocalStrengths = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
    assert_eq!(round, k);
    assert_eq!(LocalStrengths::default(), DEFAULT_STRENGTHS);
}

/// Timing on a 24 MP frame: `cargo test --release -p amb-engine -- --ignored --nocapture local`.
#[test]
#[ignore]
fn timing_24mp() {
    let original = scene(6000, 4000);
    for p in [lc(0.0, 50.0), lc(50.0, 0.0), lc(50.0, 50.0)] {
        let mut img = original.clone();
        let t = std::time::Instant::now();
        apply(&mut img, &p, &K);
        eprintln!("{p:?}: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    }
}
