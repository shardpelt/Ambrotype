// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the line detector and the Upright solver.

use super::*;

#[test]
fn guided_finds_the_sliders_that_straighten_the_guides() {
    use crate::transform::{DEFAULT_STRENGTHS as TK, Transform};
    let (w, h) = (3000usize, 2000usize);
    let truth = Transform {
        vertical: -40.0,
        rotate: 3.0,
        ..Transform::default()
    };
    // Lines that are vertical (and one horizontal) after `truth`, drawn
    // where they are on the frame before it.
    let back = truth.forward(w, h, &TK).unwrap().inverse().unwrap();
    let guide = |a: (f64, f64), b: (f64, f64)| {
        let (pa, pb) = (back.apply(a.0, a.1), back.apply(b.0, b.1));
        Segment {
            a: (pa.0 / w as f64, pa.1 / h as f64),
            b: (pb.0 / w as f64, pb.1 / h as f64),
        }
    };
    let guides = [
        guide((600.0, 300.0), (600.0, 1700.0)),
        guide((2300.0, 200.0), (2300.0, 1800.0)),
    ];
    let g = guided(&guides, w, h, None, &TK).unwrap();
    assert!((g.vertical + 40.0).abs() <= 1.0, "{g:?}");
    assert!(g.horizontal == 0.0, "{g:?}");
    assert!((g.rotate - 3.0).abs() < 0.05, "{g:?}");
    assert!(g.worst_degrees < 0.1, "{g:?}");
    // One guide only turns the photo.
    let one = guided(&guides[..1], w, h, None, &TK).unwrap();
    assert_eq!(one.vertical, 0.0);
    assert!(one.worst_degrees < 0.1, "{one:?}");
    assert!(guided(&[], w, h, None, &TK).is_none());
}

const K: UprightStrengths = DEFAULT_STRENGTHS;
const F: f64 = 35.0 / 21.6335;

/// What a pinhole camera turned by `alpha` (about x), `beta` (about y)
/// and `roll` (degrees) sees of a scene in front of it: H = K·R·K⁻¹.
fn camera(alpha: f64, beta: f64, roll: f64) -> Homography {
    let (sa, ca) = alpha.to_radians().sin_cos();
    let (sb, cb) = beta.to_radians().sin_cos();
    let rx = Homography([[1.0, 0.0, 0.0], [0.0, ca, -sa], [0.0, sa, ca]]);
    let ry = Homography([[cb, 0.0, sb], [0.0, 1.0, 0.0], [-sb, 0.0, cb]]);
    let kk = Homography([[F, 0.0, 0.0], [0.0, F, 0.0], [0.0, 0.0, 1.0]]);
    let ki = Homography([[1.0 / F, 0.0, 0.0], [0.0, 1.0 / F, 0.0], [0.0, 0.0, 1.0]]);
    crate::transform::rotation(roll.to_radians()).mul(&kk.mul(&ry.mul(&rx)).mul(&ki))
}

/// Lines of a building seen through `distort` (normalised coordinates).
fn building(distort: &Homography) -> Vec<Segment> {
    let mut out = Vec::new();
    for i in -4..=4 {
        let x = i as f64 * 0.15;
        out.push(Segment {
            a: distort.apply(x, -0.5),
            b: distort.apply(x, 0.5),
        });
    }
    for j in -3..=3 {
        let y = j as f64 * 0.12;
        out.push(Segment {
            a: distort.apply(-0.6, y),
            b: distort.apply(0.6, y),
        });
    }
    // A diagonal roof line and a short clutter line, to be ignored.
    out.push(Segment {
        a: distort.apply(-0.6, -0.5),
        b: distort.apply(0.0, -0.8),
    });
    out
}

fn angles_after(k: &Keystone, segs: &[Segment]) -> (f64, f64) {
    let h = k.matrix().unwrap();
    let (mut worst_v, mut worst_h) = (0.0f64, 0.0f64);
    for s in segs {
        let a = h.apply(s.a.0, s.a.1);
        let b = h.apply(s.b.0, s.b.1);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if (dx / len).abs() < 0.4 {
            worst_v = worst_v.max((dx / len).abs());
        } else if (dy / len).abs() < 0.4 {
            worst_h = worst_h.max((dy / len).abs());
        }
    }
    (worst_v.asin().to_degrees(), worst_h.asin().to_degrees())
}

