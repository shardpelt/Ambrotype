use super::model::{fingerprint, try_model};
use super::spec::catalogue;
use super::store::{
    STALE_PART_AGE, choose, chosen, file_of, is_installed, known_task, list, part_path, remove,
    remove_stale_parts,
};
use super::*;
use std::path::PathBuf;

fn checker(w: usize, h: usize, scale: f32) -> Vec<f32> {
    (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let v = if (x / 40 + y / 60) % 2 == 0 { 0.2 } else { 0.7 };
            [v * scale, v * 0.9 * scale, v * 0.8 * scale].map(|c| c.min(1.0))
        })
        .collect()
}

#[test]
fn fingerprints_ignore_exposure_but_not_the_picture() {
    let img = checker(320, 320, 1.0);
    assert_eq!(
        fingerprint(&img, 320, 320),
        fingerprint(&checker(320, 320, 1.3), 320, 320)
    );
    let flipped: Vec<f32> = img.iter().map(|v| 0.9 - v).collect();
    assert_ne!(fingerprint(&img, 320, 320), fingerprint(&flipped, 320, 320));
}

#[test]
fn the_list_has_one_default_per_task_and_free_licences() {
    let all = catalogue();
    for (task, _) in TASKS {
        assert_eq!(
            all.iter().filter(|s| s.task == task && s.default).count(),
            1,
            "{task}"
        );
    }
    let mut ids: Vec<_> = all.iter().map(|s| &s.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "ids are unique");
    for s in &all {
        known_task(&s.task).unwrap();
        assert!(
            // GPL-3.0 fits a GPL-3.0 app (the denoiser, also CC BY 4.0).
            ["Apache-2.0", "MIT", "BSD-3-Clause", "GPL-3.0 or CC BY 4.0"]
                .contains(&s.licence.as_str()),
            "{}",
            s.id
        );
        assert!(
            s.bytes > 0
                && s.sha256.len() == 64
                && (!s.urls.is_empty() || s.archive.as_ref().is_some_and(|a| !a.urls.is_empty())),
            "{}",
            s.id
        );
        assert!(s.source.starts_with("https://"), "{}", s.id);
        assert!(s.seconds > 0.0, "{}", s.id);
        if s.task == "search" {
            // Search models: their text half and tokenizer too.
            assert!(s.search.is_some() && s.files.len() == 2, "{}", s.id);
            for f in &s.files {
                assert!(
                    f.bytes > 0 && f.sha256.len() == 64 && !f.urls.is_empty(),
                    "{}",
                    s.id
                );
            }
        } else if s.task == "objects" {
            // Select Object models: their decoder too.
            assert!(s.files.iter().any(|f| f.name == "decoder.onnx"), "{}", s.id);
        } else if s.task == "denoise" {
            // The Bayer network, and the linear one, from one archive.
            let a = s.archive.as_ref().expect("an archive");
            assert!(a.bytes > 0 && a.sha256.len() == 64 && !a.member.is_empty());
            assert!(
                s.files
                    .iter()
                    .any(|f| f.name == "linear.onnx" && !f.member.is_empty())
            );
        } else if s.task != "remove" && s.task != "faces" {
            // Masks: how much edge detail they keep.
            assert!((1..=5).contains(&s.detail), "{}", s.id);
        }
    }
}

