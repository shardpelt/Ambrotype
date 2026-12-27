// SPDX-License-Identifier: GPL-3.0-or-later
//! Evaluating a [`Correction`] on a concrete image.
//!
//! Pixel coordinates have pixel centres at integers; the image centre is
//! ((w − 1)/2, (h − 1)/2). Physical scale comes from the crop factor: a sensor
//! with crop factor c has a diagonal of 43.27 mm / c. When the camera's crop
//! factor is unknown we assume the profile's calibration sensor.

use std::borrow::Cow;

use crate::model::{
    Correction, Distortion, Frame, MAX_FALLOFF, MAX_TCA_SHIFT, MIN_INNER_FALLOFF, RADIUS_STEPS,
    Source, Tca, Vignetting,
};

/// How far outside the photo a correction may read, as a fraction of its long
/// side: past it the map runs away rather than corrects. Ours.
const MAX_OUTSIDE: f64 = 0.5;
/// Points along each side of the grid that is checked against it.
const OUTSIDE_GRID: usize = 17;
/// lensfun's tolerance: a sensor whose crop factor is below this much of the
/// calibration's is larger than the measured one.
const SAME_SENSOR_CROP: f64 = 0.96;
/// The darkest vignetting may leave a larger sensor, out to its corner, as a
/// fraction of the centre: at most two stops of gain. Past the measured
/// corner the numbers are nobody's. Ours.
const MIN_OUTER_FALLOFF: f64 = 0.25;

/// Diagonal of a 36 × 24 mm sensor.
const FULL_FRAME_DIAGONAL_MM: f64 = 43.266_615_305_567_87;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageFrame {
    pub width: usize,
    pub height: usize,
    /// Crop factor of the camera that took the image, when known.
    pub crop_factor: Option<f64>,
}

/// A model frame mapped onto image pixels: normalised = (pixel − centre) / unit.
#[derive(Debug, Clone, Copy)]
struct PixelFrame {
    cx: f64,
    cy: f64,
    ux: f64,
    uy: f64,
}

impl PixelFrame {
    fn new(frame: &Frame, img: &ImageFrame) -> PixelFrame {
        let (w, h) = (img.width.max(1) as f64, img.height.max(1) as f64);
        let (gcx, gcy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
        let cal_crop = match *frame {
            Frame::HuginShortSide { cal_crop, .. }
            | Frame::HalfDiagonal { cal_crop }
            | Frame::Acm { cal_crop, .. } => cal_crop,
            Frame::Dng { .. } => 1.0,
        };
        let cal_crop = if cal_crop > 0.0 { cal_crop } else { 1.0 };
        let img_crop = img
            .crop_factor
            .filter(|c| c.is_finite() && *c > 0.0)
            .unwrap_or(cal_crop);
        // Millimetres per pixel on this image's sensor.
        let pitch = FULL_FRAME_DIAGONAL_MM / img_crop / w.hypot(h);
        match *frame {
            Frame::HuginShortSide { cal_aspect, .. } => {
                let aspect = if cal_aspect > 0.0 { cal_aspect } else { 1.5 };
                let unit_mm = FULL_FRAME_DIAGONAL_MM / cal_crop / aspect.hypot(1.0) / 2.0;
                let u = unit_mm / pitch;
                PixelFrame {
                    cx: gcx,
                    cy: gcy,
                    ux: u,
                    uy: u,
                }
            }
            Frame::HalfDiagonal { .. } => {
                let u = FULL_FRAME_DIAGONAL_MM / cal_crop / 2.0 / pitch;
                PixelFrame {
                    cx: gcx,
                    cy: gcy,
                    ux: u,
                    uy: u,
                }
            }
            Frame::Dng { cx, cy, unit } => {
                // Embedded in this very photo: no sensor scaling.
                let u = unit * (w.max(h) - 1.0).max(1.0);
                PixelFrame {
                    cx: cx * (w - 1.0),
                    cy: cy * (h - 1.0),
                    ux: u,
                    uy: u,
                }
            }
            Frame::Acm { cx, cy, fx, fy, .. } => {
                // Profile values are fractions of the calibration image's longest
                // side. A smaller sensor (larger crop) sees the same focal length
                // as more pixels per millimetre of field.
                let dmax = w.max(h);
                let ratio = img_crop / cal_crop;
                let same_sensor = (ratio - 1.0).abs() < 0.03;
                let (ccx, ccy) = if same_sensor {
                    (cx * dmax - 0.5, cy * dmax - 0.5)
                } else {
                    (gcx, gcy)
                };
                PixelFrame {
                    cx: ccx,
                    cy: ccy,
                    ux: fx * dmax * ratio,
                    uy: fy * dmax * ratio,
                }
            }
        }
    }

    fn to_norm(self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.cx) / self.ux, (y - self.cy) / self.uy)
    }

    fn to_px(self, x: f64, y: f64) -> (f64, f64) {
        (self.cx + x * self.ux, self.cy + y * self.uy)
    }
}

