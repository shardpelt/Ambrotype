// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage 0's resample on the GPU: lens distortion, lateral CA, Transform,
//! crop and straighten in one pass, from a [`WarpPlan`] (the source pixels,
//! the CPU's coarse map of where each output pixel comes from, and the
//! blank mask, which stays on the CPU).

use amb_engine::lens::{NOT_FINITE, WarpPlan};
use bytemuck::{Pod, Zeroable};

use crate::device::{Gpu, Kernel};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct WarpParams {
    w: u32,
    h: u32,
    nx: u32,
    ny: u32,
    off_x: u32,
    off_y: u32,
    step: u32,
    full_w: u32,
    full_h: u32,
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    not_finite: f32,
}

/// The resample's compiled kernel.
pub(crate) struct WarpKernel {
    warp: Kernel,
}

impl WarpKernel {
    pub(crate) fn new(gpu: &Gpu, common: &str) -> WarpKernel {
        let src = format!(
            "{common}\n// ---- warp\n{}",
            include_str!("shaders/warp.wgsl")
        );
        // Bindings: source, grid, output, parameters.
        WarpKernel {
            warp: Kernel::new(gpu, "warp", &src, "warp", &[true, true, false, true]),
        }
    }
}

impl Gpu {
    /// Record `plan`'s resample; returns the buffer it fills (camera RGB,
    /// `plan.width × plan.height`).
    pub(crate) fn warp(&self, enc: &mut wgpu::CommandEncoder, plan: &WarpPlan) -> wgpu::Buffer {
        let (g, r) = (&plan.grid, plan.source_rect);
        let params = self.storage(&WarpParams {
            w: plan.width as u32,
            h: plan.height as u32,
            nx: g.nx as u32,
            ny: g.ny as u32,
            off_x: g.offset.0 as u32,
            off_y: g.offset.1 as u32,
            step: g.step as u32,
            full_w: plan.source_size.0 as u32,
            full_h: plan.source_size.1 as u32,
            sx: r.x as u32,
            sy: r.y as u32,
            sw: r.width as u32,
            sh: r.height as u32,
            not_finite: NOT_FINITE,
        });
        let source = self.upload(&plan.source);
        let nodes = self.upload(&g.nodes);
        let out = self.buffer(plan.width * plan.height * 3);
        self.kernels().warp.warp.dispatch(
            self,
            enc,
            &[&source, &nodes, &out, &params],
            plan.width * plan.height,
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use amb_engine::buffer::Rect;
    use amb_engine::lens::{
        CameraInput, CameraWork, DEFAULT_STRENGTHS, LensCorrections, WarpPlan, plan_camera,
    };
    use amb_engine::transform::Homography;

    use crate::develop::tests::compare;
    use crate::device::tests::gpu;

    /// Largest difference allowed against the CPU pass (camera RGB around
    /// 0..1, hard edges): the map is interpolated within a few thousandths
    /// of a pixel, in f32. Pixels next to the blank border need no looser
    /// one: both sample the same clamped edge there.
    const TOLERANCE: f32 = 5e-4;

    fn texture(w: usize, h: usize) -> Vec<f32> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                [
                    0.5 + 0.3 * (x / 5.0).sin() * (y / 7.0).cos(),
                    0.4 + 0.3 * ((x + y) / 9.0).sin(),
                    0.3 + 0.2 * (x / 11.0).cos()
                        + if (x as usize / 13) % 2 == 0 { 0.2 } else { 0.0 },
                ]
            })
            .collect()
    }

    fn lens() -> LensCorrections {
        LensCorrections {
            // Leaves blank edges; Remove CA moves red and blue.
            manual_distortion: -40.0,
            auto_ca: true,
            vignette_amount: 30.0,
            ..Default::default()
        }
    }

    /// A mild perspective correction (Transform's map).
    const PERSPECTIVE: Homography = Homography([
        [1.02, 0.01, -2.0],
        [0.0, 1.03, -3.0],
        [0.00004, 0.00002, 1.0],
    ]);

    fn warp_plan(rgb: &[f32], w: usize, h: usize, window: Option<Rect>) -> Box<WarpPlan> {
        let lc = lens();
        let input = CameraInput {
            rgb,
            width: w,
            height: h,
            crop_factor: Some(1.0),
            lc: &lc,
            k: &DEFAULT_STRENGTHS,
            crop: None,
            warp: Some(&PERSPECTIVE),
            window,
        };
        match plan_camera(&input) {
            CameraWork::Warp(p) => p,
            CameraWork::Done(_) => panic!("nothing to resample"),
        }
    }

    fn on_gpu(gpu: &crate::Gpu, plan: &WarpPlan) -> Vec<f32> {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let out = gpu.warp(&mut enc, plan);
        gpu.queue.submit([enc.finish()]);
        gpu.download(&out, plan.width * plan.height * 3)
    }

    #[test]
    fn the_warp_matches_the_cpu() {
        let Some(gpu) = gpu() else { return };
        let (w, h) = (300, 200);
        let rgb = texture(w, h);
        let plan = warp_plan(&rgb, w, h, None);
        let cpu = plan.apply_cpu();
        let ours = on_gpu(&gpu, &plan);
        // The CPU pass on the plan is the engine's pass itself.
        let lc = lens();
        let engine = amb_engine::lens::apply_camera_cropped(
            &rgb,
            w,
            h,
            Some(1.0),
            &lc,
            &DEFAULT_STRENGTHS,
            None,
            Some(&PERSPECTIVE),
        );
        assert_eq!(cpu.rgb, engine.rgb);
        assert_eq!(cpu.blank, engine.blank);
        assert!(plan.blank.is_some(), "the test leaves blank edges");
        assert_eq!(plan.blank, cpu.blank);
        let (max, mean) = compare(&ours, &cpu.rgb);
        eprintln!("warp: max {max:.2e}, mean {mean:.2e}");
        assert!(max < TOLERANCE && mean < 1e-4, "max {max}, mean {mean}");
    }

    #[test]
    fn a_tile_warps_like_the_whole_photo() {
        let Some(gpu) = gpu() else { return };
        let (w, h) = (300, 200);
        let rgb = texture(w, h);
        let whole = on_gpu(&gpu, &warp_plan(&rgb, w, h, None));
        let win = Rect {
            x: 37,
            y: 21,
            width: 101,
            height: 77,
        };
        let plan = warp_plan(&rgb, w, h, Some(win));
        assert!(
            plan.source.len() < rgb.len(),
            "a tile uploads only its part"
        );
        let tile = on_gpu(&gpu, &plan);
        let mut part = Vec::new();
        for y in win.y..win.bottom() {
            part.extend_from_slice(&whole[(y * w + win.x) * 3..(y * w + win.right()) * 3]);
        }
        let (max, _) = compare(&tile, &part);
        assert!(max < 1e-6, "max {max}");
        let cpu = plan.apply_cpu();
        assert_eq!(plan.blank, cpu.blank);
    }
}
