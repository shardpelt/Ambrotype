// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightroom Classic 16's Glow (`Glow`, `GlowStyle`, `GlowSpread`,
//! `GlowRange`, `GlowWarmth`, `GlowDirection`, `GlowDirectionalSoftness`),
//! ours, not Adobe's: every number below is fitted to its renders of a chart
//! of lights and one of colours (`11-detail-effects`, `19e-local`,
//! 2026-12-12), where every style stays within 0.0006 of linear light (RMS).
//!
//! A pixel's tone ([`TONE`]) decides how much of it glows: a smoothstep on
//! the sRGB-encoded tone, moved by Range, and up to [`BOOST`] times more near
//! white. That light is spread and added (Bloom, Halation in orange, Motion
//! along a direction, Streak both ways along it); Diffusion mixes the bright
//! tones with a blurred copy of high contrast instead.
//!
//! The light to blur is read from a reduced copy, as Lightroom does (a quarter
//! of the charts' 2048 pixels; that the share follows the photo's size is
//! our guess), so a light of a few pixels loses its boost. Motion and Streak
//! read every pixel, and see black outside the photo.
//!
//! Measured at Glow 50 (Bloom at 25, 50 and 100 too) and with the other
//! sliders at their ends; Range, Spread and Warmth were swept on Bloom and
//! are taken over to the other styles.

use rayon::prelude::*;

use super::directional::sample;
use crate::buffer::{Image, Tile};
use crate::filters::{exact_gaussian_plan, gaussian_blur, gaussian_by, transpose};
use crate::math::{smoothstep, srgb_decode, srgb_encode};

/// What the glow looks like (`GlowStyle`'s numbers, 0 to 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    Diffusion,
    #[default]
    Bloom,
    Halation,
    Motion,
    Streak,
}

impl Style {
    pub fn of(v: f64) -> Style {
        match v.round() as i64 {
            0 => Style::Diffusion,
            2 => Style::Halation,
            3 => Style::Motion,
            4 => Style::Streak,
            _ => Style::Bloom,
        }
    }
}

/// The settings, in Lightroom's units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Styled {
    /// `Glow`, 0..100.
    pub amount: f64,
    pub style: Style,
    /// 0..100 (50): how far the light goes.
    pub spread: f64,
    /// 0..100 (50): which tones glow, 0 only the brightest.
    pub range: f64,
    /// -100 (blue) to 100 (orange).
    pub warmth: f64,
    /// Degrees, -180..180: 0 to the right, 90 down.
    pub direction: f64,
    /// 0..100 (50): how soft a smear is across.
    pub softness: f64,
}

impl Default for Styled {
    fn default() -> Self {
        Styled {
            amount: 0.0,
            style: Style::Bloom,
            spread: 50.0,
            range: 50.0,
            warmth: 0.0,
            direction: 0.0,
            softness: 50.0,
        }
    }
}

