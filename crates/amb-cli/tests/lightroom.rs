// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb` with a Lightroom catalogue opened in place: a photo's first sidecar
//! never hides the edit Lightroom has of it.

#[path = "common/launch.rs"]
mod launch;

use std::path::{Path, PathBuf};

/// Runs `amb` in `dir`, with its settings there: whether it worked, and
/// what it said.
fn amb(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = launch::amb_in(dir)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("amb runs");
    let said = [out.stdout, out.stderr].concat();
    (
        out.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// A folder with `photos/a.dng` and `photos/b.dng` in a catalogue opened in
/// place (rated 4, Exposure +1), and `other/c.dng` that isn't in it.
fn opened(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-cli-lr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for folder in ["photos", "other"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for args in [
        &["testimage", "ramp", "photos/a.dng"][..],
        &["testimage", "ramp", "photos/b.dng"],
        &["testimage", "ramp", "other/c.dng"],
        &[
            "lrcat",
            "sample",
            "Trip.lrcat",
            "photos/a.dng",
            "photos/b.dng",
        ],
        &["lrcat", "open", "Trip.lrcat"],
    ] {
        let (ok, said) = amb(&dir, args);
        assert!(ok, "{args:?}: {said}");
    }
    dir
}

fn sidecar(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name)).ok()
}

#[test]
fn an_edit_by_a_relative_path_keeps_lightrooms() {
    let dir = opened("relative");
    let (ok, said) = amb(&dir, &["do", "photos/a.dng", "tex=+3"]);
    assert!(ok, "{said}");
    let text = sidecar(&dir, "photos/a.xmp").unwrap();
    for part in ["Texture", "Exposure2012", "harbour"] {
        assert!(text.contains(part), "no {part} in {text}");
    }
    // To another file: Lightroom's edit and keyword go along, but not over
    // what it has of another photo.
    std::fs::write(
        dir.join("c.json"),
        r#"[{"cmd":"set_param","name":"Texture","value":3}]"#,
    )
    .unwrap();
    let edit = |out| {
        amb(
            &dir,
            &["edit", "photos/b.xmp", "--commands", "c.json", "--out", out],
        )
    };
    let (ok, said) = edit("new.xmp");
    assert!(ok, "{said}");
    let text = sidecar(&dir, "new.xmp").unwrap();
    assert!(
        text.contains("Exposure2012") && text.contains("harbour"),
        "{text}"
    );
    std::fs::remove_file(dir.join("photos/a.xmp")).unwrap();
    let (ok, said) = edit("photos/a.xmp");
    assert!(!ok && said.contains("give --out a new name"), "{said}");
    assert_eq!(sidecar(&dir, "photos/a.xmp"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Z1-214 (review 28).
#[test]
fn a_first_sidecar_is_refused_while_the_catalogue_is_away() {
    let dir = opened("away");
    let photos = ["photos/a.dng", "photos/b.dng", "other/c.dng"];
    // b has a sidecar of its own.
    let (ok, said) = amb(&dir, &["tag", photos[1], "--label", "Blue"]);
    assert!(ok, "{said}");
    std::fs::rename(dir.join("Trip.lrcat"), dir.join("unplugged")).unwrap();

    // One photo's error; the others are done.
    let (ok, said) = amb(
        &dir,
        &["tag", photos[0], photos[1], photos[2], "--rating", "2"],
    );
    assert!(!ok, "{said}");
    assert!(said.contains("Lightroom's edit of this photo may be in"));
    assert!(
        said.contains("Trip.lrcat, which can't be read now"),
        "{said}"
    );
    assert_eq!(sidecar(&dir, "photos/a.xmp"), None);
    let b = sidecar(&dir, "photos/b.xmp").unwrap();
    assert!(
        b.contains("Exposure2012") && b.contains("Rating=\"2\""),
        "{b}"
    );
    assert!(sidecar(&dir, "other/c.xmp").is_some());

    let (ok, said) = amb(&dir, &["do", photos[0], "tex=+3"]);
    assert!(!ok && said.contains("Trip.lrcat, which can't"), "{said}");
    assert_eq!(sidecar(&dir, "photos/a.xmp"), None);
    for photo in &photos[1..] {
        let (ok, said) = amb(&dir, &["do", photo, "tex=+3"]);
        assert!(ok, "{said}");
    }

    // Closed, by its name alone while it is away: Lightroom isn't asked.
    let list = launch::editor_dir(&dir).join("lightroom-catalogues.json");
    let listed = std::fs::read(&list).unwrap();
    let (ok, said) = amb(&dir, &["lrcat", "close", "Trip.lrcat"]);
    assert!(ok, "{said}");
    let (ok, said) = amb(&dir, &["do", photos[0], "tex=+3", "--dry-run"]);
    assert!(ok, "{said}");
    std::fs::write(&list, listed).unwrap();

    // Its drive is back.
    std::fs::rename(dir.join("unplugged"), dir.join("Trip.lrcat")).unwrap();
    let (ok, said) = amb(&dir, &["tag", photos[0], "--rating", "2"]);
    assert!(ok, "{said}");
    let a = sidecar(&dir, "photos/a.xmp").unwrap();
    assert!(a.contains("Exposure2012"), "{a}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_first_sidecar_is_refused_while_the_list_is_damaged() {
    let dir = opened("list");
    let list = launch::editor_dir(&dir).join("lightroom-catalogues.json");
    assert!(list.is_file());
    std::fs::write(&list, "{ not json").unwrap();
    for args in [
        &["tag", "photos/a.dng", "--rating", "2"][..],
        &["do", "photos/a.dng", "tex=+3"],
    ] {
        let (ok, said) = amb(&dir, args);
        assert!(!ok, "{said}");
        assert!(said.contains("lightroom-catalogues.json"), "{said}");
        assert_eq!(sidecar(&dir, "photos/a.xmp"), None);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
