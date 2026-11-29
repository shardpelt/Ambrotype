// SPDX-License-Identifier: GPL-3.0-or-later
//! The agent control port: lets an AI agent (through `amb editor` or the MCP
//! tools) list and run the editor's actions, the ones in the menus and on keys.
//! Off by default (the "Let AI agents drive the editor" setting). While on, one
//! thread listens on 127.0.0.1 only, on a free port, and answers one JSON line
//! per connection that carries the token from `agent-control.json` (0600, in
//! the config folder; deleted when the setting goes off or the editor quits).
//! The actions themselves are the page's (`ui/core/agent-control.js`): Rust
//! can't see them, so a request goes to the page as the `agent-request` event
//! and comes back through the `agent_reply` command. See docs/design/ai-control.md.

use crate::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tauri::Emitter;

/// The most a request may hold, in bytes: a request is a few words.
pub(crate) const MAX_REQUEST: usize = 64 * 1024;
/// How long the page has to answer a request before the agent is told it didn't.
pub(crate) const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a client has to send its line, and to take the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// How often the listener looks for a connection (and for being told to stop).
const POLL: Duration = Duration::from_millis(50);

/// What an agent can ask for.
#[derive(Debug, PartialEq)]
pub(crate) enum Request {
    Actions,
    State,
    Run(String),
}

impl Request {
    fn op(&self) -> &'static str {
        match self {
            Request::Actions => "actions",
            Request::State => "state",
            Request::Run(_) => "run",
        }
    }
}

/// The request in one line of JSON: its size, token and op checked.
pub(crate) fn parse_request(line: &str, token: &str) -> Result<Request, String> {
    if line.len() > MAX_REQUEST {
        return Err(format!(
            "The request is too big (at most {} KiB).",
            MAX_REQUEST / 1024
        ));
    }
    let v: Value =
        serde_json::from_str(line).map_err(|e| format!("The request isn't JSON: {e}"))?;
    let given = v.get("token").and_then(Value::as_str).unwrap_or_default();
    if !same_token(given, token) {
        return Err("The token is missing or wrong (read it from agent-control.json).".into());
    }
    match v.get("op").and_then(Value::as_str) {
        Some("actions") => Ok(Request::Actions),
        Some("state") => Ok(Request::State),
        Some("run") => match v
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(id) => Ok(Request::Run(id.to_string())),
            None => Err("run needs an id (an action's id from the actions list).".into()),
        },
        other => Err(format!(
            "Unknown op {}. Use actions, run or state.",
            other.unwrap_or("(none)")
        )),
    }
}

/// Equal tokens, compared without stopping at the first difference.
fn same_token(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

/// A token of 128 bits as 32 hex digits. `RandomState` is seeded by the
/// operating system for each new one, so two hashes of nothing are two
/// unguessable numbers; no crate needed.
pub(crate) fn new_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let part = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

/// The port's state, in the app's state.
#[derive(Default)]
pub(crate) struct AgentControl {
    running: Mutex<Option<Running>>,
    /// Requests the page hasn't answered yet, by number.
    waiting: Mutex<HashMap<u64, mpsc::Sender<String>>>,
    next: AtomicU64,
}

struct Running {
    stop: Arc<AtomicBool>,
    file: PathBuf,
}

impl AgentControl {
    pub(crate) fn is_on(&self) -> bool {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Start listening and write the file the clients read; nothing if already on.
    pub(crate) fn start(&self, app: &tauri::AppHandle) -> Result<(), String> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if running.is_some() {
            return Ok(());
        }
        let file = amb_library::agent_control_file().ok_or("No config folder for this user.")?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = new_token();
        write_private(
            &file,
            &json!({ "port": port, "token": token, "pid": std::process::id() }).to_string(),
        )
        .map_err(|e| format!("{}: {e}", file.display()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let (app, flag) = (app.clone(), stop.clone());
        std::thread::spawn(move || serve(&app, &listener, &token, &flag));
        *running = Some(Running { stop, file });
        Ok(())
    }

    /// Stop listening and delete the file; nothing if already off.
    pub(crate) fn stop(&self) {
        if let Some(r) = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            r.stop.store(true, Ordering::Relaxed);
            let _ = std::fs::remove_file(r.file);
        }
    }

    /// The page's answer to request `req`.
    pub(crate) fn reply(&self, req: u64, json: String) {
        let sender = self
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&req);
        if let Some(tx) = sender {
            let _ = tx.send(json);
        }
    }
}

/// Deletes `agent-control.json` while nothing listens: a crash with the setting
/// on leaves it, and `amb editor` would read a dead port.
pub(crate) fn forget_file() {
    if let Some(f) = amb_library::agent_control_file() {
        let _ = std::fs::remove_file(f);
    }
}

/// Writes `text` to `path` for its owner only (mode 0600 on Unix), over any older file.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(path);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(path)?.write_all(text.as_bytes())
}

