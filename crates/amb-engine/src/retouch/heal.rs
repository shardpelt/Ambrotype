// SPDX-License-Identifier: GPL-3.0-or-later
//! The clone and heal maths: finding where a spot's donor lines up, and blending it in.

use super::{Placed, sample};
use crate::buffer::{Image, luminance_weights};
use crate::filters::box_blur;
use rayon::prelude::*;

/// Side of the tiles (pixels) a thinly painted spot is healed in, how often a
/// tile is halved before the fill goes on over the whole box, and what a tile
/// reads around itself: the band's margin (40) and smoothing (12), the last
/// smoothing (12) and what the halvings reach. All multiples of 2^`HALVINGS`.
const TILE: usize = 256;
const HALVINGS: usize = 3;
const AROUND: usize = 80;

/// The donor offset (output pixels) whose surroundings best match the
/// spot's, for the spot's own shape (a round spot or a brushed stroke).
/// Candidates lie in 24 directions, just clear of the spot along each one and
/// further out; each is scored on the band around the spot: how far the
/// donor's band differs from the spot's (log luminance; for a heal, which
/// evens out brightness, mostly in shape, a little in level), plus how far
/// the donor's inside strays from what its own band predicts (a donor
/// holding an object or a line does), how different its fine texture is from
/// the band's, and its distance. A donor may not overlap the spot.
pub(super) fn search_offset(
    img: &Image,
    p: &Placed,
    clone: bool,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
) -> (f64, f64) {
    let margin = (p.radius * 0.35).clamp(3.0, 40.0) as usize;
    let (ex0, ey0) = (p.x0.saturating_sub(margin), p.y0.saturating_sub(margin));
    let ex1 = (p.x0 + p.w + margin).min(img.width);
    let ey1 = (p.y0 + p.h + margin).min(img.height);
    let (ew, eh) = (ex1 - ex0, ey1 - ey0);
    let mut mask = vec![0.0f32; ew * eh];
    for j in 0..p.h {
        for i in 0..p.w {
            if p.alpha[j * p.w + i] > 0.01 {
                mask[(p.y0 - ey0 + j) * ew + (p.x0 - ex0 + i)] = 1.0;
            }
        }
    }
    let near = box_blur(&mask, ew, eh, margin);
    let (mut band, mut inside) = (Vec::new(), Vec::new());
    for j in 0..eh {
        for i in 0..ew {
            let k = j * ew + i;
            let pt = ((ex0 + i) as f64, (ey0 + j) as f64);
            if mask[k] > 0.0 {
                inside.push(pt);
            } else if near[k] > 0.0 {
                band.push(pt);
            }
        }
    }
    // A few hundred points each is plenty to compare.
    let thin = |v: Vec<(f64, f64)>, n: usize| -> Vec<(f64, f64)> {
        let step = v.len().div_ceil(n).max(1);
        v.into_iter().step_by(step).collect()
    };
    let (band, inside) = (thin(band, 600), thin(inside, 400));
    if band.is_empty() || inside.is_empty() {
        return (p.radius.max(1.0) * 2.2, 0.0);
    }
    // Log luminance with a floor, as the eye sees it: plain logs blow the
    // noise of near-black areas up into differences that swamp the rest.
    let lw = luminance_weights();
    let luma = |pts: &[(f64, f64)], (dx, dy): (f64, f64)| -> Vec<f64> {
        pts.iter()
            .map(|&(x, y)| {
                let p = sample(img, x + dx, y + dy);
                ((lw[0] * p[0] + lw[1] * p[1] + lw[2] * p[2]).max(0.0) as f64 + 0.005).ln()
            })
            .collect()
    };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let var = |v: &[f64]| {
        let m = mean(v);
        v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64
    };
    // Fine texture: the difference to the pixel two to the right.
    let fine = |pts: &[(f64, f64)], (dx, dy): (f64, f64)| -> f64 {
        let a = luma(pts, (dx, dy));
        let b = luma(pts, (dx + 2.0, dy));
        (a.iter().zip(&b).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
    };
    let target = luma(&band, (0.0, 0.0));
    let target_fine = fine(&band, (0.0, 0.0));
    // How each inside point is guessed from the band (inverse squared
    // distance weights); the same for every candidate, as both move together.
    let guess: Vec<Vec<f32>> = inside
        .iter()
        .map(|&(x, y)| {
            let w: Vec<f64> = band
                .iter()
                .map(|&(bx, by)| 1.0 / ((bx - x).powi(2) + (by - y).powi(2)).max(1.0))
                .collect();
            let total: f64 = w.iter().sum();
            w.iter().map(|v| (v / total) as f32).collect()
        })
        .collect();
    let in_mask = |x: f64, y: f64| {
        let (i, j) = (x.round() - ex0 as f64, y.round() - ey0 as f64);
        i >= 0.0
            && j >= 0.0
            && (i as usize) < ew
            && (j as usize) < eh
            && mask[j as usize * ew + i as usize] > 0.0
    };
    // The spot's width along each direction, so a donor clears it.
    let clearance: Vec<(f64, f64, f64)> = (0..24)
        .map(|d| {
            let t = d as f64 / 24.0 * std::f64::consts::TAU;
            let (ux, uy) = (t.cos(), t.sin());
            let proj = inside.iter().map(|&(x, y)| x * ux + y * uy);
            let (lo, hi) = proj.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
            (ux, uy, hi - lo + margin as f64)
        })
        .collect();
    // Distance counts in the spot's narrowest width: beside a long stroke
    // is near, along it is far.
    let thinnest = clearance
        .iter()
        .map(|c| c.2)
        .fold(f64::INFINITY, f64::min)
        .max(1.0);
    let mut best = ((p.radius.max(1.0) * 2.2, 0.0), f64::INFINITY);
    for &(ux, uy, clear) in &clearance {
        for k in [1.0, 1.35, 1.8, 2.5] {
            let off = ((ux * clear * k).round(), (uy * clear * k).round());
            // The donor and its band must be in the picture.
            let (bx0, by0, bx1, by1) = (
                ex0 as f64 + off.0,
                ey0 as f64 + off.1,
                ex1 as f64 + off.0,
                ey1 as f64 + off.1,
            );
            if bx0 < x0 || by0 < y0 || bx1 > x1 || by1 > y1 {
                continue;
            }
            let overlap = inside
                .iter()
                .filter(|&&(x, y)| in_mask(x + off.0, y + off.1))
                .count();
            if overlap * 50 > inside.len() {
                continue;
            }
            let around = luma(&band, off);
            let diff: Vec<f64> = around.iter().zip(&target).map(|(a, t)| a - t).collect();
            let shape = if clone {
                diff.iter().map(|e| e * e).sum::<f64>() / diff.len() as f64
            } else {
                // The heal evens out brightness, but brightening a much
                // darker donor brings up its noise and faint lines with it.
                var(&diff) + 0.5 * mean(&diff).powi(2)
            };
            // Something in the donor that its own band doesn't explain (an
            // object, a streak) would be carried into the spot: how far its
            // inside is from what its band predicts there.
            let inner = luma(&inside, off);
            let structure = inner
                .iter()
                .zip(&guess)
                .map(|(v, w)| {
                    let g: f64 = w.iter().zip(&around).map(|(&w, a)| w as f64 * a).sum();
                    (v - g).powi(2)
                })
                .sum::<f64>()
                / inner.len() as f64;
            let texture = (fine(&inside, off) - target_fine).powi(2);
            // Near donors are likelier to match: the scene changes with
            // distance, which the band alone may not show.
            let far = 0.004 * (off.0.hypot(off.1) / thinnest);
            let score = shape + structure + texture + far;
            if score < best.1 {
                best = (off, score);
            }
        }
    }
    best.0
}

/// A pixel to write: where, and its value.
type Write = (usize, usize, [f32; 3]);

pub(super) fn heal_one(img: &mut Image, p: &Placed, offset: (f64, f64), clone: bool) {
    // Whole pixels: a fractional offset would blur the donor's texture.
    let offset = (offset.0.round(), offset.1.round());
    // Read everything from `img` as it was, then write the spot's box: the
    // results are held back (a box of pixels), so the photo isn't copied.
    let snapshot: &Image = img;
    let edge = Edge::of(snapshot, p, offset);
    let whole = (0, 0, edge.w, edge.h);
    let writes: Vec<Write> = if clone {
        edge.blend(whole, None)
    } else if let Some(tiles) = edge.tiles() {
        edge.heal_tiles(&tiles)
    } else {
        let known = edge.known(whole);
        let field = [0, 1, 2].map(|c| {
            let band = edge.band(whole, &known, c);
            edge.soften(whole, &known, push_pull(&band, &known.at, edge.w, edge.h))
        });
        edge.blend(whole, Some((whole, &field)))
    };
    for (x, y, v) in writes {
        img.set(x, y, v);
    }
}

/// Part of an [`Edge`]'s box: x, y, width and height.
type Window = (usize, usize, usize, usize);

/// Where the correction is measured in a window (1, else 0), and how much of
/// that is near each pixel.
struct Known {
    at: Vec<f32>,
    near: Vec<f32>,
}

/// The heal's correction, log(target) − log(donor) per channel, over the
/// spot's box and a margin: measured in a band just outside the spot,
/// smoothed there, and carried smoothly across the inside (a membrane, by
/// push-pull interpolation). Brightness, colour and curved shading carry
/// over from the edge all round; the donor's texture stays.
struct Edge<'a> {
    snapshot: &'a Image,
    p: &'a Placed,
    offset: (f64, f64),
    margin: usize,
    smooth: usize,
    /// The box with its margin, in the picture.
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
}

