// SPDX-License-Identifier: GPL-3.0-or-later
//! The camera-space resample handed to another backend (the GPU, `amb-gpu`'s
//! `warp`): the source pixels it reads, a coarse grid of the map
//! ([`LensMap`]) to interpolate per pixel, and the blank mask, worked out
//! here exactly as the CPU pass marks it. [`WarpPlan::apply_cpu`] is the
//! CPU pass on the same data.

use super::camera::{SourceRect, catmull_rom, prepare, resample};
use super::*;

/// Output pixels between the grid's nodes, across and down, at most. The
/// grid stays within 0.05 px of the exact map at this step on 24 MP (test
/// `the_grid_follows_the_map`, on the strongest distortion in the
/// fixtures); a smaller photo bends more per pixel and gets a finer grid
/// ([`grid_step`]).
pub const MAP_STEP: usize = 8;

/// Largest gap (pixels) allowed between the grid and the exact map at the
/// cells' centres, where interpolation strays most, on the
/// cells [`grid_step`] samples.
const GRID_GAP: f64 = 0.001;

/// Cells across and down that [`grid_step`] samples.
const STEP_SAMPLES: usize = 48;

/// Marks a grid node whose source position is not finite (beyond a
/// transformed photo's horizon); the GPU leaves such cells black, as the
/// CPU leaves the pixels it can't map.
pub const NOT_FINITE: f32 = 1e30;

/// A cell's corners must lie this far (pixels) inside the photo for its
/// pixels to count as covered without checking each one; 40 times the
/// grid's tolerance.
const COVERED_MARGIN: f64 = 2.0;

/// Largest gap (pixels) between the exact map and the grid at a cell's
/// centre before its pixels are checked one by one anyway.
const CENTRE_GAP: f64 = 0.25;

/// Source pixels a Catmull-Rom sample reads around its position: one
/// before, two after; plus a pixel of slack for the grid's error.
const REACH_BEFORE: usize = 2;
const REACH_AFTER: usize = 3;

/// The camera-space pass, either done (nothing to resample, or a film
/// negative that needs the result on the CPU) or planned for a backend.
pub enum CameraWork {
    Done(CameraPass),
    Warp(Box<WarpPlan>),
}

/// The pass for `input`, its resample left to a backend.
pub fn plan_camera(input: &CameraInput) -> CameraWork {
    let (src, map, win) = prepare(input);
    // An empty window has nothing to warp.
    let Some(map) = map.filter(|_| win.width > 0 && win.height > 0) else {
        return CameraWork::Done(super::camera::copy_window(
            src,
            input.width,
            input.height,
            win,
        ));
    };
    let grid = WarpGrid::new(&map, win);
    let rect = grid.source_rect(&map);
    let source = if rect.width == input.width && rect.height == input.height {
        src.into_owned()
    } else {
        let mut out = Vec::with_capacity(rect.width * rect.height * 3);
        let w = input.width;
        for y in rect.y..rect.bottom() {
            out.extend_from_slice(&src[(y * w + rect.x) * 3..(y * w + rect.right()) * 3]);
        }
        out
    };
    let blank = blank_mask(&map, &grid, win);
    CameraWork::Warp(Box::new(WarpPlan {
        width: win.width,
        height: win.height,
        source,
        source_rect: rect,
        source_size: (input.width, input.height),
        grid,
        blank,
        map,
        window: win,
    }))
}

/// The resample of one pass, for a backend to run.
pub struct WarpPlan {
    /// The output's size (the window's).
    pub width: usize,
    pub height: usize,
    /// The source pixels it reads (vignetting applied): `source_rect` of
    /// the photo, interleaved.
    pub source: Vec<f32>,
    pub source_rect: Rect,
    /// The photo's size: samples clamp at its edges.
    pub source_size: (usize, usize),
    pub grid: WarpGrid,
    /// The pixels the photo no longer covers, as the CPU pass marks them.
    pub blank: Option<Vec<bool>>,
    map: LensMap,
    window: Rect,
}

impl std::fmt::Debug for WarpPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WarpPlan({}×{})", self.width, self.height)
    }
}

impl WarpPlan {
    /// The resample on the CPU: what [`apply_camera_window`] makes.
    pub fn apply_cpu(&self) -> CameraPass {
        let src = SourceRect {
            rgb: &self.source,
            rect: self.source_rect,
        };
        resample(src, &self.map, self.window)
    }
}

/// The map sampled every `step` output pixels, interpolated per pixel
/// with Catmull-Rom over 4 × 4 nodes (bilinear would need a node every
/// pixel or two on a small photo). Nodes sit at multiples of the step in
/// the full output, one more ring around the window's cells, and the step
/// depends on the whole output only, so a tile's grid has the same nodes as
/// the whole photo's there.
#[derive(Debug, Clone)]
pub struct WarpGrid {
    /// Nodes per row, and rows of nodes.
    pub nx: usize,
    pub ny: usize,
    /// Output pixels between nodes ([`MAP_STEP`] or finer).
    pub step: usize,
    /// The window's corner, from its first cell's corner (each below the
    /// step); that corner is the second node of the first row and column.
    pub offset: (usize, usize),
    /// Per node: red x, y, green x, y, blue x, y in source pixels
    /// ([`NOT_FINITE`] for all six where the map isn't finite).
    pub nodes: Vec<f32>,
}

