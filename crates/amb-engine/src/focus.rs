// SPDX-License-Identifier: GPL-3.0-or-later
//! Photo Merge > Focus stack: raws of one scene focused at different
//! distances fused into one image sharp throughout (docs/design/focus-stacking.md).
//!
//! **Model (ours).** On demosaiced camera RGB, as the HDR merge:
//!
//! 1. **Reference.** The middle frame in input order. The stack keeps its
//!    geometry, colour data and metadata.
//! 2. **Alignment** (optional). Refocusing changes the magnification a
//!    little (focus breathing), so each frame gets a similarity transform
//!    (scale, rotation, translation) to the reference: feature points
//!    ([`crate::pano::features`]) matched on a grey copy, RANSAC on pairs of
//!    matches, then least squares on the matches that agree. Frames are
//!    resampled bilinearly into the reference's geometry.
//! 3. **Fusion.** A Laplacian pyramid per frame. At each detail level each
//!    pixel takes the frame with the largest luminance detail there (all
//!    three channels follow), after a 5×5 box smoothing of that measure so
//!    neighbours agree. The coarsest level is the mean of the frames.
//!    Pixels outside a frame's warped area never win; the reference covers
//!    everything.
//!
//! Frames are fused one at a time into the result's pyramid, so the fusion's
//! memory grows with the photo's size, not with the number of frames.

use rayon::prelude::*;

use crate::filters::{box_blur, gaussian_blur};
use crate::math::lerp_position;
use crate::pano::align::Rng;
use crate::pano::features::{self, Feature, detect, match_features};
use crate::raw::CameraImage;

/// Long side of the grey copy features are found on (pixels).
const FEATURE_SIDE: usize = 1200;
/// Blur (Gaussian sigma, pixels of that copy) before features are found:
/// each area is sharp in one frame and soft in the others, and corners must
/// look alike in both to match.
const ALIGN_BLUR_PX: f32 = 1.5;
/// Features per frame.
const FEATURES: usize = 1500;
/// RANSAC iterations per frame.
const ITERATIONS: usize = 1000;
/// Seed of RANSAC's random numbers, so a stack comes out the same each time.
const RANSAC_SEED: u64 = 0x5eed_f0c5;
/// A match agrees with a transform when it lands this close (pixels of the
/// grey copy features are found on).
const INLIER_TOLERANCE_PX: f64 = 1.5;
/// Fewer agreeing matches than this and a frame can't be aligned.
const MIN_INLIERS: usize = 12;
/// Scales RANSAC considers (focus breathing is a few per cent).
const SCALE_RANGE: (f64, f64) = (0.7, 1.4);
/// The pyramid stops halving once the short side is below this (pixels).
const COARSEST_SIDE: usize = 32;
/// Radius of the box smoothing of the detail measure: a 5×5 window.
const ACTIVITY_RADIUS: usize = 2;
/// A pixel of a level counts as inside a warped frame when its share of
/// covered pixels is at least this.
const COVERED: f32 = 1.0 - 1e-4;
/// Luminance weights of camera RGB (as the HDR merge and features use).
const LUMA: [f32; 3] = [0.25, 0.5, 0.25];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusOptions {
    /// Find and undo the change of scale, rotation and shift between frames.
    pub align: bool,
}

impl Default for FocusOptions {
    fn default() -> Self {
        FocusOptions { align: true }
    }
}

/// A focus stack and what was found on the way.
pub struct Stacked {
    /// Camera RGB in the reference frame's geometry.
    pub image: CameraImage,
    /// Which input frame the stack keeps the geometry and metadata of.
    pub reference: usize,
    /// Per frame: scale, angle (radians), dx, dy. The reference's pixel p
    /// shows in the frame at `scale · R(angle) · (p − centre) + centre + (dx, dy)`.
    pub transforms: Vec<[f64; 4]>,
    /// Share of the result's finest detail taken from each frame (0..1).
    pub sharpest_share: Vec<f64>,
}

