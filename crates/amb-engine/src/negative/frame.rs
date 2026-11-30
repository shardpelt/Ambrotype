// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the frame of a scan inside its rebate or holder.

use super::*;
use crate::math::downsample;

/// Which blocks of a scan are border: near the film base, nearly black or
/// clipped. **Ours.** Shared by [`detect_frame`] and [`super::frames`].
pub(super) struct Border {
    map: Vec<bool>,
    pub(super) bw: usize,
    pub(super) bh: usize,
}

/// A region of the border map in blocks: (left, top, right, bottom), the
/// right and bottom exclusive.
pub(super) type Region = (usize, usize, usize, usize);

/// A side of the border moves in while more than this share of its row or
/// column is border.
const MOSTLY: f64 = 0.6;
/// A trimmed side never moves in more than this share of the region, so a
/// dark photo isn't eaten.
const MAX_TRIM: usize = 4;
/// How far into the photo a moved side goes past the border's edge, as a
/// fraction of the scan: the edge is soft on a scan.
const EDGE_PAD: f64 = 0.005;

impl Border {
    /// The border map of a scan on a small copy; `None` when it's too small.
    pub(super) fn of(
        rgb: &[f32],
        w: usize,
        h: usize,
        kind: NegativeType,
        k: &NegativeStrengths,
    ) -> Option<Border> {
        let (blocks, bw, bh) = downsample(rgb, w, h, 250_000);
        if bw < 8 || bh < 8 {
            return None;
        }
        let base = (kind != NegativeType::Positive).then(|| estimate_base(rgb, w, h, kind, k));
        let bright = blocks
            .iter()
            .map(|p| p[0].max(p[1]).max(p[2]))
            .fold(0.0f64, f64::max)
            .max(1e-6);
        let map = blocks
            .iter()
            .map(|p| {
                let top = p[0].max(p[1]).max(p[2]);
                let dark = top < 0.02 * bright;
                let clipped = p.iter().all(|v| *v > 0.97);
                let bare = base.is_some_and(|b| (0..3).all(|c| (p[c] / b[c]).log10().abs() < 0.04));
                dark || clipped || bare
            })
            .collect();
        Some(Border { map, bw, bh })
    }

    pub(super) fn whole(&self) -> Region {
        (0, 0, self.bw, self.bh)
    }

    /// The share of row `y` between columns `x0..x1` that is border.
    pub(super) fn row(&self, y: usize, x0: usize, x1: usize) -> f64 {
        (x0..x1).filter(|&x| self.map[y * self.bw + x]).count() as f64 / (x1 - x0) as f64
    }

    /// The share of column `x` between rows `y0..y1` that is border.
    pub(super) fn col(&self, x: usize, y0: usize, y1: usize) -> f64 {
        (y0..y1).filter(|&y| self.map[y * self.bw + x]).count() as f64 / (y1 - y0) as f64
    }

    /// The share of a region that is border.
    pub(super) fn share(&self, (l, t, r, b): Region) -> f64 {
        let n = ((r - l) * (b - t)).max(1);
        let hits = (t..b)
            .map(|y| (l..r).filter(|&x| self.map[y * self.bw + x]).count())
            .sum::<usize>();
        hits as f64 / n as f64
    }

    /// `region` with each side moved in while most of it is border. Two
    /// rounds, so a side's border doesn't count against the others.
    pub(super) fn trim(&self, region: Region) -> Region {
        let (rl, rt, rr, rb) = region;
        let (max_x, max_y) = ((rr - rl) / MAX_TRIM, (rb - rt) / MAX_TRIM);
        let (mut l, mut t, mut r, mut b) = region;
        for _ in 0..2 {
            let mut nt = rt;
            while nt - rt < max_y && self.row(nt, l, r) > MOSTLY {
                nt += 1;
            }
            let mut nb = rb;
            while rb - nb < max_y && self.row(nb - 1, l, r) > MOSTLY {
                nb -= 1;
            }
            let mut nl = rl;
            while nl - rl < max_x && self.col(nl, nt, nb) > MOSTLY {
                nl += 1;
            }
            let mut nr = rr;
            while rr - nr < max_x && self.col(nr - 1, nt, nb) > MOSTLY {
                nr -= 1;
            }
            (l, t, r, b) = (nl, nt, nr, nb);
        }
        (l, t, r, b)
    }

    /// `trimmed` as fractions of the scan, with the sides that moved from
    /// `region` taken a little into the photo.
    pub(super) fn fractions(&self, region: Region, trimmed: Region) -> (f64, f64, f64, f64) {
        let fx = |x: usize| x as f64 / self.bw as f64;
        let fy = |y: usize| y as f64 / self.bh as f64;
        let inset = |v: f64, moved: bool, dir: f64| if moved { v + dir * EDGE_PAD } else { v };
        (
            inset(fx(trimmed.0), trimmed.0 != region.0, 1.0),
            inset(fy(trimmed.1), trimmed.1 != region.1, 1.0),
            inset(fx(trimmed.2), trimmed.2 != region.2, -1.0),
            inset(fy(trimmed.3), trimmed.3 != region.3, -1.0),
        )
    }
}

/// The frame of a scan: the photo without the film rebate around it (bare
/// film base on a negative, black unexposed film on a slide) or the
/// holder's dark or bright edges, as (left, top, right, bottom) fractions
/// of the scan. **Ours:** a pixel is border when it is near the film base,
/// nearly black or clipped; each side moves in while most of the row or
/// column there is border, then a little more for the soft edge. `None`
/// when there's no clear border.
pub fn detect_frame(
    rgb: &[f32],
    w: usize,
    h: usize,
    kind: NegativeType,
    k: &NegativeStrengths,
) -> Option<(f64, f64, f64, f64)> {
    let border = Border::of(rgb, w, h, kind, k)?;
    let whole = border.whole();
    let trimmed = border.trim(whole);
    (trimmed != whole).then(|| border.fractions(whole, trimmed))
}
