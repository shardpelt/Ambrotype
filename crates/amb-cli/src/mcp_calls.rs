// SPDX-License-Identifier: GPL-3.0-or-later
//! The MCP server's tool calls run beside the thread that reads messages, so
//! a slow call doesn't hold up the rest, and a call the client cancelled
//! (`notifications/cancelled`) stops before it writes and gets no reply.
//!
//! A call runs in a lane: renders, model downloads, reads of the open editor,
//! and the quick rest. Each lane takes one call at a time, in the order they
//! came, and so do calls that name the same file: an undo must follow its
//! edit, and a second export to one name must see the first. One render at a
//! time is also what the memory of a full-size one allows.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

use serde_json::Value;

/// What a call needs to itself while it runs.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Lane(Lane),
    /// A file, by its sidecar's path: a photo and its sidecar are one.
    File(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Lane {
    Quick,
    Render,
    Models,
    Editor,
}

/// The workers it takes to keep every lane busy.
pub(crate) const LANES: usize = 4;

/// A tool: its name and arguments in, the reply's content out.
pub(crate) type Run = fn(&str, &Value) -> Result<Vec<Value>, String>;

/// Where a call's reply goes.
pub(crate) type Reply = Arc<dyn Fn(Value) + Send + Sync>;

struct Job {
    id: Value,
    name: String,
    args: Value,
    reply: Reply,
    keys: HashSet<Key>,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    /// The keys of the calls running now.
    busy: HashSet<Key>,
    /// No more calls will come: the workers end once the queue is empty.
    closed: bool,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

impl Queue {
    fn change(&self, f: impl FnOnce(&mut Waiting)) {
        f(&mut self.waiting.lock().unwrap_or_else(PoisonError::into_inner));
        self.changed.notify_all();
    }

    /// The oldest call that shares no key with one that runs or came before
    /// it; waits for one. `None` when the queue is closed and empty.
    fn next(&self) -> Option<Job> {
        let mut w = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            // One the client gave up on holds up nobody.
            w.jobs.retain(|j| !forget_if_cancelled(&j.id.to_string()));
            let mut taken = w.busy.clone();
            let free = w.jobs.iter().position(|j| {
                let free = j.keys.is_disjoint(&taken);
                taken.extend(j.keys.iter().cloned());
                free
            });
            if let Some(job) = free.and_then(|i| w.jobs.remove(i)) {
                w.busy.extend(job.keys.iter().cloned());
                return Some(job);
            }
            if w.closed && w.jobs.is_empty() {
                return None;
            }
            w = self.changed.wait(w).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The lanes and files a call needs.
fn keys(name: &str, args: &Value) -> HashSet<Key> {
    let lanes: &[Lane] = match name {
        "render_preview" | "photo_stats" | "match_look" | "export_photo" => &[Lane::Render],
        // These two only read what the page shows, so they wait for no render.
        "editor_actions" | "editor_state" => &[Lane::Editor],
        // Changes the edit: it keeps the order with everything, as what the
        // editor saves, a render that comes after must see.
        "editor_run" => &[Lane::Editor, Lane::Quick, Lane::Render],
        // A model chosen or removed changes the masks of the next render.
        "ai_models" if matches!(args["action"].as_str(), Some("use" | "remove")) => {
            &[Lane::Models, Lane::Render]
        }
        "ai_models" => &[Lane::Models],
        _ => &[Lane::Quick],
    };
    let named = ["photo", "out", "preset"].iter().map(|k| &args[*k]);
    let references = args["references"].as_array().into_iter().flatten();
    lanes
        .iter()
        .map(|l| Key::Lane(*l))
        .chain(
            named
                .chain(references)
                .filter_map(Value::as_str)
                .map(file_key),
        )
        .collect()
}

/// The same key for every way to write a file's path, also of one that isn't
/// written yet. Letter case is left out: on many disks it doesn't count.
fn file_key(path: &str) -> Key {
    let path = Path::new(path);
    let real = path.canonicalize().unwrap_or_else(|_| {
        let dir = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        match (dir.canonicalize(), path.file_name()) {
            (Ok(dir), Some(file)) => dir.join(file),
            _ => path.to_path_buf(),
        }
    });
    let sidecar = amb_library::edit::sidecar_of(&real);
    Key::File(sidecar.to_string_lossy().to_lowercase().into())
}

/// Request ids (as text) that are queued or running, and those cancelled.
/// Global because `cancelled()` is asked from deep inside a tool.
#[derive(Default)]
struct State {
    live: HashSet<String>,
    cancelled: HashSet<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// Whether the client cancelled call `key`, which is then done with.
fn forget_if_cancelled(key: &str) -> bool {
    with_state(|s| s.cancelled.remove(key) && s.live.remove(key))
}

thread_local! {
    /// The request id of the call this thread is running.
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// True when the client cancelled the call this thread is running. False
/// outside a worker (the CLI, tests).
pub(crate) fn cancelled() -> bool {
    CURRENT.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|k| with_state(|s| s.cancelled.contains(k)))
    })
}

pub(crate) struct Calls {
    queue: Arc<Queue>,
    workers: Vec<JoinHandle<()>>,
}

impl Calls {
    /// Start `n` workers.
    pub(crate) fn start(n: usize, run: Run) -> Calls {
        let queue = Arc::new(Queue::default());
        let workers = (0..n)
            .map(|_| {
                let queue = queue.clone();
                std::thread::spawn(move || {
                    while let Some(job) = queue.next() {
                        let keys = job.keys.clone();
                        work(job, run);
                        queue.change(|w| w.busy.retain(|k| !keys.contains(k)));
                    }
                })
            })
            .collect();
        Calls { queue, workers }
    }

    /// Answer every call already sent, then stop the workers.
    pub(crate) fn finish(self) {
        self.queue.change(|w| w.closed = true);
        for w in self.workers {
            let _ = w.join();
        }
    }

    /// Queue a call; its answer goes to `reply`, which is dropped unused when
    /// the client cancels the call.
    pub(crate) fn submit(&self, id: Value, name: String, args: Value, reply: Reply) {
        with_state(|s| s.live.insert(id.to_string()));
        let keys = keys(&name, &args);
        self.queue.change(|w| {
            w.jobs.push_back(Job {
                id,
                name,
                args,
                reply,
                keys,
            });
        });
    }

    /// Mark a queued or running call cancelled; an id nobody is running
    /// (already answered, or never sent) is ignored.
    pub(crate) fn cancel(&self, request_id: &Value) {
        let key = request_id.to_string();
        with_state(|s| {
            if s.live.contains(&key) {
                s.cancelled.insert(key);
            }
        });
        // The calls that waited behind it may run now.
        self.queue.change(|_| {});
    }
}

fn work(job: Job, run: Run) {
    let Job {
        id,
        name,
        args,
        reply,
        ..
    } = job;
    let key = id.to_string();
    let was_cancelled = |key: &String| with_state(|s| s.cancelled.contains(key));
    if !was_cancelled(&key) {
        CURRENT.with(|c| *c.borrow_mut() = Some(key.clone()));
        let result = crate::mcp::tool_result(run, &name, &args);
        CURRENT.with(|c| *c.borrow_mut() = None);
        if !was_cancelled(&key) {
            reply(crate::mcp::ok(id, result));
        }
    }
    with_state(|s| {
        s.live.remove(&key);
        s.cancelled.remove(&key);
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    static RELEASE: AtomicBool = AtomicBool::new(false);
    static NEVER_RAN: AtomicBool = AtomicBool::new(true);

    fn until(deadline: Duration, f: impl Fn() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < deadline {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn fake(name: &str, _args: &Value) -> Result<Vec<Value>, String> {
        match name {
            "export_photo" => {
                until(Duration::from_secs(5), || RELEASE.load(SeqCst));
                Ok(vec![])
            }
            "watch" => {
                until(Duration::from_secs(5), cancelled);
                Err("saw cancel".into())
            }
            "never" => {
                NEVER_RAN.store(false, SeqCst);
                Ok(vec![])
            }
            _ => Ok(vec![]),
        }
    }

    type Got = Arc<Mutex<Vec<Value>>>;

    /// The answers that came, and a [`Reply`] that adds to them.
    fn sink() -> (Got, Reply) {
        let got = Got::default();
        let sink = got.clone();
        (got, Arc::new(move |v| sink.lock().unwrap().push(v)))
    }

    fn replied(got: &Got, id: u64) -> bool {
        got.lock().unwrap().iter().any(|v| v["id"] == id)
    }

    #[test]
    fn a_slow_render_does_not_block_a_quick_call_or_a_download() {
        let (got, reply) = sink();
        let calls = Calls::start(LANES, fake);
        let send = |id: u64, name: &str, args| {
            calls.submit(json!(id), name.into(), args, reply.clone());
        };
        send(1001, "export_photo", json!({}));
        send(1002, "edit_photo", json!({}));
        send(1003, "ai_models", json!({}));
        // Waits for the export, and is given up: what it waited with goes on.
        send(1004, "editor_run", json!({}));
        send(1005, "describe_photo", json!({}));
        calls.cancel(&json!(1004));
        for id in [1002, 1003, 1005] {
            assert!(until(Duration::from_secs(3), || replied(&got, id)), "{id}");
        }
        assert!(!replied(&got, 1001), "the slow call must still be held");
        RELEASE.store(true, SeqCst);
        assert!(until(Duration::from_secs(3), || replied(&got, 1001)));
        assert!(!replied(&got, 1004));
    }

    static HELD: AtomicBool = AtomicBool::new(true);

    fn held(name: &str, _args: &Value) -> Result<Vec<Value>, String> {
        if name == "export_photo" {
            until(Duration::from_secs(5), || !HELD.load(SeqCst));
        }
        Ok(vec![])
    }

    #[test]
    fn reading_the_editor_does_not_wait_for_a_render() {
        let (got, reply) = sink();
        let calls = Calls::start(LANES, held);
        for (id, name) in [
            (5001, "export_photo"),
            (5002, "editor_state"),
            (5003, "describe_photo"),
        ] {
            calls.submit(json!(id), name.into(), json!({}), reply.clone());
        }
        for id in [5002, 5003] {
            assert!(until(Duration::from_secs(3), || replied(&got, id)), "{id}");
        }
        assert!(!replied(&got, 5001), "the export must still be held");
        HELD.store(false, SeqCst);
        calls.finish();
    }

    #[test]
    fn a_call_cancelled_before_it_starts_never_runs() {
        let (got, reply) = sink();
        let calls = Calls::start(1, fake);
        calls.submit(json!(2001), "watch".into(), json!({}), reply.clone());
        calls.submit(json!(2002), "never".into(), json!({}), reply);
        calls.cancel(&json!(2002));
        calls.cancel(&json!(2001)); // frees the one worker
        assert!(until(Duration::from_secs(3), || {
            with_state(|s| !s.live.contains("2002") && !s.live.contains("2001"))
        }));
        assert!(NEVER_RAN.load(SeqCst));
        assert!(got.lock().unwrap().is_empty());
    }

    #[test]
    fn a_running_call_sees_the_cancel_and_gets_no_reply() {
        let (got, reply) = sink();
        let calls = Calls::start(1, fake);
        calls.submit(json!(3001), "watch".into(), json!({}), reply);
        std::thread::sleep(Duration::from_millis(50));
        calls.cancel(&json!(3001));
        assert!(until(Duration::from_secs(3), || {
            with_state(|s| !s.live.contains("3001"))
        }));
        assert!(got.lock().unwrap().is_empty());
    }

    static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Logs when a call starts and ends, and takes a moment.
    fn logged(_name: &str, args: &Value) -> Result<Vec<Value>, String> {
        LOG.lock().unwrap().push(format!("{} starts", args["n"]));
        std::thread::sleep(Duration::from_millis(30));
        LOG.lock().unwrap().push(format!("{} ends", args["n"]));
        Ok(vec![])
    }

    #[test]
    fn calls_that_share_a_file_or_the_editor_run_in_the_order_sent() {
        let (got, reply) = sink();
        let calls = Calls::start(LANES, logged);
        // Each shares something with the one before it: the photo (written
        // two ways), the file it writes, the reference, a lane.
        let sent = [
            ("edit_photo", json!({ "photo": "/no-such/a.jpg" })),
            ("render_preview", json!({ "photo": "/no-such/./a.jpg" })),
            (
                "export_photo",
                json!({ "photo": "/no-such/b.nef", "out": "/no-such/c.jpg" }),
            ),
            ("set_photo_info", json!({ "photo": "/no-such/C.jpg" })),
            ("edit_photo", json!({ "photo": "/no-such/d.jpg" })),
            (
                "match_look",
                json!({ "photo": "/no-such/e.jpg", "references": ["/no-such/d.jpg"] }),
            ),
            ("editor_run", json!({ "id": "undo" })),
            ("editor_run", json!({ "id": "save" })),
            ("export_photo", json!({ "out": "/no-such/f.jpg" })),
            ("ai_models", json!({ "action": "use" })),
            ("ai_models", json!({ "action": "use" })),
        ];
        let count = sent.len();
        for (n, (name, mut args)) in sent.into_iter().enumerate() {
            args["n"] = json!(n);
            calls.submit(json!(4000 + n), name.into(), args, reply.clone());
        }
        calls.finish();
        let want: Vec<String> = (0..count)
            .flat_map(|n| [format!("{n} starts"), format!("{n} ends")])
            .collect();
        assert_eq!(*LOG.lock().unwrap(), want);
        assert_eq!(got.lock().unwrap().len(), count);
    }

    #[test]
    fn cancelled_is_false_outside_a_worker() {
        assert!(!cancelled());
    }

    /// Runs `f` as if on a worker whose call was cancelled.
    #[cfg(unix)]
    pub(crate) fn as_cancelled<T>(f: impl FnOnce() -> T) -> T {
        with_state(|s| s.cancelled.insert("test-cancelled".into()));
        CURRENT.with(|c| *c.borrow_mut() = Some("test-cancelled".into()));
        let r = f();
        CURRENT.with(|c| *c.borrow_mut() = None);
        with_state(|s| s.cancelled.remove("test-cancelled"));
        r
    }
}
