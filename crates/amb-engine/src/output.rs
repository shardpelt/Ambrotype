// SPDX-License-Identifier: GPL-3.0-or-later
//! Output: linear ProPhoto → display-referred sRGB values. Files are written by `amb-export`.

use amb_color::matrix::{PROPHOTO_TO_XYZ_D50, mul3, xyz_d50_to_srgb};
use rayon::prelude::*;

use crate::pipeline::ProPhotoImage;

/// Convert to sRGB-encoded values in 0..1 (hard clip; gamut mapping comes later).
pub fn to_srgb(img: &ProPhotoImage) -> Vec<f32> {
    let m = mul3(&xyz_d50_to_srgb(), &PROPHOTO_TO_XYZ_D50).map(|row| row.map(|v| v as f32));
    let mut out = vec![0.0f32; img.rgb.len()];
    out.par_chunks_mut(3)
        .zip(img.rgb.par_chunks(3))
        .for_each(|(o, p)| {
            for (row, slot) in m.iter().zip(o.iter_mut()) {
                *slot = crate::math::srgb_encode(
                    (row[0] * p[0] + row[1] * p[1] + row[2] * p[2]).clamp(0.0, 1.0),
                );
            }
        });
    out
}
