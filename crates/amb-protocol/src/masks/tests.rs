// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the mask commands.

use super::*;

fn obj(v: serde_json::Value) -> Map<String, serde_json::Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn background_is_the_subject_inverted_and_people_its_own_kind() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(&mut s, "background", None, None, None, &mut clamped).unwrap();
    add(&mut s, "people", None, None, None, &mut clamped).unwrap();
    let Value::Seq(list) = &s[MASK_TAG] else {
        panic!()
    };
    let part = |i: usize| -> Fields {
        let Value::Struct(c) = &list[i] else { panic!() };
        let Some(Value::Seq(parts)) = c.get("CorrectionMasks") else {
            panic!()
        };
        let Value::Struct(p) = &parts[0] else {
            panic!()
        };
        p.clone()
    };
    let (b, p) = (part(0), part(1));
    assert_eq!(masks::text(&b, "MaskSubType").as_deref(), Some("1"));
    assert_eq!(b.get("MaskInverted"), Some(&boolean(true)));
    assert_eq!(masks::text(&p, "MaskSubType").as_deref(), Some("3"));
    assert_eq!(p.get("MaskInverted"), Some(&boolean(false)));
}

#[test]
fn add_set_paint_and_remove() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(
        &mut s,
        "linear",
        None,
        None,
        Some(&obj(json!({"ZeroY": 0.6, "FullY": 0.3}))),
        &mut clamped,
    )
    .unwrap();
    set(
        &mut s,
        0,
        None,
        &obj(json!({"Exposure": -0.5, "LocalHighlights2012": -30, "name": "Sky"})),
        &mut clamped,
    )
    .unwrap();
    add(
        &mut s,
        "luminance",
        Some(0),
        Some("intersect"),
        Some(&obj(json!({"LumRange": [0.3, 0.5, 1, 1]}))),
        &mut clamped,
    )
    .unwrap();
    paint(
        &mut s,
        Some(0),
        None,
        Some("subtract"),
        &Stroke {
            dabs: None,
            points: &[[0.1, 0.1], [0.2, 0.1]],
            size: 0.05,
            feather: 50.0,
            flow: 100.0,
            density: 100.0,
            erase: false,
            auto: false,
        },
        &mut clamped,
    )
    .unwrap();
    assert!(clamped.is_empty(), "{clamped:?}");

    let Value::Seq(list) = &s[MASK_TAG] else {
        panic!()
    };
    let Value::Struct(c) = &list[0] else { panic!() };
    // Stored as Lightroom stores them.
    assert_eq!(
        masks::text(c, "LocalExposure2012").as_deref(),
        Some("-0.125")
    );
    assert_eq!(
        masks::text(c, "LocalHighlights2012").as_deref(),
        Some("-0.3")
    );
    let comps = masks::components(c);
    let Value::Struct(range) = &comps[1] else {
        panic!()
    };
    assert_eq!(masks::text(range, "MaskBlendMode").as_deref(), Some("1"));
    assert_eq!(masks::text(range, "MaskValue").as_deref(), Some("0"));
    assert_eq!(masks::flag(range, "MaskInverted"), Some(true));
    assert_eq!(
        masks::range_mask(range).and_then(|r| masks::flag(r, "Invert")),
        Some(true)
    );

    let d = describe(&s);
    let m = &d["masks"][0];
    assert_eq!(m["name"], "Sky");
    assert_eq!(m["sliders"]["LocalExposure2012"], -0.5);
    assert_eq!(m["parts"][1]["mode"], "intersect");
    assert_eq!(m["parts"][2]["kind"], "brush");
    assert_eq!(m["parts"][2]["mode"], "subtract");
    // Dabs fill the gap between the two points.
    assert!(m["parts"][2]["dabs"].as_u64().unwrap() >= 8, "{m}");
    // Written in Lightroom's current layout: an aggregate holding strokes.
    let Value::Seq(list) = &s[MASK_TAG] else {
        panic!()
    };
    let Value::Struct(c) = &list[0] else { panic!() };
    let Value::Struct(brush) = &masks::components(c)[2] else {
        panic!()
    };
    assert_eq!(
        masks::text(brush, "What").as_deref(),
        Some("Mask/Aggregate")
    );
    assert_eq!(masks::text(brush, "MaskBlendMode").as_deref(), Some("1"));
    assert_eq!(masks::brush_strokes(&[brush]).len(), 1);

    // A second stroke joins the brush part; then erase in it.
    let stroke = |erase| Stroke {
        dabs: None,
        points: &[[0.3, 0.3]],
        size: 0.05,
        feather: 0.0,
        flow: 100.0,
        density: 100.0,
        erase,
        auto: false,
    };
    paint(&mut s, Some(0), Some(2), None, &stroke(false), &mut clamped).unwrap();
    paint(&mut s, Some(0), Some(2), None, &stroke(true), &mut clamped).unwrap();
    assert_eq!(describe(&s)["masks"][0]["parts"][2]["strokes"], 3);

    set(
        &mut s,
        0,
        Some(2),
        &obj(json!({"mode": "add"})),
        &mut clamped,
    )
    .unwrap();
    let d = describe(&s);
    assert_eq!(d["masks"][0]["parts"][2]["mode"], "add");

    remove(&mut s, 0, Some(1)).unwrap();
    assert_eq!(
        describe(&s)["masks"][0]["parts"].as_array().unwrap().len(),
        2
    );
    remove(&mut s, 0, None).unwrap();
    assert!(!s.contains_key(MASK_TAG));
}

