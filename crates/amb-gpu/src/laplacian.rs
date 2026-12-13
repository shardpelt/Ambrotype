// SPDX-License-Identifier: GPL-3.0-or-later
//! Texture and Clarity on the GPU: the fine levels of the local Laplacian
//! filter here, the coarse ones on the CPU from the picture's means over a
//! small grid ([`LocalPlan::coarse_from`]), as Dehaze measures its haze.

use amb_engine::local::laplacian::{REFERENCE_STEP, half};
use amb_engine::local::{LocalPlan, MAX_LIGHT};
use bytemuck::{Pod, Zeroable};

use crate::device::{Gpu, Kernel};
use crate::local::Planes;

/// References per pass: one for each component of a `vec4`.
const BATCH: usize = 4;

/// Pixels per entry of the range kernel.
const RANGE_BLOCK: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct LapParams {
    w: u32,
    h: u32,
    cw: u32,
    ch: u32,
    sigma: f32,
    first: f32,
    step: f32,
    strength: f32,
    level: u32,
    floor_light: f32,
    max_light: f32,
    x0: u32,
    y0: u32,
    full_w: f32,
    full_h: f32,
    cells_x: f32,
    cells_y: f32,
    grid_w: u32,
    grid_h: u32,
    limited: u32,
    dark: [f32; 2],
    bright: [f32; 2],
    lum: [f32; 3],
}

pub(crate) struct LaplacianKernels {
    light: Kernel,
    range: Kernel,
    log: Kernel,
    down: Kernel,
    down4: Kernel,
    down_remap: Kernel,
    sum: Kernel,
    add_up: Kernel,
    fade: Kernel,
    apply: Kernel,
}

impl LaplacianKernels {
    pub(crate) fn new(gpu: &Gpu, common: &str) -> LaplacianKernels {
        let source = format!("{common}\n{}", include_str!("shaders/laplacian.wgsl"));
        // Bindings: in_a, in_b, in_c, out, parameters.
        const LAYOUT: &[bool] = &[true, true, true, false, true];
        let k = |entry: &str| Kernel::new(gpu, entry, &source, entry, LAYOUT);
        LaplacianKernels {
            light: k("lap_light"),
            range: k("lap_range"),
            log: k("lap_log"),
            down: k("lap_down"),
            down4: k("lap_down4"),
            down_remap: k("lap_down_remap"),
            sum: k("lap_sum"),
            add_up: k("lap_add_up"),
            fade: k("lap_fade"),
            apply: k("lap_apply"),
        }
    }
}

/// One level's size and the next coarser one's, as parameters.
fn sized(p: LapParams, (w, h): (usize, usize)) -> LapParams {
    LapParams {
        w: w as u32,
        h: h as u32,
        cw: half(w) as u32,
        ch: half(h) as u32,
        ..p
    }
}

/// The filter being recorded.
struct Run<'a> {
    gpu: &'a Gpu,
    enc: &'a mut wgpu::CommandEncoder,
    /// Stand-ins for the inputs a kernel doesn't use.
    unused: wgpu::Buffer,
}

