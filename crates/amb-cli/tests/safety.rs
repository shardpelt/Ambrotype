// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb safety` end to end: verify stores checksums, a flipped byte under an
//! unchanged date is damage (exit code 1), backup-check and space report.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn amb(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(args)
        .arg("--catalog")
        .arg(dir.join("catalog.sqlite"))
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("HOME", dir)
        .env("APPDATA", dir.join("config"))
        .output()
        .expect("amb runs")
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!("{e}: {}", String::from_utf8_lossy(&out.stderr));
    })
}

#[test]
fn verify_finds_a_flipped_byte_and_exits_1() {
    let dir: PathBuf = std::env::temp_dir().join(format!("amb-cli-safety-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let photos = dir.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    let photo = photos.join("photo.dng");
    let made = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(["testimage", "ramp"])
        .arg(&photo)
        .output()
        .unwrap();
    assert!(made.status.success());
    let folder = photos.to_str().unwrap();

    let first = amb(&dir, &["safety", "verify", folder, "--json"]);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let r = json(&first);
    assert_eq!(
        (r["checked"].as_u64(), r["new"].as_u64()),
        (Some(1), Some(1))
    );

    // A backup folder with a good copy; the catalogue's checksum is the original's.
    let backup = dir.join("backup");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::copy(&photo, backup.join("photo.dng")).unwrap();
    let ok = amb(
        &dir,
        &[
            "safety",
            "backup-check",
            backup.to_str().unwrap(),
            folder,
            "--json",
        ],
    );
    assert!(ok.status.success());
    assert_eq!(json(&ok)["found"], 1);

    let space = amb(&dir, &["safety", "space", "--json"]);
    assert!(space.status.success());
    let _ = json(&space)["by_folder"].as_array().expect("by_folder");

    // Flip the last byte and put the modified time back.
    let before = std::fs::metadata(&photo).unwrap().modified().unwrap();
    let mut bytes = std::fs::read(&photo).unwrap();
    *bytes.last_mut().unwrap() ^= 0xFF;
    std::fs::write(&photo, bytes).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&photo)
        .unwrap()
        .set_modified(before)
        .unwrap();

    let bad = amb(&dir, &["safety", "verify", folder, "--json"]);
    assert_eq!(bad.status.code(), Some(1));
    let r = json(&bad);
    assert_eq!(r["damaged"].as_array().map(Vec::len), Some(1));
    assert!(r["damaged"][0].as_str().unwrap().ends_with("photo.dng"));

    // The catalogue's checksum is the original's, so the backup still counts as good.
    let still = amb(
        &dir,
        &[
            "safety",
            "backup-check",
            backup.to_str().unwrap(),
            folder,
            "--json",
        ],
    );
    assert!(still.status.success());
    assert_eq!(json(&still)["found"], 1);

    // A backup without the photo: missing, exit 1.
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let none = amb(
        &dir,
        &[
            "safety",
            "backup-check",
            empty.to_str().unwrap(),
            folder,
            "--json",
        ],
    );
    assert_eq!(none.status.code(), Some(1));
    assert_eq!(json(&none)["missing"].as_array().map(Vec::len), Some(1));

    let made = amb(&dir, &["safety", "backup-catalogue"]);
    assert!(made.status.success());
    let path = String::from_utf8_lossy(&made.stdout);
    assert!(Path::new(path.trim()).is_file(), "{path}");
    let _ = std::fs::remove_dir_all(&dir);
}
