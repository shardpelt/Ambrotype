// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb mcp` end to end: the real binary over stdio, on a synthetic DNG.

#[path = "common/launch.rs"]
mod launch;

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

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
    /// Any path is allowed (the tests' photos are in a temp folder).
    fn start_in(config: Option<&std::path::Path>) -> Server {
        Server::spawn(config, true)
    }

    fn spawn(config: Option<&std::path::Path>, any_path: bool) -> Server {
        let mut command = config.map_or_else(launch::amb, launch::amb_in);
        if any_path {
            command.env("AMB_MCP_ANY_PATH", "1");
        } else {
            command.env_remove("AMB_MCP_ANY_PATH");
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
fn list_photos_ends_a_page_by_its_size_and_skips_none() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-long-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let words: String = (0..8)
        .map(|i| format!("<rdf:li>Places|Europe|A rather long keyword number {i}</rdf:li>"))
        .collect();
    let sidecar = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:subject><rdf:Bag>{words}</rdf:Bag></dc:subject>\
         </rdf:Description></rdf:RDF></x:xmpmeta>"
    );
    for i in 0..400 {
        std::fs::write(dir.join(format!("p{i:03}.nef")), b"x").unwrap();
        std::fs::write(dir.join(format!("p{i:03}.xmp")), &sidecar).unwrap();
    }
    let mut s = Server::start();
    let (mut offset, mut seen) = (0, Vec::new());
    loop {
        let args = json!({ "folder": dir.display().to_string(), "offset": offset });
        let reply = text(&s.tool("list_photos", args));
        assert!(reply.len() < 62_000, "{} characters", reply.len());
        let page: Value = serde_json::from_str(&reply).unwrap();
        for p in page["photos"].as_array().unwrap() {
            assert_eq!(p["keywords"].as_array().unwrap().len(), 8);
            seen.push(p["photo"].as_str().unwrap().to_string());
        }
        match page["next_offset"].as_u64() {
            Some(n) => offset = n,
            None => break,
        }
    }
    assert_eq!(seen.len(), 400);
    seen.dedup();
    assert_eq!(seen.len(), 400);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_photos_takes_digits_and_refuses_other_numbers() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-numbers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..3 {
        std::fs::write(dir.join(format!("p{i}.nef")), b"x").unwrap();
    }
    let mut s = Server::start();
    let folder = dir.display().to_string();
    let reply = s.tool("list_photos", json!({ "folder": folder, "offset": "2" }));
    let page: Value = serde_json::from_str(&text(&reply)).unwrap();
    assert_eq!(page["photos"].as_array().unwrap().len(), 1, "{page}");
    for bad in [json!(-1), json!(1.5), json!("two"), json!(true)] {
        let reply = s.tool("list_photos", json!({ "folder": folder, "offset": bad }));
        assert!(text(&reply).contains("whole number"), "{bad}: {reply}");
        let reply = s.tool("list_photos", json!({ "folder": folder, "limit": bad }));
        assert!(text(&reply).contains("whole number"), "{bad}: {reply}");
    }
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
    let on = launch::amb_in(&config)
        .args(["ai-free", "on"])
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

fn photo_in(dir: &std::path::Path) -> String {
    let photo = dir.join("a.dng");
    amb_testkit::dng::write(
        &photo,
        &amb_testkit::patterns::generate("ramp").unwrap(),
        &Default::default(),
    )
    .unwrap();
    photo.display().to_string()
}

#[test]
fn paths_outside_the_library_are_refused_and_the_setting_is_named() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = dir.join("config");
    let lib = dir.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let inside = photo_in(&lib);
    let mut s = Server::spawn(Some(&config), false);
    for (tool, args) in [
        ("describe_photo", json!({ "photo": "/etc/hostname" })),
        ("list_photos", json!({ "folder": "/etc" })),
        ("describe_photo", json!({ "photo": inside })),
        (
            "match_look",
            json!({ "photo": inside, "references": ["/etc/hostname"] }),
        ),
    ] {
        let r = s.tool(tool, args);
        assert_eq!(r["isError"], true, "{tool}: {r}");
        assert!(text(&r).contains("AMB_MCP_ANY_PATH"), "{r}");
    }
    // Once the folder is a library folder, its photos are there to use.
    let file = launch::editor_dir(&config).join("library-folders.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        json!({ "format": "ambrotype-library-folders/1", "folders": [lib] }).to_string(),
    )
    .unwrap();
    let r = s.tool("describe_photo", json!({ "photo": inside }));
    assert!(r.get("isError").is_none(), "{r}");
    // A file to write and a preset to read are paths too.
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    for (tool, args) in [
        (
            "export_photo",
            json!({ "photo": inside, "out": outside.join("x.jpg") }),
        ),
        (
            "render_preview",
            json!({ "photo": inside, "preset": "/etc/hostname" }),
        ),
        (
            "photo_stats",
            json!({ "photo": inside, "preset": "/etc/hostname" }),
        ),
    ] {
        let r = s.tool(tool, args);
        assert_eq!(r["isError"], true, "{tool}: {r}");
        assert!(text(&r).contains("AMB_MCP_ANY_PATH"), "{tool}: {r}");
    }
    assert!(!outside.join("x.jpg").exists());
    drop(s.child.stdin.take());
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_input_gets_an_error_and_the_server_goes_on() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = photo_in(&dir);
    let mut s = Server::start();
    // A line with bytes that are not UTF-8, then a request.
    s.child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"\xff\xfe{\n")
        .unwrap();
    let mut line = String::new();
    s.out.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["error"]["code"], -32700, "{reply}");
    assert!(s.request("ping", json!({}))["result"].is_object());
    // A batch is answered as a batch.
    s.send(json!([
        { "jsonrpc": "2.0", "id": 90, "method": "ping" },
        { "jsonrpc": "2.0", "id": 91, "method": "ping" },
    ]));
    line.clear();
    s.out.read_line(&mut line).unwrap();
    let batch: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(batch.as_array().map(Vec::len), Some(2), "{batch}");
    // A rating out of range is an error, not a cleared rating.
    s.tool("set_photo_info", json!({ "photo": p, "rating": 4 }));
    let r = s.tool("set_photo_info", json!({ "photo": p, "rating": 9 }));
    assert_eq!(r["isError"], true, "{r}");
    let d: Value =
        serde_json::from_str(&text(&s.tool("describe_photo", json!({ "photo": p })))).unwrap();
    assert_eq!(d["rating"], 4);
    // A keyword path is a path, as `amb tag --add` makes it.
    s.tool(
        "set_photo_info",
        json!({ "photo": p, "add_keywords": ["Places > Europe"] }),
    );
    let d: Value =
        serde_json::from_str(&text(&s.tool("describe_photo", json!({ "photo": p })))).unwrap();
    assert!(d["keywords"].to_string().contains("Europe"), "{d}");
    let sidecar = std::fs::read_to_string(dir.join("a.xmp")).unwrap();
    assert!(sidecar.contains("Places|Europe"), "{sidecar}");
    // The AI model tool: the list works, a wrong action is an error.
    let list = s.tool("ai_models", json!({}));
    assert!(text(&list).contains("tasks"), "{list}");
    assert_eq!(
        s.tool("ai_models", json!({ "action": "bake" }))["isError"],
        true
    );
    drop(s.child.stdin.take());
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The call `id` of tool `name`.
fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": arguments } })
}

