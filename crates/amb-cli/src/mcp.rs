// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb mcp`: a Model Context Protocol server over stdio, so the user's own
//! AI app (Claude Desktop, Claude Code, or any MCP client) can drive
//! Ambrotype with the same commands as the editor (docs/ai/mcp.md).
//!
//! JSON-RPC 2.0, one message per line on stdin and stdout. Nothing else is
//! written to stdout: each tool call is logged to stderr, where MCP clients
//! show server logs, and renders run as a child `amb render` so its report
//! can't mix into the protocol.
//!
//! Every edit is an `amb-protocol` command on the photo's XMP sidecar, the
//! file Lightroom and the editor read; the AI never paints pixels.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::editor_control;
use crate::mcp_calls::{Calls, LANES, Reply, cancelled};
use crate::mcp_paths::{allowed, allowed_for_edit};
use crate::mcp_tools::tools;

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Ambrotype is a raw photo editor that reads and writes Lightroom's own \
settings. Edits are commands on a photo's XMP sidecar, the same ones the editor uses, so they \
are undoable and open in Lightroom. Rules: run edit_photo with dry_run true first and show the \
user the changes; check visual changes with photo_stats (numbers, cheap) or render_preview (a \
picture); never export over an existing file unless the user asks. edit_photo's do takes a \
compact line (\"exp=+0.5 con+=10 hl=-40\") and replies with the net changes only. Read the \
resource ambrotype://core-card first (the compact syntax and common settings); \
ambrotype://ai-guide and the settings_reference tool have the rest, with intent-to-settings \
recipes.";

/// The error for a write the client cancelled before it began.
const CANCELLED: &str = "cancelled by the client; nothing was written";

/// A line for the server log (stderr). A closed stderr (some clients don't
/// read it) must not stop the server, which `eprintln!` would.
pub(crate) fn log(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// One reply, one line, written under the stdout lock (workers reply too).
fn send(reply: &Value) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = writeln!(out, "{reply}").and_then(|_| out.flush()) {
        log(&format!("[amb mcp] couldn't write a reply: {e}"));
    }
}

/// The replies to a batch, sent as one line when the last of its calls is done
/// with it (each holds it through its [`Reply`]).
#[derive(Default)]
struct Batch(Mutex<Vec<Value>>);

impl Drop for Batch {
    fn drop(&mut self) {
        let replies = self.0.get_mut().unwrap_or_else(PoisonError::into_inner);
        if !replies.is_empty() {
            send(&Value::Array(std::mem::take(replies)));
        }
    }
}

/// Act on one message: queue a tool call, pass on a cancel, answer the rest.
fn receive(calls: &Calls, msg: &Value, reply: &Reply) {
    if msg["method"] == "tools/call" && msg.get("id").is_some() {
        let params = &msg["params"];
        let name = params["name"].as_str().unwrap_or("").to_string();
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        calls.submit(msg["id"].clone(), name, args, reply.clone());
    } else if msg["method"] == "notifications/cancelled" {
        calls.cancel(&msg["params"]["requestId"]);
    } else if let Some(answer) = handle(msg) {
        reply(answer);
    }
}

/// Run the server until stdin closes.
pub fn serve() -> Result<(), String> {
    let stdin = std::io::stdin();
    crate::mcp_paths::init();
    log(&format!(
        "[amb mcp] ready (Ambrotype {})",
        env!("CARGO_PKG_VERSION")
    ));
    let calls = Calls::start(LANES, call);
    let single: Reply = Arc::new(|reply| send(&reply));
    // Bytes, not `lines()`: a line that isn't UTF-8 is a parse error to answer,
    // not the end of the server.
    for line in stdin.lock().split(b'\n') {
        let line = String::from_utf8_lossy(&line.map_err(|e| e.to_string())?).into_owned();
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(messages)) => {
                let batch = Batch::default();
                let reply: Reply = Arc::new(move |reply| {
                    let mut replies = batch.0.lock().unwrap_or_else(PoisonError::into_inner);
                    replies.push(reply);
                });
                for msg in &messages {
                    receive(&calls, msg, &reply);
                }
            }
            Ok(msg) => receive(&calls, &msg, &single),
            Err(e) => send(&error(Value::Null, -32700, &format!("parse error: {e}"))),
        }
    }
    calls.finish();
    Ok(())
}

