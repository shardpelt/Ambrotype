// SPDX-License-Identifier: GPL-3.0-or-later
//! Transform: Lightroom's manual Transform sliders (`PerspectiveVertical`,
//! `PerspectiveHorizontal`, `PerspectiveRotate`, `PerspectiveAspect`,
//! `PerspectiveScale`, `PerspectiveX`, `PerspectiveY`), docs/design/transform.md.
//!
//! **Model v2 (ours, fitted to Lightroom Classic 16's renders).** The sliders
//! build one homography on the lens-corrected frame, in stored orientation,
//! before the crop:
//!
//! 1. Rotate turns the photo about its centre;
//! 2. Vertical and Horizontal keystone it about the centre, in proportion to
//!    the slider, and stretch it along the keystone's direction
//!    ([`keystone`]);
//! 3. Aspect stretches it vertically (positive) or horizontally (negative),
//!    keeping its area;
//! 4. Scale scales it about the centre;
//! 5. X and Y move it.
//!
//! An Upright correction comes first: Lightroom's own, when the sidecar
//! keeps its matrix for the mode ([`stored_upright`]), or else the one found
//! from the photo's lines ([`crate::upright`]), as a [`Keystone`].
//!
//! The renderer needs the inverse: for each output position, where to sample
//! the lens-corrected frame. [`crate::lens::apply_camera_cropped`] composes
//! it into its single resampling pass: output pixel → crop → transformed
//! frame → this map → lens-corrected frame → lens maps → source.
//!
//! Strengths and signs are kept in [`TransformStrengths`]. All of them are
//! measured: Lightroom's own matrix for each step was recovered from its
//! renders (the trial's `8-transform`, `14-upright` and `18-last`,
//! 2026-12-12), and ours is within 0.0004 of it in every entry at 35 mm.

/// Strength and sign constants, fitted later against Lightroom sweeps.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TransformStrengths {
    /// The keystone at Vertical or Horizontal ±100: how much the scale
    /// changes over half the frame's diagonal.
    pub max_keystone: f64,
    /// The keystone's most at ±100 for a long lens, as the tangent of the
    /// camera's tilt it stands for (tilt = keystone × focal length in half
    /// diagonals). One photo at 54 mm gives it; 32 and 35 mm stay under it.
    pub max_tilt_tangent: f64,
    /// The focal length taken when the photo doesn't tell, as a 35 mm
    /// equivalent.
    pub focal_35mm: f64,
    /// Aspect ±100: the ratio of the vertical to the horizontal stretch
    /// (−100 the other way round). ±50 is halfway: 1.1.
    pub max_aspect: f64,
    /// X or Y ±100: the move as a fraction of the frame's width or height,
    /// times its diagonal over its short side. Lightroom's ±50 moves 0.375
    /// of a 4:3 frame and 0.405 of a 3:2 one, on both axes (trial sessions
    /// `8-transform` and `14-upright`, 2026-12-11): 0.45 × that ratio.
    pub max_offset: f64,
    /// Signs: +1 keeps the sense described on each field of [`Transform`].
    pub vertical_sign: f64,
    pub horizontal_sign: f64,
    pub rotate_sign: f64,
    pub offset_y_sign: f64,
}

impl Default for TransformStrengths {
    fn default() -> Self {
        DEFAULT_STRENGTHS
    }
}

pub const DEFAULT_STRENGTHS: TransformStrengths = TransformStrengths {
    max_keystone: 0.6,
    max_tilt_tangent: 1.337,
    focal_35mm: 35.0,
    max_aspect: 1.2,
    max_offset: 0.45,
    vertical_sign: 1.0,
    horizontal_sign: 1.0,
    rotate_sign: 1.0,
    offset_y_sign: 1.0,
};

/// Half the diagonal of a 35 mm film frame, in mm.
const HALF_DIAGONAL_35MM: f64 = 0.5 * 43.267;

/// The keystone also stretches the photo along its direction, as a camera
/// turned by that much would, but for a focal length that grows with the
/// slider `v` (0..1): √(a + b·v + c·v²) half diagonals at 35 mm. Lightroom's,
/// from its renders of the facade at seven settings (±10 to ±100, and both
/// sliders at 50), within 0.0003 of every stretch.
const STRETCH_FOCAL: [f64; 3] = [0.6124, 3.174, 1.271];

/// How fast that focal length follows the photo's own: a + b·v. From two
/// raws, at 32 and 54 mm (the stretch within 0.012 at ±50 and ±100).
const STRETCH_FOLLOWS: [f64; 2] = [1.57, 0.14];

/// Vertical and Horizontal together (each −1..1), in normalised coordinates,
/// for a camera of `focal` half diagonals: the scale falls by the keystone
/// along its direction, the centre stays, and the photo is stretched along
/// that direction only.
fn keystone(vertical: f64, horizontal: f64, focal: f64, k: &TransformStrengths) -> Homography {
    let (h, v) = (k.horizontal_sign * horizontal, k.vertical_sign * vertical);
    let slider = h.hypot(v);
    if slider == 0.0 {
        return Homography::IDENTITY;
    }
    let (ux, uy) = (h / slider, v / slider);
    let p = slider * k.max_keystone.min(k.max_tilt_tangent / focal);
    let [a, b, c] = STRETCH_FOCAL;
    let follows = STRETCH_FOLLOWS[0] + STRETCH_FOLLOWS[1] * slider;
    let f = (a + b * slider + c * slider * slider).sqrt()
        + follows * (focal - k.focal_35mm / HALF_DIAGONAL_35MM);
    let s = 1.0_f64.hypot(p * f.max(0.0)) - 1.0;
    Homography([
        [1.0 + s * ux * ux, s * ux * uy, 0.0],
        [s * ux * uy, 1.0 + s * uy * uy, 0.0],
        [-p * ux, -p * uy, 1.0],
    ])
}

