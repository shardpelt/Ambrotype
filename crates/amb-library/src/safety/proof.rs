// SPDX-License-Identifier: GPL-3.0-or-later
//! Proof that a copy is on the disk as it should be: it is read back past the
//! system's memory, on the file systems where that is known to work.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::{CHUNK_BYTES, hex, sha256_file};

/// Whether a hash is known to be of the disk's own bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Proof {
    Proven,
    FromMemory,
}

/// What an uncached read's buffer must be a multiple of, in memory (bytes):
/// the largest sector size there is.
const ALIGN: usize = 4096;

/// Open `path` so that reads come from the disk, not from the system's memory.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn open_uncached(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_DIRECT, whose value differs by processor (fcntl.h).
    let direct = if cfg!(target_arch = "aarch64") {
        0o200_000
    } else {
        0o40_000
    };
    std::fs::File::options()
        .read(true)
        .custom_flags(direct)
        .open(path)
}

#[cfg(windows)]
fn open_uncached(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    std::fs::File::options()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
}

// shortcut: macOS has no such flag at opening, so there the bytes may come
// from memory; use fcntl(F_NOCACHE) once a crate for it is wanted.
#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
fn open_uncached(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

/// SHA-256 of what the disk itself holds. Right after a copy the system
/// answers an ordinary read with the bytes it was given to write, so a disk
/// that stored them wrong would pass. A read that fails is an error.
pub(crate) fn sha256_on_disk(path: &Path) -> std::io::Result<(String, Proof)> {
    #[cfg(test)]
    if bad_disk::has(bad_disk::Fault::WrongByte, path) {
        return Ok(("a byte stored wrong".into(), Proof::Proven));
    }
    let (hash, proof) = proof_of(path, can_prove(path))?;
    // In the tests the stand-in alone decides, so /tmp's file system doesn't.
    #[cfg(test)]
    let proof = {
        let _ = proof;
        if can_prove(path) {
            Proof::Proven
        } else {
            Proof::FromMemory
        }
    };
    Ok((hash, proof))
}

/// The hash of `path`, and its proof: the file system is `listed` as one whose
/// direct reads come from the disk, and this read was measured to. A list
/// alone isn't enough (compressed or tiny files on Btrfs, ext4 with
/// `data=journal`), nor a measure (a network drive counts such bytes too). A
/// file system that can't read directly is read the ordinary way.
fn proof_of(path: &Path, listed: bool) -> std::io::Result<(String, Proof)> {
    use std::io::ErrorKind;
    let len = std::fs::metadata(path)?.len();
    let (hash, measured) = match from_storage(len, || hash_uncached(path)) {
        Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => {
            let hash = sha256_file(path, &AtomicBool::new(false))?;
            (hash.expect("nothing asks it to stop"), false)
        }
        done => done?,
    };
    let proof = if listed && measured {
        Proof::Proven
    } else {
        Proof::FromMemory
    };
    Ok((hash, proof))
}

/// Runs `read` of a file of `len` bytes, and says whether the system counts
/// that this thread had them all from storage meanwhile. Linux counts; a
/// count that can't be had is no, and an empty file needs none.
fn from_storage<T>(
    len: u64,
    read: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<(T, bool)> {
    #[cfg(target_os = "linux")]
    {
        let before = bytes_from_storage();
        let done = read()?;
        let all = len == 0
            || before
                .zip(bytes_from_storage())
                .is_some_and(|(a, b)| b.saturating_sub(a) >= len);
        Ok((done, all))
    }
    // Windows reads past its cache for certain; macOS is not listed.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = len;
        Ok((read()?, true))
    }
}

/// The bytes this thread has had from storage, by the kernel's count.
#[cfg(target_os = "linux")]
fn bytes_from_storage() -> Option<u64> {
    match std::fs::read_to_string("/proc/thread-self/io") {
        Ok(io) => io
            .lines()
            .find_map(|l| l.strip_prefix("read_bytes: "))?
            .parse()
            .ok(),
        Err(_) => None,
    }
}

fn hash_uncached(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut f = open_uncached(path)?;
    let len = f.metadata()?.len();
    // Not zeros: Btrfs answers a direct read from memory when the buffer was
    // never written to, and `vec![0; …]` is memory nobody has touched.
    let mut room = vec![1u8; CHUNK_BYTES + ALIGN];
    let start = room.as_ptr().align_offset(ALIGN);
    let buf = &mut room[start..start + CHUNK_BYTES];
    let mut hasher = Sha256::new();
    let mut done = 0;
    // By length: a read past the end may be an error here, not 0 bytes.
    while done < len {
        let n = f.read(buf)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        hasher.update(&buf[..n]);
        done += n as u64;
    }
    Ok(hex(&hasher.finalize()))
}

/// Whether a read of `file` is known to come from the disk. Not known is no.
pub(crate) fn can_prove(file: &Path) -> bool {
    #[cfg(test)]
    {
        let _ = by_system;
        !bad_disk::has(bad_disk::Fault::Unproven, file)
    }
    #[cfg(not(test))]
    by_system(file)
}

/// The file systems of Linux whose direct reads a review has seen come from
/// the disk. Through FUSE (NTFS, exFAT) and on network drives they don't.
#[cfg(any(
    test,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
const PROVEN_FILE_SYSTEMS: &[&str] = &["ext4", "xfs", "vfat", "btrfs"];

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn by_system(file: &Path) -> bool {
    let Ok(file) = file.canonicalize() else {
        return false;
    };
    std::fs::read_to_string("/proc/self/mountinfo").is_ok_and(|mounts| {
        fs_type(&mounts, &file).is_some_and(|t| PROVEN_FILE_SYSTEMS.contains(&t))
    })
}

#[cfg(windows)]
fn by_system(file: &Path) -> bool {
    use std::path::{Component, Prefix};
    file.canonicalize().is_ok_and(|file| {
        !matches!(file.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
    })
}

#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
fn by_system(_file: &Path) -> bool {
    false
}

/// The type of the file system that holds `file` (a canonical path), from the
/// text of `/proc/self/mountinfo`: of the longest mount point over it, and of
/// those the one mounted last.
#[cfg(any(
    test,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
fn fs_type<'a>(mountinfo: &'a str, file: &Path) -> Option<&'a str> {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (mount, rest) = line.split_once(" - ")?;
            let point = unescaped(mount.split(' ').nth(4)?);
            file.starts_with(&point)
                .then(|| (point.len(), rest.split(' ').next()))
        })
        // Of equal lengths `max_by_key` takes the last.
        .max_by_key(|(len, _)| *len)?
        .1
}

