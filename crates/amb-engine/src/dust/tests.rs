// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the dust finder.

use super::line::MAX_LINE_PIECES;
use super::*;

/// A grainy sky with a soft gradient, made repeatably.
fn sky(w: usize, h: usize) -> Vec<f32> {
    let mut seed = 12345u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    let mut rgb = vec![0.0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let base = 0.3 + 0.1 * x as f32 / w as f32;
            let g = 1.0 + 0.06 * rand();
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[base * g; 3]);
        }
    }
    rgb
}

/// Timing on a 24 MP frame: `cargo test --release -p amb-engine
/// dust_24mp_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn dust_24mp_timing() {
    let (w, h) = (6000, 4000);
    let rgb = sky(w, h);
    let t = std::time::Instant::now();
    let d = find(&rgb, w, h, true, &DEFAULT_DUST);
    eprintln!("dust 24MP: {:?}, {} defects", t.elapsed(), d.len());
}

fn darken(rgb: &mut [f32], w: usize, pts: impl IntoIterator<Item = (usize, usize)>) {
    for (x, y) in pts {
        for c in 0..3 {
            rgb[(y * w + x) * 3 + c] *= 0.25;
        }
    }
}

fn near(d: &[Defect], x: f64, y: f64, r: f64) -> bool {
    d.iter().any(|d| {
        d.path
            .iter()
            .any(|p| (p.0 - x).hypot(p.1 - y) <= r + d.radius)
    })
}

#[test]
fn finds_specks_and_hairs_but_not_lines_or_grain() {
    let (w, h) = (800, 600);
    let mut rgb = sky(w, h);
    // Specks of 1 to 5 pixels across.
    let specks = [(100, 100, 1), (300, 120, 2), (500, 400, 3), (650, 200, 5)];
    for &(cx, cy, r) in &specks {
        darken(
            &mut rgb,
            w,
            (cx - r..=cx + r)
                .flat_map(|x| (cy - r..=cy + r).map(move |y| (x, y)))
                .filter(|&(x, y)| (x as f64 - cx as f64).hypot(y as f64 - cy as f64) <= r as f64),
        );
    }
    // A curved hair, 2 pixels wide and about 30 long.
    let hair: Vec<(usize, usize)> = (0..30)
        .flat_map(|t| {
            let x = 200 + t;
            let y = (400.0 + (t as f64 / 6.0).sin() * 6.0) as usize;
            [(x, y), (x, y + 1)]
        })
        .collect();
    darken(&mut rgb, w, hair);
    // A straight wire right across, which must stay.
    darken(&mut rgb, w, (0..w).map(|x| (x, 520)));
    let found = find(&rgb, w, h, true, &DEFAULT_DUST);
    for &(cx, cy, _) in &specks {
        assert!(
            near(&found, cx as f64, cy as f64, 2.0),
            "speck at {cx},{cy}: {found:?}"
        );
    }
    assert!(
        found
            .iter()
            .any(|d| d.is_hair() && near(std::slice::from_ref(d), 215.0, 403.0, 4.0)),
        "the hair"
    );
    assert!(
        !found
            .iter()
            .any(|d| d.path.iter().any(|p| (p.1 - 520.0).abs() < 3.0)),
        "the wire stays"
    );
    assert!(
        found.len() <= specks.len() + 2,
        "only the defects: {}",
        found.len()
    );
    // Every defect's pixels are covered by its radius around its path,
    // and its donor is clear of it.
    for d in &found {
        for &i in &d.pixels {
            let p = ((i % w) as f64, (i / w) as f64);
            assert!(distance_to_path(p, &d.path) <= d.radius);
        }
        assert!(d.donor.0.hypot(d.donor.1) > d.radius, "{d:?}");
    }
}

#[test]
fn a_clean_sky_has_none() {
    let (w, h) = (600, 400);
    assert!(find(&sky(w, h), w, h, true, &DEFAULT_DUST).is_empty());
}

