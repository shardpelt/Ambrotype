// SPDX-License-Identifier: GPL-3.0-or-later
//! The local Laplacian filter (Paris, Hasinoff and Kautz, SIGGRAPH 2011), in
//! its fast form (Aubry, Paris, Hasinoff, Kautz and Durand, 2014), written
//! from the papers.
//!
//! For a set of reference levels `g`, the whole picture is remapped around
//! `g` and turned into a Laplacian pyramid. Each coefficient of the answer is
//! read between the two references around the pixel's own value in the
//! picture's Gaussian pyramid, so every pixel is treated as if its
//! surroundings had been remapped around it. Our remap is
//! `u + s·r(u − g)` with `r(d) = d·e^(−d² / 2σ²)`: detail up to about σ is
//! scaled, strong edges are left alone. The filter is linear in `s`, so only what `r`
//! adds is computed: the change, level by level.

use rayon::prelude::*;

use crate::math::smoothstep;

/// Distance between the reference levels (stops).
pub const REFERENCE_STEP: f32 = 0.5;

/// Where `r` is as good as zero, in σ.
const REMAP_REACH: f32 = 5.0;

/// Entries of `r`'s table.
const REMAP_LUT: usize = 2049;

/// A [`Remap::dark`] and a [`Remap::bright`] past any brightness: no fade.
pub const NO_DARK: [f32; 2] = [-1e6, -1e5];
pub const NO_BRIGHT: [f32; 2] = [1e5, 1e6];

/// The least a [`Remap::of_light`] change may leave of a pixel's light.
const LEAST_LEFT: f32 = 1.0 / 16.0;

/// One remap: its range σ in stops, and how much of what it adds each level
/// of the pyramid takes, the finest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Remap {
    /// Light added before the logarithm: the filter sees `log2(Y + floor)`.
    pub floor: f32,
    /// The change is of `Y + floor`, not of `Y` in as many stops. With a
    /// large floor the scale is nearly that of light itself, so softening
    /// keeps a place's mean light; in plain stops it would go to the
    /// geometric mean, which is darker.
    pub of_light: bool,
    pub sigma: f32,
    pub strength: Vec<f32>,
    /// Where it fades out in the dark (stops): nothing below the first, all
    /// of it from the second. Read at the pixel itself, so a dark thing
    /// beside a bright one stays as it is.
    pub dark: [f32; 2],
    /// Where it fades out towards white: all of it up to the first, nothing
    /// from the second. Read at each level's own value, so the light and the
    /// dark half of a detail fade alike and its contrast can't turn round.
    pub bright: [f32; 2],
}

impl Remap {
    /// What the filter sees of the light `y`.
    pub fn level(&self, y: f32) -> f32 {
        (y + self.floor).log2()
    }

    /// The change (stops) of a pixel with the light `y`, where the levels add
    /// up to `sum`.
    pub fn stops(&self, y: f32, sum: f32) -> f32 {
        let change = sum * smoothstep(self.dark[0], self.dark[1], self.level(y));
        if !self.of_light || change == 0.0 || y <= 0.0 {
            return change;
        }
        let light = (y + self.floor) * change.exp2() - self.floor;
        (light / y).max(LEAST_LEFT).log2()
    }
}

/// How far (pixels) the `levels` finest levels reach: down to the level
/// below them and back up. A little of it lies further out, and counts
/// for less than 0.01 %.
pub fn reach(levels: usize) -> usize {
    if levels == 0 { 0 } else { 3 << levels }
}

/// The size of the next coarser level.
pub fn half(n: usize) -> usize {
    n.div_ceil(2)
}

/// A single-channel picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Plane {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Plane {
    pub fn new(w: usize, h: usize) -> Plane {
        Plane {
            w,
            h,
            v: vec![0.0; w * h],
        }
    }
}

/// `r(d) = d·e^(−d² / 2σ²)` as a table.
struct Curve {
    lut: Vec<f32>,
    scale: f32,
}

impl Curve {
    fn new(sigma: f32) -> Curve {
        let sigma = sigma.max(1e-3);
        let end = REMAP_REACH * sigma;
        let mid = (REMAP_LUT / 2) as f32;
        let lut = (0..REMAP_LUT)
            .map(|i| {
                let d = (i as f32 / mid - 1.0) * end;
                d * (-d * d / (2.0 * sigma * sigma)).exp()
            })
            .collect();
        Curve {
            lut,
            scale: mid / end,
        }
    }

