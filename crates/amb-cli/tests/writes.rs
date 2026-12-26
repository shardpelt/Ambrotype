// SPDX-License-Identifier: GPL-3.0-or-later
//! What `amb` writes, end to end: names it must refuse, photos' info in
//! exports, and what it must not render or answer twice.

#[path = "common/launch.rs"]
mod launch;

use std::path::{Path, PathBuf};
use std::process::Output;

/// A new empty folder for one test.
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("amb-cli-writes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dng(path: &Path) {
    let image = amb_testkit::patterns::generate("ramp").unwrap();
    amb_testkit::dng::write(path, &image, &Default::default()).unwrap();
}

fn amb(dir: &Path, args: &[&str]) -> Output {
    launch::amb_in(&dir.join("config"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("amb runs")
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_named_output_never_takes_another_photos_sidecar() {
    let dir = temp("sidecar");
    for name in ["a.dng", "b.dng"] {
        dng(&dir.join(name));
    }
    std::fs::write(dir.join("RAW.xmp"), "an edit").unwrap();
    let merge = |out: &str| amb(&dir, &["merge", "hdr", "a.dng", "b.dng", "--out", out]);
    let out = merge("RAW.dng");
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("RAW.xmp"), "{}", said(&out));
    assert!(!dir.join("RAW.dng").exists());
    let out = amb(&dir, &["testimage", "ramp", "RAW.dng"]);
    assert!(said(&out).contains("RAW.xmp"), "{}", said(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("RAW.xmp")).unwrap(),
        "an edit"
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("away"), dir.join("linked.xmp")).unwrap();
        let out = merge("linked.dng");
        assert!(said(&out).contains("linked.xmp"), "{}", said(&out));
        assert!(!dir.join("linked.dng").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_export_carries_the_photos_credit_as_metadata_says() {
    let dir = temp("credit");
    dng(&dir.join("a.dng"));
    let tag = [
        "tag",
        "a.dng",
        "--creator",
        "Iris Credit",
        "--copyright",
        "Owned by Iris",
        "--add",
        "harbour",
    ];
    assert!(amb(&dir, &tag).status.success());
    let has = |file: &str, what: &str| {
        let bytes = std::fs::read(dir.join(file)).unwrap();
        bytes.windows(what.len()).any(|w| w == what.as_bytes())
    };
    for (args, file, credit, keywords) in [
        (&["render", "a.dng", "one.jpg"][..], "one.jpg", true, true),
        (
            &["render", "a.dng", "--out-dir", "list"],
            "list/a.jpg",
            true,
            true,
        ),
        (
            &["render", ".", "--out-dir", "made"],
            "made/a.jpg",
            true,
            true,
        ),
        (
            &["render", "a.dng", "look.jpg", "--look", "linear"],
            "look.jpg",
            true,
            true,
        ),
        (
            &["render", "a.dng", "c.jpg", "--metadata", "copyright"],
            "c.jpg",
            true,
            false,
        ),
        (
            &["render", "a.dng", "n.jpg", "--metadata", "none"],
            "n.jpg",
            false,
            false,
        ),
    ] {
        let out = amb(&dir, args);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        assert_eq!(has(file, "Iris Credit"), credit, "{args:?}");
        assert_eq!(has(file, "Owned by Iris"), credit, "{args:?}");
        assert_eq!(has(file, "harbour"), keywords, "{args:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn skip_existing_skips_a_photo_noted_under_another_name() {
    let dir = temp("skip");
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    dng(&dir.join("in/a.dng"));
    std::fs::write(dir.join("out/a.jpg"), "a stranger's").unwrap();
    let run = || {
        amb(
            &dir,
            &["render", "in", "--out-dir", "out", "--skip-existing"],
        )
    };
    assert!(run().status.success());
    let again = run();
    assert!(said(&again).contains("1 skipped"), "{}", said(&again));
    assert!(!dir.join("out/a-3.jpg").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_size_with_a_side_past_the_limit_is_refused() {
    let dir = temp("side");
    dng(&dir.join("a.dng"));
    let out = amb(&dir, &["render", "a.dng", "o.png", "--exact", "70000x1"]);
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("65535 pixels"), "{}", said(&out));
    assert!(!dir.join("o.png").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dng_is_not_written_under_another_formats_name() {
    let dir = temp("dng-name");
    for name in ["a.dng", "b.dng"] {
        dng(&dir.join(name));
    }
    let merge = |out: &str| amb(&dir, &["merge", "hdr", "a.dng", "b.dng", "--out", out]);
    let out = merge("made.jpg");
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains(".dng"), "{}", said(&out));
    assert!(!dir.join("made.jpg").exists());
    for (given, written) in [("plain", "plain.dng"), ("caps.DNG", "caps.DNG")] {
        let out = merge(given);
        assert!(out.status.success(), "{}", said(&out));
        assert!(dir.join(written).is_file(), "{given}");
    }
    let out = amb(&dir, &["testimage", "ramp", "target.tif"]);
    assert!(!out.status.success(), "{}", said(&out));
    let _ = std::fs::remove_dir_all(&dir);
}
