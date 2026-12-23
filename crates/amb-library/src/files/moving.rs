// SPDX-License-Identifier: GPL-3.0-or-later
//! Carrying out a planned move: file by file, never over another, and a
//! photo whose files can't all move is put back.

use super::*;
use crate::safety::Proof;
#[cfg(test)]
use crate::safety::bad_disk::{self, Fault};

/// Why a planned file can't move: not a photo's file, or its new name
/// changes what kind of file it is.
fn refuse_move(from: &Path, to: &Path) -> Option<String> {
    if !is_photo_file(from) {
        return Some(format!(
            "{}: not a photo or one of its files, left alone",
            from.display()
        ));
    }
    (import::split_name(from).1.to_lowercase() != import::split_name(to).1.to_lowercase()).then(
        || {
            format!(
                "{}: its name can only change before the extension",
                to.display()
            )
        },
    )
}

/// Move the files as planned, links after the files they may point at. A
/// photo whose files can't all be moved is put back as it was, and a file
/// that can't go back is named with both places. A file that isn't a photo's
/// is refused into `errors`, and the rest carries on.
pub fn apply(plan: &[Planned]) -> Done {
    let mut done = Done::default();
    let is_link = |f: &(PathBuf, PathBuf)| f.0.is_symlink();
    let mut photos: Vec<&Planned> = plan.iter().collect();
    photos.sort_by_key(|p| p.files.first().is_some_and(is_link));
    for p in photos {
        if let Some(e) = p.files.iter().find_map(|(a, b)| refuse_move(a, b)) {
            done.errors.push(e);
            continue;
        }
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        // The originals among them that stayed, their copies not proven.
        let mut kept: Vec<PathBuf> = Vec::new();
        // What each of them pointed at, for those that are links.
        let mut targets = Vec::new();
        let mut failed = None;
        let mut files: Vec<&(PathBuf, PathBuf)> = p.files.iter().collect();
        files.sort_by_key(|f| is_link(f));
        for (from, to) in files {
            let target = std::fs::read_link(from).ok();
            // Where an original stays, a link to it or beside it stays too.
            let keep = !(kept.is_empty() && done.kept.is_empty());
            match move_file(from, to, [&done.moves, &moved], keep) {
                Ok(proof) => {
                    if proof == Proof::FromMemory {
                        kept.push(from.clone());
                    }
                    moved.push((from.clone(), to.clone()));
                    targets.push(target);
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(mut e) = failed {
            for ((from, to), target) in moved.iter().zip(&targets).rev() {
                let back = if kept.contains(from) {
                    remove_copy(from, to)
                } else {
                    put_back(from, to, target.as_deref())
                };
                if let Err(stuck) = back {
                    e = format!(
                        "{e}; {}: couldn't be put back from {} ({stuck})",
                        from.display(),
                        to.display()
                    );
                }
            }
            done.errors.push(e);
            continue;
        }
        done.photos += 1;
        done.files += moved.len();
        done.moves.extend(moved);
        done.kept.extend(kept);
    }
    done
}

/// Rename `from` to `to`, never over a file that is there (`AlreadyExists`,
/// and both stay). A hard link does that on any system, and leaves no empty
/// file behind if the power goes. Where none can be made (exFAT, some network
/// drives, another owner's file), the name is reserved first and then renamed
/// onto.
pub(crate) fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    // Windows won't remove a read-only name, so it couldn't finish the link.
    if !(cfg!(windows) && meta.permissions().readonly()) {
        match std::fs::hard_link(from, to) {
            Ok(()) => {
                return std::fs::remove_file(from).or_else(|e| {
                    if std::fs::symlink_metadata(from).is_ok() {
                        let _ = std::fs::remove_file(to);
                        Err(e)
                    } else {
                        Ok(())
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) => {}
        }
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    std::fs::rename(from, to).or_else(|e| after_failed_rename(from, to, meta.len(), e))
}

/// What a rename onto a reserved name that reported `failed` really did. A
/// network drive can lose the answer of one that happened: `to` is then the
/// only copy. It did happen when `from` is gone and `to` has the `len` bytes
/// `from` had. Only the reserved empty file is ever removed.
pub(super) fn after_failed_rename(
    from: &Path,
    to: &Path,
    len: u64,
    failed: std::io::Error,
) -> std::io::Result<()> {
    let gone =
        std::fs::symlink_metadata(from).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let there = std::fs::symlink_metadata(to);
    if gone && there.as_ref().is_ok_and(|m| m.len() == len) {
        return Ok(());
    }
    if there.is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = std::fs::remove_file(to);
    }
    Err(failed)
}

/// Move one file, never over another: a rename, or across drives a checked
/// copy and then the original removed. `moves` are those made before it, for
/// a link to one of them. `FromMemory`: the copy is there but not proven, so
/// the original stayed. With `keep`, a link that has to be made anew stays
/// at `from` as well.
fn move_file(
    from: &Path,
    to: &Path,
    moves: [&[(PathBuf, PathBuf)]; 2],
    keep: bool,
) -> Result<Proof, String> {
    let taken = || format!("{}: already exists", to.display());
    if to.exists() {
        return Err(taken());
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if let Ok(target) = std::fs::read_link(from) {
        return move_link(from, to, &target, moves, keep);
    }
    match rename_on_drive(from, to) {
        Ok(()) => return Ok(Proof::Proven),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken()),
        // Another drive: copy instead.
        Err(_) => {}
    }
    move_by_copy(from, to)
}

/// [`rename_new`], which only works inside one drive. In the tests a folder
/// whose reads prove nothing is another drive.
fn rename_on_drive(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if bad_disk::has(Fault::Unproven, to) {
        return Err(std::io::ErrorKind::CrossesDevices.into());
    }
    rename_new(from, to)
}

/// [`move_file`] of a link: at `to` it must still reach its file, also one
/// that moved, or one on a drive that is away.
fn move_link(
    from: &Path,
    to: &Path,
    target: &Path,
    moves: [&[(PathBuf, PathBuf)]; 2],
    keep: bool,
) -> Result<Proof, String> {
    let (old, new) = (place(from), place(to));
    let (Some(old_dir), Some(new_dir)) = (old.parent(), new.parent()) else {
        return Err(format!("{}: not a file path", from.display()));
    };
    let file = old_dir.join(target);
    let at = place(&file);
    let moved_to = moves
        .into_iter()
        .flatten()
        .find(|(a, _)| place(a) == at)
        .map(|(_, b)| place(b));
    // The target the link needs at `to`; `None` when its own still works.
    let other = match &moved_to {
        Some(t) if place(&new_dir.join(target)) == *t => None,
        Some(t) => Some(match t.file_name() {
            Some(name) if t.parent() == Some(new_dir) => PathBuf::from(name),
            _ => t.clone(),
        }),
        None => (target.is_relative() && new_dir != old_dir).then_some(file),
    };
    let taken = || format!("{}: already exists", to.display());
    let target = match other {
        Some(other) => other,
        None => match rename_on_drive(from, to) {
            Ok(()) => return Ok(Proof::Proven),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken()),
            // Another drive: a file that is there is copied; else the link
            // is made anew.
            Err(_) if moved_to.is_none() && from.exists() => return move_by_copy(from, to),
            Err(_) => target.to_path_buf(),
        },
    };
    link_file(&target, to).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            taken()
        } else {
            format!(
                "{}: it is a link, and one can't be made at {} ({e})",
                from.display(),
                to.display()
            )
        }
    })?;
    if keep {
        return Ok(Proof::FromMemory);
    }
    remove_original(from, to)?;
    Ok(Proof::Proven)
}

/// The same path for every way to write a file's place: its folder resolved,
/// its own name not followed.
pub(super) fn place(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = path.parent().and_then(|d| d.canonicalize().ok());
    match (dir, path.file_name()) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => path,
    }
}

