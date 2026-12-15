// SPDX-License-Identifier: GPL-3.0-or-later
//! Which process version an edit is from. Decided here once, for the engine
//! (which reads an old edit's Basic sliders as today's) and for the sidecar
//! writer (which names the version, so Lightroom reads the edit as we do).

use crate::Value;
use std::collections::BTreeMap;

/// The process version Lightroom Classic 16 writes (measured in the trial).
pub const CURRENT: &str = "15.4";

/// The old process versions' Basic sliders.
pub const LEGACY_TONE: [&str; 7] = [
    "Exposure",
    "Brightness",
    "Contrast",
    "Shadows",
    "HighlightRecovery",
    "FillLight",
    "Clarity",
];

/// Settings that say nothing about the look.
const BOOKKEEPING: &[&str] = &[
    "Version",
    "ProcessVersion",
    "CompatibleVersion",
    "HasSettings",
    "AlreadyApplied",
];

/// Whether the edit is from process version 2010 or 2003: its
/// `ProcessVersion` is below 6.7, or it names none and has old tone sliders
/// but no 2012 ones.
pub fn is_old(settings: &BTreeMap<String, Value>) -> bool {
    match settings.get("ProcessVersion").and_then(Value::as_f64) {
        Some(pv) => pv < 6.7,
        None => {
            LEGACY_TONE.iter().any(|t| settings.contains_key(*t))
                && !settings.keys().any(|k| k.ends_with("2012"))
        }
    }
}

/// Whether `settings` change the look: a setting outside the registry's
/// `metadata` and `process` groups (`RawFileName`, `ProcessVersion`, …),
/// and not a number at its default (Lightroom writes every slider, at 0,
/// into the sidecar of a photo nobody touched).
pub fn changes_look(settings: &BTreeMap<String, Value>) -> bool {
    let registry = crate::registry::Registry::builtin();
    settings.iter().any(|(name, v)| {
        if BOOKKEEPING.contains(&name.as_str()) {
            return false;
        }
        let Some(info) = registry.lookup(name) else {
            return true;
        };
        if ["metadata", "process"].contains(&info.group.as_str()) {
            return false;
        }
        let number = match v {
            Value::Number(n) => Some(*n),
            Value::Text(t) => t.trim().trim_start_matches('+').parse().ok(),
            _ => None,
        };
        !matches!((number, registry.numeric_default(name)), (Some(n), Some(d)) if n == d)
    })
}

/// `settings` with `ProcessVersion` set to [`CURRENT`], when they name none,
/// hold a develop setting and are not an old edit. Lightroom reads an edit
/// without a version that has a setting old processes also had (`Sharpness`,
/// `LuminanceSmoothing`) as a 2003 edit and drops its 2012 settings; we read
/// it as current, so a sidecar says so. `None` when nothing needs adding.
pub fn with_current(settings: &BTreeMap<String, Value>) -> Option<BTreeMap<String, Value>> {
    let develop = settings
        .keys()
        .any(|k| !BOOKKEEPING.contains(&k.as_str()) && !k.contains(':') && !k.starts_with('{'));
    if settings.contains_key("ProcessVersion") || !develop || is_old(settings) {
        return None;
    }
    let mut out = settings.clone();
    out.insert("ProcessVersion".into(), Value::Text(CURRENT.into()));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn old_by_version_or_by_old_sliders_alone() {
        let n = Value::Number;
        assert!(is_old(&edit(&[(
            "ProcessVersion",
            Value::Text("5.0".into())
        )])));
        assert!(!is_old(&edit(&[(
            "ProcessVersion",
            Value::Text("15.4".into())
        )])));
        assert!(is_old(&edit(&[("Contrast", n(30.0))])));
        assert!(!is_old(&edit(&[
            ("Contrast", n(30.0)),
            ("Contrast2012", n(5.0))
        ])));
        assert!(!is_old(&edit(&[("Sharpness", n(40.0))])));
    }

    #[test]
    fn a_current_edit_without_a_version_gets_one() {
        let n = Value::Number;
        let out = with_current(&edit(&[("Sharpness", n(40.0)), ("Exposure2012", n(1.0))]))
            .expect("named");
        assert_eq!(
            out.get("ProcessVersion"),
            Some(&Value::Text(CURRENT.into()))
        );
        assert_eq!(out.get("Exposure2012"), Some(&n(1.0)));
    }

    #[test]
    fn nothing_added_where_it_would_change_the_edit_or_say_nothing() {
        let n = Value::Number;
        let named = edit(&[
            ("ProcessVersion", Value::Text("11.0".into())),
            ("Sharpness", n(4.0)),
        ]);
        assert_eq!(with_current(&named), None);
        assert_eq!(
            with_current(&edit(&[("Brightness", n(60.0))])),
            None,
            "old edit"
        );
        assert_eq!(with_current(&BTreeMap::new()), None);
        assert_eq!(
            with_current(&edit(&[("HasSettings", Value::Bool(true))])),
            None
        );
        assert_eq!(with_current(&edit(&[("amb:LUTAmount", n(50.0))])), None);
    }
}
