// SPDX-License-Identifier: GPL-3.0-or-later
//! The library commands end to end, on copies of a synthetic DNG: tag and
//! info, places from a GPX track, duplicates, rename, sort, keywords,
//! collections, missing photos and the trash. Each test has its own folder,
//! catalogue and config folder.

#[path = "common/launch.rs"]
mod launch;

use std::path::PathBuf;

struct Lib {
    dir: PathBuf,
}

impl Lib {
    fn new(name: &str) -> Lib {
        let dir =
            std::env::temp_dir().join(format!("amb-cli-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("p")).unwrap();
        let lib = Lib { dir };
        lib.amb(&["testimage", "colorchecker", "p/IMG_1.dng"]);
        for n in [2, 3] {
            std::fs::copy(
                lib.dir.join("p/IMG_1.dng"),
                lib.dir.join(format!("p/IMG_{n}.dng")),
            )
            .unwrap();
        }
        lib
    }

    /// Run `amb` in the folder; stdout, or a panic with stderr.
    fn amb(&self, args: &[&str]) -> String {
        let out = launch::amb()
            .args(args)
            .args(["--catalog", "catalog.sqlite"].iter().filter(|_| {
                !matches!(
                    args[0],
                    "testimage" | "info" | "tag" | "place" | "collection"
                )
            }))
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

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let mut a = args.to_vec();
        a.push("--json");
        serde_json::from_str(&self.amb(&a)).unwrap()
    }

    fn has(&self, p: &str) -> bool {
        self.dir.join(p).exists()
    }
}

impl Drop for Lib {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn tag_many_photos_then_read_them_back() {
    let lib = Lib::new("tag");
    lib.amb(&[
        "tag",
        "p",
        "--rating",
        "4",
        "--add",
        "beach, sun",
        "--label",
        "Red",
        "--place",
        "52.37,4.89",
        "--creator",
        "A. Person",
    ]);
    lib.amb(&[
        "tag",
        "p/IMG_2.dng",
        "--remove",
        "sun",
        "--flag",
        "reject",
        "--place",
        "none",
    ]);
    let info = lib.json(&["info", "p"]);
    let all = info.as_array().unwrap();
    assert_eq!(all.len(), 3);
    let two = all
        .iter()
        .find(|e| e["path"].as_str().unwrap().ends_with("IMG_2.dng"))
        .unwrap();
    assert_eq!(two["info"]["keywords"], serde_json::json!(["beach"]));
    assert_eq!(two["info"]["flag"], "reject");
    assert!(two["info"].get("gps").is_none(), "{two}");
    let one = all
        .iter()
        .find(|e| e["path"].as_str().unwrap().ends_with("IMG_1.dng"))
        .unwrap();
    assert_eq!(one["info"]["rating"], 4);
    assert_eq!(one["info"]["gps"], "52.370000,4.890000");
    assert_eq!(one["info"]["creator"], "A. Person");
    // A dry run changes nothing.
    lib.amb(&["tag", "p", "--rating", "1", "--dry-run"]);
    assert_eq!(lib.json(&["info", "p/IMG_1.dng"])[0]["info"]["rating"], 4);
}

#[test]
fn places_come_from_a_gpx_track() {
    let lib = Lib::new("place");
    // The synthetic DNG has no capture time: nothing to place by.
    std::fs::write(
        lib.dir.join("t.gpx"),
        r#"<gpx><trk><trkseg><trkpt lat="10" lon="20"><time>2025-01-01T00:00:00Z</time></trkpt></trkseg></trk></gpx>"#,
    )
    .unwrap();
    let r = lib.json(&["place", "p", "--gpx", "t.gpx"]);
    assert_eq!(r["unplaced"], 3);
}

#[test]
fn place_names_skip_photos_without_a_place_and_ask_no_one() {
    let lib = Lib::new("names");
    // The synthetic DNGs have no place: nothing to look up, no network.
    let r = lib.json(&["place", "p", "--names"]);
    assert_eq!(
        (r["named"].as_u64(), r["skipped_no_place"].as_u64()),
        (Some(0), Some(3)),
        "{r}"
    );
    assert!(lib.amb(&["place", "p", "--names"]).contains("0 named"));
}

#[test]
fn duplicates_rename_sort_and_trash() {
    let lib = Lib::new("files");
    // Three copies of one file: one group of the same file.
    let groups = lib.json(&["duplicates", "p", "--reject"]);
    assert_eq!(groups.as_array().unwrap().len(), 1, "{groups}");
    assert_eq!(groups[0]["kind"], "same");
    let info = lib.json(&["info", "p"]);
    let rejected = info
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["info"]["flag"] == "reject")
        .count();
    assert_eq!(rejected, 2);
    // Rename: shown first, then done, with the sidecars.
    lib.amb(&["rename", "p", "--name", "trip_{seq}", "--dry-run"]);
    assert!(lib.has("p/IMG_1.dng"));
    lib.amb(&["rename", "p", "--name", "trip_{seq}"]);
    for n in 1..=3 {
        assert!(lib.has(&format!("p/trip_000{n}.dng")) && lib.has(&format!("p/trip_000{n}.xmp")));
    }
    // Sort: no capture time, so the file's date.
    lib.amb(&["sort", "p", "--into", "sorted", "--by", "{yyyy}"]);
    let year = std::fs::read_dir(lib.dir.join("sorted"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read_dir(&year).unwrap().count(), 6);
    // Trash: the photo and its sidecar. Only on Linux, where the trash is a
    // folder the test can give (macOS and Windows use the system's own).
    if cfg!(target_os = "linux") {
        let photo = year.join("trip_0001.dng");
        lib.amb(&["trash", photo.to_str().unwrap()]);
        assert!(!photo.exists() && !year.join("trip_0001.xmp").exists());
        assert!(lib.has("data/Trash/files/trip_0001.dng"));
    }
}

/// An indexed folder is kept under its full path (on Windows with `\\?\`);
/// the name it was added by takes it away again.
#[test]
fn an_indexed_folder_is_forgotten_by_the_name_it_was_added_by() {
    let lib = Lib::new("forget");
    #[cfg(unix)]
    std::os::unix::fs::symlink(lib.dir.join("p"), lib.dir.join("named")).unwrap();
    let named = if cfg!(unix) { "named" } else { "p" };
    lib.amb(&["catalog", "add", named, "--folders", "f.json"]);
    lib.amb(&["catalog", "index", "--folders", "f.json"]);
    assert_eq!(lib.json(&["catalog", "stats"])["photos"], 3);
    assert_eq!(lib.json(&["catalog", "forget", named])["forgot"], 3);
    let left = lib.json(&["catalog", "remove", named, "--folders", "f.json"]);
    assert_eq!(left["folders"].as_array().unwrap().len(), 0);
}

#[test]
fn keyword_tree_rename_move_and_synonyms() {
    let lib = Lib::new("kwtree");
    lib.amb(&[
        "tag",
        "p/IMG_1.dng",
        "p/IMG_2.dng",
        "--add",
        "Places > Europe > Rotterdam, beach",
    ]);
    lib.amb(&["tag", "p/IMG_3.dng", "--add", "Places|Europe|Paris"]);
    lib.amb(&["catalog", "scan", "p"]);
    let top = |tree: &serde_json::Value| -> Vec<(String, u64)> {
        tree.as_array()
            .unwrap()
            .iter()
            .map(|n| {
                (
                    n["name"].as_str().unwrap().to_string(),
                    n["count"].as_u64().unwrap(),
                )
            })
            .collect()
    };
    let tree = lib.json(&["keywords", "tree"]);
    assert_eq!(
        top(&tree),
        [("beach".to_string(), 2), ("Places".to_string(), 3)]
    );
    let europe = &tree[1]["children"][0];
    assert_eq!(
        (europe["path"].as_str(), europe["count"].as_u64()),
        (Some("Places|Europe"), Some(3))
    );
    assert_eq!(
        top(&europe["children"]),
        [("Paris".to_string(), 1), ("Rotterdam".to_string(), 2)]
    );
    // The sidecar holds Lightroom's form.
    let xmp = std::fs::read_to_string(lib.dir.join("p/IMG_1.xmp")).unwrap();
    assert!(xmp.contains("Places|Europe|Rotterdam"), "{xmp}");
    // A dry run changes nothing.
    lib.amb(&[
        "keywords",
        "rename",
        "Places|Europe",
        "--to",
        "Places|EU",
        "--dry-run",
    ]);
    assert_eq!(lib.json(&["keywords", "tree"]), tree);
    // Renaming a parent rewrites the children's paths in the sidecars.
    lib.amb(&["keywords", "rename", "Places|Europe", "--to", "Places|EU"]);
    let xmp = std::fs::read_to_string(lib.dir.join("p/IMG_1.xmp")).unwrap();
    assert!(
        xmp.contains("Places|EU|Rotterdam") && !xmp.contains("Europe"),
        "{xmp}"
    );
    let tree = lib.json(&["keywords", "tree"]);
    assert_eq!(tree[1]["children"][0]["path"], "Places|EU");
    lib.amb(&["keywords", "move", "beach", "--under", "Places|EU"]);
    let tree = lib.json(&["keywords", "tree"]);
    assert_eq!(top(&tree), [("Places".to_string(), 3)]);
    // Synonyms are kept beside the editor's settings, not in sidecars.
    lib.amb(&[
        "keywords",
        "synonyms",
        "Places|EU|Rotterdam",
        "--set",
        "R'dam, Maas city",
    ]);
    assert_eq!(
        lib.json(&["keywords", "synonyms", "Places|EU|Rotterdam"])["synonyms"],
        serde_json::json!(["R'dam", "Maas city"])
    );
    let found = lib.json(&["catalog", "find", "--text", "maas"]);
    assert_eq!(found.as_array().unwrap().len(), 2);
    lib.amb(&["keywords", "remove", "Places|EU|Rotterdam"]);
    assert_eq!(
        lib.json(&["catalog", "find", "--text", "maas"])
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn keywords_collections_and_missing_photos() {
    let lib = Lib::new("keywords");
    lib.amb(&["tag", "p", "--add", "beach"]);
    lib.amb(&["catalog", "scan", "p"]);
    let words = lib.json(&["keywords"]);
    assert_eq!(words, serde_json::json!([["beach", 3]]));
    lib.amb(&["keywords", "rename", "beach", "--to", "sea"]);
    assert_eq!(lib.json(&["keywords"]), serde_json::json!([["sea", 3]]));
    lib.amb(&["collection", "add", "Trip", "p/IMG_1.dng", "p/IMG_2.dng"]);
    assert_eq!(lib.json(&["collection"])[0]["count"], 2);
    // Moved outside the app: found again by name and size, and the
    // collection follows.
    std::fs::create_dir_all(lib.dir.join("elsewhere")).unwrap();
    std::fs::rename(
        lib.dir.join("p/IMG_1.dng"),
        lib.dir.join("elsewhere/IMG_1.dng"),
    )
    .unwrap();
    assert_eq!(
        lib.json(&["catalog", "missing"]).as_array().unwrap().len(),
        1
    );
    lib.amb(&["catalog", "relink", "elsewhere"]);
    assert!(
        lib.json(&["catalog", "missing"])
            .as_array()
            .unwrap()
            .is_empty()
    );
    let shown = lib.json(&["collection", "show", "Trip"]);
    let moved = PathBuf::from(shown[0].as_str().unwrap());
    assert!(
        moved.is_absolute() && moved.ends_with("elsewhere/IMG_1.dng"),
        "{shown}"
    );
}

#[test]
fn slideshow_starts_the_editor_with_its_options() {
    let lib = Lib::new("slideshow");
    let cmd = lib.amb(&[
        "slideshow",
        "p",
        "--seconds",
        "7",
        "--effect",
        "random",
        "--shuffle",
        "--dry-run",
    ]);
    assert!(
        cmd.contains("--slideshow --seconds 7 --effect random --shuffle"),
        "{cmd}"
    );
    assert!(
        cmd.trim_end().ends_with("p"),
        "the folder, as a folder: {cmd}"
    );
    let bad = launch::amb()
        .args(["slideshow", "p", "--effect", "wipe", "--dry-run"])
        .current_dir(&lib.dir)
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("one of none, fade"));

    // --subfolders takes in the photos in folders under it too.
    std::fs::create_dir_all(lib.dir.join("p/2026/june")).unwrap();
    std::fs::copy(
        lib.dir.join("p/IMG_1.dng"),
        lib.dir.join("p/2026/june/IMG_9.dng"),
    )
    .unwrap();
    let count = |deep: bool| {
        let mut args = vec!["slideshow", "p", "--dry-run"];
        if deep {
            args.push("--subfolders");
        }
        let out = launch::amb()
            .args(&args)
            .current_dir(&lib.dir)
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&out.stderr).into_owned(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };
    assert!(
        count(false).0.contains("Would show 3 photos"),
        "{:?}",
        count(false)
    );
    let (said, cmd) = count(true);
    assert!(
        said.contains("Would show 4 photos") && cmd.contains("--subfolders"),
        "{said} {cmd}"
    );
}

#[test]
fn raws_without_a_preview_are_compared_by_their_picture() {
    let lib = Lib::new("nopreview");
    // The DNGs carry no embedded preview, so they are developed small. One
    // copy gets a byte more: not the same file, but the same picture.
    let mut bytes = std::fs::read(lib.dir.join("p/IMG_2.dng")).unwrap();
    bytes.push(0);
    std::fs::write(lib.dir.join("p/IMG_2.dng"), bytes).unwrap();
    std::fs::remove_file(lib.dir.join("p/IMG_3.dng")).unwrap();
    let groups = lib.json(&["duplicates", "p"]);
    assert_eq!(groups.as_array().unwrap().len(), 1, "{groups}");
    assert_eq!(groups[0]["kind"], "similar");
    let found = lib.json(&["cleanup", "p"]);
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["reasons"][0]["kind"], "alike");
    // --reject flags what it found; --trash then moves the rejected ones.
    let done = lib.json(&["cleanup", "p", "--reject"]);
    assert_eq!(done[0]["rejected"], true, "{done}");
    let flags = lib.json(&["info", "p"]);
    let rejected = flags
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["info"]["flag"] == "reject")
        .count();
    assert_eq!(rejected, 1, "{flags}");
    if cfg!(target_os = "linux") {
        let trashed = lib.json(&["cleanup", "p", "--trash"]);
        assert_eq!(trashed[0]["trashed"], true, "{trashed}");
        assert_eq!(
            std::fs::read_dir(lib.dir.join("p"))
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "dng"))
                .count(),
            1
        );
    }
}

