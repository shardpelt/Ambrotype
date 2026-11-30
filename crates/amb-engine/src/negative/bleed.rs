// SPDX-License-Identifier: GPL-3.0-or-later
//! Channel bleed: a scanner's or film's dye layers cross-talk, so a pure
//! red exposure also darkens the green and blue records a little.
//!
//! **Ours.** The six off-diagonal terms (`amb:BleedRG` …, percent) act on a
//! negative's *densities* (−log10 of transmittance against the film base),
//! because dye crosstalk is additive in density: each dye's absorption
//! adds, whatever light passes through the others. Out of density `D`, a
//! channel is `D_r − (RG·D_g + RB·D_b) / 100`, and likewise for green and
//! blue (the first letter is the channel corrected, the second the one
//! that bleeds into it). The film base has density 0, so it stays the
//! base. The diagonal is implied (1), and with every term 0 nothing runs.
//! The levels are measured on these corrected densities, so Auto and the
//! conversion agree.

/// Off-diagonal terms in the order RG, RB, GR, GB, BR, BG, in percent.
pub type Bleed = [f64; 6];

/// No bleed.
pub const NO_BLEED: Bleed = [0.0; 6];

/// Whether `b` changes anything.
pub fn is_active(b: &Bleed) -> bool {
    b.iter().any(|&t| t != 0.0)
}

/// Densities `d` (red, green, blue) with the bleed taken out.
pub fn unbleed(d: [f64; 3], b: &Bleed) -> [f64; 3] {
    [
        d[0] - (b[0] * d[1] + b[1] * d[2]) / 100.0,
        d[1] - (b[2] * d[0] + b[3] * d[2]) / 100.0,
        d[2] - (b[4] * d[0] + b[5] * d[1]) / 100.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_identity_and_a_term_moves_its_channel() {
        let d = [0.4, 0.7, 1.1];
        assert!(!is_active(&NO_BLEED));
        assert_eq!(unbleed(d, &NO_BLEED), d);
        // Green bleeding into red: 10 % of green's density leaves red.
        let r = unbleed(d, &[10.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((r[0] - (0.4 - 0.07)).abs() < 1e-12);
        assert_eq!((r[1], r[2]), (d[1], d[2]));
        // Blue into green, red into blue.
        let r = unbleed(d, &[0.0, 0.0, 0.0, 20.0, 5.0, 0.0]);
        assert!((r[1] - (0.7 - 0.22)).abs() < 1e-12);
        assert!((r[2] - (1.1 - 0.02)).abs() < 1e-12);
        // The film base (density 0) stays the base.
        assert_eq!(unbleed([0.0; 3], &[9.0; 6]), [0.0; 3]);
    }
}