/// The Transform panel's sliders, as stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// `PerspectiveVertical` −100..100: negative widens the top (straightens
    /// verticals that lean together, as in a photo taken looking up).
    pub vertical: f64,
    /// `PerspectiveHorizontal` −100..100: positive makes the right side taller.
    pub horizontal: f64,
    /// `PerspectiveRotate` −10..10 degrees: positive turns the photo
    /// clockwise on screen (Lightroom's +10 is our old −10 exactly).
    pub rotate: f64,
    /// `PerspectiveAspect` −100..100: positive stretches vertically.
    pub aspect: f64,
    /// `PerspectiveScale` 50..150 percent.
    pub scale: f64,
    /// `PerspectiveX`, `PerspectiveY` −100..100: positive moves the photo
    /// right and up.
    pub offset_x: f64,
    pub offset_y: f64,
    /// `PerspectiveUpright`.
    pub upright_mode: UprightMode,
    /// The Upright correction found for this photo ([`crate::upright`]),
    /// applied before the sliders. Filled in at render time.
    pub upright: Option<Keystone>,
    /// Lightroom's own correction for the mode, as its sidecar keeps it
    /// (`UprightTransform_N`, [`stored_upright`]). With one, nothing is
    /// found from the photo's lines: it is the Upright correction.
    pub upright_stored: Option<Homography>,
    /// The photo's focal length as a 35 mm equivalent, when it is known.
    /// Filled in at render time.
    pub focal_35mm: Option<f64>,
    /// The camera's whole sensor against the photo
    /// ([`amb_lens::ShotInfo::sensor`]), which the sliders work on as
    /// Lightroom's do. Filled in at render time.
    pub sensor: Option<(f64, f64)>,
}

/// Lightroom's Upright modes (`PerspectiveUpright` 0..5: Off, Auto, Full,
/// Level, Vertical, Guided; the order of neither its menu nor this list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UprightMode {
    #[default]
    Off,
    /// Balanced: level and perspective, not all the way.
    Auto,
    /// Level only (a rotation).
    Level,
    /// Level and vertical perspective.
    Vertical,
    /// Level, vertical and horizontal perspective.
    Full,
    /// From lines the user draws (not read yet).
    Guided,
}

impl UprightMode {
    pub fn of(v: f64) -> UprightMode {
        match v.round() as i64 {
            1 => UprightMode::Auto,
            2 => UprightMode::Full,
            3 => UprightMode::Level,
            4 => UprightMode::Vertical,
            5 => UprightMode::Guided,
            _ => UprightMode::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            UprightMode::Off => "Off",
            UprightMode::Auto => "Auto",
            UprightMode::Level => "Level",
            UprightMode::Vertical => "Vertical",
            UprightMode::Full => "Full",
            UprightMode::Guided => "Guided",
        }
    }

    /// Whether we find this mode's correction from the photo's lines.
    pub fn is_solved(self) -> bool {
        matches!(
            self,
            UprightMode::Auto | UprightMode::Level | UprightMode::Vertical | UprightMode::Full
        )
    }

    /// The mode's `PerspectiveUpright` value, which also numbers its
    /// `UprightTransform_N`.
    pub fn number(self) -> u8 {
        match self {
            UprightMode::Off => 0,
            UprightMode::Auto => 1,
            UprightMode::Full => 2,
            UprightMode::Level => 3,
            UprightMode::Vertical => 4,
            UprightMode::Guided => 5,
        }
    }
}

/// Lightroom's stored Upright correction, read from the text of a
/// `UprightTransform_N`: nine numbers, a 3×3 matrix row by row. It takes the
/// uncorrected photo to the corrected one, in fractions of the frame (0 to 1
/// across the width and across the height, from the top left corner), and
/// the corrected frame has the photo's size. Lightroom Classic 16 renders
/// from it (the trial's `17b-upright`, 2026-12-06: a copy whose Auto matrix
/// was swapped for its Level one rendered Level). `None` for anything else
/// than nine finite numbers that make a matrix with an inverse.
pub fn stored_upright(text: &str) -> Option<Homography> {
    let mut m = [[0.0; 3]; 3];
    let mut numbers = text.split(',');
    for v in m.iter_mut().flatten() {
        *v = numbers
            .next()?
            .trim()
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite())?;
    }
    if numbers.next().is_some() {
        return None;
    }
    // The same map with its sign turned, so the frame is in front
    // ([`Homography::apply`] wants a positive w).
    if 0.5 * (m[2][0] + m[2][1]) + m[2][2] < 0.0 {
        m = m.map(|row| row.map(|v| -v));
    }
    let m = Homography(m);
    m.inverse().map(|_| m)
}

