// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb render` end to end on copies of a synthetic DNG: how a batch names
//! its files, and the export options.

#[path = "common/launch.rs"]
mod launch;

use std::path::PathBuf;

struct Work {
    dir: PathBuf,
}

impl Work {
    fn new(name: &str) -> Work {
        let dir =
            std::env::temp_dir().join(format!("amb-cli-render-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let work = Work { dir };
        work.amb(&["testimage", "colorchecker", "a.dng"]);
        for n in ["b", "c"] {
            std::fs::copy(work.dir.join("a.dng"), work.dir.join(format!("{n}.dng"))).unwrap();
        }
        work
    }

    /// Run `amb` in the folder; stdout, or a panic with stderr.
    fn amb(&self, args: &[&str]) -> String {
        let out = launch::amb()
            .args(args)
            .current_dir(&self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join("config"))
            .env("XDG_DATA_HOME", self.dir.join("data"))
            .env("HOME", &self.dir)
            .env("APPDATA", self.dir.join("config"))
            .output()
            .expect("amb runs");
        assert!(
            out.status.success(),
            "amb {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn size(&self, file: &str) -> u64 {
        std::fs::metadata(self.dir.join(file)).unwrap().len()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_batch_names_each_photo_once() {
    let work = Work::new("batch");
    let out = work.amb(&[
        "render",
        "a.dng",
        "b.dng",
        "c.dng",
        "--out-dir",
        "out",
        "--name",
        "shot",
    ]);
    for n in ["shot.jpg", "shot-2.jpg", "shot-3.jpg"] {
        assert!(work.dir.join("out").join(n).exists(), "{n} missing");
    }
    for i in 1..=3 {
        assert!(out.contains(&format!("[{i}/3]")), "{out}");
    }
}

#[test]
fn a_batch_never_replaces_a_photo_it_did_not_make() {
    let work = Work::new("outdir");
    for d in ["a", "b"] {
        std::fs::create_dir_all(work.dir.join(d)).unwrap();
        work.amb(&["render", "a.dng", &format!("{d}/X.jpg")]);
    }
    let bytes = |f: &str| std::fs::read(work.dir.join(f)).unwrap();
    let original = bytes("b/X.jpg");
    work.amb(&["render", "a/X.jpg", "b/X.jpg", "--out-dir", "b"]);
    assert_eq!(bytes("b/X.jpg"), original);
    assert!(work.dir.join("b/X-2.jpg").exists());
    assert!(work.dir.join("b/X-3.jpg").exists());
    std::fs::remove_file(work.dir.join("b/X-2.jpg")).unwrap();
    std::fs::remove_file(work.dir.join("b/X-3.jpg")).unwrap();
    // Again and again: its own export is replaced, the photo never.
    for _ in 0..2 {
        work.amb(&["render", "a/X.jpg", "--out-dir", "b"]);
        assert_eq!(bytes("b/X.jpg"), original);
        assert!(work.dir.join("b/X-2.jpg").exists());
        assert!(!work.dir.join("b/X-3.jpg").exists());
    }
    // Another photo put under the export's name since is not its own.
    std::fs::write(work.dir.join("b/X-2.jpg"), b"another photo").unwrap();
    work.amb(&["render", "a/X.jpg", "--out-dir", "b"]);
    assert_eq!(bytes("b/X-2.jpg"), b"another photo");
    assert!(work.dir.join("b/X-3.jpg").exists());
    // A photo that has a smaller copy's name is not replaced by one.
    std::fs::create_dir_all(work.dir.join("c")).unwrap();
    std::fs::write(work.dir.join("c/a-small.jpg"), &original).unwrap();
    let small = [
        "render",
        "a.dng",
        "c/a-small.jpg",
        "--out-dir",
        "c",
        "--small-copy",
        "1M",
    ];
    for _ in 0..2 {
        work.amb(&small);
        assert_eq!(bytes("c/a-small.jpg"), original);
        assert!(work.dir.join("c/a-2-small.jpg").exists());
        assert!(!work.dir.join("c/a-3.jpg").exists());
    }
}

#[test]
fn export_options_shape_the_file() {
    let work = Work::new("options");
    work.amb(&["render", "a.dng", "edge.jpg", "--long-edge", "400"]);
    let (w, h) = image::image_dimensions(work.dir.join("edge.jpg")).unwrap();
    assert_eq!(w.max(h), 400);
    work.amb(&["render", "a.dng", "low.jpg", "--quality", "40"]);
    work.amb(&["render", "a.dng", "high.jpg", "--quality", "95"]);
    assert!(work.size("low.jpg") < work.size("high.jpg"));
}

/// The tags of a little-endian TIFF's first directory: (tag, type, count, value-or-offset).
fn tiff_tags(bytes: &[u8]) -> Vec<(u16, u16, u32, u32)> {
    assert_eq!(&bytes[..4], b"II*\0", "a little-endian TIFF");
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let ifd = u32_at(4) as usize;
    (0..u16_at(ifd) as usize)
        .map(|i| {
            let e = ifd + 2 + 12 * i;
            (u16_at(e), u16_at(e + 2), u32_at(e + 4), u32_at(e + 8))
        })
        .collect()
}

#[test]
fn a_master_is_a_16_bit_tiff_with_its_profile() {
    let work = Work::new("master");
    for curve in ["log", "linear"] {
        let name = format!("{curve}.tif");
        work.amb(&["render", "a.dng", &name, "--master", curve]);
        let bytes = std::fs::read(work.dir.join(&name)).unwrap();
        let tags = tiff_tags(&bytes);
        // BitsPerSample: three values, so the value is an offset to them.
        let bits = tags.iter().find(|t| t.0 == 258).expect("BitsPerSample");
        let at = bits.3 as usize;
        assert_eq!(u16::from_le_bytes([bytes[at], bytes[at + 1]]), 16);
        // The ICC profile: ProPhoto primaries, with its tone curve.
        let icc = tags.iter().find(|t| t.0 == 34675).expect("the ICC tag");
        let profile = &bytes[icc.3 as usize..(icc.3 + icc.2) as usize];
        assert_eq!(&profile[36..40], b"acsp");
    }
    // What a master doesn't take, and a name that isn't a TIFF, are said plainly.
    let refuse = |args: &[&str]| {
        let out = launch::amb()
            .args(args)
            .current_dir(&work.dir)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let resized = refuse(&[
        "render",
        "a.dng",
        "r.tif",
        "--master",
        "log",
        "--long-edge",
        "300",
    ]);
    assert!(resized.contains("A master is the whole photo"), "{resized}");
    let jpeg = refuse(&["render", "a.dng", "r.jpg", "--master", "log"]);
    assert!(jpeg.contains("16-bit TIFF"), "{jpeg}");
}

#[test]
fn render_never_writes_over_the_photo_it_reads() {
    let work = Work::new("own");
    work.amb(&["render", "a.dng", "p.tif"]);
    std::fs::create_dir(work.dir.join("sub")).unwrap();
    let before = std::fs::read(work.dir.join("p.tif")).unwrap();
    for (photo, out) in [
        ("p.tif", "p.tif"),
        ("p.tif", "./sub/../p.tif"),
        ("a.dng", "a.dng"),
    ] {
        let bytes = std::fs::read(work.dir.join(photo)).unwrap();
        let run = launch::amb()
            .args(["render", photo, out])
            .current_dir(&work.dir)
            .output()
            .expect("amb runs");
        assert!(!run.status.success(), "render {photo} {out} went on");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains("give another file name"), "{err}");
        assert_eq!(std::fs::read(work.dir.join(photo)).unwrap(), bytes);
    }
    assert_eq!(std::fs::read(work.dir.join("p.tif")).unwrap(), before);
}

#[test]
fn a_folder_export_never_replaces_a_photo_it_did_not_make() {
    let work = Work::new("outfolder");
    for d in ["a", "b"] {
        std::fs::create_dir_all(work.dir.join(d)).unwrap();
        work.amb(&["render", "a.dng", &format!("{d}/X.jpg")]);
    }
    let original = std::fs::read(work.dir.join("b/X.jpg")).unwrap();
    for how in [&[][..], &["--recursive"], &["--flat"]] {
        let mut args = vec!["render", "a", "--out-dir", "b", "--long-edge", "300"];
        args.extend(how);
        work.amb(&args);
        assert_eq!(
            std::fs::read(work.dir.join("b/X.jpg")).unwrap(),
            original,
            "{how:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_render_with_a_sidecar_that_is_away_is_an_error_not_a_picture_without_the_edit() {
    let work = Work::new("away");
    std::os::unix::fs::symlink(work.dir.join("drive/a.xmp"), work.dir.join("a.xmp")).unwrap();
    let out = launch::amb()
        .args(["render", "a.dng", "out.png"])
        .current_dir(&work.dir)
        .output()
        .expect("amb runs");
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && why.contains("can't be reached"),
        "{why}"
    );
    assert!(!work.dir.join("out.png").exists());
}

/// An edit of the exposure alone, as XMP.
fn packet(exposure: f64) -> String {
    let settings = std::collections::BTreeMap::from([(
        "Exposure2012".to_string(),
        amb_presets::Value::Number(exposure),
    )]);
    amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag)
}

/// Z1-188: what only reads a photo says so too, instead of developing it
/// without its edit.
#[cfg(unix)]
#[test]
fn commands_that_read_a_photo_say_when_its_sidecar_is_away() {
    let work = Work::new("away-read");
    std::os::unix::fs::symlink(work.dir.join("drive/a.xmp"), work.dir.join("a.xmp")).unwrap();
    for args in [
        &["stats", "a.dng"][..],
        &["collage", "1", "a.dng", "--out", "c.jpg"],
        &["negative", "probe", "a.dng", "--at", "0.5,0.5"],
    ] {
        let out = launch::amb()
            .args(args)
            .current_dir(&work.dir)
            .output()
            .expect("amb runs");
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && why.contains("can't be reached"),
            "{args:?}: {why}"
        );
    }
    // A preset given is used instead, as `amb render` does.
    std::fs::write(work.dir.join("p.xmp"), packet(1.0)).unwrap();
    work.amb(&["stats", "a.dng", "--preset", "p.xmp"]);
}

#[test]
fn stats_and_collage_use_the_edit_a_dng_keeps_inside() {
    let work = Work::new("inside");
    let xmp = packet(2.0);
    let img = amb_testkit::patterns::generate("colorchecker").unwrap();
    let opts = amb_testkit::dng::DngOptions {
        xmp: Some(&xmp),
        ..Default::default()
    };
    amb_testkit::dng::write(&work.dir.join("edited.dng"), &img, &opts).unwrap();
    assert_ne!(
        work.amb(&["stats", "a.dng"]),
        work.amb(&["stats", "edited.dng"])
    );
    work.amb(&["collage", "1", "a.dng", "--out", "plain.png"]);
    work.amb(&["collage", "1", "edited.dng", "--out", "edited.png"]);
    assert!(
        std::fs::read(work.dir.join("plain.png")).unwrap()
            != std::fs::read(work.dir.join("edited.png")).unwrap()
    );
}

/// Brush strokes and snapshots can take a photo's own sidecar past the size
/// of a preset.
#[test]
fn a_photo_with_a_big_sidecar_renders() {
    let work = Work::new("big-sidecar");
    let padding = " ".repeat(amb_presets::limits::MAX_PRESET_BYTES as usize);
    let xmp = format!(
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="12"/>{padding}</rdf:RDF>"#
    );
    std::fs::write(work.dir.join("a.xmp"), xmp).unwrap();
    work.amb(&["render", "a.dng", "a.jpg"]);
}

/// Z1-264: an effect that fails is left out of the file, so every export
/// says so; before, only stderr had it. A kaleidoscope under another id runs
/// in the sandbox, which can't hold a photo of 4.4 MP.
#[test]
fn an_effect_that_fails_is_said_by_every_export() {
    let work = Work::new("failed-effect");
    let (json, _, wasm) = (amb_plugin::BUILTIN.iter())
        .find(|b| b.1 == "kaleidoscope")
        .unwrap();
    // Where `Work::amb` keeps the settings: macOS has them under HOME.
    let settings = if cfg!(target_os = "macos") {
        work.dir.clone()
    } else {
        work.dir.join("config")
    };
    let plugin = launch::editor_dir(&settings).join("plugins/mine");
    std::fs::create_dir_all(&plugin).unwrap();
    let json = json.replace("\"id\": \"kaleidoscope\"", "\"id\": \"mine\"");
    std::fs::write(plugin.join("plugin.json"), json).unwrap();
    std::fs::write(plugin.join("plugin.wasm"), wasm).unwrap();
    let effects = amb_presets::Value::Text(r#"[{"plugin":"mine"}]"#.into());
    let settings = std::collections::BTreeMap::from([("amb:Effects".to_string(), effects)]);
    let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
    let opts = amb_testkit::dng::DngOptions {
        xmp: Some(&xmp),
        ..Default::default()
    };
    let img = amb_testkit::dng::LinearImage::new(2300, 1900);
    let photos = work.dir.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    amb_testkit::dng::write(&photos.join("big.dng"), &img, &opts).unwrap();
    let said = |out: &str| {
        assert!(
            out.contains("amb:Effects mine (") && out.contains("needs the whole photo"),
            "{out}"
        );
    };
    let one = work.amb(&["render", "photos/big.dng", "big.jpg"]);
    said(one.split_once("not rendered yet (1): ").expect(&one).1);
    let json =
        |args: &[&str]| -> serde_json::Value { serde_json::from_str(&work.amb(args)).unwrap() };
    for args in [
        ["render", "photos", "--out-dir", "out", "--json"],
        ["convert", "photos/big.dng", "--to", "converted", "--json"],
    ] {
        said(json(&args)["not_rendered"][0].as_str().unwrap_or("nothing"));
    }
    said(&work.amb(&["render", "photos", "--out-dir", "out2"]));
}

/// A plugin of the user's that fails at any size: the built-in Glitch under
/// another id, with a style in its list that its code doesn't know. A small
/// photo with it in its edit is written as `photos/lacks.dng`.
fn failing_effect(work: &Work) {
    let (json, _, wasm) = (amb_plugin::BUILTIN.iter())
        .find(|b| b.1 == "glitch")
        .unwrap();
    // Where `Work::amb` keeps the settings: macOS has them under HOME.
    let settings = if cfg!(target_os = "macos") {
        work.dir.clone()
    } else {
        work.dir.join("config")
    };
    let plugin = launch::editor_dir(&settings).join("plugins/mine");
    std::fs::create_dir_all(&plugin).unwrap();
    let json = json
        .replace("\"id\": \"glitch\"", "\"id\": \"mine\"")
        .replace("\"options\": [\"Pixel sort\",", "\"options\": [\"Broken\",")
        .replace("\"default\": \"Pixel sort\"", "\"default\": \"Broken\"")
        .replace("\"style\": \"Pixel sort\",", "\"style\": \"Broken\",");
    std::fs::write(plugin.join("plugin.json"), json).unwrap();
    std::fs::write(plugin.join("plugin.wasm"), wasm).unwrap();
    let effects = amb_presets::Value::Text(r#"[{"plugin":"mine"}]"#.into());
    let settings = std::collections::BTreeMap::from([("amb:Effects".to_string(), effects)]);
    let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
    let opts = amb_testkit::dng::DngOptions {
        xmp: Some(&xmp),
        ..Default::default()
    };
    let img = amb_testkit::dng::LinearImage::new(96, 64);
    std::fs::create_dir_all(work.dir.join("photos")).unwrap();
    amb_testkit::dng::write(&work.dir.join("photos/lacks.dng"), &img, &opts).unwrap();
}

/// The line every way out says for [`failing_effect`].
const LACKS: &str = "lacks.dng: amb:Effects mine (";

/// Z1-279: the collage, one page or several, says the effect it lacks.
#[test]
fn a_collage_says_an_effect_that_failed() {
    let work = Work::new("lacks-collage");
    failing_effect(&work);
    let args = ["collage", "1", "photos/lacks.dng", "--out", "c.jpg"];
    let out = work.amb(&args);
    assert!(out.contains(&format!("not rendered: {LACKS}")), "{out}");
    let json = work.amb(&[&args[..], &["--json"]].concat());
    assert!(json.contains(LACKS), "{json}");
}

/// Z1-279: the contact sheet.
#[test]
fn a_contact_sheet_says_an_effect_that_failed() {
    let work = Work::new("lacks-contact");
    failing_effect(&work);
    let args = ["contact", "photos/lacks.dng", "--out", "s.jpg"];
    let out = work.amb(&args);
    assert!(out.contains(&format!("not rendered: {LACKS}")), "{out}");
    let json = work.amb(&[&args[..], &["--json"]].concat());
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let line = json["not_rendered"][0].as_str().unwrap_or("nothing");
    assert!(line.starts_with(LACKS), "{line}");
}

/// Z1-279: print.
#[test]
fn print_says_an_effect_that_failed() {
    let work = Work::new("lacks-print");
    failing_effect(&work);
    let args = ["print", "photos/lacks.dng", "--out", "p.pdf", "--dpi", "72"];
    let out = work.amb(&args);
    assert!(out.contains(&format!("not rendered: {LACKS}")), "{out}");
    let json = work.amb(&[&args[..], &["--json"]].concat());
    assert!(json.contains(LACKS), "{json}");
}

/// Z1-279: the before/after page.
#[test]
fn share_says_an_effect_that_failed() {
    let work = Work::new("lacks-share");
    failing_effect(&work);
    let out = work.amb(&["share", "photos/lacks.dng", "--out", "p.html"]);
    assert!(out.contains(&format!("not rendered: {LACKS}")), "{out}");
}

/// Z1-279: the Edit Replay.
#[test]
fn a_replay_says_an_effect_that_failed() {
    let work = Work::new("lacks-replay");
    failing_effect(&work);
    // A History to replay, on a sidecar that has the effect.
    let effects = amb_presets::Value::Text(r#"[{"plugin":"mine"}]"#.into());
    let settings = std::collections::BTreeMap::from([("amb:Effects".to_string(), effects)]);
    let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
    std::fs::write(work.dir.join("photos/lacks.xmp"), xmp).unwrap();
    let edit = r#"[{"cmd":"set_param","name":"Exposure2012","value":0.5}]"#;
    std::fs::write(work.dir.join("edit.json"), edit).unwrap();
    work.amb(&["edit", "photos/lacks.xmp", "--commands", "edit.json"]);
    let args = [
        "replay",
        "photos/lacks.dng",
        "--out",
        "r.mp4",
        "--long-edge",
        "240",
    ];
    let out = work.amb(&args);
    assert!(out.contains(&format!("not rendered: {LACKS}")), "{out}");
    let json = work.amb(&[&args[..], &["--json"]].concat());
    assert!(json.contains(LACKS), "{json}");
}
