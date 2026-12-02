// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb print` and `amb contact … .pdf` end to end: valid PDFs, and the
//! lists of papers and layouts.

use std::path::Path;
use std::process::Command;

fn amb(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_amb"))
        .env("HOME", std::env::temp_dir().join("amb-test-home"))
        .env(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("amb-test-home"),
        )
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "amb {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn is_pdf(path: &Path, pages: usize) -> bool {
    let bytes = std::fs::read(path).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    bytes.starts_with(b"%PDF-1.4")
        && bytes.ends_with(b"%%EOF\n")
        && text.contains(&format!("/Count {pages}"))
}

#[test]
fn photos_go_four_to_a_page() {
    let dir = scratch("print");
    for name in ["a.dng", "b.dng", "c.dng", "d.dng", "e.dng"] {
        amb(&dir, &["testimage", "ramp", name]);
    }
    let out = amb(
        &dir,
        &[
            "print",
            ".",
            "--layout",
            "4-up",
            "--dpi",
            "100",
            "--captions",
            "--out",
            "x.pdf",
            "--json",
        ],
    );
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (report["pages"].as_u64(), report["photos"].as_u64()),
        (Some(2), Some(5))
    );
    assert!(is_pdf(&dir.join("x.pdf"), 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_contact_sheet_can_be_one_pdf() {
    let dir = scratch("contact-pdf");
    amb(&dir, &["testimage", "ramp", "a.dng"]);
    amb(&dir, &["testimage", "ramp", "b.dng"]);
    amb(
        &dir,
        &["contact", ".", "--out", "c.pdf", "--paper", "letter"],
    );
    assert!(is_pdf(&dir.join("c.pdf"), 1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_papers_and_layouts_are_listed() {
    let dir = scratch("print-list");
    let out = amb(&dir, &["print", "--list", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["papers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "13x19")
    );
    assert!(
        v["layouts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == "12-up")
    );
    assert!(amb(&dir, &["print", "--list"]).contains("a4"));
    let _ = std::fs::remove_dir_all(&dir);
}
