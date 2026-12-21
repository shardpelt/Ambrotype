// SPDX-License-Identifier: GPL-3.0-or-later
//! The MCP server's tool calls run on a few worker threads, so one slow call
//! doesn't hold up the rest, and a call the client cancelled
//! (`notifications/cancelled`) stops before it writes and gets no reply.
//! Calls on one photo run one at a time, in the order they came: a save
//! refuses an edit that changed under it, and an undo must follow its edit.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

use serde_json::Value;

/// Tool calls that run at once; more wait in turn. Each render may use every
/// core, so a few is enough.
pub(crate) const MAX_RUNNING_CALLS: usize = 4;

/// A tool: its name and arguments in, the reply's content out.
pub(crate) type Run = fn(&str, &Value) -> Result<Vec<Value>, String>;

struct Job {
    id: Value,
    name: String,
    args: Value,
    /// The sidecar of the photo it names, if any.
    sidecar: Option<PathBuf>,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    /// The sidecars of the calls running now.
    busy: HashSet<PathBuf>,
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

    /// The oldest call whose photo no other call is working on; waits for
    /// one. `None` when the queue is closed and empty.
    fn next(&self) -> Option<Job> {
        let mut w = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let free = |j: &Job| j.sidecar.as_ref().is_none_or(|s| !w.busy.contains(s));
            if let Some(job) = w.jobs.iter().position(free).and_then(|i| w.jobs.remove(i)) {
                w.busy.extend(job.sidecar.clone());
                return Some(job);
            }
            if w.closed && w.jobs.is_empty() {
                return None;
            }
            w = self.changed.wait(w).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The sidecar a call's `photo` argument leads to, the same for every way to
/// write its path.
fn sidecar(args: &Value) -> Option<PathBuf> {
    let photo = Path::new(args.get("photo")?.as_str()?);
    let real = photo.canonicalize().unwrap_or_else(|_| photo.to_path_buf());
    Some(amb_library::edit::sidecar_of(&real))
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
    /// Start `n` workers; each answers its calls through `reply`.
    pub(crate) fn start(
        n: usize,
        run: Run,
        reply: impl Fn(Value) + Send + Sync + 'static,
    ) -> Calls {
        let queue = Arc::new(Queue::default());
        let reply = Arc::new(reply);
        let workers = (0..n)
            .map(|_| {
                let (queue, reply) = (queue.clone(), reply.clone());
                std::thread::spawn(move || {
                    while let Some(job) = queue.next() {
                        let sidecar = job.sidecar.clone();
                        work(job, run, &*reply);
                        queue.change(|w| {
                            if let Some(s) = &sidecar {
                                w.busy.remove(s);
                            }
                        });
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

    pub(crate) fn submit(&self, id: Value, name: String, args: Value) {
        with_state(|s| s.live.insert(id.to_string()));
        let sidecar = sidecar(&args);
        self.queue.change(|w| {
            w.jobs.push_back(Job {
                id,
                name,
                args,
                sidecar,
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
    }
}

fn work(job: Job, run: Run, reply: &dyn Fn(Value)) {
    let Job { id, name, args, .. } = job;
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
            "slow" => {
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

    fn pool(n: usize) -> (Calls, Arc<Mutex<Vec<Value>>>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = got.clone();
        let calls = Calls::start(n, fake, move |v| sink.lock().unwrap().push(v));
        (calls, got)
    }

    fn replied(got: &Arc<Mutex<Vec<Value>>>, id: u64) -> bool {
        got.lock().unwrap().iter().any(|v| v["id"] == id)
    }

    #[test]
    fn a_slow_call_does_not_block_a_fast_one() {
        let (calls, got) = pool(2);
        calls.submit(json!(1001), "slow".into(), json!({}));
        calls.submit(json!(1002), "fast".into(), json!({}));
        assert!(until(Duration::from_secs(3), || replied(&got, 1002)));
        assert!(!replied(&got, 1001), "slow call must still be held");
        RELEASE.store(true, SeqCst);
        assert!(until(Duration::from_secs(3), || replied(&got, 1001)));
    }

    #[test]
    fn a_call_cancelled_before_it_starts_never_runs() {
        let (calls, got) = pool(1);
        calls.submit(json!(2001), "watch".into(), json!({}));
        calls.submit(json!(2002), "never".into(), json!({}));
        calls.cancel(&json!(2002));
        calls.cancel(&json!(2001)); // frees the one worker
        assert!(until(Duration::from_secs(3), || {
            with_state(|s| !s.live.contains("2002"))
        }));
        assert!(NEVER_RAN.load(SeqCst));
        assert!(got.lock().unwrap().is_empty());
    }

    #[test]
    fn a_running_call_sees_the_cancel_and_gets_no_reply() {
        let (calls, got) = pool(1);
        calls.submit(json!(3001), "watch".into(), json!({}));
        std::thread::sleep(Duration::from_millis(50));
        calls.cancel(&json!(3001));
        assert!(until(Duration::from_secs(3), || {
            with_state(|s| !s.live.contains("3001"))
        }));
        assert!(got.lock().unwrap().is_empty());
    }

    static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Logs when a call starts and ends, and takes a moment.
    fn logged(name: &str, _args: &Value) -> Result<Vec<Value>, String> {
        LOG.lock().unwrap().push(format!("{name} starts"));
        std::thread::sleep(Duration::from_millis(30));
        LOG.lock().unwrap().push(format!("{name} ends"));
        Ok(vec![])
    }

    #[test]
    fn calls_on_one_photo_run_in_order_and_finish_answers_them_all() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = got.clone();
        let calls = Calls::start(4, logged, move |v| sink.lock().unwrap().push(v));
        for i in 0..6 {
            // Two ways to write one path.
            let photo = ["/no-such/a.jpg", "/no-such/./a.jpg"][i % 2];
            calls.submit(json!(4000 + i), i.to_string(), json!({ "photo": photo }));
        }
        calls.finish();
        let want: Vec<String> = (0..6)
            .flat_map(|i| [format!("{i} starts"), format!("{i} ends")])
            .collect();
        assert_eq!(*LOG.lock().unwrap(), want);
        assert_eq!(got.lock().unwrap().len(), 6);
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
