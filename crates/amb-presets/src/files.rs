// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place app-owned files are read for rewriting and written: an
//! atomic write (temp file beside it, synced, renamed) and a read where only
//! "not found" means there is no file.

use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_path(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(ErrorKind::InvalidInput, "not a file path"))?;
    Ok(path.with_file_name(format!(
        "{}{}",
        temp_prefix(name, std::process::id()),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )))
}

/// The most of a file's own name (bytes) its temp file keeps: a name may have
/// 255 bytes, and the rest of a temp name takes under 50.
const TEMP_NAME_BYTES: usize = 200;

fn temp_prefix(name: &std::ffi::OsStr, process: u32) -> String {
    let name = name.to_string_lossy();
    let mut end = name.len().min(TEMP_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!(".{}.amb-tmp-{process}-", &name[..end])
}

/// Delete the temp files that `process`, which was killed, left of a
/// [`write_atomic`] to `path`.
pub fn remove_temp_of(path: &Path, process: u32) {
    let Some(name) = path.file_name() else {
        return;
    };
    let prefix = temp_prefix(name, process);
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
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
        // The file keeps who may read and write it, where the drive can: some
        // network and phone mounts refuse it, and the save matters more.
        #[cfg(unix)]
        if let Ok(old) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(&tmp, old.permissions());
        }
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The error for `path`, a link whose target can't be reached; `None` when
/// it isn't a link. Such a file is not "no file": one written here would
/// replace the link.
pub fn link_away(path: &Path) -> Option<std::io::Error> {
    let target = std::fs::read_link(path).ok()?;
    Some(std::io::Error::other(format!(
        "it is a link to {}, which can't be reached (is its drive plugged in?)",
        target.display()
    )))
}

/// A text file's contents: `Ok(None)` only when it doesn't exist. Any other
/// error (bad bytes, no permission, a drive gone, a link to a file that is
/// away) is returned, so a caller never writes over a file it couldn't read.
pub fn read_existing(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == ErrorKind::NotFound => link_away(path).map_or(Ok(None), Err),
        Err(e) => Err(e),
    }
}

/// Opens `path` only if it is a regular file (a folder, a named pipe or a
/// device is refused before any read that could hang).
pub(crate) fn open_regular(path: &Path) -> std::io::Result<std::fs::File> {
    let not_regular = || {
        std::io::Error::new(
            ErrorKind::InvalidInput,
            format!("{}: not a regular file", path.display()),
        )
    };
    // Before opening: opening a named pipe waits for a writer.
    if !std::fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(not_regular());
    }
    Ok(file)
}

/// The error for a file longer than `max_bytes`.
pub(crate) fn too_large(path: &Path, max_bytes: u64) -> std::io::Error {
    std::io::Error::new(
        ErrorKind::InvalidData,
        format!(
            "{}: larger than {} MB",
            path.display(),
            max_bytes.div_ceil(1 << 20)
        ),
    )
}

/// A file named from outside (by a sidecar, a preset or an agent), read
/// whole. Only a regular file is opened (a folder, a named pipe or a device
/// such as `/dev/zero` is refused, before any read that could hang), and
/// more than `max_bytes` is an error, so an endless file can't fill memory.
pub fn read_limited(path: &Path, max_bytes: u64) -> std::io::Result<Vec<u8>> {
    let file = open_regular(path)?;
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(too_large(path, max_bytes));
    }
    Ok(bytes)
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

    #[cfg(unix)]
    #[test]
    fn a_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let p = dir("mode").join("a.xmp");
        write_atomic(&p, b"1").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o660)).unwrap();
        write_atomic(&p, b"2").unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o660);
    }

    #[test]
    fn a_file_name_as_long_as_the_system_allows_is_written() {
        let d = dir("long");
        for name in ["a".repeat(255), "写".repeat(85)] {
            let p = d.join(&name);
            write_atomic(&p, b"x").unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), b"x");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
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

    #[test]
    fn read_limited_refuses_folders_and_big_files() {
        let d = dir("limited");
        assert!(read_limited(&d, 10).is_err());
        let f = d.join("a.bin");
        std::fs::write(&f, [7u8; 10]).unwrap();
        assert_eq!(read_limited(&f, 10).unwrap(), vec![7u8; 10]);
        let e = read_limited(&f, 9).unwrap_err();
        assert!(e.to_string().contains("larger than"), "{e}");
        assert!(read_limited(&d.join("none"), 10).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn read_limited_does_not_open_pipes_or_devices() {
        let d = dir("pipe");
        let fifo = d.join("p");
        if std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
        {
            assert!(read_limited(&fifo, 10).is_err());
        }
        let zero = Path::new("/dev/zero");
        if zero.exists() {
            assert!(read_limited(zero, 1 << 30).is_err());
        }
    }
}