/// The listener's thread: one connection at a time, so never two actions at once.
fn serve(app: &tauri::AppHandle, listener: &TcpListener, token: &str, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = answer(app, stream, token);
            }
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

fn answer(app: &tauri::AppHandle, mut stream: TcpStream, token: &str) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut line = String::new();
    // One byte over the cap, so a longer line is seen as too long.
    let read = BufReader::new((&stream).take(MAX_REQUEST as u64 + 1)).read_line(&mut line);
    let reply = match read {
        Ok(0) | Err(_) => json!({ "ok": false, "error": "No request received (one JSON line)." }),
        Ok(_) => match parse_request(line.trim_end(), token) {
            Ok(req) => ask(app, &req),
            Err(e) => json!({ "ok": false, "error": e }),
        },
    };
    writeln!(stream, "{reply}")
}

/// Hands the request to the page and waits for its answer.
fn ask(app: &tauri::AppHandle, req: &Request) -> Value {
    let state = app.state::<AppState>();
    let ctl = &state.agent;
    let n = ctl.next.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = mpsc::channel();
    ctl.waiting
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(n, tx);
    let id = match req {
        Request::Run(id) => Some(id.as_str()),
        _ => None,
    };
    let sent = app.emit(
        "agent-request",
        json!({ "req": n, "op": req.op(), "id": id }),
    );
    let got = sent.map_err(|e| e.to_string()).and_then(|()| {
        rx.recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| "The editor didn't answer in time.".to_string())
    });
    ctl.waiting
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&n);
    match got.and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string())) {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn request(body: &str) -> String {
        body.replace("TOKEN", TOKEN)
    }

    #[test]
    fn a_request_needs_the_token() {
        let ok = parse_request(&request(r#"{"token":"TOKEN","op":"actions"}"#), TOKEN);
        assert_eq!(ok, Ok(Request::Actions));
        for bad in [
            r#"{"op":"actions"}"#,
            r#"{"token":"","op":"actions"}"#,
            r#"{"token":"0123456789abcdef0123456789abcdee","op":"actions"}"#,
            r#"{"token":"short","op":"state"}"#,
        ] {
            let e = parse_request(bad, TOKEN).unwrap_err();
            assert!(e.contains("token"), "{bad}: {e}");
        }
    }

    #[test]
    fn run_needs_an_id_and_unknown_ops_are_refused() {
        let run = parse_request(
            &request(r#"{"token":"TOKEN","op":"run","id":"auto-edit"}"#),
            TOKEN,
        );
        assert_eq!(run, Ok(Request::Run("auto-edit".into())));
        let state = parse_request(&request(r#"{"token":"TOKEN","op":"state"}"#), TOKEN);
        assert_eq!(state, Ok(Request::State));
        for bad in [
            r#"{"token":"TOKEN","op":"run"}"#,
            r#"{"token":"TOKEN","op":"run","id":""}"#,
        ] {
            assert!(
                parse_request(&request(bad), TOKEN)
                    .unwrap_err()
                    .contains("needs an id")
            );
        }
        let e = parse_request(&request(r#"{"token":"TOKEN","op":"quit"}"#), TOKEN).unwrap_err();
        assert!(e.contains("Unknown op quit"), "{e}");
        assert!(
            parse_request("not json", TOKEN)
                .unwrap_err()
                .contains("isn't JSON")
        );
    }

    #[test]
    fn a_request_over_the_cap_is_refused_before_it_is_read() {
        let big = format!(
            r#"{{"token":"{TOKEN}","op":"actions","pad":"{}"}}"#,
            "x".repeat(MAX_REQUEST)
        );
        assert!(parse_request(&big, TOKEN).unwrap_err().contains("too big"));
    }

    #[test]
    fn tokens_are_32_hex_digits_and_differ() {
        let (a, b) = (new_token(), new_token());
        for t in [&a, &b] {
            assert!(
                t.len() == 32 && t.chars().all(|c| c.is_ascii_hexdigit()),
                "{t}"
            );
        }
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_for_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("amb-agent-{}", new_token()));
        let file = dir.join("agent-control.json");
        write_private(&file, "{}").unwrap();
        write_private(&file, "{\"again\":1}").unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What quitting runs (main.rs, on ExitRequested and Exit): the listener is
    /// told to stop and the file is deleted; a second stop does nothing.
    #[test]
    fn stopping_deletes_the_file_and_stops_the_listener() {
        let dir = std::env::temp_dir().join(format!("amb-agent-{}", new_token()));
        let file = dir.join("agent-control.json");
        write_private(&file, "{}").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let control = AgentControl::default();
        *control.running.lock().unwrap() = Some(Running {
            stop: stop.clone(),
            file: file.clone(),
        });
        assert!(control.is_on());
        control.stop();
        assert!(!file.exists() && stop.load(Ordering::Relaxed) && !control.is_on());
        control.stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}
