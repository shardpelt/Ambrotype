// SPDX-License-Identifier: GPL-3.0-or-later
//! Upright: find a perspective correction from the photo's own lines
//! (`PerspectiveUpright` Auto, Level, Vertical and Full),
//! docs/design/transform.md.
//!
//! **Model v2 (ours, not Adobe's).**
//!
//! 1. The photo is shrunk to at most [`ANALYSIS_EDGE`] pixels (an
//!    integer-factor area average, so the editor and export see the same
//!    pixels) and lens-corrected, because straight lines must be straight.
//! 2. Straight edges are found with a small line-segment detector: pixels
//!    whose gradient is strong grow into regions of the same edge direction,
//!    and long, thin, well-filled regions become segments.
//! 3. A virtual camera is turned (tilt, then roll) until the near-vertical
//!    segments are vertical, then sideways until the near-horizontal ones are
//!    horizontal. The cost is the absolute angle left, not its square, so a
//!    line that fits no turn hardly pulls.
//!
//! The rules and constants are fitted to the turns Lightroom's Upright makes
//! (docs/lightroom-trial-plan.md, Results 20 and 21). Vertical is the tilt and
//! roll; Full adds the sideways turn; Auto makes part of the tilt and no
//! sideways turn. Level is the roll alone, of a fit of its own: the crop
//! tool's Level uses it, so it must find a crooked horizon whole. With few
//! near-vertical lines, or lines in every direction, every mode only levels,
//! by the longest horizontal line, or finds nothing. All of it is about the
//! picture held upright; the result is a [`crate::transform::Keystone`] for
//! the photo as stored, in front of the Transform sliders.

mod detect;

use crate::lens::{self, LensCorrections, LensStrengths};
use crate::raw::CameraImage;
use crate::transform::{Homography, Keystone, UprightMode};
use detect::{luminance, shrink};

pub use detect::detect;

/// Long edge of the analysis image, at most.
pub const ANALYSIS_EDGE: usize = 1024;

/// Detector and solver constants.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UprightStrengths {
    /// Smallest gradient (on the square root of luminance, white = 1) that
    /// can be part of an edge.
    pub gradient: f64,
    /// Largest difference in edge direction within one segment, degrees.
    pub direction_tolerance: f64,
    /// Shortest segment, as a fraction of the analysis image's long edge.
    pub min_length: f64,
    /// Segments within this many degrees of vertical count for the tilt and
    /// roll; also how far off the crop tool's guide lines may be.
    pub candidate: f64,
    /// Segments within this many degrees of horizontal count for the turns.
    pub horizontal_candidate: f64,
    /// Segments within this many degrees of horizontal count for Level, and
    /// for the roll when the vertical ones settle nothing.
    pub level_candidate: f64,
    /// A segment's weight is its length to this power.
    pub length_power: f64,
    /// How much a horizontal counts against a vertical in the tilt and roll.
    pub horizontal_share: f64,
    /// Below about this angle (degrees) the cost of a line that is off grows
    /// with its square, above it in proportion: for the tilt and roll, and
    /// for the sideways turn.
    pub soft: f64,
    pub sideways_soft: f64,
    /// Penalties against the mean cost (square degrees). The tilt and the
    /// sideways turn are taken times the focal length, in half diagonals, so
    /// a long lens tilts less. The roll's counts as one more line, this much
    /// of all the others' weight, that says the camera was level.
    pub tilt_penalty: f64,
    pub sideways_penalty: f64,
    pub roll_penalty: f64,
    /// Level's own `length_power`, `horizontal_share`, `soft` and
    /// `tilt_penalty`, without a roll penalty: a roll that lines off the
    /// centre share with the horizon is not taken for a tilt.
    pub level_length_power: f64,
    pub level_horizontal_share: f64,
    pub level_soft: f64,
    pub level_tilt_penalty: f64,
    /// Fewer near-vertical lines than this (total length, half diagonals)
    /// make no tilt, and fewer near-horizontal ones no sideways turn.
    pub min_lines: f64,
    /// The vertical lines settle a turn when at least `min_fitting` of their
    /// weight ends within `fitting` degrees of vertical.
    pub fitting: f64,
    pub min_fitting: f64,
    /// Shortest horizontal line (half diagonals) that levels a photo whose
    /// vertical ones settle nothing.
    pub min_level: f64,
    /// Auto makes at most this share of the tilt, and hardly any of one
    /// under `auto_knee` degrees.
    pub auto_share: f64,
    pub auto_knee: f64,
    /// Largest tilt and roll found, degrees.
    pub max_tilt: f64,
    pub max_roll: f64,
    /// Focal length (35 mm equivalent) when the photo doesn't say: 4/3 of
    /// half the diagonal, Lightroom's.
    pub default_focal_35mm: f64,
}

