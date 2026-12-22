// SPDX-License-Identifier: GPL-3.0-or-later
//! Full-size renders for export (the editor's Export, Convert raws, `amb
//! render`): on the GPU when there is one and the photo fits, else on the
//! CPU pipeline as before. Any GPU failure falls back to the CPU too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use amb_engine::buffer::Image;
use amb_engine::pipeline::{self, DevelopSettings};
use amb_engine::raw::CameraImage;

use crate::Gpu;

/// A full-size render holds several copies of the photo on the GPU at once
/// (the image, the camera data, a stage's planes): at most this many (11.5 measured
/// with Clarity, Shadows, Dehaze and the raw defaults; a lens warp adds the
/// source photo).
const COPIES: usize = 13;
/// Extra photo-sized buffers (3 floats a pixel each) a stage holds on top of
/// [`COPIES`], counted from its allocations: luminance noise reduction
/// (24 planes) and Defringe Auto (12 floats a pixel).
const LUMINANCE_NR_COPIES: usize = 8;
const DEFRINGE_AUTO_COPIES: usize = 4;

/// The photo-sized buffers a render of `plan` may hold at once.
fn copies(plan: &amb_engine::plan::Plan) -> usize {
    use amb_engine::plan::Step;
    COPIES
        + plan.steps.iter().fold(0, |n, s| match s {
            Step::LuminanceNr(_) => n + LUMINANCE_NR_COPIES,
            Step::Defringe(d) if d.auto => n + DEFRINGE_AUTO_COPIES,
            _ => n,
        })
}

/// One full-size render at a time: two would need twice the memory.
static TURN: Mutex<()> = Mutex::new(());

/// Set once this GPU's device was lost: later renders go straight to the CPU.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Where the last full-size render was made.
static LAST: Mutex<Option<Result<String, String>>> = Mutex::new(None);

/// Where the last full-size render was made: the GPU's name, or why on the
/// CPU; `None` before the first.
pub fn last() -> Option<Result<String, String>> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// [`last`] as a phrase: "on the GPU (name)" or "on the CPU (why)".
pub fn last_where() -> Option<String> {
    last().map(|r| match r {
        Ok(name) => format!("on the GPU ({name})"),
        Err(why) => format!("on the CPU ({why})"),
    })
}

/// The GPU for programs that render without a preview (the CLI, the
/// library's batch jobs), found on first use; `None` without one. A
/// software GPU is not used (it is slower than the CPU).
pub fn shared() -> Option<&'static Gpu> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new(false)).as_ref()
}

/// `img` developed with `develop` at full size: on `gpu` when the photo
/// fits and nothing fails, else on the CPU. Also says where: the GPU's name,
/// or why the CPU.
pub fn render(
    gpu: Option<&Gpu>,
    img: &CameraImage,
    develop: &DevelopSettings,
) -> (Image, Result<String, String>) {
    let (out, how) = match on_gpu(gpu, img, develop) {
        Ok((out, name)) => (out, Ok(name)),
        Err(why) => (pipeline::render(img, develop), Err(why)),
    };
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(how.clone());
    (out, how)
}

fn on_gpu(
    gpu: Option<&Gpu>,
    img: &CameraImage,
    develop: &DevelopSettings,
) -> Result<(Image, String), String> {
    let gpu = gpu.ok_or("no GPU")?;
    if FAILED.load(Ordering::Relaxed) {
        return Err("the GPU failed an earlier full-size render".into());
    }
    // A whole photo at once when it fits; else in tiles that do.
    let fits = (gpu.memory_budget() / (12 * COPIES)).min(gpu.max_pixels());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let pixels = img.width * img.height;
    // The stages that are on decide how many copies it holds: a photo that
    // fits plain may not with luminance noise reduction.
    let whole = if pixels <= fits {
        let plan = amb_engine::plan::plan(img, develop)?;
        (pixels * copies(&plan) <= fits * COPIES).then_some(plan)
    } else {
        None
    };
    let out = match whole {
        Some(plan) => safely(gpu, &plan)?,
        None => tiled(gpu, img, develop, fits)?,
    };
    Ok((out, gpu.name()))
}

/// `plan` rendered on `gpu` for the editor's preview, or why not (the caller
/// then renders on the CPU). Refuses after any GPU failure, and a plan past
/// what one render takes; a lost device turns the GPU off the same way it
/// does for a full-size render.
pub fn preview(gpu: &Gpu, plan: &amb_engine::plan::Plan) -> Result<Image, String> {
    preview_unless(FAILED.load(Ordering::Relaxed), gpu, plan)
}

/// [`preview`], told whether the GPU `failed` earlier.
fn preview_unless(failed: bool, gpu: &Gpu, plan: &amb_engine::plan::Plan) -> Result<Image, String> {
    if failed {
        return Err("the GPU failed an earlier render".into());
    }
    match plan.width.checked_mul(plan.height) {
        Some(n) if n <= gpu.max_pixels() => safely(gpu, plan),
        _ => Err("the picture is too large for the GPU".into()),
    }
}

