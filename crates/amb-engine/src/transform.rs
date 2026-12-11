// SPDX-License-Identifier: GPL-3.0-or-later
//! Transform: Lightroom's manual Transform sliders (`PerspectiveVertical`,
//! `PerspectiveHorizontal`, `PerspectiveRotate`, `PerspectiveAspect`,
//! `PerspectiveScale`, `PerspectiveX`, `PerspectiveY`), docs/design/transform.md.
//!
//! **Model v1 (ours, not Adobe's).** The sliders build one homography on the
//! lens-corrected frame, in stored orientation, before the crop:
//!
//! 1. Vertical and Horizontal turn a virtual camera about the frame's
//!    horizontal and vertical axes (H = K·R·K⁻¹, K a pinhole camera with a
//!    fixed focal length), then the frame centre is put back in place at its
//!    old local size, so the sliders keystone the photo about its centre;
//! 2. Rotate turns it about the centre;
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
//! Strengths and signs are kept in [`TransformStrengths`]. Rotate's and Y's
//! signs, the offsets and Aspect are measured on Lightroom Classic 16's
//! renders (the trial's `14-upright`, 2026-12-05); the keystone's tilt and
//! focal length are still guesses.

/// Strength and sign constants, fitted later against Lightroom sweeps.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TransformStrengths {
    /// Virtual camera tilt at Vertical or Horizontal ±100, in degrees.
    pub max_tilt: f64,
    /// Focal length of the virtual camera, as a 35 mm equivalent (the frame's
    /// diagonal stands for 35 mm film's 43.3 mm).
    pub focal_35mm: f64,
    /// Aspect ±100: the ratio of the vertical to the horizontal stretch
    /// (Lightroom: −100 widens the facade 1.10× and shortens it 0.91×).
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
    max_tilt: 30.0,
    focal_35mm: 35.0,
    max_aspect: 1.2,
    max_offset: 0.45,
    vertical_sign: 1.0,
    horizontal_sign: 1.0,
    rotate_sign: 1.0,
    offset_y_sign: 1.0,
};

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
        let (w, h) = (width as f64, height as f64);
        let d = 0.5 * w.hypot(h);
        let (to_norm, to_px) = normalising(width, height);

        // 0. Upright, before the sliders: Lightroom's stored correction, or
        // the one we found.
        let upright = match (&self.upright_stored, &self.upright) {
            (Some(stored), _) => {
                let (to_fractions, from_fractions) = fractions(width, height);
                from_fractions.mul(stored).mul(&to_fractions)
            }
            (None, Some(u)) => u.matrix()?,
            (None, None) => Homography::IDENTITY,
        };

        // 1. Keystone: turn a pinhole camera of focal length f (in half
        // diagonals) by α about the x axis and β about the y axis.
        let f = k.focal_35mm.max(1.0) / (0.5 * 43.267);
        // (A camera turned by a positive α about x, y down, sees the top of
        // the frame wider, so negative Vertical turns it by a positive α.)
        let alpha = -(k.vertical_sign * self.vertical.clamp(-100.0, 100.0) / 100.0 * k.max_tilt)
            .to_radians();
        let beta = (k.horizontal_sign * self.horizontal.clamp(-100.0, 100.0) / 100.0 * k.max_tilt)
            .to_radians();
        let m = tilt(alpha, beta, f)?;

        // 2. Rotate: clockwise on screen for a positive value.
        let rot = rotation(-(k.rotate_sign * self.rotate.clamp(-10.0, 10.0)).to_radians());

        // 3. Aspect, keeping the area; 4. Scale.
        let g = k
            .max_aspect
            .max(1.0)
            .powf(self.aspect.clamp(-100.0, 100.0) / 100.0)
            .sqrt();
        let s = self.scale.clamp(50.0, 150.0) / 100.0;
        let stretch = Homography([[s / g, 0.0, 0.0], [0.0, s * g, 0.0], [0.0, 0.0, 1.0]]);

        // 5. Offsets, in fractions of the width and height that grow with
        // the frame's diagonal over its short side; positive Y is up.
        let reach = k.max_offset * w.hypot(h) / w.min(h).max(1.0);
        let ox = self.offset_x.clamp(-100.0, 100.0) / 100.0 * reach * w / d;
        let oy = -k.offset_y_sign * self.offset_y.clamp(-100.0, 100.0) / 100.0 * reach * h / d;
        let shift = Homography([[1.0, 0.0, ox], [0.0, 1.0, oy], [0.0, 0.0, 1.0]]);

        let norm = shift.mul(&stretch).mul(&rot).mul(&m).mul(&upright);
        Some(to_px.mul(&norm).mul(&to_norm))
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