/// A pixel's tone from its linear channels.
const TONE: [f32; 3] = [0.25, 0.5, 0.25];
/// Light near white glows `1 + BOOST` times as much, from the first linear
/// tone to the second: it stands for what clipping took.
const BOOST: f32 = 3.98;
const BOOST_TONES: (f32, f32) = (0.719, 0.992);
/// How far Range 0 and Range 100 move the tones that glow (sRGB-encoded,
/// where the smoothstep starts and where it ends).
const RANGE_0: (f32, f32) = (0.361, 0.332);
const RANGE_100: (f32, f32) = (-0.413, -0.360);
/// The tones that glow at Range 50 in each style.
const BLOOM_TONES: (f32, f32) = (0.434, 0.784);
const HALATION_TONES: (f32, f32) = (0.626, 0.952);
const LINE_TONES: (f32, f32) = (0.283, 0.642);
const DIFFUSION_TONES: (f32, f32) = (0.220, 0.587);
/// Blur sigmas at Spread 50, as a share of the photo's long edge.
const BLOOM_SIGMA: f32 = 32.67 / 2048.0;
const HALATION_SIGMA: f32 = 13.78 / 2048.0;
const DIFFUSION_SIGMA: f32 = 16.61 / 2048.0;
/// Where Motion's and Streak's light has faded to 1/e, the same way.
const LINE_LENGTH: f32 = 138.4 / 2048.0;
/// A smear's sigma across at Softness 100, and the least it gets.
const SOFT_SIGMA: f32 = 6.4 / 2048.0;
const SOFT_LEAST: f32 = 0.66 / 2048.0;
/// The logarithm of a size against Spread 50's is `a * u + b * u * u - c`,
/// `u` from 0 to 1: a third at 0, nearly seven times at 100.
const SPREAD: [f32; 3] = [1.190, 1.785, 1.041];
/// Halation's light per channel.
const HALATION_TINT: [f32; 3] = [1.0, 0.4, 0.13];
/// What Warmth at 100 and at -100 adds to each channel's light.
const WARM: [f32; 3] = [0.4, 0.12, -0.4];
const COOL: [f32; 3] = [-0.3, -0.09, 0.3];
/// Diffusion's share of the blurred copy at Glow 100, and the encoded tones
/// over which that copy goes from black to white (a smoothstep,
/// itself sRGB-encoded).
const DIFFUSION_MIX: f32 = 0.702;
const DIFFUSION_COPY: (f32, f32) = (0.071, 0.847);
/// How many lengths a smear is followed (1 % is left) and how many sigmas a
/// blur, for region renders.
const LINE_REACH: f32 = 4.6;
const BLUR_REACH: f32 = 3.0;
/// The long edge of the copy the blurred styles read.
const COPY_EDGE: f32 = 512.0;

impl Styled {
    pub fn is_neutral(&self) -> bool {
        self.amount.is_nan() || self.amount <= 0.0
    }

    fn share(v: f64) -> f32 {
        (v.clamp(0.0, 100.0) / 100.0) as f32
    }

    /// A size at Spread 50, in pixels of an image with this long edge.
    fn size(&self, at_50: f32, long_edge: f32) -> f32 {
        let u = Self::share(self.spread);
        at_50 * long_edge * (SPREAD[0] * u + SPREAD[1] * u * u - SPREAD[2]).exp()
    }

    /// The style's encoded tones, moved by Range.
    fn tones(&self) -> (f32, f32) {
        let (lo, hi) = match self.style {
            Style::Diffusion => DIFFUSION_TONES,
            Style::Bloom => BLOOM_TONES,
            Style::Halation => HALATION_TONES,
            Style::Motion | Style::Streak => LINE_TONES,
        };
        let u = 2.0 * Self::share(self.range) - 1.0;
        let end = if u < 0.0 { RANGE_0 } else { RANGE_100 };
        (lo + end.0 * u.abs(), hi + end.1 * u.abs())
    }

    /// How much of each channel's light the style and Warmth add.
    fn tint(&self) -> [f32; 3] {
        let w = (self.warmth.clamp(-100.0, 100.0) / 100.0) as f32;
        let end = if w < 0.0 { COOL } else { WARM };
        let style = match self.style {
            Style::Halation => HALATION_TINT,
            _ => [1.0; 3],
        };
        [0, 1, 2].map(|c| style[c] * (1.0 + w.abs() * end[c]))
    }

    /// A smear's sigma across, in pixels.
    fn across(&self, long_edge: f32) -> f32 {
        (SOFT_SIGMA * Self::share(self.softness)).max(SOFT_LEAST) * long_edge
    }

