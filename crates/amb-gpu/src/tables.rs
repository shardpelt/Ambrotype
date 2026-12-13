// SPDX-License-Identifier: GPL-3.0-or-later
//! The table stages on the GPU: a `.cube` LUT, highlight roll-off, Point
//! Color's swatches and a camera profile's hue/sat and look tables and its
//! tone curve. Tables sit in one storage buffer (not 3D textures), so the lookups are the CPU's own, interpolated
//! the same way.

use amb_engine::plan::{LutPlan, ProfileTablesPlan};
use amb_engine::point_color::PointColors;
use amb_engine::profile::{HsvTable, ToneCurve};
use amb_engine::rolloff;
use bytemuck::{Pod, Zeroable};

use crate::device::{Gpu, Kernel};

/// Marks a table that isn't there.
const NONE: u32 = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TableDesc {
    hues: u32,
    sats: u32,
    vals: u32,
    srgb: u32,
    at: u32,
}

const NO_TABLE: TableDesc = TableDesc {
    hues: 0,
    sats: 0,
    vals: 0,
    srgb: 0,
    at: NONE,
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TableParams {
    lut_amount: f32,
    one_d_len: u32,
    three_d_at: u32,
    three_d_size: u32,
    to_srgb: [f32; 9],
    to_pro: [f32; 9],
    domain_1d: [f32; 6],
    domain_3d: [f32; 6],
    ro_amount: f32,
    ro_knee: f32,
    ro_ceiling: f32,
    ro_fade: f32,
    lum: [f32; 3],
    hue_sat: TableDesc,
    look: TableDesc,
    gain_before: f32,
    gain_after: f32,
    tint: u32,
    tint_take: [f32; 3],
    tint_toe: f32,
}

impl TableParams {
    fn none() -> TableParams {
        let mut p: TableParams = Zeroable::zeroed();
        p.hue_sat = NO_TABLE;
        p.look = NO_TABLE;
        p.lum = amb_engine::buffer::luminance_weights();
        p
    }
}

pub(crate) struct TableKernels {
    lut: Kernel,
    rolloff: Kernel,
    profile_tables: Kernel,
    profile_curve: Kernel,
    point_color: Kernel,
}

impl TableKernels {
    pub(crate) fn new(gpu: &Gpu, common: &str) -> TableKernels {
        let src = format!("{common}\n{}", include_str!("shaders/tables.wgsl"));
        // Bindings: image, size, parameters, tables.
        const BINDINGS: &[bool] = &[false, true, true, true];
        let k = |entry: &str| Kernel::new(gpu, entry, &src, entry, BINDINGS);
        TableKernels {
            lut: k("lut"),
            rolloff: k("rolloff"),
            profile_tables: k("profile_tables"),
            profile_curve: k("profile_curve"),
            point_color: k("point_color"),
        }
    }
}

fn flat(m: &[[f32; 3]; 3]) -> [f32; 9] {
    std::array::from_fn(|i| m[i / 3][i % 3])
}

fn domain(d: &[[f32; 3]; 2]) -> [f32; 6] {
    std::array::from_fn(|i| d[i / 3][i % 3])
}

/// Add `t` to `floats` and say where and how it is shaped.
fn place(floats: &mut Vec<f32>, t: &Option<HsvTable>) -> TableDesc {
    let Some(t) = t else { return NO_TABLE };
    let at = floats.len() as u32;
    floats.extend(t.data.iter().flatten());
    TableDesc {
        hues: t.hues as u32,
        sats: t.sats as u32,
        vals: t.vals as u32,
        srgb: t.srgb_values as u32,
        at,
    }
}

impl Gpu {
    /// A `.cube` LUT on the image `img` of `n` pixels (`size`: the stage's
    /// image size buffer).
    pub(crate) fn lut_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        plan: &LutPlan,
    ) {
        let t = &plan.tables;
        let mut floats = t.one_d.clone();
        let three_d_at = floats.len() as u32;
        floats.extend_from_slice(&t.three_d);
        let mut p = TableParams::none();
        p.lut_amount = plan.amount;
        p.one_d_len = (t.one_d.len() / 3) as u32;
        p.three_d_at = three_d_at;
        p.three_d_size = t.size_3d as u32;
        p.to_srgb = flat(&plan.to_srgb);
        p.to_pro = flat(&plan.to_pro);
        p.domain_1d = domain(&t.domain_1d);
        p.domain_3d = domain(&t.domain_3d);
        self.table_kernel(&self.kernels().tables.lut, enc, (img, size, n), &p, floats);
    }

    /// Highlight roll-off at `amount` 0..100.
    pub(crate) fn rolloff_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        amount: f64,
    ) {
        let Some(r) = rolloff::numbers(amount) else {
            return;
        };
        let mut p = TableParams::none();
        p.ro_amount = r.amount;
        p.ro_knee = r.knee;
        p.ro_ceiling = r.ceiling;
        p.ro_fade = r.fade;
        let k = &self.kernels().tables.rolloff;
        self.table_kernel(k, enc, (img, size, n), &p, Vec::new());
    }

    /// A camera profile's tables, the Exposure gain around the look table
    /// and the shadow tint.
    pub(crate) fn profile_tables_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        plan: &ProfileTablesPlan,
    ) {
        let mut floats = Vec::new();
        let mut p = TableParams::none();
        p.hue_sat = place(&mut floats, &plan.hue_sat_map);
        p.look = place(&mut floats, &plan.look_table);
        p.gain_before = plan.gain_before_look;
        p.gain_after = plan.gain_after_look;
        if let Some((take, toe)) = plan.shadow_tint {
            p.tint = 1;
            p.tint_take = take;
            p.tint_toe = toe;
        }
        let k = &self.kernels().tables.profile_tables;
        self.table_kernel(k, enc, (img, size, n), &p, floats);
    }

    /// A camera profile's tone curve, hue-preserving.
    pub(crate) fn profile_curve_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        curve: &ToneCurve,
    ) {
        let k = &self.kernels().tables.profile_curve;
        let floats = curve.table().to_vec();
        self.table_kernel(k, enc, (img, size, n), &TableParams::none(), floats);
    }

    /// Point Color's swatches, their numbers as the tables.
    pub(crate) fn point_color_step(
        &self,
        enc: &mut wgpu::CommandEncoder,
        img: &wgpu::Buffer,
        size: &wgpu::Buffer,
        n: usize,
        colors: &PointColors,
    ) {
        let k = &self.kernels().tables.point_color;
        let params = &TableParams::none();
        self.table_kernel(k, enc, (img, size, n), params, colors.numbers());
    }

    fn table_kernel(
        &self,
        kernel: &Kernel,
        enc: &mut wgpu::CommandEncoder,
        (img, size, n): (&wgpu::Buffer, &wgpu::Buffer, usize),
        params: &TableParams,
        mut floats: Vec<f32>,
    ) {
        if floats.is_empty() {
            floats.push(0.0);
        }
        let params = self.storage(params);
        let tables = self.upload(&floats);
        kernel.dispatch(self, enc, &[img, size, &params, &tables], n);
    }
}

