// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a child `amb` for the MCP server with a time limit, so one stuck
//! photo can't block the server's worker for ever.

use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// How often the wait loop looks at the child (ms scale: short enough to feel
/// prompt, long enough not to burn a core).
const POLL: Duration = Duration::from_millis(50);
/// `amb stats` decodes one photo once; a minute is far more than it needs.
pub(crate) const STATS_LIMIT: Duration = Duration::from_secs(60);
/// A full-size render of a large raw with a heavy edit.
pub(crate) const RENDER_LIMIT: Duration = Duration::from_secs(10 * 60);
/// `amb match` renders the photo many times while it solves.
pub(crate) const MATCH_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Set for the server's child, whose stdin is a pipe that only the server
/// holds: it closes when the server ends, however it ends.
const TIED: &str = "AMB_ENDS_WITH_PARENT";

/// In a child of the server: end with it. A server that was killed can't stop
/// its child, which would go on and write.
pub(crate) fn end_with_parent() {
    if std::env::var_os(TIED).is_some() {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            std::process::exit(1);
        });
    }
}

fn drain<R: Read + Send + 'static>(mut r: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = r.read_to_end(&mut buf);
        buf
    })
}

fn plain(limit: Duration) -> String {
    let s = limit.as_secs();
    if s >= 120 && s % 60 == 0 {
        format!("{} minutes", s / 60)
    } else if s >= 1 {
        format!("{s} seconds")
    } else {
        format!("{} ms", limit.as_millis())
    }
}

/// Run `cmd` and collect its output; past `limit` kill it and say so.
pub(crate) fn run_child(mut cmd: Command, what: &str, limit: Duration) -> Result<Output, String> {
    let mut child = cmd
        .env(TIED, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't run {what}: {e}"))?;
    // Two readers, so a full pipe can't stall the child.
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("couldn't read the output of {what}"));
    };
    let (out, err) = (drain(out), drain(err));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if crate::mcp_calls::cancelled() => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{what} was cancelled by the client; nothing was written"
                ));
            }
            Ok(None) if start.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{what} took longer than {} and was stopped; try a smaller photo or fewer references",
                    plain(limit)
                ));
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => return Err(format!("couldn't wait for {what}: {e}")),
        }
    };
    Ok(Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn slow_child_is_stopped() {
        let t = Instant::now();
        let mut c = Command::new("sleep");
        c.arg("5");
        let e = run_child(c, "sleep", Duration::from_millis(200)).unwrap_err();
        assert!(e.contains("was stopped"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn cancelled_child_is_killed() {
        let t = Instant::now();
        let mut c = Command::new("sleep");
        c.arg("30");
        let e = crate::mcp_calls::tests::as_cancelled(|| {
            run_child(c, "sleep", Duration::from_secs(60)).unwrap_err()
        });
        assert!(e.contains("cancelled by the client"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn output_is_collected() {
        let mut c = Command::new("sh");
        c.args(["-c", "echo hi; echo oops >&2"]);
        let o = run_child(c, "sh", Duration::from_secs(10)).expect("child runs");
        assert_eq!(o.stdout, b"hi\n");
        assert_eq!(o.stderr, b"oops\n");
    }

    #[test]
    fn big_output_does_not_deadlock() {
        let mut c = Command::new("head");
        c.args(["-c", "2000000", "/dev/zero"]);
        let o = run_child(c, "head", Duration::from_secs(10)).expect("child runs");
        assert_eq!(o.stdout.len(), 2_000_000);
    }
}
