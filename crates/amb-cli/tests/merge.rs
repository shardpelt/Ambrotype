// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb merge focus` end to end: two synthetic DNGs, each sharp on a
//! different half, stack into `<first>-Focus.dng` beside them.

use std::process::Command;

#[test]
fn merge_focus_writes_a_stack_beside_the_photos() {
    let dir = std::env::temp_dir().join(format!("amb-cli-focus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let base = amb_testkit::patterns::generate("colorchecker").unwrap();
    let (w, h) = (base.width as usize, base.height as usize);
    let mut photos = Vec::new();
    for (i, soft_left) in [true, false].into_iter().enumerate() {
        // The soft half: each pixel the mean of its row's 9 neighbours.
        let mut img = amb_testkit::dng::LinearImage::new(base.width, base.height);
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let at = |xx: usize| base.data[(y * w + xx) * 3 + c];
                    let soft = (x < w / 2) == soft_left;
                    img.data[(y * w + x) * 3 + c] = if soft {
                        let (a, b) = (x.saturating_sub(4), (x + 4).min(w - 1));
                        (a..=b).map(at).sum::<f32>() / (b - a + 1) as f32
                    } else {
                        at(x)
                    };
                }
            }
        }
        let path = dir.join(format!("focus-{i}.dng"));
        amb_testkit::dng::write(&path, &img, &Default::default()).unwrap();
        photos.push(path);
    }
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .env("HOME", std::env::temp_dir().join("amb-test-home"))
        .env(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("amb-test-home"),
        )
        .args(["merge", "focus"])
        .args(&photos)
        .args(["--no-align", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let written = dir.join("focus-0-Focus.dng");
    assert_eq!(report["output"].as_str(), written.to_str());
    assert_eq!(report["reference"].as_str(), photos[1].to_str());
    assert_eq!(report["width"].as_u64(), Some(w as u64));
    assert!(written.exists());
    let share: Vec<f64> = report["share"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_f64())
        .collect();
    assert!(share.iter().all(|&s| s > 0.1), "{share:?}");
    std::fs::remove_dir_all(&dir).ok();
}