/// Fractions of a `width`×`height` frame (its edges at 0 and 1, so pixel
/// `x`'s centre is at (x + 0.5) / width), in normalised coordinates
/// ([`normalising`]). Returns (normalised → fractions, fractions →
/// normalised).
fn fractions(width: usize, height: usize) -> (Homography, Homography) {
    let (w, h) = (width as f64, height as f64);
    let d = 0.5 * w.hypot(h);
    // Normalised x = (px − (w − 1) / 2) / d and px = u·w − 0.5.
    (
        Homography([[d / w, 0.0, 0.5], [0.0, d / h, 0.5], [0.0, 0.0, 1.0]]),
        Homography([
            [w / d, 0.0, -0.5 * w / d],
            [0.0, h / d, -0.5 * h / d],
            [0.0, 0.0, 1.0],
        ]),
    )
}

/// A perspective correction as camera angles: tilt `alpha` about the
/// frame's x axis, `beta` about its y axis, then roll `theta`
/// (counter-clockwise on screen), radians, for a pinhole camera of focal
/// length `focal` half diagonals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keystone {
    pub alpha: f64,
    pub beta: f64,
    pub theta: f64,
    pub focal: f64,
}

impl Keystone {
    /// The correction in normalised coordinates (centre 0, half diagonal 1,
    /// y down), with the centre kept in place at its local size.
    pub fn matrix(&self) -> Option<Homography> {
        Some(rotation(self.theta).mul(&tilt(self.alpha, self.beta, self.focal)?))
    }

    /// The same correction for a photo whose x and y give `axes`, the x and
    /// y it was found in (a quarter turn or a mirror, about the centre).
    pub(crate) fn seen_through(&self, axes: [[f64; 2]; 2]) -> Keystone {
        let (sa, ca) = self.alpha.sin_cos();
        let (sb, cb) = self.beta.sin_cos();
        let rx = Homography([[1.0, 0.0, 0.0], [0.0, ca, -sa], [0.0, sa, ca]]);
        let ry = Homography([[cb, 0.0, sb], [0.0, 1.0, 0.0], [-sb, 0.0, cb]]);
        let [[a, b], [c, d]] = axes;
        let there = Homography([[a, b, 0.0], [c, d, 0.0], [0.0, 0.0, 1.0]]);
        let back = Homography([[a, c, 0.0], [b, d, 0.0], [0.0, 0.0, 1.0]]);
        let turn = rotation(self.theta).mul(&ry.mul(&rx));
        // Read the three angles back off the camera's turn.
        let m = back.mul(&turn).mul(&there).0;
        Keystone {
            alpha: m[2][1].atan2(m[2][2]),
            beta: (-m[2][0]).clamp(-1.0, 1.0).asin(),
            theta: (-m[1][0]).atan2(m[0][0]),
            focal: self.focal,
        }
    }
}

/// The least of the photo Upright may leave in a frame it fills. With less,
/// it fills one side only and leaves blank corners, as Lightroom: its Auto
/// filled the facade's frame with 0.78 of the photo, its Full and Vertical
/// didn't with 0.75.
const UPRIGHT_LEAST_KEPT: f64 = 0.765;

impl Keystone {
    /// The correction on a `width`×`height` frame, in normalised coordinates,
    /// placed as Lightroom places it: the box between the corrected photo's
    /// inner corners is centred, and the photo scaled until it fills the
    /// frame, or one side of it when filling it would cut too much
    /// ([`UPRIGHT_LEAST_KEPT`]). Within 0.016 half diagonals at every corner
    /// of the trial's 16 Upright results, and 0.0015 for 12 of them.
    pub fn placed(&self, width: usize, height: usize) -> Option<Homography> {
        let turn = self.matrix()?;
        let d = 0.5 * (width as f64).hypot(height as f64);
        let (hw, hh) = (0.5 * width as f64 / d, 0.5 * height as f64 / d);
        let frame = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
        // The corners in front of the camera only.
        let [.., p] = turn.0;
        if frame
            .iter()
            .any(|(x, y)| p[0] * x + p[1] * y + p[2] <= 1e-6)
        {
            return Some(turn);
        }
        let c = frame.map(|(x, y)| turn.apply(x, y));
        let (left, right) = (c[0].0.max(c[3].0), c[1].0.min(c[2].0));
        let (top, bottom) = (c[0].1.max(c[1].1), c[2].1.min(c[3].1));
        let (cx, cy) = (0.5 * (left + right), 0.5 * (top + bottom));
        let c = c.map(|(x, y)| (x - cx, y - cy));
        // How much of the frame's size fits in the photo: whole, and between
        // the inner corners of its best side.
        let whole = (0..4).fold(f64::MAX, |t, i| {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            let (nx, ny) = (b.1 - a.1, a.0 - b.0);
            t.min((nx * a.0 + ny * a.1) / (nx.abs() * hw + ny.abs() * hh))
        });
        let side = (0.5 * (right - left) / hw).max(0.5 * (bottom - top) / hh);
        if !(whole > 1e-3 && side.is_finite()) {
            return Some(turn);
        }
        let back = turn.inverse()?;
        let kept = quad_area(&frame.map(|(x, y)| back.apply(x * whole + cx, y * whole + cy)))
            / (4.0 * hw * hh);
        let s = 1.0
            / if kept < UPRIGHT_LEAST_KEPT {
                side
            } else {
                whole
            };
        let place = Homography([[s, 0.0, -s * cx], [0.0, s, -s * cy], [0.0, 0.0, 1.0]]);
        Some(place.mul(&turn))
    }
}