#[test]
fn full_undoes_a_tilted_and_turned_camera() {
    // A camera tilted up 12°, turned 6° and rolled 3°.
    let distort = camera(12.0, -6.0, 3.0);
    let segs = building(&distort);
    let (v0, h0) = angles_after(
        &Keystone {
            alpha: 0.0,
            beta: 0.0,
            theta: 0.0,
            focal: F,
        },
        &segs,
    );
    assert!(v0 > 5.0 && h0 > 3.0, "{v0} {h0}");
    let k = solve(&segs, UprightMode::Full, F, &K).expect("a fit");
    let (v, h) = angles_after(&k, &segs);
    // Not all of it: the penalties that make the turns Lightroom's leave
    // about half a degree here.
    assert!(v < 0.6 && h < 0.6, "{v} {h} {k:?}");
}

#[test]
fn level_only_turns_and_vertical_leaves_horizontal_tilt() {
    let distort = camera(10.0, 0.0, 4.0);
    let segs = building(&distort);
    let level = solve(&segs, UprightMode::Level, F, &K).unwrap();
    assert_eq!((level.alpha, level.beta), (0.0, 0.0));
    assert!((level.theta.to_degrees() + 4.0).abs() < 1.0, "{level:?}");
    let vertical = solve(&segs, UprightMode::Vertical, F, &K).unwrap();
    assert_eq!(vertical.beta, 0.0);
    let (v, _) = angles_after(&vertical, &segs);
    assert!(v < 1.1, "{v}");
    // A large roll is found too: the penalty on it levels off.
    for roll in [4.0, 8.0] {
        let segs = building(&camera(10.0, 0.0, roll));
        let k = solve(&segs, UprightMode::Vertical, F, &K).unwrap();
        let left = k.theta.to_degrees() + roll;
        assert!(left.abs() < 1.5, "{roll}: {left} left");
    }
    // Auto corrects less than Full.
    let auto = solve(&segs, UprightMode::Auto, F, &K).unwrap();
    let full = solve(&segs, UprightMode::Full, F, &K).unwrap();
    assert!(
        auto.alpha.abs() < full.alpha.abs() && auto.alpha.abs() > 0.3 * full.alpha.abs(),
        "{auto:?} {full:?}"
    );
}

#[test]
fn too_few_lines_mean_no_correction() {
    let segs = [Segment {
        a: (0.0, -0.1),
        b: (0.01, 0.1),
    }];
    assert!(solve(&segs, UprightMode::Full, F, &K).is_none());
    assert!(solve(&[], UprightMode::Off, F, &K).is_none());
}

/// Lightroom 16's own turns of the trial's two charts (Results 20:
/// degrees of tilt, sideways and roll), found here from the same charts.
/// Two solves of one photo in Lightroom differ by up to 0.75°.
#[test]
fn the_trials_charts_are_turned_as_lightrooms() {
    let turn = |chart: &amb_testkit::dng::LinearImage, mode| {
        let (w, h) = (chart.width as usize, chart.height as usize);
        let (w, h, small) = shrink(&chart.data, w, h, ANALYSIS_EDGE);
        let segs = detect(&luminance(&small), w, h, None, &K);
        let focal = K.default_focal_35mm / (0.5 * 43.267);
        let k = solve(&segs, mode, focal, &K).expect("a turn");
        [k.alpha, k.beta, k.theta].map(f64::to_degrees)
    };
    let close = |got: [f64; 3], want: [f64; 3], within: f64| {
        let off = (0..3).map(|i| (got[i] - want[i]).abs()).fold(0.0, f64::max);
        assert!(off < within, "{got:?} {want:?}");
    };
    let facade = amb_testkit::patterns::keystone();
    close(turn(&facade, UprightMode::Vertical), [16.3, 0.0, 1.9], 0.5);
    close(turn(&facade, UprightMode::Full), [16.3, 0.7, 1.9], 1.2);
    close(turn(&facade, UprightMode::Level), [0.0, 0.0, 2.1], 0.5);
    close(turn(&facade, UprightMode::Auto), [14.0, -0.8, 2.3], 1.5);
    // A straight grid stays as it is.
    let grid = amb_testkit::patterns::edges();
    close(turn(&grid, UprightMode::Full), [0.0, 0.0, 0.0], 0.15);
}

