// SPDX-License-Identifier: GPL-3.0-or-later
//! The MCP server's tool calls run on a few worker threads, so one slow call
//! doesn't hold up the rest, and a call the client cancelled
//! (`notifications/cancelled`) stops before it writes and gets no reply.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// Tool calls that run at once; more wait in turn. Each render may use every
/// core, so a few is enough.
pub(crate) const MAX_RUNNING_CALLS: usize = 4;

/// A tool: its name and arguments in, the reply's content out.
pub(crate) type Run = fn(&str, &Value) -> Result<Vec<Value>, String>;

type Job = (Value, String, Value);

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
    queue: Sender<Job>,
}

impl Calls {
    /// Start `n` workers; each answers its calls through `reply`.
    pub(crate) fn start(
        n: usize,
        run: Run,
        reply: impl Fn(Value) + Send + Sync + 'static,
    ) -> Calls {
        let (queue, jobs) = channel::<Job>();
        let jobs: Arc<Mutex<Receiver<Job>>> = Arc::new(Mutex::new(jobs));
        let reply = Arc::new(reply);
        for _ in 0..n {
            let (jobs, reply) = (jobs.clone(), reply.clone());
            std::thread::spawn(move || {
                loop {
                    // The lock is held only while waiting for the next job.
                    let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((id, name, args)) = job else { return };
                    work(id, &name, &args, run, &*reply);
                }
            });
        }
        Calls { queue }
    }

    pub(crate) fn submit(&self, id: Value, name: String, args: Value) {
        with_state(|s| s.live.insert(id.to_string()));
        let _ = self.queue.send((id, name, args));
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

fn work(id: Value, name: &str, args: &Value, run: Run, reply: &dyn Fn(Value)) {
    let key = id.to_string();
    let was_cancelled = |key: &String| with_state(|s| s.cancelled.contains(key));
    if !was_cancelled(&key) {
        CURRENT.with(|c| *c.borrow_mut() = Some(key.clone()));
        let result = crate::mcp::tool_result(run, name, args);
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
