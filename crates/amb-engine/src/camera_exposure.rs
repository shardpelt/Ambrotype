// SPDX-License-Identifier: GPL-3.0-or-later
//! Lightroom's own exposure for each camera's raws, against ours: a table,
//! measured (`data/camera-exposure.json`). Lightroom renders some cameras'
//! raws brighter or darker by a set amount before its tone curve (the
//! Olympus E-M1 II 0.65 stop brighter, the Pentax K-1 0.69 darker), so
//! without this the same photo comes out that far off.

use serde::Deserialize;
use std::sync::OnceLock;

/// `{"cameras": [{"make", "model", "stops"}]}`, rawler's clean names.
const TABLE_JSON: &str = include_str!("../data/camera-exposure.json");

#[derive(Deserialize)]
struct Table {
    cameras: Vec<Camera>,
}

#[derive(Deserialize)]
struct Camera {
    make: String,
    model: String,
    stops: f32,
}

fn table() -> &'static [Camera] {
    static T: OnceLock<Vec<Camera>> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str::<Table>(TABLE_JSON)
            .map(|t| t.cameras)
            .unwrap_or_default()
    })
}

/// The camera's exposure in stops, by its make and model in any case; 0 for
/// a camera the table doesn't name.
pub(crate) fn stops(make: &str, model: &str) -> f32 {
    table()
        .iter()
        .find(|c| c.make.eq_ignore_ascii_case(make) && c.model.eq_ignore_ascii_case(model))
        .map_or(0.0, |c| c.stops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_finds_its_cameras() {
        assert_eq!(table().len(), 10, "every row parsed");
        assert!((stops("Pentax", "K-1") + 0.69).abs() < 1e-6);
        assert!((stops("OLYMPUS", "e-m1markii") - 0.65).abs() < 1e-6);
        assert_eq!(stops("Ambrotype", "Synthetic"), 0.0);
        assert!(table().iter().all(|c| c.stops.abs() < 2.0));
    }
}
