// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the open photo.

use super::render::to_srgb8;
use super::*;
use crate::preset_files::*;

#[test]
fn photo_sidecars_are_not_presets() {
    let dir = std::env::temp_dir().join(format!(
        "amb-gui-sidecars-not-presets-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("Look")).unwrap();
    let packet = |name: &str| {
        amb_presets::xmp_writer::write_packet(
            &[
                (
                    "Name".to_string(),
                    Value::Alt(vec![("x-default".into(), name.into())]),
                ),
                ("Exposure2012".to_string(), Value::Number(0.5)),
            ]
            .into_iter()
            .collect(),
            amb_presets::is_signed_tag,
        )
    };
    std::fs::write(dir.join("Look/Warm.xmp"), packet("Warm")).unwrap();
    std::fs::write(dir.join("Look/IMG_1.NEF"), b"x").unwrap();
    std::fs::write(dir.join("Look/IMG_1.xmp"), packet("")).unwrap();
    std::fs::write(dir.join("Look/IMG_1.copy-2.xmp"), packet("")).unwrap();
    // A JPEG's sidecar keeps the photo's whole name.
    std::fs::write(dir.join("Look/DSCF9692.JPG"), b"x").unwrap();
    std::fs::write(dir.join("Look/DSCF9692.JPG.xmp"), packet("")).unwrap();
    let found: Vec<String> = scan_presets(std::slice::from_ref(&dir), None)
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(found, ["Warm"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn edit_copies_are_named_like_lightrooms() {
    let dir = std::env::temp_dir().join(format!("amb-gui-editin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let raw = dir.join("IMG_0001.NEF");
    std::fs::write(&raw, b"x").unwrap();
    assert_eq!(edit_copy_path(&raw), dir.join("IMG_0001-Edit.tif"));
    std::fs::write(dir.join("IMG_0001-Edit.tif"), b"x").unwrap();
    assert_eq!(edit_copy_path(&raw), dir.join("IMG_0001-Edit-2.tif"));
    // A virtual copy's goes next to its photo, by the photo's name.
    let copy = dir.join("IMG_0001.copy-2.xmp");
    std::fs::write(&copy, "<x/>").unwrap();
    assert_eq!(edit_copy_path(&copy), dir.join("IMG_0001-Edit-2.tif"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A synthetic DNG in its own file: tests run in parallel, and two of them
/// writing the same path would read each other's half-written file.
fn synthetic(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static TIDY: std::sync::Once = std::sync::Once::new();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // One folder for every run; files from runs over an hour ago go, so
    // it doesn't grow with each `cargo test`.
    let dir = std::env::temp_dir().join("amb-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    TIDY.call_once(|| {
        let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < hour_ago)
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    });
    let path = dir.join(format!("{name}-{}-{n}.dng", std::process::id()));
    amb_testkit::dng::write(
        &path,
        &amb_testkit::patterns::generate(name).unwrap(),
        &Default::default(),
    )
    .unwrap();
    // A process with the same id may have left a sidecar here.
    let _ = std::fs::remove_file(sidecar_path(&path));
    path
}

#[test]
fn open_edit_preview_undo_save_export() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let info = s.info();
    assert_eq!((info.width, info.height), (1368, 920));
    assert!(!info.sidecar_loaded);

    let base = s.preview(512, &BTreeMap::new(), false, false, &lens);
    // Integer area averaging: the long edge is at most 512 (here 1368 / 3).
    assert_eq!(base.width, 456);
    assert_eq!(
        base.histogram[1].iter().sum::<u32>() as usize,
        base.width * base.height
    );
    assert_eq!(&base.jpeg.as_ref().unwrap()[..2], &[0xFF, 0xD8]);

    // A drag override brightens without touching history.
    let over = BTreeMap::from([("Exposure2012".to_string(), Value::Number(1.0))]);
    let bright = s.preview(512, &over, false, false, &lens);
    let mean = |p: &Preview| {
        p.histogram[1]
            .iter()
            .enumerate()
            .map(|(i, n)| i as f64 * f64::from(*n))
            .sum::<f64>()
            / (p.width * p.height) as f64
    };
    assert!(mean(&bright) > mean(&base) + 10.0);
    assert!(!s.state_info().can_undo);

    // A crop renders a crop-sized preview; the photo info stays uncropped.
    let crop = BTreeMap::from([
        ("HasCrop".to_string(), Value::Bool(true)),
        ("CropLeft".to_string(), Value::Number(0.25)),
        ("CropRight".to_string(), Value::Number(0.75)),
        ("CropAngle".to_string(), Value::Number(2.0)),
    ]);
    let cropped = s.preview(512, &crop, false, false, &lens);
    // About half the photo's width, rendered from a larger source so the
    // crop still fills about `max_edge` (integer downscale: 1368 / 2).
    assert!((300..=512).contains(&cropped.width), "{}", cropped.width);
    assert!(cropped.height > cropped.width, "{}", cropped.height);
    assert_eq!((s.info().width, s.info().height), (1368, 920));

    // Committing a command is undoable.
    s.execute(
        &[Command::SetParam {
            name: "Exposure2012".into(),
            value: serde_json::json!(1.0),
        }],
        None,
    )
    .unwrap();
    let info = s.state_info();
    assert!(info.can_undo && info.settings["Exposure2012"] == serde_json::json!(1.0));
    s.execute(&[Command::Undo], None).unwrap();
    assert!(s.state.settings().is_empty());
    s.execute(&[Command::Redo], None).unwrap();

    // "Before" ignores the edits.
    let before = s.preview(512, &BTreeMap::new(), true, false, &lens);
    assert!((mean(&before) - mean(&base)).abs() < 0.5);

    let saved = s.save_sidecar().unwrap();
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("crs:Exposure2012=\"+1\""), "{text}");
    let reopened = Session::open(&path).unwrap();
    assert!(reopened.info().sidecar_loaded);
    // Exposure, and the process version every saved edit names.
    assert_eq!(reopened.state.settings().len(), 2);

    let out = path.with_extension("jpg");
    let mut settings = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
    settings.resize = amb_export::Resize::LongEdge(800);
    let report = s.export(&out, &settings, &lens).unwrap();
    assert_eq!(report.width, 800);
}

#[test]
fn region_pick_white_and_clipping() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let r = s.region(0.5, 0.5, 300, 200, false, false, &lens);
    assert_eq!((r.width, r.height), (300, 200));
    assert_eq!((r.full_width, r.full_height), (1368, 920));
    assert_eq!((r.x, r.y), (684 - 150, 460 - 100));
    // A corner request is clamped inside the image.
    let c = s.region(0.0, 1.0, 300, 200, false, true, &lens);
    assert_eq!((c.x, c.y), (0, 920 - 200));
    // Picking the light grey patch (row 4, second patch) gives D50: ~5000 K, and a tint
    // near +10 because D50 sits above the Planckian locus (Lightroom shows the same).
    let (patch, gap) = (200.0, 24.0);
    let u = (gap + (patch + gap) + patch / 2.0) / 1368.0;
    let v = (gap + 3.0 * (patch + gap) + patch / 2.0) / 920.0;
    let [("Temperature", t), ("Tint", tint)] = s.pick_white(u, v).expect("grey patch") else {
        panic!("a raw picks Kelvin");
    };
    assert!(
        (4800.0..5300.0).contains(&t) && (5.0..15.0).contains(&tint),
        "{t} {tint}"
    );
    let ctx = s.feedback_context(true);
    assert!(ctx.contains("Camera:") && ctx.contains("Settings:"));
}

#[test]
fn a_point_and_the_negative_readout_follow_the_stored_orientation() {
    let path = synthetic("colorchecker");
    let mut s = Session::open(&path).unwrap();
    assert!(
        s.negative_readout(None).is_none(),
        "no readout with the conversion off"
    );
    // Seen turned a quarter clockwise: the shown top-right corner is the stored top-left.
    Arc::make_mut(&mut s.full).metadata.orientation = 6;
    assert_eq!(s.point_stored([1.0, 0.0]), Some([0.0, 0.0]));
    assert!(s.point_stored([f64::NAN, 0.0]).is_none());
    s.execute(
        &[Command::SetParam {
            name: "amb:NegativeConvert".into(),
            value: true.into(),
        }],
        None,
    )
    .unwrap();
    let r = s
        .negative_readout(Some([0.5, 0.5]))
        .expect("the conversion is on");
    assert!(r.probe.is_some_and(|p| p.zone <= 10));
    assert!((0.0..=1.0).contains(&r.stats.clipped));
}

#[test]
fn the_metering_box_is_kept_in_the_stored_orientation() {
    let path = synthetic("colorchecker");
    let mut s = Session::open(&path).unwrap();
    assert_eq!(s.meter_box_shown(), [0.0, 0.0, 1.0, 1.0], "the whole crop");
    // Seen turned a quarter clockwise: the top half as shown is the stored left half.
    Arc::make_mut(&mut s.full).metadata.orientation = 6;
    let stored = s.meter_box_stored([1.0, 0.5, 0.0, 0.0]).expect("a big box");
    assert_eq!(stored, [0.0, 0.0, 0.5, 1.0]);
    let edit: Vec<_> = ["Left", "Top", "Right", "Bottom"]
        .iter()
        .zip(stored)
        .map(|(n, v)| Command::SetParam {
            name: format!("amb:NegativeMeter{n}"),
            value: v.into(),
        })
        .collect();
    s.execute(&edit, None).unwrap();
    assert_eq!(s.meter_box_shown(), [0.0, 0.0, 1.0, 0.5]);
    assert!(
        s.meter_box_stored([0.2, 0.2, 0.21, 0.9]).is_none(),
        "too thin"
    );
    assert!(s.meter_box_stored([f64::NAN, 0.0, 1.0, 1.0]).is_none());
}

#[test]
fn before_and_after_at_100_percent_keep_their_own_tiles() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let edit = Command::SetParam {
        name: "Exposure2012".into(),
        value: 1.0.into(),
    };
    s.execute(&[edit], None).unwrap();
    let done = |c: &Option<RegionCache>| {
        c.as_ref()
            .map_or(0, |c| c.done.iter().filter(|d| **d).count())
    };
    s.region(0.4, 0.4, 300, 200, false, false, &lens);
    let after = done(&s.region_cache);
    assert!(after > 0);
    // Side by side renders the same window before its edits: the after
    // tiles stay, so the next pan of the after half needs none again.
    s.region(0.4, 0.4, 300, 200, true, false, &lens);
    assert_eq!(done(&s.region_before), after);
    assert_eq!(done(&s.region_cache), after);
    s.forget_renders();
    assert!(s.region_cache.is_none() && s.region_before.is_none());
}

#[test]
fn region_tiles_match_the_full_render_in_any_orientation() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    for orientation in [1u16, 6, 3] {
        let mut s = Session::open(&path).unwrap();
        Arc::make_mut(&mut s.full).metadata.orientation = orientation;
        let set = |name: &str, v: f64| Command::SetParam {
            name: name.into(),
            value: v.into(),
        };
        let edit = [
            set("Clarity2012", 40.0),
            set("Shadows2012", 50.0),
            set("ColorNoiseReduction", 0.0),
        ];
        s.execute(&edit, None).unwrap();
        let settings = s.effective_settings(&BTreeMap::new(), false);
        let develop = s.develop(&settings, &lens);
        let full = to_srgb8(&amb_export::geometry::orient(
            &pipeline::render(&s.full, &develop),
            orientation,
        ));
        // A first crop, then a pan that needs new tiles.
        for (cx, cy) in [(0.3, 0.4), (0.6, 0.55)] {
            let r = s.region(cx, cy, 300, 200, false, false, &lens);
            let cache = s.region_cache.as_ref().unwrap();
            let worst = (r.y..r.y + r.height)
                .flat_map(|y| (r.x * 3..(r.x + r.width) * 3).map(move |i| y * r.full_width * 3 + i))
                .map(|i| cache.srgb[i].abs_diff(full[i]))
                .max()
                .unwrap();
            assert!(worst <= 1, "orientation {orientation}: {worst}");
        }
    }
}

#[test]
fn the_crop_tool_keeps_its_rectangle_on_a_photo_the_camera_cropped() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    Arc::make_mut(&mut s.full).shot.sensor = Some((1.0, 1.125));
    let (w, h) = (s.full.width as f64, s.full.height as f64);
    let rect = CropRect {
        cx: w / 2.0,
        cy: h / 2.0,
        width: w / 2.0,
        height: h / 2.0,
        angle: 0.0,
    };
    let cmds = s.crop_commands(&rect);
    s.execute(&cmds, Some("crop")).unwrap();
    let back = s.crop_state().rect;
    assert!((back.height - h / 2.0).abs() < 0.01, "{back:?}");
    // Stored as Lightroom does, on the whole sensor.
    let top = s.state.settings()["CropTop"].as_f64().unwrap();
    assert!((top - (0.5 - 0.25 / 1.125)).abs() < 1e-5, "{top}");
}

#[test]
fn crop_tool_round_trips_through_one_undo_step() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let none = s.crop_state();
    assert!(!none.enabled);
    assert_eq!(
        none.rect,
        CropRect {
            cx: 684.0,
            cy: 460.0,
            width: 1368.0,
            height: 920.0,
            angle: 0.0
        }
    );
    let rect = CropRect {
        cx: 700.0,
        cy: 450.0,
        width: 800.0,
        height: 500.0,
        angle: 4.5,
    };
    let cmds = s.crop_commands(&rect);
    assert_eq!(cmds.len(), 6);
    s.execute(&cmds, Some("crop")).unwrap();
    let info = s.state_info();
    assert_eq!(info.history, vec!["crop".to_string()]);
    let back = s.crop_state();
    assert!(back.enabled);
    for (a, b) in [
        (back.rect.cx, rect.cx),
        (back.rect.cy, rect.cy),
        (back.rect.width, rect.width),
        (back.rect.height, rect.height),
        (back.rect.angle, rect.angle),
    ] {
        assert!((a - b).abs() < 0.01, "{back:?} vs {rect:?}");
    }
    // The preview renders the crop's size; with `HasCrop` overridden off
    // (the crop tool's view) it shows the whole photo.
    let p = s.preview(1368, &BTreeMap::new(), false, false, &lens);
    assert_eq!((p.width, p.height), (800, 500));
    let off = BTreeMap::from([("HasCrop".to_string(), Value::Bool(false))]);
    let whole = s.preview(1368, &off, false, false, &lens);
    assert_eq!((whole.width, whole.height), (1368, 920));
    // The whole photo with no angle (the tool's Reset) turns the crop off.
    let reset = s.crop_commands(&none.rect);
    s.execute(&reset, Some("reset crop")).unwrap();
    assert!(!s.crop_state().enabled);
    assert!(!s.state.settings().contains_key("CropLeft"));
    s.execute(&[Command::Undo], None).unwrap();
    assert!(s.crop_state().enabled);
}

#[test]
fn rating_and_keywords_are_written_at_once_without_unsaved_edits() {
    use amb_protocol::sidecar::PhotoInfo;
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    assert_eq!(s.info, PhotoInfo::default());
    // An unsaved edit...
    s.execute(
        &[Command::SetParam {
            name: "Exposure2012".into(),
            value: serde_json::json!(1.0),
        }],
        None,
    )
    .unwrap();
    // ...is not written by rating the photo.
    let info = PhotoInfo {
        rating: Some(3),
        keywords: vec!["test".into()],
        label: Some("Red".into()),
        flag: Some(amb_protocol::sidecar::Flag::Pick),
        ..Default::default()
    };
    assert_eq!(s.set_info(&info).unwrap(), info);
    let on_disk = std::fs::read_to_string(&s.sidecar).unwrap();
    assert!(!on_disk.contains("Exposure2012"), "{on_disk}");
    // Saving the edit keeps the rating; reopening reads both.
    assert!(s.has_unsaved_edits());
    s.save_sidecar().unwrap();
    assert!(!s.has_unsaved_edits());
    let again = Session::open(&path).unwrap();
    assert_eq!(again.info, info);
    // Exposure, and the process version every saved edit names.
    assert_eq!(again.state.settings().len(), 2);
}

#[test]
fn saving_keeps_a_rating_another_program_wrote_after_open() {
    use amb_protocol::sidecar::{self, PhotoInfo};
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    let set = |v: f64| Command::SetParam {
        name: "Exposure2012".into(),
        value: serde_json::json!(v),
    };
    s.execute(&[set(1.0)], None).unwrap();
    s.save_sidecar().unwrap();
    // `amb tag --rating 5` while the photo is open.
    let on_disk = std::fs::read_to_string(&s.sidecar).ok();
    let info = PhotoInfo {
        rating: Some(5),
        ..Default::default()
    };
    let text = sidecar::with_info(on_disk.as_deref(), &info).unwrap();
    sidecar::write_atomic(&s.sidecar, &text).unwrap();
    // One more slider move, saved: the rating stays.
    s.execute(&[set(2.0)], None).unwrap();
    s.save_sidecar().unwrap();
    assert_eq!(Session::open(&path).unwrap().info.rating, Some(5));
}

#[test]
fn a_turn_written_by_another_app_turns_the_open_photo() {
    use amb_protocol::sidecar::{self, PhotoInfo};
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    let before = s.full.metadata.orientation;
    // `amb tag --rotate right` while the photo is open.
    let on_disk = std::fs::read_to_string(&s.sidecar).ok();
    let info = PhotoInfo {
        orientation: Some(6),
        ..Default::default()
    };
    let text = sidecar::with_info(on_disk.as_deref(), &info).unwrap();
    sidecar::write_atomic(&s.sidecar, &text).unwrap();
    s.reload_sidecar().unwrap();
    assert_ne!(before, 6);
    assert_eq!(s.full.metadata.orientation, 6);
}

#[test]
fn a_turned_photo_has_its_upright_found_again() {
    let path = synthetic("keystone");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let auto = BTreeMap::from([("PerspectiveUpright".to_string(), Value::Number(1.0))]);
    let before = s.develop(&auto, &lens).transform.upright.unwrap();
    s.info.orientation = Some(6);
    s.follow_orientation();
    let turned = s.develop(&auto, &lens).transform.upright.unwrap();
    // The facade leans back in the photo as stored; on its side it can't.
    assert!(before.alpha.to_degrees() > 5.0, "{before:?}");
    assert_ne!(before, turned);
}

#[test]
fn presets_are_found_with_names_and_groups() {
    let dir = std::env::temp_dir().join(format!("amb-gui-presets-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Warm")).unwrap();
    std::fs::write(
        dir.join("Warm/sunny.xmp"),
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:Temperature="6500" crs:Exposure2012="+0.3"/></rdf:RDF></x:xmpmeta>"#,
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "not a preset").unwrap();
    let found = scan_presets(std::slice::from_ref(&dir), None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "sunny");
    assert_eq!(found[0].group, "Warm");
}

#[test]
fn saves_a_preset_without_the_crop() {
    let dir = std::env::temp_dir().join(format!("amb-save-preset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut settings = BTreeMap::new();
    settings.insert("Exposure2012".to_string(), Value::Text("+0.50".into()));
    settings.insert("GrainAmount".to_string(), Value::Text("25".into()));
    settings.insert("CropTop".to_string(), Value::Text("0.1".into()));
    settings.insert("HasCrop".to_string(), Value::Text("True".into()));
    let path = save_preset(&dir, "Faded street", "", &settings, true, false).unwrap();
    assert!(
        path.ends_with("Yours/Faded street.xmp"),
        "{}",
        path.display()
    );
    let preset = amb_presets::Preset::from_path(&path).unwrap();
    assert_eq!(preset.name(), Some("Faded street"));
    assert!(preset.settings.contains_key("GrainAmount"));
    assert!(!preset.settings.contains_key("CropTop") && !preset.settings.contains_key("HasCrop"));
    // It shows up in the presets list, in its group.
    let found = scan_presets(std::slice::from_ref(&dir), None);
    assert_eq!(
        (found[0].name.as_str(), found[0].group.as_str()),
        ("Faded street", "Yours")
    );
    assert!(save_preset(&dir, " ", "", &settings, true, false).is_err());
    // The same name again is refused; the person can say replace.
    let again = save_preset(&dir, "Faded street", "", &settings, true, false);
    assert_eq!(
        again.unwrap_err(),
        format!("{EXISTS_START}Faded street{EXISTS_END}")
    );
    assert!(save_preset(&dir, "Faded street", "", &settings, true, true).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn peeking_shows_the_scan_without_touching_the_edit() {
    let path = synthetic("negative");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    s.execute(
        &[Command::SetParam {
            name: "amb:NegativeConvert".into(),
            value: true.into(),
        }],
        None,
    )
    .unwrap();
    let none = BTreeMap::new();
    let converted = s.preview(256, &none, false, false, &lens).jpeg;
    s.set_peek_negative(true);
    let settings = s.effective_settings(&none, false);
    assert_eq!(
        settings.get("amb:NegativeConvert"),
        Some(&Value::Bool(false))
    );
    // The edit itself still says converted; the preview is the scan.
    assert_eq!(
        s.state.settings().get("amb:NegativeConvert"),
        Some(&Value::Bool(true))
    );
    let peeked = s.preview(256, &none, false, false, &lens).jpeg;
    assert_ne!(converted, peeked);
    s.set_peek_negative(false);
    assert_eq!(s.preview(256, &none, false, false, &lens).jpeg, converted);
    // With the conversion off there is nothing to peek behind.
    s.execute(
        &[Command::SetParam {
            name: "amb:NegativeConvert".into(),
            value: false.into(),
        }],
        None,
    )
    .unwrap();
    s.set_peek_negative(true);
    assert_eq!(
        s.effective_settings(&none, false)
            .get("amb:NegativeConvert"),
        Some(&Value::Bool(false))
    );
}

/// One renderer: the open photo's export and the batch export's
/// `amb_ops::render::photo` give the same file for a photo and its sidecar.
#[test]
fn session_export_and_batch_render_agree() {
    let path = synthetic("edges");
    let mut state = DevelopState::new();
    for (name, value) in [
        ("Exposure2012", serde_json::json!(1.0)),
        ("LensProfileEnable", serde_json::json!(true)),
        ("PerspectiveUpright", serde_json::json!(1)),
    ] {
        state
            .execute(&Command::SetParam {
                name: name.into(),
                value,
            })
            .unwrap();
    }
    state.save(&sidecar_path(&path)).unwrap();
    let lens = LensSources::default();
    let mut settings = amb_export::ExportSettings::new(amb_export::Format::Png);
    settings.resize = amb_export::Resize::LongEdge(400);
    let (a, b) = (path.with_extension("a.png"), path.with_extension("b.png"));
    let mut s = Session::open(&path).unwrap();
    assert!(s.info().sidecar_loaded);
    s.export(&a, &settings, &lens).unwrap();
    let o = amb_ops::render::PhotoOptions::default();
    amb_ops::render::photo(&path, &b, &settings, &lens, &o).unwrap();
    assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap());
    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
}

/// Z1-264: the picture lacks an effect that failed, so the preview, the 100%
/// view and the export say which and why.
#[test]
fn an_effect_that_fails_is_said() {
    use amb_engine::plugin_effects::{Resolved, set_resolver};
    set_resolver(Arc::new(|_| {
        Ok(Resolved::Pixels(Arc::new(|_, _, _, _, _| {
            Err("no luck".into())
        })))
    }));
    let path = synthetic("edges");
    let mut s = Session::open(&path).unwrap();
    s.execute(
        &[Command::SetParam {
            name: "amb:Effects".into(),
            value: serde_json::json!(r#"[{"plugin":"fails"}]"#),
        }],
        None,
    )
    .unwrap();
    let lens = LensSources::default();
    let said = ["amb:Effects fails (no luck)".to_string()];
    let none = BTreeMap::new();
    assert_eq!(
        s.preview(400, &none, false, false, &lens).not_rendered,
        said
    );
    // The tiles kept from the first render say it again.
    for _ in 0..2 {
        let r = s.region(0.5, 0.5, 64, 64, false, false, &lens);
        assert_eq!(r.not_rendered, said);
    }
    let out = path.with_extension("fails.png");
    let settings = amb_export::ExportSettings::new(amb_export::Format::Png);
    assert_eq!(s.export(&out, &settings, &lens).unwrap().not_rendered, said);
    // The before/after page lacks it too (Z1-279).
    let page = path.with_extension("fails.html");
    let lines = s.compare_page(&page, 256, &lens).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(lines, [format!("{name}: {}", said[0])]);
    let _ = std::fs::remove_file(&page);
    // Before the edit there is no effect.
    assert!(
        s.preview(400, &none, true, false, &lens)
            .not_rendered
            .is_empty()
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn a_change_names_the_open_photo() {
    let open = Path::new("/photos/a.dng");
    assert!(same_photo(open, "/photos/a.dng"));
    assert!(!same_photo(open, "/photos/b.dng"));
}

/// Another writer (a second session on the same photo) runs `cmds` and saves.
fn other_writer(path: &Path, cmds: &[Command]) {
    let mut o = Session::open(path).unwrap();
    o.execute(cmds, None).unwrap();
    o.save_sidecar().unwrap();
}

fn snapshot_b() -> Command {
    Command::SaveSnapshot { name: "B".into() }
}

fn exposure(v: f64) -> Command {
    Command::SetParam {
        name: "Exposure2012".into(),
        value: serde_json::json!(v),
    }
}

#[test]
fn another_writers_snapshot_survives_a_reload_and_a_save() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    other_writer(&path, &[snapshot_b()]);
    s.reload_sidecar().unwrap();
    assert_eq!(s.state.snapshots().len(), 1);
    s.execute(&[exposure(0.5)], None).unwrap();
    s.save_sidecar().unwrap();
    let again = Session::open(&path).unwrap();
    assert_eq!(again.state.snapshots().len(), 1, "B kept by our Save");
}

#[test]
fn our_unsaved_snapshot_survives_a_reload() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    s.execute(
        &[Command::SaveSnapshot {
            name: "Mine".into(),
        }],
        None,
    )
    .unwrap();
    other_writer(&path, &[snapshot_b()]);
    s.reload_sidecar().unwrap();
    let names: Vec<_> = s.state.snapshots().iter().map(|x| x.name.clone()).collect();
    assert_eq!(names, ["B", "Mine"]);
    assert!(s.has_unsaved_edits(), "ours is not saved yet");
}

/// Z1-235 (review 29): a snapshot deleted here came back, and one of a name
/// theirs has too was gone, without a word.
#[test]
fn a_reload_keeps_what_was_done_to_snapshots_here() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    let make = |name: &str| Command::SaveSnapshot { name: name.into() };
    s.execute(&[exposure(0.5), make("A")], None).unwrap();
    s.save_sidecar().unwrap();
    other_writer(&path, &[exposure(0.7), snapshot_b()]);
    let delete = Command::DeleteSnapshot { name: "A".into() };
    s.execute(&[delete, exposure(0.9), make("B")], None)
        .unwrap();
    s.reload_sidecar().unwrap();
    let names = |s: &Session| -> Vec<_> {
        let all = s.state.snapshots().iter();
        all.map(|x| (x.name.clone(), x.settings["Exposure2012"].clone()))
            .collect()
    };
    let both = [("B", 0.7), ("B 2", 0.9)].map(|(n, v)| (n.to_string(), Value::Number(v)));
    assert_eq!(names(&s), both);
    s.save_sidecar().unwrap();
    assert_eq!(names(&Session::open(&path).unwrap()), both);
}

#[test]
fn a_reload_of_only_their_snapshot_leaves_nothing_unsaved() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    other_writer(&path, &[snapshot_b()]);
    s.reload_sidecar().unwrap();
    assert!(!s.has_unsaved_edits());
}

/// Z1-227 (review 29): Save wrote what it had in memory over their work.
#[test]
fn a_save_before_the_reload_keeps_what_another_writer_did() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    let contrast = Command::SetParam {
        name: "Contrast2012".into(),
        value: serde_json::json!(20.0),
    };
    other_writer(&path, &[snapshot_b(), exposure(0.7), contrast]);
    s.execute(&[exposure(0.5)], None).unwrap();
    s.save_sidecar().unwrap();
    let again = Session::open(&path).unwrap();
    assert_eq!(again.state.snapshots().len(), 1);
    let has = |name: &str| again.state.settings().get(name).and_then(Value::as_f64);
    assert_eq!(has("Contrast2012"), Some(20.0));
    assert_eq!(has("Exposure2012"), Some(0.5), "both changed it: the save");
    assert!(s.reload_sidecar().unwrap().is_some(), "the page is told");
    assert!(!s.has_unsaved_edits());
}

/// Another program's rating or keyword is no reason to drop unsaved edits.
#[test]
fn a_reload_keeps_unsaved_edits_that_only_we_made() {
    use amb_protocol::sidecar;
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    s.execute(&[exposure(0.5)], None).unwrap();
    let info = sidecar::PhotoInfo {
        keywords: vec!["theirs".into()],
        ..Default::default()
    };
    sidecar::write_atomic(&s.sidecar, &sidecar::with_info(None, &info).unwrap()).unwrap();
    assert_eq!(s.reload_sidecar(), Ok(Some(0)));
    assert!(s.state.settings().contains_key("Exposure2012"));
    assert!(s.has_unsaved_edits());
}

/// Z1-227 (review 29): rating the photo took their keyword off again.
#[test]
fn a_rating_keeps_a_keyword_another_writer_added() {
    use amb_protocol::sidecar::{self, PhotoInfo};
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    s.execute(&[exposure(0.5)], None).unwrap();
    let theirs = PhotoInfo {
        keywords: vec!["theirs".into()],
        ..Default::default()
    };
    let text = sidecar::with_info(None, &theirs).unwrap();
    sidecar::write_atomic(&s.sidecar, &text).unwrap();
    let rated = PhotoInfo {
        rating: Some(4),
        ..s.info.clone()
    };
    let now = s.set_info(&rated).unwrap();
    assert_eq!((now.rating, &now.keywords), (Some(4), &theirs.keywords));
    assert_eq!(Session::open(&path).unwrap().info, now);
    assert!(s.state.settings().contains_key("Exposure2012"), "unsaved");
}

#[test]
fn a_rating_save_adopts_a_develop_change_made_on_disk() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    other_writer(&path, &[exposure(0.7)]);
    let info = amb_protocol::sidecar::PhotoInfo {
        rating: Some(2),
        ..Default::default()
    };
    s.set_info(&info).unwrap();
    assert!(s.state.settings().contains_key("Exposure2012"), "adopted");
    let on_disk = std::fs::read_to_string(&s.sidecar).unwrap();
    assert!(on_disk.contains("Exposure2012"), "not written over");
    assert_eq!(Session::open(&path).unwrap().info.rating, Some(2));
}

#[test]
fn rating_a_dng_keeps_the_edit_it_holds_inside() {
    use amb_protocol::sidecar::{self, PhotoInfo};
    // A DNG as Lightroom writes it: the edit and three stars in the file's
    // own XMP packet, and no sidecar.
    let inside = PhotoInfo {
        rating: Some(3),
        ..Default::default()
    };
    let settings = BTreeMap::from([("Contrast2012".to_string(), Value::Number(20.0))]);
    let packet = sidecar::merge_with_info("", &settings, Some(&inside)).unwrap();
    let path = synthetic("ramp");
    amb_testkit::dng::write(
        &path,
        &amb_testkit::patterns::generate("ramp").unwrap(),
        &amb_testkit::dng::DngOptions {
            xmp: Some(&packet),
            ..Default::default()
        },
    )
    .unwrap();
    let mut s = Session::open(&path).unwrap();
    assert_eq!(s.info.rating, Some(3));
    let info = PhotoInfo {
        rating: Some(5),
        ..s.info.clone()
    };
    s.set_info(&info).unwrap();
    // The sidecar this made holds the photo's own edit too: made from
    // nothing, it would hide it from then on.
    let on_disk = std::fs::read_to_string(&s.sidecar).unwrap();
    assert!(on_disk.contains("Contrast2012"), "{on_disk}");
    let again = Session::open(&path).unwrap();
    assert_eq!(again.info.rating, Some(5));
    assert!(again.state.settings().contains_key("Contrast2012"));
}

#[test]
fn the_hundred_percent_view_of_a_tiny_photo_does_not_panic() {
    let dir = std::env::temp_dir().join("amb-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("tiny-{}.png", std::process::id()));
    image::RgbImage::from_pixel(10, 10, image::Rgb([90, 120, 150]))
        .save(&path)
        .unwrap();
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let r = s.region(0.5, 0.5, 300, 200, false, false, &lens);
    assert_eq!((r.width, r.height), (10, 10));
    let d = s.region_draft(0.5, 0.5, 300, 200, &BTreeMap::new(), &lens);
    assert_eq!((d.full_width, d.full_height), (10, 10));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn forgetting_the_lens_clears_what_a_download_makes_stale() {
    let path = synthetic("ramp");
    let mut s = Session::open(&path).unwrap();
    s.lens_cache = Some((None, None));
    s.upright_cache = Some((String::new(), None));
    s.forget_lens();
    assert!(s.lens_cache.is_none() && s.upright_cache.is_none());
}

#[test]
fn a_preview_picture_beside_a_preset_does_not_hide_it() {
    let dir = std::env::temp_dir().join(format!("amb-gui-preset-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let packet = |name: &str| {
        amb_presets::xmp_writer::write_packet(
            &[
                (
                    "Name".to_string(),
                    Value::Alt(vec![("x-default".into(), name.into())]),
                ),
                ("Exposure2012".to_string(), Value::Number(0.5)),
            ]
            .into_iter()
            .collect(),
            amb_presets::is_signed_tag,
        )
    };
    std::fs::write(dir.join("Moody 1.xmp"), packet("Moody")).unwrap();
    std::fs::write(dir.join("Moody 1.jpg"), b"x").unwrap();
    // A picture's own sidecar has no preset name: still not a preset.
    std::fs::write(dir.join("Beach.xmp"), packet("")).unwrap();
    std::fs::write(dir.join("Beach.jpg"), b"x").unwrap();
    let found: Vec<String> = scan_presets(std::slice::from_ref(&dir), None)
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(found, ["Moody"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mask_overlay_is_shown_but_not_in_the_histogram() {
    let path = synthetic("colorchecker");
    let lens = LensSources::default();
    let mut s = Session::open(&path).unwrap();
    let add: Command =
        serde_json::from_value(serde_json::json!({"cmd": "add_mask", "kind": "radial"})).unwrap();
    s.execute(&[add], None).unwrap();
    let none = BTreeMap::new();
    let plain = s.preview_masked(512, &none, false, false, &lens, None, None);
    let shown = s.preview_masked(512, &none, false, false, &lens, Some((0, false)), None);
    assert_eq!(shown.histogram, plain.histogram, "the red is not measured");
    assert_eq!(shown.vectorscope, plain.vectorscope);
    assert_ne!(shown.jpeg, plain.jpeg, "the red is shown");
    let line = s.preview_masked(512, &none, false, false, &lens, Some((0, true)), None);
    assert_eq!(line.histogram, plain.histogram);
    assert_ne!(line.jpeg, plain.jpeg, "the outline is shown");
    assert_ne!(line.jpeg, shown.jpeg, "the outline is not the tint");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_copy_of_the_pixels_is_still_the_same_photo() {
    let mut s = Session::open(&synthetic("ramp")).unwrap();
    let work = s.work();
    // What a render does to note the camera's crop factor while a job runs.
    Arc::make_mut(&mut s.full).shot.crop_factor = Some(1.5);
    assert!(s.is_work_of(&work));
}
