// SPDX-License-Identifier: GPL-3.0-or-later
//! Red eye commands: `add_red_eye`, `set_red_eye`, `remove_red_eye`, and the
//! `list_red_eyes` description. They edit `RedEyeInfo` in Lightroom's own
//! layout ([`amb_presets::red_eye`]), keeping the fields they don't know.
//! Eyes are addressed by position from 0, as `list_red_eyes` shows them.
//! Positions and sizes are fractions of the uncropped photo in stored
//! orientation: the first number of its width, the second of its height.

use std::collections::BTreeMap;

use amb_presets::Value;
use amb_presets::limits::MAX_RED_EYES;
use amb_presets::red_eye::{self, DEFAULT_CATCHLIGHT, Eye, Fields, RED_EYE_TAG};
use serde_json::{Map, json};

use crate::Error;
use crate::convert::{Clamp, json_number};
use crate::spots::{clamp, invalid, point};

/// The pupil's smallest and largest half-extent.
const SIZE: (f64, f64) = (0.0002, 0.25);

/// A new eye, as the command gives it.
pub struct NewEye {
    pub at: [f64; 2],
    pub size: [f64; 2],
    pub pet: bool,
    /// 0-100.
    pub pupil_size: f64,
    /// 0-100.
    pub darken: f64,
    pub catchlight: bool,
}

fn store(next: &mut BTreeMap<String, Value>, list: Vec<Value>) {
    if list.is_empty() {
        next.remove(RED_EYE_TAG);
    } else {
        next.insert(RED_EYE_TAG.to_string(), Value::Seq(list));
    }
}

fn check_at(name: &str, at: [f64; 2]) -> Result<(), Error> {
    if at.iter().all(|v| v.is_finite()) && crate::masks::near_frame(at) {
        Ok(())
    } else {
        Err(invalid(
            name,
            "a position is two fractions of the photo, from 0 to 1",
        ))
    }
}

fn sized(name: &str, size: (f64, f64), clamped: &mut Vec<Clamp>) -> Result<(f64, f64), Error> {
    if !(size.0.is_finite() && size.1.is_finite() && size.0 > 0.0 && size.1 > 0.0) {
        return Err(invalid(name, "a size is two numbers above 0"));
    }
    Ok((
        clamp(name, size.0, SIZE.0, SIZE.1, clamped),
        clamp(name, size.1, SIZE.0, SIZE.1, clamped),
    ))
}

/// `add_red_eye`.
pub fn add(
    next: &mut BTreeMap<String, Value>,
    e: &NewEye,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let mut list = red_eye::entries(next).to_vec();
    if list.len() >= MAX_RED_EYES {
        return Err(invalid(
            "red eye",
            format!("an edit may have at most {MAX_RED_EYES} corrected eyes"),
        ));
    }
    check_at("at", e.at)?;
    let eye = Eye {
        centre: (e.at[0], e.at[1]),
        size: sized("size", (e.size[0], e.size[1]), clamped)?,
        pet: e.pet,
        pupil_size: clamp("pupil_size", e.pupil_size, 0.0, 100.0, clamped) / 100.0,
        darken: clamp("darken", e.darken, 0.0, 100.0, clamped) / 100.0,
        catchlight: e.catchlight,
        catchlight_at: DEFAULT_CATCHLIGHT,
    };
    list.push(Value::Text(red_eye::new_eye(&eye)));
    store(next, list);
    Ok(())
}

/// The fields and the eye at `index`.
fn eye_of(list: &[Value], index: usize) -> Result<(Fields, Eye), Error> {
    let n = list.len();
    let Some(entry) = list.get(index) else {
        return Err(invalid(
            format!("eye {index}"),
            if n == 0 {
                "there are no corrected eyes yet; add one with add_red_eye".to_string()
            } else {
                format!("there are {n} eye(s), numbered from 0")
            },
        ));
    };
    let fields = entry.as_str().and_then(Fields::parse);
    fields
        .and_then(|f| f.eye().map(|e| (f, e)))
        .ok_or_else(|| invalid(format!("eye {index}"), "is not an eye we can read"))
}

const KEYS: &[&str] = &[
    "at",
    "size",
    "pet",
    "pupil_size",
    "darken",
    "catchlight",
    "catchlight_at",
];

/// `set_red_eye`: move, resize or change an eye.
pub fn set(
    next: &mut BTreeMap<String, Value>,
    index: usize,
    values: &Map<String, serde_json::Value>,
    clamped: &mut Vec<Clamp>,
) -> Result<(), Error> {
    let mut list = red_eye::entries(next).to_vec();
    let (mut fields, mut eye) = eye_of(&list, index)?;
    for (key, v) in values {
        let name = format!("eye {index} {key}");
        let mut slider = |v: &serde_json::Value| {
            let n = (json_number(v).filter(|n| n.is_finite()))
                .ok_or_else(|| invalid(&name, format!("expects a number, got {v}")))?;
            Ok::<f64, Error>(clamp(&name, n, 0.0, 100.0, clamped) / 100.0)
        };
        let switch = |v: &serde_json::Value| {
            v.as_bool()
                .ok_or_else(|| invalid(&name, "expects true or false"))
        };
        match key.as_str() {
            "at" => {
                let (x, y) = point(&name, v)?;
                check_at(&name, [x, y])?;
                eye.centre = (x, y);
            }
            "size" => eye.size = sized(&name, point(&name, v)?, clamped)?,
            "pet" => eye.pet = switch(v)?,
            "pupil_size" => eye.pupil_size = slider(v)?,
            "darken" => eye.darken = slider(v)?,
            "catchlight" => eye.catchlight = switch(v)?,
            "catchlight_at" => {
                let (x, y) = point(&name, v)?;
                eye.catchlight_at = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
            }
            _ => {
                return Err(invalid(
                    &name,
                    format!("unknown value; use one of: {}", KEYS.join(", ")),
                ));
            }
        }
    }
    fields.update(&eye);
    list[index] = Value::Text(fields.to_text());
    store(next, list);
    Ok(())
}

