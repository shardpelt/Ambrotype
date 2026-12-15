// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn info(paths: &[&str], flat: &[&str]) -> PhotoInfo {
    let mut i = PhotoInfo::default();
    for p in paths {
        add_entry(&mut i, p);
    }
    for k in flat {
        add_entry(&mut i, k);
    }
    i
}

fn names(i: &PhotoInfo) -> Vec<&str> {
    i.keywords.iter().map(String::as_str).collect()
}

#[test]
fn a_path_is_split_on_bars_and_arrows() {
    assert_eq!(
        parse_path("Places > Europe | Rotterdam"),
        ["Places", "Europe", "Rotterdam"]
    );
    assert_eq!(parse_path(" a ||> b "), ["a", "b"]);
    assert!(parse_path(" > ").is_empty());
}

#[test]
fn adding_a_path_adds_its_parts_as_keywords() {
    let i = info(&["Places > Europe > Rotterdam"], &["beach"]);
    assert_eq!(names(&i), ["Places", "Europe", "Rotterdam", "beach"]);
    assert_eq!(i.keyword_paths, ["Places|Europe|Rotterdam"]);
}

#[test]
fn the_tree_nests_paths_counts_photos_and_lists_flat_keywords() {
    let a = info(&["Places|Europe|Rotterdam"], &["beach"]);
    let b = info(&["Places|Europe|Paris", "places|asia"], &[]);
    let c = info(&[], &["Beach", "sunset"]);
    let mut syn = Synonyms::default();
    syn.set("Places|Europe", &["EU".into()]);
    let t = tree([&a, &b, &c], &syn);
    let top: Vec<_> = t.iter().map(|n| (n.name.as_str(), n.count)).collect();
    assert_eq!(top, [("beach", 2), ("Places", 2), ("sunset", 1)]);
    let places = &t[1];
    let kids: Vec<_> = places
        .children
        .iter()
        .map(|n| (n.name.as_str(), n.count))
        .collect();
    assert_eq!(kids, [("asia", 1), ("Europe", 2)]);
    let europe = &places.children[1];
    assert_eq!(europe.path, "Places|Europe");
    assert_eq!(europe.synonyms, ["EU"]);
    let leaves: Vec<_> = europe.children.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(leaves, ["Paris", "Rotterdam"]);
}

#[test]
fn renaming_a_parent_rewrites_its_children() {
    let a = info(&["Places|Europe|Rotterdam", "Places|Asia"], &[]);
    let edit = Edit::Rename {
        from: "Places|Europe".into(),
        to: "Places|EU".into(),
    };
    let out = edit_info(&a, &edit).unwrap();
    assert_eq!(out.keyword_paths, ["Places|EU|Rotterdam", "Places|Asia"]);
    assert_eq!(names(&out), ["Places", "Rotterdam", "Asia", "EU"]);
    // Not having it is no change.
    assert!(edit_info(&info(&["Places|Asia"], &[]), &edit).is_none());
}

#[test]
fn a_single_name_is_renamed_everywhere_and_merges() {
    let a = info(&["Places|beach"], &["Beach"]);
    let edit = Edit::Rename {
        from: "beach".into(),
        to: "sand".into(),
    };
    let out = edit_info(&a, &edit).unwrap();
    assert_eq!(out.keyword_paths, ["Places|sand"]);
    assert_eq!(names(&out), ["Places", "sand"]);
    // Only the case changes.
    let out = edit_info(
        &info(&[], &["beach"]),
        &Edit::Rename {
            from: "beach".into(),
            to: "Beach".into(),
        },
    )
    .unwrap();
    assert_eq!(names(&out), ["Beach"]);
}

#[test]
fn moving_puts_a_keyword_under_a_parent() {
    let a = info(&["Places|Europe|Rotterdam"], &[]);
    let edit = Edit::Move {
        path: "Places|Europe|Rotterdam".into(),
        under: "Cities".into(),
    };
    let out = edit_info(&a, &edit).unwrap();
    assert_eq!(out.keyword_paths, ["Cities|Rotterdam"]);
    assert_eq!(names(&out), ["Rotterdam", "Cities"]);
    // A flat keyword gains a path.
    let flat = Edit::Move {
        path: "sunset".into(),
        under: "Time".into(),
    };
    let out = edit_info(&info(&[], &["sunset"]), &flat).unwrap();
    assert_eq!(out.keyword_paths, ["Time|sunset"]);
    assert_eq!(names(&out), ["sunset", "Time"]);
}

