// SPDX-License-Identifier: GPL-3.0-or-later
//! How long each stage of a render takes, for finding what is slow.

/// Stage times for `AMB_TIMING=1`, printed to stderr when a render ends.
pub(super) struct Stages {
    on: bool,
    start: std::time::Instant,
    last: std::time::Instant,
    marks: Vec<(&'static str, f64)>,
}

impl Stages {
    pub(super) fn new() -> Stages {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let on = *ON.get_or_init(|| std::env::var_os("AMB_TIMING").is_some_and(|v| v != "0"));
        let now = std::time::Instant::now();
        Stages {
            on,
            start: now,
            last: now,
            marks: Vec::new(),
        }
    }

    pub(super) fn mark(&mut self, stage: &'static str) {
        if self.on {
            let now = std::time::Instant::now();
            self.marks
                .push((stage, (now - self.last).as_secs_f64() * 1000.0));
            self.last = now;
        }
    }
}

impl Drop for Stages {
    fn drop(&mut self) {
        if self.on {
            let total = self.start.elapsed().as_secs_f64() * 1000.0;
            let parts: Vec<String> = self
                .marks
                .iter()
                .filter(|(_, ms)| *ms >= 0.5)
                .map(|(n, ms)| format!("{n} {ms:.0}"))
                .collect();
            eprintln!("render {total:.0} ms: {}", parts.join(", "));
        }
    }
}
