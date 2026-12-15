// SPDX-License-Identifier: GPL-3.0-or-later
//! Splitting a scan of several frames into its frames: a half-frame scan
//! (two photos side by side) or a strip shot in one go (docs/design/film-negatives.md).

use super::frame::{Border, Region};
use super::*;

/// What the scan holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Two half-frames, split at the gap nearest the middle.
    Half,
    /// A strip of frames at an even spacing; `count` when the number is
    /// known, else it's worked out from the gaps.
    Strip { count: Option<usize> },
}

/// A column (row) is gap when at least this share of it is border. High, so
/// a dark or clipped corner of a photo doesn't make a gap; the rebate along
/// the strip is left out of the share (it is trimmed first).
const GAP_SHARE: f64 = 0.85;
/// The half-frame gap is looked for in the middle of the long side, this
/// share of it. Half-frame holders and cameras put it near the middle, a
/// scan placed a little off-centre still has it inside.
const HALF_SEARCH: f64 = 0.30;
/// A frame that is more border than this is an unexposed end, not a photo.
const UNEXPOSED: f64 = 0.9;
/// Most frames a strip may hold (a roll has 36 to 40). A count past it comes
/// from a typo or a crafted request, and would cut the scan to slivers.
const MAX_STRIP_FRAMES: usize = 100;

/// The frames of a scan as (left, top, right, bottom) fractions of it, in
/// order along its long side; empty when the scan is too small to tell.
/// **Ours:** gaps are runs of columns (rows) that are mostly border, as
/// [`detect_frame`] sees border; a strip's frames are placed at an even
/// pitch fitted to the gaps found, so a faint gap doesn't lose a frame.
pub fn find(
    rgb: &[f32],
    w: usize,
    h: usize,
    kind: NegativeType,
    k: &NegativeStrengths,
    layout: Layout,
) -> Result<Vec<(f64, f64, f64, f64)>, String> {
    let Some(border) = Border::of(rgb, w, h, kind, k) else {
        return Ok(Vec::new());
    };
    let horizontal = border.bw >= border.bh;
    let (len, cross) = if horizontal {
        (border.bw, border.bh)
    } else {
        (border.bh, border.bw)
    };
    // The rebate along the long sides is out of the profile.
    let inner = border.trim(border.whole());
    let (c0, c1) = if horizontal {
        (inner.1, inner.3)
    } else {
        (inner.0, inner.2)
    };
    let profile: Vec<f64> = (0..len)
        .map(|i| {
            if horizontal {
                border.col(i, c0, c1)
            } else {
                border.row(i, c0, c1)
            }
        })
        .collect();
    let mut runs = gap_runs(&profile);
    let start = match runs.first() {
        Some(&(0, e)) => {
            runs.remove(0);
            e
        }
        _ => 0,
    };
    let end = match runs.last() {
        Some(&(s, e)) if e == len => {
            runs.pop();
            s
        }
        _ => len,
    };
    if end <= start {
        return Ok(Vec::new());
    }
    let (cs, ce) = (start as f64, end as f64);
    let spans = match layout {
        Layout::Half => half(&runs, len, cs, ce),
        Layout::Strip { count } => place(&runs, count, cs, ce)?,
    };
    let to_region = |(a, b): (f64, f64)| -> Region {
        let a = (a.round() as usize).min(len - 1);
        let b = (b.round() as usize).clamp(a + 1, len);
        if horizontal {
            (a, 0, b, cross)
        } else {
            (0, a, cross, b)
        }
    };
    Ok(spans
        .into_iter()
        .map(to_region)
        .filter(|r| !matches!(layout, Layout::Strip { .. }) || border.share(*r) < UNEXPOSED)
        .map(|r| border.fractions(r, border.trim(r)))
        .collect())
}

