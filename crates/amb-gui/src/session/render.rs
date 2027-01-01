// SPDX-License-Identifier: GPL-3.0-or-later
//! Rendering the open photo: develop, previews, regions, pixel picks and the compare page.

use super::*;

/// The switch of Film Negative's conversion.
const NEGATIVE_CONVERT: &str = "amb:NegativeConvert";
/// Smallest window of the 100% view, in pixels (a photo smaller than this is shown whole).
const MIN_WINDOW: usize = 16;

impl Session {
    /// [`amb_ops::render::fill_crop_factor`] on the shared photo, copied
    /// only when there is a crop factor to add.
    fn fill_crop_factor(&mut self, lens: &LensSources) {
        let shot = &self.full.shot;
        if shot.crop_factor.is_none() {
            let crop = lens
                .db
                .as_ref()
                .and_then(|db| db.camera_crop(&shot.camera_make, &shot.camera_model));
            if crop.is_some() {
                Arc::make_mut(&mut self.full).shot.crop_factor = crop;
            }
        }
    }

    /// As `amb_ops::render::lens_profile`, but the pixels are copied (they
    /// are shared with a running long job) only when the camera's crop
    /// factor has to be written to the shot.
    fn lens_profile(
        &mut self,
        develop: &DevelopSettings,
        lens: &LensSources,
    ) -> Option<amb_lens::Correction> {
        self.fill_crop_factor(lens);
        let hint = amb_lens::ProfileHint {
            name: develop.lens.profile_name.clone(),
            filename: develop.lens.profile_filename.clone(),
        };
        amb_lens::resolve(&self.full.shot, &hint, lens.lcp.as_ref(), lens.db.as_ref())
    }

    /// Develop settings for `settings`, with the lens profile, camera profile
    /// and Upright found as [`amb_ops::render::develop`] finds them (cached).
    pub(super) fn develop(
        &mut self,
        settings: &BTreeMap<String, Value>,
        lens: &LensSources,
    ) -> DevelopSettings {
        use amb_ops::render;
        let (mut develop, _) = DevelopSettings::from_settings(settings);
        if develop.lens.profile_enable || develop.lens.auto_ca {
            let key = develop.lens.profile_filename.clone();
            let cached = self.lens_cache.as_ref().filter(|(k, _)| *k == key);
            let profile = match cached {
                Some((_, p)) => p.clone(),
                None => {
                    let p = self.lens_profile(&develop, lens);
                    self.lens_cache = Some((key, p.clone()));
                    p
                }
            };
            develop.lens.profile = profile;
        }
        if let Some(name) = develop.profile_name.clone() {
            develop.camera_profile = render::camera_profile(&self.full, &name, lens);
        }
        self.profile_note = amb_engine::looks::profile_note(&self.full, &develop);
        if develop.transform != Default::default() {
            self.fill_crop_factor(lens);
        }
        let mode = develop.transform.upright_mode;
        // (Not when the sidecar keeps Lightroom's own correction for the mode.)
        if develop.transform.needs_upright() {
            let l = &develop.lens;
            let key = format!(
                "{mode:?} {} {:?} {} {} {} {} {}",
                self.full.metadata.orientation,
                l.profile_filename,
                l.profile_enable && l.profile.is_some(),
                l.distortion_scale,
                l.manual_distortion,
                l.constrain_crop,
                l.auto_ca,
            );
            let found = match self.upright_cache.as_ref().filter(|(k, _)| *k == key) {
                Some((_, u)) => *u,
                None => {
                    let u = render::solve_upright(&self.full, &develop);
                    self.upright_cache = Some((key, u));
                    u
                }
            };
            // `None` (too few lines) stays uncorrected rather than being
            // searched again on the preview.
            develop.transform.upright = Some(found.unwrap_or(render::NO_UPRIGHT));
        }
        develop
    }

    /// Render a preview at most `max_edge` pixels on the long side. `overrides`
    /// are applied on top of the state without touching history (slider drags);
    /// `before` renders with no edits.
    pub fn preview(
        &mut self,
        max_edge: usize,
        overrides: &BTreeMap<String, Value>,
        before: bool,
        clipping: bool,
        lens: &LensSources,
    ) -> Preview {
        self.preview_masked(max_edge, overrides, before, clipping, lens, None, None)
    }

