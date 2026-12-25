// SPDX-License-Identifier: GPL-3.0-or-later
//! Flat-field correction (`amb:FlatField`): the uneven light of a copy
//! stand, a light panel or a lens, taken out of a scan.
//!
//! A profile is made from a shot of the bare light source (no film): a
//! coarse grid of per-channel gains, each the brightest cell's value over
//! the cell's own. It is kept in sensor coordinates (the grid spans the
//! whole frame, before crop and lens), so a crop, a region render and a
//! small preview all lay it over the photo the same way. Applied to camera
//! RGB in sensor-linear light, before Lens Corrections and the film
//! conversion. Lightroom has no such setting; this is our own (`amb:`) tag.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Cells on the long side of a profile's grid (ours: the light changes
/// slowly, so more only records dust and noise).
pub const FLAT_GRID: usize = 64;
/// The file format's version.
const VERSION: u32 = 1;
/// A shot whose brightest cell averages below this (sensor-linear, white
/// level 1) is too dark to measure the light from.
const MIN_LEVEL: f32 = 0.05;
/// A shot where more than `CLIP_SHARE` of the cells average above
/// `CLIP_LEVEL` is clipped: the unevenness is cut off, so the gains would
/// be too small.
const CLIP_LEVEL: f32 = 0.98;
const CLIP_SHARE: f32 = 0.1;
/// The most a gain may be: darker corners than this are a holder in the
/// shot, not light to correct.
const MAX_GAIN: f32 = 8.0;
/// Most cells a profile read from a file may hold: a real grid is 64 x 64
/// at most (`FLAT_GRID`); this is 16 times that.
const MAX_CELLS: usize = 1 << 16;
/// Largest profile file read: a 64 x 64 grid is about 150 KB of JSON, so
/// this is over a hundred times a real one.
const MAX_FILE: u64 = 16 << 20;

/// A flat-field profile: `gains[y * width + x]` is red, green and blue's
/// gain at the centre of cell (x, y) of a `width` × `height` grid over the
/// whole sensor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatField {
    pub version: u32,
    pub width: usize,
    pub height: usize,
    pub gains: Vec<[f32; 3]>,
}

impl FlatField {
    /// A profile from camera RGB of the bare light (`rgb`, `width` × `height`,
    /// sensor-linear): a box average per cell, one light blur, then gains.
    pub fn from_image(rgb: &[f32], width: usize, height: usize) -> Result<FlatField, String> {
        if width < 2 || height < 2 || rgb.len() != width * height * 3 {
            return Err("the shot is too small to measure the light from".into());
        }
        let (gw, gh) = if width >= height {
            (FLAT_GRID, (FLAT_GRID * height).div_ceil(width).max(2))
        } else {
            ((FLAT_GRID * width).div_ceil(height).max(2), FLAT_GRID)
        };
        let (gw, gh) = (gw.min(width), gh.min(height));
        // Each pixel counts towards the cells it overlaps, by area, so every
        // cell's centre is exactly where the grid says (cells are not a whole
        // number of pixels wide).
        let (cols, rows) = (overlaps(width, gw), overlaps(height, gh));
        let mut sum = vec![[0.0f64; 3]; gw * gh];
        let mut count = vec![0.0f64; gw * gh];
        for (y, ry) in rows.iter().enumerate() {
            for (x, rx) in cols.iter().enumerate() {
                let p = &rgb[(y * width + x) * 3..][..3];
                for &(cy, wy) in ry {
                    for &(cx, wx) in rx {
                        let (cell, w) = (cy * gw + cx, wx * wy);
                        for c in 0..3 {
                            sum[cell][c] += p[c] as f64 * w;
                        }
                        count[cell] += w;
                    }
                }
            }
        }
        let mean: Vec<[f32; 3]> = sum
            .iter()
            .zip(&count)
            .map(|(s, &n)| {
                let n = n.max(1e-9);
                [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]
            })
            .collect();
        let peak = mean.iter().flatten().fold(0.0f32, |a, &v| a.max(v));
        if peak < MIN_LEVEL {
            return Err(
                "that shot is too dark: expose the bare light so it is bright, but not clipped"
                    .into(),
            );
        }
        let clipped = mean
            .iter()
            .filter(|m| m.iter().any(|&v| v >= CLIP_LEVEL))
            .count();
        if clipped as f32 > CLIP_SHARE * mean.len() as f32 {
            return Err(
                "that shot is clipped (parts of it are pure white): expose less, so the unevenness shows"
                    .into(),
            );
        }
        // One 3x3 blur, so a speck of dust is not a gain. The outer ring is
        // left as measured: a blur there would pull in the inner cells, and
        // the light falls fastest at the corners.
        let mut blurred = mean.clone();
        for y in 1..gh - 1 {
            for x in 1..gw - 1 {
                for c in 0..3 {
                    let mut s = 0.0;
                    for cy in y - 1..=y + 1 {
                        for cx in x - 1..=x + 1 {
                            s += mean[cy * gw + cx][c];
                        }
                    }
                    blurred[y * gw + x][c] = s / 9.0;
                }
            }
        }
        let max: [f32; 3] =
            std::array::from_fn(|c| blurred.iter().map(|m| m[c]).fold(0.0f32, f32::max));
        let gains = blurred
            .iter()
            .map(|m| {
                std::array::from_fn(|c| {
                    if m[c] <= 0.0 {
                        MAX_GAIN
                    } else {
                        (max[c] / m[c]).clamp(1.0, MAX_GAIN)
                    }
                })
            })
            .collect();
        Ok(FlatField {
            version: VERSION,
            width: gw,
            height: gh,
            gains,
        })
    }