/// `plan` rendered on `gpu`, or why not. wgpu reports running out of
/// memory, or a lost device, by panicking. Only a lost device turns the GPU
/// off for the session; running out of memory, or a picture with a NaN or
/// infinite pixel, sends this one render to the CPU.
fn safely(gpu: &Gpu, plan: &amb_engine::plan::Plan) -> Result<Image, String> {
    let (out, device_lost) = judge(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || gpu.render(plan),
    )));
    if device_lost {
        FAILED.store(true, Ordering::Relaxed);
    }
    out
}

/// A render's outcome as `safely` sees it: the image or why not, and whether
/// the device itself is gone.
fn judge(out: std::thread::Result<Image>) -> (Result<Image, String>, bool) {
    match out {
        Ok(out) if out.rgb.iter().all(|v| v.is_finite()) => (Ok(out), false),
        Ok(_) => (Err("the GPU's render had invalid pixels".into()), false),
        Err(payload) => {
            let said = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or_default()
                .to_lowercase();
            let lost = said.contains("lost") || said.contains("destroyed");
            (Err("the GPU failed (out of memory?)".into()), lost)
        }
    }
}

/// The smallest tile side tried before giving up on the GPU.
const MIN_TILE: usize = 256;

/// `img` developed in tiles of at most `fits` pixels each (with their
/// margins), as `pipeline::render_region` does on the CPU: the whole-photo
/// measurements (haze, a negative's levels, colour ranges) come from a small
/// copy, and each tile is developed with the margin its filters reach.
fn tiled(
    gpu: &Gpu,
    img: &CameraImage,
    develop: &DevelopSettings,
    fits: usize,
) -> Result<Image, String> {
    use amb_engine::buffer::Rect;
    let (w, h) = pipeline::output_size(img, develop);
    let small = amb_engine::raw::downscale(img, pipeline::GLOBALS_LONG_SIDE);
    let globals = pipeline::measure_globals(img, &small, develop);
    let mut out = Image {
        width: w,
        height: h,
        rgb: vec![0.0; w * h * 3],
    };
    // A square window whose work area (with margins) fits; smaller if not.
    let mut side = ((fits as f64).sqrt() * 0.8) as usize;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        let mut row_height = 0;
        while x < w {
            let window = Rect {
                x,
                y,
                width: side.min(w - x),
                height: side.min(h - y),
            };
            let r = amb_engine::plan::plan_region(img, develop, window, &globals)?;
            // A lens warp reads the part of the photo the tile maps to.
            let source = r.plan.warp.as_ref().map_or(0, |w| w.source.len() / 3);
            if (r.plan.width * r.plan.height).max(source) * copies(&r.plan) > fits * COPIES
                && side > MIN_TILE
            {
                // The margins (or the warp's source) are wider than
                // guessed: smaller tiles, and this row again.
                side = (side * 7 / 10).max(MIN_TILE);
                x = 0;
                row_height = 0;
                continue;
            }
            let part = safely(gpu, &r.plan)?;
            let (win, inside) = (r.window, r.inside);
            for row in 0..win.height {
                let from = ((inside.y + row) * part.width + inside.x) * 3;
                let to = ((win.y + row) * w + win.x) * 3;
                out.rgb[to..to + win.width * 3]
                    .copy_from_slice(&part.rgb[from..from + win.width * 3]);
            }
            row_height = win.height;
            x += win.width;
        }
        y += row_height;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop::tests::{compare, photo, settings};
    use crate::device::tests::gpu;

    #[test]
    fn only_a_lost_device_turns_the_gpu_off() {
        let img = Image {
            width: 1,
            height: 1,
            rgb: vec![f32::NAN; 3],
        };
        let (out, lost) = judge(Ok(img));
        assert!(
            out.is_err() && !lost,
            "a NaN pixel is this render's problem"
        );
        let (out, lost) = judge(Err(Box::new("Out of memory".to_string())));
        assert!(out.is_err() && !lost);
        let (out, lost) = judge(Err(Box::new("Parent device is lost")));
        assert!(out.is_err() && lost);
    }

    #[test]
    fn heavy_stages_count_more_copies() {
        let img = photo(64, 48);
        let n = amb_presets::Value::Number;
        let plain =
            amb_engine::plan::plan(&img, &settings(&[("ColorNoiseReduction", n(0.0))])).unwrap();
        let heavy = amb_engine::plan::plan(
            &img,
            &settings(&[
                ("ColorNoiseReduction", n(0.0)),
                ("LuminanceSmoothing", n(50.0)),
            ]),
        )
        .unwrap();
        assert!(copies(&heavy) >= copies(&plain) + LUMINANCE_NR_COPIES);
    }

    #[test]
    fn a_large_photo_renders_in_tiles_like_the_cpu() {
        let Some(gpu) = gpu() else { return };
        let img = photo(900, 600);
        // Filters with reach, position-dependent effects and a mask, no
        // noise reduction (it measures the noise on each tile, as the CPU's
        // regions do).
        let n = amb_presets::Value::Number;
        let s = settings(&[
            ("ColorNoiseReduction", n(0.0)),
            ("Clarity2012", n(30.0)),
            ("Shadows2012", n(40.0)),
            ("Sharpness", n(40.0)),
            ("PostCropVignetteAmount", n(-40.0)),
            ("GrainAmount", n(30.0)),
            ("amb:Halation", n(60.0)),
        ]);
        // About 40 tiles' worth.
        let out = tiled(&gpu, &img, &s, 900 * 600 / 30).unwrap();
        let cpu = pipeline::render(&img, &s);
        assert_eq!((out.width, out.height), (cpu.width, cpu.height));
        let (max, mean) = compare(&out.rgb, &cpu.rgb);
        eprintln!("tiled: max {max:.2e}, mean {mean:.2e}");
        assert!(max < 5e-3 && mean < 2e-4, "max {max}, mean {mean}");
    }

    #[test]
    fn a_lens_corrected_photo_renders_in_tiles_like_the_cpu() {
        let Some(gpu) = gpu() else { return };
        let img = photo(900, 600);
        let n = amb_presets::Value::Number;
        let s = settings(&[
            ("ColorNoiseReduction", n(0.0)),
            ("Sharpness", n(0.0)),
            ("LensManualDistortionAmount", n(40.0)),
            ("PerspectiveVertical", n(20.0)),
            ("Contrast2012", n(20.0)),
        ]);
        let out = tiled(&gpu, &img, &s, 900 * 600 / 20).unwrap();
        let cpu = pipeline::render(&img, &s);
        let (max, mean) = compare(&out.rgb, &cpu.rgb);
        eprintln!("tiled lens: max {max:.2e}, mean {mean:.2e}");
        assert!(max < 2e-3 && mean < 1e-4, "max {max}, mean {mean}");
    }

    #[test]
    fn tiles_share_the_whole_photo_s_haze() {
        let Some(gpu) = gpu() else { return };
        let img = photo(900, 600);
        let n = amb_presets::Value::Number;
        let s = settings(&[("ColorNoiseReduction", n(0.0)), ("Dehaze", n(40.0))]);
        let out = tiled(&gpu, &img, &s, 900 * 600 / 12).unwrap();
        let cpu = pipeline::render(&img, &s);
        let (max, mean) = compare(&out.rgb, &cpu.rgb);
        eprintln!("tiled dehaze: max {max:.2e}, mean {mean:.2e}");
        // The haze is measured on a small copy, as the CPU's regions do.
        assert!(max < 3e-2 && mean < 3e-3, "max {max}, mean {mean}");
    }

    #[test]
    fn a_preview_past_the_gpu_s_size_or_after_a_failure_is_an_error() {
        let Some(gpu) = gpu() else { return };
        let img = photo(64, 48);
        let mut plan = amb_engine::plan::plan(&img, &settings(&[])).unwrap();
        assert!(preview(&gpu, &plan).is_ok());
        // Past max_pixels, or a product that overflows: refused before render.
        let width = plan.width;
        plan.width = gpu.max_pixels() / plan.height + 1;
        assert!(preview(&gpu, &plan).unwrap_err().contains("too large"));
        plan.width = usize::MAX;
        assert!(preview(&gpu, &plan).unwrap_err().contains("too large"));
        assert!(
            !FAILED.load(Ordering::Relaxed),
            "a size refusal is not a failure"
        );
        // After a failure the GPU is not asked again. (Not through `FAILED`:
        // the other tests' renders read it.)
        plan.width = width;
        let refused = preview_unless(true, &gpu, &plan);
        assert!(refused.unwrap_err().contains("earlier"));
    }

    #[test]
    fn falls_back_to_the_cpu_without_a_gpu() {
        let img = photo(64, 48);
        let s = settings(&[]);
        let (out, how) = render(None, &img, &s);
        assert_eq!(how, Err("no GPU".into()));
        let cpu = pipeline::render(&img, &s);
        assert_eq!(out.rgb, cpu.rgb);
    }

    #[test]
    fn a_full_size_render_matches_the_cpu() {
        let Some(gpu) = gpu() else { return };
        // The defaults a raw gets (sharpening, colour noise reduction) and
        // local stages, on a photo larger than the other tests'.
        let img = photo(1200, 800);
        let s = settings(&[
            ("Clarity2012", amb_presets::Value::Number(30.0)),
            ("Shadows2012", amb_presets::Value::Number(40.0)),
            ("Dehaze", amb_presets::Value::Number(20.0)),
        ]);
        let before = gpu.allocated();
        let (out, how) = render(Some(&gpu), &img, &s);
        assert!(how.is_ok(), "{how:?}");
        let copies = (gpu.allocated() - before) as f64 / (img.width * img.height * 12) as f64;
        eprintln!("GPU memory: {copies:.1} copies of the photo");
        assert!(copies <= COPIES as f64, "{copies:.1} copies");
        let cpu = pipeline::render(&img, &s);
        assert_eq!((out.width, out.height), (cpu.width, cpu.height));
        let (max, mean) = compare(&out.rgb, &cpu.rgb);
        assert!(max < 2e-3 && mean < 1e-4, "max {max}, mean {mean}");
    }
}