    /// [`preview`](Self::preview), with mask `overlay` (its position in
    /// `MaskGroupBasedCorrections`, and whether to draw it as an outline
    /// rather than a tint) in red as the mask tool shows it.
    #[allow(clippy::too_many_arguments)]
    pub fn preview_masked(
        &mut self,
        max_edge: usize,
        overrides: &BTreeMap<String, Value>,
        before: bool,
        clipping: bool,
        lens: &LensSources,
        overlay: Option<(usize, bool)>,
        gpu: Option<&amb_gpu::Gpu>,
    ) -> Preview {
        self.preview_job(max_edge, overrides, before, clipping, lens, overlay)
            .render(gpu)
    }

    /// The part of [`preview_masked`](Self::preview_masked) that needs the
    /// session (settings, lens and Upright lookups, the preview-size copy).
    /// [`RenderJob::render`] then runs without it, so a caller that holds the
    /// photo's lock can let go of it before the slow part.
    pub fn preview_job(
        &mut self,
        max_edge: usize,
        overrides: &BTreeMap<String, Value>,
        before: bool,
        clipping: bool,
        lens: &LensSources,
        overlay: Option<(usize, bool)>,
    ) -> RenderJob {
        let start = Instant::now();
        let settings = self.effective_settings(overrides, before);
        let mut develop = self.develop(&settings, lens);
        develop.masks.overlay = overlay.map(|(i, _)| i);
        // The red goes on after the histogram is measured (RenderJob::render).
        develop.masks.overlay_alpha = overlay.map(|_| Default::default());
        let outline = overlay.is_some_and(|(_, o)| o);
        // `max_edge` is for what is shown: a crop needs a larger source to
        // come out at that size.
        let long = self.full.width.max(self.full.height);
        let crop_long = develop
            .crop
            .rendered(self.full.width, self.full.height, self.full.shot.sensor)
            .map_or(long, |g| g.width.max(g.height).max(1));
        let max_edge = (max_edge as f64 * long as f64 / crop_long as f64).round() as usize;
        let max_edge = max_edge.clamp(256, 4096);
        if self.preview_src.as_ref().map(|(e, _)| *e as usize) != Some(max_edge) {
            self.preview_src = Some((max_edge as u32, Arc::new(downscale(&self.full, max_edge))));
        }
        let src = self.preview_src.as_ref().expect("set above").1.clone();
        RenderJob {
            src,
            develop,
            orientation: self.full.metadata.orientation,
            proof: self.proof,
            on_screen: self.on_screen,
            clipping,
            outline,
            start,
        }
    }

    /// The settings to render: the state (or, for "before", only its framing:
    /// crop, geometry and lens corrections, so it lines up with the edit in the
    /// split view) plus uncommitted slider overrides.
    pub(super) fn effective_settings(
        &self,
        overrides: &BTreeMap<String, Value>,
        before: bool,
    ) -> BTreeMap<String, Value> {
        if before {
            return amb_protocol::catalog::Catalog::builtin().framing(self.state.settings());
        }
        let mut settings = self.state.settings().clone();
        for (k, v) in overrides {
            settings.insert(k.clone(), v.clone());
        }
        // A Temperature/Tint drag implies a custom white balance.
        if [
            "Temperature",
            "Tint",
            "IncrementalTemperature",
            "IncrementalTint",
        ]
        .iter()
        .any(|k| overrides.contains_key(*k))
        {
            settings.insert("WhiteBalance".into(), Value::Text("Custom".into()));
        }
        // Peeking: the one place every preview and region render takes its settings.
        if self.peek_negative
            && settings.get(NEGATIVE_CONVERT).and_then(Value::as_bool) == Some(true)
        {
            settings.insert(NEGATIVE_CONVERT.into(), Value::Bool(false));
        }
        settings
    }

