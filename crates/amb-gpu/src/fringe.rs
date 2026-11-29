// SPDX-License-Identifier: GPL-3.0-or-later
//! Defringe and filling the edges a lens correction leaves, on the GPU,
//! from the plan's [`DefringePlan`] and [`BlankFill`]: the same radius,
//! bands and grey the engine's own code uses, run as kernels.

use amb_engine::color::OkLab;
use amb_engine::lens::{BlankFill, DefringePlan};
use bytemuck::{Pod, Zeroable};

use crate::device::{Gpu, Kernel};

/// The smallest image Defringe works on (as the CPU's passes).
const MIN_SIZE: usize = 3;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FringeParams {
    w: u32,
    h: u32,
    n: u32,
    radius: u32,
    to_lms: [f32; 9],
    from_lms: [f32; 9],
    m2: [f32; 9],
    m2_inv: [f32; 9],
    purple: [f32; 3],
    green: [f32; 3],
    contrast: [f32; 2],
    hues: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlankParams {
    value: f32,
}

pub(crate) struct FringeKernels {
    lab: Kernel,
    range_h: Kernel,
    manual: Kernel,
    edge: Kernel,
    blur_h: Kernel,
    auto: Kernel,
    blank: Kernel,
}

impl FringeKernels {
    pub(crate) fn new(gpu: &Gpu, common: &str) -> FringeKernels {
        let fringe = format!(
            "{common}\n// ---- fringe\n{}",
            include_str!("shaders/fringe.wgsl")
        );
        // Bindings: image, parameters, OkLab planes, window range, Auto's
        // edge planes, their row blur.
        const FRINGE: &[bool] = &[false, true, false, false, false, false];
        let k = |entry: &str| Kernel::new(gpu, entry, &fringe, entry, FRINGE);
        let blank = format!(
            "{common}\n// ---- blank\n{}",
            include_str!("shaders/blank.wgsl")
        );
        FringeKernels {
            lab: k("df_lab"),
            range_h: k("df_range_h"),
            manual: k("df_manual"),
            edge: k("df_edge"),
            blur_h: k("df_blur_h"),
            auto: k("df_auto"),
            // Bindings: image, size, blank bits, parameters.
            blank: Kernel::new(
                gpu,
                "blank_fill",
                &blank,
                "blank_fill",
                &[false, true, true, true],
            ),
        }
    }
}

fn flat(m: &[[f32; 3]; 3]) -> [f32; 9] {
    std::array::from_fn(|i| m[i / 3][i % 3])
}

impl Gpu {
    /// Defringe on the image `img` (`w × h`): the Purple/Green pass, then
    /// Auto, each as the CPU's pass does it.
    pub(crate) fn defringe_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        (w, h): (usize, usize),
        plan: &DefringePlan,
    ) {
        if w < MIN_SIZE || h < MIN_SIZE || !(plan.manual || plan.auto) {
            return;
        }
        let n = w * h;
        let [to_lms, from_lms, m2, m2_inv] = OkLab::new().matrices();
        let params = self.storage(&FringeParams {
            w: w as u32,
            h: h as u32,
            n: n as u32,
            radius: plan.radius as u32,
            to_lms: flat(&to_lms),
            from_lms: flat(&from_lms),
            m2: flat(&m2),
            m2_inv: flat(&m2_inv),
            purple: plan.purple.into(),
            green: plan.green.into(),
            contrast: plan.contrast.into(),
            hues: [
                plan.fringe_hues[0].0,
                plan.fringe_hues[0].1,
                plan.fringe_hues[1].0,
                plan.fringe_hues[1].1,
            ],
        });
        let k = &self.kernels().fringe;
        let lab = self.buffer(n * 3);
        let range = self.buffer(n * 2);
        // Auto's planes only when it runs.
        let (edge, blur) = if plan.auto {
            (self.buffer(n * 4), self.buffer(n * 3))
        } else {
            (self.buffer(1), self.buffer(1))
        };
        let b = [img, &params, &lab, &range, &edge, &blur];
        if plan.manual {
            k.lab.dispatch(self, enc, &b, n);
            k.range_h.dispatch(self, enc, &b, n);
            k.manual.dispatch(self, enc, &b, n);
        }
        if plan.auto {
            // Measured on what the manual pass left.
            k.lab.dispatch(self, enc, &b, n);
            k.range_h.dispatch(self, enc, &b, n);
            k.edge.dispatch(self, enc, &b, n);
            k.blur_h.dispatch(self, enc, &b, n);
            k.auto.dispatch(self, enc, &b, n);
        }
    }

    /// Paint the flagged pixels of `img` (`n` of them) with the fill grey.
    pub(crate) fn blank_fill_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        fill: &BlankFill,
    ) {
        let mut words = vec![0u32; n.div_ceil(32).max(1)];
        for (i, _) in fill.blank.iter().enumerate().take(n).filter(|(_, b)| **b) {
            words[i / 32] |= 1 << (i % 32);
        }
        // The words travel as the floats with the same bits (the upload
        // takes floats).
        let words: Vec<f32> = words.iter().map(|w| f32::from_bits(*w)).collect();
        let bits = self.upload(&words);
        let params = self.storage(&BlankParams {
            value: fill.value(),
        });
        let k = &self.kernels().fringe.blank;
        k.dispatch(self, enc, &[img, size, &bits, &params], n);
    }
}

#[cfg(test)]
mod tests {
    use amb_engine::buffer::{Image, Tile};
    use amb_engine::lens::{BlankFill, DEFAULT_STRENGTHS, Defringe, DefringePlan, LensStrengths};