impl WarpGrid {
    pub(super) fn new(map: &LensMap, win: Rect) -> WarpGrid {
        let step = grid_step(map);
        let (x0, y0) = (win.x / step, win.y / step);
        let nx = (win.right() - 1) / step - x0 + 4;
        let ny = (win.bottom() - 1) / step - y0 + 4;
        // Node k of a row is at lattice point x0 - 1 + k.
        let at = |first: usize, k: usize| (first as f64 + k as f64 - 1.0) * step as f64;
        let mut nodes = vec![0.0f32; nx * ny * 6];
        nodes
            .par_chunks_mut(nx * 6)
            .enumerate()
            .for_each(|(j, row)| {
                let y = at(y0, j);
                for i in 0..nx {
                    let p = map.source_at(at(x0, i), y);
                    let finite = p.iter().all(|(a, b)| a.is_finite() && b.is_finite());
                    for c in 0..3 {
                        let (px, py) = if finite {
                            (p[c].0 as f32, p[c].1 as f32)
                        } else {
                            (NOT_FINITE, NOT_FINITE)
                        };
                        row[i * 6 + c * 2] = px;
                        row[i * 6 + c * 2 + 1] = py;
                    }
                }
            });
        WarpGrid {
            nx,
            ny,
            step,
            offset: (win.x % step, win.y % step),
            nodes,
        }
    }

    fn node(&self, i: usize, j: usize, c: usize) -> (f32, f32) {
        let b = (j * self.nx + i) * 6 + c * 2;
        (self.nodes[b], self.nodes[b + 1])
    }

    /// Channel `c`'s source position at (tx, ty) (fractions) of the
    /// window's cell (i, j), as the GPU interpolates it; `None` where a
    /// node isn't finite.
    fn interp(&self, i: usize, j: usize, tx: f32, ty: f32, c: usize) -> Option<(f32, f32)> {
        let (wx, wy) = (catmull_rom(tx), catmull_rom(ty));
        let mut acc = (0.0f32, 0.0f32);
        for (n, wyn) in wy.iter().enumerate() {
            let mut row = (0.0f32, 0.0f32);
            for (m, wxm) in wx.iter().enumerate() {
                let p = self.node(i + m, j + n, c);
                if p.0.abs() >= NOT_FINITE {
                    return None;
                }
                row.0 += wxm * p.0;
                row.1 += wxm * p.1;
            }
            acc.0 += wyn * row.0;
            acc.1 += wyn * row.1;
        }
        Some(acc)
    }

    /// The red, green and blue source positions of window pixel (x, y), as
    /// the GPU interpolates them; `None` in a cell the map leaves.
    pub fn at(&self, x: usize, y: usize) -> Option<[(f32, f32); 3]> {
        let (ax, ay) = (x + self.offset.0, y + self.offset.1);
        let step = self.step;
        let (i, j) = (ax / step, ay / step);
        let tx = (ax % step) as f32 / step as f32;
        let ty = (ay % step) as f32 / step as f32;
        let mut out = [(0.0, 0.0); 3];
        for (c, o) in out.iter_mut().enumerate() {
            *o = self.interp(i, j, tx, ty, c)?;
        }
        Some(out)
    }