    /// A 1:1 crop of the full-resolution render around (cx, cy) (fractions of
    /// the upright image), at most `max_w × max_h` pixels. Only the tiles the
    /// crop needs are rendered ([`pipeline::render_region`]); they are kept
    /// until the committed settings change, so panning back is instant.
    #[allow(clippy::too_many_arguments)]
    pub fn region(
        &mut self,
        cx: f64,
        cy: f64,
        max_w: usize,
        max_h: usize,
        before: bool,
        clipping: bool,
        lens: &LensSources,
    ) -> Region {
        let start = Instant::now();
        let settings = self.effective_settings(&BTreeMap::new(), before);
        let key = serde_json::to_string(&settings).unwrap_or_default();
        let develop = self.develop(&settings, lens);
        let orientation = self.full.metadata.orientation;
        let (sw, sh) = pipeline::output_size(&self.full, &develop);
        let (uw, uh) = amb_export::geometry::oriented_size(sw, sh, orientation);
        let kept = if before {
            &self.region_before
        } else {
            &self.region_cache
        };
        if kept.as_ref().map(|c| &c.key) != Some(&key) {
            let globals = if pipeline::needs_globals(&develop) {
                let full = &self.full;
                let small = self
                    .globals_src
                    .get_or_insert_with(|| raw::downscale(full, pipeline::GLOBALS_LONG_SIDE));
                pipeline::measure_globals(full, small, &develop)
            } else {
                pipeline::Globals::default()
            };
            let tiles = uw.div_ceil(REGION_TILE) * uh.div_ceil(REGION_TILE);
            let fresh = Some(RegionCache {
                key,
                srgb: vec![0; uw * uh * 3],
                done: vec![false; tiles],
                globals,
                not_rendered: Vec::new(),
            });
            if before {
                self.region_before = fresh;
            } else {
                self.region_cache = fresh;
            }
        }
        let proof = self.proof;
        let cache = if before {
            self.region_before.as_mut()
        } else {
            self.region_cache.as_mut()
        }
        .expect("set above");
        // A photo under 16 px is shown whole (`clamp` panics when min > max).
        let w = max_w.clamp(MIN_WINDOW.min(uw), uw.max(1));
        let h = max_h.clamp(MIN_WINDOW.min(uh), uh.max(1));
        let x = ((cx * uw as f64) as isize - w as isize / 2).clamp(0, (uw - w) as isize) as usize;
        let y = ((cy * uh as f64) as isize - h as isize / 2).clamp(0, (uh - h) as isize) as usize;

        // Render the tiles the crop needs that aren't rendered yet, as one
        // rectangle (the filters' margin is paid once).
        let tiles_x = uw.div_ceil(REGION_TILE);
        let (tx0, tx1) = (x / REGION_TILE, (x + w).div_ceil(REGION_TILE));
        let (ty0, ty1) = (y / REGION_TILE, (y + h).div_ceil(REGION_TILE));
        let missing: Vec<(usize, usize)> = (ty0..ty1)
            .flat_map(|ty| (tx0..tx1).map(move |tx| (tx, ty)))
            .filter(|&(tx, ty)| !cache.done[ty * tiles_x + tx])
            .collect();
        if !missing.is_empty() {
            let (mx0, mx1) = missing.iter().fold((usize::MAX, 0), |(a, b), &(tx, _)| {
                (a.min(tx), b.max(tx + 1))
            });
            let (my0, my1) = missing.iter().fold((usize::MAX, 0), |(a, b), &(_, ty)| {
                (a.min(ty), b.max(ty + 1))
            });
            let (rx, ry) = (mx0 * REGION_TILE, my0 * REGION_TILE);
            let rw = (mx1 * REGION_TILE).min(uw) - rx;
            let rh = (my1 * REGION_TILE).min(uh) - ry;
            // The same rectangle in the stored orientation the engine renders.
            let corner = |ux: usize, uy: usize| {
                amb_export::geometry::stored_position(orientation, sw, sh, ux, uy)
            };
            let (ax, ay) = corner(rx, ry);
            let (bx, by) = corner(rx + rw - 1, ry + rh - 1);
            let stored = amb_engine::buffer::Rect {
                x: ax.min(bx),
                y: ay.min(by),
                width: ax.abs_diff(bx) + 1,
                height: ay.abs_diff(by) + 1,
            };
            let part = pipeline::render_region(&self.full, &develop, stored, &cache.globals);
            for f in failures(&develop.effects) {
                if !cache.not_rendered.contains(&f) {
                    cache.not_rendered.push(f);
                }
            }
            let upright = amb_export::geometry::orient(&part, orientation);
            let (mut srgb, gamut) = display(proof, &upright);
            if let Some(out) = &gamut {
                mark_gamut(&mut srgb, out);
            }
            for row in 0..rh {
                let dst = ((ry + row) * uw + rx) * 3;
                cache.srgb[dst..dst + rw * 3]
                    .copy_from_slice(&srgb[row * rw * 3..(row + 1) * rw * 3]);
            }
            for ty in my0..my1 {
                for tx in mx0..mx1 {
                    cache.done[ty * tiles_x + tx] = true;
                }
            }
        }
        let mut crop = Vec::with_capacity(w * h * 3);
        for row in y..y + h {
            let start = (row * uw + x) * 3;
            crop.extend_from_slice(&cache.srgb[start..start + w * 3]);
        }
        if clipping {
            mark_clipping(&mut crop);
        }
        Region {
            jpeg: encode_jpeg(self.on_screen, &mut crop, w, h, 92),
            x,
            y,
            width: w,
            height: h,
            full_width: uw,
            full_height: uh,
            millis: start.elapsed().as_millis(),
            not_rendered: cache.not_rendered.clone(),
        }
    }