impl Default for UprightStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: UprightStrengths = UprightStrengths {
    gradient: 0.015,
    direction_tolerance: 22.5,
    min_length: 0.03,
    candidate: 25.0,
    horizontal_candidate: 10.0,
    level_candidate: 15.0,
    length_power: 2.0,
    horizontal_share: 0.1,
    soft: 0.6,
    sideways_soft: 3.0,
    tilt_penalty: 0.0016,
    sideways_penalty: 0.0005,
    roll_penalty: 0.6,
    level_length_power: 1.5,
    level_horizontal_share: 0.6,
    level_soft: 0.3,
    level_tilt_penalty: 0.0005,
    min_lines: 1.0,
    fitting: 2.0,
    min_fitting: 0.2,
    min_level: 0.5,
    auto_share: 0.8,
    auto_knee: 1.5,
    max_tilt: 35.0,
    max_roll: 20.0,
    default_focal_35mm: 28.845,
};

/// A straight edge, in normalised coordinates (centre 0, half diagonal 1,
/// y down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub a: (f64, f64),
    pub b: (f64, f64),
}

impl Segment {
    fn length(&self) -> f64 {
        (self.b.0 - self.a.0).hypot(self.b.1 - self.a.1)
    }
}

/// The Upright correction for `img` in `mode`: `None` when the mode isn't
/// solved from lines or the photo has too few of them.
pub fn analyse(
    img: &CameraImage,
    lc: &LensCorrections,
    lens_k: &LensStrengths,
    mode: UprightMode,
    k: &UprightStrengths,
) -> Option<Keystone> {
    if !mode.is_solved() || img.width < 16 || img.height < 16 {
        return None;
    }
    let (w, h, small) = shrink(&img.rgb, img.width, img.height, ANALYSIS_EDGE);
    let pass = lens::apply_camera(&small, w, h, img.shot.crop_factor, lc, lens_k);
    let lum = luminance(&pass.rgb);
    let segments = detect(&lum, pass.width, pass.height, pass.blank.as_deref(), k);
    let focal_35mm = img.shot.focal_35mm().unwrap_or(k.default_focal_35mm);
    let focal = focal_35mm / (0.5 * 43.267);
    solve_stored(&segments, img.metadata.orientation, mode, focal, k)
}

/// [`solve`] for lines found on a photo as stored, which `orientation` (the
/// EXIF code) turns upright: up and down in the picture is sideways in a
/// portrait photo's own pixels.
fn solve_stored(
    segments: &[Segment],
    orientation: u16,
    mode: UprightMode,
    focal: f64,
    k: &UprightStrengths,
) -> Option<Keystone> {
    let [x, y] = upright_axes(orientation);
    let turn = |p: (f64, f64)| (x[0] * p.0 + x[1] * p.1, y[0] * p.0 + y[1] * p.1);
    let upright: Vec<Segment> = segments
        .iter()
        .map(|s| Segment {
            a: turn(s.a),
            b: turn(s.b),
        })
        .collect();
    Some(solve(&upright, mode, focal, k)?.seen_through([x, y]))
}

/// The upright picture's x and y from a stored photo's, about the centre.
fn upright_axes(orientation: u16) -> [[f64; 2]; 2] {
    match orientation {
        2 => [[-1.0, 0.0], [0.0, 1.0]],
        3 => [[-1.0, 0.0], [0.0, -1.0]],
        4 => [[1.0, 0.0], [0.0, -1.0]],
        5 => [[0.0, 1.0], [1.0, 0.0]],
        6 => [[0.0, -1.0], [1.0, 0.0]],
        7 => [[0.0, -1.0], [-1.0, 0.0]],
        8 => [[0.0, 1.0], [-1.0, 0.0]],
        _ => [[1.0, 0.0], [0.0, 1.0]],
    }
}