#[test]
fn a_move_that_fails_fails_with_json_too() {
    let lib = Lib::new("move-json-error");
    std::fs::write(lib.dir.join("q"), b"a file where the folder should be").unwrap();
    for extra in [&[][..], &["--json"]] {
        let out = launch::amb()
            .args([
                "move",
                "p/IMG_2.dng",
                "--to",
                "q",
                "--catalog",
                "catalog.sqlite",
            ])
            .args(extra)
            .current_dir(&lib.dir)
            .env("XDG_CONFIG_HOME", lib.dir.join("config"))
            .env("XDG_DATA_HOME", lib.dir.join("data"))
            .env("HOME", &lib.dir)
            .env("APPDATA", lib.dir.join("config"))
            .output()
            .expect("amb runs");
        assert!(!out.status.success(), "{extra:?}");
    }
    assert!(lib.has("p/IMG_2.dng"));
}

#[test]
fn move_takes_the_sidecar_along() {
    let lib = Lib::new("move");
    lib.amb(&["tag", "p/IMG_2.dng", "--rating", "3"]);
    assert!(lib.has("p/IMG_2.xmp"));
    lib.amb(&["move", "p/IMG_2.dng", "--to", "q"]);
    assert!(lib.has("q/IMG_2.dng") && lib.has("q/IMG_2.xmp"));
    assert!(!lib.has("p/IMG_2.dng") && !lib.has("p/IMG_2.xmp"));
    assert_eq!(lib.json(&["info", "q/IMG_2.dng"])[0]["info"]["rating"], 3);
}