#[cfg(test)]
mod tests {
    use amb_engine::pipeline;
    use amb_presets::Value;

    use crate::develop::tests::{check, compare, n, photo, pixel_stages, settings};

    #[test]
    fn highlight_roll_off() {
        for amount in [60.0, 100.0] {
            // Exposure pushes the highlights over the knee.
            let tags = pixel_stages(&[
                ("Exposure2012", n(2.5)),
                ("amb:HighlightRolloff", n(amount)),
            ]);
            check("roll-off", &tags);
            let img = photo(160, 120);
            let with = pipeline::render(&img, &settings(&tags));
            let without = pipeline::render(&img, &settings(&tags[..3]));
            assert!(compare(&with.rgb, &without.rgb).1 > 1e-3);
        }
    }

    #[test]
    fn point_color() {
        let ramps = "0, .33, .67, 1, 0, .5, .86, 1, 0, .31, .67, 1";
        let swatch = |s: &str| Value::Text(format!("{s}, {ramps}"));
        let tags = pixel_stages(&[(
            "PointColors",
            Value::Seq(vec![
                swatch("0.2, .7, .2, .6, -.8, .5, 1"),
                swatch("2.1, .7, .4, -.5, .4, -.6, .8"),
                swatch("4.2, .7, .1, .3, 0, .4, .5"),
            ]),
        )]);
        check("point colour", &tags);
        let img = photo(160, 120);
        let with = pipeline::render(&img, &settings(&tags));
        let without = pipeline::render(&img, &settings(&tags[..tags.len() - 1]));
        assert!(compare(&with.rgb, &without.rgb).1 > 1e-2);
    }

