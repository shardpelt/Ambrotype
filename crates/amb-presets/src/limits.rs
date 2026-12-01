// SPDX-License-Identifier: GPL-3.0-or-later
//! Caps on sizes that come from outside (agents, sidecars, presets), shared
//! by the engine and the protocol. Real edits are far below every one; a cap
//! only stops a crafted or runaway input from hanging or exhausting memory.

/// Most dabs one brush stroke may hold (a count of stamps).
pub const MAX_DABS: usize = 20_000;

/// Most masks (corrections) one edit may hold. Each keeps a full-frame plane
/// while rendering, so a few hundred already cost gigabytes.
pub const MAX_CORRECTIONS: usize = 256;

/// Most parts (shapes joined by add, subtract or intersect) one mask may
/// hold. Each part is a full-frame pass.
pub const MAX_MASK_PARTS: usize = 64;

/// Most corners one polygon mask may have. Every pixel tests every edge.
pub const MAX_POLYGON_POINTS: usize = 2_000;

/// Most colour samples one colour-range mask may have. Every pixel is
/// measured against every sample.
pub const MAX_COLOR_SAMPLES: usize = 32;
