// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the space goes: the catalogue's photos by folder, year and
//! camera, from its rows (no disk walk), biggest first.

use crate::catalog::Catalog;
use serde::Serialize;
use std::collections::HashMap;

/// What is shown for photos without a date or a camera.
const UNKNOWN: &str = "Unknown";

/// Bytes and photos for each folder, year and camera: `(name, bytes, photos)`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SpaceReport {
    pub by_folder: Vec<(String, u64, usize)>,
    pub by_year: Vec<(String, u64, usize)>,
    pub by_camera: Vec<(String, u64, usize)>,
}

/// The catalogue's photos' file sizes, by folder, year and camera.
pub fn space(cat: &Catalog) -> SpaceReport {
    let rows: Vec<(String, i64, Option<String>, Option<String>)> = cat.with_db(|db| {
        let Ok(mut q) = db.prepare("SELECT folder, size, captured, camera FROM photos") else {
            return Vec::new();
        };
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    });
    let mut folders: HashMap<String, (u64, usize)> = HashMap::new();
    let mut years: HashMap<String, (u64, usize)> = HashMap::new();
    let mut cameras: HashMap<String, (u64, usize)> = HashMap::new();
    for (folder, size, captured, camera) in rows {
        let bytes = size.max(0) as u64;
        let year = captured
            .as_deref()
            .and_then(|c| c.get(..4))
            .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
            .unwrap_or(UNKNOWN)
            .to_string();
        let camera = camera
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| UNKNOWN.into());
        for (map, name) in [
            (&mut folders, folder),
            (&mut years, year),
            (&mut cameras, camera),
        ] {
            let e = map.entry(name).or_default();
            e.0 += bytes;
            e.1 += 1;
        }
    }
    SpaceReport {
        by_folder: sorted(folders),
        by_year: sorted(years),
        by_camera: sorted(cameras),
    }
}

/// Biggest first; equal sizes by name, so the order is the same each time.
fn sorted(map: HashMap<String, (u64, usize)>) -> Vec<(String, u64, usize)> {
    let mut v: Vec<_> = map.into_iter().map(|(k, (b, n))| (k, b, n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}