#[test]
fn mode_and_invert_keep_lightroom_mirrors() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(&mut s, "radial", None, None, None, &mut clamped).unwrap();
    set(
        &mut s,
        0,
        Some(0),
        &obj(json!({"invert": true, "Feather": 120})),
        &mut clamped,
    )
    .unwrap();
    assert_eq!(clamped.len(), 1, "Feather clamped");
    let Value::Seq(list) = &s[MASK_TAG] else {
        panic!()
    };
    let Value::Struct(c) = &list[0] else { panic!() };
    let Value::Struct(e) = &masks::components(c)[0] else {
        panic!()
    };
    assert_eq!(masks::flag(e, "MaskInverted"), Some(true));
    assert_eq!(masks::flag(e, "Flipped"), Some(false));
}

#[test]
fn duplicate_and_move() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(&mut s, "linear", None, None, None, &mut clamped).unwrap();
    let stroke = Stroke {
        dabs: None,
        points: &[[0.2, 0.2], [0.4, 0.2]],
        size: 0.05,
        feather: 50.0,
        flow: 100.0,
        density: 100.0,
        erase: false,
        auto: false,
    };
    paint(&mut s, None, None, None, &stroke, &mut clamped).unwrap();
    paint(&mut s, Some(1), Some(0), None, &stroke, &mut clamped).unwrap();
    duplicate(&mut s, 1).unwrap();
    let names = |s: &BTreeMap<String, Value>| -> Vec<String> {
        let d = describe(s);
        d["masks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(&s), ["Mask 1", "Mask 2", "Mask 2 copy"]);
    let ids = |i: usize| -> (String, Vec<String>) {
        let Value::Seq(list) = &s[MASK_TAG] else {
            panic!()
        };
        let Value::Struct(c) = &list[i] else { panic!() };
        let strokes = masks::components(c)
            .iter()
            .filter_map(|e| match e {
                Value::Struct(e) => masks::text(e, "MaskSyncID"),
                _ => None,
            })
            .collect();
        (masks::text(c, "CorrectionSyncID").unwrap(), strokes)
    };
    let ((a, a_strokes), (b, b_strokes)) = (ids(1), ids(2));
    assert_ne!(a, b);
    assert_eq!(a_strokes.len(), b_strokes.len());
    assert!(a_strokes.iter().all(|id| !b_strokes.contains(id)));
    move_to(&mut s, 2, 0).unwrap();
    assert_eq!(names(&s), ["Mask 2 copy", "Mask 1", "Mask 2"]);
    move_to(&mut s, 0, 2).unwrap();
    assert_eq!(names(&s), ["Mask 1", "Mask 2", "Mask 2 copy"]);
    assert!(move_to(&mut s, 0, 3).is_err());
    assert!(duplicate(&mut s, 5).is_err());
}

#[test]
fn parts_move_within_their_mask() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(&mut s, "linear", None, None, None, &mut clamped).unwrap();
    add(
        &mut s,
        "radial",
        Some(0),
        Some("subtract"),
        None,
        &mut clamped,
    )
    .unwrap();
    add(
        &mut s,
        "luminance",
        Some(0),
        Some("add"),
        None,
        &mut clamped,
    )
    .unwrap();
    let order = |s: &BTreeMap<String, Value>| -> Vec<(String, String)> {
        describe(s)["masks"][0]["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["kind"].as_str().unwrap().into(),
                    p["mode"].as_str().unwrap().into(),
                )
            })
            .collect()
    };
    let kinds = |s: &BTreeMap<String, Value>| order(s).into_iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(kinds(&s), ["linear", "radial", "luminance"]);
    move_part(&mut s, 0, 2, 0).unwrap();
    assert_eq!(kinds(&s), ["luminance", "linear", "radial"]);
    assert_eq!(order(&s)[2].1, "subtract");
    // A subtracting part can't come first.
    let err = move_part(&mut s, 0, 2, 0).unwrap_err().to_string();
    assert!(err.contains("first part"), "{err}");
    assert!(move_part(&mut s, 0, 1, 3).is_err());
    assert!(move_part(&mut s, 0, 5, 0).is_err());
}

