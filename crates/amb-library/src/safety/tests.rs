use super::*;
use crate::catalog::Catalog;
use std::sync::atomic::AtomicBool;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-safety-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn go() -> AtomicBool {
    AtomicBool::new(false)
}

fn run(cat: &Catalog, dir: &Path) -> VerifyReport {
    let opts = VerifyOptions {
        folders: vec![dir.to_path_buf()],
        only_older_than_days: 0,
    };
    verify(cat, &opts, &|_, _| {}, &go()).unwrap()
}

/// Rewrite `path` with `bytes` and give it back its old modified time.
fn rewrite_keeping_time(path: &Path, bytes: &[u8]) {
    let before = std::fs::metadata(path).unwrap().modified().unwrap();
    std::fs::write(path, bytes).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(before)
        .unwrap();
}

#[test]
fn verify_stores_new_files_then_finds_damage_changes_and_missing() {
    let dir = temp_dir("verify");
    let cat = Catalog::in_memory();
    let (a, b, c) = (dir.join("a.jpg"), dir.join("b.jpg"), dir.join("c.jpg"));
    for p in [&a, &b, &c] {
        std::fs::write(p, b"0123456789").unwrap();
    }
    // Missing means gone from the catalogue's photos.
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    let r = run(&cat, &dir);
    assert_eq!((r.checked, r.new, r.changed), (3, 3, 0));
    assert!(r.damaged.is_empty() && r.missing.is_empty());
    assert_eq!(r.bytes, 30);

    let r = run(&cat, &dir);
    assert_eq!((r.checked, r.new, r.changed), (3, 0, 0));
    assert!(r.damaged.is_empty() && r.missing.is_empty());

    // One byte flipped, same size, same date: damage. Twice, so it stays.
    rewrite_keeping_time(
        &a,
        b"0123456789"
            .map(|x| if x == b'5' { b'X' } else { x })
            .as_slice(),
    );
    // Longer: an edit by some app.
    std::fs::write(&b, b"0123456789 and more").unwrap();
    std::fs::remove_file(&c).unwrap();
    for _ in 0..2 {
        let r = run(&cat, &dir);
        assert_eq!(r.damaged, vec![a.clone()]);
        assert_eq!(r.missing, vec![c.clone()]);
    }
    // The edit was stored the first time; the second run saw it unchanged.
    let r = run(&cat, &dir);
    assert_eq!(r.changed, 0);
    // The photos were not touched.
    assert_eq!(std::fs::read(&b).unwrap(), b"0123456789 and more");
}

#[test]
fn verify_counts_a_changed_file_once() {
    let dir = temp_dir("changed");
    let cat = Catalog::in_memory();
    let a = dir.join("a.jpg");
    std::fs::write(&a, b"one").unwrap();
    run(&cat, &dir);
    std::fs::write(&a, b"one and two").unwrap();
    let r = run(&cat, &dir);
    assert_eq!((r.changed, r.damaged.len()), (1, 0));
}

#[test]
fn verify_skips_files_checked_lately_and_can_stop() {
    let dir = temp_dir("older");
    let cat = Catalog::in_memory();
    std::fs::write(dir.join("a.jpg"), b"x").unwrap();
    run(&cat, &dir);
    let opts = VerifyOptions {
        folders: vec![dir.clone()],
        only_older_than_days: 1,
    };
    let r = verify(&cat, &opts, &|_, _| {}, &go()).unwrap();
    assert_eq!((r.checked, r.skipped), (0, 1));
    let stopped = AtomicBool::new(true);
    let r = verify(
        &cat,
        &VerifyOptions {
            folders: vec![dir],
            ..Default::default()
        },
        &|_, _| {},
        &stopped,
    )
    .unwrap();
    assert!(r.stopped && r.checked == 0);
}

