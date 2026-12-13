// SPDX-License-Identifier: GPL-3.0-or-later
//! Texture and Clarity against what Lightroom Classic 16 does to our own
//! edges chart (`amb_testkit::patterns::edges`, 2048 × 1536, a raw at default
//! settings, 2026-12-13): the contrast left, in stops, as a share of what the
//! chart has. Numbers measured on its renders, no pixels of them.

use super::*;

const K: LocalStrengths = DEFAULT_STRENGTHS;

/// The chart's bands of checkers: 0.02, 0.18 and 0.7 of white, 384 px high
/// each, with four boards of 8 × 8 squares of [`SQUARE`] pixels.
const BAND: usize = 384;
const BOARD: usize = 480;
const SQUARE: usize = 40;

fn chart() -> Image {
    let c = amb_testkit::patterns::edges();
    Image::from_fn(c.width as usize, c.height as usize, |x, y| {
        c.get(x as u32, y as u32)
    })
}

fn stops(img: &Image, x: usize, y: usize) -> f32 {
    img.get(x, y)[1].max(1e-6).log2()
}

/// Stops between the light and the dark squares of a board, at their middles.
fn board(img: &Image, band: usize, board: usize) -> f32 {
    let at = |cx: usize, cy: usize| {
        let x = 64 + board * BOARD + cx * SQUARE + SQUARE / 2;
        stops(img, x, band * BAND + 32 + cy * SQUARE + SQUARE / 2)
    };
    let squares = (2..6).flat_map(|cy| (2..6).map(move |cx| (cx, cy)));
    squares
        .map(|(cx, cy)| {
            if (cx + cy) % 2 == 0 {
                at(cx, cy)
            } else {
                -at(cx, cy)
            }
        })
        .sum::<f32>()
        / 8.0
}

/// How much the grating of 64, 16 or 6 px (0, 1, 2) swings, in stops.
fn grating(img: &Image, which: usize) -> f32 {
    let row: Vec<f32> = (64..192)
        .map(|x| stops(img, which * 256 + x, 1340))
        .collect();
    let mean = row.iter().sum::<f32>() / row.len() as f32;
    (row.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / row.len() as f32).sqrt()
}

/// Contrast after over before: the middle band's first three boards, then
/// the gratings.
fn left(texture: f64, clarity: f64) -> Vec<f32> {
    let before = chart();
    let mut after = before.clone();
    let p = LocalContrast { texture, clarity };
    apply_in(&mut after, &p, &K, &Tile::of(&before), None, false);
    let boards = (0..3).map(|b| board(&after, 1, b) / board(&before, 1, b));
    let gratings = (0..3).map(|g| grating(&after, g) / grating(&before, g));
    boards.chain(gratings).collect()
}

#[test]
fn contrast_moves_as_lightrooms() {
    for (texture, clarity, lightroom, by) in [
        (100.0, 0.0, [1.45, 1.19, 1.08, 1.21, 1.29, 1.46], 0.2),
        (-100.0, 0.0, [0.61, 0.84, 0.93, 0.82, 0.75, 0.59], 0.2),
        (0.0, 100.0, [1.85, 1.65, 1.33, 1.73, 1.78, 1.80], 0.3),
        (0.0, -100.0, [0.29, 0.30, 0.34, 0.34, 0.33, 0.32], 0.2),
    ] {
        let ours = left(texture, clarity);

        for (o, l) in ours.iter().zip(lightroom) {
            assert!(
                (o - l).abs() < by,
                "{texture} {clarity}: {ours:.2?} for {lightroom:?}"
            );
        }
    }
}

/// Clarity does little near white, both ways, and its negative side nothing
/// in deep shadows: the first board of the 0.7 band and of the 0.02 one.
#[test]
fn clarity_fades_by_brightness_as_lightrooms() {
    let before = chart();
    for (clarity, band, lightroom) in [(100.0, 2, 1.27), (-100.0, 2, 0.70), (-100.0, 0, 0.94)] {
        let mut after = before.clone();
        let p = LocalContrast {
            texture: 0.0,
            clarity,
        };
        apply_in(&mut after, &p, &K, &Tile::of(&before), None, false);
        let ours = board(&after, band, 0) / board(&before, band, 0);
        assert!(
            (ours - lightroom).abs() < 0.25,
            "{clarity}, band {band}: {ours} for {lightroom}"
        );
    }
}

/// Softening evens out light, so the photo gets no darker: the chart's mean
/// light before the base curve, after over before. In plain stops −100 took
/// 1.5 % of it here, and 4 % of ten raws' where Lightroom takes 1.6 %.
#[test]
fn negative_clarity_keeps_the_light_as_lightrooms() {
    let before = chart();
    let mean = |img: &Image| {
        let light = img.luminance();
        light.iter().map(|&y| f64::from(y)).sum::<f64>() / light.len() as f64
    };
    for (clarity, lightroom) in [(-25.0, 1.0018), (-50.0, 1.0058), (-100.0, 1.0106)] {
        let mut after = before.clone();
        let p = LocalContrast {
            texture: 0.0,
            clarity,
        };
        apply_in(&mut after, &p, &K, &Tile::of(&before), None, false);
        let ours = mean(&after) / mean(&before);
        assert!(
            (ours - lightroom).abs() < 0.004,
            "{clarity}: {ours} for {lightroom}"
        );
    }
}

/// A part of a photo, with the coarse half measured on a quarter-size copy of
/// the whole, is what the whole gives there.
#[test]
fn a_part_matches_the_whole() {
    let photo = chart();
    let small = Image::from_fn(photo.width / 4, photo.height / 4, |x, y| {
        let mut sum = [0.0f32; 3];
        for (dx, dy) in (0..16).map(|i| (i % 4, i / 4)) {
            let p = photo.get(4 * x + dx, 4 * y + dy);
            sum.iter_mut().zip(p).for_each(|(s, v)| *s += v / 16.0);
        }
        sum
    });
    let full = (photo.width, photo.height);
    for (texture, clarity) in [(60.0, 80.0), (-40.0, -100.0), (100.0, 0.0)] {
        let p = LocalContrast { texture, clarity };
        let mut whole = photo.clone();
        apply_in(&mut whole, &p, &K, &Tile::of(&photo), None, false);
        let coarse = measure(&small, &p, &K, full);
        assert!(coarse.is_none() || needs_whole(&p), "{p:?}");
        let margin = reach(&p, &K, Tile::of(&photo).scale());
        let (x0, y0, w, h) = (640, 448, 768, 640);
        let tile = Tile {
            x: x0,
            y: y0,
            ..Tile::of(&photo)
        };
        let mut part = Image::from_fn(w, h, |x, y| photo.get(x0 + x, y0 + y));
        apply_in(&mut part, &p, &K, &tile, coarse.as_ref(), false);
        assert!(2 * margin < h, "{margin}");
        for (x, y) in (margin..h - margin).flat_map(|y| (margin..w - margin).map(move |x| (x, y))) {
            let (a, b) = (stops(&part, x, y), stops(&whole, x0 + x, y0 + y));
            assert!((a - b).abs() < 2e-3, "{p:?} at {x},{y}: {a} for {b}");
        }
    }
}