/// Loads frame `i` of the stack. Called more than once per frame (to find
/// features, then to fuse), so it must give the same picture each time.
pub type FrameLoader<'a> = &'a (dyn Fn(usize) -> Result<CameraImage, crate::Error> + Sync);

/// Most frames a stack takes: a sweep this long is a mistake, and the
/// transforms, features and shares are kept per frame.
const MAX_FRAMES: usize = 200;

/// Fuse `count` frames of one scene focused at different distances, frame
/// `i` being `load(i)`. They must be the same size (one camera, unrotated).
/// Memory is the reference, one more frame and the fusion's pyramid, not
/// the whole stack; with alignment each frame is decoded twice.
pub fn stack(
    count: usize,
    load: FrameLoader,
    opts: &FocusOptions,
) -> Result<Stacked, crate::Error> {
    if count < 2 {
        return Err(crate::Error::Unsupported(
            "focus stacking needs at least two photos".into(),
        ));
    }
    if count > MAX_FRAMES {
        return Err(crate::Error::Unsupported(format!(
            "{count} photos are more than a focus stack takes ({MAX_FRAMES}); stack fewer at a time"
        )));
    }
    let reference = count / 2;
    let base = load(reference)?;
    let (w, h) = (base.width, base.height);
    check_frame(&base, w, h)?;
    // Loads a frame, checked against the reference as it comes.
    let load_checked = |i: usize| -> Result<CameraImage, crate::Error> {
        let f = load(i)?;
        check_frame(&f, w, h)?;
        Ok(f)
    };
    let transforms = if opts.align {
        align(count, &base, reference, &load_checked)?
    } else {
        vec![[1.0, 0.0, 0.0, 0.0]; count]
    };
    let (rgb, winners) = fuse(count, &base, &transforms, reference, &load_checked)?;
    let mut counts = vec![0usize; count];
    for &i in &winners {
        counts[usize::from(i)] += 1;
    }
    let sharpest_share = counts
        .iter()
        .map(|&c| c as f64 / (w * h).max(1) as f64)
        .collect();
    Ok(Stacked {
        image: base.with_pixels(rgb, w, h),
        reference,
        transforms,
        sharpest_share,
    })
}