    /// The 100% view's crop while a slider moves (`overrides`): rendered
    /// from a copy at a fraction of full size, so it keeps up, and shown
    /// enlarged until the full-size crop replaces it. The position and size
    /// are in full-size pixels, as [`Session::region`] gives them.
    pub fn region_draft(
        &mut self,
        cx: f64,
        cy: f64,
        max_w: usize,
        max_h: usize,
        overrides: &BTreeMap<String, Value>,
        lens: &LensSources,
    ) -> Region {
        let start = Instant::now();
        let settings = self.effective_settings(overrides, false);
        let develop = self.develop(&settings, lens);
        let orientation = self.full.metadata.orientation;
        let (sw, sh) = pipeline::output_size(&self.full, &develop);
        let (uw, uh) = amb_export::geometry::oriented_size(sw, sh, orientation);
        // A photo under 16 px is shown whole (`clamp` panics when min > max).
        let w = max_w.clamp(MIN_WINDOW.min(uw), uw.max(1));
        let h = max_h.clamp(MIN_WINDOW.min(uh), uh.max(1));
        let x = ((cx * uw as f64) as isize - w as isize / 2).clamp(0, (uw - w) as isize) as usize;
        let y = ((cy * uh as f64) as isize - h as isize / 2).clamp(0, (uh - h) as isize) as usize;
        // About half a megapixel of draft, at least half size down.
        let factor = ((w * h) as f64 / 500_000.0).sqrt().max(2.0);
        let long = self.full.width.max(self.full.height);
        let edge = ((long as f64 / factor).round() as usize).max(256);
        if self.draft_src.as_ref().map(|(e, _)| *e) != Some(edge) {
            self.draft_src = Some((edge, downscale(&self.full, edge)));
        }
        let src = &self.draft_src.as_ref().expect("set above").1;
        let (dsw, dsh) = pipeline::output_size(src, &develop);
        let (duw, duh) = amb_export::geometry::oriented_size(dsw, dsh, orientation);
        // The same window on the reduced copy.
        let (fx, fy) = (duw as f64 / uw as f64, duh as f64 / uh as f64);
        let dx = ((x as f64 * fx) as usize).min(duw.saturating_sub(1));
        let dy = ((y as f64 * fy) as usize).min(duh.saturating_sub(1));
        let dw = ((w as f64 * fx).ceil() as usize).clamp(1, duw - dx);
        let dh = ((h as f64 * fy).ceil() as usize).clamp(1, duh - dy);
        // The whole-photo measurements of the full-size crop on screen will
        // do for a draft (measuring them again each step costs more than the
        // draft itself).
        let globals = match &self.region_cache {
            Some(c) => c.globals.clone(),
            None if pipeline::needs_globals(&develop) => {
                let full = &self.full;
                let small = self
                    .globals_src
                    .get_or_insert_with(|| raw::downscale(full, pipeline::GLOBALS_LONG_SIDE));
                pipeline::measure_globals(src, small, &develop)
            }
            None => pipeline::Globals::default(),
        };
        let corner = |ux: usize, uy: usize| {
            amb_export::geometry::stored_position(orientation, dsw, dsh, ux, uy)
        };
        let (ax, ay) = corner(dx, dy);
        let (bx, by) = corner(dx + dw - 1, dy + dh - 1);
        let stored = amb_engine::buffer::Rect {
            x: ax.min(bx),
            y: ay.min(by),
            width: ax.abs_diff(bx) + 1,
            height: ay.abs_diff(by) + 1,
        };
        let part = pipeline::render_region(src, &develop, stored, &globals);
        let upright = amb_export::geometry::orient(&part, orientation);
        Region {
            jpeg: {
                let (mut bytes, gamut) = display(self.proof, &upright);
                if let Some(out) = &gamut {
                    mark_gamut(&mut bytes, out);
                }
                encode_jpeg(
                    self.on_screen,
                    &mut bytes,
                    upright.width,
                    upright.height,
                    85,
                )
            },
            x,
            y,
            width: w,
            height: h,
            full_width: uw,
            full_height: uh,
            millis: start.elapsed().as_millis(),
            not_rendered: failures(&develop.effects),
        }
    }