#[test]
fn backup_check_finds_good_altered_and_absent_copies() {
    let dir = temp_dir("photos");
    let bak = temp_dir("backup");
    let cat = Catalog::in_memory();
    let (good, altered, absent) = (
        dir.join("good.jpg"),
        dir.join("altered.jpg"),
        dir.join("absent.jpg"),
    );
    for p in [&good, &altered, &absent] {
        std::fs::write(p, b"photo-bytes").unwrap();
    }
    run(&cat, &dir);
    std::fs::create_dir_all(bak.join("2026/07")).unwrap();
    std::fs::write(bak.join("2026/07/good.jpg"), b"photo-bytes").unwrap();
    std::fs::write(bak.join("altered.jpg"), b"photo-BYTES").unwrap();
    let r = check_backup(&cat, std::slice::from_ref(&dir), &bak, &|_, _| {}, &go()).unwrap();
    assert_eq!(r.found, 1);
    assert_eq!(r.different, vec![altered]);
    assert_eq!(r.missing, vec![absent]);
    assert!(check_backup(&cat, &[dir], &bak.join("nope"), &|_, _| {}, &go()).is_err());
}

#[test]
fn space_sums_by_folder_year_and_camera_biggest_first() {
    let cat = Catalog::in_memory();
    cat.with_db(|db| {
        for (path, folder, size, captured, camera) in [
            ("/a/1.nef", "/a", 300, Some("2025-05-01 10:00:00"), Some("NIKON D750")),
            ("/a/2.nef", "/a", 100, Some("2026-05-01 10:00:00"), Some("NIKON D750")),
            ("/b/3.jpg", "/b", 500, None, None),
        ] {
            db.execute(
                "INSERT INTO photos (path, folder, size, modified, sidecar_size, sidecar_modified, record, captured, camera)
                 VALUES (?1, ?2, ?3, 0, -1, -1, '{}', ?4, ?5)",
                rusqlite::params![path, folder, size, captured, camera],
            )
            .unwrap();
        }
    });
    let s = space(&cat);
    assert_eq!(
        s.by_folder,
        vec![("/b".to_string(), 500, 1), ("/a".to_string(), 400, 2)]
    );
    assert_eq!(s.by_year[0], ("Unknown".to_string(), 500, 1));
    assert_eq!(s.by_year[1], ("2025".to_string(), 300, 1));
    assert_eq!(s.by_camera[0], ("Unknown".to_string(), 500, 1));
    assert_eq!(s.by_camera[1], ("NIKON D750".to_string(), 400, 2));
}

#[test]
fn catalogue_backup_is_made_once_a_week_and_five_are_kept() {
    let dir = temp_dir("catalogue");
    let file = dir.join("catalog.sqlite");
    let cat = Catalog::open(&file).unwrap();
    // Empty: nothing worth a backup yet.
    assert!(!dir.join("backups").exists());
    std::fs::write(dir.join("p.jpg"), b"x").unwrap();
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    drop(cat);
    let cat = Catalog::open(&file).unwrap();
    let made = backup::backups(&dir.join("backups"));
    assert_eq!(made.len(), 1, "made on opening");
    drop(cat);
    Catalog::open(&file).unwrap();
    assert_eq!(
        backup::backups(&dir.join("backups")).len(),
        1,
        "not again within a week"
    );
    // The copy is a catalogue with the photo in it.
    let copy = made[0].clone();
    let n: i64 = rusqlite::Connection::open(&copy)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM photos", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);

    let backups = dir.join("backups");
    for d in 1..=8 {
        std::fs::write(backups.join(format!("catalog-2020-01-0{d}.db")), b"old").unwrap();
    }
    backup::prune(&backups, 5);
    let left = backup::backups(&backups).len();
    assert_eq!(left, 5);
    assert!(backups.join("catalog-2020-01-08.db").exists());
    assert!(!backups.join("catalog-2020-01-01.db").exists());
}

