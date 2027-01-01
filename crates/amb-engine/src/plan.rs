// SPDX-License-Identifier: GPL-3.0-or-later
//! The develop pipeline as numbers another backend can run: the GPU preview
//! (`amb-gpu`) takes a [`Plan`] and runs each stage's kernel with these
//! parameters. They are the same values the CPU stages use, computed by the
//! same code, so the two backends can only differ in arithmetic.
//!
//! Stage 0 (Lens Corrections, Transform, crop, a film negative) runs here on
//! the CPU, except its resample, which the backend runs first from a
//! [`WarpPlan`] (on the CPU when a film negative or Fade Restoration needs
//! the result here); its result is the GPU's input. A later stage without a
//! GPU version is a [`Step::Cpu`]: the backend brings the image back, runs
//! the engine's own code on it and carries on (spot removal, masks and a
//! few more do that).

use crate::buffer::{Image, Rect, luminance_weights};
use crate::color::{ColorOp, ColorPlan};
pub use crate::lens::{BlankFill, DefringePlan, WarpPlan};
use crate::mask::{self, LocalAdjustments};
use crate::pipeline::{
    BaseLook, CameraToWorking, DevelopSettings, Globals, LUT, Pass, camera_stage,
    camera_to_working, effective_detail,
};
use crate::profile::ToneCurve;
use crate::raw::CameraImage;
pub use crate::table_plans::{LutPlan, ProfileTablesPlan};
use crate::tone::{self, ToneControls};
use crate::{dehaze, detail, effects, local, local_tone};

/// Highlight recovery's numbers (see `Unclip` in the pipeline).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnclipPlan {
    pub clip: [f32; 3],
    pub gains: [f32; 3],
    /// Neighbourhood radius in pixels.
    pub reach: usize,
    /// Only where every channel clipped (`Unclip::full_only`).
    pub full_only: bool,
}

/// Lookup tables (size [`Plan::lut_size`]) on encoded values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Curves {
    pub parametric: Option<Vec<f32>>,
    pub rgb: Option<Vec<f32>>,
    /// Refine Saturation 0..1 of the RGB curve ([`tone::refine_saturation`]).
    pub refine: f32,
    pub channels: [Option<Vec<f32>>; 3],
}

impl Curves {
    pub fn is_empty(&self) -> bool {
        self.parametric.is_none() && self.rgb.is_none() && self.channels.iter().all(Option::is_none)
    }
}

