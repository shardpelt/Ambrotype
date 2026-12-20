// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying a mask: what a render draws, and the local adjustments through it.

use super::*;
use crate::effects::{self, Grain};
use crate::grading::GradeCurves;
use std::sync::Arc;

/// Masks drawn for one render, with the adjustments they carry. A mask's
/// plane is shared by the lists it is in, so each mask costs one plane.
pub struct Drawn {
    planes: Vec<(LocalAdjustments, Arc<Vec<f32>>)>,
    /// The masks with point curves, and where they apply.
    curves: Vec<(Arc<LocalCurves>, Arc<Vec<f32>>)>,
    /// The masks with Point Color swatches, and where they apply.
    point_colors: Vec<(PointColors, Arc<Vec<f32>>)>,
    overlay: Option<Arc<Vec<f32>>>,
    /// The part of the output the planes cover.
    tile: Tile,
    /// The colours the colour range masks selected (see [`draw_in`]).
    pub colour_targets: Vec<Vec<[f32; 3]>>,
    /// Where Select Sky found the sky.
    pub sky_maps: Vec<SkyMap>,
    /// What went wrong while drawing (a model that failed), for the person.
    pub notes: Vec<String>,
}

/// Draw every mask for an image at the end of the scene-linear stage.
/// `frame` is the uncropped frame's size, `crop` the output → frame map,
/// `encode` maps scene-linear luminance to the perceptual 0..1 scale range
/// masks select on.
pub fn draw(
    masks: &Masks,
    img: &Image,
    frame: (usize, usize),
    crop: Option<&CropGeometry>,
    encode: impl Fn(f32) -> f32 + Sync,
    strengths: &MaskStrengths,
) -> Drawn {
    draw_in(
        masks,
        img,
        frame,
        crop,
        encode,
        strengths,
        &Tile::of(img),
        None,
        None,
    )
}

/// [`draw`] for `img` holding `tile` of the output. Colour range masks
/// select `colour_targets` when given (as measured by a render of the whole
/// output, [`Drawn::colour_targets`]); otherwise the colours under their
/// samples here.
#[allow(clippy::too_many_arguments)]
pub fn draw_in(
    masks: &Masks,
    img: &Image,
    frame: (usize, usize),
    crop: Option<&CropGeometry>,
    encode: impl Fn(f32) -> f32 + Sync,
    strengths: &MaskStrengths,
    tile: &Tile,
    colour_targets: Option<&[Vec<[f32; 3]>]>,
    sky_maps: Option<&[SkyMap]>,
) -> Drawn {
    let frame = Frame::new(frame, crop).in_tile(tile);
    let lw = luminance_weights();
    let luminance: Option<Vec<f32>> =
        masks.needs(|s| matches!(s, Shape::Luminance(_))).then(|| {
            img.rgb
                .par_chunks(3)
                .map(|p| encode((lw[0] * p[0] + lw[1] * p[1] + lw[2] * p[2]).max(0.0)))
                .collect()
        });
    let lab: Option<Vec<[f32; 3]>> = masks
        .needs(|s| match s {
            Shape::Color { .. } | Shape::Sky => true,
            Shape::Brush(strokes) => strokes.iter().any(|k| k.auto),
            _ => false,
        })
        .then(|| {
            let ok = OkLab::new();
            img.rgb
                .par_chunks(3)
                .map(|p| {
                    // Compare colours as they look: tone-encode the light first.
                    let y = (lw[0] * p[0] + lw[1] * p[1] + lw[2] * p[2]).max(1e-6);
                    let s = encode(y) / y;
                    ok.from_working([p[0] * s, p[1] * s, p[2] * s])
                })
                .collect()
        });
    // The subject model sees the photo as it looks, in sRGB (a tile gets the
    // whole photo's map, and refines its edges on its own pixels).
    let srgb: Option<Vec<f32>> = masks.needs(|s| matches!(s, Shape::Model(_))).then(|| {
        let (to_srgb, _) = crate::pipeline::srgb_matrices();
        img.rgb
            .par_chunks(3)
            .flat_map_iter(|p| {
                (0..3).map(move |i| {
                    let v = to_srgb[i][0] * p[0] + to_srgb[i][1] * p[1] + to_srgb[i][2] * p[2];
                    v.max(0.0)
                })
            })
            .map(|v| encode(v).clamp(0.0, 1.0))
            .collect()
    });
    let reference = Reference {
        luminance: luminance.as_deref(),
        lab: lab.as_deref(),
        srgb: srgb.as_deref(),
        width: img.width,
        height: img.height,
        strengths: *strengths,
        tile: *tile,
    };
    let mut planes = Vec::new();
    let mut curves = Vec::new();
    let mut point_colors = Vec::new();
    let mut overlay = None;
    let mut targets = Targets {
        given: colour_targets,
        measured: Vec::new(),
        sky_given: sky_maps,
        sky_measured: Vec::new(),
        notes: Vec::new(),
    };
    for c in &masks.corrections {
        let shown = masks.overlay.is_some() && masks.overlay == c.index;
        if !shown && !c.changes_anything() {
            continue;
        }
        let alpha = Arc::new(draw_correction(c, &frame, &reference, &mut targets));
        if shown {
            match &masks.overlay_alpha {
                Some(out) => out.put(alpha.clone()),
                None => overlay = Some(alpha.clone()),
            }
        }
        if let Some(k) = &c.curves {
            curves.push((k.clone(), alpha.clone()));
        }
        if let Some(p) = &c.point_colors {
            point_colors.push((p.clone(), alpha.clone()));
        }
        if !c.adjust.is_neutral() {
            planes.push((c.adjust, alpha));
        }
    }
    Drawn {
        planes,
        curves,
        point_colors,
        overlay,
        tile: *tile,
        colour_targets: targets.measured,
        sky_maps: targets.sky_measured,
        notes: targets.notes,
    }
}

