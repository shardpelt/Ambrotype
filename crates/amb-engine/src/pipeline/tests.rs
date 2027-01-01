// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn temperature_alone_keeps_the_as_shot_tint() {
    let mut img = busy(64, 48);
    // A camera white with a clear tint, so 0 would show.
    img.as_shot_neutral = [0.5, 1.0, 0.62];
    let (temperature, tint) = as_shot_temp_tint(&img);
    assert!(tint.abs() > 3.0, "{tint}");
    let as_shot = render(&img, &DevelopSettings::default());
    let custom = |tint| DevelopSettings {
        white_balance: WhiteBalance::Custom { temperature, tint },
        ..Default::default()
    };
    let max_diff = |a: &Image, b: &Image| {
        a.rgb
            .iter()
            .zip(&b.rgb)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    };
    assert!(max_diff(&render(&img, &custom(None)), &as_shot) < 2e-3);
    assert!(max_diff(&render(&img, &custom(Some(0.0))), &as_shot) > 1e-2);
}

#[test]
fn a_light_source_alone_renders_its_temperature_and_tint() {
    let max_diff = |a: &Image, b: &Image| {
        a.rgb
            .iter()
            .zip(&b.rgb)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    };
    // As a Lightroom preset holds it: the name, no numbers.
    let named = rendered_from(&[("WhiteBalance", "Daylight")]);
    let numbers = rendered_from(&[
        ("WhiteBalance", "Custom"),
        ("Temperature", "5500"),
        ("Tint", "+10"),
    ]);
    assert_eq!(max_diff(&named, &numbers), 0.0);
    assert!(max_diff(&named, &rendered_from(&[])) > 1e-2);

    for source in amb_presets::white_balance::LIGHT_SOURCES {
        let (s, _) = DevelopSettings::from_settings(&map(&[("WhiteBalance", source.name)]));
        assert_eq!(
            s.white_balance,
            WhiteBalance::Custom {
                temperature: source.temperature,
                tint: Some(source.tint)
            },
            "{}",
            source.name
        );
    }
    // Lightroom writes both numbers beside the name: they win, each alone too.
    let custom =
        |pairs: &[(&str, &str)]| DevelopSettings::from_settings(&map(pairs)).0.white_balance;
    assert_eq!(
        custom(&[
            ("WhiteBalance", "Shade"),
            ("Temperature", "7000"),
            ("Tint", "-4")
        ]),
        WhiteBalance::Custom {
            temperature: 7000.0,
            tint: Some(-4.0)
        }
    );
    assert_eq!(
        custom(&[("WhiteBalance", "Shade"), ("Temperature", "7000")]),
        WhiteBalance::Custom {
            temperature: 7000.0,
            tint: Some(10.0)
        }
    );
    assert_eq!(
        custom(&[("WhiteBalance", "Shade"), ("Tint", "-4")]),
        WhiteBalance::Custom {
            temperature: 7500.0,
            tint: Some(-4.0)
        }
    );
    // A name without numbers of its own still needs a Temperature.
    for name in ["Auto", "Custom"] {
        assert_eq!(custom(&[("WhiteBalance", name)]), WhiteBalance::AsShot);
    }
    assert_eq!(
        custom(&[("WhiteBalance", "As Shot"), ("Temperature", "7000")]),
        WhiteBalance::AsShot
    );
}

#[test]
fn a_white_balance_shift_moves_as_shot_too() {
    let img = busy(64, 48);
    let mean = |s: &DevelopSettings| {
        let out = render(&img, s);
        let n = (out.rgb.len() / 3) as f32;
        let sum = |c: usize| out.rgb.iter().skip(c).step_by(3).sum::<f32>() / n;
        (sum(0), sum(2))
    };
    let (r0, b0) = mean(&DevelopSettings::default());
    // Red minus blue warms.
    let (r1, b1) = mean(&DevelopSettings {
        wb_shift: [2.0, -4.0],
        ..Default::default()
    });
    assert!(r1 > r0 && b1 < b0, "{r0} {b0} -> {r1} {b1}");
    // On the white (x, y): 4 mireds a step and 3 Tint a step.
    let (x, y) = temp_tint_to_xy(5000.0, 0.0);
    let t = xy_to_temp_tint(
        wb_shifted(x, y, [1.0, 1.0]).0,
        wb_shifted(x, y, [1.0, 1.0]).1,
    );
    assert!(
        (t.temperature - 5000.0).abs() < 5.0 && (t.tint - 6.0).abs() < 0.2,
        "{t:?}"
    );
}

#[test]
fn relative_white_balance_on_rendered_images() {
    let mut img = camera(1, 1, |_, _| [0.5, 0.5, 0.5]);
    img.xyz_to_cam = invert3_or_identity(&amb_color::matrix::SRGB_TO_XYZ_D50);
    img.rendered = true;
    let none = IncrementalWhiteBalance::default();
    assert_eq!(incremental_neutral(&img, none), [1.0; 3]);
    // + is warmer: the white is assumed bluer, so blue's neutral rises.
    let warm = incremental_neutral(
        &img,
        IncrementalWhiteBalance {
            temperature: 40.0,
            tint: 0.0,
        },
    );
    assert!(warm[2] > 1.05 && warm[0] < 0.97, "{warm:?}");
    // + tint is magenta: green is assumed stronger in the light.
    let magenta = incremental_neutral(
        &img,
        IncrementalWhiteBalance {
            temperature: 0.0,
            tint: 30.0,
        },
    );
    assert!(magenta[0] < 1.0 && magenta[2] < 1.0, "{magenta:?}");
    // The picker's inverse gives back the same setting.
    let wb = IncrementalWhiteBalance {
        temperature: -25.0,
        tint: 12.0,
    };
    let (x, y) = xy_for_neutral(&img.xyz_to_cam, incremental_neutral(&img, wb));
    let back = incremental_for_xy(&img, x, y);
    assert!(
        (back.temperature - wb.temperature).abs() < 0.5 && (back.tint - wb.tint).abs() < 0.5,
        "{back:?}"
    );
    // A rendered image ignores Kelvin and gets no base tone curve.
    let mut s = DevelopSettings {
        white_balance: WhiteBalance::Custom {
            temperature: 3000.0,
            tint: Some(0.0),
        },
        ..Default::default()
    };
    let out = render(&img, &s);
    s.white_balance = WhiteBalance::AsShot;
    assert_eq!(out.rgb, render(&img, &s).rgb);
    let v = crate::output::to_srgb(&out);
    assert!((v[0] - 0.7354).abs() < 0.01, "{v:?}");
}

#[test]
fn clipped_highlights_go_neutral() {
    let neutral = [0.5, 1.0, 0.6];
    let u = Unclip::new([1.0, 0.98, 0.95], neutral, false);
    let apply = |c: [f32; 3]| u.apply(c, u.weights(&c));
    // Every channel clipped: the result is the neutral, at the brightest
    // white-balanced level (here red: 1 / 0.5 = 2).
    let c = apply([1.0, 0.98, 0.95]);
    for (v, n) in c.iter().zip(neutral) {
        assert!((v / n as f32 - 2.0).abs() < 1e-5, "{c:?}");
    }
    // Only green clipped: it rises to match the brightest channel.
    let c = apply([0.7, 0.98, 0.3]);
    assert_eq!((c[0], c[2]), (0.7, 0.3));
    assert!((c[1] - 1.4).abs() < 1e-5, "{c:?}");
    // Nothing near clipping: untouched.
    assert_eq!(apply([0.5, 0.8, 0.4]), [0.5, 0.8, 0.4]);

    // Next to a clipped pixel, the edge pixel counts as clipped too.
    let rgb = [
        [0.6, 0.9, 0.5],
        [1.0, 0.98, 0.95],
        [0.2, 0.3, 0.2],
        [0.2, 0.3, 0.2],
    ]
    .concat();
    let mut w = Vec::new();
    u.row_weights(&rgb, 4, 1, 0, 1, &mut w);
    assert_eq!(w[0], [1.0; 3]);
    assert_eq!(w[3], [0.0; 3]);
}

#[test]
fn clip_levels_find_the_pile_up() {
    // A smooth ramp in every channel, plus a blown area where red and
    // green pile up at 1.0 and blue a little lower.
    let mut rgb = Vec::new();
    for i in 0..20_000 {
        let v = i as f32 / 20_000.0 * 0.9;
        rgb.extend_from_slice(&[v, v, v]);
    }
    for _ in 0..2_000 {
        rgb.extend_from_slice(&[1.0, 1.0, 0.95]);
    }
    let k = crate::raw::clip_levels(&rgb);
    assert!(
        (k[0] - 1.0).abs() < 0.01 && (k[1] - 1.0).abs() < 0.01,
        "{k:?}"
    );
    assert!((k[2] - 0.95).abs() < 0.01, "{k:?}");
    // No pile-up: no clip.
    let ramp: Vec<f32> = rgb[..60_000].to_vec();
    assert_eq!(crate::raw::clip_levels(&ramp), [f32::INFINITY; 3]);
}