/// One step of a develop, in the CPU pipeline's order.
pub enum Step {
    /// Stage 1: camera RGB to scene-linear ProPhoto (white balance, camera
    /// matrix, Calibration panel) and the Exposure gain; always first.
    Matrix {
        m: [[f32; 3]; 3],
        gain: f32,
        unclip: Option<UnclipPlan>,
        /// The Calibration panel's shadow tint: the light to take off
        /// each channel, and its toe.
        shadow_tint: Option<([f32; 3], f32)>,
    },
    /// Scene-linear to display-linear.
    BaseLook(BaseLook),
    /// Highlights and Shadows on the luminance level's guided base.
    HighlightsShadows(Box<local_tone::TonePlan>),
    /// Texture and Clarity.
    Local(Box<local::LocalPlan>),
    Sharpen(Box<detail::SharpenPlan>),
    /// Colour noise reduction: the GPU downscales the image and gathers tile
    /// sums, the CPU runs the low-resolution guided filter
    /// ([`detail::color_nr_low`]) and measures the noise
    /// ([`detail::color_nr_tau`]), the GPU applies it.
    ColorNr(Box<detail::ColorNrPlan>),
    /// Dehaze: the GPU downscales the image by `factor`, the CPU measures
    /// the haze on that copy ([`dehaze::Estimate::from_small`], then
    /// [`dehaze::apply_numbers`]) and the GPU applies it.
    Dehaze {
        amount: f64,
        k: dehaze::DehazeStrengths,
        factor: usize,
    },
    Vignette(Box<effects::VignettePlan>),
    /// Luminance noise reduction: the GPU gathers the noise tiles of the
    /// encoded luminance, the CPU turns them into tables
    /// (`detail::luminance_nr_tables`), and the GPU filters.
    LuminanceNr(Box<detail::LuminanceNrPlan>),
    Grain(Box<effects::GrainPlan>),
    /// The global tone curve on luminance (table of [`LUT`] entries).
    ToneCurve {
        lut: Vec<f32>,
        lum_weights: [f32; 3],
    },
    /// Point Color's swatches.
    PointColor(crate::point_color::PointColors),
    Color(Box<ColorPlan>),
    Curves(Curves),
    /// Highlight roll-off at `amount` (0..100, as `rolloff::apply` takes it).
    Rolloff {
        amount: f64,
    },
    /// A `.cube` LUT.
    Lut(Box<LutPlan>),
    /// A camera profile's tables, after its matrix.
    ProfileTables(Box<ProfileTablesPlan>),
    /// Defringe, on scene-linear ProPhoto.
    Defringe(Box<DefringePlan>),
    /// The base tone curve: a camera profile's, or our default one
    /// (`base_curve.rs`).
    ProfileCurve(std::sync::Arc<ToneCurve>),
    /// The edges a lens correction leaves, painted at the end.
    BlankFill(Box<BlankFill>),
    /// A stage without a GPU version yet: a backend runs it on the CPU,
    /// with the engine's own code.
    Cpu {
        name: &'static str,
        run: Box<dyn Fn(&mut Image) + Send + Sync>,
    },
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Step::Matrix { .. } => "matrix",
            Step::BaseLook(_) => "base look",
            Step::HighlightsShadows(_) => "highlights/shadows",
            Step::Local(_) => "texture/clarity",
            Step::Sharpen(_) => "sharpening",
            Step::ColorNr(_) => "colour noise reduction",
            Step::Dehaze { .. } => "dehaze",
            Step::Vignette(_) => "vignette",
            Step::Grain(_) => "grain",
            Step::LuminanceNr(_) => "luminance noise reduction",
            Step::ToneCurve { .. } => "tone curve",
            Step::PointColor(_) => "point colour",
            Step::Color(_) => "colour",
            Step::Curves(_) => "curves",
            Step::Rolloff { .. } => "highlight roll-off",
            Step::Lut(_) => "LUT",
            Step::ProfileTables(_) => "camera profile",
            Step::Defringe(_) => "defringe",
            Step::ProfileCurve(_) => "profile tone curve",
            Step::BlankFill(_) => "lens edges",
            Step::Cpu { name, .. } => name,
        };
        f.write_str(name)
    }
}

/// Everything a backend needs to develop one image.
#[derive(Debug)]
pub struct Plan {
    pub width: usize,
    pub height: usize,
    /// Camera RGB after stage 0, interleaved; empty when `warp` makes it.
    pub camera_rgb: Vec<f32>,
    /// Stage 0's resample, for the backend to run first ([`WarpPlan`];
    /// its `apply_cpu` without a GPU).
    pub warp: Option<Box<WarpPlan>>,
    pub steps: Vec<Step>,
    /// Entries in every lookup table.
    pub lut_size: usize,
    /// Where this image's top-left pixel is in the full output: (0, 0) for
    /// a whole render, the work area's corner for a region
    /// ([`plan_region`]). Position-dependent stages (vignette, grain) use it.
    pub origin: (usize, usize),
}

/// A region of the output as [`plan_region`] plans it.
pub struct RegionPlan {
    pub plan: Plan,
    /// The window asked for, in the full output.
    pub window: Rect,
    /// The window inside the plan's image (the work area is larger by the
    /// filters' reach).
    pub inside: Rect,
}

/// The plan for `window` of the output (pixels of the full, unoriented
/// render), as `pipeline::render_region` develops it on the CPU: the window
/// plus a margin as wide as the filters reach, with `globals` (from
/// `pipeline::measure_globals`) instead of measuring on the part. For
/// rendering a large photo in tiles.
pub fn plan_region(
    img: &CameraImage,
    s: &DevelopSettings,
    window: Rect,
    globals: &Globals,
) -> Result<RegionPlan, String> {
    let s = crate::pipeline::solve_upright(img, s);
    let (w, h) = crate::pipeline::output_size(img, &s);
    let x = window.x.min(w.saturating_sub(1));
    let y = window.y.min(h.saturating_sub(1));
    let window = Rect {
        x,
        y,
        width: window.width.clamp(1, w - x),
        height: window.height.clamp(1, h - y),
    };
    let work = crate::pipeline::region_plan(img, &s, window);
    let pass = Pass {
        window: Some(work),
        given: Some(globals),
        ..Pass::default()
    };
    let plan = plan_with(img, &s, &pass)?;
    Ok(RegionPlan {
        plan,
        window,
        inside: Rect {
            x: window.x - work.x,
            y: window.y - work.y,
            width: window.width,
            height: window.height,
        },
    })
}