/// A line of `length` through `(x, y)`, `degrees` off horizontal.
fn line(x: f64, y: f64, length: f64, degrees: f64) -> Segment {
    let (s, c) = degrees.to_radians().sin_cos();
    let (dx, dy) = (0.5 * length * c, 0.5 * length * s);
    Segment {
        a: (x - dx, y - dy),
        b: (x + dx, y + dy),
    }
}

#[test]
fn few_or_scattered_vertical_lines_only_level() {
    // A horizon 1.5° off, short lines around it, and one leaning post.
    let mut segs = vec![line(0.0, 0.1, 1.2, 1.5), line(0.2, 0.3, 0.3, 88.0 + 7.0)];
    segs.extend((0..8).map(|i| line(-0.5 + 0.1 * i as f64, 0.4, 0.1, i as f64 - 6.0)));
    let modes = [
        UprightMode::Auto,
        UprightMode::Full,
        UprightMode::Level,
        UprightMode::Vertical,
    ];
    for mode in modes {
        let k = solve(&segs, mode, F, &K).expect("levelled");
        assert_eq!((k.alpha, k.beta), (0.0, 0.0), "{mode:?}");
        assert!((k.theta.to_degrees() - 1.5).abs() < 0.01, "{mode:?} {k:?}");
    }
    // Branches: many lines, in every direction, and none long.
    let branches: Vec<Segment> = (0..60)
        .map(|i| {
            let t = i as f64;
            let (x, y) = (0.6 * (t * 2.4).sin(), 0.5 * (t * 1.7).cos());
            line(x, y, 0.25, 66.0 + 48.0 * (t * 0.414).fract())
        })
        .collect();
    for mode in modes {
        assert!(solve(&branches, mode, F, &K).is_none(), "{mode:?}");
    }
}

#[test]
fn auto_makes_part_of_a_tilt_and_hardly_any_of_a_small_one() {
    let share = |tilt: f64| {
        let segs = building(&camera(tilt, 0.0, 0.0));
        let of = |mode| solve(&segs, mode, F, &K).unwrap().alpha;
        of(UprightMode::Auto) / of(UprightMode::Vertical)
    };
    assert!((0.7..0.8).contains(&share(12.0)), "{}", share(12.0));
    assert!(share(1.0) < 0.3, "{}", share(1.0));
}

#[test]
fn detector_finds_the_edges_of_a_drawn_box() {
    // A light box with a 5° turn on a dark ground.
    let (w, h) = (400, 300);
    let (s, c) = 5f64.to_radians().sin_cos();
    let v: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f64 - 200.0, (i / w) as f64 - 150.0);
            let (u, t) = (x * c + y * s, -x * s + y * c);
            if u.abs() < 120.0 && t.abs() < 80.0 {
                0.8
            } else {
                0.1
            }
        })
        .collect();
    let segs = detect(&v, w, h, None, &K);
    assert!(segs.len() >= 4, "{segs:?}");
    let d = 0.5 * (w as f64).hypot(h as f64);
    let long = segs.iter().filter(|s| s.length() * d > 140.0).count();
    assert!(long >= 4, "{segs:?}");
    for seg in &segs {
        let (dx, dy) = (seg.b.0 - seg.a.0, seg.b.1 - seg.a.1);
        let ang = dy.atan2(dx).to_degrees().rem_euclid(90.0);
        assert!((ang - 5.0).abs() < 1.0, "{ang} {seg:?}");
    }
}
