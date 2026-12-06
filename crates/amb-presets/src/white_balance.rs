// SPDX-License-Identifier: GPL-3.0-or-later
//! White balance by name: the light sources Lightroom's menu offers for a
//! raw, and the Temperature and Tint each one stands for.
//!
//! A Lightroom preset holds the name alone (`crs:WhiteBalance="Daylight"`);
//! a photo's own settings hold the name with both numbers. The numbers are
//! fixed, the same on every camera. (Measured in Lightroom Classic 16.0.1,
//! 2026-12-06: each one set on the ten kit raws at once, then read from its
//! catalogue; docs/lightroom-trial-plan.md, "Third round as run".)

/// One named light source and what it stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightSource {
    /// The value of `WhiteBalance`.
    pub name: &'static str,
    /// `Temperature`, in kelvin.
    pub temperature: f64,
    /// `Tint`, on Lightroom's -150..150 scale.
    pub tint: f64,
}

const fn source(name: &'static str, temperature: f64, tint: f64) -> LightSource {
    LightSource {
        name,
        temperature,
        tint,
    }
}

/// Lightroom's light sources, in its menu's order.
pub const LIGHT_SOURCES: &[LightSource] = &[
    source("Daylight", 5500.0, 10.0),
    source("Cloudy", 6500.0, 10.0),
    source("Shade", 7500.0, 10.0),
    source("Tungsten", 2850.0, 0.0),
    source("Fluorescent", 3800.0, 21.0),
    source("Flash", 5500.0, 0.0),
];

/// The light source a `WhiteBalance` value names. `None` for As Shot, Auto
/// and Custom, which have no numbers of their own.
pub fn light_source(name: &str) -> Option<&'static LightSource> {
    LIGHT_SOURCES.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;

    #[test]
    fn every_light_source_is_inside_the_sliders_range() {
        let registry = Registry::builtin();
        for s in LIGHT_SOURCES {
            for (tag, v) in [("Temperature", s.temperature), ("Tint", s.tint)] {
                let (min, max) = registry.range(tag);
                assert!(
                    min.is_some_and(|m| v >= m) && max.is_some_and(|m| v <= m),
                    "{} {tag} {v}",
                    s.name
                );
            }
            assert_eq!(light_source(s.name), Some(s));
        }
    }

    #[test]
    fn the_other_names_have_no_numbers() {
        for name in ["As Shot", "Auto", "Custom", "", "daylight"] {
            assert_eq!(light_source(name), None, "{name}");
        }
    }
}
