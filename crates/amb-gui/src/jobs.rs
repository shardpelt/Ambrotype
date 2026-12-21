// SPDX-License-Identifier: GPL-3.0-or-later
//! One "running" guard per kind of long job, and a Stop flag for those that can stop: a second start
//! while one runs is refused, so a double click or an agent can't run the same job twice on the same CPUs.

use crate::Res;
use crate::error::CmdError;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the page sees when a job ended because Stop was pressed.
pub(crate) const STOPPED: &str = "Stopped";

pub(crate) struct Job {
    running: AtomicBool,
    stop: AtomicBool,
}

/// Held while a job runs; dropping it lets the next start in.
pub(crate) struct Running(&'static Job);

impl Job {
    const fn new() -> Self {
        Job {
            running: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    /// Take the job; refused while it is already running. Clears an old Stop.
    pub(crate) fn start(&'static self) -> Res<Running> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err(CmdError::from("Already running"));
        }
        self.stop.store(false, Ordering::Relaxed);
        Ok(Running(self))
    }

    /// The flag the job's loop reads (set by `stop_job`).
    pub(crate) fn stop_flag(&self) -> &AtomicBool {
        &self.stop
    }

    /// `Err("Stopped")` when Stop was pressed: a job that gives up returns this, not a partial answer.
    pub(crate) fn stopped(&self) -> Res<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(CmdError::from(STOPPED));
        }
        Ok(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.running.store(false, Ordering::Release);
    }
}

pub(crate) static DUPLICATES: Job = Job::new();
pub(crate) static BURSTS: Job = Job::new();
pub(crate) static CLEANUP: Job = Job::new();
pub(crate) static DENOISE: Job = Job::new();
pub(crate) static CONVERT: Job = Job::new();
pub(crate) static EXPORT: Job = Job::new();
pub(crate) static BATCH_EXPORT: Job = Job::new();
pub(crate) static IMPORT: Job = Job::new();
pub(crate) static PLACES: Job = Job::new();
pub(crate) static COLLAGE: Job = Job::new();

/// The job a page names (`stop_job`); only the kinds whose loops read the flag.
pub(crate) fn stoppable(kind: &str) -> Option<&'static Job> {
    match kind {
        "duplicates" => Some(&DUPLICATES),
        "bursts" => Some(&BURSTS),
        "cleanup" => Some(&CLEANUP),
        "collage" => Some(&COLLAGE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_is_refused_until_the_first_ends() {
        static JOB: Job = Job::new();
        let first = JOB.start().ok().expect("a free job starts");
        assert_eq!(
            JOB.start().err().map(|e| e.text().to_string()).as_deref(),
            Some("Already running")
        );
        drop(first);
        assert!(JOB.start().is_ok());
    }

    #[test]
    fn stop_ends_one_run_and_a_new_start_clears_it() {
        static JOB: Job = Job::new();
        let run = JOB.start().ok().expect("starts");
        JOB.stop_flag().store(true, Ordering::Relaxed);
        assert_eq!(
            JOB.stopped().err().map(|e| e.text().to_string()).as_deref(),
            Some(STOPPED)
        );
        drop(run);
        let _again = JOB.start().ok().expect("starts");
        assert!(JOB.stopped().is_ok());
    }

    #[test]
    fn only_jobs_that_read_the_flag_can_be_stopped() {
        assert!(stoppable("cleanup").is_some() && stoppable("convert").is_none());
    }
}
