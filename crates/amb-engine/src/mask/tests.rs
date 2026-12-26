// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for masks.

use super::*;

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

fn st(pairs: &[(&str, Value)]) -> Value {
    Value::Struct(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    )
}

fn settings(corrections: Vec<Value>) -> BTreeMap<String, Value> {
    [(MASK_TAG.to_string(), Value::Seq(corrections))]
        .into_iter()
        .collect()
}

fn reference(w: usize, h: usize) -> Reference<'static> {
    Reference {
        luminance: None,
        lab: None,
        srgb: None,
        width: w,
        height: h,
        strengths: MaskStrengths::default(),
        tile: Tile::whole(w, h),
    }
}

fn alpha_of(s: &BTreeMap<String, Value>, w: usize, h: usize) -> Vec<f32> {
    let (m, _) = Masks::from_settings(s);
    draw_correction(
        &m.corrections[0],
        &Frame::new((w, h), None),
        &reference(w, h),
        &mut Targets::default(),
    )
}

fn linear(zy: &str, fy: &str) -> Value {
    st(&[
        ("What", text("Mask/Gradient")),
        ("MaskBlendMode", text("0")),
        ("MaskValue", text("1")),
        ("ZeroX", text("0.5")),
        ("ZeroY", text(zy)),
        ("FullX", text("0.5")),
        ("FullY", text(fy)),
    ])
}

fn correction(parts: Vec<Value>) -> Value {
    st(&[
        ("What", text("Correction")),
        ("CorrectionAmount", text("1")),
        ("LocalExposure2012", text("0.25")),
        ("CorrectionMasks", Value::Seq(parts)),
    ])
}

#[test]
fn local_defringe_adds_to_and_holds_back_the_global_one() {
    let (w, h) = (80, 40);
    let ok = OkLab::new();
    let hue = 310f32.to_radians();
    let purple = ok.to_working([0.5, 0.1 * hue.cos(), 0.1 * hue.sin()]);
    // A dark/bright edge with a 2 px purple fringe, in every row.
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let v = match x {
                0..20 => [0.02; 3],
                20..22 => purple,
                _ => [0.9; 3],
            };
            img.set(x, y, v);
        }
    }
    let chroma = |img: &Image, y: usize| {
        let l = ok.from_working(img.get(21, y));
        l[1].hypot(l[2])
    };
    // The mask covers the top quarter fully, nothing below the middle.
    let drawn = |defringe: &str| {
        let mut c = correction(vec![linear("0.5", "0.25")]);
        if let Value::Struct(m) = &mut c {
            m.remove("LocalExposure2012");
            m.insert("LocalDefringe".into(), text(defringe));
        }
        let (m, _) = Masks::from_settings(&settings(vec![c]));
        draw(&m, &img, (w, h), None, |y| y, &MaskStrengths::default())
    };
    let cal = Calibration::default();
    // +100 with no global Defringe: removed under the mask only.
    let mut a = img.clone();
    drawn("1").apply_defringe(&mut a, &Defringe::default(), &cal);
    assert!(chroma(&a, 2) < 0.03, "top {}", chroma(&a, 2));
    assert!(chroma(&a, 35) > 0.09, "bottom {}", chroma(&a, 35));
    // −100 holds back a global Defringe under the mask.
    let global = Defringe {
        purple_amount: 10.0,
        ..Default::default()
    };
    let mut b = img.clone();
    drawn("-1").apply_defringe(&mut b, &global, &cal);
    assert!(chroma(&b, 2) > 0.09, "top {}", chroma(&b, 2));
    assert!(chroma(&b, 35) < 0.03, "bottom {}", chroma(&b, 35));
}

#[test]
fn linear_gradient_runs_from_zero_to_full() {
    // Full at the top, nothing below the middle.
    let a = alpha_of(
        &settings(vec![correction(vec![linear("0.5", "0.1")])]),
        10,
        100,
    );
    assert!(a[5 * 10 + 5] > 0.99, "top {}", a[55]);
    assert!(a[60 * 10 + 5] < 1e-6);
    let mid = a[30 * 10 + 5];
    assert!(mid > 0.3 && mid < 0.7, "mid {mid}");
}

#[test]
fn radial_inside_and_inverted() {
    let radial = |inverted: &str, flipped: &str| {
        st(&[
            ("What", text("Mask/CircularGradient")),
            ("MaskBlendMode", text("0")),
            ("MaskValue", text("1")),
            ("MaskInverted", text(inverted)),
            ("Flipped", text(flipped)),
            ("Top", text("0.25")),
            ("Left", text("0.25")),
            ("Bottom", text("0.75")),
            ("Right", text("0.75")),
            ("Feather", text("0")),
        ])
    };
    let a = alpha_of(
        &settings(vec![correction(vec![radial("false", "true")])]),
        40,
        40,
    );
    assert_eq!(a[20 * 40 + 20], 1.0);
    assert_eq!(a[2 * 40 + 2], 0.0);
    let a = alpha_of(
        &settings(vec![correction(vec![radial("true", "false")])]),
        40,
        40,
    );
    assert_eq!(a[20 * 40 + 20], 0.0);
    assert_eq!(a[2 * 40 + 2], 1.0);
}