    /// How far the glow reads around a pixel of an image with this long edge.
    pub fn reach(&self, long_edge: f32) -> usize {
        if self.is_neutral() {
            return 0;
        }
        let blur = |sigma| BLUR_REACH * self.size(sigma, long_edge);
        let r = match self.style {
            Style::Diffusion => blur(DIFFUSION_SIGMA),
            Style::Bloom => blur(BLOOM_SIGMA),
            Style::Halation => blur(HALATION_SIGMA),
            Style::Motion | Style::Streak => {
                LINE_REACH * self.size(LINE_LENGTH, long_edge) + BLUR_REACH * self.across(long_edge)
            }
        };
        (r.ceil() as usize + 2).min(long_edge as usize)
    }
}

fn tone(p: &[f32]) -> f32 {
    (TONE[0] * p[0] + TONE[1] * p[1] + TONE[2] * p[2]).clamp(0.0, 1.0)
}

/// Add the glow to `img` (linear light, 1 is white), which is `tile` of the
/// full output.
pub fn apply(img: &mut Image, g: &Styled, tile: &Tile) {
    if g.is_neutral() || img.width == 0 || img.height == 0 {
        return;
    }
    let (w, h) = (img.width, img.height);
    let long = tile.full_width.max(tile.full_height) as f32;
    let amount = Styled::share(g.amount);
    let (lo, hi) = g.tones();
    let tint = g.tint();
    let diffusion = g.style == Style::Diffusion;
    let sigma = match g.style {
        Style::Diffusion => Some(DIFFUSION_SIGMA),
        Style::Bloom => Some(BLOOM_SIGMA),
        Style::Halation => Some(HALATION_SIGMA),
        Style::Motion | Style::Streak => None,
    };
    // How much of a pixel glows (Diffusion: how far its light moves).
    let glows = |t: f32| {
        if diffusion {
            let (a, b) = DIFFUSION_COPY;
            srgb_decode(smoothstep(a, b, srgb_encode(t))) / t.max(1e-6)
        } else {
            let (a, b) = BOOST_TONES;
            smoothstep(lo, hi, srgb_encode(t)) * (1.0 + BOOST * smoothstep(a, b, t))
        }
    };
    let grid = Grid::new(
        tile,
        (w, h),
        sigma.map_or(1, |_| (long / COPY_EDGE) as usize),
    );
    let copy: Vec<Vec<f32>> = (0..3)
        .into_par_iter()
        .map(|c| grid.reduce(img, c))
        .collect();
    let source: Vec<f32> = (0..copy[0].len())
        .into_par_iter()
        .map(|i| glows(tone(&[copy[0][i], copy[1][i], copy[2][i]])))
        .collect();
    let light: Vec<Vec<f32>> = copy
        .into_par_iter()
        .map(|mut plane| {
            for (v, s) in plane.iter_mut().zip(&source) {
                *v *= s;
                if diffusion {
                    *v = v.min(1.0);
                }
            }
            match sigma {
                Some(sigma) => grid.blur(&plane, g.size(sigma, long)),
                None => smear(&plane, (w, h), g, tile, long),
            }
        })
        .collect();
    img.rgb
        .par_chunks_exact_mut(3)
        .enumerate()
        .for_each(|(i, p)| {
            if diffusion {
                let mix = amount * DIFFUSION_MIX * smoothstep(lo, hi, srgb_encode(tone(p)));
                for c in 0..3 {
                    p[c] += mix * (tint[c] * light[c][i] - p[c].clamp(0.0, 1.0));
                }
            } else {
                for c in 0..3 {
                    p[c] += amount * tint[c] * light[c][i];
                }
            }
        });
}

/// The reduced copy of an image: blocks of `f` pixels on the full output's
/// own grid, so a region's blocks are the full render's.
struct Grid {
    f: usize,
    from: (usize, usize),
    size: (usize, usize),
    copy: (usize, usize),
}

impl Grid {
    fn new(tile: &Tile, (w, h): (usize, usize), f: usize) -> Grid {
        let f = f.max(1);
        let from = (tile.x % f, tile.y % f);
        Grid {
            f,
            from,
            size: (w, h),
            copy: ((w + from.0).div_ceil(f), (h + from.1).div_ceil(f)),
        }
    }