/// A mask's Noise setting as the pipeline's noise reduction (one place, so
/// `reach` and `apply_detail` can't drift apart).
fn noise_settings(k: &MaskStrengths, noise: f64, shrunk: f64) -> NoiseReduction {
    NoiseReduction {
        luminance: k.noise * noise / 100.0,
        luminance_detail: 50.0,
        luminance_contrast: 0.0,
        color: 0.0,
        color_detail: 50.0,
        color_smoothness: 50.0,
        shrunk,
    }
}

/// A mask's added Sharpness (above 0) as the pipeline's sharpening.
fn sharpen_settings(k: &MaskStrengths, sharpness: f64) -> Sharpening {
    Sharpening {
        amount: k.sharpness * sharpness / 100.0,
        radius: 1.0,
        detail: 25.0,
        masking: 0.0,
    }
}

/// How far (pixels) the masks' local adjustments reach at `scale` (the
/// shapes themselves are drawn per pixel).
pub fn reach(masks: &Masks, cal: &Calibration, glow: &Glow, scale: f32) -> usize {
    let k = &cal.masks;
    masks
        .corrections
        .iter()
        .map(|c| {
            let a = &c.adjust;
            let contrast = a.local_contrast();
            let noise = (a.noise > 0.0).then(|| noise_settings(k, a.noise, 1.0));
            let sharpness = if a.sharpness > 0.0 {
                detail::sharpening_reach(&sharpen_settings(k, a.sharpness), &cal.detail)
            } else if a.sharpness < 0.0 {
                gaussian_reach(((k.soften_sigma * -a.sharpness / 100.0) as f32 * scale).max(0.3))
            } else {
                0
            };
            let glow_reach = crate::glow::reach(&crate::glow::local(glow, a.glow), scale)
                + crate::glow::reach(&crate::glow::local_styled(glow, a.styled_glow), scale);
            local::reach(&contrast, &cal.local, scale)
                + crate::local_tone::reach(&a.tone(k), &cal.tone, scale)
                + glow_reach
                + noise.map_or(0, |n| detail::noise_reduction_reach(&n, &cal.detail))
                + sharpness
        })
        .sum()
}

fn changes_contrast(a: &LocalAdjustments) -> bool {
    !a.local_contrast().is_neutral()
}

/// Blend `alt` into `img` through `alpha`.
pub(super) fn blend(img: &mut Image, alt: &Image, alpha: &[f32]) {
    img.rgb
        .par_chunks_mut(3)
        .zip(alt.rgb.par_chunks(3))
        .zip(alpha.par_iter())
        .for_each(|((p, q), &a)| {
            if a > 0.0 {
                for c in 0..3 {
                    p[c] += (q[c] - p[c]) * a;
                }
            }
        });
}