#[test]
fn a_turned_radial_reads_as_lightroom_saved_it() {
    // Lightroom Classic 16 saved this radial (trial, 2026-12-03): drawn tall,
    // 219 x 516 px on a 6000 x 4000 photo, then turned 38 degrees clockwise.
    // Its box is the corners after the turn, so Left is past Right.
    let radial = st(&[
        ("What", text("Mask/CircularGradient")),
        ("MaskBlendMode", text("0")),
        ("MaskValue", text("1")),
        ("MaskInverted", text("false")),
        ("Flipped", text("true")),
        ("Top", text("0.091862")),
        ("Left", text("0.798003")),
        ("Bottom", text("0.362556")),
        ("Right", text("0.74966")),
        ("Angle", text("37.9671")),
        ("Feather", text("0")),
    ]);
    let (w, h) = (600, 400);
    let a = alpha_of(&settings(vec![correction(vec![radial])]), w, h);
    // At a tenth of the size: centre (463.8, 90.4), half-axes 21.9 and 51.6 px.
    let (cx, cy) = (0.7738 * 600.0 - 0.5, 0.2272 * 400.0 - 0.5);
    let t = 37.9671_f64.to_radians();
    let at = |dist: f64, (ux, uy): (f64, f64)| {
        let (x, y) = (cx + dist * ux, cy + dist * uy);
        a[y.round() as usize * w + x.round() as usize]
    };
    let long = (-t.sin(), t.cos());
    let short = (t.cos(), t.sin());
    let turned_the_other_way = (t.sin(), t.cos());
    assert_eq!(at(0.0, long), 1.0);
    assert_eq!(at(0.9 * 51.56, long), 1.0, "inside along the long axis");
    assert_eq!(at(1.5 * 21.85, short), 0.0, "outside across it");
    assert_eq!(at(0.9 * 51.56, turned_the_other_way), 0.0);
}

#[test]
fn subtract_and_intersect() {
    // A: the top half (hard-ish), B: the left half.
    let left = st(&[
        ("What", text("Mask/Gradient")),
        ("ZeroX", text("0.55")),
        ("ZeroY", text("0.5")),
        ("FullX", text("0.45")),
        ("FullY", text("0.5")),
    ]);
    let with = |mode: &str, value: &str, inverted: &str| {
        let mut b = left.clone();
        if let Value::Struct(m) = &mut b {
            m.insert("MaskBlendMode".into(), text(mode));
            m.insert("MaskValue".into(), text(value));
            m.insert("MaskInverted".into(), text(inverted));
        }
        settings(vec![correction(vec![linear("0.55", "0.45"), b])])
    };
    let (w, h) = (40, 40);
    let at = |a: &[f32], x: usize, y: usize| a[y * w + x];
    let sub = alpha_of(&with("1", "0", "false"), w, h);
    assert!(at(&sub, 35, 5) > 0.99, "top right kept");
    assert!(at(&sub, 5, 5) < 0.01, "top left removed");
    let inter = alpha_of(&with("1", "0", "true"), w, h);
    assert!(at(&inter, 5, 5) > 0.99, "top left kept");
    assert!(at(&inter, 35, 5) < 0.01, "top right removed");
    assert!(at(&inter, 5, 35) < 0.01, "bottom never in");
}

#[test]
fn brush_paints_and_erases() {
    let stroke = |value: &str, dabs: &[&str]| {
        st(&[
            ("What", text("Mask/Paint")),
            ("MaskSyncID", text("S")),
            ("MaskValue", text(value)),
            ("Radius", text("0.1")),
            ("Flow", text("1")),
            ("CenterWeight", text("0.5")),
            ("Dabs", Value::Seq(dabs.iter().map(|d| text(d)).collect())),
        ])
    };
    let s = settings(vec![correction(vec![
        stroke("1", &["d 0.25 0.5", "d 0.5 0.5", "d 0.75 0.5"]),
        stroke("0", &["d 0.75 0.5"]),
    ])]);
    let (w, h) = (100, 100);
    let a = alpha_of(&s, w, h);
    assert!(a[50 * w + 50] > 0.99, "painted");
    assert!(a[50 * w + 75] < 0.01, "erased");
    assert!(a[10 * w + 50] < 1e-6, "untouched");
}

#[test]
fn aggregate_brush_with_a_density_and_the_acr_note() {
    let stroke = |value: &str| {
        st(&[
            ("What", text("Mask/Paint")),
            ("MaskValue", text(value)),
            ("Radius", text("0.1")),
            ("Flow", text("1")),
            ("CenterWeight", text("1")),
            ("Dabs", Value::Seq(vec![text("d 0.5 0.5")])),
        ])
    };
    let agg = st(&[
        ("What", text("Mask/Aggregate")),
        ("MaskBlendMode", text("0")),
        ("MaskValue", text("1")),
        ("Masks", Value::Seq(vec![stroke("0.5")])),
    ]);
    let (w, h) = (100, 100);
    let a = alpha_of(&settings(vec![correction(vec![agg])]), w, h);
    assert!((a[50 * w + 50] - 0.5).abs() < 0.01, "{}", a[50 * w + 50]);
    assert_eq!(a[10 * w + 10], 0.0);
    // Strokes kept in the .acr file can't be drawn yet, and say so.
    let table = st(&[
        ("What", text("Mask/Aggregate")),
        ("MaskBrushTable", text("0123456789abcdef0123456789abcdef")),
    ]);
    let (_, notes) = Masks::from_settings(&settings(vec![correction(vec![table])]));
    assert!(notes[0].contains(".acr"), "{notes:?}");
}

