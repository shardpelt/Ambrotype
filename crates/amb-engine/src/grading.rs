// SPDX-License-Identifier: GPL-3.0-or-later
//! Color Grading's curves: the shadow, midtone, highlight and global wheels,
//! with Blending and Balance, as one tone curve per channel.
//!
//! The form and the numbers are ours, measured on Lightroom Classic 16's
//! renders of the trial's charts (`1a-synthetic`, `19b-grade`, 2026-12-12;
//! docs/lightroom-trial-plan.md §6 Results). There, all of Color Grading acts
//! on red, green and blue by themselves, in linear ProPhoto: the curves read
//! off a grey ramp give every patch of the colour charts (median error under
//! 0.01 ΔE00).
//!
//! - **Global and midtones** shift a channel on the logistic scale (its odds
//!   are multiplied), so black and white stay: by the wheel's colour and
//!   luminance, and for the midtones by a weight that is 1 in the middle.
//! - **Shadows** multiply a channel, **highlights** multiply its distance
//!   from white, by the wheel's colour with its luminance taken out, so a
//!   tint doesn't darken or lighten. Their Luminance goes the same way where
//!   it darkens shadows or lightens highlights; the other way it adds light
//!   to the shadows, black too, or takes it from the highlights.

use crate::color::{Grading, Wheel};
use crate::local::srgb_encode;

/// Tones the tables hold, evenly spaced from black to white in sRGB-encoded
/// values.
const TONES: usize = 33;

/// A wheel's share of a channel's odds at Sat 100 and at Luminance 100
/// (global and midtones): 0.5 is no change.
const ODDS_SAT: f32 = 0.14;
const ODDS_LUM: f32 = 0.12;

/// Red's, green's and blue's parts in a colour's luminance (ProPhoto's).
const LUMA: [f32; 3] = [0.288, 0.712, 0.0];
/// A tint's reach at Sat 100, and the furthest it goes down (shadows) and up
/// (highlights): past that, all three channels move back together.
const TINT: f32 = 2.0;
const TINT_FLOOR: f32 = -0.86;
const TINT_CEILING: f32 = 0.775;
/// Shadow Luminance −100 and highlight Luminance +100, as a tint's reach.
const SHADOW_DARKEN: f32 = 0.909;
const HIGHLIGHT_LIGHTEN: f32 = 0.965;

/// How Blending goes from 50 to 100 between the measured curves (75 was
/// rendered too; from 0 to 50 it is a straight line).
const BLENDING_CURVE: f32 = 1.4;
/// Balance −100 reads the shadows' and highlights' weights at the tone to
/// this power, +100 at its inverse (from −50 and 50).
const BALANCE_BASE: f32 = 2.1;