    /// Read a profile's JSON.
    pub fn parse(text: &str) -> Result<FlatField, String> {
        let f: FlatField =
            serde_json::from_str(text).map_err(|e| format!("not a flat-field profile: {e}"))?;
        if f.version != VERSION {
            return Err(format!(
                "a flat-field profile of version {}; this version reads {VERSION}",
                f.version
            ));
        }
        let cells = f.width.checked_mul(f.height);
        if f.width < 2 || f.height < 2 || cells != Some(f.gains.len()) {
            return Err("the flat-field profile's grid doesn't match its gains".into());
        }
        if cells > Some(MAX_CELLS) {
            return Err("the flat-field profile's grid is too large".into());
        }
        if (f.gains.iter().flatten()).any(|g| !(1.0 / MAX_GAIN..=MAX_GAIN).contains(g)) {
            return Err(format!(
                "the flat-field profile holds a gain outside 1/{MAX_GAIN} to {MAX_GAIN}"
            ));
        }
        Ok(f)
    }

    /// The profile as JSON text.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("plain numbers serialise")
    }

    /// The gains at the point (`u`, `v`) of the whole sensor, each 0..1,
    /// between cell centres.
    pub fn gain_at(&self, u: f32, v: f32) -> [f32; 3] {
        let (x0, fx) = axis(u, self.width);
        let (y0, fy) = axis(v, self.height);
        // Between cells it is the light (1 / gain) that is interpolated: it
        // falls smoothly, where the gain climbs steeply in the corners.
        let g = |x: usize, y: usize, c: usize| 1.0 / self.gains[y * self.width + x][c];
        let mut out = [0.0f32; 3];
        for (c, o) in out.iter_mut().enumerate() {
            let top = g(x0, y0, c) * (1.0 - fx) + g(x0 + 1, y0, c) * fx;
            let bottom = g(x0, y0 + 1, c) * (1.0 - fx) + g(x0 + 1, y0 + 1, c) * fx;
            *o = 1.0 / (top * (1.0 - fy) + bottom * fy).max(1.0 / MAX_GAIN);
        }
        out
    }

    /// `rgb` (`width` × `height` of the whole sensor, or a smaller copy of
    /// it) with the gains applied.
    pub fn apply(&self, rgb: &mut [f32], width: usize, height: usize) {
        rgb.par_chunks_mut(width * 3)
            .enumerate()
            .for_each(|(y, row)| {
                let v = (y as f32 + 0.5) / height as f32;
                for (x, p) in row.chunks_mut(3).enumerate() {
                    let g = self.gain_at((x as f32 + 0.5) / width as f32, v);
                    for c in 0..3 {
                        p[c] *= g[c];
                    }
                }
            });
    }
}

/// For each of `n` pixels, the (cell, share of the pixel) pairs it overlaps
/// among `cells` cells over the same span.
fn overlaps(n: usize, cells: usize) -> Vec<Vec<(usize, f64)>> {
    let size = n as f64 / cells as f64;
    (0..n)
        .map(|i| {
            let (a, b) = (i as f64, i as f64 + 1.0);
            let first = ((a / size) as usize).min(cells - 1);
            let edge = (first + 1) as f64 * size;
            if b <= edge + 1e-9 || first + 1 >= cells {
                vec![(first, 1.0)]
            } else {
                vec![(first, edge - a), (first + 1, b - edge)]
            }
        })
        .collect()
}

/// The first of the two cells around `t` (0..1 over `n` cells) and the
/// weight of the second. Between the outer cell centres and the frame's
/// edge the gains continue the line of the last two cells.
fn axis(t: f32, n: usize) -> (usize, f32) {
    let pos = (t * n as f32 - 0.5).clamp(-0.5, n as f32 - 0.5);
    let i = (pos.floor().max(0.0) as usize).min(n - 2);
    (i, pos - i as f32)
}