#[test]
fn crop_moves_the_mask_with_the_photo() {
    // The right half of a 100×10 frame, as a crop: the gradient is
    // defined on the whole frame, so the crop sees only its full half.
    let crop = crate::crop::Crop {
        enabled: true,
        left: 0.5,
        right: 1.0,
        ..Default::default()
    };
    let g = crop.geometry(100, 10).unwrap();
    let s = settings(vec![correction(vec![st(&[
        ("What", text("Mask/Gradient")),
        ("ZeroX", text("0.4")),
        ("ZeroY", text("0.5")),
        ("FullX", text("0.5")),
        ("FullY", text("0.5")),
    ])])]);
    let (m, _) = Masks::from_settings(&s);
    let r = reference(g.width, g.height);
    let a = draw_correction(
        &m.corrections[0],
        &Frame::new((100, 10), Some(&g)),
        &r,
        &mut Targets::default(),
    );
    assert!(a.iter().all(|&v| v > 0.99));
}

#[test]
fn luminance_range_selects_bright_pixels() {
    let range = st(&[
        ("What", text("Mask/RangeMask")),
        (
            "CorrectionRangeMask",
            st(&[
                ("Version", text("3")),
                ("Type", text("2")),
                ("LumRange", text("0.5 0.6 1 1")),
            ]),
        ),
    ]);
    let (m, notes) = Masks::from_settings(&settings(vec![correction(vec![range])]));
    assert!(notes.is_empty(), "{notes:?}");
    let lum: Vec<f32> = (0..10).map(|i| i as f32 / 9.0).collect();
    let r = Reference {
        luminance: Some(&lum),
        lab: None,
        srgb: None,
        width: 10,
        height: 1,
        strengths: MaskStrengths::default(),
        tile: Tile::whole(10, 1),
    };
    let a = draw_correction(
        &m.corrections[0],
        &Frame::new((10, 1), None),
        &r,
        &mut Targets::default(),
    );
    assert_eq!(a[0], 0.0);
    assert_eq!(a[9], 1.0);
    assert!(a[4] < 1e-6 && a[6] > 0.99, "{a:?}");
}

