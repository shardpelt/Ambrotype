use super::*;
use amb_protocol::sidecar::{self, PhotoInfo};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-catalog-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(photo: &Path, info: &PhotoInfo) {
    let text = sidecar::with_info(None, info).unwrap();
    sidecar::write_atomic(&amb_engine::sidecar_path(photo), &text).unwrap();
}

fn info(rating: u8, keyword: &str) -> PhotoInfo {
    PhotoInfo {
        rating: Some(rating),
        keywords: vec![keyword.into()],
        ..Default::default()
    }
}

#[test]
fn text_search_finds_a_photo_by_its_place_names() {
    let entry = Entry {
        path: PathBuf::from("x/IMG_1.jpg"),
        record: Record {
            info: PhotoInfo {
                city: Some("Lisbon".into()),
                country: Some("Portugal".into()),
                ..Default::default()
            },
            ..Record::default()
        },
        offline: false,
    };
    let q = |t: &str| Query {
        text: Some(t.into()),
        ..Query::default()
    };
    assert!(q("lisb").matches(&entry) && q("PORTUGAL").matches(&entry));
    assert!(!q("madrid").matches(&entry));
}

#[test]
fn records_follow_the_files() {
    let dir = temp_dir("follow");
    let photo = dir.join("a.jpg");
    std::fs::write(&photo, b"not really a jpeg").unwrap();
    let cat = Catalog::in_memory();
    assert_eq!(cat.record(&photo).info, PhotoInfo::default());
    assert_eq!(
        cat.stats(),
        Stats {
            photos: 1,
            folders: 1
        }
    );

    // Another app writes the sidecar: the change is seen.
    write(&photo, &info(4, "sea"));
    let r = cat.record(&photo);
    assert_eq!(r.info.rating, Some(4));
    assert_eq!(r.info.keywords, ["sea"]);

    // Unchanged files come from the catalogue, not the disk: a record
    // planted in it is what comes back.
    let mut planted = r.clone();
    planted.info.rating = Some(1);
    cat.store(std::iter::once((&photo, stamp(&photo).unwrap(), &planted)));
    assert_eq!(cat.record(&photo).info.rating, Some(1));

    // Gone from its folder: forgotten when the folder is indexed.
    std::fs::remove_file(&photo).unwrap();
    let r = cat.index(&dir, &|_, _| {}).unwrap();
    assert_eq!((r.photos, r.forgotten), (0, 1));
    assert!(cat.all().is_empty());
    assert_eq!(cat.stats().photos, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_catalogue_survives_reopening_and_folders_can_be_forgotten() {
    let dir = temp_dir("reopen");
    let sub = dir.join("2026-07");
    std::fs::create_dir_all(&sub).unwrap();
    let photos = [dir.join("a.jpg"), sub.join("b.jpg")];
    for p in &photos {
        std::fs::write(p, b"x").unwrap();
        write(p, &info(3, "hill"));
    }
    let file = dir.join("catalog.sqlite");
    {
        let cat = Catalog::open(&file).unwrap();
        assert_eq!(cat.records(&photos)[1].info.rating, Some(3));
    }
    let cat = Catalog::open(&file).unwrap();
    assert_eq!(
        cat.stats(),
        Stats {
            photos: 2,
            folders: 2
        }
    );
    assert_eq!(cat.all().len(), 2);
    assert_eq!(cat.forget_folder(&sub), 1);
    assert_eq!(cat.forget_folder(&dir), 1);
    assert_eq!(cat.stats().photos, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn photos_on_an_unplugged_drive_stay_listed_as_offline() {
    let dir = temp_dir("offline");
    let drive = dir.join("drive");
    let shoot = drive.join("2026").join("07");
    std::fs::create_dir_all(&shoot).unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        std::fs::write(shoot.join(name), b"x").unwrap();
    }
    write(&shoot.join("a.jpg"), &info(5, "lake"));
    std::fs::write(drive.join("d.jpg"), b"x").unwrap();
    let cat = Catalog::in_memory();
    let reports = std::sync::Mutex::new(Vec::new());
    let r = cat
        .index(&drive, &|done, total| {
            reports.lock().unwrap().push((done, total))
        })
        .unwrap();
    assert_eq!((r.photos, r.read, r.forgotten, r.offline), (4, 4, 0, false));
    assert_eq!(reports.lock().unwrap().last(), Some(&(4, 4)));
    let counts: Vec<(PathBuf, usize)> = cat
        .folders()
        .into_iter()
        .map(|f| (f.folder, f.photos))
        .collect();
    assert_eq!(counts, [(drive.clone(), 1), (shoot.clone(), 3)]);

    // The drive is unplugged: nothing is forgotten, all of it is offline.
    let away = dir.join("away");
    std::fs::rename(&drive, &away).unwrap();
    assert!(cat.index(&drive, &|_, _| {}).unwrap().offline);
    let all = cat.all();
    assert_eq!(all.len(), 4);
    assert!(all.iter().all(|e| e.offline));
    let a = all.iter().find(|e| e.path.ends_with("a.jpg")).unwrap();
    assert_eq!(a.record.info.rating, Some(5));
    let s = cat.stamp_of(&a.path).unwrap();
    assert_eq!(s.size, 1);
    assert!(s.sidecar_size > 0);
    assert!(cat.folders().iter().all(|f| f.offline));

    // Plugged back in, with one photo deleted meanwhile.
    std::fs::rename(&away, &drive).unwrap();
    std::fs::remove_file(shoot.join("c.jpg")).unwrap();
    let r = cat.index(&drive, &|_, _| {}).unwrap();
    assert_eq!((r.photos, r.read, r.forgotten), (3, 0, 1));
    assert!(cat.all().iter().all(|e| !e.offline));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fixture photo: name, title, rating, keywords, camera, capture time, country.
type Row<'a> = (
    &'a str,
    &'a str,
    u8,
    &'a [&'a str],
    &'a str,
    &'a str,
    &'a str,
);

/// Ten fake photos, stored without files (the catalogue answers from rows).
fn fixture() -> Catalog {
    let cat = Catalog::in_memory();
    let rows: [Row; 10] = [
        (
            "IMG_0001.nef",
            "Lisbon tram",
            5,
            &["travel", "city"],
            "NIKON D750",
            "2026-07-14 10:00:00",
            "Portugal",
        ),
        (
            "IMG_0002.nef",
            "",
            3,
            &["sea"],
            "NIKON D750",
            "2026-07-15 11:00:00",
            "Portugal",
        ),
        (
            "DSC_0003.raf",
            "Harbour at dusk",
            4,
            &["boat", "sea"],
            "X-T5",
            "2026-08-01 20:30:00",
            "Norway",
        ),
        (
            "DSC_0004.raf",
            "",
            1,
            &[],
            "X-T5",
            "2026-08-02 09:00:00",
            "",
        ),
        (
            "wedding-01.dng",
            "The kiss",
            5,
            &["wedding", "people"],
            "Canon R5",
            "2025-06-20 15:00:00",
            "France",
        ),
        (
            "wedding-02.dng",
            "Cake 100% sweet",
            2,
            &["wedding"],
            "Canon R5",
            "2025-06-20 16:00:00",
            "France",
        ),
        (
            "a.jpg",
            "",
            0,
            &["x"],
            "iPhone 15",
            "2024-01-01 00:00:00",
            "",
        ),
        (
            "b.jpg",
            "Say \"cheese\"",
            3,
            &["kids"],
            "iPhone 15",
            "2024-02-10 12:00:00",
            "Spain",
        ),
        (
            "c.jpg",
            "Éclair",
            4,
            &["food"],
            "NIKON Z6",
            "2026-07-30 08:00:00",
            "France",
        ),
        ("d.jpg", "", 0, &[], "NIKON Z6", "2023-12-31 23:59:59", ""),
    ];
    let stamp = Stamp {
        size: 1,
        modified: 1,
        sidecar_size: -1,
        sidecar_modified: -1,
    };
    for (i, (name, title, rating, kw, camera, when, country)) in rows.into_iter().enumerate() {
        let path = PathBuf::from(format!("/lib/{}/{name}", i % 3));
        let record = Record {
            info: PhotoInfo {
                rating: Some(rating).filter(|r| *r > 0),
                title: Some(title.to_string()).filter(|t| !t.is_empty()),
                keywords: kw.iter().map(|k| k.to_string()).collect(),
                country: Some(country.to_string()).filter(|c| !c.is_empty()),
                ..Default::default()
            },
            shot: Shot {
                camera: Some(camera.into()),
                captured: Some(when.into()),
                ..Default::default()
            },
            ..Default::default()
        };
        cat.store(std::iter::once((&path, stamp, &record)));
    }
    cat
}

fn paths(entries: Vec<Entry>) -> Vec<PathBuf> {
    entries.into_iter().map(|e| e.path).collect()
}

#[test]
fn fts5_is_available() {
    assert!(Catalog::in_memory().fts, "the bundled SQLite has FTS5");
}

#[test]
fn find_gives_what_matching_every_photo_gives() {
    let cat = fixture();
    let text = |t: &str| Query {
        text: Some(t.into()),
        ..Default::default()
    };
    let queries = vec![
        text("li"),
        text("lis"),
        text("LISBON"),
        text("wedding"),
        text("img_00"),
        text("100%"),
        text("cheese"),
        text("\"cheese\""),
        text("éclair"),
        text("france"),
        text("nothing like this"),
        Query {
            text: Some("boat".into()),
            also: vec!["sea".into()],
            ..Default::default()
        },
        Query {
            text: Some("bo".into()),
            also: vec!["sea".into()],
            ..Default::default()
        },
        Query {
            keyword: Some("sea".into()),
            ..Default::default()
        },
        Query {
            keyword: Some("Wedding".into()),
            also: vec!["kids".into()],
            ..Default::default()
        },
        Query {
            camera: Some("nikon".into()),
            ..Default::default()
        },
        Query {
            camera: Some("x-t".into()),
            ..Default::default()
        },
        Query {
            lens: Some("50".into()),
            ..Default::default()
        },
        Query {
            rating: Some(4),
            ..Default::default()
        },
        Query {
            rating: Some(0),
            ..Default::default()
        },
        Query {
            from: Some("2026-07-15".into()),
            ..Default::default()
        },
        Query {
            until: Some("2025-06".into()),
            ..Default::default()
        },
        Query {
            until: Some("2026-07-14".into()),
            ..Default::default()
        },
        Query {
            from: Some("2025".into()),
            until: Some("2026-07".into()),
            ..Default::default()
        },
        Query {
            text: Some("sea".into()),
            camera: Some("nikon".into()),
            rating: Some(3),
            from: Some("2026-07".into()),
            ..Default::default()
        },
        Query {
            text: Some("ca".into()),
            rating: Some(2),
            ..Default::default()
        },
        Query::default(),
    ];
    for q in queries {
        let expected = paths(cat.all().into_iter().filter(|e| q.matches(e)).collect());
        assert_eq!(paths(cat.find(&q)), expected, "{q:?}");
    }
    assert_eq!(cat.find(&text("lisbon")).len(), 1);
}

#[test]
fn text_results_follow_forgetting_and_changed_captions() {
    let cat = fixture();
    let q = |t: &str| Query {
        text: Some(t.into()),
        ..Default::default()
    };
    let kiss = PathBuf::from("/lib/1/wedding-01.dng");
    assert_eq!(cat.find(&q("kiss")).len(), 1);
    cat.forget(std::slice::from_ref(&kiss));
    assert!(cat.find(&q("kiss")).is_empty());

    // The caption changes: the old words go, the new ones are found.
    let cake = PathBuf::from("/lib/2/wedding-02.dng");
    let stamp = cat.stamp_of(&cake).unwrap();
    let mut record = cat
        .all()
        .into_iter()
        .find(|e| e.path == cake)
        .unwrap()
        .record;
    record.info.title = Some("Tiramisu".into());
    cat.store(std::iter::once((&cake, stamp, &record)));
    assert!(cat.find(&q("sweet")).is_empty());
    assert_eq!(paths(cat.find(&q("tiramisu"))), [cake]);
    assert_eq!(cat.stats().photos, 9);

    // Forgetting a folder takes its text rows too.
    cat.forget_folder(Path::new("/lib/0"));
    let rows: i64 = cat.with_db(|db| {
        db.query_row("SELECT COUNT(*) FROM photos_text", [], |r| r.get(0))
            .unwrap()
    });
    assert_eq!(rows, cat.stats().photos as i64);
}

#[test]
fn smart_collections_come_from_the_catalogue_only_for_indexed_folders() {
    use crate::smart::{self, Facts, Rule, SmartCollection};
    let dir = temp_dir("smart");
    let sub = dir.join("2026");
    std::fs::create_dir_all(&sub).unwrap();
    let files = [dir.join("a.jpg"), sub.join("b.jpg"), sub.join("c.jpg")];
    for (p, stars) in files.iter().zip([5, 4, 2]) {
        std::fs::write(p, b"x").unwrap();
        write(p, &info(stars, "k"));
    }
    let mut s = SmartCollection::new("Best");
    s.folders = vec![dir.clone()];
    s.rules = vec![Rule {
        field: "rating".into(),
        op: ">=".into(),
        value: 4.into(),
    }];

    let cat = Catalog::in_memory();
    cat.records(&files); // read, but the folder was not indexed whole
    assert!(smart::from_catalog(&cat, &s).is_none());

    cat.index(&dir, &|_, _| {}).unwrap();
    let mut got = smart::from_catalog(&cat, &s).unwrap();
    got.sort();

    // What walking the folder finds.
    let mut walked: Vec<PathBuf> = crate::folder::tree_paths(&dir)
        .unwrap()
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| {
            let r = read(p);
            s.matches(&Facts {
                rating: r.info.rating,
                ..Default::default()
            })
        })
        .collect();
    walked.sort();
    assert_eq!(got, walked);
    assert_eq!(got.len(), 2);

    // A folder below an indexed one is covered; forgetting a part uncovers it.
    s.folders = vec![sub.clone()];
    assert!(smart::from_catalog(&cat, &s).is_some());
    cat.forget_folder(&sub);
    s.folders = vec![dir.clone()];
    assert!(smart::from_catalog(&cat, &s).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_catalogue_file_is_moved_aside_and_a_new_one_started() {
    let dir = temp_dir("damaged");
    let file = dir.join("catalog.sqlite");
    let junk: Vec<u8> = (0..4096u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&file, &junk).unwrap();
    let cat = Catalog::open(&file).unwrap();
    let moved = cat
        .damaged_copy()
        .expect("the junk file was moved")
        .to_path_buf();
    assert!(
        moved.to_string_lossy().contains(".damaged-"),
        "{}",
        moved.display()
    );
    assert_eq!(std::fs::read(&moved).unwrap(), junk);
    assert_eq!(cat.stats().photos, 0);
    drop(cat);
    // The next open finds a sound file.
    assert!(Catalog::open(&file).unwrap().damaged_copy().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scan_finds_damage_inside_and_the_next_start_replaces_the_file() {
    let dir = temp_dir("damaged-inside");
    let photos = dir.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    for i in 0..60 {
        std::fs::write(photos.join(format!("{i:03}.jpg")), b"not read").unwrap();
    }
    let file = dir.join("catalog.sqlite");
    let cat = Catalog::open(&file).unwrap();
    assert_eq!(cat.index(&photos, &|_, _| ()).unwrap().photos, 60);
    let folded = cat.with_db(|db| {
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            r.get::<_, i64>(0)
        })
    });
    assert_eq!(folded.unwrap(), 0);
    drop(cat);
    // Every page of the photos table zeroed; the file still opens.
    let mut bytes = std::fs::read(&file).unwrap();
    let page = 4096;
    for p in bytes.chunks_mut(page).skip(1) {
        if p.windows(8).any(|w| w == b"/photos/") {
            p.fill(0);
        }
    }
    std::fs::write(&file, &bytes).unwrap();

    let cat = Catalog::open(&file).unwrap();
    assert!(cat.damaged_copy().is_none(), "it opens");
    let e = cat.index(&photos, &|_, _| ()).unwrap_err();
    assert!(e.contains("damaged") && e.contains("sidecars"), "{e}");
    drop(cat);

    let cat = Catalog::open(&file).unwrap();
    assert!(cat.damaged_copy().unwrap().is_file(), "kept, not deleted");
    assert_eq!(cat.index(&photos, &|_, _| ()).unwrap().photos, 60);
    assert_eq!(cat.stats().photos, 60);
    drop(cat);
    assert!(Catalog::open(&file).unwrap().damaged_copy().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder nobody can list (a dropped network call, a card's system
/// folder). `None` when this user can list it anyway (root).
#[cfg(unix)]
fn lock(dir: &Path) -> Option<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(dir).is_ok() {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        return None;
    }
    Some(())
}

#[cfg(unix)]
fn unlock(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn an_unreadable_subfolder_keeps_its_rows_and_the_folder_is_not_marked_whole() {
    let dir = temp_dir("unreadable");
    let wedding = dir.join("2024/Wedding");
    std::fs::create_dir_all(&wedding).unwrap();
    let files = [dir.join("a.jpg"), wedding.join("b.jpg")];
    for p in &files {
        std::fs::write(p, b"x").unwrap();
        write(p, &info(3, "k"));
    }
    let cat = Catalog::in_memory();
    let first = cat.index(&dir, &|_, _| {}).unwrap();
    assert_eq!((first.photos, first.unreadable), (2, 0));
    assert!(cat.is_indexed(&dir));
    cat.unmark_indexed(&dir);

    if lock(&wedding).is_none() {
        let _ = std::fs::remove_dir_all(&dir);
        return; // running as root: nothing is unreadable
    }
    let again = cat.index(&dir, &|_, _| {});
    unlock(&wedding);
    let again = again.unwrap();
    assert_eq!(
        (again.photos, again.forgotten, again.unreadable),
        (1, 0, 1),
        "{again:?}"
    );
    // Its photo is still catalogued, and nothing claims the folder is whole.
    assert_eq!(cat.paths_under(&wedding).len(), 1);
    assert!(!cat.is_indexed(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn entries_in_gives_one_folder_with_or_without_its_subfolders() {
    let dir = temp_dir("entries-in");
    let (sub, other) = (dir.join("a/sub"), dir.join("ab"));
    for d in [&sub, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    let files = [dir.join("a/1.jpg"), sub.join("2.jpg"), other.join("3.jpg")];
    for p in &files {
        std::fs::write(p, b"x").unwrap();
        write(p, &info(3, "k"));
    }
    let cat = Catalog::in_memory();
    cat.index(&dir, &|_, _| {}).unwrap();
    let names = |subfolders| -> Vec<String> {
        let mut v: Vec<String> = cat
            .entries_in(&dir.join("a"), subfolders)
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    // "ab" is not under "a": the prefix match needs the separator.
    assert_eq!(names(false), ["1.jpg"]);
    assert_eq!(names(true), ["1.jpg", "2.jpg"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_change_counter_moves_only_when_rows_change() {
    let dir = temp_dir("changes");
    let photo = dir.join("a.jpg");
    std::fs::write(&photo, b"x").unwrap();
    write(&photo, &info(3, "k"));
    let cat = Catalog::in_memory();
    let start = cat.changes();
    cat.index(&dir, &|_, _| {}).unwrap();
    let after_index = cat.changes();
    assert!(after_index > start);
    // Looking again at unchanged files stores nothing.
    cat.index(&dir, &|_, _| {}).unwrap();
    assert_eq!(cat.changes(), after_index);
    cat.forget(std::slice::from_ref(&photo));
    assert!(cat.changes() > after_index);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `Record` with every field filled, as the catalogue stores it. Change
/// the shape of `Record`, `Shot` or `PhotoInfo` and this fails: raise
/// `VERSION`, then paste the new text into `RECORD_GOLDEN`.
fn full_record() -> Record {
    Record {
        info: PhotoInfo {
            rating: Some(4),
            keywords: vec!["a".into()],
            keyword_paths: vec!["x|a".into()],
            label: Some("Red".into()),
            flag: Some(amb_protocol::sidecar::Flag::Pick),
            title: Some("t".into()),
            caption: Some("c".into()),
            creator: Some("cr".into()),
            copyright: Some("co".into()),
            stack: Some(amb_protocol::sidecar::StackRef {
                id: "s".into(),
                top: true,
            }),
            gps: Some("1,2".into()),
            orientation: Some(6),
            city: Some("ci".into()),
            state: Some("st".into()),
            country: Some("cn".into()),
            country_code: Some("CN".into()),
        },
        edited: true,
        shot: Shot {
            captured: Some("2026-01-02 03:04:05".into()),
            camera: Some("cam".into()),
            lens: Some("len".into()),
            iso: Some(100),
            aperture: Some(2.8),
            shutter: Some(0.5),
            focal: Some(35.0),
            camera_gps: Some([1.0, 2.0]),
        },
    }
}

const RECORD_GOLDEN: &str = r#"{"info":{"rating":4,"keywords":["a"],"keyword_paths":["x|a"],"label":"Red","flag":"pick","title":"t","caption":"c","creator":"cr","copyright":"co","stack":{"id":"s","top":true},"gps":"1,2","orientation":6,"city":"ci","state":"st","country":"cn","country_code":"CN"},"edited":true,"shot":{"captured":"2026-01-02 03:04:05","camera":"cam","lens":"len","iso":100,"aperture":2.8,"shutter":0.5,"focal":35.0,"camera_gps":[1.0,2.0]}}"#;

#[test]
fn the_stored_record_shape_matches_its_version() {
    assert_eq!(
        serde_json::to_string(&full_record()).unwrap(),
        RECORD_GOLDEN,
        "the stored record changed shape: raise VERSION (now {VERSION}) and update RECORD_GOLDEN"
    );
    assert_eq!(
        VERSION, 4,
        "VERSION was raised: update this and RECORD_GOLDEN together"
    );
}

#[test]
fn a_row_that_does_not_parse_is_skipped_not_blanked() {
    let dir = temp_dir("badrow");
    let (a, b) = (dir.join("a.jpg"), dir.join("b.jpg"));
    for p in [&a, &b] {
        std::fs::write(p, b"x").unwrap();
        write(p, &info(5, "kept"));
    }
    let cat = Catalog::open(&dir.join("c.sqlite")).unwrap();
    cat.records(&[a.clone(), b.clone()]);
    assert_eq!(cat.all().len(), 2);
    cat.db
        .lock()
        .unwrap()
        .execute(
            "UPDATE photos SET record = '{\"info\":{}}' WHERE path = ?1",
            [key(&b)],
        )
        .unwrap();
    let (found, skipped) = cat.entries_counted("", Vec::new()).unwrap();
    assert_eq!((found.len(), skipped), (1, 1));
    assert_eq!(found[0].path, a);
    assert_eq!(found[0].record.info.rating, Some(5));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prints_and_vectors_come_back_until_the_file_changes() {
    let dir = temp_dir("prints");
    let (a, b) = (dir.join("a.jpg"), dir.join("b.jpg"));
    std::fs::write(&a, b"x").unwrap();
    let cat = Catalog::open(&dir.join("c.sqlite")).unwrap();
    let print = Print {
        dhash: Some(7),
        ..Default::default()
    };
    // b.jpg doesn't exist: nothing is kept for it.
    cat.store_prints(&[(a.clone(), print.clone()), (b.clone(), print.clone())]);
    cat.store_vectors("m", &[(a.clone(), vec![1.0, 2.0]), (b.clone(), vec![3.0])]);
    assert_eq!(cat.prints(&[a.clone(), b.clone()]), [Some(print), None]);
    assert_eq!(
        cat.vectors("m", &[a.clone(), b.clone()]),
        [Some(vec![1.0, 2.0]), None]
    );
    assert_eq!(cat.vectors("other", std::slice::from_ref(&a)), [None]);
    std::fs::write(&a, b"longer").unwrap();
    assert_eq!(cat.prints(std::slice::from_ref(&a)), [None]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `cargo test -p amb-library --lib -- --ignored --nocapture prints_20k`
#[test]
#[ignore = "timing"]
fn prints_20k() {
    let dir = temp_dir("prints20k");
    let photos: Vec<PathBuf> = (0..20_000).map(|i| dir.join(format!("{i}.jpg"))).collect();
    for p in &photos {
        std::fs::write(p, b"x").unwrap();
    }
    let cat = Catalog::open(&dir.join("c.sqlite")).unwrap();
    let rows: Vec<(PathBuf, Print)> = photos
        .iter()
        .map(|p| (p.clone(), Print::default()))
        .collect();
    let t = std::time::Instant::now();
    cat.store_prints(&rows);
    let stored = t.elapsed();
    let t = std::time::Instant::now();
    let got = cat.prints(&photos);
    eprintln!("store 20k prints {stored:?}; read {:?}", t.elapsed());
    assert!(got.iter().all(Option::is_some));
    let _ = std::fs::remove_dir_all(&dir);
}

/// E2-8 (review 9): `photo_paths` lists a folder's copies once, but the
/// editor then describes them through `Catalog::records`, whose `stamp`
/// finds each copy's photo with `source_path` and its sidecar with
/// `sidecar_stamp`: each lists the folder and stats every raw in it, so
/// a folder with copies was described in time that grows with its
/// square (debug build: 150 raws with two copies each 0.04 s, 900 raws
/// 1.55 s; 36 times for 6 times the photos). The engine now lists a
/// folder once while it is unchanged.
#[test]
fn a_folder_with_copies_is_described_in_linear_time() {
    let time = |n: usize| {
        let dir = temp_dir(&format!("copies-records-{n}"));
        for i in 0..n {
            std::fs::write(dir.join(format!("IMG_{i}.NEF")), b"x").unwrap();
            for c in [2, 3] {
                std::fs::write(dir.join(format!("IMG_{i}.copy-{c}.xmp")), b"x").unwrap();
            }
        }
        let paths = crate::folder::photo_paths(&dir).unwrap();
        assert_eq!(paths.len(), 3 * n);
        let cat = Catalog::in_memory();
        // The second describe is the editor's every open: all catalogued.
        cat.records(&paths);
        let t = std::time::Instant::now();
        cat.records(&paths);
        let took = t.elapsed().as_secs_f64();
        let _ = std::fs::remove_dir_all(&dir);
        took
    };
    // The best of three each: a busy machine only ever adds time.
    let best = |n| (0..3).map(|_| time(n)).fold(f64::MAX, f64::min);
    let (small, big) = (best(150), best(3000));
    // Twenty times the photos: about 20 times the time if linear, 400 if
    // not. The limit leaves a busy machine room on both sides.
    assert!(
        big < 100.0 * small,
        "150 raws {small:.3} s, 3000 raws {big:.3} s"
    );
}