/// The area of a quadrilateral.
fn quad_area(q: &[(f64, f64); 4]) -> f64 {
    let cross = |i: usize| q[i].0 * q[(i + 1) % 4].1 - q[(i + 1) % 4].0 * q[i].1;
    0.5 * (0..4).map(cross).sum::<f64>().abs()
}

/// Turn a pinhole camera of focal length `f` (half diagonals) by `alpha`
/// about the x axis and `beta` about the y axis: H = K·R·K⁻¹ in normalised
/// coordinates, then the centre moved back to its place at its old local
/// size.
pub fn tilt(alpha: f64, beta: f64, f: f64) -> Option<Homography> {
    if alpha == 0.0 && beta == 0.0 {
        return Some(Homography::IDENTITY);
    }
    let (sa, ca) = alpha.sin_cos();
    let (sb, cb) = beta.sin_cos();
    let rx = Homography([[1.0, 0.0, 0.0], [0.0, ca, -sa], [0.0, sa, ca]]);
    let ry = Homography([[cb, 0.0, sb], [0.0, 1.0, 0.0], [-sb, 0.0, cb]]);
    let kk = Homography([[f, 0.0, 0.0], [0.0, f, 0.0], [0.0, 0.0, 1.0]]);
    let ki = Homography([[1.0 / f, 0.0, 0.0], [0.0, 1.0 / f, 0.0], [0.0, 0.0, 1.0]]);
    let p = kk.mul(&ry.mul(&rx)).mul(&ki);
    let (qx, qy) = p.apply(0.0, 0.0);
    let e = 1e-4;
    let (ax, ay) = p.apply(e, 0.0);
    let (bx, by) = p.apply(0.0, e);
    let det = ((ax - qx) * (by - qy) - (ay - qy) * (bx - qx)) / (e * e);
    if !(det.is_finite() && det > 1e-6) {
        return None;
    }
    let s = 1.0 / det.sqrt();
    let back = Homography([[s, 0.0, -s * qx], [0.0, s, -s * qy], [0.0, 0.0, 1.0]]);
    Some(back.mul(&p))
}

/// A turn by `theta` about the origin, counter-clockwise on screen (y down).
pub fn rotation(theta: f64) -> Homography {
    let (st, ct) = theta.sin_cos();
    Homography([[ct, st, 0.0], [-st, ct, 0.0], [0.0, 0.0, 1.0]])
}

/// Normalised coordinates of a `width`×`height` frame: centre 0, half
/// diagonal 1, y down. Returns (pixels → normalised, normalised → pixels).
pub fn normalising(width: usize, height: usize) -> (Homography, Homography) {
    let (w, h) = (width as f64, height as f64);
    let d = 0.5 * w.hypot(h);
    let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
    (
        Homography([
            [1.0 / d, 0.0, -cx / d],
            [0.0, 1.0 / d, -cy / d],
            [0.0, 0.0, 1.0],
        ]),
        Homography([[d, 0.0, cx], [0.0, d, cy], [0.0, 0.0, 1.0]]),
    )
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            vertical: 0.0,
            horizontal: 0.0,
            rotate: 0.0,
            aspect: 0.0,
            scale: 100.0,
            offset_x: 0.0,
            offset_y: 0.0,
            upright_mode: UprightMode::Off,
            upright: None,
            upright_stored: None,
            focal_35mm: None,
            sensor: None,
        }
    }
}

impl Transform {
    /// Whether the sliders are at their defaults and no Upright correction
    /// is set.
    pub fn is_identity(&self) -> bool {
        let no_upright = match self.upright_stored {
            Some(m) => m == Homography::IDENTITY,
            None => self
                .upright
                .is_none_or(|u| u.alpha == 0.0 && u.beta == 0.0 && u.theta == 0.0),
        };
        no_upright
            && Transform {
                upright_mode: UprightMode::Off,
                upright: None,
                upright_stored: None,
                focal_35mm: None,
                sensor: None,
                ..*self
            } == Transform::default()
    }

    /// Whether the mode's correction is still to be found from the photo's
    /// lines ([`crate::upright::analyse`]): not when Lightroom's own is
    /// stored, nor when it was found already.
    pub fn needs_upright(&self) -> bool {
        self.upright.is_none() && self.upright_stored.is_none() && self.upright_mode.is_solved()
    }

    /// The output → lens-corrected frame map for a `width`×`height` frame,
    /// in pixel coordinates (pixel centres at integers). `None` when the
    /// sliders change nothing or are not finite.
    pub fn sampling_map(
        &self,
        width: usize,
        height: usize,
        k: &TransformStrengths,
    ) -> Option<Homography> {
        if self.is_identity() || width == 0 || height == 0 {
            return None;
        }
        let forward = self.forward(width, height, k)?;
        forward.inverse()
    }

