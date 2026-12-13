// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb red-eye` end to end: on the synthetic eyes it finds a red and a
//! pet's pupil, corrects them once, and they render dark.

#[path = "common/launch.rs"]
mod launch;

use std::path::Path;

fn amb(dir: &Path, args: &[&str]) -> String {
    let out = launch::amb().current_dir(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn red_and_pet_eyes_are_found_and_corrected_once() {
    let dir = std::env::temp_dir().join(format!("amb-cli-red-eye-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    amb(&dir, &["testimage", "eyes", "eyes.dng"]);
    // The red pupils are at 500,300 and 1100,300 of 1600x1000, the pet's at
    // 500,700 and 1100,700.
    let red = ["red-eye", "eyes.dng", "--at", "0.3125,0.3;0.69,0.3"];
    let pet = ["red-eye", "eyes.dng", "--pet", "--at", "0.314,0.702"];
    let found: serde_json::Value =
        serde_json::from_str(&amb(&dir, &[&red[..], &["--json"]].concat())).unwrap();
    assert_eq!(found["eyes"].as_array().unwrap().len(), 2, "{found}");
    assert_eq!(found["points"][1]["result"], "found");
    assert!(found["written"].is_null());
    assert!(!dir.join("eyes.xmp").exists(), "a look writes nothing");

    amb(&dir, &[&red[..], &["--apply"]].concat());
    amb(&dir, &[&pet[..], &["--darken", "70", "--apply"]].concat());
    let sidecar = std::fs::read_to_string(dir.join("eyes.xmp")).unwrap();
    // The eyes themselves; the undo history beside them names them again.
    let (_, eyes) = sidecar.split_once("<crs:RedEyeInfo>").unwrap();
    let (eyes, _) = eyes.split_once("</crs:RedEyeInfo>").unwrap();
    assert_eq!(eyes.matches("adaptivePupilColor = 0").count(), 2);
    assert_eq!(eyes.matches("adaptivePupilColor = 1").count(), 1);
    assert!(sidecar.contains("pupilDarkenAmount = 0.700000"));

    let again: serde_json::Value =
        serde_json::from_str(&amb(&dir, &[&red[..], &["--json"]].concat())).unwrap();
    assert_eq!(again["points"][0]["result"], "already corrected");

    amb(&dir, &["render", "eyes.dng", "eyes.png"]);
    let img = image::open(dir.join("eyes.png")).unwrap().to_rgb8();
    for (x, y) in [(508, 300), (1108, 300), (492, 706)] {
        let p = img.get_pixel(x, y).0;
        assert!(p.iter().all(|v| *v < 60), "{x},{y}: {p:?}");
    }
    // The other pet eye wasn't pointed at.
    assert!(img.get_pixel(1092, 706).0[1] > 180);
    std::fs::remove_dir_all(&dir).unwrap();
}