#[test]
fn mistakes_are_explained() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    let err = set(&mut s, 0, None, &obj(json!({"Exposure": 1})), &mut clamped).unwrap_err();
    assert!(err.to_string().contains("no masks yet"), "{err}");
    add(&mut s, "radial", None, None, None, &mut clamped).unwrap();
    let err = set(
        &mut s,
        0,
        Some(0),
        &obj(json!({"ZeroX": 0.2})),
        &mut clamped,
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("not a Radial Gradient setting"),
        "{err}"
    );
    // A turned radial's corners, as Lightroom keeps them: Left past Right.
    set(
        &mut s,
        0,
        Some(0),
        &obj(json!({"Left": 0.8, "Right": 0.7, "Angle": 38})),
        &mut clamped,
    )
    .unwrap();
    let both = json!({"Top": 0.5, "Bottom": 0.5, "Left": 0.5, "Right": 0.5});
    let err = set(&mut s, 0, Some(0), &obj(both), &mut clamped).unwrap_err();
    assert!(err.to_string().contains("two different corners"), "{err}");
    let err = set(&mut s, 0, None, &obj(json!({"Exposur": 1})), &mut clamped).unwrap_err();
    assert!(err.to_string().contains("LocalExposure2012"), "{err}");
    let err = add(&mut s, "depth", None, None, None, &mut clamped).unwrap_err();
    assert!(err.to_string().contains("linear"), "{err}");
}

#[test]
fn preset_masks_join_and_scale() {
    let mut s = BTreeMap::new();
    let mut clamped = Vec::new();
    add(&mut s, "linear", None, None, None, &mut clamped).unwrap();
    set(&mut s, 0, None, &obj(json!({"Exposure": 1})), &mut clamped).unwrap();
    let incoming = s[MASK_TAG].clone();
    // Same id: replaced, scaled to half.
    merge(&mut s, &incoming, 0.5);
    let d = describe(&s);
    assert_eq!(d["masks"].as_array().unwrap().len(), 1);
    assert_eq!(d["masks"][0]["sliders"]["LocalExposure2012"], 0.5);
}

#[test]
fn preset_masks_past_the_caps_are_left_out() {
    // A photo with masks at the parts budget takes no new mask from a preset.
    let mut s = BTreeMap::new();
    for m in 0..MAX_MASK_PASSES / MAX_MASK_PARTS {
        add(&mut s, "linear", None, None, None, &mut Vec::new()).unwrap();
        for _ in 1..MAX_MASK_PARTS {
            add(&mut s, "radial", Some(m), None, None, &mut Vec::new()).unwrap();
        }
    }
    let mut other = BTreeMap::new();
    add(&mut other, "linear", None, None, None, &mut Vec::new()).unwrap();
    assert_eq!(merge(&mut s, &other[MASK_TAG], 1.0), 1);
    assert_eq!(corrections(&s).len(), MAX_MASK_PASSES / MAX_MASK_PARTS);

    // More masks than an edit holds: the first ones join, the rest are counted.
    let Value::Struct(one) = corrections(&other)[0].clone() else {
        panic!("a mask")
    };
    let items = (0..MAX_CORRECTIONS + 3)
        .map(|_| {
            let mut c = one.clone();
            c.insert("CorrectionSyncID".into(), Value::Text(masks::new_sync_id()));
            Value::Struct(c)
        })
        .collect();
    let mut many = BTreeMap::new();
    assert_eq!(merge(&mut many, &Value::Seq(items), 1.0), 3);
    assert_eq!(corrections(&many).len(), MAX_CORRECTIONS);
}