    use crate::develop::tests::compare;
    use crate::device::tests::gpu;

    /// Largest difference allowed against the CPU's Defringe (scene-linear
    /// values around 0..1). The kernels do the same maths in f32; the CPU
    /// sums windows with running sums and takes cube roots and angles with
    /// its own libm, so the two differ in the last bits of OkLab, and
    /// those carry through the box blurs and the hue weights.
    const DEFRINGE_TOLERANCE: f32 = 1e-4;
    /// The fill is a copy of one number.
    const FILL_TOLERANCE: f32 = 0.0;

    /// Hard edges between light and dark blocks, with a purple or green
    /// line along each, on a gradient: what Defringe is for.
    fn fringed(w: usize, h: usize) -> Image {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let light = ((x / 12) + (y / 9)) % 2 == 0;
                let base = if light { 0.7 } else { 0.04 };
                let g = 1.0 + 0.2 * (x as f32 / 17.0).sin() * (y as f32 / 11.0).cos();
                let mut c = [base * g, base * g * 0.95, base * g * 0.9];
                // The line on the dark side of a vertical edge.
                if !light && matches!(x % 12, 0 | 1) {
                    c = [0.35, 0.08, 0.45];
                }
                // And a green one along the horizontal edges.
                if !light && y % 9 == 0 {
                    c = [0.05, 0.3, 0.08];
                }
                rgb.extend_from_slice(&c);
            }
        }
        Image {
            width: w,
            height: h,
            rgb,
        }
    }

    fn defringe_case(name: &str, d: &Defringe, tile: Option<Tile>) {
        let (w, h) = (96, 72);
        let tile = tile.unwrap_or(Tile::whole(w, h));
        let k: LensStrengths = DEFAULT_STRENGTHS;
        let plan = DefringePlan::new(d, &k, &tile);
        let original = fringed(w, h);
        let mut cpu = original.clone();
        plan.apply_cpu(&mut cpu);
        let changed = compare(&cpu.rgb, &original.rgb).0;
        assert!(changed > 1e-2, "{name}: the test leaves the image alone");
        let Some(gpu) = gpu() else { return };

        let img = gpu.upload(&original.rgb);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        gpu.defringe_step(&mut enc, &img, (w, h), &plan);
        gpu.queue.submit([enc.finish()]);
        let ours = gpu.download(&img, w * h * 3);
        let (max, mean) = compare(&ours, &cpu.rgb);
        eprintln!(
            "defringe {name} (radius {}): max {max:.2e}, mean {mean:.2e}",
            plan.radius
        );
        assert!(
            max < DEFRINGE_TOLERANCE && mean < 1e-5,
            "{name}: max {max}, mean {mean}"
        );
    }

    fn sliders(amount: f64) -> Defringe {
        Defringe {
            purple_amount: amount,
            green_amount: amount,
            // Wide bands, so the lines fall inside them.
            purple_hue_lo: 0.0,
            purple_hue_hi: 100.0,
            green_hue_lo: 0.0,
            green_hue_hi: 100.0,
            ..Default::default()
        }
    }

    /// A full-size output's tile, so the radius is the 24 MP one.
    fn big() -> Option<Tile> {
        Some(Tile {
            x: 0,
            y: 0,
            full_width: 6000,
            full_height: 4000,
        })
    }

    #[test]
    fn the_sliders_match_the_cpu() {
        defringe_case("sliders", &sliders(12.0), None);
        defringe_case("sliders, wide", &sliders(20.0), big());
        defringe_case(
            "sliders, one colour",
            &Defringe {
                purple_amount: 8.0,
                ..Default::default()
            },
            big(),
        );
    }

    #[test]
    fn auto_matches_the_cpu() {
        let auto = Defringe {
            auto: true,
            ..Default::default()
        };
        defringe_case("auto", &auto, None);
        defringe_case("auto, wide", &auto, big());
    }

    #[test]
    fn auto_after_the_sliders_matches_the_cpu() {
        let both = Defringe {
            auto: true,
            ..sliders(10.0)
        };
        defringe_case("sliders and auto", &both, big());
    }

    #[test]
    fn the_edges_are_filled_like_the_cpu() {
        // Not a multiple of 32 pixels, with runs across word borders.
        let (w, h) = (45, 37);
        let blank: Vec<bool> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                x < 4 || y < 3 || x + y > 70 || (x * 7 + y * 3) % 11 == 0
            })
            .collect();
        assert!(blank.iter().any(|b| *b) && blank.iter().any(|b| !*b));
        let k = LensStrengths {
            blank_fill: 0.8,
            ..DEFAULT_STRENGTHS
        };
        let fill = BlankFill::new(blank, k);
        let original = fringed(w, h);
        let mut cpu = original.clone();
        fill.apply_cpu(&mut cpu);
        assert!(compare(&cpu.rgb, &original.rgb).0 > 0.1);
        let Some(gpu) = gpu() else { return };

        let img = gpu.upload(&original.rgb);
        let size = gpu.upload(&[0.0; 4]);
        // The size buffer holds (width, height, pixels, lut size) as u32.
        let size_words = [w as u32, h as u32, (w * h) as u32, 0];
        gpu.queue
            .write_buffer(&size, 0, bytemuck::cast_slice(&size_words));
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        gpu.blank_fill_step(&mut enc, &img, &size, w * h, &fill);
        gpu.queue.submit([enc.finish()]);
        let ours = gpu.download(&img, w * h * 3);
        let (max, _) = compare(&ours, &cpu.rgb);
        eprintln!("blank fill: max {max:.2e}");
        assert!(max <= FILL_TOLERANCE, "max {max}");
    }
}