/// Run `stage` on a copy of `img` and blend the copy in through `alpha`. A
/// mask that selects nothing changes nothing, so the copy and the stage are
/// skipped.
fn through_mask(img: &mut Image, alpha: &[f32], stage: impl FnOnce(&mut Image)) {
    if alpha.iter().all(|&a| a <= 0.0) {
        return;
    }
    let mut alt = img.clone();
    stage(&mut alt);
    blend(img, &alt, alpha);
}

/// A turn of encoded colours about the greys ([`MaskStrengths::hue_grey`]).
struct HueTurn {
    grey: [f32; 3],
    quarter: [[f32; 3]; 3],
}

impl HueTurn {
    fn new(k: &MaskStrengths) -> HueTurn {
        HueTurn {
            grey: k.hue_grey.map(|v| v as f32),
            quarter: k.hue_turn.map(|[r, g]| [r, g, -r - g].map(|v| v as f32)),
        }
    }

    /// `rgb` turned by `angle` (radians).
    fn by(&self, rgb: [f32; 3], angle: f32) -> [f32; 3] {
        let e = rgb.map(|v| local::srgb_encode(v.max(0.0)));
        let dot = |w: &[f32; 3]| w[0] * e[0] + w[1] * e[1] + w[2] * e[2];
        let (sin, cos) = angle.sin_cos();
        let grey = dot(&self.grey);
        std::array::from_fn(|c| {
            let v = grey + cos * (e[c] - grey) + sin * dot(&self.quarter[c]);
            local::srgb_decode(v.max(0.0))
        })
    }
}

impl Drawn {
    fn each(
        &self,
        active: impl Fn(&LocalAdjustments) -> bool,
    ) -> impl Iterator<Item = &(LocalAdjustments, Arc<Vec<f32>>)> {
        self.planes.iter().filter(move |(a, _)| active(a))
    }

    /// Exposure, Temp and Tint on scene-linear ProPhoto.
    pub fn apply_light(&self, img: &mut Image, k: &MaskStrengths) {
        for (a, alpha) in self.each(|a| a.exposure != 0.0 || a.temperature != 0.0 || a.tint != 0.0)
        {
            let (t, n) = (a.temperature / 100.0, a.tint / 100.0);
            let log_gain: [f32; 3] = std::array::from_fn(|c| {
                (k.temperature[c] * t + k.tint[c] * n + a.exposure * std::f64::consts::LN_2) as f32
            });
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .for_each(|(p, &m)| {
                    if m > 0.0 {
                        for c in 0..3 {
                            p[c] *= (log_gain[c] * m).exp();
                        }
                    }
                });
        }
    }

    /// Global Defringe (`global`) held back where masks have a negative
    /// local Defringe, then each positive one: a Defringe of its own, with
    /// the global hue ranges, inside its mask.
    pub fn apply_defringe(&self, img: &mut Image, global: &Defringe, cal: &Calibration) {
        let mut protect: Option<Vec<f32>> = None;
        for (a, alpha) in self.each(|a| a.defringe < 0.0) {
            let s = (-a.defringe / 100.0).min(1.0) as f32;
            let w = protect.get_or_insert_with(|| vec![1.0; alpha.len()]);
            w.iter_mut()
                .zip(alpha.iter())
                .for_each(|(w, &m)| *w *= 1.0 - s * m);
        }
        lens::apply_defringe_weighted(img, global, &cal.lens, &self.tile, protect.as_deref());
        lens::apply_auto_defringe_in(img, global, &cal.lens, &self.tile);
        for (a, alpha) in self.each(|a| a.defringe > 0.0) {
            let amount = cal.masks.defringe * a.defringe / 100.0;
            let d = Defringe {
                purple_amount: amount,
                green_amount: amount,
                ..*global
            };
            lens::apply_defringe_weighted(img, &d, &cal.lens, &self.tile, Some(&alpha[..]));
        }
    }

    /// Local Dehaze. Each mask's haze is measured on the image (a whole
    /// output; `full` is the full output's size), or taken from `given` (one
    /// per Dehaze mask, in order, as measured on the whole output). Returns
    /// the measured estimates.
    pub fn apply_dehaze(
        &self,
        img: &mut Image,
        cal: &Calibration,
        given: Option<&[dehaze::Estimate]>,
        full: (usize, usize),
    ) -> Vec<dehaze::Estimate> {
        let mut measured = Vec::new();
        for (i, (a, alpha)) in self.each(|a| a.dehaze != 0.0).enumerate() {
            // With the estimate given nothing is measured, so a mask that
            // selects nothing changes nothing; a measuring render must run
            // every mask to hand its estimates on in step.
            if given.is_some() && alpha.iter().all(|&a| a <= 0.0) {
                continue;
            }
            let mut alt = img.clone();
            let haze = match given.and_then(|e| e.get(i)) {
                Some(e) => dehaze::Haze::Given(e),
                None => dehaze::Haze::Measure { full },
            };
            measured.extend(dehaze::apply_haze(
                &mut alt,
                a.dehaze,
                &cal.dehaze,
                &self.tile,
                haze,
            ));
            blend(img, &alt, alpha);
        }
        measured
    }

