// SPDX-License-Identifier: GPL-3.0-or-later
//! Dust and hair along a drawn line: the line is cut into pieces, each found and
//! snapped to the scratch like a spot.

use super::*;

/// Most pieces one scratch line is cut into; inside the picture it needs ~50.
pub(super) const MAX_LINE_PIECES: usize = 1024;

/// The part of `a`–`b` inside `0..w` × `0..h` (Liang-Barsky), or `None`.
fn clip_segment(a: (f64, f64), b: (f64, f64), w: f64, h: f64) -> Option<((f64, f64), (f64, f64))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        let p = p + 0.0; // -0.0 to 0.0; then q / 0 is +inf (inside) or -inf (a miss)
        let r = q / p;
        t0 = t0.max(if p < 0.0 { r } else { f64::MIN });
        t1 = t1.min(if p < 0.0 { f64::MAX } else { r });
    }
    let at = |t: f64| (a.0 + dx * t, a.1 + dy * t);
    ((a.0 + a.1 + dx + dy).is_finite() && t0 <= t1).then(|| (at(t0), at(t1)))
}

/// A straight scratch along a line drawn from `a` to `b` (pixels), as
/// pieces of at most 160 pixels (at 4,000 on the long side), each moved
/// onto the scratch on its own, so a scratch that drifts a little is
/// followed, and each healed from its own side. **Ours.** Where two pieces
/// meet, their ends are joined halfway.
pub fn line(rgb: &[f32], w: usize, h: usize, a: (f64, f64), b: (f64, f64)) -> Vec<Defect> {
    // Cut to the picture first: the ends come from outside, maybe 1e6 px away.
    let Some((a, b)) = clip_segment(a, b, w as f64, h as f64) else {
        return Vec::new();
    };
    let f: Vec<f32> = rgb
        .chunks_exact(3)
        .map(|p| ((p[0] + 2.0 * p[1] + p[2]) / 4.0).max(1e-4).ln())
        .collect();
    let scale = scale_for(w, h);
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    let pieces = ((length / (160.0 * scale)).ceil() as usize).clamp(1, MAX_LINE_PIECES);
    let mut out: Vec<Defect> = (0..pieces)
        .map(|i| {
            let t0 = i as f64 / pieces as f64;
            let t1 = (i + 1) as f64 / pieces as f64;
            let p = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            piece(&f, w, h, p(t0), p(t1))
        })
        .collect();
    for i in 1..out.len() {
        let (end, start) = (out[i - 1].path[1], out[i].path[0]);
        let mid = ((end.0 + start.0) / 2.0, (end.1 + start.1) / 2.0);
        out[i - 1].path[1] = mid;
        out[i].path[0] = mid;
    }
    for d in &mut out {
        d.centre = (
            (d.path[0].0 + d.path[1].0) / 2.0,
            (d.path[0].1 + d.path[1].1) / 2.0,
        );
    }
    out
}