#[test]
fn import_can_move_and_pick_photos() {
    let lib = Lib::new("importmove");
    let out = lib.amb(&[
        "import",
        "p",
        "lib",
        "--into",
        "day",
        "--move",
        "--only",
        "IMG_1.dng, img_3.dng",
    ]);
    assert!(out.contains("imported 2"), "{out}");
    assert!(lib.has("lib/day/IMG_1.dng") && lib.has("lib/day/IMG_3.dng"));
    assert!(!lib.has("lib/day/IMG_2.dng"));
    // Moved ones are gone from the source, or stay and are said to, where a
    // copy can't be proven: always on a Mac, on Linux by the temp folder's
    // file system. The one not picked stays.
    let kept = out.contains("Originals left where they are");
    assert!(kept || !cfg!(target_os = "macos"), "{out}");
    assert!(!(kept && cfg!(windows)), "{out}");
    assert_eq!(lib.has("p/IMG_1.dng"), kept);
    assert_eq!(lib.has("p/IMG_3.dng"), kept);
    assert!(lib.has("p/IMG_2.dng"));
}

#[test]
fn a_damaged_catalogue_is_said_by_every_command_that_reads_it() {
    let lib = Lib::new("damaged");
    for args in [
        &["duplicates", "p"][..],
        &["insights", "p"],
        &["place", "p", "--guess"],
        &["catalog", "find"],
    ] {
        std::fs::write(
            lib.dir.join("catalog.sqlite"),
            "not a database, ".repeat(100),
        )
        .unwrap();
        let out = launch::amb()
            .args(args)
            .args(["--catalog", "catalog.sqlite"])
            .current_dir(&lib.dir)
            .env("XDG_CONFIG_HOME", lib.dir.join("config"))
            .env("HOME", &lib.dir)
            .env("APPDATA", lib.dir.join("config"))
            .output()
            .expect("amb runs");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {err}");
        assert!(err.contains("The catalogue was damaged"), "{args:?}: {err}");
    }
}