/// The registered finder is one per process, and tests run side by side:
/// a test that needs it set, or unset, holds this for its whole run.
static FINDER_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Holds [`FINDER_TEST`]; on drop (even in a failed test) the finder is removed.
struct FinderTest {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl FinderTest {
    fn hold() -> Self {
        FinderTest {
            _lock: FINDER_TEST.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }
}

impl Drop for FinderTest {
    fn drop(&mut self) {
        crate::subject::clear_finder();
    }
}

#[test]
fn ai_masks_select_nothing_and_are_reported() {
    let _no_finder = FinderTest::hold();
    let ai = st(&[("What", text("Mask/Image")), ("MaskSubType", text("1"))]);
    let s = settings(vec![correction(vec![ai])]);
    let (m, notes) = Masks::from_settings(&s);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("Select Subject"));
    let a = draw_correction(
        &m.corrections[0],
        &Frame::new((4, 4), None),
        &reference(4, 4),
        &mut Targets::default(),
    );
    assert!(a.iter().all(|&v| v == 0.0));
}

#[test]
fn select_sky_finds_the_sky_joined_to_the_top() {
    // A blue sky over dark, textured trees, with a blue lake below them.
    let (w, h) = (120, 90);
    let ok = OkLab::new();
    let sky = ok.from_working([0.45, 0.6, 0.9]);
    let lab: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            // The sky, and the lake.
            if y < 40 || ((65..80).contains(&y) && (30..90).contains(&x)) {
                sky
            } else {
                // Trees: dark green with a checker texture.
                let t = if (x / 2 + y / 2) % 2 == 0 { 0.05 } else { 0.12 };
                ok.from_working([t * 0.6, t, t * 0.5])
            }
        })
        .collect();
    let map = sky_map(&lab, w, h);
    let at = |x: usize, y: usize| map.at((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
    assert!(at(60, 10) > 0.99 && at(5, 30) > 0.99);
    assert!(at(60, 55) < 0.01, "trees");
    assert!(at(60, 72) < 0.01, "the lake isn't joined to the top");
    // Drawn through the mask: the sky's own pixels, nothing else.
    let ai = st(&[("What", text("Mask/Image")), ("MaskSubType", text("2"))]);
    let (m, notes) = Masks::from_settings(&settings(vec![correction(vec![ai])]));
    assert!(notes.is_empty(), "{notes:?}");
    let r = Reference {
        luminance: None,
        lab: Some(&lab),
        srgb: None,
        width: w,
        height: h,
        strengths: MaskStrengths::default(),
        tile: Tile::whole(w, h),
    };
    let mut targets = Targets::default();
    let a = draw_correction(
        &m.corrections[0],
        &Frame::new((w, h), None),
        &r,
        &mut targets,
    );
    assert!(a[10 * w + 60] > 0.9 && a[55 * w + 60] < 0.01 && a[72 * w + 60] < 0.01);
    assert_eq!(targets.sky_measured.len(), 1);
}

#[test]
fn model_masks_ask_for_their_kind_and_background_is_the_subject_inverted() {
    use crate::subject::{Map, MapKind};
    let _finder = FinderTest::hold();
    // A stand-in model: the subject is the left half, the people the top.
    crate::subject::set_finder(std::sync::Arc::new(
        |kind: MapKind, _: &[f32], _: usize, _: usize| {
            let n = 32;
            let data = (0..n * n)
                .map(|i| {
                    let (x, y) = (i % n, i / n);
                    let inside = match kind {
                        MapKind::Subject => x < n / 2,
                        MapKind::People => y < n / 2,
                    };
                    if inside { 1.0 } else { 0.0 }
                })
                .collect();
            Ok(Map {
                width: n,
                height: n,
                data,
            })
        },
    ));
    let (w, h) = (64, 64);
    let srgb = vec![0.5f32; w * h * 3];
    let draw_one = |part: Value| {
        let (m, notes) = Masks::from_settings(&settings(vec![correction(vec![part])]));
        assert!(notes.is_empty(), "{notes:?}");
        let r = Reference {
            luminance: None,
            lab: None,
            srgb: Some(&srgb),
            width: w,
            height: h,
            strengths: MaskStrengths::default(),
            tile: Tile::whole(w, h),
        };
        draw_correction(
            &m.corrections[0],
            &Frame::new((w, h), None),
            &r,
            &mut Targets::default(),
        )
    };
    let subject = st(&[("What", text("Mask/Image")), ("MaskSubType", text("1"))]);
    let background = st(&[
        ("What", text("Mask/Image")),
        ("MaskSubType", text("1")),
        ("MaskInverted", Value::Bool(true)),
    ]);
    let people = st(&[("What", text("Mask/Image")), ("MaskSubType", text("3"))]);
    let (s, b, p) = (draw_one(subject), draw_one(background), draw_one(people));
    let at = |a: &[f32], x: usize, y: usize| a[y * w + x];
    assert!(at(&s, 8, 40) > 0.9 && at(&s, 56, 40) < 0.1);
    assert!(at(&b, 8, 40) < 0.1 && at(&b, 56, 40) > 0.9);
    assert!(at(&p, 40, 8) > 0.9 && at(&p, 40, 56) < 0.1);
}

#[test]
fn local_exposure_is_stored_in_quarter_stops() {
    let (m, _) = Masks::from_settings(&settings(vec![correction(vec![linear("1", "0")])]));
    assert_eq!(m.corrections[0].adjust.exposure, 1.0);
}

#[test]
fn exposure_brightens_only_under_the_mask() {
    let s = settings(vec![correction(vec![linear("0.55", "0.45")])]);
    let (m, _) = Masks::from_settings(&s);
    let mut img = Image::from_fn(4, 20, |_, _| [0.2, 0.2, 0.2]);
    let drawn = draw(&m, &img, (4, 20), None, |v| v, &MaskStrengths::default());
    drawn.apply_light(&mut img, &MaskStrengths::default());
    assert!((img.get(1, 1)[0] - 0.4).abs() < 1e-4, "{:?}", img.get(1, 1));
    assert!((img.get(1, 18)[0] - 0.2).abs() < 1e-6);
}

#[test]
fn local_temp_and_tint_move_grey_as_lightrooms() {
    // Lightroom Classic 16 at +50 on a flat grey (trial session `9-masks`):
    // Temp R ×1.18, G ×1.11, B ×0.76; Tint R ×1.00, G ×0.92, B ×1.09.
    let gains = |tag: &str| {
        let mut c = correction(vec![linear("0.55", "0.45")]);
        if let Value::Struct(m) = &mut c {
            m.insert("LocalExposure2012".into(), text("0"));
            m.insert(tag.into(), text("0.5"));
        }
        let (m, _) = Masks::from_settings(&settings(vec![c]));
        let mut img = Image::from_fn(4, 20, |_, _| [0.2, 0.2, 0.2]);
        let k = MaskStrengths::default();
        draw(&m, &img, (4, 20), None, |v| v, &k).apply_light(&mut img, &k);
        img.get(1, 1).map(|v| v / 0.2)
    };
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    let temp = gains("LocalTemperature");
    let tint = gains("LocalTint");
    assert!(close(temp, [1.18, 1.114, 0.759]), "Temp: {temp:?}");
    assert!(close(tint, [1.003, 0.917, 1.087]), "Tint: {tint:?}");
}

#[test]
fn local_tone_sliders_move_as_far_as_lightrooms() {
    // Fitted on the synthetic targets: local Blacks and Highlights move
    // further than the global ones, local Shadows less.
    let k = MaskStrengths::default();
    let a = LocalAdjustments {
        blacks: 50.0,
        whites: 50.0,
        highlights: 50.0,
        shadows: 50.0,
        ..Default::default()
    };
    let t = a.tone(&k);
    assert_eq!(
        (t.blacks, t.whites, t.highlights, t.shadows),
        (100.0, 60.0, 150.0, 30.0)
    );
}

#[test]
fn a_masks_curve_applies_only_under_it() {
    // A curve that darkens the midtones, and no sliders.
    let mut c = correction(vec![linear("0.55", "0.45")]);
    if let Value::Struct(m) = &mut c {
        m.remove("LocalExposure2012");
        m.insert(
            "MainCurve".into(),
            Value::Seq(["0, 0", "128, 64", "255, 255"].map(text).to_vec()),
        );
    }
    let (m, notes) = Masks::from_settings(&settings(vec![c]));
    assert!(notes.is_empty(), "{notes:?}");
    assert!(m.corrections[0].adjust.is_neutral() && m.corrections[0].curves.is_some());
    let mut img = Image::from_fn(4, 20, |_, _| [0.2, 0.2, 0.2]);
    let drawn = draw(&m, &img, (4, 20), None, |v| v, &MaskStrengths::default());
    drawn.apply_curves(&mut img);
    // The curve acts on sRGB-encoded values: encode 0.2, the curve (about half
    // below 128; it is a smooth spline, so a little off), decode. Applied to
    // the linear value it reads 0.058: outside the bound.
    let want = crate::math::srgb_decode(crate::math::srgb_encode(0.2) * 0.5);
    let got = img.get(1, 1)[0];
    assert!((got - want).abs() < 0.005, "{got} vs {want}");
    assert!((img.get(1, 18)[0] - 0.2).abs() < 1e-6);
    // An identity curve is no curve.
    let mut id = correction(vec![linear("1", "0")]);
    if let Value::Struct(m) = &mut id {
        m.insert(
            "MainCurve".into(),
            Value::Seq(["0, 0", "255, 255"].map(text).to_vec()),
        );
    }
    assert!(
        Masks::from_settings(&settings(vec![id])).0.corrections[0]
            .curves
            .is_none()
    );
}

#[test]
fn local_highlights_and_shadows_change_only_under_the_mask() {
    // Lightroom moves a bright area with a mask's Highlights and a dark one
    // with its Shadows (the trial's session 13); both used to render nothing.
    for (tag, value, grey) in [
        ("LocalHighlights2012", "-1", 0.4f32),
        ("LocalShadows2012", "1", 0.03),
    ] {
        let mut c = correction(vec![linear("0.55", "0.45")]);
        if let Value::Struct(m) = &mut c {
            m.remove("LocalExposure2012");
            m.insert(tag.into(), text(value));
        }
        let (m, _) = Masks::from_settings(&settings(vec![c]));
        let (w, h) = (32, 64);
        let mut img = Image::from_fn(w, h, |_, _| [grey; 3]);
        let drawn = draw(&m, &img, (w, h), None, |v| v, &MaskStrengths::default());
        drawn.apply_tone(&mut img, &Calibration::default(), 1025);
        let top = img.get(16, 4)[0];
        let moved = if value == "1" {
            top > grey * 1.1
        } else {
            top < grey * 0.9
        };
        assert!(moved, "{tag} {value}: {grey} became {top}");
        assert!((img.get(16, 60)[0] - grey).abs() < 1e-6, "{tag} outside");
    }
}

#[test]
fn inactive_corrections_and_disabled_panels_are_skipped() {
    let mut c = correction(vec![linear("1", "0")]);
    if let Value::Struct(m) = &mut c {
        m.insert("CorrectionActive".into(), text("false"));
    }
    assert!(Masks::from_settings(&settings(vec![c])).0.is_empty());
    let mut s = settings(vec![correction(vec![linear("1", "0")])]);
    s.insert(MASK_ENABLE_TAG.into(), Value::Bool(false));
    assert!(Masks::from_settings(&s).0.is_empty());
}

fn polygon(points: &str, feather: &str) -> Value {
    st(&[
        ("What", text("Mask/Polygon")),
        ("MaskBlendMode", text("0")),
        ("MaskValue", text("1")),
        (masks::POLYGON_POINTS, text(points)),
        (masks::POLYGON_FEATHER, text(feather)),
    ])
}

#[test]
fn polygon_is_full_inside_none_outside_and_soft_at_its_edge() {
    let (w, h) = (100, 100);
    let s = settings(vec![correction(vec![polygon(
        "0.2 0.2 0.8 0.2 0.8 0.8 0.2 0.8",
        "0.1",
    )])]);
    let a = alpha_of(&s, w, h);
    assert!(a[50 * w + 50] > 0.999, "inside");
    assert!(a[5 * w + 5] < 1e-6, "outside");
    // The soft edge (10 px) is centred on the outline at x = 19.5 px.
    let edge = a[50 * w + 20];
    assert!(edge > 0.4 && edge < 0.7, "edge {edge}");
    assert!(a[50 * w + 26] > 0.99 && a[50 * w + 13] < 0.01);
    // A hard square covers its area: 60 × 60 px.
    let s = settings(vec![correction(vec![polygon(
        "0.2 0.2 0.8 0.2 0.8 0.8 0.2 0.8",
        "0",
    )])]);
    let area: f32 = alpha_of(&s, w, h).iter().sum();
    assert!((area - 3600.0).abs() < 130.0, "area {area}");
}

#[test]
fn polygon_crossing_itself_fills_even_odd_and_needs_three_points() {
    // A pentagram: its centre is crossed twice, so it is left out.
    let (w, h) = (200, 200);
    let star: Vec<String> = (0..5)
        .map(|i| {
            let t = (i as f64 * 144.0 - 90.0).to_radians();
            format!("{} {}", 0.5 + 0.45 * t.cos(), 0.5 + 0.45 * t.sin())
        })
        .collect();
    let s = settings(vec![correction(vec![polygon(&star.join(" "), "0")])]);
    let a = alpha_of(&s, w, h);
    assert!(a[100 * w + 100] < 1e-6, "the centre is outside");
    // A point of the star is inside (straight up from the centre).
    assert!(a[20 * w + 100] > 0.999, "a point is inside");
    let s = settings(vec![correction(vec![polygon("0.1 0.1 0.9 0.9", "0")])]);
    let (m, notes) = Masks::from_settings(&s);
    assert!(
        notes.iter().any(|n| n.contains("at least 3 points")),
        "{notes:?}"
    );
    assert_eq!(m.corrections[0].parts[0].shape, Shape::Unsupported);
}

#[test]
fn auto_mask_keeps_a_stroke_to_the_colour_it_starts_on() {
    let (w, h) = (100, 50);
    // Dark on the left, a bright red on the right.
    let lab: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            if i % w < 50 {
                [0.3, 0.0, 0.0]
            } else {
                [0.7, 0.15, 0.05]
            }
        })
        .collect();
    let stroke = |auto: &str| {
        st(&[
            ("What", text("Mask/Paint")),
            ("MaskValue", text("1")),
            ("Radius", text("0.2")),
            ("Flow", text("1")),
            ("CenterWeight", text("1")),
            (masks::AUTO_MASK, text(auto)),
            ("Dabs", Value::Seq(vec![text("d 0.42 0.5")])),
        ])
    };
    let draw = |auto: &str| {
        let s = settings(vec![correction(vec![stroke(auto)])]);
        let (m, _) = Masks::from_settings(&s);
        let r = Reference {
            lab: Some(&lab),
            ..reference(w, h)
        };
        draw_correction(
            &m.corrections[0],
            &Frame::new((w, h), None),
            &r,
            &mut Targets::default(),
        )
    };
    let auto = draw("true");
    assert!(auto[25 * w + 45] > 0.99, "the left colour is painted");
    assert!(auto[25 * w + 55] < 0.01, "the right stays clear");
    let plain = draw("false");
    assert!(plain[25 * w + 45] > 0.99 && plain[25 * w + 55] > 0.99);
}