#[test]
fn backup_catalogue_by_hand_makes_a_dated_file() {
    let dir = temp_dir("hand");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    let copy = backup_catalogue(&cat).unwrap();
    let name = copy.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("catalog-20") && name.ends_with(".db"),
        "{name}"
    );
    assert!(backup_catalogue(&Catalog::in_memory()).is_err());
}

fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (y, m, d) = backup::civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

#[test]
fn a_backup_leaves_another_programs_partial_alone() {
    let dir = temp_dir("partial");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    let theirs = backups.join("catalog-1.partial");
    std::fs::write(&theirs, b"half").unwrap();
    let copy = backup_catalogue(&cat).unwrap();
    assert_eq!(std::fs::read(&theirs).unwrap(), b"half");
    assert_ne!(std::fs::read(&copy).unwrap(), b"half");
    assert!(
        !backups
            .join(format!("catalog-{}.partial", std::process::id()))
            .exists()
    );
}

#[test]
fn a_backup_leaves_a_fixed_name_partial_alone_and_keeps_the_old_copy_when_it_fails() {
    let dir = temp_dir("fixed-partial");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    let backups = dir.join("backups");
    let today_copy = backups.join(format!("catalog-{}.db", today()));
    backup_catalogue(&cat).unwrap();
    std::fs::write(&today_copy, b"older backup").unwrap();
    // A leftover under the fixed name an older version used.
    let fixed = backups.join("catalog.partial");
    std::fs::write(&fixed, b"half").unwrap();
    backup_catalogue(&cat).unwrap();
    assert_eq!(std::fs::read(&fixed).unwrap(), b"half");
    assert_ne!(std::fs::read(&today_copy).unwrap(), b"older backup");

    // The copy can't be made (a folder sits at this process's partial name):
    // the previous backup is still there, untouched. A delete between the
    // copy and the rename can't be seen from here, only one before it.
    std::fs::write(&today_copy, b"older backup").unwrap();
    let partial = backups.join(format!("catalog-{}.partial", std::process::id()));
    std::fs::create_dir_all(partial.join("x")).unwrap();
    assert!(backup_catalogue(&cat).is_err());
    assert_eq!(std::fs::read(&today_copy).unwrap(), b"older backup");
}

#[test]
fn a_failed_rename_keeps_what_was_there_and_leaves_no_partial() {
    let dir = temp_dir("rename");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    // A non-empty folder where today's file goes: the rename can't succeed.
    let target = dir.join("backups").join(format!("catalog-{}.db", today()));
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("keep"), b"x").unwrap();
    assert!(backup_catalogue(&cat).is_err());
    assert!(target.join("keep").exists());
    let partial = format!("catalog-{}.partial", std::process::id());
    assert!(!dir.join("backups").join(partial).exists());
    assert!(dir.join("backups/last-error").exists());
}

#[test]
fn auto_waits_a_day_after_a_failure() {
    let dir = temp_dir("retry");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    let photos = dir.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::write(photos.join("a.jpg"), b"a").unwrap();
    cat.scan(std::slice::from_ref(&photos)).unwrap();
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    let marker = backups.join("last-error");
    std::fs::write(&marker, b"disk full").unwrap();
    backup::auto(&cat);
    assert!(backup::backups(&backups).is_empty(), "skipped");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 3600);
    std::fs::File::options()
        .write(true)
        .open(&marker)
        .unwrap()
        .set_modified(old)
        .unwrap();
    backup::auto(&cat);
    assert_eq!(backup::backups(&backups).len(), 1, "ran");
    assert!(!marker.exists(), "a good backup clears the error");
}