    /// The pixel of the photo (stored orientation, uncropped) under a point
    /// of it as shown: (`u`, `v`) are fractions of the upright photo, cropped
    /// when it has a crop.
    fn shown_pixel(&self, u: f64, v: f64) -> (usize, usize) {
        let (develop, _) = DevelopSettings::from_settings(self.state.settings());
        let (w, h) = (self.full.width, self.full.height);
        let o = self.full.metadata.orientation;
        let g = develop.crop.rendered(w, h, self.full.shot.sensor);
        let (cw, ch) = g.as_ref().map_or((w, h), |g| (g.width, g.height));
        let (s, t) = amb_export::geometry::stored_fraction(o, u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let (x, y) = (s * cw as f64 - 0.5, t * ch as f64 - 0.5);
        let (fx, fy) = g.as_ref().map_or((x, y), |g| g.source(x, y));
        (
            fx.round().clamp(0.0, (w - 1) as f64) as usize,
            fy.round().clamp(0.0, (h - 1) as f64) as usize,
        )
    }

    /// The mean camera RGB of a small patch around a point of the photo as
    /// shown ([`Self::shown_pixel`]); `None` on a clipped or black spot.
    pub(super) fn shown_patch(&self, u: f64, v: f64) -> Option<[f64; 3]> {
        let img = &self.full;
        let (sx, sy) = self.shown_pixel(u, v);
        // Average a small patch to beat noise.
        let r = (img.width.max(img.height) / 600).max(2);
        let mut acc = [0.0f64; 3];
        let mut n = 0.0;
        for y in sy.saturating_sub(r)..(sy + r + 1).min(img.height) {
            for x in sx.saturating_sub(r)..(sx + r + 1).min(img.width) {
                let i = (y * img.width + x) * 3;
                for (a, v) in acc.iter_mut().zip(&img.rgb[i..i + 3]) {
                    *a += f64::from(*v);
                }
                n += 1.0;
            }
        }
        let mean = acc.map(|a| a / n);
        (mean[1] > 1e-4 && mean.iter().all(|c| *c < 0.98 && *c > 0.0)).then_some(mean)
    }

    /// The photo developed with its current settings, full size and upright
    /// (working space), e.g. for a collage cell; on the GPU when there is one.
    /// With it, a line per effect that failed.
    pub fn render_upright(
        &mut self,
        lens: &LensSources,
    ) -> (amb_engine::buffer::Image, Vec<String>) {
        let current = self.state.settings().clone();
        let develop = self.develop(&current, lens);
        let (developed, _) = amb_gpu::full::render(amb_gpu::full::shared(), &self.full, &develop);
        let upright = amb_export::geometry::orient(&developed, self.full.metadata.orientation);
        let lacks = amb_engine::plugin_effects::failures_of(&self.path, &develop.effects);
        (upright, lacks)
    }

    /// A before/after page (`amb_export::compare`): the photo before its
    /// edits (framed as the edit is) and after, `long_edge` pixels on the
    /// long side, in one HTML file at `out`. Returns a line per effect that
    /// failed, so the page lacks it.
    pub fn compare_page(
        &mut self,
        out: &Path,
        long_edge: usize,
        lens: &LensSources,
    ) -> Result<Vec<String>, String> {
        amb_ops::output::refuse_own_files(&[&self.path], out)?;
        let after = self.state.settings().clone();
        let before = amb_protocol::catalog::Catalog::builtin().framing(&after);
        let src = downscale(&self.full, long_edge.max(256) * 2);
        let tmp = std::env::temp_dir().join(format!("amb-compare-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let mut settings = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        settings.quality = 88;
        settings.resize = amb_export::Resize::LongEdge(long_edge as u32);
        settings.metadata = amb_export::MetadataPolicy::None;
        let mut jpegs = Vec::new();
        let mut not_rendered = std::collections::BTreeSet::new();
        for (name, s) in [("before", &before), ("after", &after)] {
            let develop = self.develop(s, lens);
            let developed = pipeline::render(&src, &develop);
            let lacks = amb_engine::plugin_effects::failures_of(&self.path, &develop.effects);
            not_rendered.extend(lacks);
            let file = tmp.join(format!("{name}.jpg"));
            let report = amb_export::export(&developed, &self.full.metadata, &settings, &file)
                .map_err(|e| e.to_string())?;
            jpegs.push((std::fs::read(&file).map_err(|e| e.to_string())?, report));
        }
        let _ = std::fs::remove_dir_all(&tmp);
        let (w, h) = (jpegs[1].1.width, jpegs[1].1.height);
        let title = self
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Photo".into());
        let html = amb_export::compare::page(&title, &jpegs[0].0, &jpegs[1].0, w, h);
        amb_presets::files::write_atomic(out, html.as_bytes())
            .map_err(|e| format!("{}: {e}", out.display()))?;
        Ok(not_rendered.into_iter().collect())
    }
}

pub(super) fn to_srgb8(img: &amb_engine::buffer::Image) -> Vec<u8> {
    amb_engine::output::to_srgb(img)
        .par_iter()
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

/// A render (linear ProPhoto) as display sRGB bytes, soft-proofed when
/// `proof` is on, and the pixels to mark as beyond the proof's gamut.
fn display(
    proof: Option<(amb_color::space::OutputSpace, bool)>,
    img: &amb_engine::buffer::Image,
) -> (Vec<u8>, Option<Vec<bool>>) {
    match proof {
        None => (to_srgb8(img), None),
        Some((space, warn)) => {
            let mut proofed = img.clone();
            let out = space.soft_proof(&mut proofed.rgb);
            (to_srgb8(&proofed), warn.then_some(out))
        }
    }
}

/// Soft proofing's gamut warning: colours the proof's space can't hold, in
/// magenta (red and blue are the clipping warning's).
fn mark_gamut(bytes: &mut [u8], out: &[bool]) {
    bytes
        .par_chunks_mut(3)
        .zip(out.par_iter())
        .filter(|(_, o)| **o)
        .for_each(|(p, _)| p.copy_from_slice(&[230, 40, 210]));
}

/// The shown mask in red (or its outline) on `bytes` (the upright picture), from `alpha`, one
/// weight per pixel of `developed` before it was turned upright.
fn tint_overlay(
    bytes: &mut [u8],
    alpha: &[f32],
    developed: &amb_engine::buffer::Image,
    orientation: u16,
    outline: bool,
) {
    if alpha.len() != developed.width * developed.height {
        return;
    }
    let plane = amb_engine::buffer::Image {
        width: developed.width,
        height: developed.height,
        rgb: alpha.iter().flat_map(|&a| [a, 0.0, 0.0]).collect(),
    };
    let upright = amb_export::geometry::orient(&plane, orientation);
    let alpha: Vec<f32> = upright.rgb.iter().step_by(3).copied().collect();
    if outline {
        amb_engine::mask::outline_overlay(bytes, &alpha, upright.width, upright.height);
    } else {
        amb_engine::mask::tint_overlay(bytes, &alpha);
    }
}

/// Lightroom-style clipping warning: clipped highlights red, crushed shadows blue.
fn mark_clipping(bytes: &mut [u8]) {
    bytes.par_chunks_mut(3).for_each(|p| {
        if p.iter().any(|c| *c >= 254) {
            p.copy_from_slice(&[255, 40, 40]);
        } else if p.iter().all(|c| *c <= 1) {
            p.copy_from_slice(&[40, 110, 255]);
        }
    });
}

/// `bytes` (sRGB) as a JPEG; for the screen, in the monitor's colours.
fn encode_jpeg(
    on_screen: bool,
    bytes: &mut [u8],
    w: usize,
    h: usize,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let side = |n: usize| {
        u16::try_from(n).map_err(|_| {
            format!("the preview would be {w} × {h} pixels, more than a JPEG can hold; zoom out")
        })
    };
    let (jw, jh) = (side(w)?, side(h)?);
    if on_screen {
        crate::monitor::apply(bytes);
    }
    let mut jpeg = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut jpeg, quality);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
    enc.encode(bytes, jw, jh, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| format!("the preview can't be made: {e}"))?;
    Ok(jpeg)
}

/// A preview ready to render: everything [`Session::preview_job`] took from
/// the session, so rendering needs no lock.
pub struct RenderJob {
    src: Arc<CameraImage>,
    develop: DevelopSettings,
    orientation: u16,
    proof: Option<(amb_color::space::OutputSpace, bool)>,
    on_screen: bool,
    clipping: bool,
    outline: bool,
    start: Instant,
}

impl RenderJob {
    pub fn render(self, gpu: Option<&amb_gpu::Gpu>) -> Preview {
        let Self {
            src,
            develop,
            orientation,
            proof,
            on_screen,
            clipping,
            outline,
            start,
        } = self;
        let src = &*src;
        let overlay = develop.masks.overlay_alpha.clone();
        let lens_profile =
            (develop.lens.for_image(src).active_profile()).map(|c| c.description.clone());
        // On the GPU when there is one and the edit allows it.
        let plan = gpu.map(|g| (g, amb_engine::plan::plan(src, &develop)));
        let (developed, gpu) = match plan {
            Some((g, Ok(plan))) => match amb_gpu::full::preview(g, &plan) {
                Ok(out) => (out, Some(Ok(g.name()))),
                Err(why) => (pipeline::render(src, &develop), Some(Err(why))),
            },
            Some((_, Err(why))) => (pipeline::render(src, &develop), Some(Err(why))),
            None => (pipeline::render(src, &develop), None),
        };
        let upright = amb_export::geometry::orient(&developed, orientation);
        let (mut bytes, gamut) = display(proof, &upright);
        let histogram = amb_engine::scopes::histogram(&bytes);
        let vectorscope = amb_engine::scopes::vectorscope(&bytes);
        if let Some(alpha) = overlay.and_then(|o| o.take()) {
            tint_overlay(&mut bytes, &alpha, &developed, orientation, outline);
        }
        if let Some(out) = &gamut {
            mark_gamut(&mut bytes, out);
        }
        if clipping {
            mark_clipping(&mut bytes);
        }
        Preview {
            jpeg: encode_jpeg(on_screen, &mut bytes, upright.width, upright.height, 88),
            width: upright.width,
            height: upright.height,
            histogram,
            vectorscope,
            millis: start.elapsed().as_millis(),
            lens_profile,
            gpu,
            not_rendered: failures(&develop.effects),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_too_wide_for_a_jpeg_is_an_error() {
        let e = super::encode_jpeg(false, &mut [0; 65_536 * 3], 65_536, 1, 80).unwrap_err();
        assert!(e.contains("65536 × 1"), "{e}");
        let ok = super::encode_jpeg(false, &mut [0; 48], 4, 4, 80).unwrap();
        assert_eq!(&ok[..2], &[0xFF, 0xD8]);
    }
}
