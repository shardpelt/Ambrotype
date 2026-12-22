// SPDX-License-Identifier: GPL-3.0-or-later
//! Operations that render photos, shared by the `amb` tool and the editor: raws to JPEGs, edit replays, merges, objects, bursts, dust, red eyes and negatives. The library itself (folders, catalogue, sidecars) is `amb-library`.

pub mod ai_label;
pub mod burst;
pub mod cleanup;
pub mod collage;
pub mod convert;
pub mod darkroom;
pub mod denoise;
pub mod dust;
pub mod export_batch;
mod export_marker;
pub use export_marker::{OutFolder, Place};
pub mod flat_field;
pub mod frames;
mod guard;
pub mod merge;
pub mod negative;
pub mod object;
pub mod output;
pub mod print;
pub mod red_eye;
pub mod render;
pub mod replay;
pub mod snap;
pub mod style;