    fn at(&self, d: f32) -> f32 {
        let pos = d * self.scale + (REMAP_LUT / 2) as f32;
        if pos <= 0.0 || pos >= (REMAP_LUT - 1) as f32 {
            return 0.0;
        }
        let i = pos as usize;
        let f = pos - i as f32;
        self.lut[i] + (self.lut[i + 1] - self.lut[i]) * f
    }
}

/// `src` (through `map`) blurred by the binomial 1 4 6 4 1 and halved: the
/// next level of a Gaussian pyramid. `tmp` is scratch.
fn down(src: &Plane, map: impl Fn(f32) -> f32 + Sync, tmp: &mut Vec<f32>, out: &mut Plane) {
    let (w, h) = (src.w, src.h);
    let (wl, hl) = (half(w), half(h));
    tmp.resize(wl * h, 0.0);
    tmp.par_chunks_mut(wl)
        .zip(src.v.par_chunks(w))
        .for_each_init(
            || vec![0.0f32; w + 4],
            |line, (dst, row)| {
                for (l, &v) in line[2..].iter_mut().zip(row) {
                    *l = map(v);
                }
                (line[0], line[1]) = (line[2], line[2]);
                (line[w + 2], line[w + 3]) = (line[w + 1], line[w + 1]);
                for (d, s) in dst.iter_mut().zip(line.windows(5).step_by(2)) {
                    *d = (s[0] + s[4] + 4.0 * (s[1] + s[3]) + 6.0 * s[2]) / 16.0;
                }
            },
        );
    (out.w, out.h) = (wl, hl);
    out.v.resize(wl * hl, 0.0);
    out.v.par_chunks_mut(wl).enumerate().for_each(|(j, dst)| {
        let at = |dy: isize| {
            let y = (2 * j as isize + dy).clamp(0, h as isize - 1) as usize;
            &tmp[y * wl..(y + 1) * wl]
        };
        let (a, b, c, d, e) = (at(-2), at(-1), at(0), at(1), at(2));
        for (i, o) in dst.iter_mut().enumerate() {
            *o = (a[i] + e[i] + 4.0 * (b[i] + d[i]) + 6.0 * c[i]) / 16.0;
        }
    });
}

/// The coarse samples a fine one is made of, and their weights: the same
/// binomial, spread over twice the pixels (a sample past the edge is left
/// out, and the others make up for it).
type Taps = [(usize, f32); 3];

fn taps(fine: usize) -> Vec<Taps> {
    let coarse = half(fine);
    (0..fine)
        .map(|x| {
            let i = x / 2;
            let raw: [(isize, f32); 3] = if x % 2 == 0 {
                [
                    (i as isize - 1, 1.0),
                    (i as isize, 6.0),
                    (i as isize + 1, 1.0),
                ]
            } else {
                [(i as isize, 4.0), (i as isize + 1, 4.0), (-1, 0.0)]
            };
            let inside = |j: isize| (0..coarse as isize).contains(&j);
            let sum: f32 = raw.iter().filter(|t| inside(t.0)).map(|t| t.1).sum();
            raw.map(|(j, v)| {
                if inside(j) {
                    (j as usize, v / sum)
                } else {
                    (i, 0.0)
                }
            })
        })
        .collect()
}

/// `p` at the fine pixel whose taps are `tx` and `ty`.
#[inline]
fn up_at(p: &Plane, tx: &Taps, ty: &Taps) -> f32 {
    let mut sum = 0.0;
    for &(y, wy) in ty {
        if wy > 0.0 {
            let row = &p.v[y * p.w..(y + 1) * p.w];
            sum += wy * (row[tx[0].0] * tx[0].1 + row[tx[1].0] * tx[1].1 + row[tx[2].0] * tx[2].1);
        }
    }
    sum
}