    /// The lens-corrected frame → output map (pixel coordinates).
    pub fn forward(
        &self,
        width: usize,
        height: usize,
        k: &TransformStrengths,
    ) -> Option<Homography> {
        let values = [
            self.vertical,
            self.horizontal,
            self.rotate,
            self.aspect,
            self.scale,
            self.offset_x,
            self.offset_y,
        ];
        if values.iter().any(|v| !v.is_finite()) {
            return None;
        }
        // The sliders work on the camera's whole sensor; its crop keeps the
        // centre.
        let (rx, ry) = self.sensor.unwrap_or((1.0, 1.0));
        let (w, h) = (width as f64 * rx, height as f64 * ry);
        let d = 0.5 * w.hypot(h);
        let (to_norm, to_px) = normalising(width, height);

        // 0. Upright, before the sliders: Lightroom's stored correction, or
        // the one we found, both on the photo as cropped.
        let upright = match (&self.upright_stored, &self.upright) {
            (Some(stored), _) => {
                let (to_fractions, from_fractions) = fractions(width, height);
                from_fractions.mul(stored).mul(&to_fractions)
            }
            (None, Some(u)) => u.placed(width, height)?,
            (None, None) => Homography::IDENTITY,
        };

        // 1. Rotate: clockwise on screen for a positive value.
        let rot = rotation(-(k.rotate_sign * self.rotate.clamp(-10.0, 10.0)).to_radians());

        // 2. Vertical and Horizontal.
        let focal = self
            .focal_35mm
            .filter(|f| f.is_finite() && *f > 0.0)
            .unwrap_or(k.focal_35mm)
            .max(1.0)
            / HALF_DIAGONAL_35MM;
        let m = keystone(
            self.vertical.clamp(-100.0, 100.0) / 100.0,
            self.horizontal.clamp(-100.0, 100.0) / 100.0,
            focal,
            k,
        );

        // 3. Aspect, keeping the area; 4. Scale.
        let aspect = self.aspect.clamp(-100.0, 100.0) / 100.0;
        let ratio = 1.0 + (k.max_aspect.max(1.0) - 1.0) * aspect.abs();
        let g = if aspect < 0.0 { 1.0 / ratio } else { ratio }.sqrt();
        let s = self.scale.clamp(50.0, 150.0) / 100.0;
        let stretch = Homography([[s / g, 0.0, 0.0], [0.0, s * g, 0.0], [0.0, 0.0, 1.0]]);

        // 5. Offsets, in fractions of the width and height that grow with
        // the frame's diagonal over its short side; positive Y is up.
        let reach = k.max_offset * w.hypot(h) / w.min(h).max(1.0);
        let ox = self.offset_x.clamp(-100.0, 100.0) / 100.0 * reach * w / d;
        let oy = -k.offset_y_sign * self.offset_y.clamp(-100.0, 100.0) / 100.0 * reach * h / d;
        let shift = Homography([[1.0, 0.0, ox], [0.0, 1.0, oy], [0.0, 0.0, 1.0]]);

        let sliders = shift.mul(&stretch).mul(&m).mul(&rot);
        // From the photo's half diagonal to the sensor's, and back.
        let larger = d / (0.5 * (width as f64).hypot(height as f64));
        let scaled = |s: f64| Homography([[s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, 1.0]]);
        let sliders = scaled(larger).mul(&sliders).mul(&scaled(1.0 / larger));
        Some(to_px.mul(&sliders.mul(&upright)).mul(&to_norm))
    }
}

/// A plane projective map, row-major, acting on column vectors (x, y, 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography(pub [[f64; 3]; 3]);