/// The runs (start, end exclusive) of at least [`GAP_SHARE`].
fn gap_runs(profile: &[f64]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut open: Option<usize> = None;
    for (i, p) in profile.iter().enumerate() {
        match (*p >= GAP_SHARE, open) {
            (true, None) => open = Some(i),
            (false, Some(s)) => {
                runs.push((s, i));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(s) = open {
        runs.push((s, profile.len()));
    }
    runs
}

fn centre((s, e): (usize, usize)) -> f64 {
    (s + e) as f64 / 2.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// Two spans: either side of the gap nearest the middle, or of the exact
/// middle when there's no clear gap there.
fn half(gaps: &[(usize, usize)], len: usize, cs: f64, ce: f64) -> Vec<(f64, f64)> {
    let mid = len as f64 / 2.0;
    let near = gaps
        .iter()
        .filter(|g| (centre(**g) - mid).abs() <= HALF_SEARCH / 2.0 * len as f64)
        .min_by(|a, b| {
            (centre(**a) - mid)
                .abs()
                .total_cmp(&(centre(**b) - mid).abs())
        });
    let (g0, g1) = near.map_or((mid, mid), |&(s, e)| (s as f64, e as f64));
    vec![(cs, g0), (g1, ce)]
}

/// The spans of a strip's frames between `cs` and `ce`, on an even pitch
/// fitted (least squares) to the `gaps` found.
fn place(
    gaps: &[(usize, usize)],
    count: Option<usize>,
    cs: f64,
    ce: f64,
) -> Result<Vec<(f64, f64)>, String> {
    let gw = median(gaps.iter().map(|&(s, e)| (e - s) as f64).collect());
    let length = ce - cs;
    let n = count.unwrap_or_else(|| {
        let centres: Vec<f64> = gaps.iter().map(|g| centre(*g)).collect();
        match centres.len() {
            0 => 1,
            1 => 2,
            _ => {
                let pitch = median(centres.windows(2).map(|p| p[1] - p[0]).collect());
                (((length + gw) / pitch.max(1.0)).round() as usize).max(centres.len() + 1)
            }
        }
    });
    if n > MAX_STRIP_FRAMES {
        return Err(format!(
            "A strip can have at most {MAX_STRIP_FRAMES} frames (asked for {n})."
        ));
    }
    let n = n.max(1);
    if n == 1 {
        return Ok(vec![(cs, ce)]);
    }
    // Gap k (1..n) sits at a + pitch * k; each found gap goes to the
    // nearest k, and the line is fitted through them.
    let nominal = (length + gw) / n as f64;
    let mut by_k: std::collections::BTreeMap<usize, f64> = Default::default();
    for g in gaps {
        let c = centre(*g);
        let kk = ((c - cs + gw / 2.0) / nominal).round();
        if kk < 1.0 || kk >= n as f64 {
            continue;
        }
        let kk = kk as usize;
        let want = cs - gw / 2.0 + nominal * kk as f64;
        if by_k
            .get(&kk)
            .is_none_or(|old| (c - want).abs() < (old - want).abs())
        {
            by_k.insert(kk, c);
        }
    }
    let (mut a, mut pitch) = (cs - gw / 2.0, nominal);
    match by_k.len() {
        0 => {}
        1 => {
            if let Some((&kk, &c)) = by_k.iter().next() {
                a = c - pitch * kk as f64;
            }
        }
        m => {
            let m = m as f64;
            let sk: f64 = by_k.keys().map(|&k| k as f64).sum();
            let sc: f64 = by_k.values().sum();
            let skk: f64 = by_k.keys().map(|&k| (k * k) as f64).sum();
            let skc: f64 = by_k.iter().map(|(&k, &c)| k as f64 * c).sum();
            let den = m * skk - sk * sk;
            let slope = (m * skc - sk * sc) / den;
            if den > 0.0 && slope > 0.0 {
                pitch = slope;
                a = (sc - slope * sk) / m;
            }
        }
    }
    Ok((0..n)
        .map(|j| {
            let start = if j == 0 {
                cs
            } else {
                a + pitch * j as f64 + gw / 2.0
            };
            let stop = if j == n - 1 {
                ce
            } else {
                a + pitch * (j + 1) as f64 - gw / 2.0
            };
            (start, stop)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: NegativeStrengths = DEFAULT_STRENGTHS;
    const BASE: [f32; 3] = [0.8, 0.5, 0.3];

    /// A strip scan: film base with a photo (far from the base) in each of
    /// `spans` along x (fractions), between 10% and 90% of the height; a
    /// `bleed` span has photo in its middle rows only, so its gap is faint.
    fn scan(w: usize, h: usize, spans: &[(f64, f64)], bleed: &[(f64, f64)]) -> Vec<f32> {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let fx = x as f64 / w as f64;
                let fy = y as f64 / h as f64;
                let inside = |s: &(f64, f64)| fx >= s.0 && fx < s.1;
                let photo = (spans.iter().any(inside) && (0.1..0.9).contains(&fy))
                    || (bleed.iter().any(inside) && (0.25..0.75).contains(&fy));
                let t = if photo {
                    0.1 + 0.4 * (((x * 7 + y * 3) % 50) as f32 / 50.0)
                } else {
                    1.0
                };
                rgb.extend(BASE.map(|b| b * t));
            }
        }
        rgb
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 0.01, "{a} vs {b}");
    }

    #[test]
    fn a_strip_is_split_into_its_frames() {
        let spans = [(0.02, 0.22), (0.265, 0.465), (0.51, 0.71), (0.755, 0.955)];
        let rgb = scan(1000, 250, &spans, &[]);
        let layout = Layout::Strip { count: None };
        let f = find(&rgb, 1000, 250, NegativeType::Color, &K, layout).unwrap();
        assert_eq!(f.len(), 4, "{f:?}");
        for (got, want) in f.iter().zip(spans) {
            near(got.0, want.0);
            near(got.2, want.1);
            near(got.1, 0.1);
            near(got.3, 0.9);
        }
    }

    #[test]
    fn a_known_count_keeps_a_frame_whose_gap_is_faint() {
        let spans = [(0.02, 0.22), (0.265, 0.465), (0.51, 0.71), (0.755, 0.955)];
        // The photo bleeds across the gap between frames 2 and 3.
        let rgb = scan(1000, 250, &spans, &[(0.465, 0.51)]);
        let layout = Layout::Strip { count: Some(4) };
        let f = find(&rgb, 1000, 250, NegativeType::Color, &K, layout).unwrap();
        assert_eq!(f.len(), 4, "{f:?}");
        for (got, want) in f.iter().zip(spans) {
            near(got.0, want.0);
            near(got.2, want.1);
        }
    }

    #[test]
    fn a_strip_count_past_the_limit_is_an_error() {
        let rgb = scan(1000, 250, &[(0.02, 0.22)], &[]);
        let layout = Layout::Strip { count: Some(101) };
        let e = find(&rgb, 1000, 250, NegativeType::Color, &K, layout).unwrap_err();
        assert!(e.contains("100"), "{e}");
    }

    #[test]
    fn a_strip_count_past_the_scan_gives_thin_frames_in_order() {
        // More frames asked for than the scan has columns of photo.
        let rgb = scan(80, 40, &[(0.05, 0.95)], &[]);
        let layout = Layout::Strip { count: Some(100) };
        let f = find(&rgb, 80, 40, NegativeType::Color, &K, layout).unwrap();
        assert!(!f.is_empty() && f.len() <= 100, "{}", f.len());
        for (l, t, r, b) in &f {
            assert!((0.0..1.0).contains(l) && l < r && *r <= 1.0, "{f:?}");
            assert!(t < b, "{f:?}");
        }
        assert!(f.windows(2).all(|p| p[0].0 <= p[1].0), "{f:?}");
    }

    #[test]
    fn a_half_frame_gap_off_the_middle_is_found() {
        let spans = [(0.03, 0.52), (0.58, 0.97)];
        let rgb = scan(800, 400, &spans, &[]);
        let f = find(&rgb, 800, 400, NegativeType::Color, &K, Layout::Half).unwrap();
        assert_eq!(f.len(), 2, "{f:?}");
        near(f[0].2, 0.52);
        near(f[1].0, 0.58);
        near(f[0].0, 0.03);
        near(f[1].2, 0.97);
    }

    #[test]
    fn a_half_frame_without_a_clear_gap_splits_in_the_middle() {
        let rgb = scan(800, 400, &[(0.03, 0.97)], &[]);
        let f = find(&rgb, 800, 400, NegativeType::Color, &K, Layout::Half).unwrap();
        assert_eq!(f.len(), 2);
        near(f[0].2, 0.5);
        near(f[1].0, 0.5);
    }
}