#[test]
fn choosing_needs_an_installed_model_and_removing_goes_back_to_the_default() {
    let dir = std::env::temp_dir().join(format!("amb-ai-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(chosen(&dir, "subject").unwrap().id, "u2netp");
    assert!(choose(&dir, "u2net").is_err());
    assert!(chosen(&dir, "nothing").is_err());
    // A file of the right size stands in for the download.
    std::fs::create_dir_all(&dir).unwrap();
    let big = catalogue().into_iter().find(|s| s.id == "u2net").unwrap();
    std::fs::File::create(file_of(&dir, "u2net"))
        .unwrap()
        .set_len(big.bytes)
        .unwrap();
    choose(&dir, "u2net").unwrap();
    assert_eq!(chosen(&dir, "subject").unwrap().id, "u2net");
    let l = list(&dir);
    let row = l.iter().find(|m| m.spec.id == "u2net").unwrap();
    assert!(row.installed && row.chosen);
    assert!(!l.iter().find(|m| m.spec.id == "u2netp").unwrap().chosen);
    remove(&dir, "u2net").unwrap();
    assert_eq!(chosen(&dir, "subject").unwrap().id, "u2netp");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With the models downloaded (`AMB_MODELS=dir`): each finds a bright
/// disc on a dark ground as the subject.
#[test]
#[ignore]
fn installed_models_find_a_bright_disc() {
    let _g = amb_presets::ai_free::test_lock();
    let dir = PathBuf::from(std::env::var("AMB_MODELS").unwrap());
    let (w, h) = (640, 480);
    let img: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32 - 320.0, (i / w) as f32 - 240.0);
            if x * x + y * y < 120.0 * 120.0 {
                [0.9, 0.5, 0.2]
            } else {
                [0.1, 0.12, 0.15]
            }
        })
        .collect();
    for m in list(&dir)
        .into_iter()
        .filter(|m| m.installed && m.spec.task == "subject")
    {
        let (map, took) = try_model(&dir, &m.spec.id, &img, w, h).unwrap();
        let at = |u: f32, v: f32| {
            map.data[(v * map.height as f32) as usize * map.width + (u * map.width as f32) as usize]
        };
        eprintln!(
            "{}: {took:?} centre {} corner {}",
            m.spec.id,
            at(0.5, 0.5),
            at(0.03, 0.03)
        );
        assert!(at(0.5, 0.5) > 0.7, "{}", m.spec.id);
        assert!(at(0.03, 0.03) < 0.3, "{}", m.spec.id);
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn own(task: &str) -> CustomModel {
    serde_json::from_value(serde_json::json!({"task": task, "name": "Mine", "size": 64})).unwrap()
}

#[test]
fn own_models_are_for_masks_only() {
    let _g = amb_presets::ai_free::test_lock();
    let dir = scratch("own-task");
    let file = dir.join("m.onnx");
    std::fs::write(&file, b"not a model").unwrap();
    for task in ["search", "remove", "objects", "faces", "denoise"] {
        let e = add_custom(&dir, &file, own(task)).unwrap_err();
        assert!(e.contains("subject and people"), "{task}: {e}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_or_huge_own_file_is_an_error() {
    let _g = amb_presets::ai_free::test_lock();
    let dir = scratch("own-file");
    let file = dir.join("m.onnx");
    std::fs::write(&file, b"\x08\x07 truncated").unwrap();
    assert!(add_custom(&dir, &file, own("subject")).is_err());
    // A sparse file one byte over the cap: refused before it is read.
    std::fs::File::create(&file)
        .unwrap()
        .set_len((1 << 30) + 1)
        .unwrap();
    let e = add_custom(&dir, &file, own("subject")).unwrap_err();
    assert!(e.contains("1 GB"), "{e}");
    assert!(!dir.join("custom").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_planted_description_with_a_bad_id_or_size_is_ignored() {
    let _g = amb_presets::ai_free::test_lock();
    let dir = scratch("own-planted");
    std::fs::create_dir_all(dir.join("custom")).unwrap();
    let base = catalogue().into_iter().find(|s| s.id == "u2netp").unwrap();
    let plant = |file: &str, id: &str, size: usize| {
        let mut s = base.clone();
        s.id = id.into();
        s.input.size = size;
        std::fs::write(
            dir.join("custom").join(file),
            serde_json::to_string(&s).unwrap(),
        )
        .unwrap();
    };
    plant("a.json", "own-ok", 64);
    plant("b.json", "../../x", 64);
    plant("c.json", "own-zero", 0);
    plant("d.json", "own-huge", 100_000);
    let ids: Vec<String> = list(&dir)
        .into_iter()
        .filter(|m| m.spec.custom)
        .map(|m| m.spec.id)
        .collect();
    assert_eq!(ids, ["own-ok"]);
    // "OK!" gives the same id: the one there is kept.
    let mut again = own("subject");
    again.name = "OK!".into();
    let file = dir.join("m.onnx");
    std::fs::write(&file, b"not a model").unwrap();
    let e = add_custom(&dir, &file, again).unwrap_err();
    assert!(e.contains("already have a model"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn installing_after_a_not_installed_error_works_at_once() {
    let _g = amb_presets::ai_free::test_lock();
    use amb_engine::subject::MapKind;
    let dir = scratch("finder");
    let find = finder(dir.clone());
    let rgb = vec![0.5f32; 16 * 16 * 3];
    let e = find(MapKind::People, &rgb, 16, 16).err().unwrap();
    assert!(e.contains("install a model"), "{e}");
    // The big default is "installed" (by size); its load now fails for real.
    let spec = chosen(&dir, "people").unwrap();
    std::fs::File::create(file_of(&dir, &spec.id))
        .unwrap()
        .set_len(spec.bytes)
        .unwrap();
    let e = find(MapKind::People, &rgb, 16, 16).err().unwrap();
    assert!(!e.contains("install a model"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

#[test]
fn unpack_checks_before_it_keeps_a_file() {
    let dir = scratch("unpack");
    let zip = dir.join("two.zip");
    let data: &[u8] = include_bytes!("../tests/two.zip");
    std::fs::write(&zip, data).unwrap();
    let to = dir.join("a.bin");
    let part = |name: &str, bytes: u64, sha: &str| {
        vec![(to.clone(), name.to_string(), bytes, sha.to_string())]
    };
    let e = crate::archive::unpack(&zip, &part("a.txt", 5, &"0".repeat(64))).unwrap_err();
    assert!(e.contains("isn't the expected file"), "{e}");
    let e = crate::archive::unpack(&zip, &part("a.txt", 4, HELLO_SHA)).unwrap_err();
    assert!(e.contains("isn't the expected file"), "{e}");
    let e = crate::archive::unpack(&zip, &part("c.txt", 5, HELLO_SHA)).unwrap_err();
    assert!(e.contains("isn't in the archive"), "{e}");
    std::fs::write(&zip, &data[..data.len() - 10]).unwrap();
    assert!(crate::archive::unpack(&zip, &part("a.txt", 5, HELLO_SHA)).is_err());
    let names = || {
        let mut v: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    assert_eq!(names(), ["two.zip"], "a failed check leaves nothing");
    // A leftover .part from a cut-off run does not get in the way.
    std::fs::write(&zip, data).unwrap();
    std::fs::write(to.with_extension("part"), b"junk").unwrap();
    crate::archive::unpack(&zip, &part("a.txt", 5, HELLO_SHA)).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    assert_eq!(names(), ["a.bin", "a.part", "two.zip"], "no temp file left");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unpack_does_not_share_a_temp_name() {
    // The old shared `<file>.part` name: anything there (another install's
    // file, here a folder) must not stop this install.
    let dir = scratch("unpack-shared");
    let zip = dir.join("two.zip");
    std::fs::write(&zip, include_bytes!("../tests/two.zip")).unwrap();
    let to = dir.join("a.bin");
    std::fs::create_dir(to.with_extension("part")).unwrap();
    let parts = vec![(to.clone(), "a.txt".to_string(), 5, HELLO_SHA.to_string())];
    crate::archive::unpack(&zip, &parts).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_one_byte_short_is_not_installed() {
    let dir = scratch("short");
    let spec = catalogue().into_iter().find(|s| s.id == "u2netp").unwrap();
    let f = std::fs::File::create(file_of(&dir, &spec.id)).unwrap();
    f.set_len(spec.bytes - 1).unwrap();
    assert!(!is_installed(&dir, &spec));
    f.set_len(spec.bytes).unwrap();
    assert!(is_installed(&dir, &spec));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_download_s_temp_file_belongs_to_its_process() {
    let part = part_path(&PathBuf::from("/m/yolo.onnx"));
    // Another process has another pid, so another file: they never share one.
    let name = format!("yolo.onnx.{}.part", std::process::id());
    assert_eq!(part, PathBuf::from("/m").join(name));
}

#[test]
fn a_cut_off_download_s_part_file_is_removed_but_a_running_one_stays() {
    let dir = std::env::temp_dir().join(format!("amb-ai-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, age: std::time::Duration| {
        let f = std::fs::File::create(dir.join(name)).unwrap();
        f.set_modified(std::time::SystemTime::now() - age).unwrap();
    };
    let day = std::time::Duration::from_secs(86_400);
    write("m.onnx.111.part", day * 2); // cut off long ago
    write("m.onnx.222.part", std::time::Duration::ZERO); // another process, running
    write("other.onnx.333.part", day * 2); // another model's
    remove_stale_parts(&dir.join("m.onnx"), STALE_PART_AGE);
    assert!(!dir.join("m.onnx.111.part").exists());
    assert!(dir.join("m.onnx.222.part").exists());
    assert!(dir.join("other.onnx.333.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