#[test]
fn local_glow_brightens_around_a_highlight_inside_the_mask_only() {
    // A dark frame with a lamp at the top; the mask covers the top half.
    // The glow spreads the lamp's light into its surroundings inside the
    // mask, and leaves the bottom, far beyond the glow's reach, as it was.
    let (w, h) = (64, 200);
    let mut img = Image::from_fn(w, h, |_, _| [0.05; 3]);
    for y in 18..22 {
        for x in 30..34 {
            img.rgb[(y * w + x) * 3..][..3].copy_from_slice(&[8.0; 3]);
        }
    }
    let mut c = correction(vec![linear("0.55", "0.45")]);
    if let Value::Struct(m) = &mut c {
        m.remove("LocalExposure2012");
        m.insert("amb:LocalGlow".into(), text("1"));
    }
    let (m, _) = Masks::from_settings(&settings(vec![c]));
    assert_eq!(m.corrections[0].adjust.glow, 100.0);
    let global = crate::glow::Glow {
        size: 0.0,
        ..Default::default()
    };
    let before = img.clone();
    let drawn = draw(&m, &img, (w, h), None, |v| v, &MaskStrengths::default());
    drawn.apply_glow(&mut img, &global);
    assert!(img.get(29, 20)[0] > before.get(29, 20)[0] + 1e-3);
    assert_eq!(img.get(10, 190), before.get(10, 190));
    assert!(reach(&m, &Calibration::default(), &global, 1.0) < 190 - 22);
}

