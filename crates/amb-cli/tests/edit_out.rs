// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb edit --out` never replaces another photo's sidecar.

#[path = "common/launch.rs"]
mod launch;

#[test]
fn edit_out_onto_another_photos_sidecar_is_refused() {
    let dir = std::env::temp_dir().join(format!("amb-cli-edit-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let theirs = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";
    for f in ["a.NEF", "b.NEF", "c.jpg"] {
        std::fs::write(dir.join(f), "photo").unwrap();
    }
    let kept = ["b.xmp", "b.copy-2.xmp", "c.jpg.xmp"];
    for f in kept.iter().chain(&["a.xmp", "other.xmp"]) {
        std::fs::write(dir.join(f), theirs).unwrap();
    }
    std::fs::write(
        dir.join("c.json"),
        r#"[{"cmd":"set_param","name":"Exposure2012","value":1}]"#,
    )
    .unwrap();
    let edit = |out: &str, more: &[&str]| {
        launch::amb()
            .args(["edit", "a.xmp", "--commands", "c.json", "--out", out])
            .args(more)
            .current_dir(&dir)
            .output()
            .expect("amb runs")
    };
    for out in kept {
        for more in [&[][..], &["--dry-run"]] {
            let done = edit(out, more);
            let why = String::from_utf8_lossy(&done.stderr);
            assert_eq!(done.status.code(), Some(1), "{out}: {why}");
            assert!(why.contains(out) && why.contains("new name"), "{why}");
            assert_eq!(std::fs::read_to_string(dir.join(out)).unwrap(), theirs);
        }
    }
    // A photo that keeps its edit inside has no sidecar yet: a new one would
    // hide that edit. One with only a rating inside has none to hide.
    for (photo, tag) in [("d.dng", "crs:Contrast2012"), ("e.dng", "xmp:Rating")] {
        let packet = format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\" {tag}=\"3\"/></rdf:RDF></x:xmpmeta>"
        );
        std::fs::write(dir.join(photo), packet).unwrap();
    }
    let done = edit("d.xmp", &[]);
    let why = String::from_utf8_lossy(&done.stderr);
    assert_eq!(done.status.code(), Some(1), "{why}");
    assert!(
        why.contains("d.xmp") && !dir.join("d.xmp").exists(),
        "{why}"
    );
    // The input itself, a file no photo owns and a new name are written.
    for out in ["a.xmp", "other.xmp", "new.xmp", "e.xmp"] {
        let done = edit(out, &[]);
        assert!(
            done.status.success(),
            "{out}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        let written = std::fs::read_to_string(dir.join(out)).unwrap();
        assert!(written.contains("Exposure2012"), "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