/// The shadows' weight by tone at Blending 0, 50 and 100, and its part that
/// grows with the tint's square.
const SHADOW: [[f32; TONES]; 3] = [
    [
        1.0342, 1.0342, 1.0342, 1.0282, 0.9952, 0.9267, 0.8377, 0.7285, 0.6062, 0.4758, 0.3503,
        0.2374, 0.1450, 0.0763, 0.0311, 0.0069, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0005, 0.0016, 0.0023, 0.0025, 0.0021, 0.0013, 0.0004, 0.0,
    ],
    [
        1.0430, 1.0430, 1.0430, 1.0356, 1.0054, 0.9493, 0.8768, 0.7892, 0.6913, 0.5861, 0.4826,
        0.3864, 0.3032, 0.2362, 0.1860, 0.1514, 0.1299, 0.1143, 0.0994, 0.0855, 0.0725, 0.0606,
        0.0497, 0.0400, 0.0313, 0.0238, 0.0173, 0.0119, 0.0075, 0.0042, 0.0018, 0.0005, 0.0,
    ],
    [
        1.1575, 1.1575, 1.1575, 1.1641, 1.1504, 1.1176, 1.0765, 1.0316, 0.9810, 0.9261, 0.8669,
        0.8039, 0.7367, 0.6673, 0.5975, 0.5291, 0.4641, 0.4040, 0.3495, 0.2999, 0.2548, 0.2138,
        0.1767, 0.1433, 0.1135, 0.0875, 0.0652, 0.0462, 0.0306, 0.0181, 0.0086, 0.0024, 0.0,
    ],
];
const SHADOW_SQUARE: [f32; TONES] = [
    0.0484, 0.0484, 0.0484, 0.0385, 0.0366, 0.0477, 0.0558, 0.0591, 0.0573, 0.0505, 0.0409, 0.0308,
    0.0218, 0.0150, 0.0104, 0.0076, 0.0061, 0.0051, 0.0042, 0.0033, 0.0025, 0.0019, 0.0013, 0.0009,
    0.0006, 0.0003, 0.0002, 0.0001, 0.0, 0.0, 0.0, 0.0, 0.0,
];
/// The highlights' weight by tone at Blending 0, 50 and 100, and its part
/// that grows with the tint's square.
const HIGHLIGHT: [[f32; TONES]; 3] = [
    [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0020, 0.0095, 0.0244, 0.0487, 0.0841, 0.1317, 0.1919, 0.2644, 0.3482, 0.4413, 0.5412,
        0.6450, 0.7493, 0.8511, 0.9469, 1.0427,
    ],
    [
        0.0, 0.0, 0.0, 0.0001, 0.0002, 0.0005, 0.0009, 0.0016, 0.0026, 0.0041, 0.0060, 0.0085,
        0.0118, 0.0158, 0.0207, 0.0265, 0.0334, 0.0428, 0.0571, 0.0778, 0.1064, 0.1439, 0.1912,
        0.2485, 0.3155, 0.3914, 0.4749, 0.5640, 0.6569, 0.7516, 0.8466, 0.9409, 1.0352,
    ],
    [
        0.0, 0.0, 0.0001, 0.0004, 0.0008, 0.0018, 0.0034, 0.0059, 0.0097, 0.0151, 0.0223, 0.0319,
        0.0442, 0.0595, 0.0783, 0.1008, 0.1274, 0.1582, 0.1937, 0.2339, 0.2789, 0.3288, 0.3835,
        0.4429, 0.5069, 0.5753, 0.6478, 0.7241, 0.8038, 0.8867, 0.9722, 1.0600, 1.1479,
    ],
];
const HIGHLIGHT_SQUARE: [f32; TONES] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0001, 0.0001, 0.0002, 0.0004, 0.0006,
    0.0010, 0.0014, 0.0021, 0.0035, 0.0058, 0.0097, 0.0157, 0.0243, 0.0355, 0.0491, 0.0639, 0.0780,
    0.0891, 0.0943, 0.0906, 0.0752, 0.0456, 0.0,
];
/// The midtones' weight by tone.
const MIDTONE: [f32; TONES] = [
    0.0, 0.0, 0.0260, 0.0503, 0.0839, 0.1339, 0.1998, 0.2811, 0.3754, 0.4818, 0.5922, 0.7007,
    0.8003, 0.8842, 0.9475, 0.9866, 0.9997, 0.9873, 0.9517, 0.8964, 0.8258, 0.7441, 0.6558, 0.5650,
    0.4749, 0.3883, 0.3074, 0.2338, 0.1686, 0.1125, 0.0656, 0.0283, 0.0,
];
/// Linear light that shadow Luminance adds, and that highlight Luminance
/// below 0 takes away, by tone: per 100, and per 100 squared.
const SHADOW_LIFT: [[f32; TONES]; 2] = [
    [
        0.0060, 0.0087, 0.0134, 0.0183, 0.0231, 0.0276, 0.0314, 0.0342, 0.0356, 0.0354, 0.0337,
        0.0308, 0.0270, 0.0232, 0.0199, 0.0179, 0.0177, 0.0177, 0.0175, 0.0169, 0.0161, 0.0150,
        0.0136, 0.0121, 0.0104, 0.0087, 0.0069, 0.0052, 0.0036, 0.0021, 0.0010, 0.0003, 0.0,
    ],
    [
        0.0078, 0.0076, 0.0064, 0.0049, 0.0032, 0.0016, 0.0002, -0.0009, -0.0016, -0.0019, -0.0019,
        -0.0016, -0.0011, -0.0006, 0.0, 0.0006, 0.0005, 0.0005, 0.0005, 0.0004, 0.0004, 0.0003,
        0.0002, 0.0002, 0.0001, 0.0001, 0.0001, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ],
];
const HIGHLIGHT_DROP: [[f32; TONES]; 2] = [
    [
        0.0, 0.0, 0.0, 0.0001, 0.0002, 0.0003, 0.0006, 0.0010, 0.0017, 0.0026, 0.0037, 0.0052,
        0.0070, 0.0092, 0.0117, 0.0145, 0.0177, 0.0217, 0.0289, 0.0398, 0.0548, 0.0737, 0.0959,
        0.1207, 0.1470, 0.1736, 0.1993, 0.2224, 0.2417, 0.2558, 0.2634, 0.2633, 0.2632,
    ],
    [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.0001, -0.0001, -0.0002, -0.0002,
        -0.0004, -0.0005, -0.0007, -0.0021, -0.0043, -0.0076, -0.0121, -0.0179, -0.0247, -0.0320,
        -0.0393, -0.0457, -0.0503, -0.0522, -0.0504, -0.0444, -0.0337, -0.0230,
    ],
];