/// The photo's long straight edges near horizontal or vertical (the lines
/// Upright fits), longest first, at most `max`: each as two points in
/// fractions of the (stored, lens-corrected) frame's width and height.
pub fn guide_lines(
    img: &CameraImage,
    lc: &LensCorrections,
    lens_k: &LensStrengths,
    k: &UprightStrengths,
    max: usize,
) -> Vec<[f64; 4]> {
    if img.width < 16 || img.height < 16 {
        return Vec::new();
    }
    let (w, h, small) = shrink(&img.rgb, img.width, img.height, ANALYSIS_EDGE);
    let pass = lens::apply_camera(&small, w, h, img.shot.crop_factor, lc, lens_k);
    let lum = luminance(&pass.rgb);
    let mut segs = detect(&lum, pass.width, pass.height, pass.blank.as_deref(), k);
    let near = k.candidate.to_radians().sin();
    segs.retain(|s| {
        let len = s.length();
        len > 0.0 && {
            let (ux, uy) = ((s.b.0 - s.a.0) / len, (s.b.1 - s.a.1) / len);
            ux.abs() < near || uy.abs() < near
        }
    });
    segs.sort_by(|a, b| b.length().total_cmp(&a.length()));
    segs.truncate(max);
    let (_, back) = crate::transform::normalising(pass.width, pass.height);
    let (fw, fh) = (pass.width as f64, pass.height as f64);
    segs.iter()
        .map(|s| {
            let a = back.apply(s.a.0, s.a.1);
            let b = back.apply(s.b.0, s.b.1);
            [
                (a.0 + 0.5) / fw,
                (a.1 + 0.5) / fh,
                (b.0 + 0.5) / fw,
                (b.1 + 0.5) / fh,
            ]
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Vertical,
    Horizontal,
}

/// A line Upright fits: its weight, and how far it is off its axis, degrees.
struct Line {
    segment: Segment,
    axis: Axis,
    weight: f64,
    off: f64,
}

/// How far `s` is from `axis` once `h` has moved it, −90 to 90 degrees.
/// `None` when an end comes behind the camera.
fn off_axis(h: &Homography, s: &Segment, axis: Axis) -> Option<f64> {
    let [.., p] = h.0;
    let behind = |(x, y): (f64, f64)| p[0] * x + p[1] * y + p[2] <= 0.05 * p[2];
    if behind(s.a) || behind(s.b) {
        return None;
    }
    let (a, b) = (h.apply(s.a.0, s.a.1), h.apply(s.b.0, s.b.1));
    let angle = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    let zero = if axis == Axis::Vertical { 90.0 } else { 0.0 };
    let off = (angle - zero + 90.0).rem_euclid(180.0) - 90.0;
    off.is_finite().then_some(off)
}

/// The correction Lightroom would find from the `segments` of an upright
/// picture in `mode`, for a camera of focal length `focal` half diagonals.
pub fn solve(
    segments: &[Segment],
    mode: UprightMode,
    focal: f64,
    k: &UprightStrengths,
) -> Option<Keystone> {
    if !mode.is_solved() {
        return None;
    }
    let level_k = UprightStrengths {
        length_power: k.level_length_power,
        horizontal_share: k.level_horizontal_share,
        horizontal_candidate: k.level_candidate,
        soft: k.level_soft,
        tilt_penalty: k.level_tilt_penalty,
        roll_penalty: 0.0,
        ..*k
    };
    let k = if mode == UprightMode::Level {
        &level_k
    } else {
        k
    };
    let none = Homography([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let widest = k.horizontal_candidate.max(k.level_candidate);
    let lines: Vec<Line> = segments
        .iter()
        .filter(|s| s.length() > 0.0)
        .filter_map(|s| {
            let near = |axis, within: f64| {
                let off = off_axis(&none, s, axis).filter(|off| off.abs() < within)?;
                Some((axis, off))
            };
            let (axis, off) =
                near(Axis::Vertical, k.candidate).or_else(|| near(Axis::Horizontal, widest))?;
            Some(Line {
                segment: *s,
                axis,
                weight: s.length().powf(k.length_power),
                off,
            })
        })
        .collect();
    let found = |alpha: f64, beta: f64, theta: f64| Keystone {
        alpha: alpha.to_radians(),
        beta: beta.to_radians(),
        theta: theta.to_radians(),
        focal,
    };
    let Some((tilt, roll)) = tilt_and_roll(&lines, focal, k) else {
        return level(&lines, k).map(|roll| found(0.0, 0.0, roll));
    };
    Some(match mode {
        UprightMode::Level => found(0.0, 0.0, roll),
        UprightMode::Full => found(tilt, sideways(&lines, tilt, roll, focal, k), roll),
        UprightMode::Auto => {
            let t2 = tilt * tilt;
            let share = k.auto_share * t2 / (t2 + k.auto_knee * k.auto_knee).max(1e-12);
            found(share * tilt, 0.0, roll)
        }
        _ => found(tilt, 0.0, roll),
    })
}

/// `|x|`, rounded off below `soft` (near x² there).
fn softened(x: f64, soft: f64) -> f64 {
    2.0 * soft * (x.hypot(soft) - soft)
}

/// The mean cost of what `lines` are off after the turn `p` (tilt, sideways,
/// roll; degrees), each weighing what `weight` says.
fn turn_cost(
    lines: &[Line],
    weight: impl Fn(&Line) -> f64,
    p: &[f64; 3],
    focal: f64,
    soft: f64,
) -> Option<f64> {
    /// What a line that leaves the camera's view counts as being off.
    const LOST: f64 = 60.0;
    let turn = Keystone {
        alpha: p[0].to_radians(),
        beta: p[1].to_radians(),
        theta: p[2].to_radians(),
        focal,
    };
    let h = turn.matrix()?;
    let (mut sum, mut total) = (0.0, 0.0);
    for l in lines {
        let w = weight(l);
        if w > 0.0 {
            let off = off_axis(&h, &l.segment, l.axis).unwrap_or(LOST);
            sum += w * softened(off, soft);
            total += w;
        }
    }
    (total > 0.0).then_some(sum / total)
}

/// The tilt and roll (degrees) the near-vertical lines settle; `None` when
/// they are few, or go every way.
fn tilt_and_roll(lines: &[Line], focal: f64, k: &UprightStrengths) -> Option<(f64, f64)> {
    let vertical = || lines.iter().filter(|l| l.axis == Axis::Vertical);
    if vertical().map(|l| l.segment.length()).sum::<f64>() < k.min_lines {
        return None;
    }
    let weight = |l: &Line| match l.axis {
        Axis::Vertical => l.weight,
        Axis::Horizontal if l.off.abs() < k.horizontal_candidate => l.weight * k.horizontal_share,
        Axis::Horizontal => 0.0,
    };
    let cost = |p: &[f64; 3]| {
        if p[0].abs() > k.max_tilt || p[2].abs() > k.max_roll {
            return f64::MAX;
        }
        turn_cost(lines, weight, p, focal, k.soft).map_or(f64::MAX, |c| {
            c + k.tilt_penalty * (p[0] * focal).powi(2) + k.roll_penalty * softened(p[2], k.soft)
        })
    };
    let free = [true, false, true];
    let first = nelder_mead(cost, [0.0; 3], free, 2.0);
    // Once more from there, for a tighter fit.
    let p = nelder_mead(cost, first, free, 0.5);
    let h = Keystone {
        alpha: p[0].to_radians(),
        beta: 0.0,
        theta: p[2].to_radians(),
        focal,
    }
    .matrix()?;
    let fits =
        |l: &&Line| off_axis(&h, &l.segment, l.axis).is_some_and(|off| off.abs() < k.fitting);
    let fitting: f64 = vertical().filter(fits).map(|l| l.weight).sum();
    let all: f64 = vertical().map(|l| l.weight).sum();
    (fitting >= k.min_fitting * all).then_some((p[0], p[2]))
}

/// Full's sideways turn (degrees), after the tilt and roll.
fn sideways(lines: &[Line], tilt: f64, roll: f64, focal: f64, k: &UprightStrengths) -> f64 {
    let counts = |l: &Line| l.axis == Axis::Horizontal && l.off.abs() < k.horizontal_candidate;
    let total: f64 = lines
        .iter()
        .filter(|l| counts(l))
        .map(|l| l.segment.length())
        .sum();
    if total < k.min_lines {
        return 0.0;
    }
    let weight = |l: &Line| if counts(l) { l.weight } else { 0.0 };
    let cost = |p: &[f64; 3]| {
        if p[1].abs() > k.max_tilt {
            return f64::MAX;
        }
        turn_cost(lines, weight, p, focal, k.sideways_soft).map_or(f64::MAX, |c| {
            c + k.sideways_penalty * (p[1] * focal).powi(2)
        })
    };
    // Two walls give two dips: look at every degree, then close in.
    let steps = k.max_tilt.floor() as i32;
    let start = (-steps..=steps)
        .map(|b| [tilt, b as f64, roll])
        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        .unwrap_or([tilt, 0.0, roll]);
    nelder_mead(cost, start, [false, true, false], 0.5)[1]
}

/// The roll (degrees) that levels the near-horizontal lines: their weighted
/// median, which is the longest line's own where one stands out. `None`
/// when all are short.
fn level(lines: &[Line], k: &UprightStrengths) -> Option<f64> {
    let mut flat: Vec<&Line> = lines
        .iter()
        .filter(|l| l.axis == Axis::Horizontal && l.off.abs() < k.level_candidate)
        .collect();
    let longest = flat.iter().map(|l| l.segment.length()).fold(0.0, f64::max);
    if longest < k.min_level {
        return None;
    }
    flat.sort_by(|a, b| a.off.total_cmp(&b.off));
    let half = 0.5 * flat.iter().map(|l| l.weight).sum::<f64>();
    let mut sum = 0.0;
    let middle = flat.iter().find(|l| {
        sum += l.weight;
        sum >= half
    })?;
    // The roll turns the photo counter-clockwise, and y points down.
    Some(middle.off)
}

/// Guided Upright's result: the Transform sliders that make the guides
/// vertical or horizontal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuidedSliders {
    /// `PerspectiveVertical`, `PerspectiveHorizontal` (−100..100) and
    /// `PerspectiveRotate` (−10..10 degrees).
    pub vertical: f64,
    pub horizontal: f64,
    pub rotate: f64,
    /// The largest angle a guide is still off by afterwards, degrees.
    pub worst_degrees: f64,
}

/// Guided Upright (**ours**): `guides` are lines the user drew on the
/// lens-corrected frame, as fractions of a `width`×`height` frame. Each is
/// made vertical or horizontal, whichever it is closer to, by the manual
/// Transform sliders: Rotate always, Vertical when two or more guides are
/// vertical, Horizontal when two or more are horizontal. Lightroom stores
/// its own guides in a way we can't read, so the result is the sliders,
/// which Lightroom reads. `shot` gives the focal length and the camera's own
/// crop, when they are known. `None` with no usable guide.
pub fn guided(
    guides: &[Segment],
    width: usize,
    height: usize,
    shot: &amb_lens::ShotInfo,
    k: &crate::transform::TransformStrengths,
) -> Option<GuidedSliders> {
    use crate::transform::Transform;
    let (w, h) = (width as f64, height as f64);
    type Point = (f64, f64);
    let lines: Vec<(Point, Point, Axis)> = guides
        .iter()
        .map(|g| ((g.a.0 * w, g.a.1 * h), (g.b.0 * w, g.b.1 * h)))
        .filter(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1) > 4.0)
        .map(|(a, b)| {
            let axis = if (b.1 - a.1).abs() >= (b.0 - a.0).abs() {
                Axis::Vertical
            } else {
                Axis::Horizontal
            };
            (a, b, axis)
        })
        .collect();
    if lines.is_empty() || width == 0 || height == 0 {
        return None;
    }
    let count = |axis: Axis| lines.iter().filter(|l| l.2 == axis).count();
    let free = [
        count(Axis::Vertical) >= 2,
        count(Axis::Horizontal) >= 2,
        true,
    ];
    // p: Vertical / 100, Horizontal / 100, Rotate / 10.
    let sliders = |p: &[f64; 3]| Transform {
        vertical: p[0] * 100.0,
        horizontal: p[1] * 100.0,
        rotate: p[2] * 10.0,
        focal_35mm: shot.focal_35mm(),
        sensor: shot.sensor,
        ..Transform::default()
    };
    let errors = |p: &[f64; 3]| -> Option<Vec<f64>> {
        let m = sliders(p).forward(width, height, k)?;
        lines
            .iter()
            .map(|(a, b, axis)| {
                let (pa, pb) = (m.apply(a.0, a.1), m.apply(b.0, b.1));
                let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
                let len = dx.hypot(dy);
                (len.is_finite() && len > 0.0)
                    .then(|| if *axis == Axis::Vertical { dx } else { dy } / len)
            })
            .collect()
    };
    let cost = |p: &[f64; 3]| -> f64 {
        if p.iter().any(|v| v.abs() > 1.0) {
            return f64::MAX;
        }
        match errors(p) {
            // A little pull towards no change settles what the guides don't.
            Some(e) => {
                e.iter().map(|r| r * r).sum::<f64>() + 1e-6 * p.iter().map(|v| v * v).sum::<f64>()
            }
            None => f64::MAX,
        }
    };
    let mut best = nelder_mead(cost, [0.0; 3], free, 0.05);
    // Restart once from the result, for a tighter fit.
    best = nelder_mead(cost, best, free, 0.01);
    let worst = errors(&best)?
        .iter()
        .map(|r| r.abs().min(1.0).asin().to_degrees())
        .fold(0.0, f64::max);
    let t = sliders(&best);
    let round = |v: f64, step: f64| (v / step).round() * step;
    Some(GuidedSliders {
        vertical: round(t.vertical, 1.0),
        horizontal: round(t.horizontal, 1.0),
        rotate: round(t.rotate, 0.01),
        worst_degrees: worst,
    })
}

/// Minimise `f` over the `free` coordinates from `start` (simplex steps of
/// `step`).
fn nelder_mead(
    f: impl Fn(&[f64; 3]) -> f64,
    start: [f64; 3],
    free: [bool; 3],
    step: f64,
) -> [f64; 3] {
    let dims: Vec<usize> = (0..3).filter(|i| free[*i]).collect();
    let mut simplex: Vec<([f64; 3], f64)> = vec![(start, f(&start))];
    for &d in &dims {
        let mut p = start;
        p[d] += step;
        simplex.push((p, f(&p)));
    }
    let n = dims.len();
    for _ in 0..400 {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let spread = simplex[n].1 - simplex[0].1;
        let size = simplex
            .iter()
            .map(|(p, _)| {
                dims.iter()
                    .map(|&d| (p[d] - simplex[0].0[d]).abs())
                    .fold(0.0, f64::max)
            })
            .fold(0.0, f64::max);
        if size < 1e-6 || (spread.abs() < 1e-14 && size < 1e-4) {
            break;
        }
        let mut centroid = [0.0; 3];
        for (p, _) in &simplex[..n] {
            for d in 0..3 {
                centroid[d] += p[d] / n as f64;
            }
        }
        let worst = simplex[n];
        let along = |t: f64| {
            let mut p = centroid;
            for d in 0..3 {
                p[d] = centroid[d] + t * (worst.0[d] - centroid[d]);
            }
            p
        };
        let r = along(-1.0);
        let fr = f(&r);
        if fr < simplex[0].1 {
            let e = along(-2.0);
            let fe = f(&e);
            simplex[n] = if fe < fr { (e, fe) } else { (r, fr) };
        } else if fr < simplex[n - 1].1 {
            simplex[n] = (r, fr);
        } else {
            let c = if fr < worst.1 {
                along(-0.5)
            } else {
                along(0.5)
            };
            let fc = f(&c);
            if fc < worst.1.min(fr) {
                simplex[n] = (c, fc);
            } else {
                let best = simplex[0].0;
                for item in simplex.iter_mut().skip(1) {
                    let mut p = best;
                    for d in 0..3 {
                        p[d] = best[d] + 0.5 * (item.0[d] - best[d]);
                    }
                    *item = (p, f(&p));
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex[0].0
}

#[cfg(test)]
mod tests;