/// A frame must be a raw of the reference's size.
fn check_frame(f: &CameraImage, w: usize, h: usize) -> Result<(), crate::Error> {
    if (f.width, f.height) != (w, h) {
        return Err(crate::Error::Unsupported(
            "the photos differ in size; focus stacking needs frames from one camera".into(),
        ));
    }
    if f.rendered {
        return Err(crate::Error::Unsupported(
            "focus stacking needs raw photos (JPEGs and other rendered images can't be stacked yet)"
                .into(),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- alignment

/// A matched point: in the reference and in the frame, both from the centre.
type Pair = ((f64, f64), (f64, f64));

/// A similarity transform as `x' = a·u − b·v + cx + tx`, `y' = b·u + a·v +
/// cy + ty`, with (u, v) the reference pixel less the centre.
#[derive(Debug, Clone, Copy)]
struct Similarity {
    a: f64,
    b: f64,
    tx: f64,
    ty: f64,
}

impl Similarity {
    const IDENTITY: Similarity = Similarity {
        a: 1.0,
        b: 0.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn from_parts(t: &[f64; 4]) -> Similarity {
        let (s, angle) = (t[0], t[1]);
        Similarity {
            a: s * angle.cos(),
            b: s * angle.sin(),
            tx: t[2],
            ty: t[3],
        }
    }

    fn parts(&self) -> [f64; 4] {
        [self.a.hypot(self.b), self.b.atan2(self.a), self.tx, self.ty]
    }

    /// Where the reference's (u, v) (from the centre) lands, from the centre.
    fn apply(&self, u: f64, v: f64) -> (f64, f64) {
        (
            self.a * u - self.b * v + self.tx,
            self.b * u + self.a * v + self.ty,
        )
    }

    /// Least squares over point pairs (reference, frame), both from the
    /// centre; `None` when they don't fix one.
    fn fit(pairs: impl Iterator<Item = Pair>) -> Option<Similarity> {
        let mut ata = [[0.0f64; 4]; 4];
        let mut atb = [0.0f64; 4];
        for ((u, v), (x, y)) in pairs {
            for (row, rhs) in [([u, -v, 1.0, 0.0], x), ([v, u, 0.0, 1.0], y)] {
                for i in 0..4 {
                    for j in 0..4 {
                        ata[i][j] += row[i] * row[j];
                    }
                    atb[i] += row[i] * rhs;
                }
            }
        }
        let p = crate::pano::linalg::solve(ata.iter().map(|r| r.to_vec()).collect(), atb.to_vec())?;
        Some(Similarity {
            a: p[0],
            b: p[1],
            tx: p[2],
            ty: p[3],
        })
    }
}

/// Features of one frame, in its full-resolution pixels.
fn frame_features(f: &CameraImage) -> Vec<Feature> {
    let (g, w, h, s) = features::grey(f, FEATURE_SIDE);
    let soft = gaussian_blur(&g, w, h, ALIGN_BLUR_PX);
    let rgb = soft.iter().flat_map(|v| [v * v; 3]).collect();
    let s = s as f64;
    let mut found = detect(&f.with_pixels(rgb, w, h), FEATURE_SIDE, FEATURES);
    // Back to full-resolution pixels (cell centres aligned).
    for p in &mut found {
        p.x = (p.x + 0.5) * s - 0.5;
        p.y = (p.y + 0.5) * s - 0.5;
    }
    found
}

/// Each frame's transform to the reference `r` (the reference's is the
/// identity). Frames are loaded one at a time and only their features kept.
fn align(
    count: usize,
    r: &CameraImage,
    reference: usize,
    load: &dyn Fn(usize) -> Result<CameraImage, crate::Error>,
) -> Result<Vec<[f64; 4]>, crate::Error> {
    let mut found: Vec<Vec<Feature>> = Vec::with_capacity(count);
    for i in 0..count {
        found.push(if i == reference {
            frame_features(r)
        } else {
            frame_features(&load(i)?)
        });
    }
    let scale = r.width.max(r.height).div_ceil(FEATURE_SIDE).max(1) as f64;
    let centre = ((r.width as f64 - 1.0) / 2.0, (r.height as f64 - 1.0) / 2.0);
    let from_centre = |f: &Feature| (f.x - centre.0, f.y - centre.1);
    (0..count)
        .into_par_iter()
        .map(|i| {
            if i == reference {
                return Ok(Similarity::IDENTITY.parts());
            }
            let pairs: Vec<Pair> = match_features(&found[reference], &found[i])
                .into_iter()
                .map(|(a, b)| (from_centre(&found[reference][a]), from_centre(&found[i][b])))
                .collect();
            ransac(&pairs, INLIER_TOLERANCE_PX * scale, RANSAC_SEED + i as u64)
                .map(|t| t.parts())
                .ok_or_else(|| {
                    crate::Error::Unsupported(format!(
                        "photo {} doesn't overlap the others enough to align",
                        i + 1
                    ))
                })
        })
        .collect()
}

/// The similarity most matches agree with (within `tol` pixels), refit on
/// them; `None` with fewer than [`MIN_INLIERS`] agreeing.
fn ransac(pairs: &[Pair], tol: f64, seed: u64) -> Option<Similarity> {
    let n = pairs.len();
    if n < MIN_INLIERS {
        return None;
    }
    let inliers = |t: &Similarity| -> Vec<usize> {
        (0..n)
            .filter(|&k| {
                let ((u, v), (x, y)) = pairs[k];
                let (px, py) = t.apply(u, v);
                (px - x).hypot(py - y) < tol
            })
            .collect()
    };
    let mut rng = Rng(seed | 1);
    let mut best: (Similarity, Vec<usize>) = (Similarity::IDENTITY, Vec::new());
    for _ in 0..ITERATIONS {
        let (i, j) = (rng.below(n), rng.below(n));
        if i == j {
            continue;
        }
        let Some(t) = Similarity::fit([pairs[i], pairs[j]].into_iter()) else {
            continue;
        };
        let s = t.a.hypot(t.b);
        if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&s) {
            continue;
        }
        let found = inliers(&t);
        if found.len() > best.1.len() {
            best = (t, found);
        }
    }
    // Refit on everything that agrees, twice.
    for _ in 0..2 {
        if best.1.len() < MIN_INLIERS {
            return None;
        }
        let t = Similarity::fit(best.1.iter().map(|&k| pairs[k]))?;
        let found = inliers(&t);
        if found.len() >= best.1.len() {
            best = (t, found);
        }
    }
    (best.1.len() >= MIN_INLIERS).then_some(best.0)
}

/// A frame in the reference's geometry, as three planes, and where it is
/// covered (1) or not (0).
fn warp(frame: &CameraImage, t: &[f64; 4]) -> ([Vec<f32>; 3], Vec<f32>) {
    let (w, h) = (frame.width, frame.height);
    let planes: [Vec<f32>; 3] =
        std::array::from_fn(|c| frame.rgb.par_chunks(3).map(|p| p[c]).collect());
    if *t == Similarity::IDENTITY.parts() {
        return (planes, vec![1.0; w * h]);
    }
    let s = Similarity::from_parts(t);
    let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
    let (maxx, maxy) = ((w - 1) as f64 + 1e-6, (h - 1) as f64 + 1e-6);
    let at: Vec<(f32, f32, f32)> = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (u, v) = ((k % w) as f64 - cx, (k / w) as f64 - cy);
            let (x, y) = s.apply(u, v);
            let (x, y) = (x + cx, y + cy);
            let inside = x >= -1e-6 && y >= -1e-6 && x <= maxx && y <= maxy;
            (x as f32, y as f32, f32::from(u8::from(inside)))
        })
        .collect();
    let warped = std::array::from_fn(|c| {
        at.par_iter()
            .map(|&(x, y, _)| features::sample(&planes[c], w, h, x, y))
            .collect()
    });
    (warped, at.into_iter().map(|p| p.2).collect())
}

// ---------------------------------------------------------------- fusion

/// Half the size, by a [1 3 3 1]/8 filter centred between each pair of
/// pixels (so a coarse cell's centre is at fine 2x + 0.5, as
/// [`lerp_position`] expects).
fn reduce(p: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    const K: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let tap = |i: usize, d: usize, n: usize| (2 * i + d).saturating_sub(1).min(n - 1);
    let rows: Vec<f32> = (0..nw * h)
        .into_par_iter()
        .map(|k| {
            let (x, y) = (k % nw, k / nw);
            (0..4).map(|d| K[d] * p[y * w + tap(x, d, w)]).sum()
        })
        .collect();
    let out = (0..nw * nh)
        .into_par_iter()
        .map(|k| {
            let (x, y) = (k % nw, k / nw);
            (0..4).map(|d| K[d] * rows[tap(y, d, h) * nw + x]).sum()
        })
        .collect();
    (out, nw, nh)
}

/// A coarse level `(w, h)` brought up to `(fw, fh)` bilinearly.
fn expand(p: &[f32], w: usize, h: usize, fw: usize, fh: usize) -> Vec<f32> {
    let cols: Vec<(usize, usize, f32)> = (0..fw).map(|x| lerp_position(x, 2, w)).collect();
    (0..fw * fh)
        .into_par_iter()
        .map(|k| {
            let (x, y) = (k % fw, k / fw);
            let (y0, y1, ty) = lerp_position(y, 2, h);
            let (x0, x1, tx) = cols[x];
            let row = |yy: usize| p[yy * w + x0] + (p[yy * w + x1] - p[yy * w + x0]) * tx;
            row(y0) + (row(y1) - row(y0)) * ty
        })
        .collect()
}

/// The sizes of the pyramid's levels, finest first.
fn level_sizes(w: usize, h: usize) -> Vec<(usize, usize)> {
    let mut sizes = vec![(w, h)];
    while let Some(&(cw, ch)) = sizes.last() {
        if cw.min(ch) < COARSEST_SIDE {
            break;
        }
        sizes.push((cw.div_ceil(2), ch.div_ceil(2)));
    }
    sizes
}

/// One frame's Gaussian pyramid: three planes and the coverage per level.
fn gaussian(planes: [Vec<f32>; 3], mask: Vec<f32>, sizes: &[(usize, usize)]) -> Vec<[Vec<f32>; 4]> {
    let [r, g, b] = planes;
    let mut levels = vec![[r, g, b, mask]];
    for k in 1..sizes.len() {
        let (w, h) = sizes[k - 1];
        let prev = &levels[k - 1];
        let next: [Vec<f32>; 4] = std::array::from_fn(|c| reduce(&prev[c], w, h).0);
        levels.push(next);
    }
    levels
}

/// The result's pyramid as frames are added: at each detail level the
/// winning frame's RGB detail (interleaved), its smoothed detail measure and
/// its index; at the coarsest the sum of the frames and their coverage.
struct Fusion {
    sizes: Vec<(usize, usize)>,
    detail: Vec<Vec<f32>>,
    best: Vec<Vec<f32>>,
    winner: Vec<Vec<u16>>,
    sum: Vec<f32>,
    weight: Vec<f32>,
}

impl Fusion {
    fn new(w: usize, h: usize, reference: u16) -> Fusion {
        let sizes = level_sizes(w, h);
        let detail_sizes = &sizes[..sizes.len() - 1];
        let (cw, ch) = sizes[sizes.len() - 1];
        Fusion {
            detail: detail_sizes
                .iter()
                .map(|&(w, h)| vec![0.0; w * h * 3])
                .collect(),
            best: detail_sizes
                .iter()
                .map(|&(w, h)| vec![-1.0; w * h])
                .collect(),
            winner: detail_sizes
                .iter()
                .map(|&(w, h)| vec![reference; w * h])
                .collect(),
            sum: vec![0.0; cw * ch * 3],
            weight: vec![0.0; cw * ch],
            sizes,
        }
    }

    /// Fuse frame `index` (in the reference's geometry) in.
    fn add(&mut self, index: u16, planes: [Vec<f32>; 3], mask: Vec<f32>) {
        let g = gaussian(planes, mask, &self.sizes);
        let last = self.sizes.len() - 1;
        for k in 0..last {
            let (w, h) = self.sizes[k];
            let (cw, ch) = self.sizes[k + 1];
            let lap: [Vec<f32>; 3] = std::array::from_fn(|c| {
                let up = expand(&g[k + 1][c], cw, ch, w, h);
                g[k][c].par_iter().zip(up).map(|(a, b)| a - b).collect()
            });
            let activity: Vec<f32> = (0..w * h)
                .into_par_iter()
                .map(|p| (LUMA[0] * lap[0][p] + LUMA[1] * lap[1][p] + LUMA[2] * lap[2][p]).abs())
                .collect();
            let activity = box_blur(&activity, w, h, ACTIVITY_RADIUS);
            // Covered here and in the coarser level this one's detail leans on.
            let coarse = expand(&g[k + 1][3], cw, ch, w, h);
            let mask = &g[k][3];
            self.best[k]
                .par_iter_mut()
                .zip(self.detail[k].par_chunks_mut(3))
                .zip(self.winner[k].par_iter_mut())
                .enumerate()
                .for_each(|(p, ((best, out), win))| {
                    if mask[p] >= COVERED && coarse[p] >= COVERED && activity[p] > *best {
                        *best = activity[p];
                        *win = index;
                        for c in 0..3 {
                            out[c] = lap[c][p];
                        }
                    }
                });
        }
        let top = &g[last];
        self.weight
            .par_iter_mut()
            .zip(self.sum.par_chunks_mut(3))
            .enumerate()
            .for_each(|(p, (wt, s))| {
                let m = top[3][p];
                *wt += m;
                for c in 0..3 {
                    s[c] += m * top[c][p];
                }
            });
    }

    /// The fused image (interleaved RGB, no negatives) and the frame that
    /// gave each pixel's finest detail.
    fn finish(self) -> (Vec<f32>, Vec<u16>) {
        let last = self.sizes.len() - 1;
        let mean: Vec<f32> = self
            .sum
            .par_chunks(3)
            .zip(&self.weight)
            .flat_map_iter(|(s, &wt)| {
                let d = wt.max(1e-6);
                [s[0] / d, s[1] / d, s[2] / d]
            })
            .collect();
        let mut img: [Vec<f32>; 3] =
            std::array::from_fn(|c| mean.iter().skip(c).step_by(3).copied().collect());
        for k in (0..last).rev() {
            let (w, h) = self.sizes[k];
            let (cw, ch) = self.sizes[k + 1];
            let detail = &self.detail[k];
            img = std::array::from_fn(|c| {
                expand(&img[c], cw, ch, w, h)
                    .into_par_iter()
                    .enumerate()
                    .map(|(p, v)| v + detail[p * 3 + c])
                    .collect()
            });
        }
        let (w, h) = self.sizes[0];
        let rgb = (0..w * h)
            .into_par_iter()
            .flat_map_iter(|p| [img[0][p], img[1][p], img[2][p]].map(|v| v.max(0.0)))
            .collect();
        let winner = self
            .winner
            .into_iter()
            .next()
            .unwrap_or_else(|| vec![0; w * h]);
        (rgb, winner)
    }
}

/// Fuse the frames, each warped by its transform and loaded one at a time
/// (the reference is `base`); returns the image and the frame each pixel's
/// finest detail came from.
fn fuse(
    count: usize,
    base: &CameraImage,
    transforms: &[[f64; 4]],
    reference: usize,
    load: &dyn Fn(usize) -> Result<CameraImage, crate::Error>,
) -> Result<(Vec<f32>, Vec<u16>), crate::Error> {
    let (w, h) = (base.width, base.height);
    let mut fusion = Fusion::new(w, h, reference as u16);
    for (i, t) in transforms.iter().enumerate().take(count) {
        let (planes, mask) = if i == reference {
            warp(base, t)
        } else {
            warp(&load(i)?, t)
        };
        fusion.add(i as u16, planes, mask);
    }
    Ok(fusion.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::PhotoMetadata;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const W: usize = 360;
    const H: usize = 270;

    /// Green level of the synthetic scene at (x, y): rectangles of every
    /// size and brightness (corners to find) over a fine ripple (detail to
    /// keep sharp).
    fn scene(x: f64, y: f64) -> f32 {
        let mut v = 0.3 + 0.06 * (x * 0.8).sin() * (y * 0.7).sin();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..260 {
            let (x0, y0) = (rng.below(420) as f64 - 30.0, rng.below(330) as f64 - 30.0);
            let (dx, dy) = (4.0 + rng.below(26) as f64, 4.0 + rng.below(26) as f64);
            let level = rng.below(100) as f64 / 250.0 - 0.2;
            if (x - x0).abs() < dx && (y - y0).abs() < dy {
                v += level;
            }
        }
        v.clamp(0.02, 0.95) as f32
    }

    /// A frame showing the reference's point q at `centre + s·(q − centre) + t`,
    /// blurred where `blur(x)` says.
    fn frame(s: f64, t: (f64, f64), blur: impl Fn(usize) -> bool) -> CameraImage {
        let (cx, cy) = ((W as f64 - 1.0) / 2.0, (H as f64 - 1.0) / 2.0);
        let mut g = Vec::with_capacity(W * H);
        for y in 0..H {
            for x in 0..W {
                let mut acc = 0.0;
                for (ox, oy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                    let (px, py) = (x as f64 + ox, y as f64 + oy);
                    acc += scene(cx + (px - cx - t.0) / s, cy + (py - cy - t.1) / s);
                }
                g.push(acc / 4.0);
            }
        }
        let soft = box_blur(&g, W, H, 2);
        let rgb = (0..W * H)
            .flat_map(|k| {
                let v = if blur(k % W) { soft[k] } else { g[k] };
                [v * 0.9, v, v * 0.8]
            })
            .collect();
        CameraImage {
            width: W,
            height: H,
            rgb,
            xyz_to_cam: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            matrices: Vec::new(),
            highlights_rebuilt: false,
            embedded_curve: None,
            shrunk: 1.0,
            as_shot_neutral: [1.0; 3],
            clip: [1.0; 3],
            rendered: false,
            make: "Test".into(),
            model: "Focus".into(),
            shot: Default::default(),
            metadata: PhotoMetadata::default(),
        }
    }

    /// `stack` over frames already in memory.
    fn stack_of(frames: &[CameraImage], opts: &FocusOptions) -> Result<Stacked, crate::Error> {
        stack(frames.len(), &|i| Ok(frames[i].clone()), opts)
    }

    /// Mean absolute difference of green between neighbours over a box.
    fn contrast(img: &CameraImage, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> f64 {
        let g = |x: usize, y: usize| f64::from(img.rgb[(y * img.width + x) * 3 + 1]);
        let mut acc = 0.0;
        let mut n = 0.0;
        for y in ys {
            for x in xs.clone() {
                acc += (g(x + 1, y) - g(x, y)).abs() + (g(x, y + 1) - g(x, y)).abs();
                n += 1.0;
            }
        }
        acc / n
    }

    #[test]
    fn stacks_two_frames_sharp_on_different_halves() {
        let near = frame(1.02, (4.3, -2.6), |x| x >= W / 2);
        let far = frame(1.0, (0.0, 0.0), |x| x < W / 2);
        let frames = [near, far];
        let s = stack_of(&frames, &FocusOptions::default()).unwrap();
        assert_eq!(s.reference, 1, "the middle frame");
        assert_eq!(s.transforms[1], [1.0, 0.0, 0.0, 0.0]);
        let [scale, angle, dx, dy] = s.transforms[0];
        assert!((scale - 1.02).abs() < 0.005, "{:?}", s.transforms[0]);
        assert!(angle.abs() < 0.005, "{:?}", s.transforms[0]);
        assert!(
            (dx - 4.3).abs() < 1.0 && (dy + 2.6).abs() < 1.0,
            "{:?}",
            s.transforms[0]
        );
        let (left, right, ys) = (30..W / 2 - 30, W / 2 + 30..W - 30, 30..H - 30);
        let (sharp_left, sharp_right) = (
            contrast(&frames[0], left.clone(), ys.clone()),
            contrast(&frames[1], right.clone(), ys.clone()),
        );
        let (got_left, got_right) = (
            contrast(&s.image, left.clone(), ys.clone()),
            contrast(&s.image, right.clone(), ys.clone()),
        );
        assert!(got_left >= 0.9 * sharp_left, "{got_left} vs {sharp_left}");
        assert!(
            got_right >= 0.9 * sharp_right,
            "{got_right} vs {sharp_right}"
        );
        // The blurred halves would be far below.
        assert!(contrast(&frames[1], left, ys) < 0.7 * sharp_left);
        assert!(
            s.sharpest_share.iter().all(|&v| v > 0.25),
            "{:?}",
            s.sharpest_share
        );
        assert!((s.sharpest_share.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn without_alignment_the_transforms_are_the_identity() {
        let frames = [
            frame(1.0, (0.0, 0.0), |x| x >= W / 2),
            frame(1.0, (0.0, 0.0), |x| x < W / 2),
        ];
        let s = stack_of(&frames, &FocusOptions { align: false }).unwrap();
        assert_eq!(s.transforms, vec![[1.0, 0.0, 0.0, 0.0]; 2]);
        let mid = (H / 2 * W + W / 4) * 3 + 1;
        assert!((s.image.rgb[mid] - frames[0].rgb[mid]).abs() < 0.05);
    }

    #[test]
    fn says_which_photo_doesnt_overlap() {
        let a = frame(1.0, (0.0, 0.0), |_| false);
        let flat = a.with_pixels(vec![0.3; W * H * 3], W, H);
        let e = stack_of(
            &[flat, a.with_pixels(a.rgb.clone(), W, H)],
            &FocusOptions::default(),
        )
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
        assert!(e.contains("photo 1 doesn't overlap"), "{e}");
    }

    #[test]
    fn rejects_mismatched_frames() {
        let a = frame(1.0, (0.0, 0.0), |_| false);
        let b = a.with_pixels(vec![0.0; 10 * 20 * 3], 10, 20);
        assert!(
            stack_of(
                &[a.with_pixels(a.rgb.clone(), W, H)],
                &FocusOptions::default()
            )
            .is_err()
        );
        assert!(stack_of(&[a, b], &FocusOptions::default()).is_err());
    }

    /// Bytes of a frame's pixels as the counting loader below allocates
    /// them: a length no other buffer in the stack has.
    const TRACKED_BYTES: usize = (W * H * 3 + 7) * 4;
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    thread_local!(static TRACK: Cell<bool> = const { Cell::new(false) });

    /// Counts the live pixel buffers of the size above, on the test's thread.
    struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            if l.size() == TRACKED_BYTES && TRACK.try_with(Cell::get).unwrap_or(false) {
                let now = LIVE.fetch_add(1, Ordering::SeqCst) + 1;
                PEAK.fetch_max(now, Ordering::SeqCst);
            }
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            if l.size() == TRACKED_BYTES && TRACK.try_with(Cell::get).unwrap_or(false) {
                LIVE.fetch_sub(1, Ordering::SeqCst);
            }
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static COUNTING: Counting = Counting;

    #[test]
    fn holds_the_reference_and_one_frame_at_a_time() {
        let (near, far) = (
            frame(1.02, (4.3, -2.6), |x| x >= W / 2),
            frame(1.0, (0.0, 0.0), |x| x < W / 2),
        );
        let load = |i: usize| {
            let src = if i % 2 == 0 { &near } else { &far };
            let mut rgb = Vec::with_capacity(W * H * 3 + 7);
            rgb.extend_from_slice(&src.rgb);
            Ok(src.with_pixels(rgb, W, H))
        };
        TRACK.with(|t| t.set(true));
        let s = stack(5, &load, &FocusOptions::default());
        TRACK.with(|t| t.set(false));
        let s = s.unwrap();
        assert_eq!(s.reference, 2);
        assert_eq!(s.transforms.len(), 5);
        // The reference, and the frame being worked on; five at once would be 5.
        assert_eq!(PEAK.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn refuses_more_frames_than_the_cap() {
        let e = stack(
            MAX_FRAMES + 1,
            &|_| unreachable!("refused first"),
            &FocusOptions::default(),
        );
        assert!(
            e.err()
                .is_some_and(|e| e.to_string().contains("stack fewer"))
        );
    }

    #[test]
    fn a_flat_pyramid_rebuilds_its_image() {
        let p: Vec<f32> = (0..W * H)
            .map(|k| ((k * 7919) % 97) as f32 / 97.0)
            .collect();
        let mut f = Fusion::new(W, H, 0);
        f.add(0, [p.clone(), p.clone(), p.clone()], vec![1.0; W * H]);
        let (rgb, _) = f.finish();
        let err = rgb
            .chunks(3)
            .zip(&p)
            .map(|(a, b)| (a[1] - b).abs())
            .fold(0.0f32, f32::max);
        assert!(err < 1e-4, "{err}");
    }
}
