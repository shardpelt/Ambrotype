// SPDX-License-Identifier: GPL-3.0-or-later
//! Effect plugins: looks rendered with the photo (docs/ai/plugins.md).
//!
//! An effect exports `amb_effect(info_ptr, info_len, px_ptr, n) -> i64`: it
//! changes `n` floats (RGB, sRGB-encoded 0–1) at `px_ptr` in place, given
//! the [`amb_plugin_sdk::Effect`] JSON at `info_ptr` (with `width` and
//! `height`), and returns 0 or an error message packed as `(ptr << 32) | len`.
//!
//! - A **colour** effect is asked once for a 33³ grid of colours; the result
//!   becomes a colour table the engine applies like a `.cube` LUT, so it
//!   costs nothing per render.
//! - A **pixel** effect gets the image, in strips of rows that overlap by
//!   the manifest's `margin`, each in a fresh instance (so the memory cap,
//!   [`strip_memory`], holds for any photo size).

use crate::{FUEL, HostState, MEMORY, Plugin, TOO_LONG, instantiate, pass, trap};
use serde_json::{Map, Value};
use wasmi::Store;

/// Points per side of a colour effect's table.
pub const GRID: usize = 33;
/// Instructions per colour of the table, and per pixel.
const FUEL_PER_POINT: u64 = 20_000;
const FUEL_PER_PIXEL: u64 = 2_000;
/// What the pixel effects of one render may spend together, in budgets of one.
const RENDER_BUDGETS: u64 = 4;
/// Why an effect after that failed.
const USED_UP: &str = "the photo's other effects used up the time there is for effects";
/// Floats per strip (16 MB, well under the memory cap).
const STRIP_FLOATS: usize = 4 << 20;
/// Bytes of a pixel (three `f32`).
const PIXEL_BYTES: usize = 12;
/// The most input one strip may be, its overlap counted.
const MAX_STRIP_BYTES: usize = 64 << 20;
/// The most memory a pixel effect's instance may use.
const MAX_STRIP_MEMORY: usize = 256 << 20;

/// Rows a strip keeps (without its overlap): what memory allows, but at
/// least `4 × margin` so a big margin doesn't make one-row strips that
/// each redo the overlap.
fn strip_rows(width: usize, margin: usize) -> usize {
    (STRIP_FLOATS / (width * 3))
        .saturating_sub(2 * margin)
        .max(4 * margin)
        .max(1)
}

/// The rows a strip of a photo keeps: [`strip_rows`], less where the strip
/// with its overlap would pass [`MAX_STRIP_BYTES`]. `None` when that leaves
/// fewer rows than the margin: the overlap may only triple a photo's work.
fn kept_rows(width: usize, height: usize, margin: usize) -> Option<usize> {
    let rows = strip_rows(width, margin);
    let most = MAX_STRIP_BYTES / (width * PIXEL_BYTES);
    if height <= most {
        return Some(rows);
    }
    let rows = rows.min(most.saturating_sub(2 * margin));
    (rows >= margin.max(1)).then_some(rows)
}

/// The pixels a plugin is handed for a photo in strips of `rows`, the
/// overlap counted.
fn handed(width: usize, height: usize, margin: usize, rows: usize) -> usize {
    (0..height)
        .step_by(rows)
        .map(|y0| (y0 + rows + margin).min(height) - y0.saturating_sub(margin))
        .sum::<usize>()
        * width
}

/// The memory an instance may use for a strip of `bytes`: the module's own,
/// and room for the strip and two more of its size to work in.
fn strip_memory(bytes: usize) -> usize {
    (MEMORY + 3 * bytes).min(MAX_STRIP_MEMORY)
}

/// Run one effect with the `budget` it has for itself, or with what the ones
/// before it, that `spent` so much, left of the render's allowance. `run` takes
/// from what it is given; that is added to `spent`, failed or not.
fn within_allowance(
    budget: u64,
    spent: &mut u64,
    run: impl FnOnce(&mut u64) -> Result<(), String>,
) -> Result<(), String> {
    let mine = budget.min((RENDER_BUDGETS * budget).saturating_sub(*spent));
    if mine == 0 {
        return Err(USED_UP.into());
    }
    let mut left = mine;
    let done = run(&mut left);
    *spent += mine - left;
    done
}

/// Where the pixels sit in the whole photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub full_width: usize,
    pub full_height: usize,
}