#[test]
fn a_crafted_sidecar_is_cut_to_the_caps() {
    let list: Vec<Value> = (0..300)
        .map(|_| correction(vec![linear("0.55", "0.45")]))
        .collect();
    let (m, _) = Masks::from_settings(&settings(list));
    assert_eq!(m.corrections.len(), MAX_CORRECTIONS);

    let parts: Vec<Value> = (0..100).map(|_| linear("0.55", "0.45")).collect();
    let (m, _) = Masks::from_settings(&settings(vec![correction(parts)]));
    assert_eq!(m.corrections[0].parts.len(), MAX_MASK_PARTS);
}

#[test]
fn a_crafted_polygon_and_colour_mask_are_cut_to_their_caps() {
    use amb_presets::limits::{MAX_COLOR_SAMPLES, MAX_POLYGON_POINTS};
    let points: String = (0..MAX_POLYGON_POINTS + 1000)
        .map(|i| format!("0.{} 0.{} ", i % 9 + 1, (i * 7) % 9 + 1))
        .collect();
    let (m, _) = Masks::from_settings(&settings(vec![correction(vec![polygon(&points, "0")])]));
    match &m.corrections[0].parts[0].shape {
        Shape::Polygon { points, .. } => assert_eq!(points.len(), MAX_POLYGON_POINTS),
        other => panic!("not a polygon: {other:?}"),
    }

    let samples: Vec<Value> = (0..100).map(|_| text("0.5 0.5")).collect();
    let range = st(&[
        ("What", text("Mask/RangeMask")),
        (
            "CorrectionRangeMask",
            st(&[
                ("Type", text("1")),
                (masks::COLOR_SAMPLES, Value::Seq(samples)),
            ]),
        ),
    ]);
    let (m, _) = Masks::from_settings(&settings(vec![correction(vec![range])]));
    match &m.corrections[0].parts[0].shape {
        Shape::Color { samples, .. } => assert_eq!(samples.len(), MAX_COLOR_SAMPLES),
        other => panic!("not a colour mask: {other:?}"),
    }
}

#[test]
fn a_sidecar_past_both_mask_caps_is_cut_to_the_pass_budget() {
    // Past the mask cap and the part cap at once: the parts over all masks
    // (each a full-frame pass) stop at the budget, and a note says so.
    let list: Vec<Value> = (0..MAX_CORRECTIONS + 10)
        .map(|_| {
            correction(
                (0..MAX_MASK_PARTS + 10)
                    .map(|_| linear("0.55", "0.45"))
                    .collect(),
            )
        })
        .collect();
    let (m, notes) = Masks::from_settings(&settings(list));
    let passes: usize = m.corrections.iter().map(|c| c.parts.len()).sum();
    assert_eq!(passes, MAX_MASK_PASSES);
    assert!(m.corrections.len() <= MAX_CORRECTIONS);
    assert!(notes.iter().any(|n| n.contains("left out")), "{notes:?}");
}