/// Steps of a prepared curve, over the square root of linear light.
pub const CURVE_STEPS: usize = 1024;

/// A table's value at `tone` (0..1), straight between its entries.
fn at(table: &[f32; TONES], tone: f32) -> f32 {
    let x = tone.clamp(0.0, 1.0) * (TONES - 1) as f32;
    let i = (x as usize).min(TONES - 2);
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// The light a wheel's Luminance `lum` (0..1) moves at `tone`.
fn lift(tables: &[[f32; TONES]; 2], lum: f32, tone: f32) -> f32 {
    lum * at(&tables[0], tone) + lum * lum * at(&tables[1], tone)
}

/// The colour at `hue` degrees, at full saturation: 0..1 per channel.
fn hue_rgb(hue: f64) -> [f32; 3] {
    let h = (hue.rem_euclid(360.0) / 60.0) as f32;
    [
        (h - 3.0).abs() - 1.0,
        2.0 - (h - 2.0).abs(),
        2.0 - (h - 4.0).abs(),
    ]
    .map(|v| v.clamp(0.0, 1.0))
}

/// The wheel's colour with its luminance taken out, per channel.
fn tint(w: &Wheel) -> [f32; 3] {
    let c = hue_rgb(w.hue);
    let luma: f32 = c.iter().zip(LUMA).map(|(c, l)| c * l).sum();
    c.map(|c| TINT * (w.sat / 100.0) as f32 * (c - luma))
}

/// What the global or midtone wheel multiplies each channel's odds by, as a
/// logarithm.
fn odds(w: &Wheel) -> [f32; 3] {
    let (sat, lum) = ((w.sat / 100.0) as f32, (w.lum / 100.0) as f32);
    hue_rgb(w.hue).map(|c| {
        let m = 0.5 + ODDS_SAT * sat * (2.0 * c - 1.0) + ODDS_LUM * lum;
        (m / (1.0 - m)).ln()
    })
}

/// `x` (0..1) with its odds multiplied by e^`k`.
fn shift_odds(x: f32, k: f32) -> f32 {
    let m = k.exp();
    x * m / (x * m + 1.0 - x)
}

/// Color Grading's curve for each channel.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeCurves {
    curves: [Vec<f32>; 3],
}