/// `remove_red_eye`.
pub fn remove(next: &mut BTreeMap<String, Value>, index: usize) -> Result<(), Error> {
    let mut list = red_eye::entries(next).to_vec();
    if index >= list.len() {
        eye_of(&list, index)?;
    }
    list.remove(index);
    store(next, list);
    Ok(())
}

/// The corrected eyes of `settings` as the editor and AI clients see them.
pub fn describe(settings: &BTreeMap<String, Value>) -> serde_json::Value {
    let percent = |v: f64| (v * 100.0).round();
    let eyes: Vec<serde_json::Value> = red_eye::entries(settings)
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let e = red_eye::read(v)?;
            let mut d = json!({
                "index": i,
                "kind": if e.pet { "pet" } else { "red" },
                "at": [e.centre.0, e.centre.1],
                "size": [e.size.0, e.size.1],
                "pupil_size": percent(e.pupil_size),
                "darken": percent(e.darken),
            });
            if e.pet {
                d["catchlight"] = json!(e.catchlight);
                d["catchlight_at"] = json!([e.catchlight_at.0, e.catchlight_at.1]);
            }
            Some(d)
        })
        .collect();
    json!({ "eyes": eyes, "on": red_eye::enabled(settings) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(at: [f64; 2]) -> NewEye {
        NewEye {
            at,
            size: [0.01, 0.015],
            pet: false,
            pupil_size: 50.0,
            darken: 50.0,
            catchlight: true,
        }
    }

    fn obj(v: serde_json::Value) -> Map<String, serde_json::Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn add_set_remove() {
        let (mut s, mut clamped) = (BTreeMap::new(), Vec::new());
        add(&mut s, &new([0.3, 0.4]), &mut clamped).unwrap();
        let pet = NewEye {
            pet: true,
            ..new([0.6, 0.4])
        };
        add(&mut s, &pet, &mut clamped).unwrap();
        let d = describe(&s);
        assert_eq!(d["eyes"][0]["kind"], "red");
        assert_eq!(d["eyes"][0]["at"], json!([0.3, 0.4]));
        assert_eq!(d["eyes"][1]["kind"], "pet");
        assert_eq!(d["eyes"][1]["catchlight"], true);
        let change = json!({"at": [0.31, 0.41], "size": [0.02, 0.9], "darken": 80, "pupil_size": 30, "pet": true, "catchlight": false});
        set(&mut s, 0, &obj(change), &mut clamped).unwrap();
        assert_eq!(clamped.len(), 1, "the size is clamped");
        let d = describe(&s);
        assert_eq!(d["eyes"][0]["at"], json!([0.31, 0.41]));
        assert_eq!(d["eyes"][0]["size"], json!([0.02, 0.25]));
        assert_eq!(d["eyes"][0]["darken"], 80.0);
        assert_eq!(d["eyes"][0]["pupil_size"], 30.0);
        assert_eq!(d["eyes"][0]["catchlight"], false);
        for bad in [
            json!({"radius": 1}),
            json!({"pet": 1}),
            json!({"at": [5, 5]}),
            json!({"size": [0, 0.1]}),
        ] {
            let before = s.clone();
            assert!(set(&mut s, 0, &obj(bad), &mut clamped).is_err());
            assert_eq!(s, before);
        }
        remove(&mut s, 0).unwrap();
        remove(&mut s, 0).unwrap();
        assert!(!s.contains_key(RED_EYE_TAG));
        let err = remove(&mut s, 0).unwrap_err().to_string();
        assert!(err.contains("no corrected eyes yet"), "{err}");
    }

    #[test]
    fn a_change_keeps_lightrooms_other_fields() {
        let text = "x = 0.313636, y = 0.302703, width = 0.012908, height = 0.019600, alpha = -0.089710, density = 0.916613, strength = 0.176716, redBias = 0.472549, pupilSize = 0.500000, pupilDarkenAmount = 0.500000, adaptivePupilColor = 0, gammaEncodeCorrection = 1, showPetEyeHighlight = 1, highlightX = 0.591000, highlightY = 0.424000";
        let list = Value::Seq(vec![Value::Text(text.into())]);
        let mut s = BTreeMap::from([(RED_EYE_TAG.to_string(), list)]);
        set(&mut s, 0, &obj(json!({"darken": 75})), &mut Vec::new()).unwrap();
        assert_eq!(
            red_eye::entries(&s)[0].as_str().unwrap(),
            text.replace("Amount = 0.500000", "Amount = 0.750000")
        );
    }

    #[test]
    fn eyes_have_a_cap() {
        let mut s = BTreeMap::new();
        for _ in 0..MAX_RED_EYES {
            add(&mut s, &new([0.5, 0.5]), &mut Vec::new()).unwrap();
        }
        assert!(add(&mut s, &new([0.5, 0.5]), &mut Vec::new()).is_err());
    }
}
