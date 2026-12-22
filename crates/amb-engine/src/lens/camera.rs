// SPDX-License-Identifier: GPL-3.0-or-later
//! The camera-space corrections: the resampling pass and its interpolation.

use super::*;

/// Apply the camera-space part of the lens corrections. `crop_factor` is the
/// camera's, when known.
pub fn apply_camera(
    rgb: &[f32],
    width: usize,
    height: usize,
    crop_factor: Option<f64>,
    lc: &LensCorrections,
    k: &LensStrengths,
) -> CameraPass {
    apply_camera_cropped(rgb, width, height, crop_factor, lc, k, None, None)
}

/// [`apply_camera`], then Transform, crop and straighten in the same
/// resampling pass. `warp` maps the transformed frame into the lens-corrected
/// one ([`crate::transform::Transform::sampling_map`]); the output is
/// `crop`'s size, and `crop` maps it into the transformed frame. Parts
/// outside the source are blank. With Constrain Crop, the transformed frame
/// is zoomed until no blank areas remain.
#[allow(clippy::too_many_arguments)]
pub fn apply_camera_cropped(
    rgb: &[f32],
    width: usize,
    height: usize,
    crop_factor: Option<f64>,
    lc: &LensCorrections,
    k: &LensStrengths,
    crop: Option<&CropGeometry>,
    warp: Option<&Homography>,
) -> CameraPass {
    apply_camera_window(rgb, width, height, crop_factor, lc, k, crop, warp, None)
}

/// [`apply_camera_cropped`] for `window` of the output only (all of it when
/// `None`): the pass returns that rectangle, sampled exactly as the full
/// output would be there.
#[allow(clippy::too_many_arguments)]
pub fn apply_camera_window(
    rgb: &[f32],
    width: usize,
    height: usize,
    crop_factor: Option<f64>,
    lc: &LensCorrections,
    k: &LensStrengths,
    crop: Option<&CropGeometry>,
    warp: Option<&Homography>,
    window: Option<Rect>,
) -> CameraPass {
    let input = CameraInput {
        rgb,
        width,
        height,
        crop_factor,
        lc,
        k,
        crop,
        warp,
        window,
    };
    let (src, map, win) = prepare(&input);
    match map {
        Some(map) => resample(SourceRect::whole(&src, width, height), &map, win),
        None => copy_window(src, width, height, win),
    }
}

/// What the camera-space pass works on: the source photo and the settings.
#[derive(Clone, Copy)]
pub struct CameraInput<'a> {
    /// Interleaved camera RGB, `width × height`.
    pub rgb: &'a [f32],
    pub width: usize,
    pub height: usize,
    /// The camera's crop factor, when known.
    pub crop_factor: Option<f64>,
    pub lc: &'a LensCorrections,
    pub k: &'a LensStrengths,
    pub crop: Option<&'a CropGeometry>,
    pub warp: Option<&'a Homography>,
    /// The part of the output to make; all of it when `None`.
    pub window: Option<Rect>,
}

impl CameraInput<'_> {
    /// The active profile, bound to this photo's size.
    pub(super) fn profile(&self) -> Option<Geometry> {
        let frame = ImageFrame {
            width: self.width,
            height: self.height,
            crop_factor: self.crop_factor,
        };
        self.lc.active_profile().map(|c| Geometry::new(c, &frame))
    }
}

