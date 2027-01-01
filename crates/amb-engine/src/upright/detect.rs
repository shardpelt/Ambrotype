// SPDX-License-Identifier: GPL-3.0-or-later
//! The straight edges of a photo: the small copy they are looked for on, and
//! the line-segment detector.

use super::{Segment, UprightStrengths};

/// Integer-factor area average to a long edge of at most `max_edge`.
pub(super) fn shrink(
    rgb: &[f32],
    width: usize,
    height: usize,
    max_edge: usize,
) -> (usize, usize, Vec<f32>) {
    let factor = width.max(height).div_ceil(max_edge).max(1);
    if factor == 1 {
        return (width, height, rgb.to_vec());
    }
    crate::math::block_average(rgb, width, height, factor)
}

/// Square root of luminance, scaled so the 99th percentile is 1.
pub(super) fn luminance(rgb: &[f32]) -> Vec<f32> {
    let mut lum: Vec<f32> = rgb
        .chunks_exact(3)
        .map(|p| (0.25 * (p[0] + 2.0 * p[1] + p[2])).max(0.0))
        .collect();
    let mut sorted: Vec<f32> = lum.iter().step_by(7).copied().collect();
    sorted.sort_by(f32::total_cmp);
    let top = sorted
        .get(sorted.len() * 99 / 100)
        .copied()
        .unwrap_or(1.0)
        .max(1e-6);
    for v in &mut lum {
        *v = (*v / top).min(4.0).sqrt();
    }
    lum
}

/// Straight edges in a `w`×`h` plane. Pixels next to `blank` ones (areas the
/// lens corrections left empty) are ignored, as is a 2-pixel border.
pub fn detect(
    v: &[f32],
    w: usize,
    h: usize,
    blank: Option<&[bool]>,
    k: &UprightStrengths,
) -> Vec<Segment> {
    if w < 8 || h < 8 {
        return Vec::new();
    }
    let n = w * h;
    // A light blur, so stair-stepped and noisy edges keep one direction.
    let v = &blur(v, w, h);
    let mut mag = vec![0.0f32; n];
    let mut angle = vec![0.0f32; n];
    let near_blank = |x: usize, y: usize| {
        blank.is_some_and(|b| (y - 1..=y + 1).any(|yy| (x - 1..=x + 1).any(|xx| b[yy * w + xx])))
    };
    for y in 2..h - 2 {
        for x in 2..w - 2 {
            if near_blank(x, y) {
                continue;
            }
            let p = |dx: isize, dy: isize| {
                v[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
            };
            let gx =
                (p(1, -1) + 2.0 * p(1, 0) + p(1, 1) - p(-1, -1) - 2.0 * p(-1, 0) - p(-1, 1)) / 8.0;
            let gy =
                (p(-1, 1) + 2.0 * p(0, 1) + p(1, 1) - p(-1, -1) - 2.0 * p(0, -1) - p(1, -1)) / 8.0;
            let i = y * w + x;
            mag[i] = gx.hypot(gy);
            // The direction along the edge, with the bright side on the left
            // (so edges of opposite contrast don't join).
            angle[i] = gx.atan2(-gy);
        }
    }

    // Seeds in order of falling gradient (bucketed).
    let threshold = k.gradient as f32;
    let top = mag.iter().copied().fold(0.0f32, f32::max);
    if top <= threshold {
        return Vec::new();
    }
    const BINS: usize = 1024;
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); BINS];
    for (i, &m) in mag.iter().enumerate() {
        if m > threshold {
            let b = (((m - threshold) / (top - threshold)) * (BINS - 1) as f32) as usize;
            buckets[BINS - 1 - b.min(BINS - 1)].push(i as u32);
        }
    }
    let tolerance = (k.direction_tolerance as f32).to_radians();
    let min_length = k.min_length * w.max(h) as f64;
    let mut used = vec![false; n];
    let mut region: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for seed in buckets.iter().flatten() {
        let seed = *seed as usize;
        if used[seed] {
            continue;
        }
        // Grow a region of pixels whose edge direction is within the
        // tolerance of the region's.
        region.clear();
        region.push(seed);
        used[seed] = true;
        let (mut sx, mut sy) = (angle[seed].cos(), angle[seed].sin());
        let mut region_angle = angle[seed];
        let mut next = 0;
        while next < region.len() {
            let i = region[next];
            next += 1;
            let (x, y) = (i % w, i / w);
            for yy in y - 1..=y + 1 {
                for xx in x - 1..=x + 1 {
                    let j = yy * w + xx;
                    if used[j] || mag[j] <= threshold {
                        continue;
                    }
                    let mut d = (angle[j] - region_angle).abs();
                    if d > std::f32::consts::PI {
                        d = 2.0 * std::f32::consts::PI - d;
                    }
                    if d < tolerance {
                        used[j] = true;
                        region.push(j);
                        sx += angle[j].cos();
                        sy += angle[j].sin();
                        region_angle = sy.atan2(sx);
                    }
                }
            }
        }
        if (region.len() as f64) < 0.5 * min_length {
            continue;
        }
        if let Some(s) = fit_segment(&region, &mag, w, min_length) {
            out.push(s);
        }
    }
    // Normalised coordinates.
    let d = 0.5 * (w as f64).hypot(h as f64);
    let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
    let norm = |p: (f64, f64)| ((p.0 - cx) / d, (p.1 - cy) / d);
    out.into_iter()
        .map(|s: Segment| Segment {
            a: norm(s.a),
            b: norm(s.b),
        })
        .collect()
}

