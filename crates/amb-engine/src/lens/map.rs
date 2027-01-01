// SPDX-License-Identifier: GPL-3.0-or-later
//! The resampling pass's geometry: where each output pixel's three colours
//! come from in the source photo (crop and straighten → Transform → zoom →
//! manual distortion → profile distortion → per-channel CA). The CPU
//! resample and the GPU warp's grid ([`super::WarpPlan`]) both read it, so
//! the two can only differ in how they sample.

use super::*;

/// The output-to-source map of one camera-space pass.
#[derive(Debug, Clone)]
pub struct LensMap {
    /// The source photo's size.
    pub(super) width: usize,
    pub(super) height: usize,
    /// The full output's size (the crop's, or the photo's).
    pub(super) out: (usize, usize),
    cx: f64,
    cy: f64,
    half_diag: f64,
    /// Half the diagonal of the camera's whole sensor, in the photo's pixels.
    sensor_half_diag: f64,
    manual_k: f64,
    distortion: Option<Geometry>,
    ds: f64,
    pub(super) zoom: f64,
    warp: Option<Homography>,
    warp_zoom: f64,
    auto_ca: Option<[RadialShift; 2]>,
    tca: Option<Geometry>,
    cs: f64,
    crop: Option<CropGeometry>,
}

impl LensMap {
    /// The map for `input`, or `None` when it is the identity (nothing
    /// moves: no resample needed). `auto_ca` is what Remove CA found on the
    /// source; `input.rgb` is not read.
    pub fn new(input: &CameraInput, auto_ca: Option<[RadialShift; 2]>) -> Option<LensMap> {
        let CameraInput {
            width,
            height,
            lc,
            k,
            crop,
            warp,
            ..
        } = *input;
        let profile = input.profile();
        let profile = profile.as_ref();
        let tca = profile.filter(|g| {
            let wanted = lc.auto_ca || k.profile_tca_always || lc.embedded.is_some();
            g.has_tca() && wanted && auto_ca.is_none()
        });
        let distortion = profile.filter(|g| g.has_distortion() && lc.distortion_scale != 0.0);
        let strength = if lc.manual_distortion < 0.0 {
            k.manual_distortion_negative
        } else {
            k.manual_distortion
        };
        let manual_k =
            (strength * lc.manual_distortion.clamp(-100.0, 100.0) / 100.0).clamp(-0.9, 0.9);
        if distortion.is_none()
            && manual_k == 0.0
            && auto_ca.is_none()
            && tca.is_none()
            && crop.is_none()
            && warp.is_none()
        {
            return None;
        }
        let (cx, cy, half_diag) = centre(width, height);
        let (rx, ry) = lc.sensor.unwrap_or((1.0, 1.0));
        let mut map = LensMap {
            width,
            height,
            out: crop.map_or((width, height), |c| (c.width, c.height)),
            cx,
            cy,
            half_diag,
            sensor_half_diag: (cx * rx).hypot(cy * ry).max(1.0),
            manual_k,
            distortion: distortion.cloned(),
            ds: lc.distortion_scale / 100.0,
            zoom: 1.0,
            warp: warp.copied(),
            warp_zoom: 1.0,
            auto_ca,
            tca: tca.cloned(),
            cs: lc.ca_scale / 100.0,
            crop: crop.copied(),
        };
        map.zoom = if let Some(g) = &map.distortion {
            // A maker's correction names its zoom; blank edges never show.
            let named = g.zoom.map_or(0.0, |z| 1.0 + (z - 1.0) * map.ds);
            fill_zoom(width, height, |x, y| map.prof(x, y)).max(named)
        } else {
            1.0
        };
        // Constrain Crop zooms in until no blank shows, as far as
        // Lightroom's crop goes in; like a crop, it never shows more.
        if lc.constrain_crop && manual_k != 0.0 {
            let fill = fill_zoom(width, height, |x, y| {
                let (mx, my) = map.manual(x, y);
                map.prof(mx, my)
            });
            map.zoom = map.zoom.max(fill);
        }
        // Transform, before the lens maps.
        map.warp_zoom = match warp {
            Some(h) if lc.constrain_crop => fill_zoom(width, height, |x, y| {
                let (tx, ty) = h.apply(x, y);
                map.lens_map(tx, ty)
            })
            .max(1.0),
            _ => 1.0,
        };
        Some(map)
    }

    /// Manual distortion: output pixel → green source position, before zoom.
    pub(super) fn manual(&self, x: f64, y: f64) -> (f64, f64) {
        if self.manual_k == 0.0 {
            return (x, y);
        }
        let (dx, dy) = (x - self.cx, y - self.cy);
        let r2 = (dx * dx + dy * dy) / (self.sensor_half_diag * self.sensor_half_diag);
        let k = self.manual_k;
        // Further out the map would turn back and show the photo mirrored;
        // all of it is beyond the photo's corner, so blank.
        if k > 0.0 && r2 > (1.0 + k) / (3.0 * k) {
            return (f64::NAN, f64::NAN);
        }
        let m = 1.0 + k * (1.0 - r2);
        (self.cx + dx * m, self.cy + dy * m)
    }