/// A correction bound to one image size: maps output pixels to source pixels.
#[derive(Debug, Clone)]
pub struct Geometry {
    /// The zoom that goes with the distortion ([`Correction::zoom`]).
    pub zoom: Option<f64>,
    distortion: Option<(Distortion, PixelFrame, f64)>,
    tca: Option<(Tca, PixelFrame)>,
    vignetting: Option<(Vignetting, PixelFrame)>,
}

impl Geometry {
    pub fn new(c: &Correction, img: &ImageFrame) -> Geometry {
        Geometry {
            zoom: c.zoom,
            distortion: c.distortion.map(|(d, f)| {
                let s = d.centre_scale();
                let s = if s.abs() > 1e-6 { s } else { 1.0 };
                (d, PixelFrame::new(&f, img), s)
            }),
            tca: c.tca.map(|(t, f)| (t, PixelFrame::new(&f, img))),
            vignetting: c.vignetting.map(|(v, f)| (v, PixelFrame::new(&f, img))),
        }
    }

    pub fn has_distortion(&self) -> bool {
        self.distortion.is_some()
    }

    pub fn has_tca(&self) -> bool {
        self.tca.is_some()
    }

    pub fn has_vignetting(&self) -> bool {
        self.vignetting.is_some()
    }

    /// Source position (in the uncorrected photo) of output pixel (x, y), for
    /// the green channel. Identity without a distortion model.
    pub fn distort(&self, x: f64, y: f64) -> (f64, f64) {
        match &self.distortion {
            Some((d, f, s)) => {
                let (nx, ny) = f.to_norm(x, y);
                let (dx, dy) = d.apply(nx / s, ny / s);
                f.to_px(dx, dy)
            }
            None => (x, y),
        }
    }

    /// Red and blue source positions for a green source position.
    pub fn tca(&self, x: f64, y: f64) -> [(f64, f64); 2] {
        match &self.tca {
            Some((t, f)) => {
                let (nx, ny) = f.to_norm(x, y);
                let [r, b] = t.apply(nx, ny);
                [f.to_px(r.0, r.1), f.to_px(b.0, b.1)]
            }
            None => [(x, y), (x, y)],
        }
    }

    /// Gain that removes the lens vignetting at source pixel (x, y): 1 at the
    /// centre, above 1 towards darker corners.
    pub fn vignette_gain(&self, x: f64, y: f64) -> f64 {
        match &self.vignetting {
            Some((v, f)) => {
                let (nx, ny) = f.to_norm(x, y);
                1.0 / v.falloff(nx * nx + ny * ny).max(0.05)
            }
            None => 1.0,
        }
    }
}

/// Which parts of a correction can be used on one photo; a part it doesn't
/// have can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fits {
    distortion: bool,
    tca: bool,
    vignetting: bool,
}

impl Correction {
    /// This correction for the photo `img`, without the parts that would
    /// fold, blow up or blank it; the description then says so. Its samples
    /// were each checked on the profile's own picture, but a photo from a
    /// larger sensor reaches past that, and what two samples make between
    /// them neither has. `amount` is how much of the distortion is applied
    /// (1: as profiled). What a photo carries itself was made for it, so that
    /// is not judged.
    pub fn on_photo(&self, img: &ImageFrame, amount: f64) -> Cow<'_, Correction> {
        if self.source == Source::Embedded {
            return Cow::Borrowed(self);
        }
        // Vignetting measured on a smaller sensor than this photo's.
        let larger = self.vignetting.is_some_and(|(_, f)| match f {
            Frame::HuginShortSide { cal_crop, .. }
            | Frame::HalfDiagonal { cal_crop }
            | Frame::Acm { cal_crop, .. } => img
                .crop_factor
                .is_some_and(|c| c > 0.0 && c < SAME_SENSOR_CROP * cal_crop),
            Frame::Dng { .. } => false,
        });
        let fits = Geometry::new(self, img).fits(img, amount, larger);
        let mut c = self.clone();
        let mut out = Vec::new();
        if !fits.distortion {
            c.distortion = None;
            out.push("distortion");
        }
        if !fits.tca {
            c.tca = None;
            out.push("colour fringe");
        }
        if !fits.vignetting {
            c.vignetting = None;
            out.push("vignetting");
        }
        if out.is_empty() {
            return Cow::Borrowed(self);
        }
        c.description += &format!(
            "; {} left out: this profile doesn't fit this camera's sensor",
            out.join(" and ")
        );
        Cow::Owned(c)
    }
}