/// One piece of a scratch from `a` to `b`: the line moved onto it (each end
/// up to `reach` pixels across), how wide it is, and a donor beside it.
/// Each end is moved to where the line differs most from the bands on both
/// sides of it, dark or light (a scratch through the emulsion shows light
/// on a negative's scan, one in the base dark). Where nothing stands out,
/// the line stays as drawn, a few pixels wide.
fn piece(f: &[f32], w: usize, h: usize, a: (f64, f64), b: (f64, f64)) -> Defect {
    let at = |x: f64, y: f64| -> Option<f32> {
        let (xi, yi) = (x.round(), y.round());
        (xi >= 0.0 && yi >= 0.0 && xi < w as f64 && yi < h as f64)
            .then(|| f[yi as usize * w + xi as usize])
    };
    let scale = scale_for(w, h);
    let reach = (12.0 * scale).round().max(8.0) as i64;
    let length = (b.0 - a.0).hypot(b.1 - a.1).max(1.0);
    let (ux, uy) = ((b.0 - a.0) / length, (b.1 - a.1) / length);
    let (nx, ny) = (-uy, ux);
    let steps = length.ceil() as usize;
    // The mean along the line from a+oa·n to b+ob·n, offset across by `by`.
    let mean = |oa: f64, ob: f64, by: f64| -> f64 {
        let (mut sum, mut n) = (0.0, 0.0);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let o = oa + (ob - oa) * t + by;
            if let Some(v) = at(
                a.0 + (b.0 - a.0) * t + o * nx,
                a.1 + (b.1 - a.1) * t + o * ny,
            ) {
                sum += v as f64;
                n += 1.0;
            }
        }
        if n > 0.0 { sum / n } else { 0.0 }
    };
    let side = 4.0 * scale.max(1.0);
    // A ridge: darker (or lighter) than both bands, by the smaller step;
    // a picture's edge is a step to one side only.
    let contrast = |oa: f64, ob: f64| {
        let on = mean(oa, ob, 0.0);
        let (c1, c2) = (on - mean(oa, ob, side), on - mean(oa, ob, -side));
        if c1 * c2 > 0.0 {
            c1.signum() * c1.abs().min(c2.abs())
        } else {
            0.0
        }
    };
    // In half pixels. A scratch wider than a pixel gives a plateau of
    // nearly as good lines; its middle is the line.
    let mut tried = Vec::new();
    for oa in -2 * reach..=2 * reach {
        for ob in -2 * reach..=2 * reach {
            let (oa, ob) = (oa as f64 / 2.0, ob as f64 / 2.0);
            tried.push((contrast(oa, ob), oa, ob));
        }
    }
    let top = tried.iter().copied().fold((0.0f64, 0.0, 0.0), |b, t| {
        if t.0.abs() > b.0.abs() { t } else { b }
    });
    let near: Vec<_> = tried
        .iter()
        .filter(|t| t.0 * top.0 > 0.0 && t.0.abs() >= 0.9 * top.0.abs())
        .collect();
    let n = near.len().max(1) as f64;
    let (c, oa, ob) = (
        top.0,
        near.iter().map(|t| t.1).sum::<f64>() / n,
        near.iter().map(|t| t.2).sum::<f64>() / n,
    );
    let snapped = c.abs() >= 0.04;
    let (oa, ob) = if snapped { (oa, ob) } else { (0.0, 0.0) };
    // Its width: the offsets across where the line still differs by half.
    let half_width = if snapped {
        let base = (mean(oa, ob, side * 2.0) + mean(oa, ob, -side * 2.0)) / 2.0;
        let mut r = 0.0;
        for k in 1..=(reach as usize * 2) {
            let o = k as f64 * 0.5;
            let inside = |by: f64| ((mean(oa, ob, by) - base) / c).max(0.0);
            if inside(o).max(inside(-o)) >= 0.5 {
                r = o;
            } else {
                break;
            }
        }
        // No wider than a hair: past that the bands on either side are
        // more likely a second scratch or the picture.
        r.min(3.0 * scale.max(1.0))
    } else {
        1.5 * scale.max(1.0)
    };
    let pa = (a.0 + oa * nx, a.1 + oa * ny);
    let pb = (b.0 + ob * nx, b.1 + ob * ny);
    let radius = half_width + 1.0;
    // The donor: across, on the side whose band is evener.
    let gap = 2.5 * radius + 2.0;
    let evenness = |by: f64| {
        let v: Vec<f64> = (0..=steps)
            .filter_map(|k| {
                let t = k as f64 / steps as f64;
                let o = oa + (ob - oa) * t + by;
                at(
                    a.0 + (b.0 - a.0) * t + o * nx,
                    a.1 + (b.1 - a.1) * t + o * ny,
                )
                .map(f64::from)
            })
            .collect();
        if v.len() < 2 {
            return f64::MAX;
        }
        let m = v.iter().sum::<f64>() / v.len() as f64;
        v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64
    };
    let by = if evenness(gap) <= evenness(-gap) {
        gap
    } else {
        -gap
    };
    Defect {
        centre: ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0),
        radius,
        path: vec![pa, pb],
        donor: (by * nx, by * ny),
        contrast: c.abs(),
        pixels: Vec::new(),
    }
}