impl<'a> Run<'a> {
    fn k(&self) -> &'a LaplacianKernels {
        let gpu: &'a Gpu = self.gpu;
        &gpu.kernels().laplacian
    }

    fn run(
        &mut self,
        kernel: &Kernel,
        p: LapParams,
        inputs: &[&wgpu::Buffer],
        out: &wgpu::Buffer,
        items: usize,
    ) {
        let params = self.gpu.storage(&p);
        let at = |i: usize| inputs.get(i).copied().unwrap_or(&self.unused);
        let buffers = [at(0), at(1), at(2), out, &params];
        kernel.dispatch(self.gpu, self.enc, &buffers, items);
    }

    /// The fine levels' change of `u` (stops, between `lo` and `hi`).
    fn fine(
        &mut self,
        u: &wgpu::Buffer,
        size: (usize, usize),
        (lo, hi): (f32, f32),
        plan: &LocalPlan,
        p: LapParams,
    ) -> wgpu::Buffer {
        let k = self.k();
        let wanted = plan.fine.iter().map(|r| r.strength.len()).max();
        // As the CPU stops where a side is down to one pixel.
        let room = (usize::BITS - size.0.max(size.1).leading_zeros()) as usize;
        let levels = wanted.unwrap_or(0).min(room);
        if levels == 0 {
            return self.gpu.buffer(size.0 * size.1);
        }
        let sizes: Vec<(usize, usize)> =
            std::iter::successors(Some(size), |&(w, h)| Some((half(w), half(h))))
                .take(levels + 1)
                .collect();
        let count = |k: usize| sizes[k].0 * sizes[k].1;
        // The picture's Gaussian pyramid, and the remapped pictures'
        // pyramids (which start at level 1).
        let mut gauss = vec![u.clone()];
        for i in 1..levels {
            let next = self.gpu.buffer(count(i));
            self.run(
                &k.down,
                sized(p, sizes[i - 1]),
                &[&gauss[i - 1]],
                &next,
                count(i),
            );
            gauss.push(next);
        }
        let remapped: Vec<wgpu::Buffer> = (1..=levels)
            .map(|i| self.gpu.buffer(count(i) * BATCH))
            .collect();
        let floor = plan.floor.log2();
        let index = |v: f32| (v - floor) / REFERENCE_STEP;
        let (start, end) = (index(lo).floor() as i32, index(hi).ceil() as i32);
        let change = self.gpu.buffer(count(0));
        for remap in &plan.fine {
            let levels = levels.min(remap.strength.len());
            let sums: Vec<wgpu::Buffer> = (0..levels).map(|i| self.gpu.buffer(count(i))).collect();
            for first in (start..=end).step_by(BATCH) {
                let p = LapParams {
                    sigma: remap.sigma.max(1e-3),
                    first: floor + first as f32 * REFERENCE_STEP,
                    step: REFERENCE_STEP,
                    bright: remap.bright,
                    ..p
                };
                for i in 1..=levels {
                    let p = sized(p, sizes[i - 1]);
                    let (kernel, src) = match i {
                        1 => (&k.down_remap, u),
                        _ => (&k.down4, &remapped[i - 2]),
                    };
                    self.run(kernel, p, &[src], &remapped[i - 1], count(i));
                }
                for (i, (sum, &strength)) in sums.iter().zip(&remap.strength).enumerate() {
                    if strength == 0.0 {
                        continue;
                    }
                    let p = LapParams {
                        strength,
                        level: i as u32,
                        ..sized(p, sizes[i])
                    };
                    let here = if i == 0 {
                        self.unused.clone()
                    } else {
                        remapped[i - 1].clone()
                    };
                    self.run(&k.sum, p, &[&gauss[i], &here, &remapped[i]], sum, count(i));
                }
            }
            for i in (0..levels - 1).rev() {
                let (p, from) = (sized(p, sizes[i]), &sums[i + 1]);
                self.run(&k.add_up, p, &[from], &sums[i], count(i));
            }
            let p = LapParams {
                dark: remap.dark,
                ..p
            };
            self.run(&k.fade, p, &[u, &sums[0]], &change, count(0));
        }
        change
    }
}

/// Texture and Clarity on `img` (`w × h` RGB).
pub(crate) fn local_contrast(
    gpu: &Gpu,
    enc: &mut wgpu::CommandEncoder,
    img: &wgpu::Buffer,
    (w, h): (usize, usize),
    plan: &LocalPlan,
) {
    let n = w * h;
    let p = LapParams {
        floor_light: plan.floor,
        max_light: MAX_LIGHT,
        lum: amb_engine::buffer::luminance_weights(),
        ..sized(LapParams::default(), (w, h))
    };
    let mut run = Run {
        gpu,
        enc,
        // As large as a `vec4`, the widest element a kernel reads.
        unused: gpu.buffer(BATCH),
    };
    let k = run.k();
    let light = gpu.buffer(n);
    run.run(&k.light, p, &[img], &light, n);
    let blocks = n.div_ceil(RANGE_BLOCK);
    let range = gpu.buffer(2 * blocks);
    run.run(&k.range, p, &[&light], &range, blocks);
    let measure = plan.given.is_none() && !plan.coarse.is_empty();
    let means =
        measure.then(|| Planes::new(gpu, run.enc).block_means(&light, w, h, 1 << plan.split));
    let u = gpu.buffer(n);
    run.run(&k.log, p, &[&light], &u, n);

    // What the CPU needs: how dark and how bright it gets, and the grid.
    gpu.flush(run.enc);
    let (lo, hi) = gpu
        .download(&range, 2 * blocks)
        .chunks_exact(2)
        .fold((f32::INFINITY, 0.0f32), |(a, b), c| {
            (a.min(c[0]), b.max(c[1]))
        });
    let stops = |y: f32| (y + plan.floor).log2();
    let measured = means.map(|b| {
        let (gw, gh) = plan.grid();
        plan.coarse_from(&gpu.download(&b, gw * gh), gw, gh)
    });
    let coarse = plan.given.as_ref().or(measured.as_ref());

    let change = run.fine(&u, (w, h), (stops(lo), stops(hi)), plan, p);
    let grid = coarse.map_or_else(|| gpu.buffer(1), |c| gpu.upload(&c.stops));
    let p = LapParams {
        x0: plan.tile.x as u32,
        y0: plan.tile.y as u32,
        full_w: plan.tile.full_width as f32,
        full_h: plan.tile.full_height as f32,
        cells_x: coarse.map_or(0.0, |c| c.cells[0]),
        cells_y: coarse.map_or(0.0, |c| c.cells[1]),
        grid_w: coarse.map_or(0, |c| c.width as u32),
        grid_h: coarse.map_or(0, |c| c.height as u32),
        limited: plan.limit as u32,
        dark: plan.coarse_dark(),
        ..p
    };
    run.run(&k.apply, p, &[&change, &grid], img, n);
}