impl Geometry {
    /// Which parts are sane on the photo itself: along the lines from its
    /// centre to the corners and the middles of the sides, so that terms
    /// that aren't round (tangential) show too.
    fn fits(&self, img: &ImageFrame, amount: f64, larger_sensor: bool) -> Fits {
        let (w, h) = (
            img.width.max(1) as f64 - 1.0,
            img.height.max(1) as f64 - 1.0,
        );
        let (cx, cy) = (w / 2.0, h / 2.0);
        let rays: Vec<(f64, f64)> = (0..9)
            .map(|i| (f64::from(i % 3 - 1) * cx, f64::from(i / 3 - 1) * cy))
            .filter(|r| *r != (0.0, 0.0))
            .collect();
        // Point `i` of a ray, in pixels.
        let at = |ray: (f64, f64), i: usize| {
            let t = i as f64 / RADIUS_STEPS as f64;
            (cx + ray.0 * t, cy + ray.1 * t)
        };
        let source = |x: f64, y: f64| {
            let (sx, sy) = self.distort(x, y);
            (x + amount * (sx - x), y + amount * (sy - y))
        };
        // Always further out along the ray: no fold and no mirror.
        let rises = |ray: (f64, f64)| {
            let out = |i| {
                let (x, y) = at(ray, i);
                let (sx, sy) = source(x, y);
                sx * ray.0 + sy * ray.1
            };
            (1..=RADIUS_STEPS).all(|i| out(i) > out(i - 1))
        };
        let margin = MAX_OUTSIDE * w.max(h);
        let near = |i: usize| {
            let step = |n: usize, side: f64| side * n as f64 / (OUTSIDE_GRID - 1) as f64;
            let (x, y) = source(step(i % OUTSIDE_GRID, w), step(i / OUTSIDE_GRID, h));
            (-margin..=w + margin).contains(&x) && (-margin..=h + margin).contains(&y)
        };
        let tca_near = |(_, f): &(Tca, PixelFrame), (x, y): (f64, f64)| {
            let r = (x - f.cx).hypot(y - f.cy);
            self.tca(x, y)
                .iter()
                .all(|c| (c.0 - x).hypot(c.1 - y) <= MAX_TCA_SHIFT * r + 1e-6)
        };
        let falloff_ok = |(v, f): &(Vignetting, PixelFrame), ray, i| {
            let (x, y) = at(ray, i);
            let (nx, ny) = f.to_norm(x, y);
            let falloff = v.falloff(nx * nx + ny * ny);
            let floor = match 2 * i <= RADIUS_STEPS {
                _ if larger_sensor => MIN_OUTER_FALLOFF,
                true => MIN_INNER_FALLOFF,
                false => f64::NEG_INFINITY,
            };
            falloff <= MAX_FALLOFF && falloff >= floor
        };
        let along = |ok: &dyn Fn((f64, f64), usize) -> bool| {
            rays.iter()
                .all(|&ray| (1..=RADIUS_STEPS).all(|i| ok(ray, i)))
        };
        Fits {
            distortion: self.distortion.is_none()
                || (rays.iter().all(|&r| rises(r)) && (0..OUTSIDE_GRID * OUTSIDE_GRID).all(near)),
            tca: (self.tca.as_ref()).is_none_or(|t| along(&|ray, i| tca_near(t, at(ray, i)))),
            vignetting: (self.vignetting.as_ref())
                .is_none_or(|v| along(&|ray, i| falloff_ok(v, ray, i))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn correction(
        distortion: Option<(Distortion, Frame)>,
        vignetting: Option<(Vignetting, Frame)>,
    ) -> Correction {
        Correction {
            source: Source::Lensfun,
            description: "test".into(),
            file: None,
            distortion,
            tca: None,
            vignetting,
            zoom: None,
        }
    }

    const IMG: ImageFrame = ImageFrame {
        width: 3001,
        height: 2001,
        crop_factor: Some(1.0),
    };

    #[test]
    fn hugin_unit_is_half_the_short_side() {
        // Full frame 3:2, calibration on full frame: r = 1 at half the image height.
        let f = PixelFrame::new(
            &Frame::HuginShortSide {
                cal_crop: 1.0,
                cal_aspect: 1.5,
            },
            &IMG,
        );
        assert!((f.uy - 1000.5).abs() < 1.0, "{}", f.uy);
        // The same lens on an APS-C body (crop 1.5): the image is 1.5× smaller in mm.
        let apsc = ImageFrame {
            crop_factor: Some(1.5),
            ..IMG
        };
        let g = PixelFrame::new(
            &Frame::HuginShortSide {
                cal_crop: 1.0,
                cal_aspect: 1.5,
            },
            &apsc,
        );
        assert!((g.uy / f.uy - 1.5).abs() < 1e-9);
    }

    #[test]
    fn vignetting_frame_is_half_the_diagonal() {
        let f = PixelFrame::new(&Frame::HalfDiagonal { cal_crop: 1.0 }, &IMG);
        assert!((f.ux - 3001f64.hypot(2001.0) / 2.0).abs() < 1.0);
        let v = correction(
            None,
            Some((
                Vignetting::Pa {
                    k1: -0.3,
                    k2: 0.0,
                    k3: 0.0,
                },
                Frame::HalfDiagonal { cal_crop: 1.0 },
            )),
        );
        let g = Geometry::new(&v, &IMG);
        assert!((g.vignette_gain(1500.0, 1000.0) - 1.0).abs() < 1e-9);
        // Corner: r ≈ 1, falloff 0.7, gain 1/0.7.
        assert!((g.vignette_gain(0.0, 0.0) - 1.0 / 0.7).abs() < 2e-3);
    }

    #[test]
    fn barrel_correction_samples_further_out_after_centre_normalisation() {
        // ptlens barrel profile; with lensfun's centre normalisation the centre
        // keeps scale 1 and the corners map inside the frame.
        let c = correction(
            Some((
                Distortion::PtLens {
                    a: 0.0,
                    b: -0.02,
                    c: 0.0,
                },
                Frame::HuginShortSide {
                    cal_crop: 1.0,
                    cal_aspect: 1.5,
                },
            )),
            None,
        );
        let g = Geometry::new(&c, &IMG);
        let (x, y) = g.distort(1500.0, 1000.0);
        assert!((x - 1500.0).abs() < 1e-9 && (y - 1000.0).abs() < 1e-9);
        // Near the centre the mapping is (almost) the identity.
        let (x1, _) = g.distort(1510.0, 1000.0);
        assert!((x1 - 1510.0).abs() < 0.05, "{x1}");
        // At the corner a barrel lens's content sits further in (smaller source radius
        // relative to the centre scale); the source stays within the frame.
        let (xc, yc) = g.distort(0.0, 0.0);
        assert!(xc > 0.0 && yc > 0.0, "({xc}, {yc})");
    }

    /// Z1-281: a full-frame photo's corner is past what was measured on an
    /// APS-C body, where this sample turns it white. The numbers are lensfun's
    /// (lensfun.github.io, data under CC BY-SA 3.0): Canon EF 75-300mm
    /// F4-5.6 III at 300 mm, f/5.6, measured at crop factor 1.613.
    #[test]
    fn a_larger_sensor_drops_vignetting_that_blows_up_its_corners() {
        let c = correction(
            None,
            Some((
                Vignetting::Pa {
                    k1: -0.5180,
                    k2: 0.4017,
                    k3: -0.1583,
                },
                Frame::HalfDiagonal { cal_crop: 1.613 },
            )),
        );
        let on = |crop| {
            let img = ImageFrame {
                crop_factor: crop,
                ..IMG
            };
            c.on_photo(&img, 1.0).into_owned()
        };
        let full = on(Some(1.0));
        assert!(full.vignetting.is_none(), "{}", full.description);
        assert!(full.description.contains("vignetting left out"));
        assert!(on(Some(1.6)).vignetting.is_some());
        assert!(on(None).vignetting.is_some());
    }

    #[test]
    fn acm_frame_uses_longest_side() {
        let f = PixelFrame::new(
            &Frame::Acm {
                cx: 0.5,
                cy: 1.0 / 3.0,
                fx: 0.8,
                fy: 0.8,
                cal_crop: 1.0,
            },
            &IMG,
        );
        assert!((f.ux - 0.8 * 3001.0).abs() < 1e-9);
        assert!((f.cx - 1500.0).abs() < 1e-9);
        assert!((f.cy - (3001.0 / 3.0 - 0.5)).abs() < 1e-9);
    }
}
