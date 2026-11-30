// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place app-owned files are read for rewriting and written: an
//! atomic write (temp file beside it, synced, renamed) and a read where only
//! "not found" means there is no file.

use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_path(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(ErrorKind::InvalidInput, "not a file path"))?;
    Ok(path.with_file_name(format!(
        ".{}.amb-tmp-{}-{}",
        name.to_string_lossy(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )))
}

/// Write `bytes` to `path` through a synced temp file in the same folder,
/// so a crash or a full disk never leaves a half-written file. The temp
/// name is unique per call (threads of one process don't share it).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_path(path)?;
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// A text file's contents: `Ok(None)` only when it doesn't exist. Any other
/// error (bad bytes, no permission, a drive gone) is returned, so a caller
/// never writes over a file it couldn't read.
pub fn read_existing(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("amb-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn writes_and_leaves_no_temp_file() {
        let d = dir("ok");
        let f = d.join("a.json");
        write_atomic(&f, b"1").unwrap();
        write_atomic(&f, b"2").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"2");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_write_removes_its_temp_file() {
        let d = dir("fail");
        let target = d.join("sub");
        std::fs::create_dir(&target).unwrap();
        assert!(write_atomic(&target, b"x").is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn temp_names_differ_between_calls() {
        let p = Path::new("/x/a.json");
        assert_ne!(temp_path(p).unwrap(), temp_path(p).unwrap());
    }

    #[test]
    fn only_a_missing_file_reads_as_none() {
        let d = dir("read");
        assert_eq!(read_existing(&d.join("none")).unwrap(), None);
        let bad = d.join("bad");
        std::fs::write(&bad, [0xFF, 0xFE]).unwrap();
        assert!(read_existing(&bad).is_err());
    }
}
