// SPDX-License-Identifier: GPL-3.0-or-later
//! The plan's table steps: a `.cube` LUT and a camera profile's hue/sat and
//! look tables. Each holds the numbers a backend needs to look the tables up
//! itself, and [`apply_cpu`](LutPlan::apply_cpu) runs the engine's own code
//! on them, for a backend that has no kernel (and for the tests).

use rayon::prelude::*;

use crate::buffer::Image;
use crate::lut::CubeTables;
use crate::pipeline::{LookLut, apply_lut, srgb_matrices};
use crate::profile::HsvTable;

/// A LUT look on display-linear ProPhoto (see `pipeline::apply_lut`).
#[derive(Debug, Clone)]
pub struct LutPlan {
    /// The look, as the CPU applies it.
    look: LookLut,
    /// Its mix with the original, 0..1.
    pub amount: f32,
    /// The tables as flat floats.
    pub tables: CubeTables,
    /// Linear ProPhoto to linear sRGB, and back.
    pub to_srgb: [[f32; 3]; 3],
    pub to_pro: [[f32; 3]; 3],
}

impl LutPlan {
    pub(crate) fn new(look: LookLut) -> LutPlan {
        let (to_srgb, to_pro) = srgb_matrices();
        LutPlan {
            amount: look.amount as f32,
            tables: look.table.tables(),
            look,
            to_srgb,
            to_pro,
        }
    }

    /// The engine's own LUT stage.
    pub fn apply_cpu(&self, img: &mut Image) {
        apply_lut(img, &self.look);
    }
}

/// A camera profile's tables, with the Exposure gain around the look table
/// and the Calibration panel's shadow tint, all on scene-linear ProPhoto
/// after the camera matrix.
#[derive(Debug, Clone)]
pub struct ProfileTablesPlan {
    pub hue_sat_map: Option<HsvTable>,
    pub look_table: Option<HsvTable>,
    pub gain_before_look: f32,
    pub gain_after_look: f32,
    /// The shadow tint: the light to take off each channel, and its toe.
    pub shadow_tint: Option<([f32; 3], f32)>,
}

impl ProfileTablesPlan {
    /// The engine's own code for these tables.
    pub fn apply_cpu(&self, img: &mut Image) {
        img.rgb.par_chunks_mut(3).for_each(|o| {
            if let Some(t) = &self.hue_sat_map {
                t.apply(o);
            }
            o.iter_mut().for_each(|v| *v *= self.gain_before_look);
            if let Some(t) = &self.look_table {
                t.apply(o);
            }
            o.iter_mut().for_each(|v| *v *= self.gain_after_look);
            if let Some((take, toe)) = self.shadow_tint {
                crate::primaries::tint_shadows(o, take, toe);
            }
        })
    }
}