/// Run a tool; a panic in it is an error reply, not the end of the server.
fn guarded(run: impl FnOnce() -> Result<Vec<Value>, String>) -> Result<Vec<Value>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| {
        Err("the tool failed unexpectedly (a bug in Ambrotype); nothing else was changed".into())
    })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub(crate) fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Answer one message; notifications (no `id`) get no answer.
pub fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    Some(match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {}, "resources": {} },
                    "serverInfo": { "name": "ambrotype", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({ "tools": tools() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            ok(id, tool_result(call, name, &args))
        }
        "resources/list" => {
            let mut resources = vec![
                json!({ "uri": "ambrotype://core-card", "name": "Core card", "mimeType": "text/markdown",
                  "description": "The compact edit syntax and the most used settings with ranges, in a few hundred tokens." }),
                json!({ "uri": "ambrotype://ai-guide", "name": "AI guide", "mimeType": "text/markdown",
                  "description": "How to edit with Ambrotype: the loop, commands, masks, spots, intent-to-settings recipes." }),
                json!({ "uri": "ambrotype://settings-reference", "name": "Settings reference", "mimeType": "text/markdown",
                  "description": "Every setting's name, range, default and meaning." }),
            ];
            // The other built-in guides (amb docs), each by its name.
            resources.extend(
                amb_protocol::guides::GUIDES
                    .iter()
                    .filter(|g| !matches!(g.name, "guide" | "core" | "settings"))
                    .map(|g| {
                        json!({ "uri": format!("ambrotype://docs/{}", g.name), "name": g.name,
                          "mimeType": "text/markdown", "description": g.about })
                    }),
            );
            ok(id, json!({ "resources": resources }))
        }
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            let body = match uri {
                "ambrotype://core-card" => amb_protocol::card::core(),
                "ambrotype://ai-guide" => amb_protocol::guides::GUIDES[0].text.to_string(),
                "ambrotype://settings-reference" => amb_protocol::reference::markdown(),
                _ if uri.starts_with("ambrotype://docs/") => {
                    match amb_protocol::guides::find(&uri["ambrotype://docs/".len()..]) {
                        Some(g) => g.text.to_string(),
                        None => {
                            return Some(error(id, -32602, &format!("unknown resource {uri:?}")));
                        }
                    }
                }
                _ => return Some(error(id, -32602, &format!("unknown resource {uri:?}"))),
            };
            ok(
                id,
                json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": body }] }),
            )
        }
        "resources/templates/list" => ok(id, json!({ "resourceTemplates": [] })),
        "prompts/list" => ok(id, json!({ "prompts": [] })),
        _ => error(id, -32601, &format!("unknown method {method:?}")),
    })
}

/// What `tools/call` answers with: the tool's content, or an error as content.
pub(crate) fn tool_result(
    run: fn(&str, &Value) -> Result<Vec<Value>, String>,
    name: &str,
    args: &Value,
) -> Value {
    // AI-free mode read fresh: it may have been switched on since the
    // server started (`amb ai-free on`, or the editor's setting).
    amb_presets::ai_free::set(amb_library::ai_free::load());
    log(&format!("[amb mcp] {name} {}", short(args)));
    match guarded(|| run(name, args)) {
        Ok(content) => json!({ "content": content }),
        Err(e) => {
            log(&format!("[amb mcp]   error: {e}"));
            json!({ "content": [text(&e)], "isError": true })
        }
    }
}

/// A short, one-line view of a tool's arguments for the log.
fn short(args: &Value) -> String {
    let s = args.to_string();
    if s.chars().count() > 200 {
        format!("{}…", s.chars().take(200).collect::<String>())
    } else {
        s
    }
}

fn text(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}

fn arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