    /// The blocks' mean light in channel `c`, each pixel cut to 0..1.
    fn reduce(&self, img: &Image, c: usize) -> Vec<f32> {
        let ((w, h), (cw, ch)) = (self.size, self.copy);
        let mut out = vec![0.0f32; cw * ch];
        out.par_chunks_exact_mut(cw)
            .enumerate()
            .for_each(|(by, row)| {
                let y0 = (by * self.f).saturating_sub(self.from.1);
                let y1 = ((by + 1) * self.f - self.from.1).min(h);
                for (bx, v) in row.iter_mut().enumerate() {
                    let x0 = (bx * self.f).saturating_sub(self.from.0);
                    let x1 = ((bx + 1) * self.f - self.from.0).min(w);
                    let sum: f32 = (y0..y1)
                        .flat_map(|y| (x0..x1).map(move |x| (y * w + x) * 3 + c))
                        .map(|i| img.rgb[i].clamp(0.0, 1.0))
                        .sum();
                    *v = sum / ((y1 - y0) * (x1 - x0)) as f32;
                }
            });
        out
    }

    /// The copy blurred by `sigma` (the image's pixels), at the image's size.
    fn blur(&self, plane: &[f32], sigma: f32) -> Vec<f32> {
        let ((w, _), (cw, ch), f) = (self.size, self.copy, self.f as f32);
        // Reading between the blocks blurs a little by itself (f²/6).
        let between = if self.f > 1 { f * f / 6.0 } else { 0.0 };
        let own = (sigma * sigma - between).max(0.0).sqrt() / f;
        let soft = gaussian_by(plane, cw, ch, &exact_gaussian_plan(own));
        if self.f == 1 {
            return soft;
        }
        let mut out = vec![0.0f32; w * self.size.1];
        out.par_chunks_exact_mut(w)
            .enumerate()
            .for_each(|(y, row)| {
                let v = ((y + self.from.1) as f32 + 0.5) / f - 0.5;
                for (x, o) in row.iter_mut().enumerate() {
                    let u = ((x + self.from.0) as f32 + 0.5) / f - 0.5;
                    *o = sample(&soft, cw, ch, u, v);
                }
            });
        out
    }
}

/// `plane` drawn out along the direction, fading as it goes (Streak: both
/// ways), and softened across it.
fn smear(plane: &[f32], (w, h): (usize, usize), g: &Styled, tile: &Tile, long: f32) -> Vec<f32> {
    let angle = (g.direction as f32).to_radians();
    let (dx, dy) = (angle.cos(), angle.sin());
    // Rows run across the smear, one after the other along it.
    let along_x = dx.abs() >= dy.abs();
    let (lines, n, at) = if along_x {
        (transpose(plane, w, h), h, tile.x)
    } else {
        (plane.to_vec(), w, tile.y)
    };
    let (major, minor) = if along_x { (dx, dy) } else { (dy, dx) };
    let slope = minor / major;
    let step = (1.0 + slope * slope).sqrt();
    let keep = (-step / g.size(LINE_LENGTH, long).max(1e-3)).exp();
    let mut out = vec![0.0f32; lines.len()];
    follow(&lines, &mut out, n, at, slope, keep, major < 0.0);
    if g.style == Style::Streak {
        follow(&lines, &mut out, n, at, slope, keep, major >= 0.0);
    }
    // Outside the photo is black across the smear too.
    let sigma = g.across(long) * step;
    let pad = (BLUR_REACH * sigma).ceil() as usize;
    out.par_chunks_exact_mut(n).for_each(|row| {
        let mut wide = vec![0.0f32; n + 2 * pad];
        wide[pad..pad + n].copy_from_slice(row);
        let soft = gaussian_blur(&wide, n + 2 * pad, 1, sigma);
        row.copy_from_slice(&soft[pad..pad + n]);
    });
    if along_x { transpose(&out, h, w) } else { out }
}

