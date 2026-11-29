// SPDX-License-Identifier: GPL-3.0-or-later
//! The client of the editor's agent control port: `amb editor actions|run|state`
//! and the MCP tools `editor_actions`, `editor_run` and `editor_state` use it.
//! The editor, while "Let AI agents drive the editor" is on, writes its port and
//! token to `agent-control.json` in the config folder and answers one JSON line
//! per connection (docs/design/ai-control.md). Only 127.0.0.1 is ever dialled.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Said when the file isn't there.
pub(crate) const NOT_OPEN: &str =
    "The editor isn't open, or Let AI agents drive the editor is off (Settings → AI).";
/// How long to wait for the editor to answer (it gives its page 5 s).
const WAIT: Duration = Duration::from_secs(10);
/// The most an answer may hold: the actions list is a few tens of KiB.
const MAX_ANSWER: u64 = 4 << 20;

/// One request to the editor listed in `file`: the answer's JSON, or why not.
pub(crate) fn send(file: &Path, op: &str, id: Option<&str>) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|_| NOT_OPEN.to_string())?;
    let info: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let port = info
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok());
    let token = info.get("token").and_then(Value::as_str);
    let (Some(port), Some(token)) = (port, token) else {
        return Err(format!("{}: no port or token", file.display()));
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, WAIT).map_err(|_| {
        "The editor doesn't answer: it was closed without cleaning up, or isn't open. Start it, or turn Let AI agents drive the editor off and on (Settings → AI).".to_string()
    })?;
    stream
        .set_read_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    let mut request = json!({ "token": token, "op": op });
    if let Some(id) = id {
        request["id"] = json!(id);
    }
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_ANSWER))
        .read_line(&mut line)
        .map_err(|e| format!("The editor didn't answer: {e}"))?;
    let reply: Value =
        serde_json::from_str(line.trim()).map_err(|_| "The editor sent no answer.".to_string())?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(reply)
    } else {
        Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The editor refused.")
            .to_string())
    }
}

/// The editor's own file, from the config folder.
fn editor_file() -> Result<std::path::PathBuf, String> {
    amb_library::agent_control_file().ok_or_else(|| "No config folder for this user.".to_string())
}

/// `amb editor actions|run ID|state [--json]`.
pub(crate) fn run(args: &[&str], json: bool) -> Result<(), String> {
    let file = editor_file()?;
    match args {
        ["actions"] => {
            let reply = send(&file, "actions", None)?;
            if json {
                return crate::print_json(&reply["actions"]);
            }
            for a in reply["actions"].as_array().into_iter().flatten() {
                let off = if a["enabled"] == true {
                    ""
                } else {
                    "  (not available now)"
                };
                let on = match a["on"].as_bool() {
                    Some(true) => " [on]",
                    Some(false) => " [off]",
                    None => "",
                };
                println!(
                    "{}  {}: {}{on}{off}",
                    a["id"].as_str().unwrap_or(""),
                    a["group"].as_str().unwrap_or(""),
                    a["label"].as_str().unwrap_or("")
                );
            }
            Ok(())
        }
        ["run", id] => {
            let reply = send(&file, "run", Some(id))?;
            if json {
                return crate::print_json(&reply);
            }
            println!("Ran {id}.");
            Ok(())
        }
        ["state"] => {
            let reply = send(&file, "state", None)?;
            if json {
                return crate::print_json(&reply);
            }
            let show = |v: &Value| v.as_str().map_or("none".to_string(), str::to_string);
            println!(
                "photo: {}\nview: {}\ntool: {}\nlibrary selection: {}",
                show(&reply["photo"]),
                show(&reply["view"]),
                show(&reply["tool"]),
                reply["library_selection_count"]
            );
            Ok(())
        }
        _ => Err("Use: amb editor actions | run ID | state [--json]".into()),
    }
}

/// The MCP tools for this port (added to `tools/list` by mcp.rs).
pub(crate) fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "editor_actions",
            "description": "The open editor's actions (the ones in its menus and on keys): id, label, group, enabled now, and on/off for toggles. Needs the editor open with Let AI agents drive the editor on (Settings → AI); otherwise it says so.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "editor_run",
            "description": "Run one of the open editor's actions by id (from editor_actions), as choosing it in the menu does: tools, views, dialogs, Auto edit, ratings. Edits it makes are undoable in the editor (Ctrl+Z). One action per call; an action that is not available now says why. Ask the user before actions that open dialogs or write files.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": "An action id from editor_actions" } }, "required": ["id"] },
        }),
        json!({
            "name": "editor_state",
            "description": "What the open editor shows: the photo's path, the view (task), the tool open (crop, masks, spots, select, or none) and how many photos the library has selected.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
    ]
}

/// An MCP tool call for this port: the editor's answer.
pub(crate) fn call(name: &str, args: &Value) -> Result<Value, String> {
    let file = editor_file()?;
    match name {
        "editor_actions" => send(&file, "actions", None),
        "editor_state" => send(&file, "state", None),
        "editor_run" => match args
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            Some(id) => send(&file, "run", Some(id)),
            None => Err("id is required".to_string()),
        },
        _ => Err(format!("unknown tool {name:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A stand-in editor: answers one request with `reply` and gives back
    /// what it was sent.
    fn fake_editor(reply: &'static str) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            writeln!(stream, "{reply}").unwrap();
            line
        });
        (port, handle)
    }

    fn file_for(port: u16, name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("amb-editor-control-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("agent-control.json");
        std::fs::write(
            &file,
            json!({ "port": port, "token": "abc123", "pid": 1 }).to_string(),
        )
        .unwrap();
        file
    }

    #[test]
    fn a_request_carries_the_token_and_the_answer_comes_back() {
        let (port, editor) = fake_editor(r#"{"ok":true,"actions":[{"id":"auto-edit"}]}"#);
        let file = file_for(port, "ok");
        let reply = send(&file, "run", Some("auto-edit")).unwrap();
        assert_eq!(reply["actions"][0]["id"], "auto-edit");
        let sent: Value = serde_json::from_str(&editor.join().unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({ "token": "abc123", "op": "run", "id": "auto-edit" })
        );
    }

    #[test]
    fn an_error_answer_is_the_error() {
        let (port, editor) = fake_editor(r#"{"ok":false,"error":"Not available now: Crop"}"#);
        let file = file_for(port, "err");
        assert_eq!(
            send(&file, "run", Some("crop")).unwrap_err(),
            "Not available now: Crop"
        );
        editor.join().unwrap();
    }

    #[test]
    fn no_file_means_the_editor_is_not_open_or_the_setting_is_off() {
        let missing = std::env::temp_dir().join("amb-editor-control-none/agent-control.json");
        assert_eq!(send(&missing, "state", None).unwrap_err(), NOT_OPEN);
    }
}