impl Edge<'_> {
    fn of<'a>(snapshot: &'a Image, p: &'a Placed, offset: (f64, f64)) -> Edge<'a> {
        let margin = (p.radius * 0.35).clamp(3.0, 40.0) as usize;
        let (x0, y0) = (p.x0.saturating_sub(margin), p.y0.saturating_sub(margin));
        Edge {
            snapshot,
            p,
            offset,
            margin,
            smooth: (p.radius * 0.15).clamp(1.0, 12.0) as usize,
            x0,
            y0,
            w: (p.x0 + p.w + margin).min(snapshot.width) - x0,
            h: (p.y0 + p.h + margin).min(snapshot.height) - y0,
        }
    }

    /// The spot's alpha at (x, y) of the box, 0 in its margin.
    fn alpha(&self, x: usize, y: usize) -> f32 {
        let (i, j) = (x + self.x0, y + self.y0);
        if i < self.p.x0 || j < self.p.y0 {
            return 0.0;
        }
        let (i, j) = (i - self.p.x0, j - self.p.y0);
        if i < self.p.w && j < self.p.h {
            self.p.alpha[j * self.p.w + i]
        } else {
            0.0
        }
    }

    /// The band outside the spot.
    fn known(&self, (x0, y0, w, h): Window) -> Known {
        let inside: Vec<f32> = (0..w * h)
            .map(|k| f32::from(self.alpha(x0 + k % w, y0 + k / w) > 0.01))
            .collect();
        let near = box_blur(&inside, w, h, self.margin);
        let at: Vec<f32> = (0..w * h)
            .map(|k| f32::from(inside[k] == 0.0 && near[k] > 0.0))
            .collect();
        let near = box_blur(&at, w, h, self.smooth);
        Known { at, near }
    }

    /// The correction measured in the band, for channel `c`, smoothed along
    /// it so the texture of either side doesn't print into the correction.
    fn band(&self, (x0, y0, w, h): Window, known: &Known, c: usize) -> Vec<f32> {
        let mut v = vec![0.0f32; w * h];
        for (k, v) in v.iter_mut().enumerate().filter(|(k, _)| known.at[*k] > 0.0) {
            let (x, y) = (self.x0 + x0 + k % w, self.y0 + y0 + k / w);
            let t = self.snapshot.get(x, y)[c];
            let (dx, dy) = (x as f64 + self.offset.0, y as f64 + self.offset.1);
            let d = sample(self.snapshot, dx, dy)[c];
            *v = t.max(1e-5).ln() - d.max(1e-5).ln();
        }
        let sum = box_blur(&v, w, h, self.smooth);
        (0..w * h)
            .map(|k| {
                if known.at[k] > 0.0 && known.near[k] > 0.0 {
                    sum[k] / known.near[k]
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// A last smoothing inside only, so coarse levels leave no steps.
    fn soften(&self, (_, _, w, h): Window, known: &Known, mut filled: Vec<f32>) -> Vec<f32> {
        let soft = box_blur(&filled, w, h, self.smooth.max(2));
        for (k, v) in filled.iter_mut().enumerate() {
            if known.at[k] == 0.0 {
                *v = soft[k];
            }
        }
        filled
    }

    /// The spot's pixels in a window, blended in. `field` is the correction
    /// in a window that holds this one; a clone has none.
    fn blend(&self, (x0, y0, w, h): Window, field: Option<(Window, &[Vec<f32>; 3])>) -> Vec<Write> {
        let mut writes = Vec::new();
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let a = self.alpha(x, y);
                if a <= 0.0 {
                    continue;
                }
                let (px, py) = (self.x0 + x, self.y0 + y);
                let (dx, dy) = (px as f64 + self.offset.0, py as f64 + self.offset.1);
                let mut d = sample(self.snapshot, dx, dy);
                if let Some(((fx, fy, fw, _), f)) = field {
                    let k = (y - fy) * fw + (x - fx);
                    for c in 0..3 {
                        d[c] *= f[c][k].clamp(-6.0, 6.0).exp();
                    }
                }
                let t = self.snapshot.get(px, py);
                writes.push((px, py, [0, 1, 2].map(|c| t[c] + (d[c] - t[c]) * a)));
            }
        }
        writes
    }

    /// The tiles whose pixels are within the margin of a painted one, for a
    /// spot that fills so little of its box (a wire from corner to corner)
    /// that they are less work than the box.
    fn tiles(&self) -> Option<Vec<Window>> {
        let side = TILE + 2 * AROUND;
        if side * side >= self.w * self.h {
            return None;
        }
        let across = self.w.div_ceil(TILE);
        let mut near = vec![false; across * self.h.div_ceil(TILE)];
        let p = self.p;
        for (k, _) in p.alpha.iter().enumerate().filter(|(_, a)| **a > 0.0) {
            let (x, y) = (p.x0 - self.x0 + k % p.w, p.y0 - self.y0 + k / p.w);
            for y in [
                y.saturating_sub(self.margin),
                (y + self.margin).min(self.h - 1),
            ] {
                for x in [
                    x.saturating_sub(self.margin),
                    (x + self.margin).min(self.w - 1),
                ] {
                    near[y / TILE * across + x / TILE] = true;
                }
            }
        }
        let tiles: Vec<Window> = (0..near.len())
            .filter(|&k| near[k])
            .map(|k| {
                let (x, y) = (k % across * TILE, k / across * TILE);
                (x, y, TILE.min(self.w - x), TILE.min(self.h - y))
            })
            .collect();
        (tiles.len() * side * side < self.w * self.h).then_some(tiles)
    }

    /// The heal of [`heal_one`], in tiles. Each measures its band and halves
    /// it `HALVINGS` times; the fill goes on from there over the whole box,
    /// small by then, and comes back up in each tile.
    fn heal_tiles(&self, tiles: &[Window]) -> Vec<Write> {
        let scale = 1 << HALVINGS;
        let (cw, ch) = (self.w.div_ceil(scale), self.h.div_ceil(scale));
        // What a tile reads: its pixels and some around them.
        let around = |&(x, y, w, h): &Window| {
            let (x0, y0) = (x.saturating_sub(AROUND), y.saturating_sub(AROUND));
            let (x1, y1) = (x + w + AROUND, y + h + AROUND);
            (x0, y0, x1.min(self.w) - x0, y1.min(self.h) - y0)
        };
        type Part = (Window, Known, [Vec<f32>; 3]);
        let parts: Vec<Part> = tiles
            .par_iter()
            .map(|tile| {
                let window = around(tile);
                let known = self.known(window);
                let bands = [0, 1, 2].map(|c| self.band(window, &known, c));
                (window, known, bands)
            })
            .collect();
        let coarse = [0, 1, 2].map(|c| {
            let (mut values, mut weight) = (vec![0.0f32; cw * ch], vec![0.0f32; cw * ch]);
            let halved: Vec<_> = parts
                .par_iter()
                .map(|((_, _, w, h), known, bands)| {
                    let (mut v, mut k) = (bands[c].clone(), known.at.clone());
                    let (mut w, mut h) = (*w, *h);
                    for _ in 0..HALVINGS {
                        (v, k) = pull(&v, &k, w, h);
                        (w, h) = (w.div_ceil(2), h.div_ceil(2));
                    }
                    (v, k, w)
                })
                .collect();
            for ((tile, part), (v, k, vw)) in tiles.iter().zip(&parts).zip(&halved) {
                let (x0, y0) = (part.0.0 / scale, part.0.1 / scale);
                let (left, top) = (tile.0 / scale, tile.1 / scale);
                for y in top..top + tile.3.div_ceil(scale) {
                    for x in left..left + tile.2.div_ceil(scale) {
                        let from = (y - y0) * vw + x - x0;
                        values[y * cw + x] = v[from];
                        weight[y * cw + x] = k[from];
                    }
                }
            }
            push_pull(&values, &weight, cw, ch)
        });
        tiles
            .par_iter()
            .zip(&parts)
            .flat_map_iter(|(&tile, (window, known, bands))| {
                let (x0, y0, w, h) = *window;
                let field = [0, 1, 2].map(|c| {
                    let up = |cells: usize, rows: usize| -> Vec<f32> {
                        let row = |y: usize| {
                            let from = (y0 / scale + y) * cw + x0 / scale;
                            &coarse[c][from..from + cells]
                        };
                        (0..rows).flat_map(row).copied().collect()
                    };
                    let filled = push_down(&bands[c], &known.at, (w, h), HALVINGS, &up);
                    self.soften(*window, known, filled)
                });
                self.blend(tile, Some((*window, &field)))
            })
            .collect()
    }
}

/// Fill the unknown (`weight` 0) values of a plane smoothly from the known
/// ones: average down to coarser levels until everything is covered, then
/// fill each level's gaps from the one above (Gortler et al.'s push-pull).
fn push_pull(values: &[f32], weight: &[f32], w: usize, h: usize) -> Vec<f32> {
    if w <= 1 && h <= 1 || weight.iter().all(|&k| k >= 1.0) {
        return values.to_vec();
    }
    let (cv, cwgt) = pull(values, weight, w, h);
    if cwgt.iter().all(|&k| k == 0.0) {
        return values.to_vec();
    }
    let coarse = push_pull(&cv, &cwgt, w.div_ceil(2), h.div_ceil(2));
    push(values, weight, w, h, &coarse)
}

/// [`push_pull`] of one tile: `levels` down, the filled level there from `top`
/// (given its width and height), and up again.
fn push_down(
    values: &[f32],
    weight: &[f32],
    (w, h): (usize, usize),
    levels: usize,
    top: &dyn Fn(usize, usize) -> Vec<f32>,
) -> Vec<f32> {
    if levels == 0 {
        return top(w, h);
    }
    let (cv, cwgt) = pull(values, weight, w, h);
    let half = (w.div_ceil(2), h.div_ceil(2));
    push(
        values,
        weight,
        w,
        h,
        &push_down(&cv, &cwgt, half, levels - 1, top),
    )
}

/// The next coarser level: the mean of what is known, and how much is.
fn pull(values: &[f32], weight: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut cv = vec![0.0f32; cw * ch];
    let mut cwgt = vec![0.0f32; cw * ch];
    for j in 0..h {
        for i in 0..w {
            let (k, ck) = (j * w + i, (j / 2) * cw + i / 2);
            cv[ck] += values[k] * weight[k];
            cwgt[ck] += weight[k];
        }
    }
    for k in 0..cw * ch {
        if cwgt[k] > 0.0 {
            cv[k] /= cwgt[k];
        }
        cwgt[k] = cwgt[k].min(1.0);
    }
    (cv, cwgt)
}

/// A level's gaps filled from the coarser one, bilinear.
fn push(values: &[f32], weight: &[f32], w: usize, h: usize, coarse: &[f32]) -> Vec<f32> {
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let up = |x: f32, y: f32| {
        let x = (x / 2.0 - 0.25).clamp(0.0, (cw - 1) as f32);
        let y = (y / 2.0 - 0.25).clamp(0.0, (ch - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(cw - 1), (y0 + 1).min(ch - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let g = |xx: usize, yy: usize| coarse[yy * cw + xx];
        let top = g(x0, y0) + (g(x1, y0) - g(x0, y0)) * fx;
        let bot = g(x0, y1) + (g(x1, y1) - g(x0, y1)) * fx;
        top + (bot - top) * fy
    };
    (0..w * h)
        .map(|k| {
            let a = weight[k].min(1.0);
            values[k] * a + up((k % w) as f32, (k / w) as f32) * (1.0 - a)
        })
        .collect()
}