#[test]
fn given_dabs_keep_their_own_sizes() {
    let mut s = BTreeMap::new();
    let dabs = [[0.5, 0.5, 0.1], [0.62, 0.5, 0.1], [0.7, 0.5, 0.02]];
    paint(
        &mut s,
        None,
        None,
        None,
        &Stroke {
            dabs: Some(&dabs),
            points: &[],
            size: 0.05,
            feather: 0.0,
            flow: 100.0,
            density: 100.0,
            erase: false,
            auto: false,
        },
        &mut Vec::new(),
    )
    .unwrap();
    let text = format!("{:?}", s);
    // Three dabs, the brush's radius the first's, one size change.
    assert_eq!(text.matches("d 0.").count(), 3, "{text}");
    assert!(text.contains("r 0.020000"), "{text}");
    assert!(!text.contains("r 0.100000"), "{text}");
}

#[test]
fn polygon_and_auto_mask_round_trip_through_the_sidecar() {
    use crate::{Command, DevelopState};
    let mut st = DevelopState::new();
    st.execute(&Command::AddMask {
        kind: "polygon".into(),
        mask: None,
        mode: None,
        values: Some(obj(
            json!({"points": [[0.1, 0.1], [0.6, 0.15], [0.4, 0.7]], "feather": 0.02}),
        )),
        adjust: None,
    })
    .unwrap();
    st.execute(&Command::PaintMask {
        mask: None,
        part: None,
        mode: None,
        points: vec![[0.2, 0.2], [0.3, 0.2]],
        size: 0.05,
        feather: 50.0,
        flow: 100.0,
        density: 100.0,
        erase: false,
        dabs: None,
        auto_mask: true,
    })
    .unwrap();
    let back = DevelopState::from_xmp_str(&st.to_xmp()).unwrap();
    assert_eq!(back.settings().get(MASK_TAG), st.settings().get(MASK_TAG));
    let d = describe(back.settings());
    let poly = &d["masks"][0]["parts"][0];
    assert_eq!(poly["kind"], "polygon");
    assert_eq!(poly["points"], json!([[0.1, 0.1], [0.6, 0.15], [0.4, 0.7]]));
    assert_eq!(poly["Feather"], json!(0.02));
    let Some(Value::Seq(list)) = back.settings().get(MASK_TAG) else {
        panic!()
    };
    let Value::Struct(c) = &list[1] else { panic!() };
    let Value::Struct(agg) = &masks::components(c)[0] else {
        panic!()
    };
    let strokes = masks::brush_strokes(&[agg]);
    assert_eq!(masks::flag(strokes[0], masks::AUTO_MASK), Some(true));
    // Too few corners are refused.
    let err = DevelopState::new()
        .execute(&Command::AddMask {
            kind: "polygon".into(),
            mask: None,
            mode: None,
            values: Some(obj(json!({"points": [[0.1, 0.1], [0.5, 0.5]]}))),
            adjust: None,
        })
        .unwrap_err();
    assert!(err.to_string().contains("at least 3"), "{err}");
}

fn stroke_of(points: &[[f64; 2]]) -> Stroke<'_> {
    Stroke {
        points,
        dabs: None,
        size: 0.05,
        feather: 50.0,
        flow: 100.0,
        density: 100.0,
        erase: false,
        auto: false,
    }
}