impl Plugin {
    fn effect_info(&self, params: &Map<String, Value>, seed: u64) -> Result<Value, String> {
        if !self.manifest.is_effect() {
            return Err(format!("{} isn't an effect", self.manifest.name));
        }
        Ok(serde_json::json!({
            "api": crate::API,
            "params": self.manifest.resolve_params(params)?,
            "seed": seed,
        }))
    }

    /// A colour effect as a table: `GRID`³ sRGB colours, red changing
    /// fastest, then green, then blue.
    pub fn color_table(
        &self,
        params: &Map<String, Value>,
        seed: u64,
    ) -> Result<Vec<[f32; 3]>, String> {
        if self.manifest.effect != "color" {
            return Err(format!("{} isn't a colour effect", self.manifest.name));
        }
        let n = GRID * GRID * GRID;
        let step = 1.0 / (GRID - 1) as f32;
        let mut data: Vec<f32> = (0..n)
            .flat_map(|i| {
                let (r, g, b) = (i % GRID, (i / GRID) % GRID, i / (GRID * GRID));
                [r as f32 * step, g as f32 * step, b as f32 * step]
            })
            .collect();
        let mut info = self.effect_info(params, seed)?;
        info["width"] = n.into();
        info["height"] = 1.into();
        info["full_width"] = n.into();
        info["full_height"] = 1.into();
        if let Some(crate::native::Native::Color(f)) = crate::native::of(self) {
            let e: amb_plugin_sdk::Effect =
                serde_json::from_value(info).map_err(|e| e.to_string())?;
            for c in data.chunks_exact_mut(3) {
                let out = f(&e, [c[0], c[1], c[2]]);
                c.copy_from_slice(&out);
            }
        } else {
            let mut fuel = FUEL + FUEL_PER_POINT * n as u64;
            call(self, &info, &mut data, &mut fuel, MEMORY)?;
        }
        Ok(data
            .chunks_exact(3)
            .map(|c| {
                [c[0], c[1], c[2]].map(|v| {
                    if v.is_finite() {
                        v.clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                })
            })
            .collect())
    }

    /// Run a pixel effect on `rgb` (`width` × `height`, interleaved sRGB
    /// 0–1), changed in place.
    pub fn apply_pixels(
        &self,
        params: &Map<String, Value>,
        seed: u64,
        rgb: &mut [f32],
        width: usize,
        height: usize,
        region: Region,
    ) -> Result<(), String> {
        self.apply_pixels_after(params, seed, rgb, (width, height), region, &mut 0)
    }

    /// `apply_pixels` in a render whose effects have `spent` so many
    /// instructions already; adds its own. A native effect spends none.
    fn apply_pixels_after(
        &self,
        params: &Map<String, Value>,
        seed: u64,
        rgb: &mut [f32],
        (width, height): (usize, usize),
        region: Region,
        spent: &mut u64,
    ) -> Result<(), String> {
        // One budget for the whole job, spent down across its strips.
        let margin = self.manifest.margin as usize;
        let pixels = match width * height {
            0 => 0,
            n if self.manifest.whole => n,
            n => kept_rows(width, height, margin)
                .map_or(n, |rows| handed(width, height, margin, rows)),
        };
        let mut budget = FUEL + FUEL_PER_PIXEL * pixels as u64;
        let mut run = |left: &mut u64| {
            self.apply_pixels_with(params, seed, rgb, (width, height), region, left)
        };
        if crate::native::of(self).is_some() {
            return run(&mut budget);
        }
        within_allowance(budget, spent, run)
    }

    /// `apply_pixels` with the job's fuel given, taken from as it runs (a test
    /// passes a small one).
    fn apply_pixels_with(
        &self,
        params: &Map<String, Value>,
        seed: u64,
        rgb: &mut [f32],
        (width, height): (usize, usize),
        region: Region,
        left: &mut u64,
    ) -> Result<(), String> {
        if self.manifest.effect != "pixels" {
            return Err(format!("{} isn't a pixel effect", self.manifest.name));
        }
        if width == 0 || height == 0 || rgb.len() != width * height * 3 {
            return Err("the image doesn't match its size".into());
        }
        let margin = self.manifest.margin as usize;
        let base = self.effect_info(params, seed)?;
        // The whole photo at once: one strip as tall as the photo.
        let margin = if self.manifest.whole { height } else { margin };
        if let Some(crate::native::Native::Pixels(f)) = crate::native::of(self) {
            return native_pixels(f, &base, rgb, width, height, region, margin);
        }
        if self.manifest.whole {
            if width * height > crate::MAX_WHOLE_PIXELS {
                return Err(format!(
                    "This effect needs the whole photo; the limit is {:.1} MP",
                    crate::MAX_WHOLE_PIXELS as f64 / 1e6
                ));
            }
            let mut info = base.clone();
            info["x"] = region.x.into();
            info["y"] = region.y.into();
            info["width"] = width.into();
            info["height"] = height.into();
            info["full_width"] = region.full_width.into();
            info["full_height"] = region.full_height.into();
            call(self, &info, rgb, left, MEMORY)?;
            for v in rgb.iter_mut() {
                *v = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            return Ok(());
        }
        // Said before the first strip, not as a memory fault in the plugin.
        let rows = kept_rows(width, height, margin)
            .ok_or("This plugin's margin is too big for a photo this wide.")?;
        let mut y0 = 0;
        // The rows above the strip as they were: `rgb` has the effect there.
        let mut above: Vec<f32> = Vec::new();
        while y0 < height {
            let y1 = (y0 + rows).min(height);
            // The strip with its overlap above and below.
            let (a, b) = (y0.saturating_sub(margin), (y1 + margin).min(height));
            let mut strip = [&above[..], &rgb[y0 * width * 3..b * width * 3]].concat();
            above =
                strip[(y1.saturating_sub(margin) - a) * width * 3..(y1 - a) * width * 3].to_vec();
            let mut info = base.clone();
            info["x"] = region.x.into();
            info["y"] = (region.y + a).into();
            info["width"] = width.into();
            info["height"] = (b - a).into();
            info["full_width"] = region.full_width.into();
            info["full_height"] = region.full_height.into();
            let memory = strip_memory(strip.len() * size_of::<f32>());
            call(self, &info, &mut strip, left, memory)?;
            let keep = &strip[(y0 - a) * width * 3..(y1 - a) * width * 3];
            for (o, v) in rgb[y0 * width * 3..y1 * width * 3].iter_mut().zip(keep) {
                *o = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            y0 = y1;
        }
        Ok(())
    }
}

/// A built-in pixel effect run natively, in strips on all cores (as in
/// the sandbox, each strip with `margin` rows of overlap, so the result is
/// the same).
fn native_pixels(
    f: fn(&amb_plugin_sdk::Effect, &mut amb_plugin_sdk::Pixels) -> Result<(), String>,
    base: &Value,
    rgb: &mut [f32],
    width: usize,
    height: usize,
    region: Region,
    margin: usize,
) -> Result<(), String> {
    use rayon::prelude::*;
    let mut e: amb_plugin_sdk::Effect =
        serde_json::from_value(base.clone()).map_err(|e| e.to_string())?;
    e.x = region.x as u32;
    e.full_width = region.full_width as u32;
    e.full_height = region.full_height as u32;
    // Strips tall enough that the overlap stays a small part of the work
    // (one strip for an effect that needs the whole photo).
    let rows = if margin >= height {
        height
    } else {
        (4 * margin).max(128)
    };
    let starts: Vec<usize> = (0..height).step_by(rows).collect();
    let src: &[f32] = rgb;
    let done: Vec<Result<Vec<f32>, String>> = starts
        .par_iter()
        .map(|&y0| {
            let y1 = (y0 + rows).min(height);
            let (a, b) = (y0.saturating_sub(margin), (y1 + margin).min(height));
            let mut strip = src[a * width * 3..b * width * 3].to_vec();
            let mut e = e.clone();
            e.y = (region.y + a) as u32;
            f(
                &e,
                &mut amb_plugin_sdk::Pixels {
                    data: &mut strip,
                    width,
                    height: b - a,
                },
            )?;
            Ok(strip[(y0 - a) * width * 3..(y1 - a) * width * 3].to_vec())
        })
        .collect();
    for (y0, keep) in starts.into_iter().zip(done) {
        let keep = keep?;
        for (o, v) in rgb[y0 * width * 3..].iter_mut().zip(&keep) {
            *o = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }
    Ok(())
}

/// One call to `amb_effect` in a fresh instance with the fuel that is `left`
/// and at most `memory` bytes; takes what it used, also when it fails.
fn call(
    plugin: &Plugin,
    info: &Value,
    data: &mut [f32],
    left: &mut u64,
    memory: usize,
) -> Result<(), String> {
    let name = &plugin.manifest.name;
    let (mut store, instance) =
        instantiate(&plugin.wasm, left, memory).map_err(|e| format!("{name}: {e}"))?;
    let done = call_in(&mut store, &instance, info, data);
    *left = store.get_fuel().unwrap_or(0);
    done.map_err(|e| {
        if e == TOO_LONG {
            // The few instructions a stopped run leaves are no use to another.
            *left = 0;
            format!("The plugin {name} took too long and was stopped.")
        } else {
            format!("{name}: {e}")
        }
    })
}

/// The call itself: the pixels in, `amb_effect`, and the pixels back.
fn call_in(
    store: &mut Store<HostState>,
    instance: &wasmi::Instance,
    info: &Value,
    data: &mut [f32],
) -> Result<(), String> {
    let run = instance
        .get_typed_func::<(i32, i32, i32, i32), i64>(&*store, "amb_effect")
        .map_err(|e| format!("amb_effect: {e}"))?;
    let info_bytes = serde_json::to_vec(info).map_err(|e| e.to_string())?;
    let info_ptr = pass(store, instance, &info_bytes)?;
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
    let px = pass(store, instance, &bytes)?;
    let n = i32::try_from(data.len()).map_err(|_| "too many pixels")?;
    let packed = run
        .call(&mut *store, (info_ptr, info_bytes.len() as i32, px, n))
        .map_err(|e| trap(&e))? as u64;
    let memory = instance.get_memory(&store, "memory").ok_or("no memory")?;
    if packed != 0 {
        let (p, len) = (
            (packed >> 32) as usize,
            ((packed & 0xffff_ffff) as usize).min(1000),
        );
        let mut msg = vec![0u8; len];
        memory
            .read(&store, p, &mut msg)
            .map_err(|e| e.to_string())?;
        return Err(String::from_utf8_lossy(&msg).into_owned());
    }
    let mut out = vec![0u8; bytes.len()];
    memory
        .read(&store, px as u32 as usize, &mut out)
        .map_err(|e| format!("couldn't read its pixels: {e}"))?;
    for (v, b) in data.iter_mut().zip(out.chunks_exact(4)) {
        *v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    }
    Ok(())
}

/// The engine's resolver for effect plugins: finds each effect with `find`
/// (by plugin id), makes colour effects into tables (kept for the last few
/// parameter sets, so moving another slider doesn't run the plugin again)
/// and wraps pixel effects.
pub fn resolver(
    find: impl Fn(&str) -> Result<Plugin, String> + Send + Sync + 'static,
) -> std::sync::Arc<amb_engine::plugin_effects::Resolver> {
    use amb_engine::lut::CubeLut;
    use amb_engine::plugin_effects::{EffectEntry, Resolved};
    use std::sync::{Arc, Mutex};
    type Cache = Vec<(String, Arc<CubeLut>)>;
    let tables: Mutex<Cache> = Mutex::new(Vec::new());
    let plugins: Mutex<Vec<(String, Arc<Plugin>)>> = Mutex::new(Vec::new());
    Arc::new(move |e: &EffectEntry| -> Result<Resolved, String> {
        // Plugins are loaded once per id (a reinstall shows on restart).
        let plugin = {
            let mut known = plugins.lock().unwrap_or_else(|p| p.into_inner());
            match known.iter().find(|(id, _)| *id == e.plugin) {
                Some((_, p)) => p.clone(),
                None => {
                    let p = Arc::new(find(&e.plugin)?);
                    known.push((e.plugin.clone(), p.clone()));
                    p
                }
            }
        };
        if !plugin.manifest.is_effect() {
            return Err(format!("{} isn't an effect", plugin.manifest.name));
        }
        if plugin.manifest.effect == "color" {
            let key = format!(
                "{}|{}|{}",
                plugin.fingerprint(),
                serde_json::Value::Object(e.params.clone()),
                e.seed
            );
            let mut cache = tables.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((_, t)) = cache.iter().find(|(k, _)| *k == key) {
                return Ok(Resolved::Color(t.clone()));
            }
            let table = plugin.color_table(&e.params, e.seed)?;
            let lut = Arc::new(CubeLut::from_grid(&plugin.manifest.name, GRID, table)?);
            cache.push((key, lut.clone()));
            if cache.len() > 16 {
                cache.remove(0);
            }
            return Ok(Resolved::Color(lut));
        }
        // Checked now, so a bad parameter shows as "not rendered".
        plugin.manifest.resolve_params(&e.params)?;
        let (params, seed) = (e.params.clone(), e.seed);
        let whole = plugin.manifest.whole;
        let run: Arc<amb_engine::plugin_effects::PixelFn> =
            Arc::new(move |rgb, w, h, tile, spent| {
                let region = Region {
                    x: tile.x,
                    y: tile.y,
                    full_width: tile.full_width,
                    full_height: tile.full_height,
                };
                plugin.apply_pixels_after(&params, seed, rgb, (w, h), region, spent)
            });
        Ok(if whole {
            Resolved::Whole(run)
        } else {
            Resolved::Pixels(run)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pixel effect whose `amb_effect` never returns.
    fn endless() -> Plugin {
        let wasm = wat::parse_str(
            r#"(module
                (memory (export "memory") 200)
                (func (export "amb_alloc") (param i32) (result i32) i32.const 1024)
                (func (export "amb_effect") (param i32 i32 i32 i32) (result i64)
                  (loop $l br $l) i64.const 0))"#,
        )
        .unwrap();
        let manifest = r#"{ "format": "ambrotype-plugin/1", "id": "endless", "name": "Endless",
            "version": "1.0.0", "kind": "effect", "effect": "pixels", "params": [] }"#;
        Plugin::from_parts(manifest, &wasm).unwrap()
    }

    #[test]
    fn a_big_margin_does_not_make_one_row_strips() {
        let w = 6000;
        assert_eq!(strip_rows(w, 0), STRIP_FLOATS / (w * 3));
        assert!(strip_rows(w, 256) >= 4 * 256);
        assert_eq!(strip_rows(1 << 22, 0), 1);
    }

    #[test]
    fn a_strip_is_bounded_and_the_overlap_only_triples_the_work() {
        // Short enough for one strip, whatever the margin.
        assert!(kept_rows(9000, 600, 256).is_some());
        for (w, m) in [
            (4000, 0),
            (6000, 96),
            (12_000, 96),
            (19_000, 96),
            (7000, 256),
        ] {
            let h = 30_000;
            let rows = kept_rows(w, h, m).unwrap_or_else(|| panic!("{w} px, margin {m}"));
            let bytes = (rows + 2 * m) * w * PIXEL_BYTES;
            assert!(bytes <= MAX_STRIP_BYTES, "{w} {m}: {bytes}");
            assert!(strip_memory(bytes) <= MAX_STRIP_MEMORY);
            assert!(handed(w, h, m, rows) <= 3 * w * h, "{w} {m}");
        }
        assert_eq!(kept_rows(20_000, 30_000, 96), None);
        // Three strips of 4 rows with one of overlap: 5 + 6 + 3 rows.
        assert_eq!(handed(2, 10, 1, 4), 28);
    }

    #[test]
    fn one_budget_covers_all_strips_of_a_job() {
        let region = Region {
            x: 0,
            y: 0,
            full_width: 8,
            full_height: 8,
        };
        let mut rgb = vec![0.5; 8 * 8 * 3];
        let err = endless()
            .apply_pixels_with(&Map::new(), 1, &mut rgb, (8, 8), region, &mut 50_000)
            .unwrap_err();
        assert_eq!(err, "The plugin Endless took too long and was stopped.");
    }

    /// Z1-265: a render's pixel effects together get four budgets of one, so
    /// a list of endless ones stops after the fourth.
    #[test]
    fn endless_effects_stop_after_four_budgets() {
        let region = Region {
            x: 0,
            y: 0,
            full_width: 8,
            full_height: 8,
        };
        let plugin = endless();
        let mut spent = 0;
        let mut run = || {
            let mut rgb = vec![0.5; 8 * 8 * 3];
            within_allowance(50_000, &mut spent, |left| {
                plugin.apply_pixels_with(&Map::new(), 1, &mut rgb, (8, 8), region, left)
            })
            .unwrap_err()
        };
        for _ in 0..RENDER_BUDGETS {
            assert_eq!(run(), "The plugin Endless took too long and was stopped.");
        }
        assert_eq!((run(), run()), (USED_UP.into(), USED_UP.into()));
        assert_eq!(spent, 200_000);
    }

    /// The engine's function for an effect counts what the plugin spent, and
    /// says so when the effects before it left nothing; a native one is free.
    #[test]
    fn the_resolver_counts_what_an_effect_spends() {
        use amb_engine::buffer::Tile;
        use amb_engine::plugin_effects::{EffectEntry, Resolved};
        let run = |plugin: Plugin, spent: &mut u64| {
            let entry = r#"{"plugin":"x"}"#;
            let entry: EffectEntry = serde_json::from_str(entry).unwrap();
            match resolver(move |_| Ok(plugin.clone()))(&entry).unwrap() {
                Resolved::Pixels(f) => f(&mut [0.5; 192], 8, 8, Tile::whole(8, 8), spent),
                _ => panic!("a pixel effect"),
            }
        };
        let mut spent = 0;
        run(burner(), &mut spent).unwrap();
        assert!(spent > 100_000, "{spent}");
        let mut spent = u64::MAX;
        assert_eq!(run(burner(), &mut spent).unwrap_err(), USED_UP);
        run(crate::builtin("tilt-shift").unwrap(), &mut spent).unwrap();
    }

    /// A pixel effect that spends a fixed amount of fuel per call, then
    /// leaves the pixels alone. Its memory (26 MB) fits one normal strip.
    fn burner() -> Plugin {
        let wasm = wat::parse_str(
            r#"(module
                (memory (export "memory") 400)
                (func (export "amb_alloc") (param i32) (result i32) i32.const 1024)
                (func (export "amb_effect") (param i32 i32 i32 i32) (result i64)
                  (local $i i32)
                  (loop $l
                    (local.set $i (i32.add (local.get $i) (i32.const 1)))
                    (br_if $l (i32.lt_u (local.get $i) (i32.const 100000))))
                  i64.const 0))"#,
        )
        .unwrap();
        let manifest = r#"{ "format": "ambrotype-plugin/1", "id": "burner", "name": "Burner",
            "version": "1.0.0", "kind": "effect", "effect": "pixels", "params": [] }"#;
        Plugin::from_parts(manifest, &wasm).unwrap()
    }

    #[test]
    fn the_budget_is_spent_down_across_strips() {
        let (w, h) = (2048usize, 2000usize);
        assert_eq!(h.div_ceil(strip_rows(w, 0)), 3, "the photo needs 3 strips");
        let plugin = burner();
        // What one call costs.
        let mut left = FUEL;
        call(
            &plugin,
            &serde_json::json!({}),
            &mut [0.0; 24],
            &mut left,
            MEMORY,
        )
        .unwrap();
        let per = FUEL - left;
        assert!(per > 0);
        let region = Region {
            x: 0,
            y: 0,
            full_width: w,
            full_height: h,
        };
        let run = |mut budget| {
            let mut rgb = vec![0.5; w * h * 3];
            plugin.apply_pixels_with(&Map::new(), 1, &mut rgb, (w, h), region, &mut budget)
        };
        // Each strip fits on its own; all three do not.
        assert_eq!(
            run(per * 5 / 2).unwrap_err(),
            "The plugin Burner took too long and was stopped."
        );
        run(per * 3 + per / 2).unwrap();
    }

    #[test]
    fn a_margin_too_big_for_a_wide_photo_is_said_first() {
        // One strip is 700 rows × 8192 × 12 bytes = 69 MB, past the 64 MB cap.
        let (w, h) = (8192, 700);
        let manifest = r#"{ "format": "ambrotype-plugin/1", "id": "wide", "name": "Wide",
            "version": "1.0.0", "kind": "effect", "effect": "pixels", "margin": 256, "params": [] }"#;
        let plugin = Plugin::from_parts(manifest, &burner().wasm).unwrap();
        let region = Region {
            x: 0,
            y: 0,
            full_width: w,
            full_height: h,
        };
        let mut rgb = vec![0.5; w * h * 3];
        let err = plugin
            .apply_pixels(&Map::new(), 1, &mut rgb, w, h, region)
            .unwrap_err();
        assert_eq!(
            err,
            "This plugin's margin is too big for a photo this wide."
        );
    }
}
