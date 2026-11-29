// SPDX-License-Identifier: GPL-3.0-or-later
//! Paper sizes and print layouts, both read from data files
//! (`data/papers.json`, `data/print-layouts.json`), so a new size or a new
//! arrangement is a row, not code. Used by contact sheets and `amb print`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const PAPERS_JSON: &str = include_str!("../data/papers.json");
const LAYOUTS_JSON: &str = include_str!("../data/print-layouts.json");
/// Millimetres in an inch.
const MM_PER_INCH: f64 = 25.4;
/// Cell edges this close to the area's edge count as on it (no gap there).
const EDGE_EPS: f64 = 1e-6;

/// A paper size, portrait.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Paper {
    pub id: String,
    pub label: String,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Paper {
    /// Portrait size in pixels at `dpi`, each side rounded to the nearest.
    pub fn pixels(&self, dpi: u32) -> (usize, usize) {
        let px = |mm: f64| (mm / MM_PER_INCH * dpi as f64).round() as usize;
        (px(self.width_mm), px(self.height_mm))
    }
}

/// An arrangement of photos on a page: cells as `[x, y, w, h]`, fractions
/// of the printable area (the paper inside its margins).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layout {
    pub id: String,
    pub label: String,
    pub cells: Vec<[f64; 4]>,
}

impl Layout {
    /// The cells in the same units as `area` (`[w, h]`), each pulled in by
    /// half of `gap` on every edge it shares with a neighbour, so
    /// neighbours stay `gap` apart and edges on the area stay flush.
    pub fn rects(&self, area: [f64; 2], gap: f64) -> Vec<[f64; 4]> {
        let half = gap.max(0.0) / 2.0;
        self.cells
            .iter()
            .map(|&[x, y, w, h]| {
                let inset = |lo: f64, hi: f64, size: f64| {
                    let a = if lo.abs() < EDGE_EPS { 0.0 } else { half };
                    let b = if (hi - 1.0).abs() < EDGE_EPS {
                        0.0
                    } else {
                        half
                    };
                    (lo * size + a, ((hi - lo) * size - a - b).max(0.0))
                };
                let (rx, rw) = inset(x, x + w, area[0]);
                let (ry, rh) = inset(y, y + h, area[1]);
                [rx, ry, rw, rh]
            })
            .collect()
    }
}

/// Every paper size, in the order of the data file.
pub fn papers() -> &'static [Paper] {
    static PAPERS: OnceLock<Vec<Paper>> = OnceLock::new();
    PAPERS.get_or_init(|| {
        serde_json::from_str(PAPERS_JSON).expect("data/papers.json is valid (a test parses it)")
    })
}

/// Every print layout, in the order of the data file.
pub fn layouts() -> &'static [Layout] {
    static LAYOUTS: OnceLock<Vec<Layout>> = OnceLock::new();
    LAYOUTS.get_or_init(|| {
        serde_json::from_str(LAYOUTS_JSON)
            .expect("data/print-layouts.json is valid (a test parses it)")
    })
}

/// The paper called `id` (any case).
pub fn find_paper(id: &str) -> Option<&'static Paper> {
    let id = id.trim();
    papers().iter().find(|p| p.id.eq_ignore_ascii_case(id))
}

/// The layout called `id` (any case).
pub fn find_layout(id: &str) -> Option<&'static Layout> {
    let id = id.trim();
    layouts().iter().find(|l| l.id.eq_ignore_ascii_case(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_five_sizes_at_300_dpi() {
        for (id, size) in [
            ("a4", (2480, 3508)),
            ("a3", (3508, 4961)),
            ("letter", (2550, 3300)),
            ("8x10", (2400, 3000)),
            ("11x14", (3300, 4200)),
        ] {
            assert_eq!(find_paper(id).unwrap().pixels(300), size, "{id}");
        }
    }

    #[test]
    fn every_paper_is_portrait_and_ids_are_unique() {
        assert_eq!(papers().len(), 11);
        for p in papers() {
            assert!(p.width_mm < p.height_mm, "{}", p.id);
            assert_eq!(papers().iter().filter(|q| q.id == p.id).count(), 1);
        }
    }

    #[test]
    fn every_layout_stays_inside_the_area() {
        assert_eq!(layouts().len(), 7);
        for l in layouts() {
            assert!(!l.cells.is_empty(), "{}", l.id);
            for &[x, y, w, h] in &l.cells {
                assert!(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0, "{}", l.id);
                assert!(x + w <= 1.0 + 1e-9 && y + h <= 1.0 + 1e-9, "{}", l.id);
            }
        }
    }

    #[test]
    fn gaps_go_between_neighbours_only() {
        let four = find_layout("4-up").unwrap().rects([100.0, 100.0], 10.0);
        assert_eq!(four[0], [0.0, 0.0, 45.0, 45.0]);
        assert_eq!(four[3], [55.0, 55.0, 45.0, 45.0]);
        let one = find_layout("1-up").unwrap().rects([100.0, 80.0], 10.0);
        assert_eq!(one[0], [0.0, 0.0, 100.0, 80.0]);
    }
}
