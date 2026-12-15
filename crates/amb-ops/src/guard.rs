// SPDX-License-Identifier: GPL-3.0-or-later
//! A panic guard for one photo's job. A raw decoder on a damaged file may
//! panic; without this, `thread::scope` re-panics when its workers end, and
//! the whole batch loses its report. With it, that photo fails and the rest
//! go on.

use std::panic::{AssertUnwindSafe, catch_unwind};

/// What the person sees for a photo whose job panicked.
pub(crate) const CRASHED: &str = "crashed on this file";

/// Run `job`; a panic in it is an `Err` that says [`CRASHED`].
pub(crate) fn catch<T>(job: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(job)).map_err(|_| CRASHED.to_string())
}

/// [`catch`] for a job that has its own error: both are one `Err`.
pub(crate) fn run<T>(job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch(job)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_that_photos_error() {
        assert_eq!(
            run(|| -> Result<u8, String> { panic!("bad raw") }),
            Err(CRASHED.into())
        );
        assert_eq!(run(|| Ok::<u8, String>(3)), Ok(3));
        assert_eq!(run(|| Err::<u8, _>("no".to_string())), Err("no".into()));
    }
}