/// Undo one file's move; `target` is what it pointed at when it was a link.
fn put_back(from: &Path, to: &Path, target: Option<&Path>) -> Result<(), String> {
    match target {
        Some(target) if link_file(target, from).is_ok() => {
            std::fs::remove_file(to).map_err(|e| e.to_string())
        }
        // Where no link can be made, it was only renamed.
        Some(_) => rename_new(to, from).map_err(|e| e.to_string()),
        None => match move_file(to, from, [&[], &[]], false)? {
            Proof::Proven => Ok(()),
            Proof::FromMemory => Err("it is back, but that copy can't be proven and stays".into()),
        },
    }
}

/// Undo the move of a file whose original stayed: its copy goes, but only
/// while the original is there.
fn remove_copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::symlink_metadata(from)
        .and_then(|_| std::fs::remove_file(to))
        .map_err(|e| e.to_string())
}

fn link_file(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
    #[cfg(not(any(unix, windows)))]
    Err(std::io::ErrorKind::Unsupported.into())
}

/// [`move_file`] across drives.
pub(super) fn move_by_copy(from: &Path, to: &Path) -> Result<Proof, String> {
    import::copy_file(from, to)?;
    match import::verify_copy(from, to) {
        Ok(Proof::Proven) => {}
        Ok(Proof::FromMemory) => return Ok(Proof::FromMemory),
        Err(e) => {
            let _ = std::fs::remove_file(to);
            return Err(e);
        }
    }
    remove_original(from, to)?;
    Ok(Proof::Proven)
}

/// Remove the original of `to`, its copy (or the link made for it).
fn remove_original(from: &Path, to: &Path) -> Result<(), String> {
    let removed = std::fs::remove_file(from);
    #[cfg(test)]
    let removed = removed.and_then(|()| {
        if bad_disk::has(Fault::LostAnswer, from) {
            return Err(std::io::Error::other("the answer was lost"));
        }
        Ok(())
    });
    removed.or_else(|e| after_failed_removal(from, to, e))
}

/// What a removal that reported `failed` really did: a network drive can
/// lose the answer of one that happened. Not in both places when the
/// original is still there; never in none.
pub(super) fn after_failed_removal(
    from: &Path,
    to: &Path,
    failed: std::io::Error,
) -> Result<(), String> {
    match std::fs::symlink_metadata(from) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => {
            let _ = std::fs::remove_file(to);
            Err(format!("{}: {failed}", from.display()))
        }
        Err(_) => Err(format!(
            "{}: {failed}; it may still be there, and its copy is at {}",
            from.display(),
            to.display()
        )),
    }
}
