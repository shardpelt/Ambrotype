// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers the Detail stages share: blurs, the guided filter, downscaling,
//! lookup tables and the sRGB transfer.

use super::*;

/// Normalised Gaussian kernel (radius ⌈3σ⌉), the one `filters::gaussian_blur`
/// uses for σ ≤ 3; identity below σ = 0.3, as there.
pub(super) fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    if sigma.is_nan() || sigma < 0.3 {
        return vec![1.0];
    }
    let r = (3.0 * sigma).ceil() as isize;
    let mut k: Vec<f32> = (-r..=r)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let s: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= s);
    k
}

/// Row `y` of `plane` convolved with a separable odd `kernel`, edges clamped:
/// vertical pass into `tmp`, edge-padded into `pad`, horizontal pass into `out`.
/// Streaming (no full-size intermediate, no transposes), so cheap enough for
/// the sharpening that runs on every render.
#[allow(clippy::too_many_arguments)]
pub(super) fn convolve_row(
    plane: &[f32],
    w: usize,
    h: usize,
    y: usize,
    kernel: &[f32],
    tmp: &mut [f32],
    pad: &mut [f32],
    out: &mut [f32],
) {
    let r = kernel.len() / 2;
    tmp.fill(0.0);
    for (j, &kj) in kernel.iter().enumerate() {
        let yy = (y + j).saturating_sub(r).min(h - 1);
        for (t, &v) in tmp.iter_mut().zip(&plane[yy * w..(yy + 1) * w]) {
            *t += kj * v;
        }
    }
    pad[..r].fill(tmp[0]);
    pad[r..r + w].copy_from_slice(tmp);
    pad[r + w..].fill(tmp[w - 1]);
    out.fill(0.0);
    for (j, &kj) in kernel.iter().enumerate() {
        for (o, &v) in out.iter_mut().zip(&pad[j..j + w]) {
            *o += kj * v;
        }
    }
}

pub(super) use crate::filters::{box_blur_frac, downscale, guided_coefficients};
pub(super) use crate::math::{dot, lerp_position, srgb_decode, srgb_encode};

/// Change a pixel's linear luminance from `y` to `y_new` keeping its
/// chromaticity: scale RGB by the ratio, capped at `max_ratio`; any further
/// brightening (and any change to a pixel too dark to scale) is added as
/// neutral grey, which raises luminance one for one (the weights sum to 1).
#[inline]
pub(super) fn set_luminance(px: &mut [f32], y: f32, y_new: f32, max_ratio: f32) {
    if y > MIN_SCALE_Y {
        let ratio = y_new / y;
        if ratio <= max_ratio {
            px.iter_mut().for_each(|v| *v *= ratio);
        } else {
            let add = y_new - y * max_ratio;
            px.iter_mut().for_each(|v| *v = *v * max_ratio + add);
        }
    } else {
        let add = y_new - y;
        px.iter_mut().for_each(|v| *v += add);
    }
}

/// Encoded luminance plane minus `offset`.
pub(super) fn encoded_luminance(img: &Image, offset: f32) -> Vec<f32> {
    let t = transfer();
    let lw = luminance_weights();
    img.rgb
        .par_chunks_exact(3)
        .map(|p| t.encode(bounded(dot(lw, p))) - offset)
        .collect()
}

/// Linear luminance made safe to filter: clamped to ±[`MAX_LINEAR`], NaN to 0.
#[inline]
pub(super) fn bounded(y: f32) -> f32 {
    if y.is_nan() {
        0.0
    } else {
        y.clamp(-MAX_LINEAR, MAX_LINEAR)
    }
}

/// Slider value clamped to its range; non-finite values fall back to `default`.
pub(super) fn slider(v: f64, default: f64, lo: f64, hi: f64) -> f64 {
    if v.is_finite() { v } else { default }.clamp(lo, hi)
}

/// Linear interpolation in a table sampling 0..1 at `M - 1` steps (fixed size,
/// so the compiler drops the bounds checks). `v` must be in 0..1.
#[inline]
pub(super) fn interp<const M: usize>(t: &[f32; M], v: f32) -> f32 {
    let steps = M - 1;
    let pos = v * steps as f32;
    let i = (pos as usize).min(steps - 1);
    t[i] + (t[i + 1] - t[i]) * (pos - i as f32)
}

/// `x` clamped to 0..1, NaN to 0.
#[inline]
pub(super) fn unit(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) }
}

pub(super) const LUT_STEPS: usize = 256;

/// A function of encoded luminance (0..1, clamped; NaN reads as 0) sampled
/// for per-pixel use.
pub(super) struct Lut(pub(super) Box<[f32; LUT_STEPS + 1]>);

impl Lut {
    pub(super) fn from_fn(f: impl Fn(f32) -> f32) -> Lut {
        let v: Vec<f32> = (0..=LUT_STEPS)
            .map(|i| f(i as f32 / LUT_STEPS as f32))
            .collect();
        Lut(v.into_boxed_slice().try_into().expect("LUT length"))
    }

    #[inline]
    pub(super) fn at(&self, x: f32) -> f32 {
        interp(&self.0, unit(x))
    }

    pub(super) fn max(&self) -> f32 {
        self.0.iter().copied().fold(f32::NEG_INFINITY, f32::max)
    }
}

pub(super) const ENC_STEPS: usize = 1 << 14;

pub(super) const DEC_STEPS: usize = 1 << 12;

/// The sRGB transfer as interpolated tables (exact formula outside 0..1, odd
/// extension below 0). The encode table is fine enough (2^14 steps) that its
/// error near black, where the curve bends most, stays around 1e-6.
pub(super) struct Transfer {
    pub(super) enc: Box<[f32; ENC_STEPS + 1]>,
    pub(super) dec: Box<[f32; DEC_STEPS + 1]>,
}

pub(super) fn transfer() -> &'static Transfer {
    static TRANSFER: OnceLock<Transfer> = OnceLock::new();
    TRANSFER.get_or_init(|| {
        let enc: Vec<f32> = (0..=ENC_STEPS)
            .map(|i| srgb_encode(i as f32 / ENC_STEPS as f32))
            .collect();
        let dec: Vec<f32> = (0..=DEC_STEPS)
            .map(|i| srgb_decode(i as f32 / DEC_STEPS as f32))
            .collect();
        Transfer {
            enc: enc.into_boxed_slice().try_into().expect("table length"),
            dec: dec.into_boxed_slice().try_into().expect("table length"),
        }
    })
}

impl Transfer {
    #[inline]
    pub(super) fn encode(&self, v: f32) -> f32 {
        if (0.0..=1.0).contains(&v) {
            interp(&self.enc, v)
        } else if v > 1.0 {
            srgb_encode(v)
        } else if v < 0.0 {
            -self.encode(-v)
        } else {
            0.0 // NaN
        }
    }

    #[inline]
    pub(super) fn decode(&self, v: f32) -> f32 {
        if (0.0..=1.0).contains(&v) {
            interp(&self.dec, v)
        } else if v > 1.0 {
            srgb_decode(v)
        } else if v < 0.0 {
            -self.decode(-v)
        } else {
            0.0 // NaN
        }
    }
}