type Cache = Mutex<HashMap<PathBuf, (std::time::SystemTime, u64, Arc<FlatField>)>>;

/// Load a profile file, read again only when it changes.
pub fn load(path: &Path) -> Result<Arc<FlatField>, String> {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let stamp = (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len());
    let cache = CACHE.get_or_init(Default::default);
    let cached = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .cloned();
    if let Some((t, len, f)) = cached {
        if (t, len) == stamp {
            return Ok(f);
        }
    }
    let bytes = amb_presets::files::read_limited(path, MAX_FILE).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{}: not text", path.display()))?;
    let f = Arc::new(FlatField::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?);
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_path_buf(), (stamp.0, stamp.1, f.clone()));
    Ok(f)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A bare light that falls off to the corners, a little differently per channel.
    pub(crate) fn vignetted(w: usize, h: usize, level: f32) -> Vec<f32> {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (
                    (x as f32 + 0.5) / w as f32 - 0.5,
                    (y as f32 + 0.5) / h as f32 - 0.5,
                );
                let r2 = dx * dx + dy * dy;
                rgb.extend([
                    level * (1.0 - 1.2 * r2),
                    level * 0.9 * (1.0 - 1.4 * r2),
                    level * 0.7 * (1.0 - 1.6 * r2),
                ]);
            }
        }
        rgb
    }

    fn spread(rgb: &[f32], c: usize) -> f32 {
        let v = rgb.iter().skip(c).step_by(3);
        let (lo, hi) = v.fold((f32::MAX, 0.0f32), |(l, h), &x| (l.min(x), h.max(x)));
        (hi - lo) / hi
    }

    #[test]
    fn a_vignetted_light_comes_out_even() {
        let (w, h) = (300, 200);
        let shot = vignetted(w, h, 0.6);
        let f = FlatField::from_image(&shot, w, h).expect("a good shot");
        let mut flat = shot.clone();
        f.apply(&mut flat, w, h);
        for c in 0..3 {
            assert!(spread(&flat, c) < 0.01, "channel {c}: {}", spread(&flat, c));
        }
        // A small preview of the same light gets the same correction.
        let mut small = vignetted(75, 50, 0.6);
        f.apply(&mut small, 75, 50);
        for c in 0..3 {
            assert!(spread(&small, c) < 0.02, "small {c}: {}", spread(&small, c));
        }
    }

    #[test]
    fn dark_and_clipped_shots_are_refused() {
        let dark = vec![0.01f32; 40 * 30 * 3];
        let e = FlatField::from_image(&dark, 40, 30).unwrap_err();
        assert!(e.contains("too dark"), "{e}");
        let white = vec![1.0f32; 40 * 30 * 3];
        let e = FlatField::from_image(&white, 40, 30).unwrap_err();
        assert!(e.contains("clipped"), "{e}");
    }

    #[test]
    fn json_round_trips_and_bad_files_say_why() {
        let shot = vignetted(80, 60, 0.5);
        let f = FlatField::from_image(&shot, 80, 60).expect("ok");
        assert_eq!(FlatField::parse(&f.to_json()).expect("parses"), f);
        assert!(FlatField::parse("{}").is_err());
        let bad = FlatField {
            version: 9,
            ..f.clone()
        };
        assert!(
            FlatField::parse(&bad.to_json())
                .unwrap_err()
                .contains("version 9")
        );
        let dir = std::env::temp_dir().join(format!("amb-flat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let p = dir.join("a.json");
        std::fs::write(&p, f.to_json()).expect("write");
        assert!(Arc::ptr_eq(
            &load(&p).expect("load"),
            &load(&p).expect("again")
        ));
        assert!(load(&dir.join("missing.json")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_that_overflow_and_wild_gains_are_errors() {
        let big = 1u64 << 32;
        let overflow = format!(r#"{{"version":1,"width":{big},"height":{big},"gains":[]}}"#);
        assert!(FlatField::parse(&overflow).is_err());
        // A grid that matches its gains but is one row past the cap.
        let rows = MAX_CELLS / 2 + 1;
        let gains = vec!["[1,1,1]"; 2 * rows].join(",");
        let huge = format!(r#"{{"version":1,"width":2,"height":{rows},"gains":[{gains}]}}"#);
        assert!(FlatField::parse(&huge).unwrap_err().contains("too large"));
        let wild =
            r#"{"version":1,"width":2,"height":2,"gains":[[1e9,1,1],[1,1,1],[1,1,1],[1,1,1]]}"#;
        assert!(FlatField::parse(wild).unwrap_err().contains("gain"));
        let tiny = wild.replace("1e9", "0.001");
        assert!(FlatField::parse(&tiny).is_err());
        let fine = wild.replace("1e9", "2");
        assert!(FlatField::parse(&fine).is_ok());
    }
}
