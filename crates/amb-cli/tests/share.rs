// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb share` end to end: one HTML file holding the photo before and after.

#[path = "common/launch.rs"]
mod launch;

#[test]
fn a_page_holds_before_and_after() {
    let dir = std::env::temp_dir().join(format!("amb-cli-share-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let amb = |args: &[&str]| {
        let out = launch::amb().args(args).current_dir(&dir).output().unwrap();
        assert!(
            out.status.success(),
            "amb {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    amb(&["testimage", "ramp", "p.dng"]);
    amb(&["do", "p.dng", "exp=+1"]);
    amb(&["share", "p.dng", "--out", "p.html", "--long-edge", "300"]);
    let page = std::fs::read_to_string(dir.join("p.html")).unwrap();
    assert_eq!(page.matches("data:image/jpeg;base64,").count(), 2);
    assert!(page.contains("<title>p: before and after</title>"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The edit is the one `amb render` uses: a sidecar that can't be read is an
/// error, not a page with the same picture twice.
#[test]
fn a_page_of_a_photo_whose_edit_cannot_be_read_is_an_error() {
    let dir = std::env::temp_dir().join(format!("amb-cli-share-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let amb = |args: &[&str]| launch::amb().args(args).current_dir(&dir).output().unwrap();
    assert!(amb(&["testimage", "ramp", "p.dng"]).status.success());
    std::fs::write(dir.join("p.xmp"), b"\xff\xfe not text").unwrap();
    let out = amb(&["share", "p.dng", "--out", "p.html", "--long-edge", "300"]);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("p.xmp"), "{said}");
    assert!(!dir.join("p.html").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_contact_sheet_pages_a_roll() {
    let dir = std::env::temp_dir().join(format!("amb-cli-contact-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let amb = |args: &[&str]| {
        let out = launch::amb().args(args).current_dir(&dir).output().unwrap();
        assert!(
            out.status.success(),
            "amb {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    for n in ["a", "b", "c"] {
        amb(&["testimage", "ramp", &format!("{n}.dng")]);
    }
    // Two across, a small page: more photos than fit make pages.
    let said = amb(&[
        "contact",
        "a.dng",
        "b.dng",
        "c.dng",
        "--out",
        "s.png",
        "--columns",
        "2",
        "--paper",
        "8x10",
        "--title",
        "Roll 1",
    ]);
    assert!(said.contains("3 photo(s)"), "{said}");
    assert!(
        dir.join("s.png").exists() || dir.join("s-001.png").exists(),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn raws_convert_to_jpegs_and_a_second_run_carries_on() {
    let dir = std::env::temp_dir().join(format!("amb-cli-convert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("card")).unwrap();
    let amb = |args: &[&str]| {
        let out = launch::amb().args(args).current_dir(&dir).output().unwrap();
        assert!(
            out.status.success(),
            "amb {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    amb(&["testimage", "ramp", "card/a.dng"]);
    amb(&["testimage", "colorchecker", "card/b.dng"]);
    // No camera JPEG inside these: the camera look falls back to Auto.
    let said = amb(&["convert", "card", "--to", "jpegs", "--long-edge", "300"]);
    assert!(said.starts_with("2 written"), "{said}");
    assert!(dir.join("jpegs/a.jpg").exists() && dir.join("jpegs/b.jpg").exists());
    assert!(
        dir.join("card/a.xmp").exists(),
        "Auto's settings kept with the raw"
    );
    let again = amb(&["convert", "card", "--to", "jpegs", "--long-edge", "300"]);
    assert!(again.contains("2 already there"), "{again}");
    // Another look: new files beside the first ones.
    let like = [
        "convert",
        "card",
        "--to",
        "jpegs",
        "--look",
        "like:card/b.dng",
    ];
    let other = amb(&like);
    assert!(other.starts_with("2 written"), "{other}");
    assert!(dir.join("jpegs/a-2.jpg").exists() && dir.join("jpegs/b-2.jpg").exists());
    assert!(amb(&like).contains("2 already there"));
    let _ = std::fs::remove_dir_all(&dir);
}
