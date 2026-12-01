// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb mcp` end to end: the real binary over stdio, on a synthetic DNG.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Server {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Server {
    fn start() -> Server {
        Server::start_in(None)
    }

    /// With its own config folder (where AI-free mode is saved), if given.
    fn start_in(config: Option<&std::path::Path>) -> Server {
        let mut command = Command::new(env!("CARGO_BIN_EXE_amb"));
        if let Some(config) = config {
            command.env("XDG_CONFIG_HOME", config).env("HOME", config);
        }
        let mut child = command
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("amb mcp starts");
        let out = BufReader::new(child.stdout.take().unwrap());
        Server {
            child,
            out,
            next: 1,
        }
    }

    fn send(&mut self, msg: Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(reply["id"], id, "{reply}");
        reply
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )["result"]
            .clone()
    }
}

fn text(result: &Value) -> String {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn edit_describe_preview_and_export_over_stdio() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let photo = dir.join("a.dng");
    amb_testkit::dng::write(
        &photo,
        &amb_testkit::patterns::generate("ramp").unwrap(),
        &Default::default(),
    )
    .unwrap();
    let p = photo.display().to_string();

    let mut s = Server::start();
    let init = s.request(
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {} }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "ambrotype");
    s.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // A dry run writes nothing; the real edit writes the sidecar.
    let cmds = json!([{ "cmd": "set_param", "name": "Exposure2012", "value": 0.7 }]);
    let dry = s.tool(
        "edit_photo",
        json!({ "photo": p, "commands": cmds, "dry_run": true }),
    );
    assert!(text(&dry).contains("dry run"), "{dry}");
    assert!(!dir.join("a.xmp").exists());
    let done = s.tool("edit_photo", json!({ "photo": p, "commands": cmds }));
    assert!(text(&done).contains("Exposure2012"), "{done}");
    assert!(dir.join("a.xmp").is_file());
    let quick = s.tool("edit_photo", json!({ "photo": p, "do": "exp+=0.1 con=20" }));
    assert_eq!(
        text(&quick),
        "Exposure2012 +0.7→+0.8\nContrast2012 0→+20\nsaved a.xmp"
    );

    let flagged = s.tool(
        "set_photo_info",
        json!({ "photo": p, "rating": 4, "flag": "pick", "add_keywords": ["test"] }),
    );
    assert!(flagged.get("isError").is_none(), "{flagged}");
    let described = s.tool("describe_photo", json!({ "photo": p }));
    let d: Value = serde_json::from_str(&text(&described)).unwrap();
    assert_eq!(
        (d["rating"].clone(), d["flag"].clone()),
        (json!(4), json!("pick"))
    );
    assert!(d["edit"].to_string().contains("Exposure2012"), "{d}");
    let listed: Value = serde_json::from_str(&text(&s.tool(
        "list_photos",
        json!({ "folder": dir.display().to_string() }),
    )))
    .unwrap();
    assert_eq!(listed["photos"].as_array().unwrap().len(), 1);
    assert_eq!(listed["photos"][0]["edited"], true);

    // Numbers instead of a picture.
    let stats = text(&s.tool("photo_stats", json!({ "photo": p })));
    assert!(
        stats.contains("L* p1 ") && stats.contains("midtone cast"),
        "{stats}"
    );

    // A preview comes back as a JPEG image.
    let preview = s.tool("render_preview", json!({ "photo": p, "long_edge": 256 }));
    assert!(preview.get("isError").is_none(), "{preview}");
    let image = &preview["content"][0];
    assert_eq!(image["type"], "image");
    assert!(
        image["data"].as_str().unwrap().starts_with("/9j/"),
        "not a JPEG"
    );

    // Export, then refuse to overwrite.
    let out = dir.join("out.jpg").display().to_string();
    let exported = s.tool(
        "export_photo",
        json!({ "photo": p, "out": out, "long_edge": 300 }),
    );
    assert!(exported.get("isError").is_none(), "{exported}");
    assert!(dir.join("out.jpg").is_file());
    // Match the photo's tone to the exported JPEG (a look it already has).
    let matched = text(&s.tool(
        "match_look",
        json!({ "photo": p, "references": [out], "parts": ["tone"] }),
    ));
    assert!(matched.starts_with("look distance"), "{matched}");
    assert!(matched.contains("not applied"), "{matched}");
    let again = s.tool("export_photo", json!({ "photo": p, "out": out }));
    assert_eq!(again["isError"], true);
    // Even told to overwrite, never the photo itself or its sidecar.
    let before = std::fs::read(&photo).unwrap();
    for own in [p.clone(), dir.join("a.xmp").display().to_string()] {
        let own_file = s.tool(
            "export_photo",
            json!({ "photo": p, "out": own, "overwrite": true }),
        );
        assert_eq!(own_file["isError"], true, "{own_file}");
    }
    assert_eq!(std::fs::read(&photo).unwrap(), before);

    drop(s.child.stdin.take());
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_photos_returns_a_page_and_the_total() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..500 {
        std::fs::write(dir.join(format!("p{i:03}.nef")), b"x").unwrap();
    }
    let mut s = Server::start();
    let folder = dir.display().to_string();
    let mut page = |args: Value| -> Value {
        let mut a = json!({ "folder": folder });
        a.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        serde_json::from_str(&text(&s.tool("list_photos", a))).unwrap()
    };
    let first = page(json!({ "limit": 50 }));
    assert_eq!(first["photos"].as_array().unwrap().len(), 50);
    assert_eq!(first["total"], 500);
    let last = page(json!({ "limit": 50, "offset": 480 }));
    assert_eq!(last["photos"].as_array().unwrap().len(), 20);
    assert!(
        last["photos"][0]["photo"]
            .as_str()
            .unwrap()
            .ends_with("p480.nef")
    );
    // No limit: the default page, not the folder.
    assert_eq!(page(json!({}))["photos"].as_array().unwrap().len(), 200);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ai_free_switched_on_after_the_server_started_is_seen() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-aifree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = dir.join("config");
    std::fs::create_dir_all(&dir).unwrap();
    let photo = dir.join("a.dng");
    amb_testkit::dng::write(
        &photo,
        &amb_testkit::patterns::generate("ramp").unwrap(),
        &Default::default(),
    )
    .unwrap();
    let p = photo.display().to_string();

    let mut s = Server::start_in(Some(&config));
    let edit = |s: &mut Server| {
        s.tool(
            "edit_photo",
            json!({ "photo": p, "do": "subject:exp=+0.5", "dry_run": true }),
        )
    };
    let before = edit(&mut s);
    assert!(!text(&before).contains("AI-free mode is on"), "{before}");
    let on = Command::new(env!("CARGO_BIN_EXE_amb"))
        .args(["ai-free", "on"])
        .env("XDG_CONFIG_HOME", &config)
        .env("HOME", &config)
        .output()
        .unwrap();
    assert!(on.status.success());
    let after = edit(&mut s);
    assert_eq!(after["isError"], true, "{after}");
    assert!(text(&after).contains("AI-free mode is on"), "{after}");

    drop(s.child.stdin.take());
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
