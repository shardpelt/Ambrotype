// SPDX-License-Identifier: GPL-3.0-or-later
//! Why Auto and Match look moved a slider: one plain sentence per changed
//! setting, from the photo's look before, the look aimed for and the look
//! reached. The words are data (`data/explain.json`), so a new setting
//! needs a row, not code.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use amb_presets::Value;
use serde::{Deserialize, Serialize};

use super::Settings;
use super::stats::LookStats;

/// Why one setting changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    /// The setting's registry name.
    pub setting: String,
    /// Its value before; for Temperature and Tint, which the camera sets
    /// when unset, the new value (the old one isn't known here).
    pub from: f64,
    pub to: f64,
    /// The template filled in, numbers rounded to whole numbers.
    pub why: String,
    /// The raw numbers the template names, by placeholder (`mid_before`),
    /// so the editor can translate the template and fill it itself.
    pub values: BTreeMap<String, f64>,
}

/// The templates: `{"<Setting>": {"up": "…", "down": "…"}}`.
const TEMPLATES_JSON: &str = include_str!("../../data/explain.json");

#[derive(Deserialize)]
pub(crate) struct Template {
    pub up: String,
    pub down: String,
}

pub(crate) fn templates() -> &'static BTreeMap<String, Template> {
    static T: OnceLock<BTreeMap<String, Template>> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(TEMPLATES_JSON).unwrap_or_default())
}

/// The stats a template may name, each as `<name>_before`, `_target` and
/// `_after`.
#[cfg(test)]
const STATS: [&str; 10] = [
    "black", "dark", "mid", "light", "white", "contrast", "warmth", "green", "chroma", "detail",
];
/// Fine-scale local contrast (Texture's), as `fine_before` …
const FINE: &str = "fine";

/// One stat of a look (L* percentiles by [`super::L_PERCENTILES`] index).
fn stat(name: &str, s: &LookStats) -> f64 {
    let l = |i: usize| f64::from(s.lightness[i]);
    match name {
        "black" => l(0),
        "dark" => l(3),
        "mid" => l(4),
        "light" => l(5),
        "white" => l(8),
        "contrast" => l(8) - l(0),
        "warmth" => f64::from(s.neutral[1]),
        // Greener is positive: a* is negative towards green.
        "green" => -f64::from(s.neutral[0]),
        "chroma" => f64::from(s.chroma[0]),
        "detail" => f64::from(s.detail[1]),
        FINE => f64::from(s.detail[0]),
        _ => 0.0,
    }
}

/// Every name a template may use between braces.
#[cfg(test)]
fn known_placeholders() -> Vec<String> {
    STATS
        .iter()
        .chain(&[FINE])
        .flat_map(|n| ["before", "target", "after"].map(|w| format!("{n}_{w}")))
        .collect()
}

/// Fill `template`, returning the text and the raw numbers it used.
fn fill(
    template: &str,
    before: &LookStats,
    target: &LookStats,
    after: &LookStats,
) -> (String, BTreeMap<String, f64>) {
    let mut text = String::new();
    let mut values = BTreeMap::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        text += &rest[..open];
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let key = &rest[open + 1..open + close];
        let value = key.rsplit_once('_').and_then(|(name, which)| {
            let s = match which {
                "before" => before,
                "target" => target,
                "after" => after,
                _ => return None,
            };
            Some(stat(name, s))
        });
        match value {
            Some(v) => {
                text += &format!("{}", v.round() as i64);
                values.insert(key.to_string(), v);
            }
            None => text += &rest[open..=open + close],
        }
        rest = &rest[open + close + 1..];
    }
    text += rest;
    (text, values)
}

/// A reason for each numeric setting in `changes` (the last value of a
/// setting counts; order of first appearance), against `base`, the
/// settings before. A setting with no template gets none.
pub fn explain(
    before: &LookStats,
    target: &LookStats,
    after: &LookStats,
    changes: &[(String, Value)],
    base: &Settings,
) -> Vec<Reason> {
    let registry = amb_presets::registry::Registry::builtin();
    let mut order: Vec<&str> = Vec::new();
    let mut last: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, value) in changes {
        if let Some(v) = value.as_f64() {
            if last.insert(name, v).is_none() {
                order.push(name);
            }
        }
    }
    let table = templates();
    order
        .into_iter()
        .filter_map(|name| {
            let template = table.get(name)?;
            let to = last[name];
            let known = base
                .get(name)
                .and_then(Value::as_f64)
                .or_else(|| registry.numeric_default(name));
            // Up or down: the slider's move; without an old value (the
            // camera's white balance) the move the look needs.
            let up = match known {
                Some(from) if from != to => to > from,
                Some(_) => return None,
                None => match name {
                    "Temperature" => stat("warmth", target) >= stat("warmth", before),
                    // Tint's plus is magenta, the opposite of green.
                    "Tint" => stat("green", target) <= stat("green", before),
                    _ => to > 0.0,
                },
            };
            let (why, values) = fill(
                if up { &template.up } else { &template.down },
                before,
                target,
                after,
            );
            Some(Reason {
                setting: name.to_string(),
                from: known.unwrap_or(to),
                to,
                why,
                values,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_names_only_known_placeholders() {
        let known = known_placeholders();
        assert!(!templates().is_empty());
        for (setting, t) in templates() {
            for text in [&t.up, &t.down] {
                let mut rest = text.as_str();
                while let Some(i) = rest.find('{') {
                    let j = rest[i..].find('}').expect("unclosed brace");
                    let key = &rest[i + 1..i + j];
                    assert!(known.iter().any(|k| k == key), "{setting}: {key}");
                    rest = &rest[i + j + 1..];
                }
            }
        }
    }

    #[test]
    fn every_template_is_a_registry_setting() {
        let registry = amb_presets::registry::Registry::builtin();
        for setting in templates().keys() {
            assert!(registry.lookup(setting).is_some(), "{setting}");
        }
    }

    #[test]
    fn fills_the_words_and_keeps_the_numbers() {
        let mut before = test_stats();
        before.lightness[0] = 8.4;
        let mut target = before.clone();
        target.lightness[0] = 14.2;
        let changes = vec![
            ("Shadows2012".to_string(), Value::Number(10.0)),
            ("Shadows2012".to_string(), Value::Number(30.0)),
            ("WhiteBalance".to_string(), Value::Text("Auto".into())),
        ];
        let r = explain(&before, &target, &target, &changes, &Settings::new());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].to, 30.0);
        assert_eq!(
            r[0].why,
            "The shadows sat at 8 of 100; this lifts them towards 14."
        );
        assert_eq!(r[0].values["black_before"], f64::from(8.4f32));
    }

    fn test_stats() -> LookStats {
        LookStats {
            lightness: [10.0, 15.0, 20.0, 30.0, 45.0, 60.0, 75.0, 85.0, 95.0],
            zones: [[0.0; 2]; 3],
            chroma: [20.0, 40.0],
            spread: [10.0, 10.0, 0.0],
            bands: [[0.0; 4]; 8],
            neutral: [0.0, 2.0, 0.3],
            detail: [1.0, 2.0],
        }
    }
}