/// Add `p` (the next coarser level) to `fine`.
fn add_up(fine: &mut Plane, p: &Plane) {
    let (tx, ty) = (taps(fine.w), taps(fine.h));
    let w = fine.w;
    fine.v.par_chunks_mut(w).zip(&ty).for_each(|(row, ty)| {
        for (o, tx) in row.iter_mut().zip(&tx) {
            *o += up_at(p, tx, ty);
        }
    });
}

/// The reference levels `u` needs, counted from `floor` in steps of
/// [`REFERENCE_STEP`]: the same ones for a photo and for a part of it.
pub(super) fn references(u: &[f32], floor: f32) -> std::ops::RangeInclusive<i32> {
    let (lo, hi) = u
        .par_chunks(1 << 16)
        .map(|c| {
            c.iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| {
                    (a.min(v), b.max(v))
                })
        })
        .reduce(
            || (f32::INFINITY, f32::NEG_INFINITY),
            |a, b| (a.0.min(b.0), a.1.max(b.1)),
        );
    let index = |v: f32| (v - floor) / REFERENCE_STEP;
    index(lo).floor() as i32..=index(hi).ceil() as i32
}

/// What `remap` adds to `u` ([`Remap::level`]) when its levels are this
/// strong: each level's coefficients times its strength, put back together.
/// The dark fade is [`Remap::stops`]'s.
pub(super) fn change(u: &Plane, remap: &Remap, strength: &[f32]) -> Plane {
    // A level needs the one below it, so both sides must still halve.
    let room = (usize::BITS - u.w.max(u.h).max(1).leading_zeros()) as usize;
    let levels = strength.len().min(room);
    if levels == 0 || u.v.is_empty() {
        return Plane::new(u.w, u.h);
    }
    let mut tmp = Vec::new();
    // The picture's Gaussian pyramid (`u` itself is level 0).
    let mut gauss: Vec<Plane> = Vec::new();
    for k in 1..levels {
        let mut next = Plane::default();
        let src = if k == 1 { u } else { &gauss[k - 2] };
        down(src, |v| v, &mut tmp, &mut next);
        gauss.push(next);
    }
    let floor = remap.floor.log2();
    let mut sums: Vec<Plane> = std::iter::once(u)
        .chain(&gauss)
        .take(levels)
        .map(|p| Plane::new(p.w, p.h))
        .collect();
    let taps: Vec<(Vec<Taps>, Vec<Taps>)> = sums.iter().map(|p| (taps(p.w), taps(p.h))).collect();
    let mut remapped = vec![Plane::default(); levels + 1];
    let curve = Curve::new(remap.sigma);
    for j in references(&u.v, floor) {
        let g = floor + j as f32 * REFERENCE_STEP;
        // The remapped picture's pyramid, from level 1 up: level 0 is worked
        // out where it is needed.
        for k in 1..=levels {
            let (below, rest) = remapped.split_at_mut(k);
            if k == 1 {
                down(u, |v| curve.at(v - g), &mut tmp, &mut rest[0]);
            } else {
                down(&below[k - 1], |v| v, &mut tmp, &mut rest[0]);
            }
        }
        for (k, (sum, &strength)) in sums.iter_mut().zip(strength).enumerate() {
            if strength == 0.0 {
                continue;
            }
            let own = if k == 0 { u } else { &gauss[k - 1] };
            let (tx, ty) = &taps[k];
            let w = own.w;
            let (here, above) = (&remapped[k], &remapped[k + 1]);
            sum.v
                .par_chunks_mut(w)
                .zip(own.v.par_chunks(w))
                .enumerate()
                .for_each(|(y, (sum, own))| {
                    for (x, (s, &v)) in sum.iter_mut().zip(own).enumerate() {
                        let near = 1.0 - (v - g).abs() / REFERENCE_STEP;
                        if near <= 0.0 {
                            continue;
                        }
                        let at = if k == 0 {
                            curve.at(v - g)
                        } else {
                            here.v[y * w + x]
                        };
                        let full = 1.0 - smoothstep(remap.bright[0], remap.bright[1], v);
                        *s += strength * full * near * (at - up_at(above, &tx[x], &ty[y]));
                    }
                });
        }
    }
    let Some(mut out) = sums.pop() else {
        return Plane::new(u.w, u.h);
    };
    while let Some(mut finer) = sums.pop() {
        add_up(&mut finer, &out);
        out = finer;
    }
    out
}