    /// The part of the photo the samples read: every finite node's
    /// positions, with the sampler's reach; all of it when a node isn't
    /// finite (the CPU samples beyond a horizon cell anyway).
    fn source_rect(&self, map: &LensMap) -> Rect {
        let (w, h) = (map.width, map.height);
        let whole = Rect {
            x: 0,
            y: 0,
            width: w,
            height: h,
        };
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in self.nodes.chunks_exact(2) {
            if p[0].abs() >= NOT_FINITE {
                return whole;
            }
            for a in 0..2 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        let span = |lo: f32, hi: f32, n: usize| {
            let last = (n - 1) as f32;
            let a = lo.clamp(0.0, last).floor() as usize;
            let b = hi.clamp(0.0, last).floor() as usize;
            (a.saturating_sub(REACH_BEFORE), (b + REACH_AFTER).min(n - 1))
        };
        let (x0, x1) = span(lo[0], hi[0], w);
        let (y0, y1) = span(lo[1], hi[1], h);
        Rect {
            x: x0,
            y: y0,
            width: x1 - x0 + 1,
            height: y1 - y0 + 1,
        }
    }
}

/// The blank mask of `win`, exactly as the CPU pass marks it: a cell whose
/// corners all lie well inside the photo (in the corrected frame and in the
/// source), and whose centre the grid follows, is covered; any other cell
/// is checked pixel by pixel with the exact map.
fn blank_mask(map: &LensMap, grid: &WarpGrid, win: Rect) -> Option<Vec<bool>> {
    let step = grid.step;
    let (x0, y0) = (win.x / step, win.y / step);
    let (wf, hf) = (map.width as f64, map.height as f64);
    let well_inside = |(x, y): (f64, f64)| {
        let m = COVERED_MARGIN;
        x >= m - 0.5 && x <= wf - 0.5 - m && y >= m - 0.5 && y <= hf - 0.5 - m
    };
    let exact = |x: f64, y: f64| {
        let f = map.frame(x, y);
        (f, map.green(f.0, f.1))
    };
    // Which nodes lie well inside, then which cells are covered.
    let node_ok: Vec<bool> = (0..grid.nx * grid.ny)
        .into_par_iter()
        .map(|n| {
            let (i, j) = (n % grid.nx, n / grid.nx);
            let at = |first: usize, k: usize| (first as f64 + k as f64 - 1.0) * step as f64;
            let (f, g) = exact(at(x0, i), at(y0, j));
            well_inside(f) && well_inside(g)
        })
        .collect();
    let (cells_x, cells_y) = (grid.nx - 3, grid.ny - 3);
    let covered: Vec<bool> = (0..cells_x * cells_y)
        .into_par_iter()
        .map(|n| {
            let (i, j) = (n % cells_x, n / cells_x);
            let ok = |di: usize, dj: usize| node_ok[(j + 1 + dj) * grid.nx + i + 1 + di];
            if !(ok(0, 0) && ok(1, 0) && ok(0, 1) && ok(1, 1)) {
                return false;
            }
            let half = (step / 2) as f64;
            let (ax, ay) = (((x0 + i) * step) as f64, ((y0 + j) * step) as f64);
            let (_, g) = exact(ax + half, ay + half);
            match grid.interp(i, j, 0.5, 0.5, 1) {
                Some(p) => {
                    (f64::from(p.0) - g.0).abs() <= CENTRE_GAP
                        && (f64::from(p.1) - g.1).abs() <= CENTRE_GAP
                }
                None => false,
            }
        })
        .collect();
    let mut blank = vec![false; win.width * win.height];
    blank
        .par_chunks_mut(win.width)
        .enumerate()
        .for_each(|(y, row)| {
            let ay = win.y + y;
            let j = ay / step - y0;
            for (x, b) in row.iter_mut().enumerate() {
                let ax = win.x + x;
                let i = ax / step - x0;
                if !covered[j * cells_x + i] {
                    let (f, g) = exact(ax as f64, ay as f64);
                    *b = !map.inside(f.0, f.1) || !map.inside(g.0, g.1);
                }
            }
        });
    blank.iter().any(|b| *b).then_some(blank)
}

/// The grid's step for `map`: the largest of 8, 4, 2 and 1 pixels at which
/// the cells it samples across the whole output stay within [`GRID_GAP`]
/// of the exact map at their centres.
fn grid_step(map: &LensMap) -> usize {
    let (w, h) = map.out;
    let mut step = MAP_STEP;
    while step > 1 {
        let worst = (0..STEP_SAMPLES * STEP_SAMPLES)
            .into_par_iter()
            .map(|n| {
                let (u, v) = (n % STEP_SAMPLES, n / STEP_SAMPLES);
                // A cell's corner, on the step's lattice.
                let x = (u * w / STEP_SAMPLES) / step * step;
                let y = (v * h / STEP_SAMPLES) / step * step;
                let s = step as f64;
                let (x, y) = (x as f64, y as f64);
                // Catmull-Rom at a cell's centre: −1/16, 9/16, 9/16, −1/16.
                const W: [f64; 4] = [-0.0625, 0.5625, 0.5625, -0.0625];
                let mut interp = [(0.0f64, 0.0f64); 3];
                for (r, wy) in W.iter().enumerate() {
                    for (m, wx) in W.iter().enumerate() {
                        let p = map.source_at(x + (m as f64 - 1.0) * s, y + (r as f64 - 1.0) * s);
                        for c in 0..3 {
                            interp[c].0 += wx * wy * p[c].0;
                            interp[c].1 += wx * wy * p[c].1;
                        }
                    }
                }
                let centre = map.source_at(x + s / 2.0, y + s / 2.0);
                let mut worst = 0.0f64;
                for c in 0..3 {
                    let d = (interp[c].0 - centre[c].0).hypot(interp[c].1 - centre[c].1);
                    if d.is_finite() {
                        worst = worst.max(d);
                    }
                }
                worst
            })
            .reduce(|| 0.0, f64::max);
        if worst <= GRID_GAP {
            break;
        }
        step /= 2;
    }
    step
}