#[test]
fn camera_profile_colours_and_tone_curve() {
    use crate::profile::{Dcp, tests::sample};
    // The profile's curve lifts scene 0.18 to display 0.5 and stands in
    // for our base look; a grey stays grey.
    let dcp = Dcp::parse(&sample(vec![(
        50940,
        11,
        vec![0.0, 0.0, 0.18, 0.5, 1.0, 1.0],
        None,
    )]))
    .unwrap();
    let img = camera(8, 8, |_, _| [0.18; 3]);
    let mut s = linear(&[("CameraProfile", "Test Standard")]);
    s.base_look = BaseLook::Default;
    assert!(s.profile_note().unwrap().contains("Test Standard"));
    s.camera_profile = Some(std::sync::Arc::new(dcp));
    assert!(s.profile_note().is_none());
    let out = render(&img, &s);
    let p = &out.rgb[..3];
    assert!(p.iter().all(|v| (v - 0.5).abs() < 0.01), "{p:?}");
    // Without it, our base curve (scene 0.18 → about 0.43).
    s.camera_profile = None;
    let ours = render(&img, &s).rgb[0];
    let curve = crate::base_curve::curve().eval(0.18);
    assert!(
        (ours - curve).abs() < 0.01 && (ours - 0.5).abs() > 0.05,
        "{ours}"
    );
}

#[test]
fn a_dngs_embedded_tone_curve_stands_in_for_ours() {
    // Lightroom renders a DNG with its embedded profile's curve when the
    // edit names that profile (or none, with no profile of the camera's
    // own): the kit's DNGs carry a linear one, so grey stays 0.18.
    use amb_testkit::dng::{DngOptions, LinearImage, write};
    let dir = std::env::temp_dir().join(format!("amb-embedded-curve-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut grey = LinearImage::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            grey.set(x, y, [0.18; 3]);
        }
    }
    let path = |name: &str, curve: bool| {
        let p = dir.join(name);
        let opts = DngOptions {
            linear_tone_curve: curve,
            ..Default::default()
        };
        write(&p, &grey, &opts).unwrap();
        crate::raw::load(&p).unwrap()
    };
    let with = path("with.dng", true);
    let without = path("without.dng", false);
    let mid = |img: &CameraImage, profile: Option<&str>| {
        let tags: Vec<(&str, &str)> = profile.map(|p| ("CameraProfile", p)).into_iter().collect();
        let mut s = linear(&tags);
        s.base_look = BaseLook::Default;
        let out = render(img, &s);
        out.rgb[(8 * 16 + 8) * 3 + 1]
    };
    let ours = crate::base_curve::curve().eval(0.18);
    for profile in [None, Some("Embedded"), Some("Ambrotype Linear ProPhoto")] {
        let v = mid(&with, profile);
        assert!((v - 0.18).abs() < 0.01, "{profile:?}: {v}");
    }
    // Another profile named (not on this computer), or no curve in the
    // file: our own base curve.
    let v = mid(&with, Some("Adobe Standard"));
    assert!((v - ours).abs() < 0.01, "{v}");
    let v = mid(&without, None);
    assert!((v - ours).abs() < 0.01, "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn brightening_exposure_goes_before_the_look_table() {
    use crate::profile::{Dcp, tests::sample};
    // A look table that darkens bright values: value scale 1 at V = 0,
    // 0.5 at V = 1.
    let rows = |scale: f64| (0..4).flat_map(move |_| [0.0, 1.0, scale]);
    let table: Vec<f64> = rows(1.0).chain(rows(0.5)).collect();
    let dcp = Dcp::parse(&sample(vec![
        (50981, 4, vec![2.0, 2.0, 2.0], None),
        (50982, 11, table, None),
    ]))
    .unwrap();
    let img = camera(4, 4, |_, _| [0.1, 0.05, 0.02]);
    let mut s = linear(&[("CameraProfile", "Test Standard")]);
    s.camera_profile = Some(std::sync::Arc::new(dcp));
    let at = |s: &mut DevelopSettings, ev: f64| {
        s.exposure_ev = ev;
        render(&img, s).rgb[0]
    };
    let base = at(&mut s, 0.0);
    // +1 EV: the look table sees the brighter value and darkens it more.
    let up = at(&mut s, 1.0);
    assert!(up < 2.0 * base * 0.99, "{up} vs {base}");
    // −1 EV comes after the table: exactly half.
    let down = at(&mut s, -1.0);
    assert!((down - 0.5 * base).abs() < 1e-5, "{down} vs {base}");
}

#[test]
fn neutral_maps_to_prophoto_white() {
    // A plausible camera matrix (XYZ → camera) for a generic Bayer sensor.
    let xyz_to_cam = [[0.7, 0.1, -0.1], [-0.4, 1.2, 0.2], [-0.05, 0.15, 0.6]];
    let neutral = neutral_for_xy(&xyz_to_cam, 0.3127, 0.3290);
    let m = camera_to_prophoto(&xyz_to_cam, neutral);
    let w = apply3(&m, neutral);
    for c in w {
        assert!((c - 1.0).abs() < 1e-9, "{w:?}");
    }
    // A darker grey of the same chromaticity stays neutral and scales linearly.
    let g = apply3(&m, neutral.map(|v| v * 0.18));
    for c in g {
        assert!((c - 0.18).abs() < 1e-9, "{g:?}");
    }
}

#[test]
fn base_look_is_monotonic_and_bounded() {
    let mut last = -1.0;
    for i in 0..=1000 {
        let x = i as f32 / 100.0;
        let y = BaseLook::Default.apply(x);
        assert!(y >= last && (0.0..=1.0).contains(&y), "x={x} y={y}");
        last = y;
    }
    assert_eq!(BaseLook::Default.apply(0.0), 0.0);
    assert_eq!(BaseLook::Linear.apply(0.3), 0.3);
}

#[test]
fn a_paper_print_gets_no_base_look() {
    let mut s = DevelopSettings::default();
    assert_eq!(s.base_look_for(false), BaseLook::Default);
    assert_eq!(s.base_look_for(true), BaseLook::Linear);
    s.negative.paper.enabled = true;
    assert_eq!(
        s.base_look_for(false),
        BaseLook::Default,
        "no negative, no print"
    );
    s.negative.enabled = true;
    assert!(s.paper_print());
    assert_eq!(s.base_look_for(false), BaseLook::Linear);
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), Value::Text(v.to_string())))
        .collect()
}

#[test]
fn old_process_sliders_are_read_as_todays() {
    let old = [
        ("ProcessVersion", "5.7"),
        ("Exposure", "+0.50"),
        ("Brightness", "+50"),
        ("Contrast", "+75"),
        ("Shadows", "5"),
        ("FillLight", "20"),
        ("HighlightRecovery", "30"),
    ];
    let (s, missing) = DevelopSettings::from_settings(&map(&old));
    assert!(missing.is_empty(), "{missing:?}");
    assert!((s.exposure_ev - 0.5).abs() < 1e-9);
    assert!(s.tone.contrast > 0.0 && s.tone.shadows > 0.0 && s.tone.highlights < 0.0);
    assert_eq!(s.tone.blacks, 0.0, "Shadows at its default of 5");
    // Defaults alone change nothing.
    let (s, _) = DevelopSettings::from_settings(&map(&[
        ("ProcessVersion", "5.7"),
        ("Brightness", "+50"),
        ("Contrast", "+25"),
    ]));
    assert!(s.tone.is_neutral() && s.exposure_ev == 0.0);
    // A 2012 setting wins, and a current edit ignores the old sliders.
    let (s, _) = DevelopSettings::from_settings(&map(&[
        ("ProcessVersion", "5.7"),
        ("Exposure", "+1"),
        ("Exposure2012", "-1"),
    ]));
    assert_eq!(s.exposure_ev, -1.0);
    let (s, _) =
        DevelopSettings::from_settings(&map(&[("ProcessVersion", "11.0"), ("Contrast", "+100")]));
    assert!(s.tone.is_neutral());
}

#[test]
fn panels_switched_off_are_left_out() {
    let curve = Value::Seq(
        ["0, 0", "128, 160", "255, 255"]
            .map(|p| Value::Text(p.into()))
            .to_vec(),
    );
    let with_curve = |pairs: &[(&str, &str)]| {
        let mut m = map(pairs);
        m.insert("ToneCurvePV2012".into(), curve.clone());
        m
    };
    let edit = [
        ("SaturationAdjustmentRed", "-50"),
        ("ConvertToGrayscale", "True"),
        ("GrayMixerRed", "40"),
        ("SplitToningShadowSaturation", "30"),
        ("Sharpness", "60"),
        ("GrainAmount", "40"),
        ("AutoLateralCA", "1"),
    ];
    let (on, missing) = DevelopSettings::from_settings(&with_curve(&edit));
    assert!(on.curve_rgb.is_some() && on.grain.amount > 0.0 && on.lens.auto_ca);
    assert!(on.sharpening.amount > 0.0 && on.color.gray_mix[0] != 0.0);
    let mut off = edit.to_vec();
    for switch in [
        "EnableToneCurve",
        "EnableColorAdjustments",
        "EnableGrayscaleMix",
        "EnableSplitToning",
        "EnableDetail",
        "EnableLensCorrections",
        "EnableEffects",
    ] {
        off.push((switch, "False"));
    }
    let (s, missing_off) = DevelopSettings::from_settings(&with_curve(&off));
    assert!(s.curve_rgb.is_none() && s.grain.amount == 0.0 && !s.lens.auto_ca);
    assert_eq!(s.sharpening.amount, 0.0);
    assert!(s.color.grayscale, "the treatment stays");
    assert_eq!(s.color.gray_mix[0], 0.0);
    assert!(s.color.hsl.iter().flatten().all(|v| *v == 0.0));
    assert!(s.color.grading.is_neutral());
    assert_eq!(missing, missing_off, "the switches themselves are read");
    // Explicitly on is the same as unset.
    let mut on_again = edit.to_vec();
    on_again.push(("EnableToneCurve", "True"));
    assert!(
        DevelopSettings::from_settings(&with_curve(&on_again))
            .0
            .curve_rgb
            .is_some()
    );
}