#[test]
fn a_mask_past_the_pass_budget_is_left_out_whole() {
    let mask = |n: usize| correction((0..n).map(|_| linear("0.55", "0.45")).collect());
    // 4 × 60 parts fit; the fifth mask's 60 don't (it is not cut to 16), and
    // the last mask's 10 still do. The kept ones are the first ones.
    let (m, notes) = Masks::from_settings(&settings(vec![
        mask(60),
        mask(60),
        mask(60),
        mask(60),
        mask(60),
        mask(10),
    ]));
    let kept: Vec<_> = m
        .corrections
        .iter()
        .map(|c| (c.index, c.parts.len()))
        .collect();
    let want = [(0, 60), (1, 60), (2, 60), (3, 60), (5, 10)].map(|(i, n)| (Some(i), n));
    assert_eq!(kept, want);
    assert!(notes.iter().any(|n| n.contains("left out")), "{notes:?}");

    // Masks switched off past the budget are no loss: no note.
    let mut off = mask(10);
    if let Value::Struct(c) = &mut off {
        c.insert("CorrectionActive".into(), Value::Bool(false));
    }
    let (_, notes) =
        Masks::from_settings(&settings(vec![mask(64), mask(64), mask(64), mask(64), off]));
    assert!(!notes.iter().any(|n| n.contains("left out")), "{notes:?}");
}

#[test]
fn colour_samples_outside_the_picture_are_dropped_not_clamped() {
    let (w, h) = (20, 20);
    // Left half one colour, right half another.
    let lab: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            if i % w < w / 2 {
                [0.2, 0.0, 0.0]
            } else {
                [0.8, 0.0, 0.0]
            }
        })
        .collect();
    let frame = Frame::new((w, h), None);
    // A sample the crop cut out (u = 1.5) is not the edge's colour.
    let got = geometry::sample_colours(&lab, w, h, &frame, &[(0.25, 0.5), (1.5, 0.5), (0.5, -0.4)]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!((got[0][0] - 0.2).abs() < 1e-4);
    // No samples left: the mask selects nothing.
    let mut plane = vec![1.0f32; w * h];
    let none = geometry::sample_colours(&lab, w, h, &frame, &[(1.5, 0.5)]);
    geometry::draw_color_range(&mut plane, &lab, &none, 0.5, &MaskStrengths::default());
    assert!(plane.iter().all(|v| *v == 0.0));
}

#[test]
fn a_failed_model_still_takes_its_place_in_the_map_list() {
    use crate::subject::MapKind;
    let _finder = FinderTest::hold();
    crate::subject::set_finder(std::sync::Arc::new(
        |_: MapKind, _: &[f32], _: usize, _: usize| Err("no model".to_string()),
    ));
    let (w, h) = (16, 16);
    let srgb = vec![0.5f32; w * h * 3];
    let ai = st(&[("What", text("Mask/Image")), ("MaskSubType", text("1"))]);
    let (m, _) = Masks::from_settings(&settings(vec![correction(vec![ai])]));
    let r = Reference {
        srgb: Some(&srgb),
        ..reference(w, h)
    };
    let mut targets = Targets::default();
    draw_correction(
        &m.corrections[0],
        &Frame::new((w, h), None),
        &r,
        &mut targets,
    );
    assert_eq!(targets.sky_measured.len(), 1);
    assert!(targets.sky_measured[0].data.iter().all(|v| *v == 0.0));
    assert_eq!(targets.notes.len(), 1, "{:?}", targets.notes);
}

#[test]
fn a_polygon_of_one_point_or_outside_the_frame_selects_nothing() {
    let (w, h) = (40, 30);
    let alpha = |points: &str, feather: &str| {
        let a = alpha_of(
            &settings(vec![correction(vec![polygon(points, feather)])]),
            w,
            h,
        );
        assert_eq!(a.len(), w * h);
        a
    };
    for points in ["1.5 1.5 2.5 1.5 2.5 2.5 1.5 2.5", "-2 -2 -1 -2 -1 -1"] {
        for feather in ["0", "0.2"] {
            let a = alpha(points, feather);
            assert!(a.iter().all(|v| *v == 0.0), "{points} feather {feather}");
        }
    }
    // All points equal: no inside, so no soft edge round it.
    let point = "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5";
    for feather in ["0", "0.2"] {
        assert!(alpha(point, feather).iter().all(|v| *v == 0.0), "{feather}");
    }
}

#[test]
fn masks_on_a_one_pixel_picture_stay_finite() {
    let parts = [linear("0.55", "0.45"), polygon("0 0 1 0 1 1 0 1", "0.1")];
    for part in parts {
        let s = settings(vec![correction(vec![part])]);
        let a = alpha_of(&s, 1, 1);
        assert_eq!(a.len(), 1);
        assert!((0.0..=1.0).contains(&a[0]), "{a:?}");
        let (m, _) = Masks::from_settings(&s);
        let mut img = Image::from_fn(1, 1, |_, _| [0.2, 0.2, 0.2]);
        let drawn = draw(&m, &img, (1, 1), None, |v| v, &MaskStrengths::default());
        drawn.apply_light(&mut img, &MaskStrengths::default());
        assert!(
            img.get(0, 0).iter().all(|v| v.is_finite()),
            "{:?}",
            img.get(0, 0)
        );
    }
}

#[test]
fn an_empty_list_of_corrections_is_no_masks() {
    let (m, notes) = Masks::from_settings(&settings(Vec::new()));
    assert!(m.is_empty() && notes.is_empty(), "{notes:?}");
}

/// A correction with only the given local settings, over `parts`.
fn only(parts: Vec<Value>, tags: &[(&str, &str)]) -> Value {
    let mut c = correction(parts);
    if let Value::Struct(m) = &mut c {
        m.remove("LocalExposure2012");
        for (k, v) in tags {
            m.insert((*k).into(), text(v));
        }
    }
    c
}