/// Separable Gaussian blur, σ = 1 pixel.
fn blur(v: &[f32], w: usize, h: usize) -> Vec<f32> {
    const K: [f32; 5] = [0.054, 0.244, 0.403, 0.244, 0.054];
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            tmp[y * w + x] = (0..5)
                .map(|i| K[i] * v[y * w + (x + i).saturating_sub(2).min(w - 1)])
                .sum();
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = (0..5)
                .map(|i| K[i] * tmp[(y + i).saturating_sub(2).min(h - 1) * w + x])
                .sum();
        }
    }
    out
}

/// The segment a region of edge pixels stands for, in pixels: its
/// gradient-weighted principal axis, kept if it is long, thin and well
/// filled.
fn fit_segment(region: &[usize], mag: &[f32], w: usize, min_length: f64) -> Option<Segment> {
    let (mut sw, mut mx, mut my) = (0.0f64, 0.0f64, 0.0f64);
    for &i in region {
        let m = mag[i] as f64;
        sw += m;
        mx += m * (i % w) as f64;
        my += m * (i / w) as f64;
    }
    let (mx, my) = (mx / sw, my / sw);
    let (mut sxx, mut syy, mut sxy) = (0.0f64, 0.0f64, 0.0f64);
    for &i in region {
        let m = mag[i] as f64;
        let (dx, dy) = ((i % w) as f64 - mx, (i / w) as f64 - my);
        sxx += m * dx * dx;
        syy += m * dy * dy;
        sxy += m * dx * dy;
    }
    let phi = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (ux, uy) = (phi.cos(), phi.sin());
    let (mut t0, mut t1, mut s0, mut s1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &i in region {
        let (dx, dy) = ((i % w) as f64 - mx, (i / w) as f64 - my);
        let t = dx * ux + dy * uy;
        let s = -dx * uy + dy * ux;
        t0 = t0.min(t);
        t1 = t1.max(t);
        s0 = s0.min(s);
        s1 = s1.max(s);
    }
    let length = t1 - t0 + 1.0;
    let width = s1 - s0 + 1.0;
    let density = region.len() as f64 / (length * width);
    (length >= min_length && width <= (0.15 * length).max(3.0) && density >= 0.4).then_some(
        Segment {
            a: (mx + t0 * ux, my + t0 * uy),
            b: (mx + t1 * ux, my + t1 * uy),
        },
    )
}
