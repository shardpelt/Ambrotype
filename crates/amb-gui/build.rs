// SPDX-License-Identifier: GPL-3.0-or-later
use std::fmt::Write;

fn main() {
    // The hub's starter presets ship with the app, for the Preset Library
    // when the hub can't be reached or lists none.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/hub/presets");
    println!("cargo:rerun-if-changed={}", dir.display());
    // A missing or unreadable folder, or one with no presets, fails the build:
    // a release without starter presets must not get made by accident.
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            e.unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .path()
        })
        .collect();
    files.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp")));
    assert!(!files.is_empty(), "{} holds no .xmp presets", dir.display());
    files.sort();
    let mut out = String::from("&[\n");
    for p in files {
        let stem = p.file_stem().unwrap().to_string_lossy();
        let full = p.canonicalize().unwrap();
        // {:?} escapes a quote or backslash in the name.
        writeln!(
            out,
            "    ({:?}, include_str!({:?})),",
            format!("preset-{stem}"),
            full.display()
        )
        .unwrap();
    }
    out.push(']');
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("bundled_presets.rs");
    std::fs::write(dest, out).unwrap();
    tauri_build::build()
}
