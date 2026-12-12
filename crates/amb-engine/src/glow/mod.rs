// SPDX-License-Identifier: GPL-3.0-or-later
//! Film glow on any photo: halation, bloom, diffusion, motion and streak
//! (`amb:Halation`, `amb:Bloom`, `amb:Diffusion`, `amb:GlowMotion`,
//! `amb:GlowStreak`, shaped by `amb:GlowSize`, `amb:GlowRange`,
//! `amb:GlowWarmth`, `amb:GlowDirection`, `amb:GlowSoftness`), in scene-linear light after Dehaze. Our own model, from
//! how film behaves as its makers describe it:
//!
//! - **Halation:** light that passes through the emulsion reflects off the
//!   film base and comes back into the bottom, red-sensitive layer, so bright
//!   highlights get a red-orange halo. Film with an anti-halation layer shows
//!   little; motion-picture film shot without its rem-jet layer (sold for
//!   stills) shows a lot. Only light well above the midtones is strong
//!   enough to make one.
//! - **Bloom:** light scattered in the emulsion and the lens: highlights
//!   spread a soft glow of their own colour over their surroundings.
//!
//! Lightroom 16's own Glow is a setting of its own, fitted to its renders
//! ([`styled`]).
//!
//! - **Diffusion:** a soft mist over the whole picture ([`diffusion`]).
//! - **Motion and Streak:** highlights smeared, or drawn out into thin
//!   lines, along a direction ([`directional`]).
//!
//! All act on light, so they come before the tone curve: a halo is as
//! bright as the light that made it, and a clipped lamp makes a wide one.
//! Sizes are relative to the photo's diagonal, so a preview, a 1:1 region
//! and the full render agree.

mod diffusion;
mod directional;
pub mod styled;

use rayon::prelude::*;

use crate::buffer::{Image, Tile};
use crate::filters::gaussian_blur;

/// The glow settings; see the file header. Ranges 0..100 unless noted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    pub halation: f64,
    pub bloom: f64,
    pub size: f64,
    /// `amb:Diffusion` (0), `amb:GlowMotion` (0), `amb:GlowStreak` (0).
    pub diffusion: f64,
    pub motion: f64,
    pub streak: f64,
    /// `amb:GlowRange` (50): which tones glow, 0 only the brightest.
    pub range: f64,
    /// `amb:GlowWarmth` (50): halation's colour, 0 orange to 100 deep red.
    pub warmth: f64,
    /// `amb:GlowDirection` 0..180 degrees (0), for Motion and Streak.
    pub direction: f64,
    /// `amb:GlowSoftness` (50): Motion and Streak's falloff.
    pub softness: f64,
    /// Lightroom's Glow (`Glow`, `GlowStyle`, ...).
    pub styled: styled::Styled,
}

impl Default for Glow {
    fn default() -> Self {
        Glow {
            halation: 0.0,
            bloom: 0.0,
            size: 50.0,
            diffusion: 0.0,
            motion: 0.0,
            streak: 0.0,
            range: 50.0,
            warmth: 50.0,
            direction: 0.0,
            softness: 50.0,
            styled: styled::Styled::default(),
        }
    }
}

impl Glow {
    pub fn is_neutral(&self) -> bool {
        !(self.halation > 0.0
            || self.bloom > 0.0
            || self.diffusion > 0.0
            || self.motion > 0.0
            || self.streak > 0.0
            || !self.styled.is_neutral())
    }
}

/// The glow a mask adds inside itself: the global glow's shape (Size, Range,
/// Warmth, Direction, Softness) with Bloom at `amount` (0..100) and every
/// other amount off. Bloom because it is the plain glow: a highlight's own
/// colour spread over its surroundings, which needs no colour or direction
/// choice that a single Amount slider could not give.
pub fn local(global: &Glow, amount: f64) -> Glow {
    Glow {
        halation: 0.0,
        bloom: amount,
        diffusion: 0.0,
        motion: 0.0,
        streak: 0.0,
        styled: styled::Styled {
            amount: 0.0,
            ..global.styled
        },
        ..*global
    }
}