#[test]
fn the_backup_copies_the_users_own_files_within_caps() {
    let dir = temp_dir("config");
    let cat = Catalog::open(&dir.join("catalog.sqlite")).unwrap();
    std::fs::create_dir_all(dir.join("collections")).unwrap();
    std::fs::write(dir.join("collections/x.json"), b"{}").unwrap();
    std::fs::write(dir.join("keywords.json"), b"[]").unwrap();
    std::fs::write(dir.join("notes.txt"), b"no").unwrap();
    backup_catalogue(&cat).unwrap();
    let cfg = dir.join("backups").join(format!("config-{}", today()));
    assert!(cfg.join("collections/x.json").exists());
    assert!(cfg.join("keywords.json").exists());
    assert!(!cfg.join("notes.txt").exists());
    // A file past the cap is skipped.
    std::fs::write(dir.join("big.json"), vec![b' '; 100]).unwrap();
    backup::copy_config(&dir, &dir.join("backups"), "2020-01-01", 100, 50).unwrap();
    let small = dir.join("backups/config-2020-01-01");
    assert!(small.join("keywords.json").exists());
    assert!(!small.join("big.json").exists());
    // And the number of files is capped.
    backup::copy_config(&dir, &dir.join("backups"), "2020-01-02", 1, 50).unwrap();
    let n = std::fs::read_dir(dir.join("backups/config-2020-01-02"))
        .unwrap()
        .count();
    assert_eq!(n, 1);
}

#[test]
fn civil_dates() {
    assert_eq!(backup::civil_from_days(0), (1970, 1, 1));
    assert_eq!(backup::civil_from_days(20_648), (2026, 7, 14));
}

#[test]
fn verify_also_checks_a_raw_s_jpeg_and_the_sidecars() {
    let dir = temp_dir("twins");
    let cat = Catalog::in_memory();
    for f in [
        "IMG_1.NEF",
        "IMG_1.JPG",
        "IMG_1.xmp",
        "plain.jpg",
        "plain.jpg.xmp",
    ] {
        std::fs::write(dir.join(f), f.as_bytes()).unwrap();
    }
    cat.scan(std::slice::from_ref(&dir)).unwrap();
    let r = run(&cat, &dir);
    assert_eq!((r.checked, r.new), (5, 5), "{r:?}");
    // A flipped bit in the JPEG is found.
    rewrite_keeping_time(&dir.join("IMG_1.JPG"), b"IMG_1.JPX");
    let r = run(&cat, &dir);
    assert_eq!(r.damaged, [dir.join("IMG_1.JPG")]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_backup_check_lists_a_missing_jpeg_and_sidecar() {
    let dir = temp_dir("twins-backup");
    let (lib, backup) = (dir.join("lib"), dir.join("backup"));
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&backup).unwrap();
    for f in ["IMG_1.NEF", "IMG_1.JPG", "IMG_1.xmp"] {
        std::fs::write(lib.join(f), f.as_bytes()).unwrap();
    }
    std::fs::copy(lib.join("IMG_1.NEF"), backup.join("IMG_1.NEF")).unwrap();
    let cat = Catalog::in_memory();
    cat.scan(std::slice::from_ref(&lib)).unwrap();
    let r = check_backup(&cat, std::slice::from_ref(&lib), &backup, &|_, _| {}, &go()).unwrap();
    assert_eq!(r.found, 1, "{r:?}");
    let mut missing = r.missing.clone();
    missing.sort();
    assert_eq!(missing, [lib.join("IMG_1.JPG"), lib.join("IMG_1.xmp")]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn verify_counts_a_folder_it_could_not_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("unreadable");
    let locked = dir.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(dir.join("a.jpg"), b"a").unwrap();
    std::fs::write(locked.join("b.jpg"), b"b").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok();
    let r = run(&Catalog::in_memory(), &dir);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !readable {
        assert_eq!((r.checked, r.unreadable), (1, 1), "{r:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_disk_and_the_ordinary_read_agree() {
    let dir = std::env::temp_dir().join(format!("amb-on-disk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.bin");
    for len in [0, 1, 511, 4096, 4097, CHUNK_BYTES, CHUNK_BYTES + 1] {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
        std::fs::write(&f, bytes).unwrap();
        let plain = sha256_file(&f, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(sha256_on_disk(&f).unwrap().0, plain, "{len} bytes");
    }
    assert!(sha256_on_disk(&dir.join("none")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