#[test]
fn removing_takes_the_subtree_and_keeps_what_others_use() {
    let a = info(&["Places|Europe|Rotterdam", "Trips|Europe"], &[]);
    let out = edit_info(
        &a,
        &Edit::Remove {
            path: "Places|Europe".into(),
        },
    )
    .unwrap();
    assert_eq!(out.keyword_paths, ["Trips|Europe"]);
    // Rotterdam went with its parent; Europe is still on another path.
    assert_eq!(names(&out), ["Places", "Europe", "Trips"]);
}

#[test]
fn synonyms_are_kept_in_a_file_and_expand_a_word() {
    let dir = std::env::temp_dir().join(format!("amb-syn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("keywords.json");
    let mut syn = Synonyms::load(&file).unwrap();
    assert!(syn.synonyms.is_empty());
    syn.set(
        "Places > Europe > Rotterdam",
        &[" Rotte ".into(), "R'dam".into(), "rotte".into()],
    );
    syn.save(&file).unwrap();
    let back = Synonyms::load(&file).unwrap();
    assert_eq!(back.get("places|europe|rotterdam"), ["Rotte", "R'dam"]);
    assert_eq!(back.expand("ROTTE"), ["Rotterdam"]);
    assert!(back.expand("Rotterdam").is_empty());
    // They follow a rename of a parent.
    let mut moved = back.clone();
    moved.follow(&Edit::Rename {
        from: "Places|Europe".into(),
        to: "Places|EU".into(),
    });
    assert_eq!(moved.get("Places|EU|Rotterdam"), ["Rotte", "R'dam"]);
    moved.follow(&Edit::Remove {
        path: "Places".into(),
    });
    assert!(moved.synonyms.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rename_reaches_the_sidecars() {
    let dir = std::env::temp_dir().join(format!("amb-kwren-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ramp = amb_testkit::patterns::generate("ramp").unwrap();
    let (a, b) = (dir.join("a.dng"), dir.join("b.dng"));
    for p in [&a, &b] {
        amb_testkit::dng::write(p, &ramp, &Default::default()).unwrap();
    }
    crate::info::change_info(
        &a,
        &InfoChange {
            add_paths: vec!["Places > Europe > Rotterdam".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let cat = Catalog::in_memory();
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    let dry = rename(&cat, "Places|Europe", "Places|EU", true).unwrap();
    assert_eq!(dry.changed.len(), 1);
    assert_eq!(
        crate::info::read_info(&a).keyword_paths,
        ["Places|Europe|Rotterdam"]
    );
    let done = rename(&cat, "Places|Europe", "Places|EU", false).unwrap();
    assert_eq!(done.changed, std::slice::from_ref(&a));
    let info = crate::info::read_info(&a);
    assert_eq!(info.keyword_paths, ["Places|EU|Rotterdam"]);
    assert!(!info.keywords.iter().any(|k| k == "Europe"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_finds_a_keyword_by_its_synonym() {
    use crate::catalog::{Entry, Query, Record};
    let entry = |keywords: &[&str]| Entry {
        path: PathBuf::from("a.dng"),
        record: Record {
            info: PhotoInfo {
                keywords: keywords.iter().map(|k| k.to_string()).collect(),
                ..Default::default()
            },
            ..Default::default()
        },
        offline: false,
    };
    let mut syn = Synonyms::default();
    syn.set(
        "Places|Rotterdam",
        &["R'dam".into(), "the Maas city".into()],
    );
    let q = |text: &str| Query {
        text: Some(text.into()),
        ..Default::default()
    };
    let (rotterdam, paris) = (entry(&["Places", "Rotterdam"]), entry(&["Paris"]));
    // Without synonyms the word finds nothing; with them, the keyword's photos.
    assert!(!q("maas").matches(&rotterdam));
    let with = q("maas").with_synonyms(&syn);
    assert!(with.matches(&rotterdam) && !with.matches(&paris));
    let kw = Query {
        keyword: Some("R'dam".into()),
        ..Default::default()
    }
    .with_synonyms(&syn);
    assert!(kw.matches(&rotterdam) && !kw.matches(&paris));
}

#[test]
fn bad_synonyms_json_is_an_error_not_an_empty_list() {
    let dir = std::env::temp_dir().join(format!("amb-syn-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("keywords.json");
    std::fs::write(&file, "{ not json").unwrap();
    assert!(Synonyms::load(&file).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
}

#[test]
fn a_rename_carries_on_past_a_sidecar_it_cannot_write() {
    let dir = std::env::temp_dir().join(format!("amb-kwbad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ramp = amb_testkit::patterns::generate("ramp").unwrap();
    let (a, b) = (dir.join("a.dng"), dir.join("b.dng"));
    for p in [&a, &b] {
        amb_testkit::dng::write(p, &ramp, &Default::default()).unwrap();
        crate::info::change_info(
            p,
            &InfoChange {
                add_paths: vec!["Places > Europe".into()],
                ..Default::default()
            },
        )
        .unwrap();
    }
    let cat = Catalog::in_memory();
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    // b's sidecar turns to garbage of the same size and time, so the
    // catalogue still has its old record but the file can't be rewritten.
    let side = amb_engine::sidecar_path(&b);
    let (len, when) = {
        let m = std::fs::metadata(&side).unwrap();
        (m.len() as usize, m.modified().unwrap())
    };
    std::fs::write(&side, vec![0u8; len]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&side)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let done = rename(&cat, "Places|Europe", "Places|EU", false).unwrap();
    assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
    assert_eq!(done.changed.len(), 1);
    assert_eq!(
        crate::info::read_info(&a).keyword_paths,
        ["Places|EU"],
        "the good photo still changed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_path_with_thousands_of_parts_is_cut_to_the_depth_limit() {
    let long = vec!["a"; 5_000].join("|");
    assert_eq!(parse_path(&long).len(), MAX_KEYWORD_DEPTH);
    // The tree built from a sidecar holding it is that deep, not deeper.
    let mut i = PhotoInfo::default();
    i.keyword_paths.push(long);
    let nodes = tree([&i], &Synonyms::default());
    let mut depth = 0;
    let mut level = &nodes;
    while let Some(n) = level.first() {
        depth += 1;
        level = &n.children;
    }
    assert_eq!(depth, MAX_KEYWORD_DEPTH);
}

#[test]
fn several_edits_go_through_in_one_pass_and_see_each_other() {
    let dir = std::env::temp_dir().join(format!("amb-kwmany-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ramp = amb_testkit::patterns::generate("ramp").unwrap();
    let a = dir.join("a.dng");
    amb_testkit::dng::write(&a, &ramp, &Default::default()).unwrap();
    crate::info::change_info(
        &a,
        &InfoChange {
            add_keywords: vec!["cat".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let cat = Catalog::in_memory();
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    let rename = |from: &str, to: &str| Edit::Rename {
        from: from.into(),
        to: to.into(),
    };
    // cat becomes feline, then feline becomes animal: the second edit finds
    // what the first made, and the photo is written once for each.
    let edits = [rename("cat", "feline"), rename("feline", "animal")];
    let written = std::cell::Cell::new(0);
    let write = |p: &Path, e: &Edit| {
        written.set(written.get() + 1);
        crate::info::change_info(
            p,
            &InfoChange {
                keyword_edit: Some(e.clone()),
                ..Default::default()
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    };
    let seen = std::sync::Mutex::new(Vec::new());
    let report = apply_edits(&cat, &edits, false, &write, &|d, t| {
        seen.lock().unwrap().push((d, t))
    })
    .unwrap();
    assert_eq!((report.changed.len(), written.get()), (1, 2));
    assert!(report.errors.is_empty());
    assert_eq!(crate::info::read_info(&a).keywords, ["animal"]);
    assert_eq!(*seen.lock().unwrap(), [(1, 1)]);
    let _ = std::fs::remove_dir_all(&dir);
}