/// The pass up to its resample: the source with the vignetting gains
/// applied, the output-to-source map (`None`: nothing moves) and the
/// output window.
pub(super) fn prepare<'a>(input: &CameraInput<'a>) -> (Cow<'a, [f32]>, Option<LensMap>, Rect) {
    let CameraInput {
        rgb,
        width,
        height,
        lc,
        k,
        crop,
        window,
        ..
    } = *input;
    let profile = input.profile();
    let (full_w, full_h) = crop.map_or((width, height), |c| (c.width, c.height));
    let win = window.unwrap_or(Rect {
        x: 0,
        y: 0,
        width: full_w,
        height: full_h,
    });
    let mut src = Cow::Borrowed(rgb);

    // 1. Vignetting gains on the source pixels.
    let profile_vignette = profile
        .as_ref()
        .filter(|g| g.has_vignetting() && lc.vignetting_scale > 0.0);
    if profile_vignette.is_some() || lc.vignette_amount != 0.0 {
        let (cx, cy, half_diag) = centre(width, height);
        let vs = lc.vignetting_scale / 100.0;
        let start = k.manual_vignette_start_min
            + (k.manual_vignette_start_max - k.manual_vignette_start_min)
                * (lc.vignette_midpoint / 100.0).clamp(0.0, 1.0);
        let manual_stops = k.manual_vignette_stops * lc.vignette_amount / 100.0;
        src.to_mut()
            .par_chunks_mut(width * 3)
            .enumerate()
            .for_each(|(y, row)| {
                for x in 0..width {
                    let (fx, fy) = (x as f64, y as f64);
                    let mut gain = 1.0;
                    if let Some(g) = profile_vignette {
                        gain *= g.vignette_gain(fx, fy).powf(vs);
                    }
                    if manual_stops != 0.0 {
                        let r = (fx - cx).hypot(fy - cy) / half_diag;
                        gain *= (manual_stops * smoothstep(start, 1.0, r)).exp2();
                    }
                    let gain = gain as f32;
                    for v in &mut row[x * 3..x * 3 + 3] {
                        *v *= gain;
                    }
                }
            });
    }

    // 2. Lateral chromatic aberration model.
    let auto_ca = if lc.auto_ca {
        estimate_ca(&src, width, height, k.ca_max_shift.clamp(0.5, 16.0))
    } else {
        None
    };

    // 3. Geometry.
    let map = LensMap::new(input, auto_ca);
    (src, map, win)
}

/// `win` of the source as it is (a pass where nothing moves).
pub(super) fn copy_window(
    src: Cow<'_, [f32]>,
    width: usize,
    height: usize,
    win: Rect,
) -> CameraPass {
    let rgb = if win.width == width && win.height == height {
        src.into_owned()
    } else {
        let mut out = Vec::with_capacity(win.width * win.height * 3);
        for y in win.y..win.bottom() {
            out.extend_from_slice(&src[(y * width + win.x) * 3..(y * width + win.right()) * 3]);
        }
        out
    };
    CameraPass {
        width: win.width,
        height: win.height,
        rgb,
        blank: None,
    }
}

/// The source pixels a resample reads: `rect` of the photo (all of it, or
/// the part a window needs), whose size the map knows.
#[derive(Clone, Copy)]
pub(super) struct SourceRect<'a> {
    pub rgb: &'a [f32],
    pub rect: Rect,
}

impl<'a> SourceRect<'a> {
    pub fn whole(rgb: &'a [f32], width: usize, height: usize) -> Self {
        SourceRect {
            rgb,
            rect: Rect {
                x: 0,
                y: 0,
                width,
                height,
            },
        }
    }
}

/// The resample: `win` of the output, each pixel's channels sampled
/// (Catmull-Rom, clamped at the photo's edges) where `map` sends them.
pub(super) fn resample(src: SourceRect, map: &LensMap, win: Rect) -> CameraPass {
    let (width, height) = (map.width, map.height);
    let SourceRect { rgb: src, rect } = src;
    let (rw, rh) = (rect.width, rect.height);
    // Clamped at the photo's edges, then into the rectangle (exact: whole
    // pixels are subtracted).
    let at = |x: f64, y: f64| {
        (
            x.clamp(0.0, (width - 1) as f64) - rect.x as f64,
            y.clamp(0.0, (height - 1) as f64) - rect.y as f64,
        )
    };
    let (out_w, out_h) = (win.width, win.height);
    let mut out = vec![0.0f32; out_w * out_h * 3];
    let mut blank = vec![false; out_w * out_h];
    out.par_chunks_mut(out_w * 3)
        .zip(blank.par_chunks_mut(out_w))
        .enumerate()
        .for_each(|(y, (row, blank_row))| {
            for x in 0..out_w {
                // Output pixel → lens-corrected frame (crop) → source (lens).
                let (ox, oy) = ((win.x + x) as f64, (win.y + y) as f64);
                let (fx, fy) = map.frame(ox, oy);
                let (gx, gy) = map.green(fx, fy);
                if !map.inside(fx, fy) || !map.inside(gx, gy) {
                    blank_row[x] = true;
                }
                if !(gx.is_finite() && gy.is_finite()) {
                    // Beyond the transformed photo's horizon.
                    continue;
                }
                let pos = map.channels(gx, gy);
                if pos[0] == pos[1] && pos[2] == pos[1] {
                    let (sx, sy) = at(gx, gy);
                    let v = sample_bicubic_rgb(src, rw, rh, sx, sy);
                    row[x * 3..x * 3 + 3].copy_from_slice(&v);
                } else {
                    for (c, (px, py)) in pos.iter().enumerate() {
                        let (sx, sy) = at(*px, *py);
                        row[x * 3 + c] = sample_bicubic(src, rw, rh, c, sx, sy);
                    }
                }
            }
        });
    let any_blank = blank.iter().any(|b| *b);
    CameraPass {
        width: out_w,
        height: out_h,
        rgb: out,
        blank: any_blank.then_some(blank),
    }
}

