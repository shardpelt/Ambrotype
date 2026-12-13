// SPDX-License-Identifier: GPL-3.0-or-later
//! The raw looks every Lightroom edit can name (`crs:Look`): "Adobe Color",
//! its default, and the five beside it. Ours render from our own numbers
//! (`amb-engine`'s `looks.rs`); the creative looks carry a table that isn't
//! read yet.

use crate::value::Value;
use std::collections::BTreeMap;

/// Their names, in Lightroom's order; the last is black and white.
pub const RAW_LOOKS: [&str; 6] = [
    "Adobe Color",
    "Adobe Landscape",
    "Adobe Monochrome",
    "Adobe Neutral",
    "Adobe Portrait",
    "Adobe Vivid",
];
pub const MONOCHROME: &str = "Adobe Monochrome";

/// The profile a raw look goes on top of.
const BASE_PROFILE: &str = "Adobe Standard";

/// The raw look with this name, in any case.
pub fn raw_look(name: &str) -> Option<&'static str> {
    let name = name.trim();
    RAW_LOOKS.into_iter().find(|l| l.eq_ignore_ascii_case(name))
}

/// The raw look an edit names: in its `Look`, or as its profile.
pub fn of(settings: &BTreeMap<String, Value>) -> Option<&'static str> {
    let look = settings.get("Look").and_then(Value::as_struct);
    match look.filter(|l| !l.is_empty()) {
        Some(l) => raw_look(l.get("Name")?.display_text()?),
        None => raw_look(settings.get("CameraProfile")?.as_str()?),
    }
}

/// `CameraProfile` was just set (or taken away): a raw look is kept as
/// Lightroom keeps one, a `Look` on top of Adobe Standard, and any other
/// profile takes the look away. Monochrome turns black and white on, and
/// leaving it turns it off.
pub fn profile_changed(settings: &mut BTreeMap<String, Value>) {
    let before = settings
        .remove("Look")
        .and_then(|l| raw_look(l.as_struct()?.get("Name")?.display_text()?));
    let now = settings
        .get("CameraProfile")
        .and_then(Value::as_str)
        .and_then(raw_look);
    if let Some(look) = now {
        let parts = [
            ("Name", Value::Text(look.into())),
            ("Amount", Value::Number(1.0)),
        ];
        settings.insert(
            "Look".into(),
            Value::Struct(parts.map(|(k, v)| (k.into(), v)).into()),
        );
        settings.insert("CameraProfile".into(), Value::Text(BASE_PROFILE.into()));
    }
    if now == Some(MONOCHROME) {
        settings.insert("ConvertToGrayscale".into(), Value::Bool(true));
    } else if before == Some(MONOCHROME) {
        settings.remove("ConvertToGrayscale");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(s: &mut BTreeMap<String, Value>, profile: &str) {
        s.insert("CameraProfile".into(), Value::Text(profile.into()));
        profile_changed(s);
    }

    #[test]
    fn a_raw_look_is_kept_as_lightroom_keeps_one() {
        let mut s = BTreeMap::new();
        set(&mut s, "adobe monochrome");
        assert_eq!(of(&s), Some(MONOCHROME));
        assert_eq!(s["CameraProfile"].as_str(), Some("Adobe Standard"));
        assert_eq!(s["ConvertToGrayscale"].as_bool(), Some(true));
        set(&mut s, "Adobe Color");
        assert_eq!(of(&s), Some("Adobe Color"));
        assert!(!s.contains_key("ConvertToGrayscale"));
        set(&mut s, "Camera Standard");
        assert_eq!(of(&s), None);
        assert!(!s.contains_key("Look"));
        assert_eq!(s["CameraProfile"].as_str(), Some("Camera Standard"));
    }

    #[test]
    fn another_look_is_not_a_raw_look() {
        let name = BTreeMap::from([("Name".to_string(), Value::Text("Artistic 01".into()))]);
        let s = BTreeMap::from([
            (
                "CameraProfile".to_string(),
                Value::Text("Adobe Color".into()),
            ),
            ("Look".to_string(), Value::Struct(name)),
        ]);
        assert_eq!(of(&s), None);
        assert_eq!(of(&BTreeMap::new()), None);
    }
}