/// A mount point as mountinfo writes it: a space, tab, line break or
/// backslash is `\` and three octal digits.
#[cfg(any(
    test,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
fn unescaped(point: &str) -> String {
    [
        ("\\040", " "),
        ("\\011", "\t"),
        ("\\012", "\n"),
        ("\\134", "\\"),
    ]
    .iter()
    .fold(point.to_string(), |p, (from, to)| p.replace(from, to))
}

/// The tests' stand-in for drives that misbehave, by folder (per thread, so
/// tests don't meet).
#[cfg(test)]
pub(crate) mod bad_disk {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, PartialEq)]
    pub(crate) enum Fault {
        /// Files read back with a wrong byte.
        WrongByte,
        /// Reads prove nothing; also another drive.
        Unproven,
        /// Another drive: no rename into it.
        OtherDrive,
        /// No link can be made there.
        NoLinks,
        /// Another program saves the file right after it was copied.
        SavedMeanwhile,
        /// A removal happens, its answer is lost and the name still shows.
        LostAnswer,
    }

    type Faults = Vec<(Fault, PathBuf)>;
    thread_local!(static FAULTS: RefCell<Faults> = const { RefCell::new(Vec::new()) });

    pub(crate) fn set(fault: Fault, folder: &Path) {
        FAULTS.with_borrow_mut(|f| f.push((fault, folder.to_path_buf())));
    }

    pub(crate) fn has(fault: Fault, file: &Path) -> bool {
        FAULTS.with_borrow(|f| {
            f.iter()
                .any(|(what, dir)| *what == fault && file.starts_with(dir))
        })
    }

    pub(crate) fn save_meanwhile(file: &Path) {
        if has(Fault::SavedMeanwhile, file) {
            // As most programs save: a new file over the old name, a link too.
            let new = file.with_extension("saved");
            std::fs::write(&new, b"a new edit").unwrap();
            std::fs::rename(&new, file).unwrap();
        }
    }

    pub(crate) fn add(folder: &Path) {
        set(Fault::WrongByte, folder);
    }

    pub(crate) fn add_unproven(folder: &Path) {
        set(Fault::Unproven, folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_system_is_the_one_mounted_over_the_path() {
        let mounts = "\
22 1 8:1 / / rw - ext4 /dev/sda1 rw
30 22 8:2 / /media/card rw shared:1 - vfat /dev/sdb1 rw
31 30 8:3 / /media/card/inner rw - xfs /dev/sdc1 rw
32 22 8:4 / /media/My\\040Disk rw - fuseblk /dev/sdd1 rw
33 22 8:5 / /mnt rw - btrfs /dev/sde1 rw
34 22 0:40 / /mnt rw - tmpfs tmpfs rw
";
        let of = |p: &str| fs_type(mounts, Path::new(p));
        assert_eq!(of("/home/a.NEF"), Some("ext4"));
        assert_eq!(of("/media/card/a.NEF"), Some("vfat"));
        assert_eq!(of("/media/card/inner/a.NEF"), Some("xfs"));
        assert_eq!(of("/media/cards/a.NEF"), Some("ext4"));
        assert_eq!(of("/media/My Disk/a.NEF"), Some("fuseblk"));
        assert_eq!(of("/mnt/a.NEF"), Some("tmpfs"));
        assert!(!PROVEN_FILE_SYSTEMS.contains(&"fuseblk"));
    }

    /// A file of a few MB, on the disk, in `dir`.
    #[cfg(target_os = "linux")]
    fn written(dir: &Path, name: &str) -> std::path::PathBuf {
        let file = dir.join(format!("amb-{name}-{}", std::process::id()));
        std::fs::write(&file, vec![7u8; 3 << 20]).unwrap();
        std::fs::File::open(&file).unwrap().sync_all().unwrap();
        file
    }

    /// The stand-in answers for the other tests; this one holds the read.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_check_reads_the_disk_not_memory() {
        let file = written(&std::env::temp_dir(), "read-disk");
        let measurable = bytes_from_storage().is_some();
        if measurable && by_system(&file) {
            assert_eq!(proof_of(&file, true).unwrap().1, Proof::Proven);
            assert_eq!(proof_of(&file, false).unwrap().1, Proof::FromMemory);
        } else {
            eprintln!("skipped: the read from disk can't be measured here");
        }
        let _ = std::fs::remove_file(&file);
    }

    /// Whatever a list says: bytes that came from memory prove nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_read_from_memory_proves_nothing() {
        let file = written(&std::env::temp_dir(), "buffered");
        let buffered = from_storage(3 << 20, || std::fs::read(&file)).unwrap();
        assert!(!buffered.1);
        let _ = std::fs::remove_file(&file);
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            eprintln!("skipped: no /dev/shm here");
            return;
        }
        let file = written(shm, "tmpfs");
        assert_eq!(proof_of(&file, true).unwrap().1, Proof::FromMemory);
        std::fs::write(&file, b"").unwrap();
        assert_eq!(proof_of(&file, true).unwrap().1, Proof::Proven);
        let _ = std::fs::remove_file(&file);
    }
}