impl GradeCurves {
    /// The curves of `g`; `None` when no wheel does anything.
    pub fn new(g: &Grading) -> Option<Self> {
        if g.is_neutral() {
            return None;
        }
        let mut dark = tint(&g.shadows);
        let back = (TINT_FLOOR - dark.iter().copied().fold(f32::MAX, f32::min)).max(0.0);
        let mut light = tint(&g.highlights);
        let over = (light.iter().copied().fold(f32::MIN, f32::max) - TINT_CEILING).max(0.0);
        let shadow_lum = (g.shadows.lum / 100.0) as f32;
        let highlight_lum = (g.highlights.lum / 100.0) as f32;
        for c in 0..3 {
            dark[c] += back + SHADOW_DARKEN * shadow_lum.min(0.0);
            light[c] += HIGHLIGHT_LIGHTEN * highlight_lum.max(0.0) - over;
        }
        let (mid, global) = (odds(&g.midtones), odds(&g.global));
        let balance = BALANCE_BASE.powf(-(g.balance / 100.0) as f32);
        let curves = std::array::from_fn(|c| {
            (0..CURVE_STEPS)
                .map(|i| {
                    let u = i as f32 / (CURVE_STEPS - 1) as f32;
                    let x = u * u;
                    let t = srgb_encode(x).powf(balance);
                    let (s, s_rel) = weight(&SHADOW, t, g.blending);
                    let (h, h_rel) = weight(&HIGHLIGHT, t, g.blending);
                    let (d, l) = (dark[c], light[c]);
                    let sq = [
                        at(&SHADOW_SQUARE, t) * s_rel,
                        at(&HIGHLIGHT_SQUARE, t) * h_rel,
                    ];
                    let y = x
                        + x * (s * d + sq[0] * d * d)
                        + (1.0 - x) * (h * l + sq[1] * l * l)
                        + lift(&SHADOW_LIFT, shadow_lum.max(0.0), t) * s_rel
                        - lift(&HIGHLIGHT_DROP, (-highlight_lum).max(0.0), t) * h_rel;
                    let y = y.clamp(0.0, 1.0);
                    let y = shift_odds(y, mid[c] * at(&MIDTONE, srgb_encode(y)));
                    shift_odds(y, global[c])
                })
                .collect()
        });
        Some(GradeCurves { curves })
    }

    /// Grades one pixel (linear ProPhoto). Light past white moves as white
    /// does, and below black as black does.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|c| {
            let (x, curve) = (rgb[c], &self.curves[c]);
            let inside = x.clamp(0.0, 1.0);
            let u = inside.sqrt() * (CURVE_STEPS - 1) as f32;
            let i = (u as usize).min(CURVE_STEPS - 2);
            x - inside + curve[i] + (curve[i + 1] - curve[i]) * (u - i as f32)
        })
    }

    /// The three curves one after the other, for running them elsewhere (the
    /// GPU).
    pub fn flat(&self) -> Vec<f32> {
        self.curves.concat()
    }
}

