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
    assert_eq!(std::fs::read_to_string(dir.join("RAW.xmp")).unwrap(), "an edit");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("away"), dir.join("linked.xmp")).unwrap();
        let out = merge("linked.dng");
        assert!(said(&out).contains("linked.xmp"), "{}", said(&out));
        assert!(!dir.join("linked.dng").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