/// The photo's file, which must exist and be one the agent may use.
fn photo(args: &Value) -> Result<PathBuf, String> {
    existing_file(arg(args, "photo")?)
}

fn existing_file(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    check_library(&p, allowed)?;
    if !p.is_file() {
        return Err(format!("{}: no such file", p.display()));
    }
    Ok(p)
}

/// `check` passes `p`. Whether something is there is told only of a path
/// inside a folder that passes: not of the rest of the disk.
fn check_library(p: &Path, check: fn(&Path) -> Result<(), String>) -> Result<(), String> {
    check(p).map_err(|e| match p.parent() {
        Some(dir) if !p.exists() && check(dir).is_ok() => {
            format!("{}: no such file or folder", p.display())
        }
        _ => e,
    })
}

/// The `preset` argument: a file an edit could name too.
fn preset(args: &Value) -> Result<Option<&str>, String> {
    let preset = args.get("preset").and_then(Value::as_str);
    if let Some(p) = preset {
        check_library(Path::new(p), allowed_for_edit)?;
    }
    Ok(preset)
}

/// The `folder` argument: an existing folder the agent may use.
fn folder(args: &Value) -> Result<PathBuf, String> {
    let p = PathBuf::from(arg(args, "folder")?);
    check_library(&p, allowed)?;
    if !p.is_dir() {
        return Err(format!("{}: no such folder", p.display()));
    }
    Ok(p)
}

/// The settings whose value is a file the engine reads.
const FILE_SETTINGS: [&str; 2] = ["amb:LUT", "amb:FlatField"];

/// Every file an edit's commands name (a preset, a LUT, a flat-field) must
/// pass the library check, as a photo does: each is read from disk.
fn files_allowed(text: &str, compact: bool) -> Result<(), String> {
    let commands = if compact {
        amb_protocol::compact::parse(text)
    } else {
        amb_protocol::parse_commands(text)
    }
    .map_err(|e| e.to_string())?;
    for c in &commands {
        let path = match c {
            amb_protocol::Command::ApplyPreset { path, .. } => path,
            amb_protocol::Command::SetParam {
                name,
                value: Value::String(path),
            } if FILE_SETTINGS.contains(&name.as_str()) && !path.is_empty() => path,
            amb_protocol::Command::SetParam {
                name,
                value: Value::Array(_) | Value::Object(_),
            } if FILE_SETTINGS.contains(&name.as_str()) => {
                return Err(format!("{name}: give one path"));
            }
            _ => continue,
        };
        allowed_for_edit(Path::new(path))?;
    }
    Ok(())
}