/// A region's weight at tone `t` and Blending `blending`, and that weight
/// against the one at Blending 50.
fn weight(tables: &[[f32; TONES]; 3], t: f32, blending: f64) -> (f32, f32) {
    let b = (blending / 50.0).clamp(0.0, 2.0) as f32;
    let (from, u) = if b < 1.0 {
        (0, b)
    } else {
        (1, (b - 1.0).powf(BLENDING_CURVE))
    };
    let w = at(&tables[from], t) * (1.0 - u) + at(&tables[from + 1], t) * u;
    let half = at(&tables[1], t);
    (w, if half > 1e-4 { w / half } else { 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel(hue: f64, sat: f64, lum: f64) -> Wheel {
        Wheel { hue, sat, lum }
    }

    /// Lightroom's renders of a grey ramp (`1a-synthetic`), read at three
    /// tones: the linear red, green and blue each step gives.
    #[test]
    fn wheels_grade_greys_as_lightrooms() {
        let none = Grading::default();
        let rows: [(&str, Grading, [[f32; 3]; 3]); 7] = [
            (
                "shadows 30° at 50",
                Grading {
                    shadows: wheel(30.0, 50.0, 0.0),
                    ..none
                },
                [
                    [0.0269, 0.0173, 0.008],
                    [0.2101, 0.196, 0.1826],
                    [0.6044, 0.5982, 0.5922],
                ],
            ),
            (
                "highlights 240° at 50",
                Grading {
                    highlights: wheel(240.0, 50.0, 0.0),
                    ..none
                },
                [
                    [0.0199, 0.0199, 0.0203],
                    [0.1947, 0.1946, 0.219],
                    [0.5628, 0.5628, 0.7523],
                ],
            ),
            (
                "midtones 120° at 50",
                Grading {
                    midtones: wheel(120.0, 50.0, 0.0),
                    ..none
                },
                [
                    [0.0194, 0.0208, 0.0194],
                    [0.1588, 0.2487, 0.1588],
                    [0.575, 0.6216, 0.5749],
                ],
            ),
            (
                "global 300° at 50",
                Grading {
                    global: wheel(300.0, 50.0, 0.0),
                    ..none
                },
                [
                    [0.0263, 0.0152, 0.0263],
                    [0.2489, 0.1587, 0.2489],
                    [0.6654, 0.5309, 0.6654],
                ],
            ),
            (
                "shadow Luminance 50",
                Grading {
                    shadows: wheel(0.0, 0.0, 50.0),
                    ..none
                },
                [[0.034; 3], [0.209; 3], [0.6039; 3]],
            ),
            (
                "highlight Luminance -50",
                Grading {
                    highlights: wheel(0.0, 0.0, -50.0),
                    ..none
                },
                [[0.0199; 3], [0.1921; 3], [0.5171; 3]],
            ),
            (
                "split toning at Blending 100",
                Grading {
                    shadows: wheel(220.0, 50.0, 0.0),
                    highlights: wheel(40.0, 50.0, 0.0),
                    blending: 100.0,
                    ..none
                },
                [
                    [0.0151, 0.022, 0.0365],
                    [0.1967, 0.2014, 0.2109],
                    [0.6469, 0.5822, 0.4748],
                ],
            ),
        ];
        for (name, g, lightroom) in rows {
            let op = GradeCurves::new(&g).unwrap();
            for (tone, want) in [0.02, 0.2, 0.6].into_iter().zip(lightroom) {
                let got = op.apply([tone; 3]);
                for c in 0..3 {
                    let off = srgb_encode(got[c]) - srgb_encode(want[c]);
                    assert!(off.abs() < 0.006, "{name} at {tone}: {got:?}, not {want:?}");
                }
            }
        }
    }

    #[test]
    fn black_white_and_light_past_white_stay() {
        let g = Grading {
            shadows: wheel(200.0, 80.0, -30.0),
            midtones: wheel(30.0, 60.0, 20.0),
            highlights: wheel(50.0, 70.0, 40.0),
            global: wheel(120.0, 50.0, -40.0),
            ..Grading::default()
        };
        let op = GradeCurves::new(&g).unwrap();
        for v in [0.0, 1.0, 1.7] {
            for out in op.apply([v; 3]) {
                assert!((out - v).abs() < 1e-5, "{v} became {out}");
            }
        }
        assert_eq!(GradeCurves::new(&Grading::default()), None);
    }

    #[test]
    fn balance_moves_the_split() {
        let tinted = |balance| {
            let g = Grading {
                shadows: wheel(240.0, 60.0, 0.0),
                balance,
                ..Grading::default()
            };
            let [r, _, b] = GradeCurves::new(&g).unwrap().apply([0.15; 3]);
            b - r
        };
        assert!(tinted(-50.0) > tinted(0.0) && tinted(0.0) > tinted(50.0));
    }
}