/// The glow of a mask's `LocalGlow` (0..100): the photo's own style and
/// shape, as Grain takes its Size, at the mask's amount and nothing else.
pub fn local_styled(global: &Glow, amount: f64) -> Glow {
    let mut g = local(global, 0.0);
    g.styled.amount = amount;
    g
}

/// Scene-linear level (18 % grey = 0.18) above which light makes a halo:
/// about 2.5 stops over the midtones.
const HALATION_THRESHOLD: f32 = 1.0;
/// The halo's colour: mostly the red layer, some green, almost no blue.
const HALATION_TINT: [f32; 3] = [1.0, 0.32, 0.06];
/// Halation's colour at Warmth 0 (orange) and 100 (deep red); 50 is
/// [`HALATION_TINT`]. Relative weights, red first.
const TINT_ORANGE: [f32; 3] = [1.0, 0.55, 0.2];
const TINT_DEEP_RED: [f32; 3] = [1.0, 0.12, 0.06];
/// Range 0 raises a threshold to this many times itself (at most
/// [`RANGE_TOP`]); Range 100 lowers it to this many times.
const RANGE_RAISE: f32 = 1.5;
const RANGE_TOP: f32 = 0.95;
const RANGE_LOWER: f32 = 0.25;
/// Halation's strength at 100.
const HALATION_GAIN: f32 = 0.9;
/// Bloom starts lower: the scattered light of bright parts.
const BLOOM_THRESHOLD: f32 = 0.5;
/// Bloom's strength at 100.
const BLOOM_GAIN: f32 = 0.6;
/// Blur sigmas at GlowSize 50 on the reference diagonal (24 MP), pixels:
/// halation is a tight ring, bloom a wide haze.
const HALATION_SIGMA: f32 = 18.0;
const BLOOM_SIGMA: f32 = 60.0;

/// GlowSize 0..100 as a factor on the sigmas: 0.25× to 4×, 1× at 50.
fn size_factor(size: f64) -> f32 {
    4f32.powf((size.clamp(0.0, 100.0) as f32 - 50.0) / 50.0)
}

/// A threshold `t` moved by Range 0..100: 0 only the brightest, 50 `t`, 100
/// down into the midtones. Piecewise linear.
fn range_threshold(t: f32, range: f64) -> f32 {
    let r = range.clamp(0.0, 100.0) as f32;
    if r <= 50.0 {
        // Never below `t`: a threshold already past the top stays where it is.
        let lo = (RANGE_RAISE * t).min(RANGE_TOP).max(t);
        lo + (t - lo) * (r / 50.0)
    } else {
        t + (RANGE_LOWER * t - t) * ((r - 50.0) / 50.0)
    }
}

/// Halation's colour for Warmth 0..100, piecewise linear through
/// [`HALATION_TINT`] at 50.
fn halation_tint(warmth: f64) -> [f32; 3] {
    let k = warmth.clamp(0.0, 100.0) as f32;
    let (a, b, u) = if k <= 50.0 {
        (TINT_ORANGE, HALATION_TINT, k / 50.0)
    } else {
        (HALATION_TINT, TINT_DEEP_RED, (k - 50.0) / 50.0)
    };
    [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * u)
}

/// The blurs' sigmas in this image's pixels, for `scale` (the full output's
/// [`Tile::scale`]).
fn sigmas(g: &Glow, scale: f32) -> (f32, f32) {
    let f = size_factor(g.size) * scale;
    ((HALATION_SIGMA * f).max(0.5), (BLOOM_SIGMA * f).max(0.5))
}

/// How far the stage reads around a pixel (for region renders).
pub fn reach(g: &Glow, scale: f32) -> usize {
    if g.is_neutral() {
        return 0;
    }
    let (h, b) = sigmas(g, scale);
    let mut r = 0.0f32;
    if g.halation > 0.0 {
        r = r.max(h);
    }
    if g.bloom > 0.0 {
        r = r.max(b);
    }
    if g.diffusion > 0.0 {
        r = r.max(diffusion::sigma(b));
    }
    let mut reach = 3.0 * r;
    let (motion, streak) = directional::lengths(b);
    if g.motion > 0.0 {
        reach = reach.max(motion);
    }
    if g.streak > 0.0 {
        reach = reach.max(streak);
    }
    // The long edge is at most the diagonal.
    (reach.ceil() as usize + 2) + g.styled.reach(scale * crate::local::REFERENCE_DIAGONAL)
}