fn call(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "describe_photo" => describe(&photo(args)?).map(|v| vec![json_text(&v)]),
        "edit_photo" => {
            let p = photo(args)?;
            let line = args.get("do").and_then(Value::as_str);
            let commands = match line {
                Some(line) => line.to_string(),
                None => args
                    .get("commands")
                    .filter(|c| c.is_array() || c.is_object())
                    .ok_or("give commands (an array of command objects) or do (a compact line)")?
                    .to_string(),
            };
            files_allowed(&commands, line.is_some())?;
            let commands = amb_library::edit::Commands {
                text: &commands,
                compact: line.is_some(),
                dry_run: args
                    .get("dry_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                ai_ok: args.get("ai_ok").and_then(Value::as_bool).unwrap_or(false),
            };
            if !commands.dry_run && cancelled() {
                return Err(CANCELLED.into());
            }
            let report = amb_library::edit::run(&p, &commands).map_err(|e| e.to_string())?;
            let brief = args
                .get("brief")
                .and_then(Value::as_bool)
                .unwrap_or(line.is_some());
            Ok(vec![text(&if brief {
                report.to_brief()
            } else {
                report.to_text()
            })])
        }
        "query_photo" => {
            let p = photo(args)?;
            let queries = args
                .get("queries")
                .filter(|c| c.is_array() || c.is_object())
                .ok_or("queries is required: an array of query objects")?;
            let v =
                amb_library::edit::query(&p, &queries.to_string()).map_err(|e| e.to_string())?;
            Ok(vec![json_text(&v)])
        }
        "render_preview" => render_preview(&photo(args)?, args),
        "photo_stats" => photo_stats(&photo(args)?, args),
        "match_look" => match_look(&photo(args)?, args),
        "export_photo" => export(&photo(args)?, args),
        "list_photos" => list_photos(&folder(args)?, args).map(|v| vec![json_text(&v)]),
        "set_photo_info" => set_info(&photo(args)?, args).map(|v| vec![json_text(&v)]),
        "ai_models" => {
            let dir = amb_ai::default_dir().ok_or("no home folder; set AMB_MODELS")?;
            match args.get("action").and_then(Value::as_str).unwrap_or("list") {
                "list" => Ok(vec![json_text(&json!({
                    "tasks": amb_ai::TASKS.map(|(t, about)| json!({"task": t, "for": about})),
                    "models": amb_ai::list(&dir),
                }))]),
                "install" => amb_ai::install(&dir, arg(args, "id")?, &|_, _| {}).map(|m| {
                    vec![text(&format!(
                        "{} is installed; `use` makes it the {} model.",
                        m.name, m.task
                    ))]
                }),
                "use" => amb_ai::choose(&dir, arg(args, "id")?).map(|m| {
                    vec![text(&if m.task == "search" {
                        format!("Smart search now uses {}.", m.name)
                    } else {
                        format!("{} masks now use {}.", m.task, m.name)
                    })]
                }),
                "remove" => amb_ai::remove(&dir, arg(args, "id")?)
                    .map(|()| vec![text("Removed; its task uses its default model again.")]),
                other => Err(format!("{other:?}: action is list, install, use or remove")),
            }
        }
        "settings_reference" => {
            let all = amb_protocol::reference::json();
            let groups = all["groups"].as_array().cloned().unwrap_or_default();
            let v = match args.get("group").and_then(Value::as_str) {
                Some(g) => groups
                    .into_iter()
                    .find(|x| x["name"] == g)
                    .ok_or_else(|| format!("no group {g:?}; call settings_reference without a group for the list"))?,
                None => Value::Array(
                    groups
                        .iter()
                        .map(|g| {
                            json!({ "name": g["name"], "label": g["label"], "description": g["description"],
                                    "settings": g["tags"].as_array().map_or(0, Vec::len) })
                        })
                        .collect(),
                ),
            };
            Ok(vec![json_text(&v)])
        }
        "editor_actions" => editor(name, args),
        "editor_run" => editor(name, args),
        "editor_state" => editor(name, args),
        _ => Err(format!("unknown tool {name:?}")),
    }
}

/// A tool for the open editor's agent control port (editor_control.rs).
fn editor(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    editor_control::call(name, args).map(|v| vec![json_text(&v)])
}

fn json_text(v: &Value) -> Value {
    text(&serde_json::to_string_pretty(v).unwrap_or_default())
}

fn describe(p: &Path) -> Result<Value, String> {
    let source = amb_engine::source_path(p);
    let (shot, meta) = amb_engine::raw::read_metadata(&source)
        .map_err(|e| format!("{}: {e}", source.display()))?;
    let sidecar = amb_engine::sidecar_path(p);
    let xmp = amb_engine::sidecar_text(p);
    let info = xmp
        .as_deref()
        .map(amb_protocol::sidecar::read_info)
        .unwrap_or_default();
    let state = amb_library::edit::load(p).map_err(|e| e.to_string())?.state;
    let (_, not_rendered) = amb_engine::pipeline::DevelopSettings::from_settings(state.settings());
    let q = |query: Value| {
        state
            .query(&serde_json::from_value(query).expect("valid query"))
            .unwrap_or(Value::Null)
    };
    Ok(json!({
        "photo": p.display().to_string(),
        "virtual_copy_of": amb_engine::virtual_copy_of(p).map(|(raw, n)| json!({ "photo": raw.display().to_string(), "copy": n })),
        "sidecar": sidecar.display().to_string(),
        "camera": format!("{} {}", meta.make, meta.model).trim(),
        "lens": shot.lens_model,
        "focal_mm": shot.focal_mm,
        "aperture": shot.aperture,
        "iso": meta.iso,
        "captured": meta.date_time_original,
        "orientation": meta.orientation,
        "rating": info.rating,
        "label": info.label,
        "flag": info.flag,
        "keywords": info.keywords,
        "edit": q(json!({ "query": "list_params" })),
        "masks": q(json!({ "query": "list_masks" })),
        "spots": q(json!({ "query": "list_spots" })),
        "red_eyes": q(json!({ "query": "list_red_eyes" })),
        "snapshots": q(json!({ "query": "list_snapshots" })),
        "not_rendered": not_rendered,
    }))
}