    /// Contrast, Highlights, Shadows, Whites, Blacks on display-linear light,
    /// hue-preserving like the global ones. Highlights and Shadows are the
    /// local operator ([`crate::local_tone`]) run on a copy and blended in
    /// through the mask, as the global ones run before the tone curve.
    pub fn apply_tone(&self, img: &mut Image, cal: &Calibration, lut_size: usize) {
        let lw = luminance_weights();
        for (a, alpha) in self.each(|a| a.highlights != 0.0 || a.shadows != 0.0) {
            through_mask(img, alpha, |alt| {
                crate::local_tone::apply_scaled(
                    alt,
                    &a.tone(&cal.masks),
                    &cal.tone,
                    self.tile.scale(),
                )
            });
        }
        let curve = |a: &LocalAdjustments| ToneControls {
            highlights: 0.0,
            shadows: 0.0,
            ..a.tone(&cal.masks)
        };
        for (a, alpha) in self.each(|a| !curve(a).is_neutral()) {
            let lut = tone::tone_lut(&curve(a), &cal.tone, lut_size);
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .for_each(|(p, &m)| {
                    if m <= 0.0 {
                        return;
                    }
                    let y = lw[0] * p[0] + lw[1] * p[1] + lw[2] * p[2];
                    if y > 1e-6 {
                        let yc = y.min(1.0);
                        let target =
                            local::srgb_decode(local::lookup(&lut, local::srgb_encode(yc)));
                        let scale = (target / yc).max(0.0).powf(m);
                        for v in p.iter_mut() {
                            *v *= scale;
                        }
                    }
                });
        }
    }

    /// Local Glow: each mask's own glow passes (see [`crate::glow::local`]
    /// and [`crate::glow::local_styled`]), run on a copy of the image and
    /// blended in through the mask.
    pub fn apply_glow(&self, img: &mut Image, global: &Glow) {
        for (a, alpha) in self.each(LocalAdjustments::glows) {
            let passes = [
                crate::glow::local_styled(global, a.styled_glow),
                crate::glow::local(global, a.glow),
            ];
            through_mask(img, alpha, |alt| {
                for glow in &passes {
                    crate::glow::apply_in(alt, glow, &self.tile);
                }
            });
        }
    }

    /// Local Texture and Clarity: the global filter on a copy, blended in
    /// through the mask. `given`: each mask's coarse half as
    /// [`Drawn::measure_local_contrast`] found it, for a part of the photo.
    pub fn apply_local_contrast(
        &self,
        img: &mut Image,
        k: &local::LocalStrengths,
        given: Option<&[Option<local::Coarse>]>,
        rendered: bool,
    ) {
        for (i, (a, alpha)) in self.each(changes_contrast).enumerate() {
            let coarse = given.and_then(|g| g.get(i)).and_then(Option::as_ref);
            through_mask(img, alpha, |alt| {
                local::apply_in(alt, &a.local_contrast(), k, &self.tile, coarse, rendered)
            });
        }
    }

    /// Each mask's coarse half, measured on `img`: the photo these masks were
    /// drawn for, or a small copy of one `full` pixels large. Leaves the
    /// masks' change in `img`, as the next mask sees it.
    pub fn measure_local_contrast(
        &self,
        img: &mut Image,
        k: &local::LocalStrengths,
        full: (usize, usize),
        rendered: bool,
    ) -> Vec<Option<local::Coarse>> {
        let mut out = Vec::new();
        for (a, alpha) in self.each(changes_contrast) {
            let coarse = local::measure(img, &a.local_contrast(), k, full);
            through_mask(img, alpha, |alt| {
                local::apply_in(
                    alt,
                    &a.local_contrast(),
                    k,
                    &self.tile,
                    coarse.as_ref(),
                    rendered,
                )
            });
            out.push(coarse);
        }
        out
    }