/// The plan for developing `img` with `s`, or why it has to be developed
/// on the CPU (`pipeline::render`) instead (every edit has a plan today).
pub fn plan(img: &CameraImage, s: &DevelopSettings) -> Result<Plan, String> {
    plan_with(img, s, &Pass::default())
}

fn plan_with(img: &CameraImage, s: &DevelopSettings, pass: &Pass) -> Result<Plan, String> {
    let given = pass.given;
    let pass = &Pass {
        defer_warp: true,
        ..*pass
    };
    let mut stage0 = camera_stage(img, s, pass);
    let warp = stage0.warp.take();
    let camera_rgb = match warp {
        Some(_) => Vec::new(),
        None => stage0.rgb(img).to_vec(),
    };
    let tile = stage0.tile;
    let full = stage0.full;
    let CameraToWorking {
        profile,
        m,
        gain,
        hue_sat_map,
        look_table,
        gain_before_look,
        gain_after_look,
        shadow_tint,
        white,
        clipped,
        unclip_reach,
    } = camera_to_working(img, s, stage0.out);
    let cal = std::sync::Arc::new(s.calibration.clone());
    let unclip = clipped.map(|u| UnclipPlan {
        clip: u.clip,
        gains: u.gains,
        reach: unclip_reach,
        full_only: u.full_only,
    });
    let mut steps = Vec::new();
    if profile.is_some() || look_table.is_some() {
        // A camera profile or our own look: the matrix on the GPU, then the tables with the
        // Exposure gain around the look table, as the CPU does it.
        steps.push(Step::Matrix {
            m,
            gain: 1.0,
            unclip,
            shadow_tint: None,
        });
        steps.push(Step::ProfileTables(Box::new(ProfileTablesPlan {
            hue_sat_map: hue_sat_map.map(std::borrow::Cow::into_owned),
            look_table: look_table.map(std::borrow::Cow::into_owned),
            gain_before_look,
            gain_after_look,
            shadow_tint,
        })));
    } else {
        steps.push(Step::Matrix {
            m,
            gain,
            unclip,
            shadow_tint,
        });
    }
    // The base look (linear for rendered images and paper prints), else a
    // tone curve.
    let look = s.base_look_for(img.rendered);
    let curve = (look == BaseLook::Default).then(|| crate::base_curve::of(img, s, profile));
    // Spot removal, masks and Defringe on the scene-linear photo as the CPU
    // does them, with the engine's own code.
    if !s.spots.is_empty() {
        let spots = s.spots.clone();
        let frame = (img.width, img.height);
        let crop = s.crop.rendered(img.width, img.height, img.shot.sensor);
        steps.push(Step::Cpu {
            name: "spot removal",
            run: Box::new(move |out| {
                crate::retouch::apply_in(out, &spots, frame, crop.as_ref(), &tile);
            }),
        });
    }

    if !s.red_eyes.is_empty() {
        let eyes = s.red_eyes.clone();
        let frame = (img.width, img.height);
        let crop = s.crop.rendered(img.width, img.height, img.shot.sensor);
        steps.push(Step::Cpu {
            name: "red eye",
            run: Box::new(move |out| {
                crate::red_eye::apply_in(out, &eyes, frame, crop.as_ref(), &tile);
            }),
        });
    }

    // Masks are drawn once, here, on the photo as it is after spot removal,
    // and applied with the engine's own code wherever the CPU applies them.
    // Defringe comes next (masks can hold it back or add to it).
    let drawn = Shared::default();
    let any = |f: fn(&LocalAdjustments) -> bool| s.masks.corrections.iter().any(|c| f(&c.adjust));
    if !s.masks.is_empty() {
        let masks = s.masks.clone();
        let frame = (img.width, img.height);
        let crop = s.crop.rendered(img.width, img.height, img.shot.sensor);
        let (d, cal, curve) = (drawn.clone(), cal.clone(), curve.clone());
        let defringe = s.lens.defringe;
        // A region uses the colours and sky measured on the whole photo.
        let targets = given.map(|g| g.colour_targets.clone());
        let skies = given.map(|g| g.sky_maps.clone());
        steps.push(Step::Cpu {
            name: "masks",
            run: Box::new(move |out| {
                let base = |y| match &curve {
                    Some(c) => c.eval(y),
                    None => look.apply(y),
                };
                let encode = |y| local::srgb_encode(base(y));
                let m = mask::draw_in(
                    &masks,
                    out,
                    frame,
                    crop.as_ref(),
                    encode,
                    &cal.masks,
                    &tile,
                    targets.as_deref(),
                    skies.as_deref(),
                );
                m.apply_defringe(out, &defringe, &cal);
                m.apply_light(out, &cal.masks);
                *d.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
            }),
        });
    } else if !s.lens.defringe.is_neutral() {
        let plan = DefringePlan::new(&s.lens.defringe, &cal.lens, &tile);
        steps.push(Step::Defringe(Box::new(plan)));
    }

    // 2. Dehaze (scene-linear).
    // The whole output is measured on the GPU; a region takes the haze
    // measured on the whole photo, with the engine's own code.
    match given.and_then(|g| g.dehaze.clone()) {
        Some(e) if s.dehaze != 0.0 && s.dehaze.is_finite() => {
            let (amount, k) = (s.dehaze, cal.dehaze);
            steps.push(Step::Cpu {
                name: "dehaze",
                run: Box::new(move |img| {
                    dehaze::apply_haze(img, amount, &k, &tile, dehaze::Haze::Given(&e));
                }),
            });
        }
        _ if s.dehaze != 0.0 && s.dehaze.is_finite() => {
            steps.push(Step::Dehaze {
                amount: s.dehaze,
                k: cal.dehaze,
                factor: dehaze::estimate_factor(full, &cal.dehaze),
            });
        }
        _ => {}
    }
    if any(|a| a.dehaze != 0.0) {
        let cal = cal.clone();
        let estimates = given.map(|g| g.mask_dehaze.clone());
        steps.push(masked(&drawn, "mask dehaze", move |m, img| {
            m.apply_dehaze(img, &cal, estimates.as_deref(), full);
        }));
    }
    if !s.glow.is_neutral() {
        let glow = s.glow;
        steps.push(Step::Cpu {
            name: "glow",
            run: Box::new(move |img| crate::glow::apply_in(img, &glow, &tile)),
        });
    }
    if any(mask::LocalAdjustments::glows) {
        let glow = s.glow;
        steps.push(masked(&drawn, "mask glow", move |m, img| {
            m.apply_glow(img, &glow);
        }));
    }
    if s.rolloff > 0.0 {
        steps.push(Step::Rolloff { amount: s.rolloff });
    }
    // 3. Texture / Clarity.
    let (w, h) = (stage0.width, stage0.height);
    let contrast = cal.local.at_scale(img.shrunk);
    let coarse = given.and_then(|g| g.local.as_ref());
    if let Some(p) = local::plan(&s.local, &contrast, &tile, (w, h), coarse, img.rendered) {
        steps.push(Step::Local(Box::new(p)));
    }
    if any(|a| !a.local_contrast().is_neutral()) {
        let rendered = img.rendered;
        let coarse = given.map(|g| g.mask_local.clone());
        steps.push(masked(&drawn, "mask texture", move |m, img| {
            m.apply_local_contrast(img, &contrast, coarse.as_deref(), rendered);
        }));
    }
    // Point Color and the colour mixer.
    if let Some(p) = s.point_colors.clone() {
        steps.push(Step::PointColor(p));
    }
    let (mixer, grading) = s.color.split();
    if !mixer.is_neutral() {
        steps.push(Step::Color(Box::new(
            ColorOp::new(&mixer, cal.color).plan(),
        )));
    }
    // The post-crop vignette changes the scene's light.
    if let Some(p) = effects::vignette_plan(
        &s.vignette,
        &cal.effects,
        (tile.full_width, tile.full_height),
        white,
    ) {
        steps.push(Step::Vignette(Box::new(p)));
    }
    // 4. Base look, local Highlights/Shadows, the global tone curve.
    // A rendered image already has its tone curve.
    match curve {
        Some(c) => steps.push(Step::ProfileCurve(c)),
        None => steps.push(Step::BaseLook(look)),
    }
    if let Some(p) = local_tone::plan(&s.tone, &cal.tone, tile.scale(), w, h) {
        steps.push(Step::HighlightsShadows(Box::new(p)));
    }
    let global = ToneControls {
        highlights: 0.0,
        shadows: 0.0,
        ..s.tone
    };
    if !global.is_neutral() {
        steps.push(Step::ToneCurve {
            lut: tone::tone_lut(&global, &cal.tone, LUT),
            lum_weights: luminance_weights(),
        });
    }
    if any(|a| !a.tone(&crate::mask::MaskStrengths::default()).is_neutral()) {
        let cal = cal.clone();
        steps.push(masked(&drawn, "mask tone", move |m, img| {
            m.apply_tone(img, &cal, LUT)
        }));
    }
    if any(|a| a.changes_colour()) || s.masks.corrections.iter().any(|c| c.point_colors.is_some()) {
        let cal = cal.clone();
        steps.push(masked(&drawn, "mask colour", move |m, img| {
            m.apply_color(img, &cal);
        }));
    }
    // 5. Color Grading, then the curves.
    if !grading.is_neutral() {
        steps.push(Step::Color(Box::new(
            ColorOp::new(&grading, cal.color).plan(),
        )));
    }
    let curves = Curves {
        parametric: (!s.parametric.is_neutral())
            .then(|| tone::parametric_lut(&s.parametric, &cal.tone, LUT)),
        rgb: s.curve_rgb.as_ref().map(|c| c.lut(LUT)),
        refine: s.curve_refine,
        channels: std::array::from_fn(|i| s.curve_channels[i].as_ref().map(|c| c.lut(LUT))),
    };
    if !curves.is_empty() {
        steps.push(Step::Curves(curves));
    }
    if s.masks.corrections.iter().any(|c| c.curves.is_some()) {
        steps.push(masked(&drawn, "mask curves", |m, img| m.apply_curves(img)));
    }
    if let Some(l) = s.lut.clone() {
        steps.push(Step::Lut(Box::new(LutPlan::new(l))));
    }
    // Effect plugins, with the engine's own code (and the plugin's).
    // One step, as they share an allowance.
    if !s.effects.is_empty() {
        let effects = s.effects.clone();
        steps.push(Step::Cpu {
            name: "effects",
            run: Box::new(move |img| crate::plugin_effects::apply_all(img, &effects, &tile)),
        });
    }
    // 6. Detail: noise reduction, then sharpening.
    let (nr, sharpening) = effective_detail(img, s);
    if let Some(p) = detail::luminance_nr_plan(&nr, &cal.detail) {
        steps.push(Step::LuminanceNr(Box::new(p)));
    }
    if let Some(p) = detail::color_nr_plan(&nr, &cal.detail, w, h) {
        steps.push(Step::ColorNr(Box::new(p)));
    }
    if let Some(p) = detail::sharpen_plan(&sharpening, &cal.detail) {
        steps.push(Step::Sharpen(Box::new(p)));
    }
    if any(|a| a.noise > 0.0 || a.sharpness != 0.0) {
        let (cal, shrunk) = (cal.clone(), img.shrunk);
        steps.push(masked(&drawn, "mask detail", move |m, img| {
            m.apply_detail(img, &cal, shrunk)
        }));
    }
    // 7. Effects: grain.
    if let Some(p) =
        effects::grain_plan(&s.grain, &cal.effects, (tile.full_width, tile.full_height))
    {
        steps.push(Step::Grain(Box::new(p)));
    }
    if any(|a| a.grain != 0.0) {
        let (grain, cal) = (s.grain, cal.clone());
        steps.push(masked(&drawn, "mask grain", move |m, img| {
            m.apply_grain(img, &grain, &cal)
        }));
    }
    if s.masks.overlay.is_some() {
        steps.push(masked(&drawn, "mask overlay", |m, img| {
            m.apply_overlay(img)
        }));
    }
    // The edges a lens correction leaves, filled from their neighbours.
    let blank = match &warp {
        Some(w) => w.blank.clone(),
        None => stage0.lens_pass.as_ref().and_then(|p| p.blank.clone()),
    };
    if let Some(blank) = blank {
        steps.push(Step::BlankFill(Box::new(BlankFill::new(blank, cal.lens))));
    }
    Ok(Plan {
        width: stage0.width,
        height: stage0.height,
        camera_rgb,
        warp,
        steps,
        lut_size: LUT,
        origin: (tile.x, tile.y),
    })
}

/// The masks the plan's first mask step draws, for the later ones.
type Shared = std::sync::Arc<std::sync::Mutex<Option<mask::Drawn>>>;

/// A step applying part of the drawn masks.
fn masked(
    drawn: &Shared,
    name: &'static str,
    apply: impl Fn(&mask::Drawn, &mut Image) + Send + Sync + 'static,
) -> Step {
    let drawn = drawn.clone();
    Step::Cpu {
        name,
        run: Box::new(move |img| {
            if let Some(m) = drawn.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                apply(m, img);
            }
        }),
    }
}