/// The light above `threshold`, per pixel (one plane, from luminance) or per
/// channel.
fn above(img: &Image, threshold: f32, per_channel: bool) -> Vec<Vec<f32>> {
    let w = crate::buffer::luminance_weights();
    if per_channel {
        (0..3)
            .map(|c| {
                img.rgb
                    .par_chunks_exact(3)
                    .map(|p| (p[c] - threshold).max(0.0))
                    .collect()
            })
            .collect()
    } else {
        vec![
            img.rgb
                .par_chunks_exact(3)
                .map(|p| (w[0] * p[0] + w[1] * p[1] + w[2] * p[2] - threshold).max(0.0))
                .collect(),
        ]
    }
}

/// Add the glow to `img` (scene-linear), for an image that is `tile` of the
/// full output: halation, bloom, then diffusion, motion and streak.
pub fn apply_in(img: &mut Image, g: &Glow, tile: &Tile) {
    if g.is_neutral() || img.width == 0 || img.height == 0 {
        return;
    }
    styled::apply(img, &g.styled, tile);
    if g.halation > 0.0 || g.bloom > 0.0 {
        halation_and_bloom(img, g, tile);
    }
    let (_, bs) = sigmas(g, tile.scale());
    if g.diffusion > 0.0 {
        diffusion::apply_diffusion(img, g, bs);
    }
    if g.motion > 0.0 || g.streak > 0.0 {
        directional::apply_directional(img, g, bs, tile);
    }
}

