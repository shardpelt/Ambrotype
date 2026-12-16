// SPDX-License-Identifier: GPL-3.0-or-later
//! Running a [`Plan`] on the GPU: one kernel per stage, in the CPU
//! pipeline's order, on one image buffer that stays on the GPU; a stage
//! with no kernel yet runs on the CPU in between.

use amb_engine::buffer::Image;
use amb_engine::plan::{Plan, Step};
use bytemuck::{Pod, Zeroable};

use crate::device::{Gpu, Kernel};

const COMMON: &str = include_str!("shaders/common.wgsl");

/// Marks an unused table in the shaders.
const NONE: u32 = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Size {
    width: u32,
    height: u32,
    pixels: u32,
    lut_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MatrixParams {
    m: [f32; 9],
    gain: f32,
    unclip: u32,
    clip: [f32; 3],
    gains: [f32; 3],
    reach: u32,
    tint: u32,
    tint_take: [f32; 3],
    tint_toe: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ToneParams {
    lum: [f32; 3],
    tone_lut: u32,
    curves: [u32; 5],
    refine: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct DehazeParams {
    w: u32,
    h: u32,
    factor: u32,
    sw: u32,
    sh: u32,
    omega: f32,
    min_transmission: f32,
    shadow_keep: f32,
    airlight: [f32; 3],
    inv_airlight: [f32; 3],
    fog: f32,
    comp: f32,
    inv_airlight_y: f32,
    lum: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct CnrParams {
    w: u32,
    h: u32,
    factor: u32,
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    mix: f32,
    detail: u32,
    garrote: u32,
    half: f32,
    lum: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VignetteParams {
    w: u32,
    h: u32,
    x0: u32,
    y0: u32,
    size: u32,
    color: u32,
    darken: u32,
    keep: f32,
    keep_from: f32,
    white: f32,
    chroma_limit: f32,
    lum: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GrainParams {
    w: u32,
    h: u32,
    margin: u32,
    fine_len: u32,
    coarse_len: u32,
    with_film: u32,
    seed_lo: u32,
    seed_hi: u32,
    band: f32,
    soft: f32,
    strength: f32,
    variance: f32,
    lum: [f32; 3],
    x0: i32,
    y0: i32,
}

/// Every stage's compiled kernels.
pub(crate) struct Kernels {
    pub(crate) local: crate::local::LocalKernels,
    pub(crate) laplacian: crate::laplacian::LaplacianKernels,
    pub(crate) noise: crate::denoise::NoiseKernels,
    pub(crate) tables: crate::tables::TableKernels,
    pub(crate) warp: crate::warp::WarpKernel,
    pub(crate) fringe: crate::fringe::FringeKernels,
    unclip_weights: Kernel,
    matrix: Kernel,
    tone_curve: Kernel,
    curves: Kernel,
    color: Kernel,
    vignette: Kernel,
    grain_white: Kernel,
    grain_horizontal: Kernel,
    grain_apply: Kernel,
    sanitise: Kernel,
    dehaze_downscale: Kernel,
    dehaze_apply: Kernel,
    cnr_downscale: Kernel,
    cnr_residual: Kernel,
    cnr_tiles: Kernel,
    cnr_apply: Kernel,
}

impl Kernels {
    pub(crate) fn new(gpu: &Gpu) -> Kernels {
        let module = |name: &str, src: &str| format!("{COMMON}\n// ---- {name}\n{src}");
        let matrix = module("matrix", include_str!("shaders/matrix.wgsl"));
        let tone = module("tone", include_str!("shaders/tone.wgsl"));
        let color = module("color", include_str!("shaders/color.wgsl"));
        let effects = module("effects", include_str!("shaders/effects.wgsl"));
        let grain = module("grain", include_str!("shaders/grain.wgsl"));
        // Bindings: image, white noise, fine and coarse rows, taps, weights, parameters.
        const GRAIN: &[bool] = &[false, false, false, false, true, true, true];
        let g = |entry: &str| Kernel::new(gpu, entry, &grain, entry, GRAIN);
        let dehaze = module("dehaze", include_str!("shaders/dehaze.wgsl"));
        // Bindings: image, small copy, coefficients A and B, parameters.
        const DEHAZE: &[bool] = &[false, false, true, true, true];
        let cnr = module("cnr", include_str!("shaders/cnr.wgsl"));
        // Bindings: image, small copy, coefficients, energy, levels, tiles, tau, parameters.
        const CNR: &[bool] = &[false, false, true, false, false, false, true, true];
        let c = |entry: &str| Kernel::new(gpu, entry, &cnr, entry, CNR);
        // Bindings: camera, image, weights, size, parameters, tables.
        const MATRIX: &[bool] = &[true, false, false, true, true, true];
        // Bindings: image, size, parameters, tables.
        const IMAGE: &[bool] = &[false, true, true, true];
        Kernels {
            local: crate::local::LocalKernels::new(gpu, COMMON),
            laplacian: crate::laplacian::LaplacianKernels::new(gpu, COMMON),
            noise: crate::denoise::NoiseKernels::new(gpu, COMMON),
            tables: crate::tables::TableKernels::new(gpu, COMMON),
            warp: crate::warp::WarpKernel::new(gpu, COMMON),
            fringe: crate::fringe::FringeKernels::new(gpu, COMMON),
            unclip_weights: Kernel::new(gpu, "unclip_weights", &matrix, "unclip_weights", MATRIX),
            matrix: Kernel::new(gpu, "matrix", &matrix, "matrix", MATRIX),
            tone_curve: Kernel::new(gpu, "tone_curve", &tone, "tone_curve", IMAGE),
            curves: Kernel::new(gpu, "curves", &tone, "curves", IMAGE),
            color: Kernel::new(gpu, "color", &color, "color", IMAGE),
            // Bindings: image, columns, rows, parameters, light.
            vignette: Kernel::new(
                gpu,
                "vignette",
                &effects,
                "vignette",
                &[false, true, true, true, true],
            ),
            grain_white: g("grain_white"),
            grain_horizontal: g("grain_horizontal"),
            grain_apply: g("grain_apply"),
            sanitise: Kernel::new(gpu, "sanitise", &dehaze, "sanitise", DEHAZE),
            dehaze_downscale: Kernel::new(gpu, "downscale", &dehaze, "downscale", DEHAZE),
            dehaze_apply: Kernel::new(gpu, "dehaze_apply", &dehaze, "dehaze_apply", DEHAZE),
            cnr_downscale: c("cnr_downscale"),
            cnr_residual: c("cnr_residual"),
            cnr_tiles: c("cnr_tiles"),
            cnr_apply: c("cnr_apply"),
        }
    }
}

fn flat(m: &[[f32; 3]; 3]) -> [f32; 9] {
    std::array::from_fn(|i| m[i / 3][i % 3])
}

impl Gpu {
    /// Develop `plan`: its GPU steps here, its CPU steps (stages with no GPU
    /// version yet) on the CPU in between, in order.
    pub fn render(&self, plan: &Plan) -> Image {
        let k = self.kernels();
        let pixels = plan.width * plan.height;
        let size = self.storage(&Size {
            width: plan.width as u32,
            height: plan.height as u32,
            pixels: pixels as u32,
            lut_size: plan.lut_size as u32,
        });
        let img = self.buffer(pixels * 3);
        let n = pixels;
        let mut enc = self.device.create_command_encoder(&Default::default());
        for step in &plan.steps {
            match step {
                Step::Matrix {
                    m,
                    gain,
                    unclip,
                    shadow_tint,
                } => {
                    // Stage 0's resample first, when the plan leaves it here.
                    let camera = match &plan.warp {
                        Some(w) => self.warp(&mut enc, w),
                        None => self.upload(&plan.camera_rgb),
                    };
                    let weights = self.buffer(if unclip.is_some() { pixels * 3 } else { 1 });
                    let (tint, tint_take, tint_toe) = match shadow_tint {
                        Some((take, toe)) => (1, *take, *toe),
                        None => (0, [0.0; 3], 1.0),
                    };
                    let params = self.storage(&MatrixParams {
                        m: flat(m),
                        gain: *gain,
                        unclip: unclip.map_or(0, |u| if u.full_only { 2 } else { 1 }),
                        clip: unclip.map_or([0.0; 3], |u| u.clip),
                        gains: unclip.map_or([1.0; 3], |u| u.gains),
                        reach: unclip.map_or(0, |u| u.reach as u32),
                        tint,
                        tint_take,
                        tint_toe,
                    });
                    let luts = self.upload(&[0.0]);
                    let bindings = [&camera, &img, &weights, &size, &params, &luts];
                    if unclip.is_some() {
                        k.unclip_weights.dispatch(self, &mut enc, &bindings, n);
                    }
                    k.matrix.dispatch(self, &mut enc, &bindings, n);
                }
                // Only the linear look comes as this step (nothing to do):
                // the default one is a tone curve, `ProfileCurve`.
                Step::BaseLook(_) => {}
                Step::HighlightsShadows(p) => {
                    crate::local::Planes::new(self, &mut enc).highlights_shadows(
                        &img,
                        plan.width,
                        plan.height,
                        p,
                    );
                }
                Step::Local(p) => {
                    let size = (plan.width, plan.height);
                    crate::laplacian::local_contrast(self, &mut enc, &img, size, p);
                }
                Step::Sharpen(p) => {
                    crate::local::Planes::new(self, &mut enc).sharpen(
                        &img,
                        plan.width,
                        plan.height,
                        p,
                    );
                }
                Step::Dehaze {
                    amount,
                    k: dk,
                    factor,
                } => {
                    // Zero non-finite values and downscale here, measure the
                    // haze on the small copy on the CPU, apply it here.
                    let (w, h, f) = (plan.width, plan.height, *factor);
                    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
                    let mut p = DehazeParams {
                        w: w as u32,
                        h: h as u32,
                        factor: f as u32,
                        sw: sw as u32,
                        sh: sh as u32,
                        lum: amb_engine::buffer::luminance_weights(),
                        ..Default::default()
                    };
                    let params = self.storage(&p);
                    let small = self.buffer(sw * sh * 3);
                    let (u1, u2) = (self.buffer(1), self.buffer(1));
                    let bindings = [&img, &small, &u1, &u2, &params];
                    k.sanitise.dispatch(self, &mut enc, &bindings, pixels * 3);
                    k.dehaze_downscale
                        .dispatch(self, &mut enc, &bindings, sw * sh);
                    let done = std::mem::replace(
                        &mut enc,
                        self.device.create_command_encoder(&Default::default()),
                    );
                    self.queue.submit([done.finish()]);
                    let copy = self.download(&small, sw * sh * 3);
                    let est = amb_engine::dehaze::Estimate::from_small(copy, sw, sh, f, dk);
                    let a = amb_engine::dehaze::apply_numbers(*amount, &est, dk);
                    p.omega = a.omega;
                    p.min_transmission = a.min_transmission;
                    p.shadow_keep = a.shadow_keep;
                    p.airlight = a.airlight;
                    p.inv_airlight = a.inv_airlight;
                    p.fog = a.fog;
                    p.comp = a.comp;
                    p.inv_airlight_y = a.inv_airlight_y;
                    let params = self.storage(&p);
                    let (ca, cb) = (self.upload(&a.coef_a), self.upload(&a.coef_b));
                    k.dehaze_apply
                        .dispatch(self, &mut enc, &[&img, &small, &ca, &cb, &params], n);
                }
                Step::LuminanceNr(lp) => {
                    self.luminance_nr(&mut enc, &img, plan.width, plan.height, lp);
                }
                Step::ColorNr(cp) => {
                    self.color_nr(&mut enc, &img, plan.width, plan.height, cp);
                }
                Step::Vignette(v) => {
                    use amb_engine::effects::{LIGHTEN_CHROMA_LIMIT, VignetteStyle};
                    let op = &v.op;
                    let params = self.storage(&VignetteParams {
                        w: plan.width as u32,
                        h: plan.height as u32,
                        x0: plan.origin.0 as u32,
                        y0: plan.origin.1 as u32,
                        size: v.light.len() as u32,
                        color: (op.style == VignetteStyle::ColorPriority) as u32,
                        darken: op.darken as u32,
                        keep: op.keep,
                        keep_from: op.keep_from,
                        white: op.white,
                        chroma_limit: LIGHTEN_CHROMA_LIMIT,
                        lum: op.lum,
                    });
                    let (col, row) = (self.upload(&v.mask.col), self.upload(&v.mask.row));
                    let light = self.upload(&v.light);
                    let buffers = [&img, &col, &row, &params, &light];
                    k.vignette.dispatch(self, &mut enc, &buffers, n);
                }
                Step::Grain(gp) => {
                    let (f, op) = (&gp.field, &gp.op);
                    let with_band = f.band != 0.0;
                    let m = f.margin;
                    let (w, h) = (plan.width, plan.height);
                    let params = self.storage(&GrainParams {
                        w: w as u32,
                        h: h as u32,
                        margin: m as u32,
                        fine_len: f.fine.len() as u32,
                        coarse_len: f.coarse.len() as u32,
                        with_film: op.film.is_some() as u32,
                        seed_lo: f.seed_key as u32,
                        seed_hi: (f.seed_key >> 32) as u32,
                        band: f.band,
                        soft: f.soft,
                        strength: op.strength,
                        variance: op.variance,
                        lum: op.lum,
                        x0: plan.origin.0 as i32,
                        y0: plan.origin.1 as i32,
                    });
                    let taps = self.upload(&[f.fine.as_slice(), &f.coarse].concat());
                    let weight = self.upload(op.film.as_deref().unwrap_or(&[0.0]));
                    let rows = w * (h + 2 * m);
                    let white = self.buffer(2 * (w + 2 * m) * (h + 2 * m));
                    let fine = self.buffer(rows);
                    let coarse = self.buffer(if with_band { rows } else { 1 });
                    let b = [&img, &white, &fine, &coarse, &taps, &weight, &params];
                    k.grain_white
                        .dispatch(self, &mut enc, &b, (w + 2 * m) * (h + 2 * m));
                    k.grain_horizontal.dispatch(self, &mut enc, &b, rows);
                    k.grain_apply.dispatch(self, &mut enc, &b, n);
                }
                Step::ToneCurve { lut, lum_weights } => {
                    let params = self.storage(&ToneParams {
                        lum: *lum_weights,
                        tone_lut: 0,
                        curves: [NONE; 5],
                        refine: 1.0,
                    });
                    let luts = self.upload(lut);
                    k.tone_curve
                        .dispatch(self, &mut enc, &[&img, &size, &params, &luts], n);
                }
                Step::PointColor(p) => self.point_color_step(&mut enc, &img, &size, n, p),
                Step::Color(cp) => {
                    // A lone 0 stands for an empty list, as a buffer can't be.
                    let list = |v: &[f32]| self.upload(if v.is_empty() { &[0.0] } else { v });
                    let (mixer, luts) = (list(&cp.mixer), list(&cp.grading));
                    k.color
                        .dispatch(self, &mut enc, &[&img, &size, &mixer, &luts], n);
                }
                Step::Curves(c) => {
                    // All the tables in one buffer, with their offsets.
                    let mut luts: Vec<f32> = Vec::new();
                    let mut place = |t: &Option<Vec<f32>>| match t {
                        Some(t) => {
                            let at = luts.len() as u32;
                            luts.extend_from_slice(t);
                            at
                        }
                        None => NONE,
                    };
                    let curves = [
                        place(&c.parametric),
                        place(&c.rgb),
                        place(&c.channels[0]),
                        place(&c.channels[1]),
                        place(&c.channels[2]),
                    ];
                    let params = self.storage(&ToneParams {
                        lum: [0.0; 3],
                        tone_lut: NONE,
                        curves,
                        refine: c.refine,
                    });
                    let luts = self.upload(&luts);
                    k.curves
                        .dispatch(self, &mut enc, &[&img, &size, &params, &luts], n);
                }
                Step::Rolloff { amount } => self.rolloff_step(&mut enc, &img, &size, n, *amount),
                Step::Lut(p) => self.lut_step(&mut enc, &img, &size, n, p),
                Step::ProfileTables(p) => self.profile_tables_step(&mut enc, &img, &size, n, p),
                Step::Defringe(p) => {
                    self.defringe_step(&mut enc, &img, (plan.width, plan.height), p)
                }
                Step::ProfileCurve(c) => self.profile_curve_step(&mut enc, &img, &size, n, c),
                Step::BlankFill(b) => self.blank_fill_step(&mut enc, &img, &size, n, b),
                Step::Cpu { run, .. } => {
                    // Finish what's queued, bring the image back, run the
                    // engine's stage on it and send it up again.
                    let done = std::mem::replace(
                        &mut enc,
                        self.device.create_command_encoder(&Default::default()),
                    );
                    self.queue.submit([done.finish()]);
                    let mut image = Image {
                        width: plan.width,
                        height: plan.height,
                        rgb: self.download(&img, pixels * 3),
                    };
                    run(&mut image);
                    self.queue
                        .write_buffer(&img, 0, bytemuck::cast_slice(&image.rgb));
                }
            }
        }
        self.queue.submit([enc.finish()]);
        Image {
            width: plan.width,
            height: plan.height,
            rgb: self.download(&img, pixels * 3),
        }
    }
}

impl Gpu {
    /// Finish what `enc` holds and start a new encoder.
    pub(crate) fn flush(&self, enc: &mut wgpu::CommandEncoder) {
        let done = std::mem::replace(enc, self.device.create_command_encoder(&Default::default()));
        self.queue.submit([done.finish()]);
    }

    /// Colour noise reduction: downscale here, the guided filter's
    /// coefficients on the CPU, the residual and its tile sums here, the
    /// noise measured on the CPU, the garrote here.
    fn color_nr(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        w: usize,
        h: usize,
        plan: &amb_engine::detail::ColorNrPlan,
    ) {
        use amb_engine::detail::{TileSums, color_nr_low, color_nr_tau};
        let k = self.kernels();
        let f = plan.factor;
        let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
        let (tw, th) = (w.div_ceil(16), h.div_ceil(16));
        // The garrote's exponent, as `Garrote::new` reads it.
        let power = if plan.garrote_power.is_finite() {
            plan.garrote_power
        } else {
            amb_engine::detail::DEFAULT_STRENGTHS.color_garrote_power
        }
        .clamp(0.1, 64.0);
        let mut p = CnrParams {
            w: w as u32,
            h: h as u32,
            factor: f as u32,
            sw: sw as u32,
            sh: sh as u32,
            tw: tw as u32,
            th: th as u32,
            mix: plan.mix,
            detail: plan.detail_factor.is_some() as u32,
            garrote: if power == 2.0 {
                2
            } else if power == 4.0 {
                4
            } else {
                0
            },
            half: (power / 2.0) as f32,
            lum: amb_engine::buffer::luminance_weights(),
        };
        let small = self.buffer(sw * sh * 3);
        let (energy, lc, tiles) = if plan.detail_factor.is_some() {
            (
                self.buffer(w * h),
                self.buffer(w * h * 5),
                self.buffer(tw * th * 14),
            )
        } else {
            (self.buffer(1), self.buffer(1), self.buffer(1))
        };
        let params = self.storage(&p);
        let (coefs0, tau0) = (self.buffer(1), self.buffer(2));
        k.cnr_downscale.dispatch(
            self,
            enc,
            &[img, &small, &coefs0, &energy, &lc, &tiles, &tau0, &params],
            sw * sh,
        );
        self.flush(enc);
        let low = color_nr_low(&self.download(&small, sw * sh * 3), sw, sh, plan);
        // Six grids: a for R, G, B, then b for R, G, B.
        let packed: Vec<f32> = (0..3)
            .flat_map(|c| low.coefs[c].0.iter().copied())
            .chain((0..3).flat_map(|c| low.coefs[c].1.iter().copied()))
            .collect();
        let coefs = self.upload(&packed);
        let tau = if plan.detail_factor.is_some() {
            let b = [img, &small, &coefs, &energy, &lc, &tiles, &tau0, &params];
            k.cnr_residual.dispatch(self, enc, &b, w * h);
            k.cnr_tiles.dispatch(self, enc, &b, tw * th);
            self.flush(enc);
            let sums = self.download(&tiles, tw * th * 14);
            let at = |t: &[f32]| TileSums {
                power: [t[0], t[1], t[2]],
                lum: t[3],
                lo: t[4],
                hi: t[5],
                n: t[6] as u32,
            };
            let energy_tiles: Vec<TileSums> = sums.chunks_exact(14).map(|t| at(&t[..7])).collect();
            let fine: Vec<TileSums> = sums.chunks_exact(14).map(|t| at(&t[7..])).collect();
            match color_nr_tau(&low, &energy_tiles, &fine, plan) {
                Some(t) => self.upload(&t),
                None => {
                    // No threshold: no residual is kept.
                    p.detail = 0;
                    self.buffer(2)
                }
            }
        } else {
            self.buffer(2)
        };
        let params = self.storage(&p);
        k.cnr_apply.dispatch(
            self,
            enc,
            &[img, &small, &coefs, &energy, &lc, &tiles, &tau, &params],
            w * h,
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use amb_engine::pipeline::{self, DevelopSettings};
    use amb_engine::raw::CameraImage;
    use amb_presets::Value;

    use crate::device::tests::gpu;

    /// A synthetic raw: gradients, hard edges, fine texture, saturated
    /// colours and a clipped patch, with a camera-like matrix and white.
    pub(crate) fn photo(w: usize, h: usize) -> CameraImage {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let fine = ((x * 7 + y * 13) % 17) as f32 / 17.0 * 0.05;
                let mut p = [
                    0.02 + 0.6 * u * u + fine,
                    0.03 + 0.5 * v + 0.2 * (u * 9.0).sin().abs(),
                    0.05 + 0.4 * (1.0 - u) * v + fine,
                ];
                if (x / 8 + y / 8) % 3 == 0 {
                    p = [p[2] * 1.5, p[0] * 0.5, p[1]];
                }
                if u > 0.75 && v < 0.3 {
                    // Clipped in green and blue, not red.
                    p = [0.85, 1.0, 1.0];
                }
                rgb.extend_from_slice(&p);
            }
        }
        CameraImage {
            width: w,
            height: h,
            rgb,
            // A D750-like camera matrix (XYZ to camera) and daylight white.
            xyz_to_cam: [
                [0.7186, -0.2108, -0.0606],
                [-0.4386, 1.2001, 0.2584],
                [-0.0577, 0.1271, 0.6585],
            ],
            matrices: Vec::new(),
            highlights_rebuilt: false,
            embedded_curve: None,
            shrunk: 1.0,
            as_shot_neutral: [0.45, 1.0, 0.62],
            clip: [1.0, 1.0, 1.0],
            rendered: false,
            make: "Test".into(),
            model: "Synthetic".into(),
            shot: Default::default(),
            metadata: Default::default(),
        }
    }

    pub(crate) fn settings(tags: &[(&str, Value)]) -> DevelopSettings {
        let mut map: BTreeMap<String, Value> = BTreeMap::new();
        for (k, v) in tags {
            map.insert(k.to_string(), v.clone());
        }
        DevelopSettings::from_settings(&map).0
    }

    /// Largest and mean absolute difference.
    pub(crate) fn compare(a: &[f32], b: &[f32]) -> (f32, f32) {
        assert_eq!(a.len(), b.len());
        let mut max = 0.0f32;
        let mut sum = 0.0f64;
        for (x, y) in a.iter().zip(b) {
            let d = (x - y).abs();
            max = max.max(d);
            sum += d as f64;
        }
        (max, (sum / a.len() as f64) as f32)
    }

    /// The per-pixel stages: noise reduction and sharpening (which raws get
    /// by default) off.
    fn same_as_cpu(name: &str, tags: &[(&'static str, Value)]) {
        check(name, &pixel_stages(tags));
    }

    /// The GPU render of `tags` against the CPU's.
    pub(crate) fn check(name: &str, tags: &[(&str, Value)]) {
        check_at(name, tags, (160, 120));
    }

    fn check_at(name: &str, tags: &[(&str, Value)], (w, h): (usize, usize)) {
        let Some(gpu) = gpu() else { return };
        let img = photo(w, h);
        let s = settings(tags);
        let plan = amb_engine::plan::plan(&img, &s).unwrap();
        let ours = gpu.render(&plan);
        let cpu = pipeline::render(&img, &s);
        assert_eq!((ours.width, ours.height), (cpu.width, cpu.height));
        let (max, mean) = compare(&ours.rgb, &cpu.rgb);
        eprintln!("{name}: max {max:.2e}, mean {mean:.2e}");
        assert!(max < 2e-3 && mean < 1e-4, "{name}: max {max}, mean {mean}");
    }

    /// The per-pixel stages alone (no detail stages, which raws get by default).
    pub(crate) fn pixel_stages(tags: &[(&'static str, Value)]) -> Vec<(&'static str, Value)> {
        let mut t = vec![
            ("Sharpness", Value::Number(0.0)),
            ("ColorNoiseReduction", Value::Number(0.0)),
        ];
        t.extend_from_slice(tags);
        t
    }

    pub(crate) fn n(v: f64) -> Value {
        Value::Number(v)
    }

    fn points(xy: &[f64]) -> Value {
        Value::Seq(xy.iter().map(|v| Value::Number(*v)).collect())
    }

    #[test]
    fn matrix_and_highlight_recovery() {
        same_as_cpu("as shot", &[]);
        same_as_cpu("exposure", &[("Exposure2012", n(1.3))]);
        same_as_cpu(
            "custom white, shadow tint",
            &[
                ("WhiteBalance", Value::Text("Custom".into())),
                ("Temperature", n(4300.0)),
                ("Tint", n(12.0)),
                ("ShadowTint", n(-40.0)),
                ("RedHue", n(20.0)),
                ("BlueSaturation", n(-30.0)),
            ],
        );
    }

    #[test]
    fn tone_colour_and_curves() {
        same_as_cpu(
            "tone",
            &[
                ("Contrast2012", n(40.0)),
                ("Whites2012", n(-20.0)),
                ("Blacks2012", n(15.0)),
            ],
        );
        same_as_cpu(
            "colour",
            &[
                ("Vibrance", n(45.0)),
                ("Saturation", n(-15.0)),
                ("HueAdjustmentGreen", n(30.0)),
                ("SaturationAdjustmentBlue", n(25.0)),
                ("LuminanceAdjustmentOrange", n(-20.0)),
                ("SplitToningShadowHue", n(200.0)),
                ("SplitToningShadowSaturation", n(40.0)),
                ("SplitToningHighlightHue", n(40.0)),
                ("SplitToningHighlightSaturation", n(30.0)),
                ("ColorGradeMidtoneLum", n(-10.0)),
                ("ColorGradeBlending", n(70.0)),
            ],
        );
        same_as_cpu(
            "black and white",
            &[
                ("ConvertToGrayscale", Value::Bool(true)),
                ("GrayMixerBlue", n(-40.0)),
                ("GrayMixerYellow", n(30.0)),
            ],
        );
        same_as_cpu(
            "curves",
            &[
                ("ParametricShadows", n(20.0)),
                ("ParametricHighlights", n(-15.0)),
                (
                    "ToneCurvePV2012",
                    points(&[0.0, 0.0, 64.0, 50.0, 192.0, 210.0, 255.0, 255.0]),
                ),
                ("ToneCurvePV2012Blue", points(&[0.0, 20.0, 255.0, 240.0])),
            ],
        );
        same_as_cpu(
            "a point curve that keeps the colour",
            &[
                (
                    "ToneCurvePV2012",
                    points(&[0.0, 0.0, 64.0, 50.0, 192.0, 210.0, 255.0, 255.0]),
                ),
                ("CurveRefineSaturation", n(20.0)),
            ],
        );
    }

    #[test]
    fn a_full_edit_with_cpu_steps_in_between() {
        // Defaults (sharpening, colour noise reduction) and every local stage.
        check(
            "full edit",
            &[
                ("Exposure2012", n(0.4)),
                ("Dehaze", n(25.0)),
                ("Highlights2012", n(-50.0)),
                ("Shadows2012", n(40.0)),
                ("Contrast2012", n(20.0)),
                ("Clarity2012", n(30.0)),
                ("Texture", n(20.0)),
                ("Vibrance", n(20.0)),
                ("LuminanceSmoothing", n(30.0)),
                ("PostCropVignetteAmount", n(-30.0)),
                ("GrainAmount", n(20.0)),
            ],
        );
    }

    #[test]
    fn film_negative_printed_on_paper() {
        let on = Value::Bool(true);
        same_as_cpu("film negative", &[("amb:NegativeConvert", on.clone())]);
        same_as_cpu(
            "film negative on paper",
            &[
                ("amb:NegativeConvert", on.clone()),
                ("amb:PaperCurve", on.clone()),
                ("amb:PaperGrade", n(3.5)),
            ],
        );
    }

    #[test]
    fn highlights_shadows_texture_and_clarity() {
        same_as_cpu(
            "highlights and shadows",
            &[("Highlights2012", n(-70.0)), ("Shadows2012", n(60.0))],
        );
        same_as_cpu("shadows only", &[("Shadows2012", n(-40.0))]);
        same_as_cpu("clarity", &[("Clarity2012", n(55.0))]);
        same_as_cpu("negative clarity", &[("Clarity2012", n(-60.0))]);
        same_as_cpu(
            "texture and clarity",
            &[("Texture", n(45.0)), ("Clarity2012", n(30.0))],
        );
        same_as_cpu(
            "smoothing texture",
            &[("Texture", n(-50.0)), ("Clarity2012", n(25.0))],
        );
    }

    /// Large enough that Clarity's coarsest levels come from the grid.
    #[test]
    fn clarity_takes_its_coarse_half_from_the_grid() {
        for (name, clarity) in [("clarity, large", 100.0), ("softer, large", -100.0)] {
            let tags = [("Clarity2012", n(clarity)), ("Texture", n(-clarity))];
            check_at(name, &tags, (1300, 900));
        }
    }

    #[test]
    fn gaussian_blurs_match() {
        let Some(gpu) = gpu() else { return };
        let (w, h) = (97, 61);
        let plane: Vec<f32> = (0..w * h)
            .map(|i| ((i * 37 % 101) as f32 / 101.0) + if i % w < 40 { 0.3 } else { 0.0 })
            .collect();
        for sigma in [0.2f32, 1.4, 2.9, 5.0, 11.0] {
            let cpu = amb_engine::filters::gaussian_blur(&plane, w, h, sigma);
            let src = gpu.upload(&plane);
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            let out = crate::local::Planes::new(&gpu, &mut enc).gaussian(
                &src,
                w,
                h,
                &amb_engine::filters::gaussian_plan(sigma),
            );
            gpu.queue.submit([enc.finish()]);
            let ours = gpu.download(out.as_ref().unwrap_or(&src), w * h);
            let (max, _) = compare(&ours, &cpu);
            assert!(max < 1e-5, "sigma {sigma}: {max}");
        }
    }

    #[test]
    fn subsampled_guided_filters() {
        // Large enough that the guided filters work on 2× subsampled copies
        // (as previews do), with partial blocks at the odd edges.
        let (w, h) = (1203, 803);
        let tone = amb_engine::local_tone::plan(
            &amb_engine::tone::ToneControls {
                shadows: 50.0,
                ..Default::default()
            },
            &amb_engine::tone::DEFAULT_STRENGTHS,
            amb_engine::local::reference_scale(w, h),
            w,
            h,
        )
        .unwrap();
        assert!(tone.guided.s > 1, "{:?}", tone.guided);
        check_at(
            "subsampled",
            &pixel_stages(&[
                ("Highlights2012", n(-60.0)),
                ("Shadows2012", n(50.0)),
                ("Clarity2012", n(40.0)),
                ("Texture", n(30.0)),
            ]),
            (w, h),
        );
    }

    #[test]
    fn sharpening() {
        let only = |tags: &[(&'static str, Value)]| {
            let mut t = vec![("ColorNoiseReduction", n(0.0))];
            t.extend_from_slice(tags);
            t
        };
        check("default sharpening", &only(&[]));
        check(
            "sharpening, radius and detail",
            &only(&[
                ("Sharpness", n(90.0)),
                ("SharpenRadius", n(1.7)),
                ("SharpenDetail", n(70.0)),
            ]),
        );
        check(
            "sharpening with masking",
            &only(&[("Sharpness", n(70.0)), ("SharpenEdgeMasking", n(45.0))]),
        );
    }

    #[test]
    fn spot_removal_runs_between_the_gpu_stages() {
        use amb_presets::retouch::{SpotKind, new_area};
        let spots = Value::Seq(vec![
            Value::Struct(new_area(
                SpotKind::Heal,
                (0.3, 0.4),
                0.05,
                Some((0.6, 0.5)),
                false,
                0.5,
                1.0,
            )),
            Value::Struct(new_area(
                SpotKind::Clone,
                (0.7, 0.3),
                0.04,
                Some((0.2, 0.7)),
                false,
                0.3,
                0.8,
            )),
        ]);
        let tags = pixel_stages(&[("Contrast2012", n(15.0)), ("RetouchAreas", spots)]);
        check("spots", &tags);
    }

    #[test]
    fn red_eyes_run_between_the_gpu_stages() {
        use amb_presets::red_eye::{DEFAULT_CATCHLIGHT, Eye, RED_EYE_TAG, new_eye};
        let eye = |centre, pet| {
            Value::Text(new_eye(&Eye {
                centre,
                size: (0.05, 0.067),
                pet,
                pupil_size: 0.5,
                darken: 0.5,
                catchlight: pet,
                catchlight_at: DEFAULT_CATCHLIGHT,
            }))
        };
        let eyes = Value::Seq(vec![eye((0.3, 0.4), false), eye((0.7, 0.3), true)]);
        let tags = pixel_stages(&[("Contrast2012", n(15.0)), (RED_EYE_TAG, eyes)]);
        check("red eyes", &tags);
    }

    #[test]
    fn a_camera_profile_matches_the_cpu() {
        use amb_engine::pipeline::BaseLook;
        use amb_engine::profile::{Dcp, HsvTable, ToneCurve};
        let Some(gpu) = gpu() else { return };
        let img = photo(160, 120);
        // Hues turn a little and saturate, values darken towards the top.
        let table = |vals: usize, shift: f32| HsvTable {
            hues: 6,
            sats: 2,
            vals,
            data: (0..vals * 12)
                .map(|i| {
                    [
                        shift,
                        1.0 + 0.05 * (i % 2) as f32,
                        1.0 - 0.1 * (i / 12) as f32,
                    ]
                })
                .collect(),
            srgb_values: vals > 1,
        };
        let dcp = Dcp {
            name: "Test Standard".into(),
            camera: "Test Synthetic".into(),
            illuminants: vec![(6504.0, img.xyz_to_cam.map(|r| r.map(f64::from)), None)],
            hue_sat_maps: vec![(6504.0, table(1, 4.0))],
            look_table: Some(table(2, -6.0)),
            tone_curve: ToneCurve::from_points(&[0.0, 0.0, 0.18, 0.45, 1.0, 1.0]),
            exposure_offset: 0.2,
            copyright: None,
        };
        for (name, ev, look) in [
            ("profile", 0.5, BaseLook::Default),
            ("profile, darker, linear", -0.7, BaseLook::Linear),
        ] {
            let mut s = settings(&pixel_stages(&[
                ("Contrast2012", n(10.0)),
                ("ShadowTint", n(15.0)),
            ]));
            s.camera_profile = Some(std::sync::Arc::new(dcp.clone()));
            s.base_look = look;
            s.exposure_ev = ev;
            let plan = amb_engine::plan::plan(&img, &s).unwrap();
            let ours = gpu.render(&plan);
            let cpu = pipeline::render(&img, &s);
            let (max, mean) = compare(&ours.rgb, &cpu.rgb);
            eprintln!("{name}: max {max:.2e}, mean {mean:.2e}");
            assert!(max < 2e-3 && mean < 1e-4, "{name}: max {max}, mean {mean}");
            s.camera_profile = None;
            let without = pipeline::render(&img, &s);
            assert!(compare(&cpu.rgb, &without.rgb).1 > 1e-3, "{name}");
        }
    }

    #[test]
    fn lens_edges_are_filled_after_the_gpu_stages() {
        // Manual distortion without Constrain Crop leaves blank edges.
        let tags = pixel_stages(&[
            ("Contrast2012", n(15.0)),
            ("LensManualDistortionAmount", n(60.0)),
        ]);
        let plan = amb_engine::plan::plan(&photo(160, 120), &settings(&tags)).unwrap();
        assert!(plan.steps.iter().any(|s| format!("{s:?}") == "lens edges"));
        let Some(gpu) = gpu() else { return };
        let img = photo(160, 120);
        let ours = gpu.render(&plan);
        let cpu = pipeline::render(&img, &settings(&tags));
        let (max, mean) = compare(&ours.rgb, &cpu.rgb);
        eprintln!("lens edges: max {max:.2e}, mean {mean:.2e}");
        // As in the crop and transform test: the warp is within 5e-4, and
        // highlight recovery at the clipped patch's hard edges, then the
        // base curve's steep midtones, magnify that; Lightroom's Manual
        // Distortion (2026-12-11) stretches those edges more.
        assert!(max < 2e-2 && mean < 1e-4, "max {max}, mean {mean}");
    }

    #[test]
    fn crop_straighten_and_transform_warp_on_the_gpu() {
        let b = Value::Bool;
        let tags = pixel_stages(&[
            ("LensManualDistortionAmount", n(-30.0)),
            ("AutoLateralCA", b(true)),
            ("PerspectiveVertical", n(25.0)),
            ("PerspectiveRotate", n(3.0)),
            ("HasCrop", b(true)),
            ("CropLeft", n(0.1)),
            ("CropTop", n(0.05)),
            ("CropAngle", n(4.0)),
        ]);
        let plan = amb_engine::plan::plan(&photo(160, 120), &settings(&tags)).unwrap();
        assert!(plan.warp.is_some() && plan.camera_rgb.is_empty());
        // A film negative measures the resampled photo: the CPU resamples.
        let mut negative = tags.clone();
        negative.push(("amb:NegativeConvert", b(true)));
        let p = amb_engine::plan::plan(&photo(160, 120), &settings(&negative)).unwrap();
        assert!(p.warp.is_none() && !p.camera_rgb.is_empty());
        let Some(gpu) = gpu() else { return };
        let ours = gpu.render(&plan);
        let cpu = pipeline::render(&photo(160, 120), &settings(&tags));
        let (max, mean) = compare(&ours.rgb, &cpu.rgb);
        eprintln!("crop and transform: max {max:.2e}, mean {mean:.2e}");
        // The warp itself is within 5e-4 (`warp`'s tests); highlight
        // recovery at the clipped patch's hard edges magnifies that here,
        // more since Lightroom's stronger Manual Distortion (2026-12-11).
        assert!(max < 2e-2 && mean < 1e-4, "max {max}, mean {mean}");
    }

    #[test]
    fn grading_blending_below_its_range_is_a_step_like_the_cpu() {
        // A negative width: the CPU's smoothstep is a hard step there.
        same_as_cpu(
            "blending -50",
            &[
                ("SplitToningShadowHue", n(200.0)),
                ("SplitToningShadowSaturation", n(40.0)),
                ("SplitToningHighlightHue", n(40.0)),
                ("SplitToningHighlightSaturation", n(30.0)),
                ("ColorGradeBlending", n(-50.0)),
            ],
        );
    }

    #[test]
    fn defringe_runs_between_the_gpu_stages() {
        let tags = pixel_stages(&[
            ("Contrast2012", n(15.0)),
            ("DefringePurpleAmount", n(20.0)),
            ("DefringeGreenAmount", n(20.0)),
        ]);
        check("defringe", &tags);
        let img = photo(160, 120);
        let with = pipeline::render(&img, &settings(&tags));
        let without = pipeline::render(&img, &settings(&tags[..3]));
        assert!(compare(&with.rgb, &without.rgb).0 > 1e-3);
    }

    #[test]
    fn masks_run_between_the_gpu_stages() {
        let t = |v: &str| Value::Text(v.into());
        let st = |p: Vec<(&str, Value)>| {
            Value::Struct(p.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        };
        let gradient = st(vec![
            ("What", t("Mask/Gradient")),
            ("MaskBlendMode", t("0")),
            ("MaskValue", t("1")),
            ("ZeroX", t("0.5")),
            ("ZeroY", t("0.8")),
            ("FullX", t("0.5")),
            ("FullY", t("0.2")),
        ]);
        let correction = |adjust: &[(&str, &str)]| {
            let mut p = vec![
                ("What", t("Correction")),
                ("CorrectionAmount", t("1")),
                ("CorrectionMasks", Value::Seq(vec![gradient.clone()])),
            ];
            p.extend(adjust.iter().map(|(k, v)| (*k, t(v))));
            st(p)
        };
        let masks = |adjust: &[(&str, &str)]| {
            (
                "MaskGroupBasedCorrections",
                Value::Seq(vec![correction(adjust)]),
            )
        };
        // One mask step at a time, then all of them with the global stages.
        let each = [
            (
                "light",
                &[("LocalExposure2012", "0.25"), ("LocalTemperature", "0.3")][..],
            ),
            ("dehaze", &[("LocalDehaze", "0.4")]),
            (
                "tone",
                &[("LocalContrast2012", "0.3"), ("LocalShadows2012", "0.4")],
            ),
            (
                "texture",
                &[("LocalTexture", "0.3"), ("LocalClarity2012", "0.3")],
            ),
            (
                "colour",
                &[
                    ("LocalSaturation", "-0.4"),
                    ("LocalToningSaturation", "0.3"),
                ],
            ),
            (
                "detail",
                &[("LocalSharpness", "0.5"), ("LocalLuminanceNoise", "0.4")],
            ),
            ("defringe", &[("LocalDefringe", "0.6")]),
            (
                "hue and grading",
                &[
                    ("LocalHue", "0.2"),
                    ("LocalColorGradeShadowHue", "240"),
                    ("LocalColorGradeShadowSat", "50"),
                ],
            ),
            ("grain", &[("LocalGrain", "0.5")]),
        ];
        for (name, adjust) in each {
            check(&format!("mask {name}"), &pixel_stages(&[masks(adjust)]));
        }
        let all: Vec<(&str, &str)> = each.iter().flat_map(|(_, a)| a.iter().copied()).collect();
        let tags = [
            ("Exposure2012", n(0.3)),
            ("Dehaze", n(10.0)),
            ("Contrast2012", n(15.0)),
            ("Clarity2012", n(10.0)),
            ("Saturation", n(10.0)),
            ("DefringeGreenAmount", n(8.0)),
            masks(&all),
        ];
        check("masks", &tags);
        // The masks do change the picture.
        let img = photo(160, 120);
        let with = pipeline::render(&img, &settings(&tags));
        let without = pipeline::render(&img, &settings(&tags[..6]));
        assert!(compare(&with.rgb, &without.rgb).1 > 1e-3);
    }

    #[test]
    fn a_lut_matches_the_cpu() {
        // A 2-point cube that warms and lifts the blacks a little.
        let path = std::env::temp_dir().join(format!("amb-gpu-lut-{}.cube", std::process::id()));
        let mut text = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    let (r, g, b) = (r as f32, g as f32, b as f32);
                    text += &format!("{} {} {}\n", 0.05 + r * 0.95, g * 0.97, 0.03 + b * 0.85);
                }
            }
        }
        std::fs::write(&path, text).unwrap();
        let tags = pixel_stages(&[
            ("Contrast2012", n(20.0)),
            ("amb:LUT", Value::Text(path.display().to_string())),
            ("amb:LUTAmount", n(70.0)),
        ]);
        check("lut", &tags);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn vignette() {
        same_as_cpu("vignette", &[("PostCropVignetteAmount", n(-60.0))]);
        same_as_cpu(
            "vignette, round and soft, highlights kept",
            &[
                ("PostCropVignetteAmount", n(-45.0)),
                ("PostCropVignetteRoundness", n(80.0)),
                ("PostCropVignetteFeather", n(90.0)),
                ("PostCropVignetteMidpoint", n(20.0)),
                ("PostCropVignetteHighlightContrast", n(60.0)),
            ],
        );
        same_as_cpu(
            "white vignette, rectangular",
            &[
                ("PostCropVignetteAmount", n(50.0)),
                ("PostCropVignetteRoundness", n(-70.0)),
            ],
        );
        same_as_cpu(
            "color priority",
            &[
                ("PostCropVignetteAmount", n(-50.0)),
                ("PostCropVignetteStyle", n(2.0)),
            ],
        );
        same_as_cpu(
            "paint overlay",
            &[
                ("PostCropVignetteAmount", n(40.0)),
                ("PostCropVignetteStyle", n(3.0)),
            ],
        );
        same_as_cpu(
            "paint overlay, dark",
            &[
                ("PostCropVignetteAmount", n(-40.0)),
                ("PostCropVignetteStyle", n(3.0)),
            ],
        );
    }

    #[test]
    fn grain() {
        let tags = pixel_stages(&[("GrainAmount", n(60.0))]);
        let plan = amb_engine::plan::plan(&photo(160, 120), &settings(&tags)).unwrap();
        assert!(
            plan.steps
                .iter()
                .any(|s| matches!(s, amb_engine::plan::Step::Grain(_))),
            "{:?}",
            plan.steps
        );
        same_as_cpu("grain", &[("GrainAmount", n(60.0))]);
        same_as_cpu(
            "grain, film response",
            &[
                ("GrainAmount", n(60.0)),
                ("amb:GrainFilm", Value::Bool(true)),
            ],
        );
        same_as_cpu(
            "large, smooth grain",
            &[
                ("GrainAmount", n(100.0)),
                ("GrainSize", n(100.0)),
                ("GrainFrequency", n(0.0)),
            ],
        );
        same_as_cpu(
            "fine, rough grain, another seed",
            &[
                ("GrainAmount", n(40.0)),
                ("GrainSize", n(0.0)),
                ("GrainFrequency", n(100.0)),
                ("GrainSeed", n(12345.0)),
            ],
        );
        check_at(
            "grain on a larger image",
            &pixel_stages(&[("GrainAmount", n(80.0)), ("GrainSize", n(60.0))]),
            (1203, 803),
        );
    }

    #[test]
    fn dehaze() {
        same_as_cpu("dehaze", &[("Dehaze", n(45.0))]);
        same_as_cpu("fog", &[("Dehaze", n(-60.0))]);
        // Downscaled for the estimate (as previews are).
        check_at(
            "dehaze, downscaled estimate",
            &pixel_stages(&[("Dehaze", n(35.0)), ("Exposure2012", n(0.5))]),
            (1703, 611),
        );
    }

    #[test]
    fn dehaze_with_pixels_past_the_clamp() {
        // An HDR merge or float TIFF: the estimate clamps channels to
        // amb_engine::filters::MAX_LINEAR on both sides, at f = 1 and f > 1.
        let Some(gpu) = gpu() else { return };
        for (w, h) in [(160, 120), (1703, 611)] {
            // A 16 x 16 block of sun, far past the clamp.
            let mut img = photo(w, h);
            for y in h / 2..h / 2 + 16 {
                let k = (y * w + w / 3) * 3;
                for px in img.rgb[k..k + 16 * 3].chunks_exact_mut(3) {
                    px.copy_from_slice(&[5e4, 4e4, 3e4]);
                }
            }
            let s = settings(&pixel_stages(&[("Dehaze", n(45.0))]));
            let plan = amb_engine::plan::plan(&img, &s).unwrap();
            let ours = gpu.render(&plan);
            let cpu = pipeline::render(&img, &s);
            let worst = ours
                .rgb
                .iter()
                .zip(&cpu.rgb)
                .map(|(a, b)| (a - b).abs() / b.abs().max(1.0))
                .fold(0.0f32, f32::max);
            eprintln!("dehaze, bright block {w}x{h}: worst {worst:.2e}");
            assert!(worst < 2e-3, "{w}x{h}: {worst}");
        }
    }

    #[test]
    fn color_noise_reduction() {
        let only = |tags: &[(&'static str, Value)]| {
            let mut t = vec![("Sharpness", n(0.0))];
            t.extend_from_slice(tags);
            t
        };
        check("default colour noise reduction", &only(&[]));
        check(
            "strong, smooth, no detail",
            &only(&[
                ("ColorNoiseReduction", n(80.0)),
                ("ColorNoiseReductionDetail", n(0.0)),
                ("ColorNoiseReductionSmoothness", n(90.0)),
            ]),
        );
        check(
            "more detail",
            &only(&[
                ("ColorNoiseReduction", n(40.0)),
                ("ColorNoiseReductionDetail", n(85.0)),
            ]),
        );
        check_at(
            "default colour noise reduction, larger",
            &only(&[("Exposure2012", n(0.3))]),
            (1011, 677),
        );
    }

    #[test]
    fn luminance_noise_reduction() {
        let only = |tags: &[(&'static str, Value)]| {
            let mut t = vec![("Sharpness", n(0.0)), ("ColorNoiseReduction", n(0.0))];
            t.extend_from_slice(tags);
            t
        };
        // It does change this photo.
        let img = photo(160, 120);
        let off = pipeline::render(&img, &settings(&only(&[])));
        let on = pipeline::render(&img, &settings(&only(&[("LuminanceSmoothing", n(40.0))])));
        assert!(compare(&on.rgb, &off.rgb).0 > 1e-2);
        check(
            "luminance noise reduction",
            &only(&[("LuminanceSmoothing", n(40.0))]),
        );
        check(
            "strong, no detail",
            &only(&[
                ("LuminanceSmoothing", n(90.0)),
                ("LuminanceNoiseReductionDetail", n(0.0)),
            ]),
        );
        check(
            "detail and contrast",
            &only(&[
                ("LuminanceSmoothing", n(60.0)),
                ("LuminanceNoiseReductionDetail", n(80.0)),
                ("LuminanceNoiseReductionContrast", n(70.0)),
            ]),
        );
        check(
            "contrast, no detail",
            &only(&[
                ("LuminanceSmoothing", n(30.0)),
                ("LuminanceNoiseReductionDetail", n(0.0)),
                ("LuminanceNoiseReductionContrast", n(100.0)),
            ]),
        );
        check_at(
            "with colour noise reduction, larger",
            &[("LuminanceSmoothing", n(50.0)), ("Exposure2012", n(0.3))],
            (1011, 677),
        );
    }
}