    /// Colours around 0..1 and beyond it, with ties between channels (greys,
    /// two equal channels), for the hue-preserving curve's sort.
    fn curve_probe() -> Vec<f32> {
        let mut rgb = Vec::new();
        for i in 0..2000 {
            let v = i as f32 / 1000.0;
            let c = [v, (v * 0.6 + 0.01) % 1.3, ((v * 3.0).sin().abs() * v) % 1.2];
            rgb.extend_from_slice(&c);
            rgb.extend_from_slice(&[c[1], c[1], c[0]]);
            rgb.extend_from_slice(&[c[0]; 3]);
        }
        rgb
    }

    #[test]
    fn a_profile_tone_curve_matches_the_cpu() {
        use amb_engine::profile::ToneCurve;
        let curve = ToneCurve::from_points(&[0.0, 0.0, 0.05, 0.2, 0.18, 0.5, 0.6, 0.85, 1.0, 1.0])
            .expect("a valid curve");
        let rgb = curve_probe();
        let mut cpu = rgb.clone();
        curve.apply_image(&mut cpu);
        assert!(compare(&cpu, &rgb).0 > 0.1, "the curve does something");
        let Some(gpu) = crate::device::tests::gpu() else {
            return;
        };
        let n = rgb.len() / 3;
        let img = gpu.upload(&rgb);
        let size = gpu.upload(&[0.0; 4]);
        let words = [n as u32, 1, n as u32, 0];
        gpu.queue
            .write_buffer(&size, 0, bytemuck::cast_slice(&words));
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        gpu.profile_curve_step(&mut enc, &img, &size, n, &curve);
        gpu.queue.submit([enc.finish()]);
        let ours = gpu.download(&img, rgb.len());
        let (max, mean) = compare(&ours, &cpu);
        eprintln!("profile curve: max {max:.2e}, mean {mean:.2e}");
        assert!(max < 1e-6, "max {max}, mean {mean}");
    }

    #[test]
    fn a_lut_with_a_shaper_and_a_domain() {
        // A 1D shaper and a 3D table over a domain narrower than 0..1.
        let path = std::env::temp_dir().join(format!("amb-gpu-lut2-{}.cube", std::process::id()));
        let mut text = String::from(
            "LUT_1D_SIZE 3\nLUT_3D_SIZE 3\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 0.9 1.0 0.8\n",
        );
        for v in [0.0, 0.7, 1.0] {
            text += &format!("{v} {v} {v}\n");
        }
        for b in 0..3 {
            for g in 0..3 {
                for r in 0..3 {
                    let (r, g, b) = (r as f32 / 2.0, g as f32 / 2.0, b as f32 / 2.0);
                    text += &format!("{} {} {}\n", 0.1 + b * 0.8, r * 0.9, 1.0 - g * 0.7);
                }
            }
        }
        std::fs::write(&path, text).unwrap();
        for amount in [100.0, 35.0] {
            check(
                "lut, shaper and domain",
                &pixel_stages(&[
                    ("Contrast2012", n(10.0)),
                    ("amb:LUT", Value::Text(path.display().to_string())),
                    ("amb:LUTAmount", n(amount)),
                ]),
            );
        }
        let _ = std::fs::remove_file(&path);
    }
}
