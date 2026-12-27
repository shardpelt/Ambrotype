// SPDX-License-Identifier: GPL-3.0-or-later
//! Caps on sizes that come from outside (agents, sidecars, presets), shared
//! by the engine and the protocol. Real edits are far below every one; a cap
//! only stops a crafted or runaway input from hanging or exhausting memory.

/// Most dabs one brush stroke may hold (a count of stamps).
pub const MAX_DABS: usize = 20_000;

/// Most masks (corrections) one edit may hold. People run 10 to 25 masks on
/// a photo (docs/research/12-user-feedback-and-design-implications.md); 64
/// leaves room past that. Each mask keeps one full-frame plane of f32 while
/// rendering: at most 64 × 61 MP × 4 bytes, about 15.6 GB at 61 MP and
/// 6.1 GB at 24 MP.
pub const MAX_CORRECTIONS: usize = 64;

/// Most parts (shapes joined by add, subtract or intersect) one mask may
/// hold. Each part is a full-frame pass.
pub const MAX_MASK_PARTS: usize = 64;

/// Most parts all of one edit's masks may hold together: the full-frame
/// passes a render draws. The two caps above alone multiply to 4,096; this
/// keeps the passes to 4 per mask on average at [`MAX_CORRECTIONS`], far
/// past an edit of 25 masks with a few parts each.
pub const MAX_MASK_PASSES: usize = 256;

/// Most area the brush strokes of one edit's masks may stamp together, and
/// those of its spots, in frames (see `masks::stroke_area`). A count alone
/// doesn't bound the work: a dab may cover the whole photo, about 12 ms at
/// preview size on 4 cores, so this is about a minute. A thousand strokes
/// across the photo with a brush a fifth of its width come to about 2,000.
pub const MAX_BRUSH_AREA: f64 = 5_000.0;

/// Most corners one polygon mask may have. Every pixel tests every edge.
pub const MAX_POLYGON_POINTS: usize = 2_000;

/// Most corners all the polygon masks of one edit may have together. The two
/// caps above alone allow hours of drawing: one polygon of 2,000 corners
/// takes 39 s at 24 MP. People click tens of corners.
pub const MAX_POLYGON_CORNERS: usize = 4_000;

/// Most levels of list or structure in one setting. Real masks use about 7.
/// Past some tens of levels the sidecar written couldn't be read again (the
/// XMP reader stops at 64 nested elements).
pub const MAX_VALUE_DEPTH: usize = 16;

/// Most colour samples one colour-range mask may have. Every pixel is
/// measured against every sample.
pub const MAX_COLOR_SAMPLES: usize = 32;

/// Most effects (`amb:Effects`) one edit may hold. Each is a full-frame pass.
pub const MAX_EFFECTS: usize = 64;

/// Most spots (heal and clone) one edit may hold. Each searches and heals a
/// region, and a photo has no use for more than a few dozen.
pub const MAX_SPOTS: usize = 1_000;

/// Most corrected eyes (red eye and pet eye) one edit may hold: a big group
/// photo has a few dozen.
pub const MAX_RED_EYES: usize = 500;

/// Largest `.cube` colour table read from a path a sidecar names. The
/// largest table we read (a 129-point cube) has 2,146,689 lines of about 27
/// bytes with six decimals (58 MB), 39 with ten (84 MB).
pub const MAX_LUT_BYTES: u64 = 128 << 20;

/// Largest `.lrtemplate` read (a short settings list), and the size past which
/// another file is searched in chunks for its packet. A `.xmp` may be a
/// photo's own sidecar, so it gets [`MAX_PACKET_BYTES`].
pub const MAX_PRESET_BYTES: u64 = 4 << 20;

/// Largest file searched from end to end for an XMP packet (a DNG preset, or
/// a photo that may keep its edit inside). It is read in chunks, so this
/// bounds time, not memory: the largest TIFF there is (4 GB).
pub const MAX_EMBEDDED_BYTES: u64 = 1 << 32;

/// Largest XMP packet taken out of a photo, and largest `.xmp` file read as a
/// preset or sidecar. Far more than a preset's: it can
/// be the photo's own edit, with every brush stroke, and one passed over
/// would open as no edit at all.
pub const MAX_PACKET_BYTES: u64 = 64 << 20;

/// Largest lens profile file (an `.lcp` or a lensfun `.xml`) read. Real ones
/// are under 1 MB; lensfun's largest database file is a few MB.
pub const MAX_PROFILE_BYTES: u64 = 32 << 20;

/// Most entries (lenses, cameras, calibrations) one lens profile file may
/// hold, and most samples all the calibrations of one lens may have together.
/// The whole lensfun database is a few thousand; its largest lens has 472
/// samples.
pub const MAX_PROFILE_ENTRIES: usize = 10_000;

/// Most elements a lens profile file may hold. The largest file of lensfun's
/// database (0.3.4) has 7,252, and an `.lcp` some twelve an entry.
pub const MAX_PROFILE_ELEMENTS: usize = 200_000;

/// Most attributes one element of a lens profile file may have. Lensfun's
/// have 8 at most. The XML reader compares each with every one before it.
pub const MAX_PROFILE_ATTRIBUTES: usize = 256;

/// Longest text one setting may hold (a title, caption or name), in bytes.
/// Lightroom's own fields stay far below; a megabyte string in every
/// sidecar write would only slow the app down.
pub const MAX_TEXT_BYTES: usize = 64 << 10;
