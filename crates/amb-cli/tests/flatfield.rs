// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb flatfield` end to end: make a profile from a shot of a vignetted
//! light, list it, and see a render with it come out even. The editor's
//! config folder is the test's own.

use std::path::{Path, PathBuf};
use std::process::Command;

use amb_testkit::dng::{DngOptions, LinearImage, write};

fn amb(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", dir)
        .env("APPDATA", dir.join("config"))
        .output()
        .expect("amb runs");
    assert!(
        out.status.success(),
        "amb {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn vignetted(path: &Path) {
    let (w, h) = (120u32, 80u32);
    let mut img = LinearImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (
                (f64::from(x) + 0.5) / f64::from(w) - 0.5,
                (f64::from(y) + 0.5) / f64::from(h) - 0.5,
            );
            let v = 0.5 * (1.0 - 1.2 * (dx * dx + dy * dy));
            img.set(x, y, [v, v, v]);
        }
    }
    write(path, &img, &DngOptions::default()).expect("writes the test raw");
}

fn corner_over_centre(path: &PathBuf) -> f64 {
    let img = image::open(path).expect("a picture").to_luma8();
    let at = |x: u32, y: u32| f64::from(img.get_pixel(x, y).0[0]);
    let (w, h) = img.dimensions();
    at(2, 2) / at(w / 2, h / 2)
}

#[test]
fn a_profile_is_made_listed_and_evens_out_a_render() {
    let dir = std::env::temp_dir().join(format!("amb-cli-flatfield-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    vignetted(&dir.join("light.dng"));

    let none = amb(&dir, &["flatfield", "list"]);
    assert!(none.contains("No flat-field profiles yet"), "{none}");
    let made = amb(
        &dir,
        &[
            "flatfield",
            "make",
            "light.dng",
            "--name",
            "Copy Stand",
            "--json",
        ],
    );
    let made: serde_json::Value = serde_json::from_str(&made).unwrap();
    assert_eq!(made["name"], "copy-stand");
    let path = made["path"].as_str().unwrap().to_string();
    let listed = amb(&dir, &["flatfield", "list", "--json"]);
    assert!(listed.contains("copy-stand"), "{listed}");

    // The same light as a scan: uneven, then even with the profile on.
    std::fs::copy(dir.join("light.dng"), dir.join("scan.dng")).unwrap();
    amb(&dir, &["render", "scan.dng", "before.png"]);
    amb(&dir, &["do", "scan.dng", &format!("amb:FlatField={path}")]);
    amb(&dir, &["render", "scan.dng", "after.png"]);
    let before = corner_over_centre(&dir.join("before.png"));
    let after = corner_over_centre(&dir.join("after.png"));
    assert!(before < 0.9, "{before}");
    assert!((after - 1.0).abs() < 0.03, "{after}");

    // A missing profile file is reported, not a crash.
    amb(&dir, &["do", "scan.dng", "amb:FlatField=/nowhere/x.json"]);
    amb(&dir, &["render", "scan.dng", "missing.png"]);

    // No name, no profile.
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(["flatfield", "make", "light.dng"])
        .current_dir(&dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", &dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
