// SPDX-License-Identifier: GPL-3.0-or-later
//! The gate before sharing to the hub: a share goes out only for a plan the
//! person was shown, a few minutes ago, unchanged. The page (a custom
//! interface included) can call any editor command, so "Send" must not be
//! enough on its own.

use crate::plugins::SharePlan;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a shown plan stays valid for sending.
pub(crate) const SHARE_PLAN_MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// A hash of what the plan says it sends: repo, branch, target, and each
/// file's path and size.
pub(crate) fn fingerprint(plan: &SharePlan) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&plan.repo, &plan.branch, &plan.target).hash(&mut h);
    for f in &plan.files {
        (&f.path, f.bytes).hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// The plan last shown, and when.
#[derive(Default)]
pub(crate) struct ShareGate(Mutex<Option<(String, Instant)>>);

impl ShareGate {
    pub(crate) fn remember(&self, fingerprint: String) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((fingerprint, Instant::now()));
    }

    /// Allow one share for `fingerprint`; the plan is forgotten either way.
    pub(crate) fn take(&self, fingerprint: &str) -> Result<(), String> {
        self.take_at(fingerprint, Instant::now())
    }

    fn take_at(&self, fingerprint: &str, now: Instant) -> Result<(), String> {
        let shown = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        match shown {
            Some((f, at)) if f == fingerprint && now.duration_since(at) <= SHARE_PLAN_MAX_AGE => {
                Ok(())
            }
            Some(_) => Err(
                "What would be sent changed or the plan is old. Look at it again, then send."
                    .into(),
            ),
            None => Err("Look at what would be sent first, then send.".into()),
        }
    }
}

impl ShareGate {
    /// The plan as the page is shown it, with its fingerprint, remembered.
    pub(crate) fn show(&self, mut plan: SharePlan) -> SharePlan {
        plan.fingerprint = fingerprint(&plan);
        self.remember(plan.fingerprint.clone());
        plan
    }

    /// Allow a share of `plan` (just made again from the files) only if it
    /// is the one shown, still unchanged.
    pub(crate) fn allow(&self, plan: &SharePlan, shown: &str) -> Result<(), String> {
        let same = fingerprint(plan) == shown;
        self.take(shown)?;
        if same {
            Ok(())
        } else {
            Err("The files changed since you looked. Look at what would be sent again.".into())
        }
    }
}

/// `folder` is inside `root` (`..` and links resolved).
pub(crate) fn inside(folder: &Path, root: &Path) -> Result<(), String> {
    match (std::fs::canonicalize(folder), std::fs::canonicalize(root)) {
        (Ok(f), Ok(r)) if f.starts_with(&r) && f != r => Ok(()),
        _ => Err(format!(
            "{}: only a folder in your own plugins or interfaces folder can be shared.",
            folder.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_needs_the_plan_that_was_shown() {
        let gate = ShareGate::default();
        assert!(gate.take("a").is_err(), "no plan shown");
        gate.remember("a".into());
        assert!(gate.take("b").is_err(), "another plan");
        assert!(gate.take("a").is_err(), "forgotten after a refusal");
        gate.remember("a".into());
        assert!(gate.take("a").is_ok());
        assert!(gate.take("a").is_err(), "used once");
    }

    #[test]
    fn an_old_plan_is_refused() {
        let gate = ShareGate::default();
        gate.remember("a".into());
        let late = Instant::now() + SHARE_PLAN_MAX_AGE + Duration::from_secs(1);
        assert!(gate.take_at("a", late).is_err());
    }

    #[test]
    fn only_folders_inside_the_root() {
        let root = std::env::temp_dir().join(format!("amb-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("plugins/mine")).unwrap();
        assert!(inside(&root.join("plugins/mine"), &root.join("plugins")).is_ok());
        assert!(inside(&root, &root.join("plugins")).is_err());
        assert!(inside(&root.join("plugins/../.."), &root.join("plugins")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