impl Homography {
    pub const IDENTITY: Homography =
        Homography([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    /// The image of (`x`, `y`). Points sent to infinity come back as NaN.
    #[inline]
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.0;
        let wz = m[2][0] * x + m[2][1] * y + m[2][2];
        if wz <= 1e-12 {
            return (f64::NAN, f64::NAN);
        }
        (
            (m[0][0] * x + m[0][1] * y + m[0][2]) / wz,
            (m[1][0] * x + m[1][1] * y + m[1][2]) / wz,
        )
    }

    /// `self` after `other`: (self · other)(p) = self(other(p)).
    pub fn mul(&self, other: &Homography) -> Homography {
        let (a, b) = (&self.0, &other.0);
        let mut out = [[0.0; 3]; 3];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
            }
        }
        Homography(out)
    }

    pub fn inverse(&self) -> Option<Homography> {
        let m = &self.0;
        let c = |r0: usize, r1: usize, c0: usize, c1: usize| {
            m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
        };
        let det = m[0][0] * c(1, 2, 1, 2) - m[0][1] * c(1, 2, 0, 2) + m[0][2] * c(1, 2, 0, 1);
        if !det.is_finite() || det.abs() < 1e-15 {
            return None;
        }
        let adj = [
            [c(1, 2, 1, 2), -c(0, 2, 1, 2), c(0, 1, 1, 2)],
            [-c(1, 2, 0, 2), c(0, 2, 0, 2), -c(0, 1, 0, 2)],
            [c(1, 2, 0, 1), -c(0, 2, 0, 1), c(0, 1, 0, 1)],
        ];
        let mut inv = adj.map(|row| row.map(|v| v / det));
        // Keep the last coefficient positive, so `apply` sees w > 0 in front
        // of the camera.
        if inv[2][2] < 0.0 {
            inv = inv.map(|row| row.map(|v| -v));
        }
        Some(Homography(inv))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: TransformStrengths = DEFAULT_STRENGTHS;
    const W: usize = 600;
    const H: usize = 400;

    fn t(f: impl FnOnce(&mut Transform)) -> Transform {
        let mut t = Transform::default();
        f(&mut t);
        t
    }

    fn close(a: (f64, f64), b: (f64, f64), tol: f64) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < tol
    }

    #[test]
    fn upright_numbers_are_lightroom_s() {
        // Lightroom Classic 16's renders of each number (trial, 2026-12-04:
        // 2 squares every line, 3 only levels) and ExifTool's table.
        let modes: Vec<UprightMode> = (0..=5).map(|v| UprightMode::of(v as f64)).collect();
        assert_eq!(
            modes,
            [
                UprightMode::Off,
                UprightMode::Auto,
                UprightMode::Full,
                UprightMode::Level,
                UprightMode::Vertical,
                UprightMode::Guided,
            ]
        );
    }

    /// Lightroom Classic 16's Level and Auto matrices for the trial's
    /// leaning facade (`17b-upright`), as its sidecar writes them.
    const LEVEL: &str = "1.046554064,0.028194191,-0.037374128,-0.050123005,1.046554064,0.001784470,0.000000000,0.000000000,1.000000000";
    const AUTO: &str = "1.243911524,0.161660900,-0.148678115,-0.057275875,1.428209316,-0.047625728,0.002560589,0.259456418,1.000000000";

    #[test]
    fn a_stored_upright_is_nine_numbers_with_an_inverse() {
        let m = stored_upright(LEVEL).expect("Lightroom's own text");
        assert_eq!(m.0[0], [1.046554064, 0.028194191, -0.037374128]);
        assert_eq!(m.0[2], [0.0, 0.0, 1.0]);
        assert!(stored_upright(" 1, 0, 0, 0, 1, 0, 0, 0, 1 ").is_some());
        // The same map written with its sign turned.
        let turned = stored_upright("-1,0,0,0,-1,0,0,0,-1").unwrap();
        assert_eq!(turned.apply(0.25, 0.75), (0.25, 0.75));
        for bad in [
            "",
            "0.5,0.5",
            "1,0,0,0,1,0,0,0",
            "1,0,0,0,1,0,0,0,1,0",
            "1,0,0,0,1,0,0,0,x",
            "1,0,0,0,1,0,0,0,NaN",
            "1,0,0,0,1,0,0,0,inf",
            "0,0,0,0,0,0,0,0,0",
            "1,2,3,2,4,6,0,0,1",
        ] {
            assert!(stored_upright(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn a_stored_upright_is_followed_in_fractions_of_the_frame() {
        for text in [LEVEL, AUTO] {
            let m = stored_upright(text).unwrap();
            let tr = t(|t| {
                t.upright_mode = UprightMode::Auto;
                t.upright_stored = Some(m);
            });
            // Nothing is left to find from the photo's lines.
            assert!(!tr.needs_upright() && !tr.is_identity());
            let f = tr.forward(W, H, &K).unwrap();
            let (w, h) = (W as f64, H as f64);
            for (x, y) in [(0.0, 0.0), (599.0, 0.0), (299.5, 199.5), (17.0, 388.0)] {
                // A pixel's centre is at (x + 0.5) / width of the frame.
                let (u, v) = m.apply((x + 0.5) / w, (y + 0.5) / h);
                let want = (u * w - 0.5, v * h - 0.5);
                assert!(close(f.apply(x, y), want, 1e-9), "({x}, {y})");
            }
            // The sliders apply on top of it, as on a correction we found.
            let sliders = |t: &mut Transform| {
                t.vertical = -30.0;
                t.rotate = 4.0;
                t.scale = 80.0;
                t.offset_x = 10.0;
            };
            let on_top = t(sliders).forward(W, H, &K).unwrap().mul(&f);
            let both = Transform {
                upright_stored: Some(m),
                ..t(sliders)
            };
            let both = both.forward(W, H, &K).unwrap();
            for (x, y) in [(0.0, 0.0), (599.0, 399.0), (120.0, 300.0)] {
                assert!(close(both.apply(x, y), on_top.apply(x, y), 1e-9));
            }
        }
        // A found correction is not used beside a stored one.
        let found = Keystone {
            alpha: 0.2,
            beta: 0.1,
            theta: 0.05,
            focal: 1.5,
        };
        let stored = t(|t| t.upright_stored = stored_upright(LEVEL));
        let both = Transform {
            upright: Some(found),
            ..stored
        };
        assert_eq!(both.forward(W, H, &K), stored.forward(W, H, &K));
        // Lightroom's "nothing to correct" is the identity: no warp, and no
        // search of our own either.
        let none = t(|t| {
            t.upright_mode = UprightMode::Auto;
            t.upright_stored = Some(Homography::IDENTITY);
        });
        assert!(none.is_identity() && !none.needs_upright());
        assert!(none.sampling_map(W, H, &K).is_none());
        // Without a stored one, the mode's correction is ours to find.
        assert!(t(|t| t.upright_mode = UprightMode::Auto).needs_upright());
        assert!(!t(|t| t.upright_mode = UprightMode::Guided).needs_upright());
    }

    #[test]
    fn defaults_and_bad_values_do_nothing() {
        assert!(Transform::default().sampling_map(W, H, &K).is_none());
        assert!(
            t(|t| t.vertical = f64::NAN)
                .sampling_map(W, H, &K)
                .is_none()
        );
    }

    #[test]
    fn inverse_undoes_forward() {
        let tr = t(|t| {
            t.vertical = -40.0;
            t.horizontal = 25.0;
            t.rotate = 3.0;
            t.aspect = 30.0;
            t.scale = 90.0;
            t.offset_x = 10.0;
            t.offset_y = -20.0;
        });
        let f = tr.forward(W, H, &K).unwrap();
        let g = tr.sampling_map(W, H, &K).unwrap();
        for p in [(0.0, 0.0), (599.0, 0.0), (300.0, 200.0), (17.0, 388.0)] {
            let (x, y) = f.apply(p.0, p.1);
            assert!(close(g.apply(x, y), p, 1e-6), "{p:?}");
        }
    }

    #[test]
    fn negative_vertical_widens_the_top_about_the_centre() {
        let f = t(|t| t.vertical = -50.0).forward(W, H, &K).unwrap();
        let c = ((W as f64 - 1.0) / 2.0, (H as f64 - 1.0) / 2.0);
        assert!(close(f.apply(c.0, c.1), c, 1e-9));
        let top = f.apply(599.0, 0.0).0 - f.apply(0.0, 0.0).0;
        let bottom = f.apply(599.0, 399.0).0 - f.apply(0.0, 399.0).0;
        assert!(top > 610.0 && bottom < 590.0, "top {top}, bottom {bottom}");
        // A vertical line through the centre stays vertical.
        assert!((f.apply(c.0, 0.0).0 - c.0).abs() < 1e-9);
    }

    #[test]
    fn positive_horizontal_makes_the_right_side_taller() {
        let f = t(|t| t.horizontal = 50.0).forward(W, H, &K).unwrap();
        let left = f.apply(0.0, 399.0).1 - f.apply(0.0, 0.0).1;
        let right = f.apply(599.0, 399.0).1 - f.apply(599.0, 0.0).1;
        assert!(right > 410.0 && left < 390.0, "left {left}, right {right}");
    }

    #[test]
    fn a_photo_the_camera_cropped_moves_as_its_whole_sensor() {
        // A GH5's 3:2 photo from its 4:3 sensor, 125 rows cut off above.
        let sliders = Transform {
            vertical: 40.0,
            rotate: 3.0,
            offset_y: 30.0,
            sensor: Some((1.0, 1.125)),
            ..Transform::default()
        };
        let photo = sliders.forward(3000, 2000, &K).unwrap();
        let sensor = Transform {
            sensor: None,
            ..sliders
        }
        .forward(3000, 2250, &K)
        .unwrap();
        for (x, y) in [(0.0, 0.0), (1499.5, 999.5), (2999.0, 400.0)] {
            let whole = sensor.apply(x, y + 125.0);
            close(photo.apply(x, y), (whole.0, whole.1 - 125.0), 1e-6);
        }
    }

    #[test]
    fn sliders_build_lightrooms_matrices() {
        // Lightroom Classic 16's own matrices, recovered from its renders of
        // the 4:3 facade (trial sessions `14-upright` and `18-last`): centre
        // 0, half diagonal 1, y down.
        let near = |t: &Transform, (w, h): (usize, usize), want: [[f64; 3]; 3], tol: f64| {
            let (to_norm, to_px) = normalising(w, h);
            let m = to_norm.mul(&t.forward(w, h, &K).unwrap()).mul(&to_px).0;
            for (r, row) in want.iter().enumerate() {
                for (c, want) in row.iter().enumerate() {
                    let got = m[r][c] / m[2][2];
                    assert!(
                        (got - want).abs() < tol,
                        "{t:?} [{r}][{c}]: {got} for {want}"
                    );
                }
            }
        };
        let facade = (2048, 1536);
        for (v, s, p) in [
            (-10.0, 1.0017, 0.06),
            (25.0, 1.0166, -0.15),
            (50.0, 1.1074, -0.3),
            (-75.0, 1.3231, 0.45),
            (100.0, 1.6798, -0.6),
        ] {
            let upright = [[1.0, 0.0, 0.0], [0.0, s, 0.0], [0.0, p, 1.0]];
            near(&t(|t| t.vertical = v), facade, upright, 4e-4);
            let across = [[s, 0.0, 0.0], [0.0, 1.0, 0.0], [p, 0.0, 1.0]];
            near(&t(|t| t.horizontal = v), facade, across, 4e-4);
        }
        let both = t(|t| {
            t.vertical = 50.0;
            t.horizontal = 50.0;
        });
        let want = [[1.138, 0.138, 0.0], [0.138, 1.138, 0.0], [-0.3, -0.3, 1.0]];
        near(&both, facade, want, 4e-4);
        // Every slider at once: Rotate first, then the keystone, Aspect,
        // Scale and the offsets.
        let all = t(|t| {
            t.vertical = 50.0;
            t.horizontal = -30.0;
            t.rotate = 5.0;
            t.aspect = 50.0;
            t.scale = 75.0;
            t.offset_x = 20.0;
            t.offset_y = -20.0;
        });
        let want = [
            [0.7755, -0.1919, 0.24],
            [0.0478, 0.8262, 0.18],
            [0.1532, -0.3145, 1.0],
        ];
        near(&all, facade, want, 4e-4);
        // Both raws at ±50 and ±100: a 90D's, 3:2 at 32 mm, and a GH5's at
        // 54 mm on its whole 4:3 sensor, whose keystone is weaker and
        // stretch larger.
        for (focal, frame, v, s, p) in [
            (32.0, (1536, 1024), 100.0, 1.5634, -0.5998),
            (32.0, (1536, 1024), 50.0, 1.0789, -0.2999),
            (54.0, (1536, 1152), 100.0, 2.2453, -0.5356),
            (54.0, (1536, 1152), 50.0, 1.2785, -0.2678),
        ] {
            let photo = t(|t| {
                t.vertical = v;
                t.focal_35mm = Some(focal);
            });
            let want = [[1.0, 0.0, 0.0], [0.0, s, 0.0], [0.0, p, 1.0]];
            near(&photo, frame, want, 0.013);
        }
    }

    #[test]
    fn upright_is_placed_as_lightrooms() {
        // Corners of Lightroom's own Upright results, in half diagonals: the
        // facade (4:3, no focal length known) stored in its file, and a
        // 90D's photo at 32 mm, read back from its render.
        let (f, f32mm) = (4.0 / 3.0, 32.0 / HALF_DIAGONAL_35MM);
        let facade = (2048, 1536);
        for (angles, focal, (w, h), want, tol) in [
            // Vertical: the bottom of the photo touches the frame, blank at
            // the sides.
            (
                [16.3188, 0.0, -1.8769],
                f,
                facade,
                [
                    (-0.9428, -0.5986),
                    (0.869, -0.658),
                    (0.6991, 0.6),
                    (-0.6909, 0.6455),
                ],
                0.006,
            ),
            // Full: the same.
            (
                [16.2939, 0.7198, -1.8771],
                f,
                facade,
                [
                    (-0.9444, -0.5964),
                    (0.8763, -0.6757),
                    (0.7027, 0.6),
                    (-0.6952, 0.6434),
                ],
                0.008,
            ),
            // Level: the frame filled.
            (
                [0.0, 0.0, -2.0572],
                f,
                facade,
                [
                    (-0.8598, -0.5979),
                    (0.8147, -0.658),
                    (0.8598, 0.5979),
                    (-0.8147, 0.658),
                ],
                1e-4,
            ),
            // A smaller Vertical: the frame filled.
            (
                [-5.5841, 0.0, -0.0222],
                f32mm,
                (1536, 1024),
                [
                    (-0.8312, -0.578),
                    (0.8307, -0.5786),
                    (0.8965, 0.578),
                    (-0.8919, 0.5787),
                ],
                3e-3,
            ),
        ] {
            let [alpha, beta, theta] = angles.map(f64::to_radians);
            let m = Keystone {
                alpha,
                beta,
                theta: -theta,
                focal,
            }
            .placed(w, h)
            .unwrap();
            let d = 0.5 * (w as f64).hypot(h as f64);
            let (hw, hh) = (0.5 * w as f64 / d, 0.5 * h as f64 / d);
            let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
            for ((x, y), want) in corners.into_iter().zip(want) {
                let got = m.apply(x, y);
                let off = (got.0 - want.0).hypot(got.1 - want.1);
                assert!(off < tol, "{angles:?}: {got:?} for {want:?}");
            }
        }
    }

    #[test]
    fn rotate_aspect_scale_and_offsets() {
        let c = ((W as f64 - 1.0) / 2.0, (H as f64 - 1.0) / 2.0);
        // Lightroom Classic 16's renders (trial session 14-upright).
        // Rotate: a point right of the centre moves down (clockwise).
        let f = t(|t| t.rotate = 10.0).forward(W, H, &K).unwrap();
        assert!(f.apply(c.0 + 100.0, c.1).1 > c.1 + 10.0);
        // Aspect +100: 1.2 times as tall as wide, same area.
        let f = t(|t| t.aspect = 100.0).forward(W, H, &K).unwrap();
        let sx = f.apply(c.0 + 1.0, c.1).0 - c.0;
        let sy = f.apply(c.0, c.1 + 1.0).1 - c.1;
        assert!((sy / sx - 1.2).abs() < 1e-9 && (sx * sy - 1.0).abs() < 1e-9);
        // Halfway, 1.1 (and 1 / 1.1 the other way).
        let f = t(|t| t.aspect = -50.0).forward(W, H, &K).unwrap();
        let sx = f.apply(c.0 + 1.0, c.1).0 - c.0;
        let sy = f.apply(c.0, c.1 + 1.0).1 - c.1;
        assert!((sx / sy - 1.1).abs() < 1e-9 && (sx * sy - 1.0).abs() < 1e-9);
        // Scale 50: half size about the centre.
        let f = t(|t| t.scale = 50.0).forward(W, H, &K).unwrap();
        assert!(close(
            f.apply(c.0 + 100.0, c.1 + 50.0),
            (c.0 + 50.0, c.1 + 25.0),
            1e-9
        ));
        // X and Y ±50 move 0.405 of a 3:2 frame (the Canon 90D's raw in
        // `8-transform`) and 0.375 of a 4:3 one, right and up.
        let xy = |w: usize, h: usize, v: f64| {
            let f = t(|t| {
                t.offset_x = v;
                t.offset_y = v;
            })
            .forward(w, h, &K)
            .unwrap();
            let c = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
            let p = f.apply(c.0, c.1);
            ((p.0 - c.0) / w as f64, (c.1 - p.1) / h as f64)
        };
        let (x, y) = xy(W, H, 50.0);
        assert!(
            (x - 0.4056).abs() < 1e-3 && (y - 0.4056).abs() < 1e-3,
            "{x} {y}"
        );
        let (x, y) = xy(800, 600, -50.0);
        assert!(
            (x + 0.375).abs() < 1e-9 && (y + 0.375).abs() < 1e-9,
            "{x} {y}"
        );
    }
}
