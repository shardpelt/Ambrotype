// SPDX-License-Identifier: GPL-3.0-or-later
//! The polygon mask (ours): full inside an outline, none outside, with a
//! smoothstep across a soft edge centred on the outline. A self-crossing
//! outline is filled even-odd, as a lasso drawn over itself is in most
//! editors.

use super::*;

/// Fill `plane` (`w` wide) with the polygon through `points` (image
/// fractions), its soft edge `feather` frame widths wide.
pub(super) fn draw(
    plane: &mut [f32],
    w: usize,
    frame: &Frame,
    points: &[(f64, f64)],
    feather: f64,
) {
    if points.len() < 3 || w == 0 {
        return;
    }
    let pts: Vec<(f64, f64)> = points.iter().map(|&(u, v)| frame.pixel(u, v)).collect();
    let half = (feather * frame.width).max(0.0) / 2.0;
    // Far outside the outline's box (plus the soft edge) nothing is selected.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in &pts {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    // All points in one place have no inside, so no soft edge either.
    if x0 == x1 && y0 == y1 {
        return;
    }
    let (x0, y0, x1, y1) = (
        x0 - half - 1.0,
        y0 - half - 1.0,
        x1 + half + 1.0,
        y1 + half + 1.0,
    );
    plane.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            let (fx, fy) = frame.source(x as f64, y as f64);
            if fx < x0 || fx > x1 || fy < y0 || fy > y1 {
                continue;
            }
            *v = alpha(&pts, fx, fy, half) as f32;
        }
    });
}

/// The polygon's alpha at (`x`, `y`) (frame pixels): the signed distance to
/// the outline (positive inside) through a smoothstep from −`half` to `half`.
pub(super) fn alpha(pts: &[(f64, f64)], x: f64, y: f64, half: f64) -> f64 {
    let mut inside = false;
    let mut d2 = f64::MAX;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (ax, ay) = pts[j];
        let (bx, by) = pts[i];
        // Even-odd: count the edges a ray to the right crosses.
        if (ay > y) != (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay) {
            inside = !inside;
        }
        let (ex, ey) = (bx - ax, by - ay);
        let len2 = ex * ex + ey * ey;
        let t = if len2 > 0.0 {
            (((x - ax) * ex + (y - ay) * ey) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (dx, dy) = (x - ax - t * ex, y - ay - t * ey);
        d2 = d2.min(dx * dx + dy * dy);
        j = i;
    }
    let d = d2.sqrt();
    let signed = if inside { d } else { -d };
    if half <= 0.0 {
        return if inside { 1.0 } else { 0.0 };
    }
    smoothstep(-half, half, signed)
}