/// Run `amb stats` as a child, so a panic or slow decode stays out of the server.
fn photo_stats(p: &Path, args: &Value) -> Result<Vec<Value>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("stats").arg(p);
    if let Some(preset) = preset(args)? {
        cmd.args(["--preset", preset]);
    }
    if let Some(amount) = args.get("amount").and_then(Value::as_f64) {
        cmd.args(["--amount", &amount.to_string()]);
    }
    let out = crate::child::run_child(cmd, "amb stats", crate::child::STATS_LIMIT, None)?;
    if out.status.success() {
        Ok(vec![text(String::from_utf8_lossy(&out.stdout).trim())])
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Run `amb match` as a child: it renders the photo many times.
fn match_look(p: &Path, args: &Value) -> Result<Vec<Value>, String> {
    let refs: Vec<&str> = args
        .get("references")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if refs.is_empty() {
        return Err("references is required: one or more image paths".into());
    }
    for r in &refs {
        existing_file(r)?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("match").arg(p).args(&refs);
    if let Some(parts) = args.get("parts").and_then(Value::as_array) {
        let list: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
        cmd.args(["--parts", &list.join(",")]);
    }
    if args.get("apply").and_then(Value::as_bool).unwrap_or(false) {
        cmd.arg("--apply");
    }
    let sidecar = amb_engine::sidecar_path(p);
    let out = crate::child::run_child(cmd, "amb match", crate::child::MATCH_LIMIT, Some(&sidecar))?;
    if out.status.success() {
        Ok(vec![text(String::from_utf8_lossy(&out.stdout).trim())])
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Run `amb render` (photo, output file, options) as a child, so its report stays off our stdout.
fn amb_render(args: &[String]) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("render").args(args);
    let out = crate::child::run_child(
        cmd,
        "amb render",
        crate::child::RENDER_LIMIT,
        args.get(1).map(Path::new),
    )?;
    let report = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(report)
    } else {
        Err(format!(
            "{}\n{}",
            report,
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// `amb render`'s photo and edit (a preset, or the photo's own sidecar);
/// the output file goes in at index 1.
fn render_args(p: &Path, preset: Option<&str>) -> Vec<String> {
    let mut a = vec![p.display().to_string()];
    let sidecar = amb_engine::sidecar_path(p);
    let edit = preset
        .map(PathBuf::from)
        .or_else(|| sidecar.is_file().then_some(sidecar));
    if let Some(e) = edit {
        a.extend(["--preset".into(), e.display().to_string()]);
    }
    a
}

fn render_preview(p: &Path, args: &Value) -> Result<Vec<Value>, String> {
    let edge = args
        .get("long_edge")
        .and_then(Value::as_u64)
        .unwrap_or(1024)
        .clamp(256, 2048);
    let tmp = std::env::temp_dir().join(format!(
        "amb-mcp-preview-{}-{}.jpg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let preset = preset(args)?;
    let mut a = render_args(p, preset);
    a.insert(1, tmp.display().to_string());
    a.extend([
        "--long-edge".into(),
        edge.to_string(),
        "--quality".into(),
        "85".into(),
    ]);
    if let Some(amount) = args.get("amount").and_then(Value::as_f64) {
        a.extend(["--amount".into(), amount.to_string()]);
    }
    let report = amb_render(&a);
    let bytes = std::fs::read(&tmp);
    let _ = std::fs::remove_file(&tmp);
    let report = report?;
    let bytes = bytes.map_err(|e| format!("the preview wasn't written: {e}"))?;
    Ok(vec![
        json!({ "type": "image", "data": base64(&bytes), "mimeType": "image/jpeg" }),
        text(&report),
    ])
}

fn export(p: &Path, args: &Value) -> Result<Vec<Value>, String> {
    let out = PathBuf::from(arg(args, "out")?);
    // A file not written yet: its folder is what must be the agent's to use.
    allowed(
        out.parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    crate::render::refuse_own_files(p, &out)?;
    if out.exists()
        && !args
            .get("overwrite")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Err(format!(
            "{} already exists; ask the user, then pass overwrite: true",
            out.display()
        ));
    }
    let mut a = render_args(p, None);
    a.insert(1, out.display().to_string());
    if let Some(e) = args.get("long_edge").and_then(Value::as_u64) {
        a.extend(["--long-edge".into(), e.to_string()]);
    }
    if let Some(q) = args.get("quality").and_then(Value::as_u64) {
        a.extend(["--quality".into(), q.to_string()]);
    }
    if let Some(c) = args.get("color_space").and_then(Value::as_str) {
        a.extend(["--color-space".into(), c.to_string()]);
    }
    Ok(vec![text(&amb_render(&a)?)])
}

/// Photos `list_photos` returns by default, and at most (a page, not the folder).
const LIST_LIMIT_DEFAULT: usize = 200;
pub(crate) const LIST_LIMIT_MAX: usize = 1000;

fn list_photos(dir: &Path, args: &Value) -> Result<Value, String> {
    let number = |key: &str| args.get(key).and_then(Value::as_u64).map(|n| n as usize);
    let limit = number("limit")
        .unwrap_or(LIST_LIMIT_DEFAULT)
        .clamp(1, LIST_LIMIT_MAX);
    let offset = number("offset").unwrap_or(0);
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    files.sort();
    let is_photo = |p: &Path| amb_engine::raw::is_raw_path(p) || amb_engine::raster::is_raster(p);
    let raw_stems: std::collections::HashSet<String> = files
        .iter()
        .filter(|p| amb_engine::raw::is_raw_path(p))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .collect();
    let all: Vec<&PathBuf> = files
        .iter()
        .filter(|p| {
            let jpeg_of_raw = amb_engine::raster::is_raster(p)
                && p.file_stem()
                    .is_some_and(|s| raw_stems.contains(&s.to_string_lossy().to_lowercase()));
            (is_photo(p) && !jpeg_of_raw) || amb_engine::virtual_copy_of(p).is_some()
        })
        .collect();
    let total = all.len();
    // Sidecars are read for the page only.
    let photos: Vec<Value> = all
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|p| {
            let xmp = amb_engine::sidecar_text(p);
            let info = xmp
                .as_deref()
                .map(amb_protocol::sidecar::read_info)
                .unwrap_or_default();
            let edited = xmp
                .as_deref()
                .and_then(|t| amb_presets::xmp::parse_crs(t).ok())
                .is_some_and(|s| !s.is_empty());
            json!({
                "photo": p.display().to_string(),
                "copy_of": amb_engine::virtual_copy_of(p).map(|(raw, _)| raw.display().to_string()),
                "rating": info.rating,
                "label": info.label,
                "flag": info.flag,
                "keywords": info.keywords,
                "edited": edited,
            })
        })
        .collect();
    Ok(
        json!({ "folder": dir.display().to_string(), "total": total, "offset": offset, "photos": photos }),
    )
}

fn set_info(p: &Path, args: &Value) -> Result<Value, String> {
    use amb_protocol::sidecar::Flag;
    let rating = match args.get("rating") {
        None => None,
        Some(r) => Some(
            r.as_u64()
                .filter(|r| *r <= 5)
                .ok_or_else(|| format!("rating {r}: 0 to 5 (0 clears)"))? as u8,
        ),
    };
    let flag = match args.get("flag").and_then(Value::as_str).map(str::trim) {
        Some(f) if !f.is_empty() && Flag::parse(f).is_none() => {
            return Err(format!("flag {f:?}: use pick, reject or \"\""));
        }
        other => other.map(str::to_string),
    };
    let text = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
    };
    let list = |k: &str| -> Vec<String> {
        args.get(k)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let change = amb_library::info::InfoChange {
        rating,
        label: text("label"),
        flag,
        add_keywords: list("add_keywords"),
        remove_keywords: list("remove_keywords"),
        title: text("title"),
        caption: text("caption"),
        creator: text("creator"),
        copyright: text("copyright"),
        ..Default::default()
    };
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let back = amb_library::info::change_info(p, &change)?;
    Ok(
        json!({ "sidecar": amb_engine::sidecar_path(p).display().to_string(), "rating": back.rating, "label": back.label,
               "flag": back.flag, "keywords": back.keywords }),
    )
}

/// Standard base64 (RFC 4648), for image content.
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_tool_has_a_call_and_back() {
        let listed: std::collections::BTreeSet<String> = tools()
            .as_array()
            .expect("a tools list")
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        let src = include_str!("mcp.rs");
        let start = src.find("\nfn call(").expect("fn call");
        let body = &src[start + 1..];
        let end = body[1..].find("\nfn ").map_or(body.len(), |e| e + 1);
        let called: std::collections::BTreeSet<String> = body[..end]
            .lines()
            .filter_map(|l| l.strip_prefix("        \""))
            .filter_map(|l| l.split('"').next())
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed, called,
            "tools() and fn call must name the same tools"
        );
    }

    fn req(id: u64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[test]
    fn handshake_tools_and_errors() {
        let r = handle(&req(
            1,
            "initialize",
            json!({ "protocolVersion": "2025-03-26" }),
        ))
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "ambrotype");
        let r = handle(&req(
            2,
            "initialize",
            json!({ "protocolVersion": "1999-01-01" }),
        ))
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(
            handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none()
        );
        let tools = handle(&req(3, "tools/list", json!({}))).unwrap();
        let names: Vec<&str> = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"edit_photo") && names.contains(&"render_preview"));
        let bad = handle(&req(4, "nope", json!({}))).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
        let missing = handle(&req(
            5,
            "tools/call",
            json!({ "name": "describe_photo", "arguments": { "photo": "/no/such.nef" } }),
        ))
        .unwrap();
        assert_eq!(missing["result"]["isError"], true);
        let groups = handle(&req(
            6,
            "tools/call",
            json!({ "name": "settings_reference", "arguments": {} }),
        ))
        .unwrap();
        assert!(
            groups["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("\"tone\"")
        );
        let guide = handle(&req(
            7,
            "resources/read",
            json!({ "uri": "ambrotype://ai-guide" }),
        ))
        .unwrap();
        assert!(
            guide["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("amb")
        );
    }

    #[test]
    fn a_panicking_tool_is_an_error_reply() {
        let r = guarded(|| panic!("boom"));
        assert!(r.unwrap_err().contains("unexpectedly"));
        assert_eq!(guarded(|| Ok(vec![text("fine")])).unwrap().len(), 1);
    }

    #[test]
    fn base64_matches_the_rfc() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    /// The path switch and the config folder are global; tests that change
    /// them take turns.
    static PATH_SWITCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    #[cfg(target_os = "linux")]
    fn edit_photo_checks_the_files_it_names_like_a_photo() {
        let _g = PATH_SWITCH.lock().unwrap_or_else(|e| e.into_inner());
        crate::mcp_paths::set_any_path(false);
        let dir = std::env::temp_dir().join(format!("amb-mcp-preset-{}", std::process::id()));
        let (lib, cfg) = (dir.join("lib"), dir.join("cfg"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();
        let old = std::env::var_os("XDG_CONFIG_HOME");
        // SAFETY: the other tests that read the environment hold PATH_SWITCH.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &cfg) };
        let file = amb_library::roots::default_path().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        amb_library::roots::add(&file, &lib).unwrap();
        let photo = lib.join("a.nef");
        std::fs::write(&photo, b"x").unwrap();
        let inside = lib.join("in.xmp");
        let outside = dir.join("outside.xmp");
        let line = format!("preset:{}", outside.display());
        let json = json!([{ "cmd": "apply_preset", "path": outside }]);
        let set = |name: &str| json!({ "commands": [{ "cmd": "set_param", "name": name, "value": outside }] });
        for args in [
            json!({ "do": line }),
            json!({ "commands": json }),
            json!({ "do": format!("exp=1 amb:lut={}", outside.display()) }),
            set("amb:LUT"),
            set("amb:FlatField"),
        ] {
            let call = json!({ "name": "edit_photo", "arguments": { "photo": photo, "do": args.get("do"), "commands": args.get("commands") } });
            let r = handle(&req(1, "tools/call", call)).unwrap()["result"].clone();
            assert_eq!(r["isError"], true, "{r}");
            let msg = r["content"][0]["text"].as_str().unwrap();
            assert!(msg.contains("outside.xmp: not in your library"), "{msg}");
            assert!(!amb_engine::sidecar_path(&photo).exists());
        }
        std::fs::write(&inside, b"x").unwrap();
        assert!(files_allowed(&format!("preset:{}", inside.display()), true).is_ok());
        assert!(files_allowed("exp=+0.5", true).is_ok());
        // The app's own folders of presets, LUTs and flat-fields; not the
        // rest of its config folder.
        let app = amb_library::editor_config_dir().unwrap();
        for (path, ok) in [
            ("presets/p.xmp", true),
            ("luts/l.cube", true),
            ("s.json", false),
        ] {
            let path = app.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            let line = format!("preset:{}", path.display());
            assert_eq!(files_allowed(&line, true).is_ok(), ok, "{line}");
            // A preview may try what an edit may apply.
            assert_eq!(preset(&json!({ "preset": path })).is_ok(), ok, "{line}");
        }
        // Outside the library, a file that is there and one that isn't get
        // the same answer; inside it a missing one is called missing.
        std::fs::write(&outside, b"x").unwrap();
        for name in ["outside.xmp", "none.xmp"] {
            let e = existing_file(dir.join(name).to_str().unwrap()).unwrap_err();
            assert!(e.contains("not in your library"), "{e}");
        }
        let e = existing_file(lib.join("none.nef").to_str().unwrap()).unwrap_err();
        assert!(e.contains("no such file"), "{e}");
        // A file setting takes one path, not a list that hides one.
        let list =
            json!([{ "cmd": "set_param", "name": "amb:LUT", "value": [["x-default", outside]] }]);
        assert!(files_allowed(&list.to_string(), false).is_err());
        // SAFETY: as above.
        unsafe {
            match old {
                Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_photo_refuses_a_first_ai_part_without_ai_ok() {
        let _g = PATH_SWITCH.lock().unwrap_or_else(|e| e.into_inner());
        crate::mcp_paths::set_any_path(true);
        let dir = std::env::temp_dir().join(format!("amb-mcp-aiok-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a.nef");
        std::fs::write(&photo, b"x").unwrap();
        let edit = |extra: Value| {
            let mut args = json!({ "photo": photo, "do": "EnhanceDenoiseLumaAmount=40" });
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let call = json!({ "name": "edit_photo", "arguments": args });
            handle(&req(1, "tools/call", call)).unwrap()["result"].clone()
        };
        let refused = edit(json!({}));
        assert_eq!(refused["isError"], true, "{refused}");
        assert!(
            refused["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("ai_ok")
        );
        assert!(!amb_engine::sidecar_path(&photo).exists());
        let ok = edit(json!({ "ai_ok": true }));
        assert!(ok.get("isError").is_none_or(|e| e == false), "{ok}");
        assert!(amb_engine::sidecar_path(&photo).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