#[test]
fn parses_tone_colour_and_grading() {
    let m = map(&[
        ("Contrast2012", "+40"),
        ("Highlights2012", "-60"),
        ("Vibrance", "+30"),
        ("SaturationAdjustmentGreen", "-40"),
        ("HueAdjustmentRed", "+15"),
        ("SplitToningShadowHue", "200"),
        ("SplitToningShadowSaturation", "25"),
        ("ColorGradeBlending", "70"),
        ("SplitToningBalance", "-20"),
        ("ParametricLights", "+10"),
    ]);
    let (s, missing) = DevelopSettings::from_settings(&m);
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!(s.tone.contrast, 40.0);
    assert_eq!(s.tone.highlights, -60.0);
    assert_eq!(s.color.vibrance, 30.0);
    assert_eq!(s.color.hsl[3][1], -40.0); // Green saturation
    assert_eq!(s.color.hsl[0][0], 15.0); // Red hue
    assert_eq!(s.color.grading.shadows.hue, 200.0);
    assert_eq!(s.color.grading.blending, 70.0);
    assert_eq!(s.color.grading.balance, -20.0);
    assert_eq!(s.parametric.lights, 10.0);
}

#[test]
fn legacy_split_toning_maps_to_grading_wheels() {
    let m = map(&[
        ("SplitToningShadowHue", "210"),
        ("SplitToningShadowSaturation", "18"),
        ("SplitToningHighlightHue", "45"),
        ("SplitToningHighlightSaturation", "12"),
    ]);
    let (s, _) = DevelopSettings::from_settings(&m);
    assert_eq!(
        s.color.grading.shadows,
        Wheel {
            hue: 210.0,
            sat: 18.0,
            lum: 0.0
        }
    );
    assert_eq!(s.color.grading.highlights.sat, 12.0);
    // Split toning and no Color Grading setting: old split toning, which
    // Lightroom blends at 100 (measured in Lightroom Classic 16).
    assert_eq!(s.color.grading.blending, 100.0);
    // Ambrotype's old name for a wheel wins over the split-toning one: it
    // wrote it, and showed the photo with it.
    let mut m2 = m.clone();
    m2.insert("ColorGradeShadowSat".into(), Value::Text("5".into()));
    let (s2, missing) = DevelopSettings::from_settings(&m2);
    assert_eq!(s2.color.grading.shadows.sat, 5.0);
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn a_lightroom_preset_keeps_its_shadow_and_highlight_colour() {
    // Lightroom writes the shadow and highlight wheels' hue and saturation as
    // split toning, beside its Color Grading settings.
    let m = map(&[
        ("ColorGradeMidtoneHue", "0"),
        ("ColorGradeShadowLum", "-10"),
        ("ColorGradeBlending", "50"),
        ("SplitToningShadowHue", "220"),
        ("SplitToningShadowSaturation", "40"),
        ("SplitToningHighlightHue", "40"),
        ("SplitToningHighlightSaturation", "30"),
    ]);
    let (s, missing) = DevelopSettings::from_settings(&m);
    assert!(missing.is_empty(), "{missing:?}");
    let g = &s.color.grading;
    assert_eq!(
        g.shadows,
        Wheel {
            hue: 220.0,
            sat: 40.0,
            lum: -10.0
        }
    );
    assert_eq!((g.highlights.hue, g.highlights.sat), (40.0, 30.0));
    assert_eq!(g.blending, 50.0);
}

/// A camera whose RGB is linear ProPhoto (white balance and matrix are
/// then the identity), with `f` giving each pixel.
#[test]
fn a_cube_lut_is_applied_by_its_amount() {
    let dir = std::env::temp_dir().join(format!("amb-pipeline-lut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Every colour to a mid grey (sRGB 0.5), so the result is known.
    let path = dir.join("grey.cube");
    std::fs::write(
        &path,
        format!("LUT_3D_SIZE 2\n{}", "0.5 0.5 0.5\n".repeat(8)),
    )
    .unwrap();
    let img = camera(2, 1, |x, _| {
        if x == 0 {
            [0.05, 0.05, 0.05]
        } else {
            [0.6, 0.3, 0.1]
        }
    });
    let render_with = |amount: &str| {
        let (s, missing) = DevelopSettings::from_settings(&map(&[
            ("amb:LUT", path.to_str().unwrap()),
            ("amb:LUTAmount", amount),
        ]));
        assert!(missing.is_empty(), "{missing:?}");
        render(&img, &s)
    };
    let plain = render(&img, &DevelopSettings::default());
    let full = render_with("100");
    let grey = srgb_decode(0.5);
    for i in 0..2 {
        let p = [0, 1, 2].map(|c| full.rgb[i * 3 + c]);
        assert!(p.iter().all(|v| (v - grey).abs() < 0.02), "{p:?}");
    }
    // Half way: between the plain render and the grey.
    let half = render_with("50");
    let (a, b, c) = (plain.rgb[0], half.rgb[0], full.rgb[0]);
    assert!(a.min(c) < b && b < a.max(c), "{a} {b} {c}");
    // A missing file is reported, not rendered.
    let (s, missing) = DevelopSettings::from_settings(&map(&[("amb:LUT", "/nowhere/x.cube")]));
    assert!(s.lut.is_none() && missing.len() == 1 && missing[0].starts_with("amb:LUT"));
    let _ = std::fs::remove_dir_all(&dir);
}

pub(crate) fn camera(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; 3]) -> CameraImage {
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            rgb.extend_from_slice(&f(x, y));
        }
    }
    CameraImage {
        width: w,
        height: h,
        rgb,
        xyz_to_cam: invert3_or_identity(&PROPHOTO_TO_XYZ_D50),
        matrices: Vec::new(),
        highlights_rebuilt: false,
        embedded_curve: None,
        shrunk: 1.0,
        as_shot_neutral: [1.0; 3],
        clip: [f32::INFINITY; 3],
        rendered: false,
        make: "Test".into(),
        model: "Synthetic".into(),
        shot: Default::default(),
        metadata: Default::default(),
    }
}

/// A busy photo: gradients, hard edges, fine texture and a bright patch.
fn busy(w: usize, h: usize) -> CameraImage {
    textured(w, h, 0.05)
}

/// [`busy`] with pixel-level texture of `fine` amplitude.
fn textured(w: usize, h: usize, fine: f32) -> CameraImage {
    let amplitude = fine;
    camera(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let edge = if (x / 37 + y / 23) % 2 == 0 {
            0.15
        } else {
            0.0
        };
        let fine = ((x * 7 + y * 13) % 11) as f32 / 11.0 * amplitude;
        let sun = if (fx - 0.7).hypot(fy - 0.3) < 0.06 {
            2.0
        } else {
            0.0
        };
        [
            0.05 + 0.3 * fx + edge + fine + sun,
            0.08 + 0.25 * fy + edge * 0.5 + fine + sun,
            0.12 + 0.2 * (1.0 - fx) + fine + sun,
        ]
    })
}

/// Settings from `pairs`, with the default colour noise reduction off
/// unless given (it measures the noise on what it renders).
fn edit(pairs: &[(&str, &str)], extra: &[(&str, Value)]) -> DevelopSettings {
    let mut m = map(&[("ColorNoiseReduction", "0")]);
    m.extend(map(pairs));
    for (k, v) in extra {
        m.insert(k.to_string(), v.clone());
    }
    let (s, missing) = DevelopSettings::from_settings(&m);
    assert!(missing.is_empty(), "{missing:?}");
    s
}

/// Largest channel difference between a region render and the same
/// rectangle of the full render, and the mean one.
fn region_error(img: &CameraImage, s: &DevelopSettings, window: Rect) -> (f32, f32) {
    let full = render(img, s);
    // Globals from a copy a quarter the size (the editor's is about
    // 1600 px on a side, against 6000 or so).
    let small = crate::raw::downscale(img, img.width.max(img.height) / 4);
    let globals = measure_globals(img, &small, s);
    let part = render_region(img, s, window, &globals);
    assert_eq!((part.width, part.height), (window.width, window.height));
    let (mut max, mut sum) = (0.0f32, 0.0f64);
    for y in 0..window.height {
        for x in 0..window.width {
            let (a, b) = (part.get(x, y), full.get(window.x + x, window.y + y));
            for c in 0..3 {
                let d = (a[c] - b[c]).abs();
                max = max.max(d);
                sum += d as f64;
            }
        }
    }
    (
        max,
        (sum / (window.width * window.height * 3) as f64) as f32,
    )
}

const WINDOW: Rect = Rect {
    x: 230,
    y: 150,
    width: 180,
    height: 120,
};

