// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb collage --json` with a page that fails: the pages that worked are
//! printed, and the command exits 1 with the error (Z1-38).

#[path = "common/launch.rs"]
mod launch;

#[test]
fn json_with_a_failed_page_exits_one() {
    let dir = std::env::temp_dir().join(format!("amb-cli-collage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| launch::amb().current_dir(&dir).args(args).output().unwrap();
    assert!(run(&["testimage", "ramp", "good.dng"]).status.success());
    std::fs::write(dir.join("bad.jpg"), "not a picture").unwrap();
    // Layout 3 has more cells than photos, so the shapes aren't measured and
    // the one page fails on the bad photo.
    let out = run(&[
        "collage", "3", "good.dng", "bad.jpg", "--out", "c.jpg", "--json",
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("bad.jpg"), "{stderr}");
    let pages: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(pages.as_array().unwrap().is_empty(), "{pages}");
}

#[test]
fn every_failed_page_is_reported() {
    let dir = std::env::temp_dir().join(format!("amb-cli-collage-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| launch::amb().current_dir(&dir).args(args).output().unwrap();
    std::fs::write(dir.join("bad1.jpg"), "not a picture").unwrap();
    std::fs::write(dir.join("bad2.jpg"), "not a picture").unwrap();
    // Both photos fail to measure: each error is shown, not only the first.
    let out = run(&["collage", "1", "bad1.jpg", "bad2.jpg", "--out", "c.jpg"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("bad1.jpg") && stderr.contains("bad2.jpg"),
        "{stderr}"
    );
    let json = run(&[
        "collage", "1", "bad1.jpg", "bad2.jpg", "--out", "c.jpg", "--json",
    ]);
    assert_eq!(json.status.code(), Some(1), "{json:?}");
    let stderr = String::from_utf8_lossy(&json.stderr);
    let line = stderr.lines().find(|l| l.starts_with('{')).expect(&stderr);
    let v: serde_json::Value = serde_json::from_str(line).unwrap();
    assert!(v["errors"].as_array().unwrap().len() >= 2, "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}