    /// Each mask's point curves, after the global curves, faded by the mask.
    pub fn apply_curves(&self, img: &mut Image) {
        const LUT: usize = 4096;
        for (k, alpha) in &self.curves {
            let main = k.main.as_ref().map(|s| s.lut(LUT));
            let channels: Vec<Option<Vec<f32>>> = k
                .channels
                .iter()
                .map(|c| c.as_ref().map(|s| s.lut(LUT)))
                .collect();
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .for_each(|(p, &m)| {
                    if m <= 0.0 {
                        return;
                    }
                    let mut e = [p[0], p[1], p[2]].map(|v| local::srgb_encode(v.clamp(0.0, 1.0)));
                    if let Some(lut) = &main {
                        let moved = e.map(|e| local::lookup(lut, e));
                        e = tone::refine_saturation(e, moved, k.refine);
                    }
                    for ((v, e), lut) in p.iter_mut().zip(e).zip(&channels) {
                        let e = lut.as_ref().map_or(e, |lut| local::lookup(lut, e));
                        *v += (local::srgb_decode(e) - *v) * m;
                    }
                });
        }
    }

    /// Hue, then Saturation and the Color tint in OkLab, then the mask's own
    /// colour grading and Point Color.
    pub fn apply_color(&self, img: &mut Image, cal: &Calibration) {
        let k = &cal.masks;
        let ok = OkLab::new();
        for (a, alpha) in self.each(|a| a.hue != 0.0) {
            let turn = HueTurn::new(k);
            let angle = a.hue.to_radians() as f32;
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .filter(|(_, m)| **m > 0.0)
                .for_each(|(p, &m)| p.copy_from_slice(&turn.by([p[0], p[1], p[2]], angle * m)));
        }
        for (a, alpha) in self.each(|a| a.saturation != 0.0 || a.toning_saturation != 0.0) {
            let sat = (a.saturation / 100.0) as f32;
            // Lightroom's hue 0 is red, about 29° in OkLab.
            let h = (a.toning_hue + 29.0).to_radians();
            let tint = (k.toning * a.toning_saturation / 100.0) as f32;
            let (ta, tb) = (tint * h.cos() as f32, tint * h.sin() as f32);
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .for_each(|(p, &m)| {
                    if m <= 0.0 {
                        return;
                    }
                    let mut lab = ok.from_working([p[0], p[1], p[2]]);
                    let s = (1.0 + sat * m).max(0.0);
                    lab[1] = lab[1] * s + ta * m;
                    lab[2] = lab[2] * s + tb * m;
                    let rgb = ok.to_working(lab);
                    p.copy_from_slice(&rgb);
                });
        }
        for (a, alpha) in self.each(|a| !a.grading.is_neutral()) {
            let Some(op) = GradeCurves::new(&a.grading) else {
                continue;
            };
            img.rgb
                .par_chunks_mut(3)
                .zip(alpha.par_iter())
                .filter(|(_, m)| **m > 0.0)
                .for_each(|(p, &m)| {
                    let graded = op.apply([p[0], p[1], p[2]]);
                    for (v, g) in p.iter_mut().zip(graded) {
                        *v += (g - *v) * m;
                    }
                });
        }
        for (p, alpha) in &self.point_colors {
            p.apply_image(img, Some(&alpha[..]));
        }
    }

    /// Local Grain: the photo's grain (its Size and Roughness) through the
    /// mask, each mask with a pattern of its own.
    pub fn apply_grain(&self, img: &mut Image, global: &Grain, k: &Calibration) {
        for (i, (a, alpha)) in self.each(|a| a.grain > 0.0).enumerate() {
            let g = a.grain / 100.0;
            let grain = Grain {
                amount: 100.0 * g * (1.0 + k.masks.grain_curve * (1.0 - g)),
                seed: global.seed.wrapping_add(i as u64 + 1),
                film: false,
                ..*global
            };
            through_mask(img, alpha, |alt| {
                effects::apply_grain_in(alt, &grain, &k.effects, &self.tile)
            });
        }
    }