/// Every dab of the first brush part, as (x, y).
fn brush_dabs(s: &BTreeMap<String, Value>) -> Vec<(f64, f64)> {
    let Some(Value::Seq(masks)) = s.get(MASK_TAG) else {
        panic!("no masks")
    };
    let mut out = Vec::new();
    let mut stack: Vec<&Value> = masks.iter().collect();
    while let Some(v) = stack.pop() {
        match v {
            Value::Struct(m) => {
                if let Some(Value::Seq(d)) = m.get("Dabs") {
                    out.extend(
                        d.iter()
                            .filter_map(Value::as_str)
                            .filter_map(masks::parse_dab),
                    );
                }
                stack.extend(m.values());
            }
            Value::Seq(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    out
}

#[test]
fn a_stroke_past_the_photo_is_clipped_and_a_long_one_thinned() {
    let started = std::time::Instant::now();
    // Off the edge: painted up to it, in one go.
    let mut s = BTreeMap::new();
    let far = [[0.5, 0.5], [1e9, -1e9]];
    paint(&mut s, None, None, None, &stroke_of(&far), &mut Vec::new()).unwrap();
    let dabs = brush_dabs(&s);
    assert!(dabs.len() > 2);
    assert!(
        dabs.iter()
            .all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
    );
    // Very long: thinned to the cap, not refused.
    let mut zigzag: Vec<[f64; 2]> = Vec::new();
    for i in 0..400 {
        zigzag.push([if i % 2 == 0 { 0.0 } else { 1.0 }, f64::from(i) / 400.0]);
    }
    let mut stroke = stroke_of(&zigzag);
    stroke.size = 0.001;
    let mut s = BTreeMap::new();
    paint(&mut s, None, None, None, &stroke, &mut Vec::new()).unwrap();
    let n = brush_dabs(&s).len();
    assert!(n > 1000 && n <= MAX_DABS, "{n}");
    // A million points are thinned too.
    let many: Vec<[f64; 2]> = (0..1_000_000)
        .map(|i| [f64::from(i % 100) / 100.0, 0.5])
        .collect();
    assert!(dabs_along(&many, 0.001).unwrap().len() <= MAX_DABS);
    // Dabs given as they are stay capped, and the message says what to do.
    let too_many = vec![[0.5, 0.5, 0.01]; MAX_DABS + 1];
    let mut stroke = stroke_of(&[]);
    stroke.dabs = Some(&too_many);
    let e = paint(
        &mut BTreeMap::new(),
        None,
        None,
        None,
        &stroke,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("several paint_mask"), "{e}");
    assert!(started.elapsed().as_secs() < 10);
}

#[test]
fn polygon_points_and_colour_samples_have_caps() {
    let mut s = BTreeMap::new();
    let pts: Vec<_> = (0..=MAX_POLYGON_POINTS)
        .map(|_| json!([0.5, 0.5]))
        .collect();
    let e = add(
        &mut s,
        "polygon",
        None,
        None,
        Some(&obj(json!({ "points": pts }))),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("at most 2000"), "{e}");
    let samples: Vec<_> = (0..=MAX_COLOR_SAMPLES).map(|_| json!([0.5, 0.5])).collect();
    let e = add(
        &mut s,
        "color",
        None,
        None,
        Some(&obj(json!({ "ColorSamples": samples }))),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("at most 32"), "{e}");
}

#[test]
fn masks_and_parts_have_caps() {
    let mut s = BTreeMap::new();
    for _ in 0..MAX_CORRECTIONS {
        add(&mut s, "linear", None, None, None, &mut Vec::new()).unwrap();
    }
    assert!(add(&mut s, "linear", None, None, None, &mut Vec::new()).is_err());
    assert!(duplicate(&mut s, 0).is_err());
    let mut s = BTreeMap::new();
    add(&mut s, "linear", None, None, None, &mut Vec::new()).unwrap();
    for _ in 1..MAX_MASK_PARTS {
        add(&mut s, "radial", Some(0), None, None, &mut Vec::new()).unwrap();
    }
    assert!(add(&mut s, "radial", Some(0), None, None, &mut Vec::new()).is_err());
}

#[test]
fn all_the_masks_parts_have_one_budget() {
    // Masks full of parts reach the budget long before either cap alone.
    let mut s = BTreeMap::new();
    for m in 0..MAX_MASK_PASSES / MAX_MASK_PARTS {
        add(&mut s, "linear", None, None, None, &mut Vec::new()).unwrap();
        for _ in 1..MAX_MASK_PARTS {
            add(&mut s, "radial", Some(m), None, None, &mut Vec::new()).unwrap();
        }
    }
    let e = add(&mut s, "linear", None, None, None, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("parts in all"), "{e}");
    assert!(add(&mut s, "radial", Some(0), None, None, &mut Vec::new()).is_err());
    assert!(duplicate(&mut s, 0).is_err());
}

#[test]
fn set_param_cannot_write_the_mask_or_spot_lists() {
    use crate::{Command, DevelopState};
    let mut st = DevelopState::new();
    for name in ["MaskGroupBasedCorrections", "RetouchAreas"] {
        let e = st
            .execute(&Command::SetParam {
                name: name.into(),
                value: json!([]),
            })
            .unwrap_err();
        assert!(e.to_string().contains("their own commands"), "{e}");
    }
}

#[test]
fn a_brush_past_the_paint_budget_is_refused() {
    // 5,000 full-frame dabs fill the budget; one more stroke is refused and
    // changes nothing, rather than making the whole mask vanish from a render.
    let dabs = vec![[0.5, 0.5, 0.5]; MAX_BRUSH_AREA as usize];
    let mut stroke = stroke_of(&[]);
    stroke.dabs = Some(&dabs);
    let mut s = BTreeMap::new();
    paint(&mut s, None, None, None, &stroke, &mut Vec::new()).unwrap();
    let before = s.clone();
    let more = stroke_of(&[[0.5, 0.5]]);
    let e = paint(&mut s, Some(0), Some(0), None, &more, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("as many strokes"), "{e}");
    // Nor by a copy of the mask.
    let e = duplicate(&mut s, 0).unwrap_err();
    assert!(e.to_string().contains("as many strokes"), "{e}");
    assert_eq!(s, before);
    // Switched off, a render leaves it out: there is room again.
    let off = json!({"active": false});
    let off = off.as_object().unwrap();
    super::set(&mut s, 0, None, off, &mut Vec::new()).unwrap();
    paint(&mut s, None, None, None, &more, &mut Vec::new()).unwrap();
}

#[test]
fn switching_a_mask_on_past_the_paint_budget_is_refused() {
    let dabs = vec![[0.5, 0.5, 0.5]; MAX_BRUSH_AREA as usize];
    let mut full = stroke_of(&[]);
    full.dabs = Some(&dabs);
    let (off, on) = (obj(json!({"active": false})), obj(json!({"active": true})));
    let mut s = BTreeMap::new();
    paint(&mut s, None, None, None, &full, &mut Vec::new()).unwrap();
    super::set(&mut s, 0, None, &off, &mut Vec::new()).unwrap();
    let more = stroke_of(&[[0.5, 0.5]]);
    paint(&mut s, None, None, None, &more, &mut Vec::new()).unwrap();
    let before = s.clone();
    let e = super::set(&mut s, 0, None, &on, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("as many strokes"), "{e}");
    assert_eq!(s, before);
}

#[test]
fn polygons_past_the_corner_budget_are_refused() {
    let corners = |n: usize| {
        let points: Vec<[f64; 2]> = (0..n)
            .map(|i| [(i % 2) as f64, i as f64 / n as f64])
            .collect();
        obj(json!({ "points": points }))
    };
    let full = corners(MAX_POLYGON_POINTS);
    let mut s = BTreeMap::new();
    for _ in 0..2 {
        add(&mut s, "polygon", None, None, Some(&full), &mut Vec::new()).unwrap();
    }
    let refused = |e: Error| assert!(e.to_string().contains("corners together"), "{e}");
    let three = corners(3);
    refused(
        add(
            &mut s.clone(),
            "polygon",
            None,
            None,
            Some(&three),
            &mut Vec::new(),
        )
        .unwrap_err(),
    );
    refused(duplicate(&mut s.clone(), 0).unwrap_err());
    // Its own old corners are not counted twice.
    super::set(&mut s, 0, Some(0), &full, &mut Vec::new()).unwrap();
    // Switched off, a render leaves it out: there is room, until it is on again.
    let (off, on) = (obj(json!({"active": false})), obj(json!({"active": true})));
    super::set(&mut s, 0, None, &off, &mut Vec::new()).unwrap();
    add(&mut s, "polygon", None, None, Some(&three), &mut Vec::new()).unwrap();
    refused(super::set(&mut s.clone(), 0, None, &on, &mut Vec::new()).unwrap_err());
    // A changed corner list that would pass the budget is refused too.
    let mut s = BTreeMap::new();
    for values in [
        &three,
        &full,
        &corners(MAX_POLYGON_CORNERS - MAX_POLYGON_POINTS - 3),
    ] {
        add(&mut s, "polygon", None, None, Some(values), &mut Vec::new()).unwrap();
    }
    refused(super::set(&mut s, 0, Some(0), &corners(4), &mut Vec::new()).unwrap_err());
}

#[test]
fn set_param_refuses_the_old_mask_and_spot_lists() {
    use crate::{Command, DevelopState};
    let mut st = DevelopState::new();
    let old = masks::LEGACY_TAGS.iter().map(|(tag, _)| *tag);
    for name in old.chain([amb_presets::retouch::LEGACY_TAG]) {
        let e = st
            .execute(&Command::SetParam {
                name: name.into(),
                value: json!([]),
            })
            .unwrap_err();
        assert!(e.to_string().contains("their own commands"), "{name}: {e}");
        // A reset still works.
        st.execute(&Command::ResetParam { name: name.into() })
            .unwrap();
    }
}
