// SPDX-License-Identifier: GPL-3.0-or-later
//! The built-in plugins (`amb_plugin::BUILTIN`) are the folders in
//! `plugins/`: a new plugin folder that isn't built in (or has no
//! `plugin.json`), or a built-in id with no folder, fails here. Each entry's
//! three parts (manifest, id, module) must also belong together.

use std::collections::BTreeSet;

#[test]
fn the_built_in_list_matches_the_plugins_folder() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut folders = BTreeSet::new();
    for entry in std::fs::read_dir(&root).unwrap() {
        let dir = entry.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        let manifest = dir.join("plugin.json");
        let text = std::fs::read_to_string(&manifest)
            .unwrap_or_else(|e| panic!("{} has no readable plugin.json: {e}", dir.display()));
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        folders.insert(v["id"].as_str().unwrap().to_string());
    }
    // The ids from the manifests embedded in the list, not the typed ones.
    let built_in: BTreeSet<String> = amb_plugin::BUILTIN
        .iter()
        .map(|(manifest, _, _)| {
            let v: serde_json::Value = serde_json::from_str(manifest).unwrap();
            v["id"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(
        folders, built_in,
        "plugins/ (left) and BUILTIN (right) must hold the same ids"
    );
}

#[test]
fn each_built_in_entry_is_one_plugin() {
    for (manifest, id, wasm) in amb_plugin::BUILTIN {
        let v: serde_json::Value = serde_json::from_str(manifest).unwrap();
        assert_eq!(v["id"], id, "the manifest and the typed id of {id} differ");
        let task = v["kind"] == "task";
        assert_eq!(wasm.is_empty(), task, "{id}: only a task has no module");
    }
}