    /// Local Sharpness (added sharpening, or a soft blur below 0) and Noise.
    /// `shrunk` is the photo's ([`crate::raw::CameraImage::shrunk`]).
    pub fn apply_detail(&self, img: &mut Image, cal: &Calibration, shrunk: f32) {
        let k = &cal.masks;
        for (a, alpha) in self.each(|a| a.noise > 0.0) {
            let nr = noise_settings(k, a.noise, shrunk as f64);
            through_mask(img, alpha, |alt| {
                detail::apply_noise_reduction(alt, &nr, &cal.detail)
            });
        }
        for (a, alpha) in self.each(|a| a.sharpness != 0.0) {
            through_mask(img, alpha, |alt| {
                if a.sharpness > 0.0 {
                    let s = sharpen_settings(k, a.sharpness);
                    detail::apply_sharpening(alt, &s.at_scale(shrunk), &cal.detail);
                } else {
                    let sigma = (k.soften_sigma * -a.sharpness / 100.0) as f32 * self.tile.scale();
                    let (w, h) = (alt.width, alt.height);
                    for c in 0..3 {
                        // `alt` still equals the photo here, so blur its own plane.
                        let plane: Vec<f32> = alt.rgb.iter().skip(c).step_by(3).copied().collect();
                        let blurred = gaussian_blur(&plane, w, h, sigma.max(0.3));
                        for (i, v) in blurred.into_iter().enumerate() {
                            alt.rgb[i * 3 + c] = v;
                        }
                    }
                }
            });
        }
    }

    /// Tint the shown mask red, as Lightroom's overlay does.
    pub fn apply_overlay(&self, img: &mut Image) {
        let Some(alpha) = &self.overlay else { return };
        let red = [0.55f32, 0.04, 0.04];
        img.rgb
            .par_chunks_mut(3)
            .zip(alpha.par_iter())
            .for_each(|(p, &m)| {
                let a = 0.6 * m;
                for c in 0..3 {
                    p[c] += (red[c] - p[c]) * a;
                }
            });
    }
}

/// The overlay's red on screen (sRGB bytes), and how much of it a fully
/// masked pixel takes: close to how [`Drawn::apply_overlay`] looks.
const OVERLAY_SRGB: [f32; 3] = [230.0, 20.0, 30.0];
const OVERLAY_OPACITY: f32 = 0.5;

/// Tint `rgb` (8-bit RGB, one pixel per weight of `alpha`) red where the
/// shown mask is: the overlay drawn after the picture was measured, so the
/// red stays out of its histogram (see [`super::OverlayAlpha`]).
pub fn tint_overlay(rgb: &mut [u8], alpha: &[f32]) {
    rgb.par_chunks_mut(3)
        .zip(alpha.par_iter())
        .for_each(|(p, &m)| {
            let a = OVERLAY_OPACITY * m.clamp(0.0, 1.0);
            for c in 0..3 {
                let v = f32::from(p[c]);
                p[c] = (v + (OVERLAY_SRGB[c] - v) * a).round() as u8;
            }
        });
}

/// Where the mask's weight crosses this, the outline runs.
const OUTLINE_LEVEL: f32 = 0.5;