#[test]
fn a_drawn_line_moves_onto_the_scratch() {
    let (w, h) = (600, 400);
    let mut rgb = sky(w, h);
    // A light scratch, 2 pixels wide, a little slanted.
    for x in 50..550 {
        let y = 200 + (x - 50) / 50;
        for c in 0..3 {
            rgb[(y * w + x) * 3 + c] *= 3.0;
            rgb[((y + 1) * w + x) * 3 + c] *= 3.0;
        }
    }
    // Drawn a few pixels off.
    let pieces = line(&rgb, w, h, (60.0, 195.0), (540.0, 213.0));
    assert_eq!(pieces.len(), 7, "pieces of 80 pixels at this size");
    for p in pieces.windows(2) {
        assert_eq!(p[0].path[1], p[1].path[0], "joined");
    }
    let (pa, pb) = (pieces[0].path[0], pieces[6].path[1]);
    let d = &pieces[0];
    assert!(
        (pa.1 - 200.5).abs() <= 1.0 && (pb.1 - 209.5).abs() <= 1.0,
        "{d:?}"
    );
    assert!(d.radius >= 1.5 && d.radius <= 4.0, "{d:?}");
    assert!(d.donor.1.abs() > d.radius, "{d:?}");
    // Over nothing, the line stays as drawn.
    let d = line(&sky(w, h), w, h, (60.0, 100.0), (540.0, 100.0));
    assert_eq!(
        (d[0].path[0], d[d.len() - 1].path[1]),
        ((60.0, 100.0), (540.0, 100.0))
    );
}

/// A round speck of `contrast` (log units) darker than the sky.
fn faint(rgb: &mut [f32], w: usize, cx: usize, cy: usize, contrast: f32) {
    for y in cy - 3..=cy + 3 {
        for x in cx - 3..=cx + 3 {
            if (x as f64 - cx as f64).hypot(y as f64 - cy as f64) <= 3.0 {
                for c in 0..3 {
                    rgb[(y * w + x) * 3 + c] *= (-contrast).exp();
                }
            }
        }
    }
}

#[test]
fn a_box_looks_harder_than_the_whole_image() {
    let (w, h) = (800, 600);
    let mut rgb = sky(w, h);
    faint(&mut rgb, w, 400, 300, 0.07);
    let all = find(&rgb, w, h, true, &DEFAULT_DUST);
    assert!(!near(&all, 400.0, 300.0, 3.0), "missed by default: {all:?}");
    let area = (350, 250, 450, 350);
    let found = find_in(&rgb, w, h, true, &GUIDED_DUST, area);
    assert!(near(&found, 400.0, 300.0, 2.0), "{found:?}");
    // In whole-image coordinates: the pixels are where the speck is.
    let d = found
        .iter()
        .find(|d| near(std::slice::from_ref(d), 400.0, 300.0, 2.0))
        .expect("the speck");
    assert!(
        d.pixels
            .iter()
            .all(|&i| (i % w).abs_diff(400) <= 3 && (i / w).abs_diff(300) <= 3),
        "{d:?}"
    );
    // A box elsewhere finds nothing of it.
    let away = find_in(&rgb, w, h, true, &GUIDED_DUST, (50, 50, 150, 150));
    assert!(!near(&away, 400.0, 300.0, 5.0), "{away:?}");
}

#[test]
fn a_stroke_only_returns_dust_in_its_band() {
    let (w, h) = (800, 600);
    let mut rgb = sky(w, h);
    faint(&mut rgb, w, 300, 300, 0.07);
    faint(&mut rgb, w, 500, 450, 0.07);
    let stroke = [(250.0, 300.0), (350.0, 300.0)];
    let found = find_along(&rgb, w, h, true, &GUIDED_DUST, &stroke, 20.0);
    assert!(near(&found, 300.0, 300.0, 2.0), "{found:?}");
    assert!(!near(&found, 500.0, 450.0, 8.0), "{found:?}");
}

#[test]
fn a_line_far_outside_the_picture_is_clipped_and_capped() {
    let (w, h) = (200, 100);
    let rgb = sky(w, h);
    let start = std::time::Instant::now();
    let d = line(&rgb, w, h, (-1e6, 0.0), (1e6, 1.0));
    assert!(start.elapsed().as_secs_f64() < 1.0, "{:?}", start.elapsed());
    assert!(!d.is_empty() && d.len() <= MAX_LINE_PIECES, "{}", d.len());
    // Every piece lies inside the picture.
    assert!(d.iter().all(|p| (0.0..=w as f64).contains(&p.centre.0)));
    assert!(line(&rgb, w, h, (-1e6, -5.0), (1e6, -4.0)).is_empty());
    assert!(line(&rgb, w, h, (f64::NAN, 0.0), (10.0, 1.0)).is_empty());
    assert!(line(&rgb, w, h, (0.0, f64::INFINITY), (10.0, 1.0)).is_empty());
    // A brush wider than the picture is cut to it, whatever its size.
    let stroke = [(100.0, 50.0)];
    find_along(&rgb, w, h, true, &GUIDED_DUST, &stroke, 1e300);
    find_along(&rgb, w, h, true, &GUIDED_DUST, &stroke, f64::NAN);
}