fn halation_and_bloom(img: &mut Image, g: &Glow, tile: &Tile) {
    let (w, h) = (img.width, img.height);
    let (hs, bs) = sigmas(g, tile.scale());
    let halo = (g.halation > 0.0).then(|| {
        let src = above(img, range_threshold(HALATION_THRESHOLD, g.range), false).remove(0);
        gaussian_blur(&src, w, h, hs)
    });
    let bloom = (g.bloom > 0.0).then(|| {
        above(img, range_threshold(BLOOM_THRESHOLD, g.range), true)
            .into_iter()
            .map(|p| gaussian_blur(&p, w, h, bs))
            .collect::<Vec<_>>()
    });
    let tint = halation_tint(g.warmth);
    let kh = HALATION_GAIN * (g.halation.clamp(0.0, 100.0) / 100.0) as f32;
    let kb = BLOOM_GAIN * (g.bloom.clamp(0.0, 100.0) / 100.0) as f32;
    img.rgb
        .par_chunks_exact_mut(3)
        .enumerate()
        .for_each(|(i, p)| {
            if let Some(halo) = &halo {
                for c in 0..3 {
                    p[c] += kh * tint[c] * halo[i];
                }
            }
            if let Some(bloom) = &bloom {
                for c in 0..3 {
                    p[c] += kb * bloom[c][i];
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the code gave before the glow styles existed.
    const PINNED_SUM: f64 = 1447.222824417;

    /// A dark frame with one bright lamp in the middle.
    fn lamp(w: usize, h: usize) -> Image {
        let mut img = Image {
            width: w,
            height: h,
            rgb: vec![0.05; w * h * 3],
        };
        for y in h / 2 - 2..h / 2 + 2 {
            for x in w / 2 - 2..w / 2 + 2 {
                img.rgb[(y * w + x) * 3..][..3].copy_from_slice(&[8.0, 8.0, 8.0]);
            }
        }
        img
    }

    fn at(img: &Image, x: usize, y: usize) -> [f32; 3] {
        let i = (y * img.width + x) * 3;
        [img.rgb[i], img.rgb[i + 1], img.rgb[i + 2]]
    }

    #[test]
    fn halation_puts_a_red_halo_around_a_lamp_and_leaves_the_dark_alone() {
        let (w, h) = (200, 200);
        let mut img = lamp(w, h);
        let g = Glow {
            halation: 100.0,
            ..Glow::default()
        };
        apply_in(&mut img, &g, &Tile::whole(7211, 1));
        let near = at(&img, w / 2 + 6, h / 2);
        assert!(near[0] > 0.06, "a halo next to the lamp: {near:?}");
        assert!(
            near[0] > near[1] && near[1] > near[2],
            "red-orange: {near:?}"
        );
        let far = at(&img, 5, 5);
        assert!(
            (far[0] - 0.05).abs() < 1e-4,
            "the far corner untouched: {far:?}"
        );
    }

    #[test]
    fn bloom_keeps_the_light_s_colour_and_nothing_changes_at_zero() {
        let (w, h) = (200, 200);
        let mut img = lamp(w, h);
        let before = img.clone();
        apply_in(&mut img, &Glow::default(), &Tile::whole(w, h));
        assert_eq!(img.rgb, before.rgb);
        let g = Glow {
            bloom: 100.0,
            ..Glow::default()
        };
        apply_in(&mut img, &g, &Tile::whole(7211, 1));
        let near = at(&img, w / 2 + 10, h / 2);
        assert!(
            near[0] > 0.05 && (near[0] - near[2]).abs() < 1e-5,
            "{near:?}"
        );
    }

    #[test]
    fn the_glow_scales_with_the_photo() {
        let g = Glow {
            halation: 50.0,
            ..Glow::default()
        };
        let small = reach(&g, Tile::whole(1500, 1000).scale());
        let big = reach(&g, Tile::whole(6000, 4000).scale());
        assert!(big > 3 * small, "{small} {big}");
        assert_eq!(reach(&Glow::default(), 1.0), 0);
    }

    /// A fixed frame: a gradient with a few bright dots.
    fn pinned_frame() -> Image {
        let (w, h) = (64usize, 48usize);
        let mut img = Image {
            width: w,
            height: h,
            rgb: vec![0.0; w * h * 3],
        };
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                img.rgb[i] = 0.02 + 0.4 * x as f32 / w as f32;
                img.rgb[i + 1] = 0.03 + 0.3 * y as f32 / h as f32;
                img.rgb[i + 2] = 0.05;
            }
        }
        for (dx, dy) in [(10usize, 10usize), (40, 20), (30, 38), (55, 8)] {
            let i = (dy * w + dx) * 3;
            img.rgb[i..i + 3].copy_from_slice(&[6.0, 5.0, 4.0]);
        }
        img
    }

    #[test]
    fn glow_output_is_pinned_at_the_default_styles() {
        let mut img = pinned_frame();
        let g = Glow {
            halation: 60.0,
            bloom: 40.0,
            size: 50.0,
            ..Glow::default()
        };
        apply_in(&mut img, &g, &Tile::whole(64, 48));
        let sum: f64 = img.rgb.iter().map(|&v| v as f64).sum();
        println!("CHECKSUM {sum:.9}");
        assert!((sum - PINNED_SUM).abs() < 1e-9, "{sum:.9}");
    }

    fn glow_of(f: impl Fn(&mut Glow)) -> Glow {
        let mut g = Glow::default();
        f(&mut g);
        g
    }

    fn changed(a: &Image, b: &Image) -> usize {
        a.rgb
            .chunks_exact(3)
            .zip(b.rgb.chunks_exact(3))
            .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| (x - y).abs() > 1e-4))
            .count()
    }

    #[test]
    fn each_new_style_changes_pixels_and_is_neutral_at_zero() {
        let styles: [fn(&mut Glow, f64); 3] = [
            |g, v| g.diffusion = v,
            |g, v| g.motion = v,
            |g, v| g.streak = v,
        ];
        for style in styles {
            let before = lamp(120, 120);
            let mut img = before.clone();
            apply_in(&mut img, &glow_of(|g| style(g, 0.0)), &Tile::whole(7211, 1));
            assert_eq!(img.rgb, before.rgb);
            apply_in(
                &mut img,
                &glow_of(|g| style(g, 80.0)),
                &Tile::whole(7211, 1),
            );
            assert!(changed(&img, &before) > 0);
        }
    }

    /// The light added `dx`, `dy` pixels from the lamp's centre.
    fn spread(dir: f64, kind: fn(&mut Glow)) -> (f32, f32) {
        let (w, h) = (160, 160);
        let before = lamp(w, h);
        let mut img = before.clone();
        let g = glow_of(|g| {
            kind(g);
            g.direction = dir;
        });
        apply_in(&mut img, &g, &Tile::whole(3000, 2000));
        let d = |x: usize, y: usize| at(&img, x, y)[0] - at(&before, x, y)[0];
        (d(w / 2 + 12, h / 2), d(w / 2, h / 2 + 12))
    }

    #[test]
    fn direction_sets_the_way_motion_and_streak_run() {
        for kind in [
            |g: &mut Glow| g.motion = 100.0,
            |g: &mut Glow| g.streak = 100.0,
        ] {
            let (x0, y0) = spread(0.0, kind);
            assert!(x0 > 2.0 * y0 && x0 > 0.0, "{x0} {y0}");
            let (x90, y90) = spread(90.0, kind);
            assert!(y90 > 2.0 * x90 && y90 > 0.0, "{x90} {y90}");
        }
    }

    #[test]
    fn a_wider_range_glows_more_pixels() {
        let mut frame = lamp(160, 160);
        // A midtone patch that only a wide range lights.
        for y in 20..40 {
            for x in 20..40 {
                frame.rgb[(y * 160 + x) * 3..][..3].copy_from_slice(&[0.45, 0.45, 0.45]);
            }
        }
        let count = |range: f64| {
            let mut img = frame.clone();
            let g = glow_of(|g| {
                g.bloom = 100.0;
                g.range = range;
            });
            apply_in(&mut img, &g, &Tile::whole(3000, 2000));
            changed(&img, &frame)
        };
        assert!(count(100.0) > count(0.0), "{} {}", count(100.0), count(0.0));
    }

    #[test]
    fn warmth_moves_the_halo_from_orange_to_red() {
        let ratio = |warmth: f64| {
            let before = lamp(200, 200);
            let mut img = before.clone();
            let g = glow_of(|g| {
                g.halation = 80.0;
                g.warmth = warmth;
            });
            apply_in(&mut img, &g, &Tile::whole(7211, 1));
            let (a, b) = (at(&img, 106, 100), at(&before, 106, 100));
            (a[0] - b[0]) / (a[1] - b[1])
        };
        assert!(ratio(100.0) > ratio(0.0), "{} {}", ratio(100.0), ratio(0.0));
    }

    #[test]
    fn a_region_render_agrees_with_the_whole() {
        let (w, h) = (400usize, 300usize);
        let mut frame = lamp(w, h);
        for (dx, dy) in [(90usize, 70usize), (300, 220)] {
            frame.rgb[(dy * w + dx) * 3..][..3].copy_from_slice(&[6.0, 5.0, 4.0]);
        }
        let g = glow_of(|g| {
            g.motion = 70.0;
            g.streak = 70.0;
            g.diffusion = 40.0;
            g.direction = 35.0;
        });
        // Streak's half-length is past 32 px here, so it blurs downscaled.
        let full = Tile::whole(w, h);
        let mut whole = frame.clone();
        apply_in(&mut whole, &g, &full);
        let (x0, y0, tw, th) = (37usize, 21usize, 260usize, 200usize);
        let mut part = Image {
            width: tw,
            height: th,
            rgb: Vec::new(),
        };
        for y in 0..th {
            let i = ((y0 + y) * w + x0) * 3;
            part.rgb.extend_from_slice(&frame.rgb[i..i + tw * 3]);
        }
        let tile = Tile {
            x: x0,
            y: y0,
            ..full
        };
        apply_in(&mut part, &g, &tile);
        let margin = reach(&g, full.scale());
        assert!(margin > 32 && margin < th / 2);
        let mut worst = 0.0f32;
        for y in margin..th - margin {
            for x in margin..tw - margin {
                let a = at(&part, x, y);
                let b = at(&whole, x0 + x, y0 + y);
                worst = worst.max((0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max));
            }
        }
        assert!(worst < 1e-4, "{worst}");
    }
}
