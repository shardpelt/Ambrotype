// SPDX-License-Identifier: GPL-3.0-or-later
//! No command writes its output over a photo it reads (S5-1, Z1-140): each
//! one refuses such a `--out`, and still writes to a name of its own.

#[path = "common/launch.rs"]
mod launch;

use std::path::Path;

const RECIPE: &str = "Film Simulation: Classic Negative\n";

fn run(dir: &Path, line: &str) -> std::process::Output {
    let args: Vec<&str> = line.split(' ').collect();
    launch::amb().args(args).current_dir(dir).output().unwrap()
}

/// A scratch folder with the photos the tables name. The `c-002.jpg`,
/// `sheet-002.jpg` and `s-small.jpg` sources are where a numbered page or a
/// smaller copy would go.
fn photos(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("amb-cli-own-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("x")).unwrap();
    for line in [
        "testimage ramp a.dng",
        "testimage negative n.dng",
        "render a.dng p.jpg",
    ] {
        let out = run(&dir, line);
        assert!(out.status.success(), "{line}: {out:?}");
    }
    for copy in ["q.jpg", "c-002.jpg", "sheet-002.jpg", "s-small.jpg"] {
        std::fs::copy(dir.join("p.jpg"), dir.join(copy)).unwrap();
    }
    std::fs::write(dir.join("recipe.txt"), RECIPE).unwrap();
    dir
}

#[test]
fn an_output_naming_a_source_photo_is_refused() {
    let dir = photos("refuse");
    let many = "p.jpg ".repeat(59);
    let sheets = format!("contact {many}sheet-002.jpg --out sheet.jpg");
    // The command, and the source its output would replace.
    let rows = [
        ("print a.dng --out a.dng", "a.dng"),
        ("print a.dng --out ./x/../a.dng", "a.dng"),
        ("contact p.jpg q.jpg --out p.jpg", "p.jpg"),
        (&sheets[..], "sheet-002.jpg"),
        ("collage 3 p.jpg --out ./x/../p.jpg", "p.jpg"),
        (
            "collage 1 p.jpg q.jpg p.jpg c-002.jpg --out c.jpg",
            "c-002.jpg",
        ),
        ("render s-small.jpg s.jpg --small-copy 1M", "s-small.jpg"),
        ("share a.dng --out a.dng", "a.dng"),
        ("negative analyze a.dng n.dng --out n.dng", "n.dng"),
        ("negative strip n.dng --out n.dng", "n.dng"),
        ("negative ring n.dng --out ./x/../n.dng", "n.dng"),
        ("negative wedge n.dng --out n.dng", "n.dng"),
        ("negative pick n.dng --out n.dng", "n.dng"),
        ("auto a.dng --out a.dng", "a.dng"),
        ("match a.dng p.jpg --out p.jpg", "p.jpg"),
        ("fuji recipe.txt a.dng --out a.dng", "a.dng"),
        ("testimage ramp a.dng", "a.dng"),
    ];
    let mut wrong = Vec::new();
    for (line, source) in rows {
        let file = dir.join(source);
        let before = std::fs::read(&file).unwrap();
        let out = run(&dir, line);
        let said = String::from_utf8_lossy(&out.stderr);
        let want = if line.starts_with("testimage") {
            "already exists"
        } else {
            "the original is kept"
        };
        let kept = std::fs::read(&file).is_ok_and(|b| b == before);
        if out.status.success() || !said.contains(want) || !kept {
            let line = line.replace(&many, "… ");
            wrong.push(format!("{line} (kept: {kept}): {}", said.trim()));
            std::fs::write(&file, &before).unwrap();
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_output_of_its_own_is_still_written() {
    let dir = photos("write");
    // The command, and a file it makes. Run twice: an earlier export is
    // written over, as before.
    for (line, made) in [
        ("print a.dng --dpi 72 --out o.pdf", "o.pdf"),
        ("contact p.jpg q.jpg --out o.jpg", "o.jpg"),
        (
            "collage 1 p.jpg q.jpg p.jpg q.jpg --out col.jpg",
            "col-002.jpg",
        ),
        ("render a.dng r.jpg --small-copy 1M", "r-small.jpg"),
        ("share a.dng --out o.html", "o.html"),
        ("negative analyze n.dng --out o.xmp", "o.xmp"),
        ("negative strip n.dng --size 200 --out o.png", "o.png"),
    ] {
        for _ in 0..2 {
            let out = run(&dir, line);
            assert!(out.status.success(), "{line}: {out:?}");
            assert!(dir.join(made).is_file(), "{line}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn print_writes_only_a_pdf() {
    let dir = photos("pdf");
    let out = run(&dir, "print a.dng --out sheet.jpg");
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(".pdf"),
        "{out:?}"
    );
    assert!(!dir.join("sheet.jpg").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