/// Add to `out` the light of `lines` (rows of `n`, the first one `at` in the
/// full output) carried from row to row, `keep` of it each step, sideways by
/// `slope`. A pixel gets the light of the ones before it, not its own, and
/// none comes from outside the photo.
fn follow(
    lines: &[f32],
    out: &mut [f32],
    n: usize,
    at: usize,
    slope: f32,
    keep: f32,
    backward: bool,
) {
    let rows = lines.len() / n;
    // Where a line that starts at 0 is sideways, in whole pixels of the full
    // output, so a region's lines are the full render's.
    let side = |row: usize| (slope * (at + row) as f32).round() as isize;
    let mut carried = vec![0.0f32; n];
    for i in 1..rows {
        let (row, from) = if backward {
            (rows - 1 - i, rows - i)
        } else {
            (i, i - 1)
        };
        let shift = side(row) - side(from);
        let light = &lines[from * n..][..n];
        carried = (0..n as isize)
            .map(|x| match usize::try_from(x - shift) {
                Ok(x) if x < n => light[x] + keep * (carried[x] - light[x]),
                _ => 0.0,
            })
            .collect();
        for (o, v) in out[row * n..][..n].iter_mut().zip(&carried) {
            *o += v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test kit's `lights` chart: white discs on a dark ground, a white
    /// line and a ramp.
    fn lights() -> Image {
        Image::from_fn(2048, 1536, |x, y| {
            let disc = [2i64, 4, 8, 16, 32, 64].iter().enumerate().any(|(i, r)| {
                let (dx, dy) = (x as i64 - 160 - 340 * i as i64, y as i64 - 400);
                dx * dx + dy * dy <= r * r
            });
            if disc || ((800..804).contains(&y) && (100..1948).contains(&x)) {
                [1.0; 3]
            } else if (1100..1300).contains(&y) {
                [0.01 + 0.99 * x as f32 / 2047.0; 3]
            } else {
                [0.005; 3]
            }
        })
    }

    const W: f64 = 100.0;

    /// What Lightroom Classic 16 added at points of that chart at Glow 50
    /// (`11-detail-effects`, linear ProPhoto, rendered 2026-12-03).
    #[test]
    fn each_style_spreads_light_as_lightrooms() {
        let s = |style, f: &dyn Fn(&mut Styled)| {
            let mut g = Styled {
                amount: 50.0,
                style,
                ..Styled::default()
            };
            f(&mut g);
            g
        };
        use Style::*;
        // Above the largest disc (near, far), above the line, on the ramp
        // (a light and a darker tone), and right of the 16 px disc.
        let points = [
            (1860, 310),
            (1860, 280),
            (700, 780),
            (1200, 1200),
            (600, 1250),
            (1226, 400),
        ];
        let cases: [(&str, Styled, [f32; 3], [f32; 6]); 14] = [
            (
                "bloom",
                s(Bloom, &|_| ()),
                [1.0; 3],
                [0.350, 0.062, 0.098, 0.294, 0.053, 0.090],
            ),
            (
                "range 0",
                s(Bloom, &|g| g.range = 0.0),
                [1.0; 3],
                [0.241, 0.042, 0.069, 0.0, 0.0, 0.061],
            ),
            (
                "range 100",
                s(Bloom, &|g| g.range = W),
                [1.0; 3],
                [0.350, 0.062, 0.098, 0.294, 0.139, 0.091],
            ),
            (
                "spread 0",
                s(Bloom, &|g| g.spread = 0.0),
                [1.0; 3],
                [0.013, 0.0, 0.061, 0.295, 0.056, 0.004],
            ),
            (
                "spread 100",
                s(Bloom, &|g| g.spread = W),
                [1.0; 3],
                [0.094, 0.089, 0.025, 0.111, 0.028, 0.021],
            ),
            (
                "cool",
                s(Bloom, &|g| g.warmth = -W),
                [0.7, 0.91, 1.3],
                [0.350, 0.062, 0.098, 0.294, 0.053, 0.090],
            ),
            (
                "warm",
                s(Bloom, &|g| g.warmth = W),
                [1.4, 1.12, 0.6],
                [0.350, 0.062, 0.098, 0.294, 0.053, 0.090],
            ),
            (
                "diffusion",
                s(Diffusion, &|_| ()),
                [1.0; 3],
                [0.0, 0.0, 0.0, 0.134, 0.064, 0.0],
            ),
            (
                "halation",
                s(Halation, &|_| ()),
                [1.0, 0.403, 0.13],
                [0.037, 0.0, 0.085, 0.151, 0.0, 0.013],
            ),
            (
                "motion",
                s(Motion, &|_| ()),
                [1.0; 3],
                [0.0, 0.0, 0.0, 0.261, 0.088, 0.417],
            ),
            (
                "motion soft",
                s(Motion, &|g| g.softness = W),
                [1.0; 3],
                [0.0, 0.0, 0.002, 0.261, 0.088, 0.384],
            ),
            (
                "motion down",
                s(Motion, &|g| g.direction = 90.0),
                [1.0; 3],
                [0.0, 0.0, 0.0, 0.157, 0.094, 0.0],
            ),
            (
                "motion 45",
                s(Motion, &|g| g.direction = 45.0),
                [1.0; 3],
                [0.0, 0.0, 0.0, 0.185, 0.092, 0.0],
            ),
            (
                "streak",
                s(Streak, &|_| ()),
                [1.0; 3],
                [0.0, 0.0, 0.0, 0.410, 0.267, 0.579],
            ),
        ];
        let before = lights();
        let tile = Tile::whole(2048, 1536);
        let mut off = Vec::new();
        for (name, g, tint, want) in &cases {
            let mut img = before.clone();
            apply(&mut img, g, &tile);
            for ((x, y), want) in points.iter().zip(want) {
                for (c, tint) in tint.iter().enumerate() {
                    let got = img.get(*x, *y)[c].min(1.0) - before.get(*x, *y)[c];
                    if (got - want * tint).abs() > 0.008 {
                        off.push(format!("{name} {x},{y} [{c}]: {got} for {}", want * tint));
                    }
                }
            }
        }
        assert!(off.is_empty(), "{off:#?}");
    }

    #[test]
    fn it_is_off_at_zero_and_a_region_matches_the_whole() {
        let whole = lights();
        let tile = Tile::whole(2048, 1536);
        let mut off = whole.clone();
        apply(&mut off, &Styled::default(), &tile);
        assert_eq!(off.rgb, whole.rgb);
        for (style, direction) in [
            (Style::Bloom, 0.0),
            (Style::Streak, 30.0),
            (Style::Motion, 100.0),
        ] {
            let g = Styled {
                amount: 80.0,
                style,
                direction,
                spread: 0.0,
                ..Styled::default()
            };
            let mut all = whole.clone();
            apply(&mut all, &g, &tile);
            let (x0, y0, r) = (1120, 360, g.reach(2048.0));
            let (x1, y1) = (x0 - r, y0 - r);
            let side = 2 * r + 40;
            let mut part = Image::from_fn(side, side, |x, y| whole.get(x + x1, y + y1));
            let at = Tile {
                x: x1,
                y: y1,
                ..tile
            };
            apply(&mut part, &g, &at);
            for (dx, dy) in [(0, 0), (20, 20), (39, 5)] {
                let (a, b) = (all.get(x0 + dx, y0 + dy)[1], part.get(r + dx, r + dy)[1]);
                assert!((a - b).abs() < 0.01, "{style:?} {dx},{dy}: {a} {b}");
            }
        }
    }
}