    fn prof(&self, x: f64, y: f64) -> (f64, f64) {
        match &self.distortion {
            Some(g) => {
                let (px, py) = g.distort(x, y);
                (x + self.ds * (px - x), y + self.ds * (py - y))
            }
            None => (x, y),
        }
    }

    fn zoomed(&self, z: f64, x: f64, y: f64) -> (f64, f64) {
        (self.cx + (x - self.cx) / z, self.cy + (y - self.cy) / z)
    }

    fn lens_map(&self, x: f64, y: f64) -> (f64, f64) {
        let (zx, zy) = self.zoomed(self.zoom, x, y);
        let (mx, my) = self.manual(zx, zy);
        self.prof(mx, my)
    }

    /// Output pixel → the lens-corrected frame (crop and straighten).
    pub fn frame(&self, ox: f64, oy: f64) -> (f64, f64) {
        self.crop.map_or((ox, oy), |c| c.source(ox, oy))
    }

    /// Lens-corrected frame → green's source position (not finite beyond
    /// a transformed photo's horizon).
    pub fn green(&self, x: f64, y: f64) -> (f64, f64) {
        match &self.warp {
            Some(h) => {
                let (zx, zy) = self.zoomed(self.warp_zoom, x, y);
                let (tx, ty) = h.apply(zx, zy);
                self.lens_map(tx, ty)
            }
            None => self.lens_map(x, y),
        }
    }

    /// Red, green and blue source positions for green's.
    pub fn channels(&self, gx: f64, gy: f64) -> [(f64, f64); 3] {
        let (cx, cy, half_diag) = (self.cx, self.cy, self.half_diag);
        if let Some([red, blue]) = &self.auto_ca {
            let (dx, dy) = (gx - cx, gy - cy);
            let rp = dx.hypot(dy);
            if rp < 1e-9 {
                return [(gx, gy); 3];
            }
            let r = rp / half_diag;
            let shift = |s: &RadialShift| {
                let f = 1.0 + s.at(r) / rp;
                (cx + dx * f, cy + dy * f)
            };
            [shift(red), (gx, gy), shift(blue)]
        } else if let Some(g) = &self.tca {
            let [r, b] = g.tca(gx, gy);
            let cs = self.cs;
            let blend = |p: (f64, f64)| (gx + cs * (p.0 - gx), gy + cs * (p.1 - gy));
            [blend(r), (gx, gy), blend(b)]
        } else {
            [(gx, gy); 3]
        }
    }

    /// Output pixel (x, y) of the full output → the source positions of its
    /// red, green and blue.
    pub fn source_at(&self, x: f64, y: f64) -> [(f64, f64); 3] {
        let (fx, fy) = self.frame(x, y);
        let (gx, gy) = self.green(fx, fy);
        self.channels(gx, gy)
    }

    /// Whether (x, y) is inside the source photo (pixel edges at ±½).
    pub(super) fn inside(&self, x: f64, y: f64) -> bool {
        let (wf, hf) = (self.width as f64, self.height as f64);
        x >= -0.5 && x <= wf - 0.5 && y >= -0.5 && y <= hf - 0.5
    }
}

/// Smallest zoom (≥ 0.5, ≤ 4) at which every border pixel of the output maps
/// inside the source image, for a mapping `f` from output to source pixels
/// (before zoom). Zooms out when the correction leaves room to spare.
fn fill_zoom(width: usize, height: usize, f: impl Fn(f64, f64) -> (f64, f64)) -> f64 {
    let (w, h) = (width as f64, height as f64);
    let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
    let n = 96;
    let border: Vec<(f64, f64)> = (0..=n)
        .flat_map(|i| {
            let t = i as f64 / n as f64;
            [
                (t * (w - 1.0), 0.0),
                (t * (w - 1.0), h - 1.0),
                (0.0, t * (h - 1.0)),
                (w - 1.0, t * (h - 1.0)),
            ]
        })
        .collect();
    let valid = |z: f64| {
        border.iter().all(|&(x, y)| {
            let (sx, sy) = f(cx + (x - cx) / z, cy + (y - cy) / z);
            sx >= -0.5 && sx <= w - 0.5 && sy >= -0.5 && sy <= h - 0.5
        })
    };
    let (mut lo, mut hi) = (0.5, 4.0);
    if valid(lo) {
        return lo;
    }
    if !valid(hi) {
        return hi;
    }
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if valid(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}