#[test]
fn local_detail_through_a_mask_is_the_blend_of_a_copy_and_an_empty_mask_does_nothing() {
    let (w, h) = (32, 64);
    let photo = Image::from_fn(w, h, |x, y| {
        let v = 0.1 + 0.8 * (((x * 7 + y * 13) % 11) as f32 / 11.0);
        [v, v * 0.8, v * 0.5]
    });
    let cal = Calibration::default();
    let run = |c: Value| {
        let (m, _) = Masks::from_settings(&settings(vec![c]));
        let mut img = photo.clone();
        let drawn = draw(&m, &img, (w, h), None, |v| v, &MaskStrengths::default());
        drawn.apply_detail(&mut img, &cal, 1.0);
        (img, drawn)
    };
    // Softening under a half mask: the blur of the whole photo, blended in.
    let (soft, _) = run(only(
        vec![linear("0.55", "0.45")],
        &[("LocalSharpness", "-100")],
    ));
    let alpha = alpha_of(
        &settings(vec![only(vec![linear("0.55", "0.45")], &[])]),
        w,
        h,
    );
    let mut alt = photo.clone();
    for c in 0..3 {
        let plane: Vec<f32> = photo.rgb.iter().skip(c).step_by(3).copied().collect();
        let sigma = cal.masks.soften_sigma as f32 * Tile::whole(w, h).scale();
        for (i, v) in gaussian_blur(&plane, w, h, sigma.max(0.3))
            .into_iter()
            .enumerate()
        {
            alt.rgb[i * 3 + c] = v;
        }
    }
    let mut want = photo.clone();
    apply::blend(&mut want, &alt, &alpha);
    assert_eq!(soft.rgb, want.rgb);
    assert_ne!(soft.rgb, photo.rgb);
    // A mask that selects nothing leaves every pixel as it was.
    let (same, _) = run(only(
        vec![polygon("-2 -2 -1 -2 -1 -1", "0")],
        &[("LocalSharpness", "-100"), ("LocalLuminanceNoise", "100")],
    ));
    assert_eq!(same.rgb, photo.rgb);
}

/// Time five empty masks on a 24 MP frame: `cargo test --release -p
/// amb-engine empty_masks_24mp_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn empty_masks_24mp_timing() {
    let (w, h) = (6000, 4000);
    let mut img = Image::from_fn(w, h, |x, y| [(x ^ y) as f32 / 6000.0; 3]);
    let empty = || {
        only(
            vec![polygon("-2 -2 -1 -2 -1 -1", "0")],
            &[("LocalClarity2012", "100")],
        )
    };
    let (m, _) = Masks::from_settings(&settings((0..5).map(|_| empty()).collect()));
    let drawn = draw(&m, &img, (w, h), None, |v| v, &MaskStrengths::default());
    let t = std::time::Instant::now();
    drawn.apply_local_contrast(
        &mut img,
        &crate::local::LocalStrengths::default(),
        None,
        false,
    );
    eprintln!("5 empty masks 24MP: {:?}", t.elapsed());
}

#[test]
fn a_mask_past_the_corner_budget_is_left_out_whole() {
    use amb_presets::limits::MAX_POLYGON_POINTS;
    let poly = |corners: usize| {
        correction(vec![st(&[
            ("What", text("Mask/Polygon")),
            ("MaskValue", text("1")),
            ("amb:Points", text(&"0.1 0.1 ".repeat(corners))),
        ])])
    };
    // Two polygons at a polygon's own cap fill the budget; a third is left
    // out, and a mask without corners after it is not.
    let full = poly(MAX_POLYGON_POINTS);
    let (m, notes) = Masks::from_settings(&settings(vec![
        full.clone(),
        full.clone(),
        poly(3),
        correction(vec![linear("0.55", "0.45")]),
    ]));
    assert_eq!(m.corrections.len(), 3);
    assert_eq!(m.corrections[2].index, Some(3));
    assert!(notes.iter().any(|n| n.contains("corners")), "{notes:?}");
}

#[test]
fn a_mask_past_the_brush_budget_is_left_out_whole() {
    let brush = |strokes: usize, dabs: usize| {
        let stroke = st(&[
            ("What", text("Mask/Paint")),
            ("MaskSyncID", text("S")),
            ("MaskValue", text("1")),
            ("Radius", text("0.5")),
            ("Dabs", Value::Seq(vec![text("d 0.5 0.5"); dabs])),
        ]);
        correction(vec![stroke; strokes])
    };
    // One part of many strokes, each far under a stroke's own cap: past the
    // budget by one full-frame dab. A smaller mask after it still fits.
    let full = MAX_BRUSH_AREA as usize / 100;
    let mut past = brush(full, 100);
    if let Value::Struct(c) = &mut past
        && let Some(Value::Seq(parts)) = c.get_mut("CorrectionMasks")
        && let Value::Struct(one) = brush(1, 1)
    {
        parts.extend(masks::components(&one).iter().cloned());
    }
    let (m, notes) = Masks::from_settings(&settings(vec![past, brush(full, 100)]));
    assert_eq!(m.corrections.len(), 1);
    assert_eq!(m.corrections[0].index, Some(1));
    assert!(notes.iter().any(|n| n.contains("left out")), "{notes:?}");
    // Two tiny dabs in opposite corners: next to nothing stamped, but each
    // stroke is laid over the whole frame.
    let corners = st(&[
        ("What", text("Mask/Paint")),
        ("MaskSyncID", text("S")),
        ("MaskValue", text("1")),
        ("Radius", text("0.001")),
        ("Dabs", Value::Seq(vec![text("d 0 0"), text("d 1 1")])),
    ]);
    let many = correction(vec![corners; MAX_BRUSH_AREA as usize + 1]);
    let (m, notes) = Masks::from_settings(&settings(vec![many, brush(1, 1)]));
    assert_eq!(m.corrections.len(), 1);
    assert!(notes.iter().any(|n| n.contains("left out")), "{notes:?}");
}