/// Paint a red line, 2 pixels wide, along the edge of the shown mask on
/// `rgb`: a pixel is on it when its weight and a neighbour's lie on different
/// sides of [`OUTLINE_LEVEL`]. Every other pixel is left as it is, so the edit
/// inside the mask stays visible. Wrong-sized buffers paint nothing.
pub fn outline_overlay(rgb: &mut [u8], alpha: &[f32], width: usize, height: usize) {
    if alpha.len() != width * height || rgb.len() != width * height * 3 {
        return;
    }
    let on = |i: usize| alpha[i] >= OUTLINE_LEVEL;
    // Both sides of each crossing, one pixel each: the line is 2 across.
    let mut edge = vec![false; alpha.len()];
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            if x + 1 < width && on(i) != on(i + 1) {
                edge[i] = true;
                edge[i + 1] = true;
            }
            if y + 1 < height && on(i) != on(i + width) {
                edge[i] = true;
                edge[i + width] = true;
            }
        }
    }
    for (p, _) in rgb.chunks_exact_mut(3).zip(&edge).filter(|(_, e)| **e) {
        for c in 0..3 {
            p[c] = OVERLAY_SRGB[c] as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{DevelopSettings, render, tests::camera};
    use crate::raw::CameraImage;

    /// A whole-frame mask with `adjust`, or an edit with `tags`.
    fn edit(adjust: &[(&str, &str)], tags: &[(&str, &str)]) -> DevelopSettings {
        let text = |v: &str| Value::Text(v.into());
        let fields = |p: &[(&str, &str)]| -> BTreeMap<String, Value> {
            p.iter().map(|(k, v)| (k.to_string(), text(v))).collect()
        };
        let mut all = fields(tags);
        if !adjust.is_empty() {
            let mut c = fields(adjust);
            c.insert("What".into(), text("Correction"));
            let whole = fields(&[
                ("What", "Mask/Gradient"),
                ("MaskValue", "1"),
                ("ZeroX", "0.5"),
                ("ZeroY", "-0.2"),
                ("FullX", "0.5"),
                ("FullY", "-0.1"),
            ]);
            let masks = Value::Seq(vec![Value::Struct(whole)]);
            c.insert("CorrectionMasks".into(), masks);
            all.insert(MASK_TAG.into(), Value::Seq(vec![Value::Struct(c)]));
        }
        all.insert("Sharpness".into(), text("0"));
        all.insert("ColorNoiseReduction".into(), text("0"));
        let (s, missing) = DevelopSettings::from_settings(&all);
        assert!(missing.is_empty(), "{missing:?}");
        s
    }

    fn colours() -> CameraImage {
        camera(64, 48, |x, y| {
            let t = y as f32 / 47.0;
            let h = x as f32 / 64.0 * std::f32::consts::TAU;
            [0.0, 2.1, 4.2].map(|p| t * t * (0.6 + 0.35 * (h + p).sin()))
        })
    }

    fn most_apart(a: &Image, b: &Image) -> f32 {
        a.rgb
            .iter()
            .zip(&b.rgb)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }

    /// Six chart colours in linear ProPhoto, then Lightroom Classic 16's at a
    /// mask's Hue of 0.25 and -0.25 (`19d-local`, `19e-local`, 2026-12-12).
    #[test]
    fn a_masks_hue_turns_colours_as_lightrooms() {
        let chart: [[[f32; 3]; 3]; 6] = [
            [
                [0.1225, 0.0876, 0.0583],
                [0.1000, 0.1176, 0.0539],
                [0.1253, 0.0635, 0.0816],
            ],
            [
                [0.1035, 0.1376, 0.0633],
                [0.0785, 0.1474, 0.0846],
                [0.1308, 0.1068, 0.0624],
            ],
            [
                [0.4264, 0.2455, 0.0531],
                [0.2569, 0.4396, 0.0552],
                [0.4780, 0.1063, 0.1418],
            ],
            [
                [0.0908, 0.0500, 0.1330],
                [0.1201, 0.0485, 0.0969],
                [0.0650, 0.0724, 0.1414],
            ],
            [
                [0.1354, 0.2629, 0.0892],
                [0.0944, 0.2552, 0.1507],
                [0.2025, 0.2034, 0.0690],
            ],
            [
                [0.1246, 0.2113, 0.3338],
                [0.1767, 0.1252, 0.3627],
                [0.1152, 0.3153, 0.2300],
            ],
        ];
        let turn = HueTurn::new(&MaskStrengths::default());
        for [from, plus, minus] in chart {
            for (angle, lightroom) in [(45f32, plus), (-45.0, minus)] {
                let ours = turn.by(from, angle.to_radians());
                for (a, b) in ours.iter().zip(lightroom) {
                    let off = local::srgb_encode(*a) - local::srgb_encode(b);
                    assert!(
                        off.abs() < 0.025,
                        "{from:?} {angle}: {ours:?} {lightroom:?}"
                    );
                }
            }
        }
        // Greys stay, at any angle.
        let grey = turn.by([0.3; 3], 2.0);
        assert!(grey.iter().all(|v| (v - 0.3).abs() < 1e-5), "{grey:?}");
    }

    /// Lightroom's renders of the two are the same to the last level (eight
    /// steps of `19b-grade` against `1a-synthetic`, 2026-12-12).
    #[test]
    fn a_masks_colour_grading_is_the_global_one() {
        let img = colours();
        let mask = edit(
            &[
                ("LocalColorGradeShadowHue", "240"),
                ("LocalColorGradeShadowSat", "50"),
                ("LocalColorGradeMidtoneLum", "-30"),
                ("LocalColorGradeHighlightHue", "40"),
                ("LocalColorGradeHighlightSat", "50"),
                ("LocalColorGradeBlending", "80"),
                ("LocalColorGradeBalance", "25"),
            ],
            &[],
        );
        let global = edit(
            &[],
            &[
                ("SplitToningShadowHue", "240"),
                ("SplitToningShadowSaturation", "50"),
                ("ColorGradeMidtoneLum", "-30"),
                ("SplitToningHighlightHue", "40"),
                ("SplitToningHighlightSaturation", "50"),
                ("ColorGradeBlending", "80"),
                ("SplitToningBalance", "25"),
            ],
        );
        let (a, b) = (render(&img, &mask), render(&img, &global));
        assert!(most_apart(&a, &b) < 1e-5);
        assert!(most_apart(&a, &render(&img, &edit(&[], &[]))) > 0.02);
        // Only Blending or Balance is no grading at all.
        let none = edit(&[("LocalColorGradeBlending", "80")], &[]);
        assert!(none.masks.corrections[0].adjust.is_neutral());
    }

    #[test]
    fn a_masks_refine_saturation_is_the_global_one() {
        let img = colours();
        let curve = Value::Seq(
            ["0, 0", "64, 48", "192, 208", "255, 255"]
                .map(|p| Value::Text(p.into()))
                .to_vec(),
        );
        let mut mask = edit(&[("LocalCurveRefineSaturation", "20")], &[]);
        let mut c: BTreeMap<String, Value> = BTreeMap::new();
        c.insert("MainCurve".into(), curve.clone());
        c.insert("LocalCurveRefineSaturation".into(), Value::Number(20.0));
        mask.masks.corrections[0].curves = LocalCurves::read(&c).map(std::sync::Arc::new);
        let global = |refine: f64| {
            let tags = BTreeMap::from([
                ("ToneCurvePV2012".to_string(), curve.clone()),
                ("CurveRefineSaturation".to_string(), Value::Number(refine)),
                ("Sharpness".to_string(), Value::Number(0.0)),
                ("ColorNoiseReduction".to_string(), Value::Number(0.0)),
            ]);
            render(&img, &DevelopSettings::from_settings(&tags).0)
        };
        let ours = render(&img, &mask);
        assert!(most_apart(&ours, &global(20.0)) < 1e-5);
        assert!(most_apart(&ours, &global(100.0)) > 0.01);
    }

    /// Half and quarter of Lightroom's mask grain (see `grain_curve`), and the
    /// whole numbers it drops.
    #[test]
    fn a_masks_grain_grows_with_its_slider_as_lightrooms() {
        let img = camera(256, 256, |_, _| [0.18; 3]);
        let spread = |v: &str| {
            let out = render(&img, &edit(&[("LocalGrain", v)], &[]));
            let reds = out.rgb.iter().step_by(3);
            let e: Vec<f64> = reds.map(|v| local::srgb_encode(*v) as f64).collect();
            let mean = e.iter().sum::<f64>() / e.len() as f64;
            (e.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / e.len() as f64).sqrt()
        };
        let full = spread("1");
        assert!(full > 0.005, "{full}");
        for (v, lightroom) in [("0.25", 0.314), ("0.5", 0.586)] {
            let ours = spread(v) / full;
            assert!((ours - lightroom).abs() < 0.02, "{v}: {ours}");
        }
        assert!(spread("50") < 1e-6, "a whole number is no grain");
        // The photo's own Size and Roughness.
        let soft = edit(&[("LocalGrain", "1")], &[("GrainFrequency", "100")]);
        let plain = edit(&[("LocalGrain", "1")], &[]);
        assert!(most_apart(&render(&img, &soft), &render(&img, &plain)) > 0.01);
    }

    #[test]
    fn the_outline_runs_round_the_mask_and_nothing_else() {
        let (w, h) = (20, 20);
        let mut alpha = vec![0.0f32; w * h];
        for y in 5..15 {
            for x in 5..15 {
                alpha[y * w + x] = 1.0;
            }
        }
        let mut rgb = vec![100u8; w * h * 3];
        outline_overlay(&mut rgb, &alpha, w, h);
        let px = |x: usize, y: usize| rgb[(y * w + x) * 3..][..3].to_vec();
        let red = vec![230, 20, 30];
        assert_eq!(px(5, 10), red, "the border");
        assert_eq!(px(4, 10), red, "the outside of the border");
        assert_eq!(px(10, 10), vec![100; 3], "inside is untouched");
        assert_eq!(px(1, 1), vec![100; 3], "far outside is untouched");
        let mut other = vec![100u8; 10];
        outline_overlay(&mut other, &alpha, w, h);
        assert_eq!(other, vec![100u8; 10], "a mismatched length paints nothing");
    }
}