#[test]
fn region_matches_the_full_render() {
    let img = busy(640, 480);
    let cases: Vec<(&str, DevelopSettings)> = vec![
        ("plain", edit(&[], &[])),
        (
            "geometry",
            edit(
                &[
                    ("HasCrop", "True"),
                    ("CropLeft", "0.07"),
                    ("CropTop", "0.05"),
                    ("CropRight", "0.95"),
                    ("CropBottom", "0.93"),
                    ("CropAngle", "3.5"),
                    ("PerspectiveVertical", "-20"),
                    ("PerspectiveRotate", "1.5"),
                    ("LensManualDistortionAmount", "30"),
                    ("VignetteAmount", "-40"),
                ],
                &[],
            ),
        ),
        (
            "local filters",
            edit(
                &[
                    ("Texture", "40"),
                    ("Clarity2012", "-35"),
                    ("Highlights2012", "-60"),
                    ("Shadows2012", "70"),
                    ("Sharpness", "80"),
                    ("SharpenRadius", "2"),
                    ("SharpenEdgeMasking", "30"),
                    ("DefringePurpleAmount", "10"),
                    ("amb:DefringeAuto", "True"),
                ],
                &[],
            ),
        ),
        (
            "effects",
            edit(
                &[
                    ("PostCropVignetteAmount", "-50"),
                    ("PostCropVignetteFeather", "40"),
                    ("GrainAmount", "60"),
                    ("GrainSize", "40"),
                    ("amb:Halation", "80"),
                    ("amb:Bloom", "40"),
                    ("amb:GlowSize", "20"),
                    ("amb:HighlightRolloff", "70"),
                    ("HasCrop", "True"),
                    ("CropLeft", "0.1"),
                    ("CropTop", "0.1"),
                    ("CropRight", "0.9"),
                    ("CropBottom", "0.9"),
                ],
                &[],
            ),
        ),
    ];
    for (name, s) in cases {
        let (max, _) = region_error(&img, &s, WINDOW);
        assert!(max < 1e-4, "{name}: {max}");
    }
}

#[test]
fn region_matches_with_masks_and_spots() {
    let img = busy(640, 480);
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
      <crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description
        crs:What="Correction" crs:CorrectionAmount="1" crs:CorrectionActive="true"
        crs:LocalExposure2012="0.25" crs:LocalClarity2012="0.5" crs:LocalSharpness="-0.6">
        <crs:CorrectionMasks><rdf:Seq>
          <rdf:li crs:What="Mask/CircularGradient" crs:MaskBlendMode="0" crs:MaskValue="1"
            crs:Top="0.2" crs:Left="0.3" crs:Bottom="0.7" crs:Right="0.65" crs:Angle="20"
            crs:Feather="50" crs:Flipped="true"/>
        </rdf:Seq></crs:CorrectionMasks>
      </rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>
      </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let mut settings = amb_presets::xmp::parse_crs(xmp).unwrap();
    let area = |centre, r, source| {
        Value::Struct(amb_presets::retouch::new_area(
            amb_presets::retouch::SpotKind::Heal,
            centre,
            r,
            source,
            source.is_none(),
            0.3,
            1.0,
        ))
    };
    settings.insert(
        "RetouchAreas".into(),
        Value::Seq(vec![
            // Inside the window, its donor far outside it.
            area((0.5, 0.42), 0.02, Some((0.12, 0.85))),
            // In the margin, with a searched donor.
            area((0.33, 0.3), 0.015, None),
            // Far away: no effect on the window.
            area((0.9, 0.9), 0.02, None),
        ]),
    );
    settings.extend(map(&[("ColorNoiseReduction", "0")]));
    let (s, missing) = DevelopSettings::from_settings(&settings);
    assert!(missing.is_empty(), "{missing:?}");
    let (max, _) = region_error(&img, &s, WINDOW);
    assert!(max < 1e-4, "{max}");
}

#[test]
fn region_with_fade_restoration_matches() {
    // Fade Restoration measures the whole crop; a region takes that
    // measurement from Globals and never measures its own part.
    let img = busy(640, 480);
    let s = edit(
        &[
            ("amb:FadeRestore", "80"),
            ("HasCrop", "True"),
            ("CropLeft", "0.05"),
            ("CropTop", "0.05"),
            ("CropRight", "0.95"),
            ("CropBottom", "0.95"),
        ],
        &[],
    );
    assert!(needs_globals(&s));
    let full = render(&img, &s);
    let globals = measure_globals(&img, &img, &s);
    let part = render_region(&img, &s, WINDOW, &globals);
    let mut max = 0.0f32;
    for y in 0..WINDOW.height {
        for x in 0..WINDOW.width {
            let (a, b) = (part.get(x, y), full.get(WINDOW.x + x, WINDOW.y + y));
            for c in 0..3 {
                max = max.max((a[c] - b[c]).abs());
            }
        }
    }
    assert!(max < 1e-5, "{max}");
    // Off, the render is the one without the setting, bit for bit.
    let off = edit(&[("amb:FadeRestore", "0")], &[]);
    assert_eq!(render(&img, &off).rgb, render(&img, &edit(&[], &[])).rgb);
}