pub(super) fn catmull_rom(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        0.5 * (-t3 + 2.0 * t2 - t),
        0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
        0.5 * (-3.0 * t3 + 4.0 * t2 + t),
        0.5 * (t3 - t2),
    ]
}

/// Catmull-Rom sample of channel `c` at (x, y), clamping at the edges.
fn sample_bicubic(rgb: &[f32], w: usize, h: usize, c: usize, x: f64, y: f64) -> f32 {
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x.floor() as isize, y.floor() as isize);
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let (wx, wy) = (catmull_rom(fx), catmull_rom(fy));
    let mut acc = 0.0f32;
    for (j, wyj) in wy.iter().enumerate() {
        let yy = (y0 + j as isize - 1).clamp(0, h as isize - 1) as usize;
        let row = &rgb[yy * w * 3..(yy + 1) * w * 3];
        let mut racc = 0.0f32;
        for (i, wxi) in wx.iter().enumerate() {
            let xx = (x0 + i as isize - 1).clamp(0, w as isize - 1) as usize;
            racc += wxi * row[xx * 3 + c];
        }
        acc += wyj * racc;
    }
    acc
}

/// Catmull-Rom sample of all three channels at (x, y).
pub(crate) fn sample_bicubic_rgb(rgb: &[f32], w: usize, h: usize, x: f64, y: f64) -> [f32; 3] {
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x.floor() as isize, y.floor() as isize);
    let (wx, wy) = (
        catmull_rom((x - x0 as f64) as f32),
        catmull_rom((y - y0 as f64) as f32),
    );
    let xs: [usize; 4] =
        std::array::from_fn(|i| (x0 + i as isize - 1).clamp(0, w as isize - 1) as usize);
    let mut acc = [0.0f32; 3];
    for (j, wyj) in wy.iter().enumerate() {
        let yy = (y0 + j as isize - 1).clamp(0, h as isize - 1) as usize;
        let row = &rgb[yy * w * 3..(yy + 1) * w * 3];
        let mut racc = [0.0f32; 3];
        for (xx, wxi) in xs.iter().zip(wx) {
            let p = &row[xx * 3..xx * 3 + 3];
            racc[0] += wxi * p[0];
            racc[1] += wxi * p[1];
            racc[2] += wxi * p[2];
        }
        for c in 0..3 {
            acc[c] += wyj * racc[c];
        }
    }
    acc
}

/// Bilinear sample of channel `c` (clamped).
pub(super) fn sample_bilinear(rgb: &[f32], w: usize, h: usize, c: usize, x: f64, y: f64) -> f64 {
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let at = |xx: usize, yy: usize| f64::from(rgb[(yy * w + xx) * 3 + c]);
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// The edges a lens correction leaves and the grey that fills them, for a
/// backend that fills them itself ([`fill_blank`] is the engine's own).
#[derive(Debug, Clone)]
pub struct BlankFill {
    /// One flag per output pixel.
    pub blank: Vec<bool>,
    k: LensStrengths,
}

impl BlankFill {
    pub fn new(blank: Vec<bool>, k: LensStrengths) -> BlankFill {
        BlankFill { blank, k }
    }

    /// The display-linear grey the edges are painted.
    pub fn value(&self) -> f32 {
        self.k.blank_fill as f32
    }

    /// The engine's own fill.
    pub fn apply_cpu(&self, img: &mut Image) {
        fill_blank(img, &self.blank, &self.k);
    }
}

/// Paint the blank areas left by the geometric corrections.
pub fn fill_blank(img: &mut Image, blank: &[bool], k: &LensStrengths) {
    let v = k.blank_fill as f32;
    img.rgb
        .par_chunks_mut(3)
        .zip(blank.par_iter())
        .for_each(|(p, b)| {
            if *b {
                p.copy_from_slice(&[v, v, v]);
            }
        });
}
