// SPDX-License-Identifier: GPL-3.0-or-later
//! Import's tests.

use super::*;
use amb_protocol::sidecar;
use std::sync::atomic::{AtomicBool, Ordering};

/// A stop that is never pressed.
static NO_STOP: AtomicBool = AtomicBool::new(false);

#[test]
fn export_names_come_from_the_template() {
    let dir = std::env::temp_dir().join(format!("amb-import-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let photo = dir.join("IMG_0001.dng");
    std::fs::write(&photo, b"not a raw").unwrap();
    assert_eq!(file_name("{name}", &photo, 1).unwrap(), "IMG_0001");
    assert_eq!(file_name("trip_{seq}", &photo, 7).unwrap(), "trip_0007");
    // The file's time when there's no EXIF; a name with a slash is cleaned.
    let n = file_name("{yyyy}/{name}", &photo, 1).unwrap();
    assert!(n.ends_with("-IMG_0001") && !n.contains('/'), "{n}");
    assert!(file_name("{nope}", &photo, 1).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("amb-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn dates_and_templates() {
    assert_eq!(When::from_unix(1_760_097_600).text(), "2025-10-10 12:00:00");
    assert_eq!(When::from_unix(0).text(), "1970-01-01 00:00:00");
    let w = When::from_exif("2026:05:04 07:08:09").unwrap();
    assert_eq!(
        expand(
            "{yyyy}/{yy}{mm}{dd}_{hh}{min}{ss}_{seq}_{name}",
            "IMG_1",
            &w,
            7,
            "X100V"
        ),
        "2026/260504_070809_0007_IMG_1"
    );
    assert!(When::from_exif("0000:00:00 00:00:00").is_none());
    assert!(
        check_template("{yyyy}-{month}")
            .unwrap_err()
            .contains("{month}")
    );
    assert!(check_template("{yyyy").is_err());
    assert_eq!(clean(" a:b/c. "), "a-b-c");
}

#[test]
fn plans_groups_renames_and_skips_duplicates() {
    let root = temp("plan");
    let card = root.join("card/DCIM/100CANON");
    let lib = root.join("photos");
    write(&card.join("IMG_0002.CR2"), b"raw two");
    write(&card.join("IMG_0002.JPG"), b"jpeg two");
    write(
        &card.join("IMG_0002.xmp"),
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="3"/></rdf:RDF></x:xmpmeta>"#,
    );
    write(&card.join("IMG_0002.copy-2.xmp"), b"a virtual copy");
    write(&card.join("IMG_0001.CR2"), b"raw one");
    write(&card.join("phone.jpg"), b"phone photo");
    write(
        &card.join("phone.jpg.xmp"),
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="2"/></rdf:RDF></x:xmpmeta>"#,
    );
    write(&card.join("notes.txt"), b"not a photo");
    write(&card.join(".hidden.CR2"), b"hidden");
    // Same name already in the library, different photo: renamed.
    // Same name and bytes: skipped.
    let options = ImportOptions {
        folder: "shoot".into(),
        ..ImportOptions::default()
    };
    write(&lib.join("shoot/IMG_0001.CR2"), b"raw one");
    write(&lib.join("shoot/IMG_0002.CR2"), b"another photo");
    let plan = plan(&root.join("card"), &lib, &options).unwrap();
    assert_eq!(plan.len(), 3, "{plan:#?}");
    let phone = plan
        .iter()
        .find(|p| p.files[0].0.ends_with("phone.jpg"))
        .unwrap();
    assert!(
        phone.files[1].1.ends_with("shoot/phone.jpg.xmp"),
        "{phone:#?}"
    );
    let one = plan
        .iter()
        .find(|p| p.files[0].0.ends_with("IMG_0001.CR2"))
        .unwrap();
    assert!(one.skip.as_deref().unwrap().contains("already imported"));
    let two = plan
        .iter()
        .find(|p| p.files[0].0.ends_with("IMG_0002.CR2"))
        .unwrap();
    assert!(two.skip.is_none());
    let dests: Vec<String> = two
        .files
        .iter()
        .map(|(_, d)| d.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(dests.len(), 4);
    assert!(
        dests.contains(&"IMG_0002-2.copy-2.xmp".to_string()),
        "{dests:?}"
    );
    assert!(
        dests.iter().all(|d| d.starts_with("IMG_0002-2.")),
        "{dests:?}"
    );

    let report = run(
        &plan,
        &ImportOptions {
            keywords: vec!["trip".into()],
            ..options.clone()
        },
        &NO_STOP,
        &mut |_, _, _| {},
    );
    assert_eq!((report.imported, report.skipped), (2, 1), "{report:?}");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let shoot = lib.join("shoot");
    assert_eq!(
        std::fs::read(shoot.join("IMG_0002-2.JPG")).unwrap(),
        b"jpeg two"
    );
    let xmp = std::fs::read_to_string(shoot.join("IMG_0002-2.xmp")).unwrap();
    let phone = sidecar::read_info(&std::fs::read_to_string(shoot.join("phone.jpg.xmp")).unwrap());
    assert_eq!(
        (phone.keywords, phone.rating),
        (vec!["trip".to_string()], Some(2))
    );
    assert!(!shoot.join("phone.xmp").exists());
    let info = sidecar::read_info(&xmp);
    assert_eq!(
        (info.keywords, info.rating),
        (vec!["trip".to_string()], Some(3))
    );
    assert_eq!(report.folders, std::slice::from_ref(&shoot));
    // No temporary files left; a second run imports nothing new.
    assert!(
        std::fs::read_dir(&shoot)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with('.'))
    );
    let again = super::plan(&root.join("card"), &lib, &options).unwrap();
    assert!(again.iter().all(|p| p.skip.is_some()), "{again:#?}");
    // Numbered names: a new photo first in line moves every number, but
    // the photos already imported are still found.
    let numbered = ImportOptions {
        name: "s_{seq}".into(),
        ..options.clone()
    };
    let first = super::plan(&root.join("card"), &lib, &numbered).unwrap();
    run(&first, &numbered, &NO_STOP, &mut |_, _, _| {});
    write(&card.join("IMG_0000.CR2"), b"raw zero");
    let mtime = std::fs::metadata(card.join("IMG_0001.CR2"))
        .unwrap()
        .modified()
        .unwrap();
    std::fs::File::options()
        .write(true)
        .open(card.join("IMG_0000.CR2"))
        .unwrap()
        .set_modified(mtime - std::time::Duration::from_secs(3600))
        .unwrap();
    let next = super::plan(&root.join("card"), &lib, &numbered).unwrap();
    let fresh: Vec<_> = next.iter().filter(|p| p.skip.is_none()).collect();
    assert_eq!(fresh.len(), 1, "{next:#?}");
    assert!(fresh[0].files[0].0.ends_with("IMG_0000.CR2"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn presets_and_backup_copies() {
    let root = temp("preset");
    let card = root.join("card");
    let lib = root.join("photos");
    write(&card.join("A.CR2"), b"raw a");
    write(&card.join("B.CR2"), b"raw b");
    // B was edited in the camera's app already: its edit stays.
    write(
        &card.join("B.xmp"),
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:Exposure2012="-1.00"/></rdf:RDF></x:xmpmeta>"#,
    );
    let preset = root.join("bright.xmp");
    write(
        &preset,
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:Exposure2012="+0.80" crs:Contrast2012="+15"/></rdf:RDF></x:xmpmeta>"#,
    );
    let options = ImportOptions {
        folder: String::new(),
        keywords: vec!["trip".into()],
        preset: Some(preset),
        backup: Some(root.join("backup")),
        ..ImportOptions::default()
    };
    let plan = plan(&card, &lib, &options).unwrap();
    let report = run(&plan, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.imported, 2);
    let read = |name: &str| std::fs::read_to_string(lib.join(name)).unwrap();
    let a = amb_presets::xmp::parse_crs(&read("A.xmp")).unwrap();
    assert_eq!(a["Exposure2012"].as_f64(), Some(0.8));
    assert_eq!(a["Contrast2012"].as_f64(), Some(15.0));
    assert_eq!(sidecar::read_info(&read("A.xmp")).keywords, ["trip"]);
    let b = amb_presets::xmp::parse_crs(&read("B.xmp")).unwrap();
    assert_eq!(b["Exposure2012"].as_f64(), Some(-1.0));
    assert!(!b.contains_key("Contrast2012"));
    // The originals, as they were, in today's backup folder.
    let day = std::fs::read_dir(root.join("backup"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    assert!(
        day.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Imported on ")
    );
    assert_eq!(std::fs::read(day.join("A.CR2")).unwrap(), b"raw a");
    assert!(day.join("B.xmp").exists());
    // Again: nothing is doubled in the backup.
    run(&plan, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(std::fs::read_dir(&day).unwrap().count(), 3);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn sequence_names_follow_capture_order() {
    let root = temp("seq");
    let card = root.join("card");
    write(&card.join("b.nef"), b"b");
    write(&card.join("a.nef"), b"a");
    // Without EXIF the modified time orders them: b first.
    let early = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let late = early + std::time::Duration::from_secs(60);
    for (name, t) in [("b.nef", early), ("a.nef", late)] {
        std::fs::File::options()
            .write(true)
            .open(card.join(name))
            .unwrap()
            .set_modified(t)
            .unwrap();
    }
    let options = ImportOptions {
        folder: "{yyyy}-{mm}".into(),
        name: "trip_{seq}".into(),
        first_number: 9,
        ..ImportOptions::default()
    };
    let plan = plan(&card, &root.join("lib"), &options).unwrap();
    let names: Vec<String> = plan
        .iter()
        .map(|p| {
            let (src, dst) = &p.files[0];
            format!(
                "{} {}",
                src.file_name().unwrap().to_string_lossy(),
                // `/` between folders on every system, for the comparison.
                dst.strip_prefix(root.join("lib"))
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            )
        })
        .collect();
    assert_eq!(
        names,
        ["b.nef 2023-11/trip_0009.nef", "a.nef 2023-11/trip_0010.nef"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A card with A.CR2 (+ A.JPG, A.xmp) and B.CR2, and an empty library.
fn small_card(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = temp(name);
    let card = root.join("card");
    write(&card.join("A.CR2"), b"raw a");
    write(&card.join("A.JPG"), b"jpeg a");
    write(
        &card.join("A.xmp"),
        b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>",
    );
    write(&card.join("B.CR2"), b"raw b!");
    let lib = root.join("lib");
    (root, card, lib)
}

fn flat(extra: impl FnOnce(&mut ImportOptions)) -> ImportOptions {
    let mut o = ImportOptions {
        folder: String::new(),
        ..ImportOptions::default()
    };
    extra(&mut o);
    o
}

fn moving_with_backup(root: &Path) -> ImportOptions {
    flat(|o| {
        o.mode = ImportMode::Move;
        o.backup = Some(root.join("backup"));
    })
}

#[test]
fn move_deletes_the_originals_after_the_copy() {
    let (root, card, lib) = small_card("move");
    let options = flat(|o| o.mode = ImportMode::Move);
    let plan = plan(&card, &lib, &options).unwrap();
    let report = run(&plan, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.imported, 2);
    for f in ["A.CR2", "A.JPG", "A.xmp", "B.CR2"] {
        assert!(!card.join(f).exists(), "{f} should be gone from the card");
        assert!(lib.join(f).is_file(), "{f} should be in the library");
    }
    assert_eq!(std::fs::read(lib.join("A.CR2")).unwrap(), b"raw a");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn copy_leaves_the_originals_and_a_skipped_duplicate_keeps_its_source() {
    let (root, card, lib) = small_card("movekeep");
    let copy = flat(|_| {});
    let first = plan(&card, &lib, &copy).unwrap();
    run(&first, &copy, &NO_STOP, &mut |_, _, _| {});
    assert!(card.join("A.CR2").exists());
    // Already there: moving skips both and deletes nothing.
    let mv = flat(|o| o.mode = ImportMode::Move);
    let again = plan(&card, &lib, &mv).unwrap();
    assert!(again.iter().all(|p| p.skip.is_some()));
    let report = run(&again, &mv, &NO_STOP, &mut |_, _, _| {});
    assert_eq!((report.imported, report.skipped), (0, 2));
    assert!(card.join("A.CR2").exists() && card.join("B.CR2").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn move_with_a_backup_deletes_only_after_the_backup_is_written() {
    let (root, card, lib) = small_card("movebackup");
    let options = moving_with_backup(&root);
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!card.join("A.CR2").exists());
    let day = std::fs::read_dir(root.join("backup"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(day.join("A.CR2")).unwrap(), b"raw a");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_backup_that_fails_leaves_the_originals_where_they_are() {
    let (root, card, lib) = small_card("movebackupfail");
    // A file where the backup folder should be.
    write(&root.join("backup"), b"in the way");
    let options = moving_with_backup(&root);
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(!report.errors.is_empty());
    assert!(card.join("A.CR2").exists() && card.join("B.CR2").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_move_whose_copy_is_stored_wrong_keeps_the_original() {
    let (root, card, lib) = small_card("movebadcopy");
    crate::safety::bad_disk::add(&lib);
    let options = flat(|o| o.mode = ImportMode::Move);
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(
        report.errors.iter().any(|e| e.contains("doesn't match")),
        "{report:?}"
    );
    assert!(card.join("A.CR2").exists() && card.join("B.CR2").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_move_whose_backup_is_stored_wrong_keeps_the_originals() {
    let (root, card, lib) = small_card("movebadbackup");
    crate::safety::bad_disk::add(&root.join("backup"));
    let options = moving_with_backup(&root);
    let planned = plan(&card, &lib, &options).unwrap();
    // A new backup, then the same one already there.
    for _ in 0..2 {
        let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("no backup copy") && e.contains("doesn't match")),
            "{report:?}"
        );
        assert!(card.join("A.CR2").exists() && card.join("B.CR2").exists());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_edit_saved_during_an_import_keeps_the_originals() {
    use crate::safety::bad_disk;
    let (root, card, lib) = small_card("movesaved");
    bad_disk::set(bad_disk::Fault::SavedMeanwhile, &card.join("A.xmp"));
    let options = moving_with_backup(&root);
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(report.errors.len(), 1, "{report:?}");
    assert!(report.errors[0].contains("changed during the import"));
    assert_eq!(std::fs::read(card.join("A.xmp")).unwrap(), b"a new edit");
    assert!(card.join("A.CR2").is_file() && !card.join("B.CR2").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_move_whose_copies_cannot_be_proven_keeps_the_originals() {
    // The library's copy, then only the backup's.
    for unproven in ["lib", "backup"] {
        let (root, card, lib) = small_card(&format!("moveunproven-{unproven}"));
        crate::safety::bad_disk::add_unproven(&root.join(unproven));
        let options = moving_with_backup(&root);
        let planned = plan(&card, &lib, &options).unwrap();
        let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
        assert!(report.errors.is_empty(), "{report:?}");
        assert_eq!(report.imported, 2);
        let mut kept = report.kept.clone();
        kept.sort();
        let all = ["A.CR2", "A.JPG", "A.xmp", "B.CR2"].map(|f| card.join(f));
        assert_eq!(kept, all);
        assert!(all.iter().all(|f| f.is_file()));
        assert!(lib.join("A.CR2").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn a_lost_answer_stops_a_photos_removals() {
    use crate::safety::bad_disk::{self, Fault};
    let (root, card, lib) = small_card("movelost");
    bad_disk::set(Fault::LostAnswer, &card.join("A.CR2"));
    let options = flat(|o| o.mode = ImportMode::Move);
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(report.errors.len(), 1, "{report:?}");
    assert!(card.join("A.JPG").is_file() && card.join("A.xmp").is_file());
    assert!(!card.join("B.CR2").exists() && lib.join("A.CR2").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

/// Importing from the backup folder, with that folder as the backup.
#[test]
fn a_backup_that_is_the_original_keeps_it() {
    let (root, card, lib) = small_card("backup-self");
    let copy = flat(|o| o.backup = Some(root.join("backup")));
    let planned = plan(&card, &lib, &copy).unwrap();
    run(&planned, &copy, &NO_STOP, &mut |_, _, _| {});
    let day = std::fs::read_dir(root.join("backup"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let options = moving_with_backup(&root);
    let lib2 = root.join("lib2");
    let planned = plan(&day, &lib2, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.contains("the original itself")),
        "{report:?}"
    );
    assert!(day.join("A.CR2").is_file() && day.join("B.CR2").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_copy_under_way_is_young_however_old_the_photo() {
    let (root, card, lib) = small_card("young-temp");
    let from = card.join("A.CR2");
    old(&from);
    let time = |f: &Path| std::fs::metadata(f).unwrap().modified().unwrap();
    let tmp = lib.join(".A.CR2.1.amb-import");
    std::fs::create_dir_all(&lib).unwrap();
    run::copy_into(&from, &tmp).unwrap();
    assert!(time(&tmp).elapsed().unwrap().as_secs() < 600);
    // The finished copy has the photo's time.
    copy_file(&from, &lib.join("A.CR2")).unwrap();
    assert_eq!(time(&lib.join("A.CR2")), time(&from));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_leftover_of_another_photo_with_the_same_name_is_kept() {
    let (root, card, lib) = small_card("leftover-same-name");
    let other = lib.join(".A.CR2.4711.amb-import");
    write(&other, b"raw of another card");
    write(&lib.join(".B.CR2.4711.amb-import"), b"raw");
    old(&other);
    old(&lib.join(".B.CR2.4711.amb-import"));
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(report.cleared, 1, "{report:?}");
    assert!(other.exists());
    assert!(!lib.join(".B.CR2.4711.amb-import").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_empty_sidecar_in_place_is_replaced_by_the_real_one() {
    let (root, card, lib) = small_card("empty-sidecar");
    write(&lib.join("A.CR2"), b"raw a");
    write(&lib.join("A.xmp"), b"");
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(
        std::fs::read(lib.join("A.xmp")).unwrap(),
        std::fs::read(card.join("A.xmp")).unwrap()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_the_picked_photos_are_planned() {
    let (root, card, lib) = small_card("only");
    let options = flat(|o| o.only = vec!["b.cr2".into()]);
    let planned = plan(&card, &lib, &options).unwrap();
    assert_eq!(planned.len(), 1);
    assert!(planned[0].files[0].0.ends_with("B.CR2"));
    let by_path = flat(|o| o.only = vec![card.join("A.CR2").display().to_string()]);
    let planned = plan(&card, &lib, &by_path).unwrap();
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0].files.len(), 3, "A's companions come with it");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn leftovers_of_a_cut_off_import_are_cleared_and_not_taken_for_photos() {
    let (root, card, lib) = small_card("leftover");
    // A whole copy that never got renamed, and a half one.
    write(&lib.join(".A.CR2.amb-import"), b"raw a");
    write(&lib.join(".B.CR2.amb-import"), b"raw");
    write(&lib.join(".hidden-of-the-user"), b"keep me");
    old(&lib.join(".A.CR2.amb-import"));
    old(&lib.join(".B.CR2.amb-import"));
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    assert!(
        planned.iter().all(|p| p.skip.is_none()),
        "a leftover isn't an imported photo"
    );
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!((report.imported, report.cleared), (2, 2), "{report:?}");
    assert!(!lib.join(".A.CR2.amb-import").exists());
    assert!(lib.join(".hidden-of-the-user").exists());
    assert_eq!(std::fs::read(lib.join("A.CR2")).unwrap(), b"raw a");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_leftover_of_a_photo_not_in_this_import_is_kept() {
    let (root, card, lib) = small_card("leftover-other");
    // Whole, and its original may be gone: nothing here can make it again.
    let other = lib.join(".Z.CR2.4711.amb-import");
    write(&other, b"raw z");
    write(&lib.join(".A.CR2.4711.amb-import"), b"raw");
    old(&other);
    old(&lib.join(".A.CR2.4711.amb-import"));
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(report.cleared, 1, "{report:?}");
    assert!(other.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn moving_a_folder_into_itself_loses_nothing() {
    let root = temp("self");
    let card = root.join("card");
    write(&card.join("IMG_1.CR2"), b"the only raw");
    write(&card.join("img_1.xmp"), b"<x/>");
    let options = flat(|o| o.mode = ImportMode::Move);
    let planned = plan(&card, &card, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(card.join("IMG_1.CR2").exists(), "{planned:?} {report:?}");
    assert!(card.join("img_1.xmp").exists());
    // Nor when a plan says so all the same, by another spelling.
    let raw = card.join("IMG_1.CR2");
    let same = vec![Planned {
        files: vec![(raw.clone(), card.join("..").join("card").join("IMG_1.CR2"))],
        captured: String::new(),
        skip: None,
    }];
    run(&same, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(std::fs::read(&raw).unwrap(), b"the only raw");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_stopped_import_imports_nothing_more_and_carries_on_when_run_again() {
    let (root, card, lib) = small_card("stop");
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let stop = AtomicBool::new(true);
    let report = run(&planned, &options, &stop, &mut |_, _, _| {});
    assert!(report.stopped);
    assert_eq!(report.imported, 0);
    assert!(!lib.join("A.CR2").exists());
    // Stop after the first photo.
    let stop = AtomicBool::new(false);
    let report = run(&planned, &options, &stop, &mut |done, _, _| {
        if done == 0 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert!(report.stopped);
    assert_eq!(report.imported, 1);
    // Again: the one in place is skipped, the other comes.
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!(
        (report.imported, report.skipped, report.stopped),
        (1, 1, false)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_copy_with_a_flipped_byte_is_not_proven_and_its_original_stays() {
    let (root, card, lib) = small_card("verify");
    let planned = plan(&card, &lib, &flat(|o| o.mode = ImportMode::Move)).unwrap();
    let p = planned
        .iter()
        .find(|p| p.files[0].0.ends_with("B.CR2"))
        .unwrap();
    let (from, to) = &p.files[0];
    let mut bytes = std::fs::read(from).unwrap();
    // The same size, so only the bytes tell.
    bytes[0] ^= 1;
    write(to, &bytes);
    assert!(run::verify_copy(from, to).is_err());
    let mut report = Report::default();
    assert!(run::copies_verified(p, "B.CR2", &mut report).is_none());
    assert!(report.errors[0].contains("B.CR2"), "{:?}", report.errors);
    assert!(from.exists());
    // A true copy passes.
    std::fs::copy(from, to).unwrap();
    assert!(run::verify_copy(from, to).is_ok());
    let _ = std::fs::remove_dir_all(&root);
}

/// Make a file look two hours old.
fn old(path: &Path) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(7200))
        .unwrap();
}

#[cfg(unix)]
#[test]
fn a_read_only_original_imports_and_its_copy_is_writable() {
    use std::os::unix::fs::PermissionsExt;
    let (root, card, lib) = small_card("readonly");
    std::fs::set_permissions(card.join("B.CR2"), std::fs::Permissions::from_mode(0o444)).unwrap();
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!((report.imported, report.errors.len()), (2, 0), "{report:?}");
    // The protect mark is the card's, not the library's.
    let copy = std::fs::metadata(lib.join("B.CR2")).unwrap();
    assert!(!copy.permissions().readonly());
    assert_eq!(std::fs::read(lib.join("B.CR2")).unwrap(), b"raw b!");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_photo_missing_its_sidecar_is_not_taken_for_imported() {
    let (root, card, lib) = small_card("partial");
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    // The cut-off import: A's raw is there, its sidecar never was.
    std::fs::remove_file(lib.join("A.xmp")).unwrap();
    let again = plan(&card, &lib, &options).unwrap();
    let a = again
        .iter()
        .find(|p| p.files[0].0.ends_with("A.CR2"))
        .unwrap();
    assert!(a.skip.is_none(), "{again:#?}");
    let report = run(&again, &options, &NO_STOP, &mut |_, _, _| {});
    assert!(report.errors.is_empty(), "{report:?}");
    assert!(lib.join("A.xmp").exists());
    // Whole now: a third run has nothing left to do.
    assert!(
        plan(&card, &lib, &options)
            .unwrap()
            .iter()
            .all(|p| p.skip.is_some())
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_failed_copy_leaves_no_temporary_file() {
    let (root, card, lib) = small_card("failcopy");
    std::fs::create_dir_all(&lib).unwrap();
    // The source is a folder: opening it for reading works, copying fails.
    let bad = card.join("dir.CR2");
    std::fs::create_dir_all(&bad).unwrap();
    assert!(run::copy_file(&bad, &lib.join("dir.CR2")).is_err());
    assert!(
        std::fs::read_dir(&lib)
            .unwrap()
            .flatten()
            .all(|e| !is_leftover(&e.file_name().to_string_lossy()))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_fresh_temporary_file_may_be_another_import_s_and_is_left() {
    let (root, card, lib) = small_card("fresh-temp");
    // Both the start of their originals, so only the age tells them apart.
    write(&lib.join(".A.CR2.4242.amb-import"), b"raw");
    write(&lib.join(".B.CR2.4243.amb-import"), b"raw");
    old(&lib.join(".B.CR2.4243.amb-import"));
    let options = flat(|_| {});
    let planned = plan(&card, &lib, &options).unwrap();
    let report = run(&planned, &options, &NO_STOP, &mut |_, _, _| {});
    assert_eq!((report.imported, report.cleared), (2, 1), "{report:?}");
    assert!(lib.join(".A.CR2.4242.amb-import").exists());
    assert!(!lib.join(".B.CR2.4243.amb-import").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_copy_never_replaces_a_file_that_is_there() {
    let (root, card, lib) = small_card("no-replace");
    write(&lib.join("B.CR2"), b"somebody else's");
    assert!(run::copy_file(&card.join("B.CR2"), &lib.join("B.CR2")).is_err());
    assert_eq!(
        std::fs::read(lib.join("B.CR2")).unwrap(),
        b"somebody else's"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_on_the_card_is_skipped_and_named() {
    use std::os::unix::fs::PermissionsExt;
    let (root, card, lib) = small_card("unreadable");
    let locked = card.join("System Volume Information");
    write(&locked.join("x.CR2"), b"hidden");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok();
    let planned = plan_with_unreadable(&card, &lib, &flat(|_| {}));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        // Running as root: a locked folder opens anyway.
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    let planned = planned.unwrap();
    assert_eq!(planned.photos.len(), 2);
    assert_eq!(planned.unreadable, [locked]);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_folder_link_up_the_tree_does_not_list_photos_again() {
    let (root, card, lib) = small_card("loop");
    std::os::unix::fs::symlink(&card, card.join("loop")).unwrap();
    // A link to a sibling folder, on purpose: its photos are listed once.
    write(&root.join("elsewhere").join("C.CR2"), b"raw c");
    std::os::unix::fs::symlink(root.join("elsewhere"), card.join("more")).unwrap();
    let planned = plan(&card, &lib, &flat(|_| {})).unwrap();
    let mut names: Vec<String> = planned
        .iter()
        .map(|p| {
            p.files[0]
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["A.CR2", "B.CR2", "C.CR2"], "{planned:#?}");
    let _ = std::fs::remove_dir_all(&root);
}