#[test]
fn region_with_measured_globals_is_close() {
    // Dehaze, a film negative, colour range masks and noise reduction
    // measure the whole photo; a region takes them from a small copy or
    // measures its part. A full-size photo is measured over blocks of
    // about 10 pixels, which the small copy's own averaging matches;
    // this photo is too small for that, so it has no pixel-level texture.
    let img = textured(640, 480, 0.0);
    let st = |pairs: &[(&str, Value)]| {
        Value::Struct(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    };
    let text = |v: &str| Value::Text(v.into());
    // A colour range sampled outside the window, brightened and dehazed.
    let colour_mask = st(&[
        ("What", text("Correction")),
        ("CorrectionAmount", text("1")),
        ("CorrectionActive", text("true")),
        ("LocalExposure2012", text("0.3")),
        ("LocalDehaze", text("0.4")),
        (
            "CorrectionMasks",
            Value::Seq(vec![st(&[
                ("What", text("Mask/RangeMask")),
                ("MaskBlendMode", text("0")),
                ("MaskValue", text("1")),
                (
                    "CorrectionRangeMask",
                    st(&[
                        ("Version", text("3")),
                        ("Type", text("1")),
                        ("ColorAmount", text("0.6")),
                        ("amb:ColorSamples", Value::Seq(vec![text("0.2 0.8")])),
                    ]),
                ),
            ])]),
        ),
    ]);
    let cases = [
        ("dehaze", edit(&[("Dehaze", "40")], &[])),
        (
            "negative",
            edit(
                &[("amb:NegativeConvert", "True"), ("Exposure2012", "0.5")],
                &[],
            ),
        ),
        (
            "colour range and local dehaze",
            edit(
                &[],
                &[("MaskGroupBasedCorrections", Value::Seq(vec![colour_mask]))],
            ),
        ),
        (
            "noise reduction",
            edit(
                &[("LuminanceSmoothing", "40"), ("ColorNoiseReduction", "50")],
                &[],
            ),
        ),
    ];
    for (name, mut s) in cases {
        assert!(needs_globals(&s) || name == "noise reduction", "{name}");
        // As in the editor, the haze is estimated on a grid about the
        // small copy's size (1536 px against 1600 there).
        s.calibration.dehaze.estimate_long_side = 150.0;
        let (max, mean) = region_error(&img, &s, WINDOW);
        assert!(mean < 3e-3 && max < 0.05, "{name}: max {max}, mean {mean}");
    }
}

#[test]
fn region_matches_the_full_render_with_a_masks_glow() {
    // The glow's reach comes from the mask, not from the global Glow.
    let img = busy(640, 480);
    let t = |v: &str| Value::Text(v.into());
    let mask = Value::Struct(
        [
            ("What", t("Correction")),
            ("CorrectionAmount", t("1")),
            ("CorrectionActive", t("true")),
            ("amb:LocalGlow", t("0.8")),
            (
                "CorrectionMasks",
                Value::Seq(vec![Value::Struct(
                    [
                        ("What", t("Mask/Gradient")),
                        ("MaskBlendMode", t("0")),
                        ("MaskValue", t("1")),
                        ("ZeroX", t("0.5")),
                        ("ZeroY", t("0.0")),
                        ("FullX", t("0.5")),
                        ("FullY", t("0.1")),
                    ]
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
                )]),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    );
    let s = edit(
        &[("amb:GlowRange", "100")],
        &[("MaskGroupBasedCorrections", Value::Seq(vec![mask]))],
    );
    let plain = edit(&[("amb:GlowRange", "100")], &[]);
    assert_ne!(render(&img, &s).rgb, render(&img, &plain).rgb);
    let (max, _) = region_error(&img, &s, WINDOW);
    assert!(max < 1e-4, "{max}");
}

#[test]
fn region_plan_holds_the_window_and_aligns() {
    let img = busy(640, 480);
    let s = edit(&[("Clarity2012", "50")], &[]);
    let work = region_plan(&img, &s, WINDOW);
    assert!(work.contains(&WINDOW), "{work:?}");
    assert_eq!(work.x % REGION_ALIGN, 0);
    assert_eq!(work.y % REGION_ALIGN, 0);
    assert!(work.right() <= 640 && work.bottom() <= 480);
    assert!(work.width < 640 || work.height < 480, "{work:?}");
}

fn linear(settings: &[(&str, &str)]) -> DevelopSettings {
    let (s, missing) = DevelopSettings::from_settings(&map(settings));
    assert!(missing.is_empty(), "{missing:?}");
    // No detail defaults: they treat the image border differently from
    // the interior, which would blur the comparisons below.
    let mut s = DevelopSettings {
        base_look: BaseLook::Linear,
        ..s
    };
    s.sharpening.amount = 0.0;
    s.noise_reduction.color = 0.0;
    s
}

#[test]
fn local_adjustments_render_through_their_masks() {
    // The top of the frame (rows < 10 of 40) gets local Exposure +1 EV,
    // Saturation −100 and Clarity; the bottom stays as the global edit.
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
      <crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description
        crs:What="Correction" crs:CorrectionAmount="1" crs:CorrectionActive="true"
        crs:LocalExposure2012="0.25" crs:LocalSaturation="-1" crs:LocalClarity2012="0.5">
        <crs:CorrectionMasks><rdf:Seq>
          <rdf:li crs:What="Mask/Gradient" crs:MaskBlendMode="0" crs:MaskValue="1"
            crs:ZeroX="0.5" crs:ZeroY="0.3" crs:FullX="0.5" crs:FullY="0.25"/>
        </rdf:Seq></crs:CorrectionMasks>
      </rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>
      </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let settings = amb_presets::xmp::parse_crs(xmp).unwrap();
    let (s, missing) = DevelopSettings::from_settings(&settings);
    assert!(missing.is_empty(), "{missing:?}");
    let s = DevelopSettings {
        base_look: BaseLook::Linear,
        sharpening: Sharpening {
            amount: 0.0,
            ..s.sharpening
        },
        noise_reduction: NoiseReduction {
            color: 0.0,
            ..s.noise_reduction
        },
        ..s
    };
    let img = camera(20, 40, |_, _| [0.10, 0.05, 0.02]);
    let out = render(&img, &s);
    let plain = render(&img, &linear(&[]));
    let (top, bottom) = (out.get(10, 2), out.get(10, 37));
    assert_eq!(bottom, plain.get(10, 37), "outside the mask is untouched");
    let y = |p: [f32; 3]| p.iter().sum::<f32>();
    assert!(y(top) > 1.6 * y(plain.get(10, 2)), "brighter: {top:?}");
    let spread =
        |p: [f32; 3]| p.iter().fold(0f32, |a, &v| a.max(v)) - p.iter().fold(1f32, |a, &v| a.min(v));
    assert!(spread(top) < 0.02 * y(top), "grey: {top:?}");

    // The overlay tints the mask red and leaves the rest alone.
    let mut shown = s.clone();
    shown.masks.overlay = Some(0);
    let o = render(&img, &shown);
    assert!(o.get(10, 2)[0] > 3.0 * o.get(10, 2)[2]);
    assert_eq!(o.get(10, 37), out.get(10, 37));
}

fn ramp(x: usize, y: usize) -> [f32; 3] {
    [
        0.1 + 0.002 * x as f32,
        0.2 + 0.003 * y as f32,
        0.05 + 0.001 * (x + y) as f32,
    ]
}

#[test]
fn crop_tags_parse_and_render() {
    let m = map(&[
        ("HasCrop", "True"),
        ("CropLeft", "0.25"),
        ("CropTop", "0.1"),
        ("CropRight", "0.75"),
        ("CropBottom", "0.6"),
        ("CropAngle", "0"),
        ("CropConstrainToWarp", "0"),
    ]);
    let (s, missing) = DevelopSettings::from_settings(&m);
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!(
        s.crop,
        Crop {
            enabled: true,
            left: 0.25,
            top: 0.1,
            right: 0.75,
            bottom: 0.6,
            angle: 0.0
        }
    );
    // Without HasCrop the edges are kept but nothing is cropped.
    let (s, _) = DevelopSettings::from_settings(&map(&[("CropLeft", "0.25")]));
    assert!(!s.crop.enabled);
    let img = camera(200, 100, ramp);
    assert_eq!(render(&img, &s).width, 200);
}

#[test]
fn a_turned_crop_is_pulled_into_the_photo_and_its_size_says_so() {
    // The whole frame at 10 degrees: Lightroom keeps 0.0820 to 0.9180 of it.
    let img = camera(400, 300, |_, _| [0.5; 3]);
    let s = linear(&[("HasCrop", "True"), ("CropAngle", "10")]);
    let out = render(&img, &s);
    assert_eq!((out.width, out.height), (373, 189));
    assert_eq!(output_size(&img, &s), (out.width, out.height));
    let dark = out.rgb.iter().filter(|v| **v < 0.45).count();
    assert_eq!(dark, 0, "no blank corners");
}

#[test]
fn crop_renders_the_sub_rectangle() {
    let img = camera(200, 100, ramp);
    let full = render(&img, &linear(&[]));
    assert_eq!((full.width, full.height), (200, 100));
    let s = linear(&[
        ("HasCrop", "True"),
        ("CropLeft", "0.25"),
        ("CropTop", "0.1"),
        ("CropRight", "0.75"),
        ("CropBottom", "0.6"),
    ]);
    let out = render(&img, &s);
    assert_eq!((out.width, out.height), (100, 50));
    for y in 0..50 {
        for x in 0..100 {
            let a = &out.rgb[(y * 100 + x) * 3..][..3];
            let b = &full.rgb[((y + 10) * 200 + x + 50) * 3..][..3];
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() < 1e-5, "({x},{y}) {a:?} vs {b:?}");
            }
        }
    }
}

#[test]
fn a_photo_the_camera_cropped_renders_as_its_whole_sensor() {
    // The same picture as a whole 4:3 sensor and as the camera's 3:2 crop
    // of it, 16 rows off above and below.
    let scene = |x: usize, y: usize| {
        let v = 0.1 + 0.05 * (x as f32 / 9.0).sin() * (y as f32 / 7.0).cos();
        [v, v * 0.9, v * 1.1]
    };
    let whole = camera(240, 192, scene);
    let mut photo = camera(240, 160, |x, y| scene(x, y + 16));
    photo.shot.sensor = Some((1.0, 1.2));
    for edit in [
        vec![("LensManualDistortionAmount", "60")],
        vec![("PerspectiveY", "12"), ("PerspectiveVertical", "20")],
        vec![
            ("HasCrop", "True"),
            ("CropLeft", "0.25"),
            ("CropTop", "0.25"),
            ("CropRight", "0.75"),
            ("CropBottom", "0.75"),
        ],
    ] {
        let (a, b) = (
            render(&whole, &linear(&edit)),
            render(&photo, &linear(&edit)),
        );
        let skip = (a.height - b.height) / 2;
        // The middle of both, clear of blank edges.
        for (x, y) in [(60, 50), (b.width / 2, b.height / 2), (b.width - 50, 60)] {
            let (i, j) = ((y + skip) * a.width + x, y * b.width + x);
            let d = (a.rgb[i * 3] - b.rgb[j * 3]).abs();
            assert!(d < 2e-3, "{edit:?} at {x},{y}: {d}");
        }
    }
}

#[test]
fn transform_warps_before_the_crop_and_constrain_crop_fills() {
    // A dark photo: blank areas (filled light) stand out.
    let img = camera(240, 160, |_, _| [0.02; 3]);
    let bright = |out: &ProPhotoImage, x: usize, y: usize| out.rgb[(y * out.width + x) * 3] > 0.5;
    let out = render(&img, &linear(&[("PerspectiveScale", "50")]));
    assert_eq!((out.width, out.height), (240, 160));
    assert!(bright(&out, 2, 2) && !bright(&out, 120, 80));
    // Negative Vertical widens the top: blank wedges at the bottom corners.
    let keystone = [("PerspectiveVertical", "-60")];
    let out = render(&img, &linear(&keystone));
    assert!(bright(&out, 1, 158) && !bright(&out, 1, 1));
    let mut constrained = keystone.to_vec();
    constrained.push(("CropConstrainToWarp", "True"));
    let out = render(&img, &linear(&constrained));
    assert!(out.rgb.iter().all(|v| *v < 0.5));
    // A crop is cut from the transformed photo, and Constrain Crop beside
    // it changes nothing, as in Lightroom.
    let mut cropped = keystone.to_vec();
    cropped.extend([
        ("HasCrop", "True"),
        ("CropLeft", "0"),
        ("CropTop", "0.5"),
        ("CropRight", "0.5"),
        ("CropBottom", "1"),
    ]);
    let out = render(&img, &linear(&cropped));
    assert_eq!((out.width, out.height), (120, 80));
    assert!(bright(&out, 1, 78));
    cropped.push(("CropConstrainToWarp", "True"));
    assert_eq!(render(&img, &linear(&cropped)).rgb, out.rgb);
    // Transform off: nothing happens, Upright is reported as not rendered.
    let (s, missing) = DevelopSettings::from_settings(&map(&[
        ("PerspectiveVertical", "-60"),
        ("EnableTransform", "False"),
    ]));
    assert!(s.transform.is_identity() && missing.is_empty());
    // Upright: Lightroom's analysis tags are not reported (we solve
    // again); Guided is.
    let (s, missing) = DevelopSettings::from_settings(&map(&[
        ("PerspectiveUpright", "4"),
        ("UprightTransform_3", "0.5,0.5"),
    ]));
    assert_eq!(s.transform.upright_mode, UprightMode::Vertical);
    assert!(missing.is_empty(), "{missing:?}");
    let (_, missing) = DevelopSettings::from_settings(&map(&[("PerspectiveUpright", "5")]));
    assert_eq!(missing.len(), 1);
    assert!(missing[0].contains("Upright Guided"), "{missing:?}");
}

#[test]
fn lightroom_s_stored_upright_is_rendered_instead_of_solving() {
    // Matrices as Lightroom's sidecar keeps them, one per mode, in fractions
    // of the frame: these move the photo a quarter of the frame right
    // (Auto's), a quarter down (Level's) and both (Guided's).
    const RIGHT: &str = "1,0,0.25,0,1,0,0,0,1";
    const DOWN: &str = "1,0,0,0,1,0.25,0,0,1";
    const BOTH: &str = "1,0,0.25,0,1,0.25,0,0,1";
    const IDENTITY: &str = "1,0,0,0,1,0,0,0,1";
    let (w, h) = (240usize, 160usize);
    let img = camera(w, h, ramp);
    let plain = render(&img, &linear(&[]));
    // Where the photo moved by (dx, dy) pixels, `out` holds `plain`'s pixels
    // (checked a little inside the photo's own edge).
    let moved = |out: &ProPhotoImage, dx: usize, dy: usize| {
        assert_eq!((out.width, out.height), (w, h));
        (dy + 2..h).all(|y| {
            (dx + 2..w).all(|x| {
                let a = &out.rgb[(y * w + x) * 3..][..3];
                let b = &plain.rgb[((y - dy) * w + x - dx) * 3..][..3];
                (0..3).all(|c| (a[c] - b[c]).abs() < 1e-4)
            })
        })
    };
    let sidecar = |mode: &'static str, auto: &'static str| {
        [
            ("PerspectiveUpright", mode),
            ("UprightTransform_0", IDENTITY),
            ("UprightTransform_1", auto),
            ("UprightTransform_3", DOWN),
            ("UprightTransform_5", IDENTITY),
            ("UprightTransformCount", "6"),
            ("UprightDependentDigest", "F7173540FD9FB419BD947A976070F4D2"),
        ]
    };
    // Auto renders its own matrix, Level its own.
    let out = render(&img, &linear(&sidecar("1", RIGHT)));
    assert!(moved(&out, 60, 0) && !moved(&out, 0, 0));
    let out = render(&img, &linear(&sidecar("3", RIGHT)));
    assert!(moved(&out, 0, 40) && !moved(&out, 0, 0));
    // The trial's swap test: with Level's matrix in Auto's place, Auto
    // renders Level's correction.
    let out = render(&img, &linear(&sidecar("1", DOWN)));
    assert!(moved(&out, 0, 40) && !moved(&out, 60, 0));
    // A region is cut from the same correction.
    let s = linear(&sidecar("1", RIGHT));
    let window = Rect {
        x: 100,
        y: 30,
        width: 50,
        height: 40,
    };
    let part = render_region(&img, &s, window, &Globals::default());
    for y in 0..window.height {
        for x in 0..window.width {
            let a = &part.rgb[(y * window.width + x) * 3..][..3];
            let b = &plain.rgb[((y + window.y) * w + x + window.x - 60) * 3..][..3];
            assert!((0..3).all(|c| (a[c] - b[c]).abs() < 1e-4), "({x}, {y})");
        }
    }
    // The sliders apply on top: Scale 50 halves the move too.
    let mut scaled = sidecar("1", RIGHT).to_vec();
    scaled.push(("PerspectiveScale", "50"));
    let s = linear(&scaled);
    let f = s
        .transform
        .forward(w, h, &s.calibration.transform)
        .expect("a map");
    let (x, y) = f.apply(119.5, 79.5);
    assert!(
        (x - 149.5).abs() < 1e-9 && (y - 79.5).abs() < 1e-9,
        "{x}, {y}"
    );
    // A mode with no matrix of its own (or one that can't be read) is ours
    // to find, as before, and the Transform switch turns a stored one off.
    let (s, missing) = DevelopSettings::from_settings(&map(&sidecar("4", RIGHT)));
    assert!(s.transform.upright_stored.is_none() && s.transform.needs_upright());
    assert!(missing.is_empty(), "{missing:?}");
    let (s, _) = DevelopSettings::from_settings(&map(&sidecar("1", "1,0,0.25")));
    assert!(s.transform.upright_stored.is_none() && s.transform.needs_upright());
    let mut off = sidecar("1", RIGHT).to_vec();
    off.push(("EnableTransform", "False"));
    assert!(
        DevelopSettings::from_settings(&map(&off))
            .0
            .transform
            .is_identity()
    );
    // Guided: its matrix is the identity until guides are drawn, which is
    // still not rendered; a drawn one is.
    let (s, missing) = DevelopSettings::from_settings(&map(&sidecar("5", RIGHT)));
    assert!(s.transform.upright_stored.is_none());
    assert!(
        missing.iter().any(|m| m.contains("Upright Guided")),
        "{missing:?}"
    );
    let mut guided = sidecar("5", RIGHT).to_vec();
    guided[4] = ("UprightTransform_5", BOTH);
    let (s, missing) = DevelopSettings::from_settings(&map(&guided));
    assert!(missing.is_empty(), "{missing:?}");
    assert!(moved(&render(&img, &linear(&guided)), 60, 40) && s.transform.upright_stored.is_some());
}

#[test]
fn crop_composes_with_lens_geometry() {
    let img = camera(240, 160, ramp);
    let lens = [("LensManualDistortionAmount", "40")];
    let full = render(&img, &linear(&lens));
    let mut cropped = lens.to_vec();
    cropped.extend([
        ("HasCrop", "True"),
        ("CropLeft", "0.5"),
        ("CropTop", "0.25"),
        ("CropRight", "1"),
        ("CropBottom", "0.75"),
    ]);
    let out = render(&img, &linear(&cropped));
    assert_eq!((out.width, out.height), (120, 80));
    // The same lens-corrected pixels, with the same blank fill.
    for y in 0..80 {
        for x in 0..120 {
            let a = &out.rgb[(y * 120 + x) * 3..][..3];
            let b = &full.rgb[((y + 40) * 240 + x + 120) * 3..][..3];
            assert_eq!(a, b, "({x},{y})");
        }
    }
}

#[test]
fn straighten_levels_a_tilted_horizon() {
    // A horizon tilted by `tilt` degrees: dark above, light below, along
    // the line through the centre. Straightening by the matching angle
    // makes it level: every output row is (nearly) uniform.
    let (w, h) = (300, 200);
    let tilt: f64 = 6.0;
    let (sin, cos) = (crate::crop::ANGLE_SIGN * tilt).to_radians().sin_cos();
    let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
    let img = camera(w, h, |x, y| {
        // Distance below the horizon line, which runs along (cos, sin).
        let (dx, dy) = (x as f64 - cx, y as f64 - cy);
        let d = -dx * sin + dy * cos;
        let v = (0.5 + 0.4 * (d / 6.0).tanh()) as f32;
        [v; 3]
    });
    let row_spread = |img: &Image| -> f32 {
        (img.height / 4..img.height * 3 / 4)
            .map(|y| {
                let row: Vec<f32> = (img.width / 8..img.width * 7 / 8)
                    .map(|x| img.rgb[(y * img.width + x) * 3 + 1])
                    .collect();
                let lo = row.iter().cloned().fold(f32::MAX, f32::min);
                let hi = row.iter().cloned().fold(f32::MIN, f32::max);
                hi - lo
            })
            .fold(0.0, f32::max)
    };
    let tilted = render(&img, &linear(&[]));
    assert!(row_spread(&tilted) > 0.5, "the horizon is tilted");
    let angle = format!("{tilt}");
    let s = linear(&[
        ("HasCrop", "True"),
        ("CropLeft", "0.2"),
        ("CropTop", "0.2"),
        ("CropRight", "0.8"),
        ("CropBottom", "0.8"),
        ("CropAngle", angle.as_str()),
    ]);
    let level = render(&img, &s);
    assert!(row_spread(&level) < 0.02, "{}", row_spread(&level));
    // The opposite angle doubles the tilt instead.
    let angle = format!("{}", -tilt);
    let s = linear(&[
        ("HasCrop", "True"),
        ("CropLeft", "0.2"),
        ("CropTop", "0.2"),
        ("CropRight", "0.8"),
        ("CropBottom", "0.8"),
        ("CropAngle", angle.as_str()),
    ]);
    assert!(row_spread(&render(&img, &s)) > 0.5);
}

#[test]
fn post_crop_vignette_is_centred_on_the_crop() {
    let img = camera(300, 200, |_, _| [0.5; 3]);
    // An off-centre crop: the left third of the frame.
    let s = linear(&[
        ("HasCrop", "True"),
        ("CropLeft", "0"),
        ("CropTop", "0.25"),
        ("CropRight", "0.4"),
        ("CropBottom", "0.75"),
        ("PostCropVignetteAmount", "-80"),
    ]);
    let out = render(&img, &s);
    assert_eq!((out.width, out.height), (120, 100));
    let at = |x: usize, y: usize| out.rgb[(y * out.width + x) * 3 + 1];
    let (w, h) = (out.width, out.height);
    let centre = at(w / 2, h / 2);
    assert!(
        (centre - 0.5).abs() < 1e-3,
        "crop centre untouched: {centre}"
    );
    // All four corners of the crop are darkened alike.
    let corners = [at(0, 0), at(w - 1, 0), at(0, h - 1), at(w - 1, h - 1)];
    for c in corners {
        assert!(c < 0.4, "{corners:?}");
        assert!((c - corners[0]).abs() < 1e-3, "{corners:?}");
    }
    // Left/right symmetric about the crop's centre, not the frame's.
    for x in 0..w / 2 {
        let (l, r) = (at(x, h / 2), at(w - 1 - x, h / 2));
        assert!((l - r).abs() < 1e-3, "x={x}: {l} vs {r}");
    }
}

#[test]
fn settings_parse_and_report() {
    let mut map = BTreeMap::new();
    map.insert("WhiteBalance".to_string(), Value::Text("Custom".into()));
    map.insert("Temperature".to_string(), Value::Text("5500".into()));
    map.insert("Tint".to_string(), Value::Text("+10".into()));
    map.insert("Exposure2012".to_string(), Value::Text("+0.5".into()));
    map.insert("HighlightRecovery".to_string(), Value::Text("10".into()));
    map.insert("Name".to_string(), Value::Text("x".into()));
    let (s, missing) = DevelopSettings::from_settings(&map);
    assert_eq!(
        s.white_balance,
        WhiteBalance::Custom {
            temperature: 5500.0,
            tint: Some(10.0)
        }
    );
    assert_eq!(s.exposure_ev, 0.5);
    assert_eq!(missing.len(), 1);
    assert!(missing[0].starts_with("HighlightRecovery ("), "{missing:?}");
}

#[test]
fn the_negative_metering_box_parses_and_defaults_to_the_whole_crop() {
    let (s, _) = DevelopSettings::from_settings(&map(&[("amb:NegativeConvert", "True")]));
    assert_eq!(s.negative.meter, [0.0, 0.0, 1.0, 1.0]);
    let (s, missing) = DevelopSettings::from_settings(&map(&[
        ("amb:NegativeConvert", "True"),
        ("amb:NegativeMeterLeft", "0.1"),
        ("amb:NegativeMeterTop", "0.2"),
        ("amb:NegativeMeterRight", "0.8"),
        ("amb:NegativeMeterBottom", "0.9"),
    ]));
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!(s.negative.meter, [0.1, 0.2, 0.8, 0.9]);
}

/// Scene-linear values from black to well over white, in every channel mix.
fn probe_image() -> Image {
    let rgb: Vec<f32> = (0..600)
        .flat_map(|i| {
            let v = i as f32 / 100.0;
            [v, v * 0.6 + 0.01, (v * 0.3).sin().abs() * v]
        })
        .collect();
    Image {
        width: 600,
        height: 1,
        rgb,
    }
}

#[test]
fn a_lut_roll_off_and_profile_tables_are_plan_steps() {
    use crate::plan::{Step, plan};
    use crate::profile::{Dcp, tests::sample};
    let dir = std::env::temp_dir().join(format!("amb-plan-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("warm.cube");
    let mut text = String::from("LUT_3D_SIZE 2\n");
    for i in 0..8 {
        let (r, g, b) = ((i & 1) as f32, ((i >> 1) & 1) as f32, (i >> 2) as f32);
        text += &format!("{} {} {}\n", 0.05 + r * 0.9, g * 0.97, 0.1 + b * 0.8);
    }
    std::fs::write(&path, text).unwrap();
    // A look table that turns hues, saturates and darkens a little.
    let table: Vec<f64> = (0..8).flat_map(|_| [20.0, 1.2, 0.8]).collect();
    let dcp = Dcp::parse(&sample(vec![
        (50981, 4, vec![2.0, 2.0, 2.0], None),
        (50982, 11, table, None),
    ]))
    .unwrap();
    let img = busy(32, 24);
    let mut s = linear(&[
        ("amb:LUT", path.to_str().unwrap()),
        ("amb:LUTAmount", "60"),
        ("amb:HighlightRolloff", "70"),
        ("ShadowTint", "20"),
    ]);
    s.camera_profile = Some(std::sync::Arc::new(dcp));
    s.exposure_ev = 0.4;
    let p = plan(&img, &s).unwrap();
    let names: Vec<String> = p.steps.iter().map(|st| format!("{st:?}")).collect();
    let cpu = |st: &Step| matches!(st, Step::Cpu { name, .. } if ["LUT", "camera profile", "highlight roll-off"].contains(name));
    assert!(!p.steps.iter().any(cpu), "{names:?}");

    let mut found = 0;
    for step in &p.steps {
        match step {
            Step::Lut(l) => {
                found += 1;
                // Bit for bit what the engine's stage gives.
                let (mut a, mut b) = (probe_image(), probe_image());
                l.apply_cpu(&mut a);
                apply_lut(&mut b, s.lut.as_ref().unwrap());
                assert_eq!(a.rgb, b.rgb);
                assert_ne!(a.rgb, probe_image().rgb);
                assert_eq!((l.tables.size_3d, l.tables.three_d.len()), (2, 24));
                assert_eq!(l.amount, 0.6);
            }
            Step::Rolloff { amount } => {
                found += 1;
                assert_eq!(*amount, 70.0);
                assert!(crate::rolloff::numbers(*amount).is_some());
            }
            Step::ProfileTables(t) => {
                found += 1;
                assert!(t.hue_sat_map.is_none() && t.look_table.is_some());
                assert!(t.shadow_tint.is_some());
                let (mut a, mut b) = (probe_image(), probe_image());
                t.apply_cpu(&mut a);
                // The same by hand, in the order the CPU pipeline had.
                let look = t.look_table.as_ref().unwrap();
                for o in b.rgb.chunks_mut(3) {
                    o.iter_mut().for_each(|v| *v *= t.gain_before_look);
                    look.apply(o);
                    o.iter_mut().for_each(|v| *v *= t.gain_after_look);
                    let (stops, end) = t.shadow_tint.unwrap();
                    crate::primaries::tint_shadows(o, stops, end);
                }
                assert_eq!(a.rgb, b.rgb);
                assert_ne!(a.rgb, probe_image().rgb);
            }
            _ => {}
        }
    }
    assert_eq!(found, 3, "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn defringe_the_profile_curve_and_lens_edges_are_plan_steps() {
    use crate::plan::{Step, plan};
    use crate::profile::{Dcp, tests::sample};
    let dcp = Dcp::parse(&sample(vec![(
        50940,
        11,
        vec![0.0, 0.0, 0.18, 0.5, 1.0, 1.0],
        None,
    )]))
    .unwrap();
    let img = busy(32, 24);
    let mut s = linear(&[
        ("DefringePurpleAmount", "10"),
        ("amb:DefringeAuto", "True"),
        ("LensManualDistortionAmount", "60"),
    ]);
    s.base_look = BaseLook::Default;
    s.camera_profile = Some(std::sync::Arc::new(dcp));
    let p = plan(&img, &s).unwrap();
    let names: Vec<String> = p.steps.iter().map(|st| format!("{st:?}")).collect();
    let cpu = |st: &Step| {
        matches!(st, Step::Cpu { name, .. }
            if ["defringe", "profile tone curve", "lens edges"].contains(name))
    };
    assert!(!p.steps.iter().any(cpu), "{names:?}");

    let mut found = 0;
    for step in &p.steps {
        match step {
            Step::Defringe(d) => {
                found += 1;
                assert!(d.manual && d.auto && d.radius >= 1);
                // Bit for bit the engine's own Defringe.
                let (mut a, mut b) = (probe_image(), probe_image());
                d.apply_cpu(&mut a);
                let tile = crate::buffer::Tile::whole(a.width, a.height);
                let k = crate::lens::DEFAULT_STRENGTHS;
                crate::lens::apply_defringe_in(&mut b, &s.lens.defringe, &k, &tile);
                assert_eq!(a.rgb, b.rgb);
            }
            Step::ProfileCurve(c) => {
                found += 1;
                let (mut a, mut b) = (probe_image(), probe_image());
                c.apply_image(&mut a.rgb);
                for p in b.rgb.chunks_mut(3) {
                    let o = c.apply_rgb([p[0], p[1], p[2]]);
                    p.copy_from_slice(&o);
                }
                assert_eq!(a.rgb, b.rgb);
                assert_ne!(a.rgb, probe_image().rgb);
                assert_eq!(c.table().len(), 4096);
            }
            Step::BlankFill(f) => {
                found += 1;
                assert_eq!(f.blank.len(), p.width * p.height);
                assert!(f.blank.iter().any(|b| *b));
                assert_eq!(f.value(), crate::lens::DEFAULT_STRENGTHS.blank_fill as f32);
            }
            _ => {}
        }
    }
    assert_eq!(found, 3, "{names:?}");
}

#[test]
fn a_master_stops_after_stage_2() {
    let img = busy(64, 48);
    let flat = DevelopSettings {
        exposure_ev: 0.5,
        ..Default::default()
    };
    // Everything after stage 2 (tone, colour, detail, effects) is left out.
    let finished = DevelopSettings {
        tone: ToneControls {
            contrast: 40.0,
            ..flat.tone
        },
        vignette: Vignette {
            amount: -50.0,
            ..flat.vignette
        },
        ..flat.clone()
    };
    let (a, b) = (render_master(&img, &flat), render_master(&img, &finished));
    assert_eq!(a.rgb, b.rgb);
    assert_ne!(render(&img, &finished).rgb, b.rgb);
    // What stage 1 does is in it.
    let darker = DevelopSettings {
        exposure_ev: -0.5,
        ..flat.clone()
    };
    assert_ne!(render_master(&img, &darker).rgb, a.rgb);
    // And it is the image `measure_only` stops at.
    let pass = Pass {
        measure_only: true,
        ..Pass::default()
    };
    assert_eq!(develop(&img, &flat, pass).0.rgb, a.rgb);
}

/// A uniform grey scene lit by a vignetted light, and the profile of that light.
fn vignetted_scan(
    w: usize,
    h: usize,
) -> (CameraImage, std::sync::Arc<crate::flat_field::FlatField>) {
    let light = crate::flat_field::tests::vignetted(w, h, 0.6);
    let f = crate::flat_field::FlatField::from_image(&light, w, h).expect("a good shot");
    let mut img = camera(w, h, |_, _| [0.0; 3]);
    img.rgb = light;
    (img, std::sync::Arc::new(f))
}

#[test]
fn a_flat_field_evens_out_a_vignetted_scan() {
    let (img, f) = vignetted_scan(300, 200);
    let spread = |s: &DevelopSettings| {
        let out = render(&img, s);
        let v: Vec<f32> = out.rgb.iter().skip(1).step_by(3).copied().collect();
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), &x| (l.min(x), h.max(x)));
        (hi - lo) / hi
    };
    let s = DevelopSettings {
        flat_field: Some(f),
        ..Default::default()
    };
    assert!(spread(&DevelopSettings::default()) > 0.1);
    assert!(spread(&s) < 0.01, "{}", spread(&s));
}

#[test]
fn a_partly_set_group_of_settings_is_reported() {
    for (pairs, name) in [
        (vec![("amb:FilmBaseRed", "0.8")], "amb:FilmBase"),
        (
            vec![
                ("amb:NegativeDensityLowRed", "0.1"),
                ("amb:NegativeDensityLowBlue", "0.1"),
            ],
            "amb:NegativeDensityLow",
        ),
        (
            vec![("amb:NegativeDensityHighGreen", "1.1")],
            "amb:NegativeDensityHigh",
        ),
        (
            vec![("amb:NegativeCrossoverRed", "0.1 0.2 x")],
            "amb:NegativeCrossoverRed",
        ),
    ] {
        let (_, notes) = DevelopSettings::from_settings(&map(&pairs));
        let hit: Vec<_> = notes.iter().filter(|n| n.starts_with(name)).collect();
        assert_eq!(hit.len(), 1, "{pairs:?}: {notes:?}");
    }
    let whole = [
        ("amb:FilmBaseRed", "0.8"),
        ("amb:FilmBaseGreen", "0.6"),
        ("amb:FilmBaseBlue", "0.4"),
        ("amb:NegativeCrossoverRed", "0.1 0.2 0.3"),
    ];
    let (_, notes) = DevelopSettings::from_settings(&map(&whole));
    assert!(
        !notes
            .iter()
            .any(|n| n.starts_with("amb:FilmBase") || n.starts_with("amb:NegativeCross")),
        "{notes:?}"
    );
}

#[test]
fn a_lut_or_flat_field_that_is_not_a_file_is_reported_at_once() {
    let dir = std::env::temp_dir().display().to_string();
    let mut paths = vec![dir.as_str()];
    if cfg!(unix) {
        paths.push("/dev/zero");
    }
    for path in paths {
        for tag in ["amb:LUT", "amb:FlatField"] {
            let (s, notes) = DevelopSettings::from_settings(&map(&[(tag, path)]));
            assert!(
                notes.iter().any(|n| n.starts_with(&format!("{tag} ("))),
                "{tag}={path}: {notes:?}"
            );
            assert!(s.lut.is_none() && s.flat_field.is_none(), "{tag}={path}");
        }
    }
}

#[test]
fn a_negative_readout_reads_the_flat_fielded_scan() {
    let (img, f) = vignetted_scan(300, 200);
    let mut s = DevelopSettings {
        flat_field: Some(f),
        ..Default::default()
    };
    s.negative.enabled = true;
    let at = |p: [f64; 2]| {
        negative_readout(&img, &s, Some(p))
            .and_then(|r| r.probe)
            .expect("a probe")
            .density
    };
    // An even scene once its light is divided out: corner and centre agree.
    let (corner, centre) = (at([0.02, 0.02]), at([0.5, 0.5]));
    for c in 0..3 {
        assert!(
            (corner[c] - centre[c]).abs() < 0.02,
            "{corner:?} {centre:?}"
        );
    }
}

#[test]
fn region_with_a_flat_field_matches() {
    let (mut img, f) = vignetted_scan(640, 480);
    // Texture on top, so a wrong offset would show.
    for (i, v) in img.rgb.iter_mut().enumerate() {
        *v *= 0.9 + 0.1 * (((i / 3) % 17) as f32 / 17.0);
    }
    let s = edit(
        &[
            ("HasCrop", "True"),
            ("CropLeft", "0.05"),
            ("CropTop", "0.05"),
            ("CropRight", "0.95"),
            ("CropBottom", "0.95"),
        ],
        &[],
    );
    let s = DevelopSettings {
        flat_field: Some(f),
        ..s
    };
    let (max, _) = region_error(&img, &s, WINDOW);
    assert!(max < 1e-4, "{max}");
}

// Numbers from a sidecar are finite and inside their range when the engine uses them.
fn rendered_from(pairs: &[(&str, &str)]) -> ProPhotoImage {
    let (s, _) = DevelopSettings::from_settings(&map(pairs));
    render(&busy(64, 48), &s)
}

#[test]
fn a_crop_from_a_sidecar_stays_inside_the_photo() {
    let out = rendered_from(&[
        ("HasCrop", "True"),
        ("CropRight", "1e6"),
        ("CropLeft", "-5"),
    ]);
    assert!(
        out.width <= 64 && out.height <= 48,
        "{}x{}",
        out.width,
        out.height
    );
}

#[test]
fn odd_white_balance_and_curve_numbers_render_finite() {
    for pairs in [
        vec![("WhiteBalance", "Custom"), ("Temperature", "0")],
        vec![("WhiteBalance", "Custom"), ("Temperature", "nan")],
        vec![
            ("DefringePurpleAmount", "1e9"),
            ("DefringeGreenAmount", "1e9"),
        ],
    ] {
        let out = rendered_from(&pairs);
        assert!(out.rgb.iter().all(|v| v.is_finite()), "{pairs:?}");
    }
    let mut m = map(&[]);
    m.insert(
        "ToneCurvePV2012".into(),
        Value::Seq(
            ["0, 0", "nan, 100", "255, 255"]
                .map(|p| Value::Text(p.into()))
                .to_vec(),
        ),
    );
    let (s, _) = DevelopSettings::from_settings(&m);
    let out = render(&busy(64, 48), &s);
    assert!(out.rgb.iter().all(|v| v.is_finite()));
}

#[test]
fn colour_probes_on_a_flat_fielded_scan_read_the_corrected_pixels() {
    // The probes must see the same pixels whether the flat field is applied
    // by each of them or once before: measure on a scan corrected by hand.
    let (mut img, f) = vignetted_scan(320, 240);
    for (i, v) in img.rgb.iter_mut().enumerate() {
        *v *= 0.9 + 0.1 * (((i / 3) % 17) as f32 / 17.0);
    }
    let text = |v: &str| Value::Text(v.into());
    let st = |pairs: &[(&str, Value)]| {
        Value::Struct(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    };
    let mask = st(&[
        ("What", text("Correction")),
        ("CorrectionAmount", text("1")),
        ("CorrectionActive", text("true")),
        ("LocalExposure2012", text("0.3")),
        (
            "CorrectionMasks",
            Value::Seq(vec![st(&[
                ("What", text("Mask/RangeMask")),
                ("MaskBlendMode", text("0")),
                ("MaskValue", text("1")),
                (
                    "CorrectionRangeMask",
                    st(&[
                        ("Version", text("3")),
                        ("Type", text("1")),
                        ("ColorAmount", text("0.6")),
                        ("amb:ColorSamples", Value::Seq(vec![text("0.2 0.8")])),
                    ]),
                ),
            ])]),
        ),
    ]);
    let s = edit(
        &[],
        &[("MaskGroupBasedCorrections", Value::Seq(vec![mask]))],
    );
    assert!(s.masks.has_colour_range());
    let with_flat = DevelopSettings {
        flat_field: Some(f.clone()),
        ..s.clone()
    };
    let mut fixed = img.clone();
    f.apply(&mut fixed.rgb, img.width, img.height);
    let a = measure_globals(&img, &img, &with_flat);
    let b = measure_globals(&fixed, &fixed, &s);
    assert!(a.colour_targets.iter().flatten().count() > 0);
    assert_eq!(
        format!("{:?}", a.colour_targets),
        format!("{:?}", b.colour_targets)
    );
}

/// Time a flat-fielded render and a colour-range measure on a 24 MP scan:
/// `cargo test --release -p amb-engine flat_field_24mp_timing -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn flat_field_24mp_timing() {
    let (w, h) = (6000, 4000);
    let (img, f) = vignetted_scan(w, h);
    let s = DevelopSettings {
        flat_field: Some(f),
        ..Default::default()
    };
    let t = std::time::Instant::now();
    let stage = camera_stage(&img, &s, &Pass::default());
    eprintln!("flat-field camera_stage 24MP: {:?}", t.elapsed());
    drop(stage);
}
