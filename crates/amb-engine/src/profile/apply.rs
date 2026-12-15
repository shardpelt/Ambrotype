// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying a camera profile: its hue/saturation/value tables and tone curve.

use super::*;

// ---------------------------------------------------------------- applying

use crate::math::srgb_encode;

impl HsvTable {
    pub(super) fn same_shape(&self, other: &HsvTable) -> bool {
        (self.hues, self.sats, self.vals, self.data.len())
            == (other.hues, other.sats, other.vals, other.data.len())
    }

    /// This table, then `next` (which has one value step), as one table with
    /// this one's grid.
    pub(crate) fn then(&self, next: &HsvTable) -> HsvTable {
        let mut t = self.clone();
        for (i, d) in t.data.iter_mut().enumerate() {
            let (hue, sat) = (i / self.sats % self.hues, i % self.sats);
            let hue = hue as f32 * 360.0 / self.hues as f32 + d[0];
            let sat = sat as f32 / (self.sats - 1) as f32 * d[1];
            let e = next.entry(hue, sat.clamp(0.0, 1.0));
            *d = [d[0] + e[0], d[1] * e[1], d[2] * e[2]];
        }
        t
    }

    /// The first value step's entry at a hue (degrees) and saturation.
    fn entry(&self, hue: f32, sat: f32) -> [f32; 3] {
        let h = hue.rem_euclid(360.0) * self.hues as f32 / 360.0;
        let s = sat * (self.sats - 1) as f32;
        let (h0, s0) = (h as usize % self.hues, (s as usize).min(self.sats - 2));
        let (ht, st) = (h.fract(), s - s0 as f32);
        let at = |h: usize, s: usize| self.data[h % self.hues * self.sats + s];
        std::array::from_fn(|c| {
            let row = |h: usize| at(h, s0)[c] * (1.0 - st) + at(h, s0 + 1)[c] * st;
            row(h0) * (1.0 - ht) + row(h0 + 1) * ht
        })
    }

    /// Apply to one linear ProPhoto pixel (DNG's HSV: hue 0..6, value = max).
    pub fn apply(&self, rgb: &mut [f32]) {
        let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
        let v = r.max(g).max(b);
        if v <= 0.0 {
            return;
        }
        let lo = r.min(g).min(b);
        let delta = v - lo;
        let s = delta / v;
        let h = if delta <= 0.0 {
            0.0
        } else if v == r {
            ((g - b) / delta).rem_euclid(6.0)
        } else if v == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        // Look up (trilinear; hue wraps around).
        let hf = h * self.hues as f32 / 6.0;
        let h0 = hf.floor();
        let ht = hf - h0;
        let h0 = (h0 as isize).rem_euclid(self.hues as isize) as usize;
        let h1 = (h0 + 1) % self.hues;
        let sf = (s.clamp(0.0, 1.0)) * (self.sats - 1) as f32;
        let s0 = (sf.floor() as usize).min(self.sats - 2);
        let st = sf - s0 as f32;
        let (v0, v1, vt) = if self.vals > 1 {
            let vv = if self.srgb_values {
                srgb_encode(v.min(1.0))
            } else {
                v.min(1.0)
            };
            let vf = vv * (self.vals - 1) as f32;
            let v0 = (vf.floor() as usize).min(self.vals - 2);
            (v0, v0 + 1, vf - v0 as f32)
        } else {
            (0, 0, 0.0)
        };
        let at =
            |vi: usize, hi: usize, si: usize| self.data[(vi * self.hues + hi) * self.sats + si];
        let mut e = [0.0f32; 3];
        for (vi, wv) in [(v0, 1.0 - vt), (v1, vt)] {
            if wv == 0.0 {
                continue;
            }
            for (hi, wh) in [(h0, 1.0 - ht), (h1, ht)] {
                for (si, ws) in [(s0, 1.0 - st), (s0 + 1, st)] {
                    let w = wv * wh * ws;
                    let d = at(vi, hi, si);
                    for c in 0..3 {
                        e[c] += w * d[c];
                    }
                }
            }
        }
        let h = (h + e[0] * 6.0 / 360.0).rem_euclid(6.0);
        let s = (s * e[1]).clamp(0.0, 1.0);
        let v = v * e[2];
        // Back to RGB.
        let i = (h.floor() as usize).min(5);
        let f = h - i as f32;
        let p = v * (1.0 - s);
        let q = v * (1.0 - s * f);
        let t = v * (1.0 - s * (1.0 - f));
        let out = match i {
            0 => [v, t, p],
            1 => [q, v, p],
            2 => [p, v, t],
            3 => [p, q, v],
            4 => [t, p, v],
            _ => [v, p, q],
        };
        rgb.copy_from_slice(&out);
    }
}

impl ToneCurve {
    const SIZE: usize = 4096;

    /// From `ProfileToneCurve`'s (input, output) pairs, linear 0..1.
    pub fn from_points(v: &[f64]) -> Option<ToneCurve> {
        let pts: Vec<(f64, f64)> = v.chunks_exact(2).map(|p| (p[0], p[1])).collect();
        let in_unit = |v: f64| (0.0..=1.0).contains(&v);
        if pts.len() < 2
            || pts.iter().any(|p| !in_unit(p.0) || !in_unit(p.1))
            || pts.windows(2).any(|w| w[1].0 <= w[0].0)
        {
            return None;
        }
        let lut = (0..Self::SIZE)
            .map(|i| {
                let x = i as f64 / (Self::SIZE - 1) as f64;
                let j = pts.partition_point(|p| p.0 <= x).clamp(1, pts.len() - 1);
                let (a, b) = (pts[j - 1], pts[j]);
                let t = ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
                (a.1 + t * (b.1 - a.1)) as f32
            })
            .collect();
        Some(ToneCurve { lut })
    }

    /// One value through the curve (above 1 stays at the curve's end).
    #[inline]
    pub fn eval(&self, x: f32) -> f32 {
        let pos = x.clamp(0.0, 1.0) * (Self::SIZE - 1) as f32;
        let i = (pos as usize).min(Self::SIZE - 2);
        let f = pos - i as f32;
        self.lut[i] * (1.0 - f) + self.lut[i + 1] * f
    }

    /// The curve on an RGB pixel without shifting its hue: the largest and
    /// smallest channels go through the curve and the middle one keeps its
    /// place between them.
    pub fn apply_rgb(&self, c: [f32; 3]) -> [f32; 3] {
        let mut idx = [0usize, 1, 2];
        idx.sort_by(|a, b| c[*b].total_cmp(&c[*a]));
        let (hi, mid, lo) = (c[idx[0]], c[idx[1]], c[idx[2]]);
        let (hi2, lo2) = (self.eval(hi), self.eval(lo));
        let mid2 = if hi > lo {
            lo2 + (hi2 - lo2) * (mid - lo) / (hi - lo)
        } else {
            hi2
        };
        let mut out = [0.0; 3];
        out[idx[0]] = hi2;
        out[idx[1]] = mid2;
        out[idx[2]] = lo2;
        out
    }

    /// The curve's table (over 0..1), for a backend that looks it up itself.
    pub fn table(&self) -> &[f32] {
        &self.lut
    }

    /// [`apply_rgb`](Self::apply_rgb) on every pixel of `rgb` (interleaved).
    pub fn apply_image(&self, rgb: &mut [f32]) {
        use rayon::prelude::*;
        rgb.par_chunks_mut(3).for_each(|p| {
            let c = self.apply_rgb([p[0], p[1], p[2]]);
            p.copy_from_slice(&c);
        });
    }
}