#[test]
fn a_batch_doesnt_block_the_server_and_its_cancelled_call_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-batch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // A stand-in for the editor, which answers when told to: a slow call.
    let editor = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let file = launch::editor_dir(&dir).join("agent-control.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let port = editor.local_addr().unwrap().port();
    std::fs::write(&file, json!({ "port": port, "token": "t" }).to_string()).unwrap();
    let photo = photo_in(&dir);

    let mut s = Server::start_in(Some(&dir));
    s.send(json!([
        // Changes the edit, so the calls after it wait for it.
        call(1, "editor_run", json!({ "id": "undo" })),
        call(2, "edit_photo", json!({ "photo": photo, "do": "exp=1" })),
        call(3, "settings_reference", json!({})),
    ]));
    let (mut held, _) = editor.accept().unwrap();
    // The first call runs now, and the server still answers and listens.
    s.request("ping", json!({}));
    s.send(
        json!({ "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": 2 } }),
    );
    s.request("ping", json!({}));
    let mut asked = String::new();
    BufReader::new(&held).read_line(&mut asked).unwrap();
    writeln!(held, "{}", json!({ "ok": true })).unwrap();
    let mut line = String::new();
    s.out.read_line(&mut line).unwrap();
    let replies: Value = serde_json::from_str(&line).unwrap();
    let ids: Vec<&Value> = replies
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["id"])
        .collect();
    assert_eq!(ids, [&json!(1), &json!(3)], "{replies}");
    assert!(!dir.join("a.xmp").exists());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn of_two_exports_to_one_name_the_second_is_refused() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-twice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = photo_in(&dir);
    let b = dir.join("b.dng").display().to_string();
    std::fs::copy(&a, &b).unwrap();
    let out = dir.join("out.jpg");
    let mut s = Server::start();
    for (id, photo) in [(1, &a), (2, &b)] {
        let args = json!({ "photo": photo, "out": out, "long_edge": 64 });
        s.send(call(id, "export_photo", args));
    }
    for id in [1, 2] {
        let mut line = String::new();
        s.out.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
        assert_eq!(reply["result"]["isError"] == true, id == 2, "{reply}");
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_render_ends_with_the_server_that_started_it() {
    let dir = std::env::temp_dir().join(format!("amb-mcp-tied-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.png");
    // A child as the server starts one; its stdin closes, as when the server
    // is killed.
    let mut child = launch::amb()
        .env("AMB_ENDS_WITH_PARENT", "1")
        .args(["render", &photo_in(&dir)])
        .arg(&out)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(child.stdin.take());
    assert_eq!(child.wait().unwrap().code(), Some(1));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calls_sent_before_stdin_closes_are_still_answered() {
    let mut s = Server::start();
    for id in 1..=6 {
        s.send(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": "settings_reference", "arguments": {} } }));
    }
    drop(s.child.stdin.take());
    let mut ids: Vec<u64> = (&mut s.out)
        .lines()
        .map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap())
        .map(|reply| reply["id"].as_u64().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
}

/// Z1-188: a sidecar whose drive is away is an error, not a preview or an
/// export without the edit.
#[cfg(unix)]
#[test]
fn a_sidecar_that_is_away_is_said() {
    let dir = std::env::temp_dir().join(format!("amb-cli-mcp-away-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let photo = photo_in(&dir);
    std::os::unix::fs::symlink(dir.join("drive/a.xmp"), dir.join("a.xmp")).unwrap();
    let mut s = Server::start();
    let out = dir.join("out.jpg");
    for (tool, args) in [
        ("render_preview", json!({ "photo": photo })),
        ("photo_stats", json!({ "photo": photo })),
        ("export_photo", json!({ "photo": photo, "out": out })),
    ] {
        let r = s.tool(tool, args);
        assert_eq!(r["isError"], true, "{tool}: {r}");
        assert!(text(&r).contains("can't be reached"), "{tool}: {r}");
    }
    assert!(!out.exists());
    drop(s.child.stdin.take());
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
