// SPDX-License-Identifier: GPL-3.0-or-later
//! Glow style Diffusion: a soft mist over the whole picture, as a diffusion
//! filter makes. Only lightens: shadows lift, highlights spread.

use rayon::prelude::*;

use super::*;

/// Diffusion's blur sigma as a share of bloom's at the same Size.
const SIGMA_OF_BLOOM: f32 = 0.5;
/// How much of the mist shows at Diffusion 100.
const MIX: f32 = 0.7;

/// The mist's blur sigma, pixels.
pub(super) fn sigma(bloom_sigma: f32) -> f32 {
    (SIGMA_OF_BLOOM * bloom_sigma).max(0.5)
}

/// `out = lerp(img, max(img, blur), MIX * amount)` per channel.
pub(super) fn apply_diffusion(img: &mut Image, g: &Glow, bloom_sigma: f32) {
    let (w, h) = (img.width, img.height);
    let a = MIX * (g.diffusion.clamp(0.0, 100.0) / 100.0) as f32;
    for c in 0..3 {
        let plane: Vec<f32> = img.rgb.par_chunks_exact(3).map(|p| p[c]).collect();
        let blur = gaussian_blur(&plane, w, h, sigma(bloom_sigma));
        img.rgb
            .par_chunks_exact_mut(3)
            .zip(blur.par_iter())
            .for_each(|(p, b)| p[c] += a * (b - p[c]).max(0.0));
    }
}
