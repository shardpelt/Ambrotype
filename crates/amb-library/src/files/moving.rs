// SPDX-License-Identifier: GPL-3.0-or-later
//! Carrying out a planned move: photo by photo, never over another file. All
//! of a photo's files get to their new place before any original goes, and a
//! photo whose files can't all get there is put back.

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

/// A planned file that is a link, as it was before anything moved.
pub(super) struct Link {
    /// Its target, as written in it.
    text: PathBuf,
    /// The place that points at.
    at: PathBuf,
}

/// The planned files that are links, and where every planned file is.
struct Links {
    links: HashMap<PathBuf, Link>,
    planned: HashSet<PathBuf>,
}

fn note_links(plan: &[Planned]) -> Links {
    let files = || plan.iter().flat_map(|p| &p.files).map(|f| &f.0);
    let links: HashMap<PathBuf, Link> = files()
        .filter_map(|from| {
            let text = std::fs::read_link(from).ok()?;
            let at = place(&place(from).parent()?.join(&text));
            Some((from.clone(), Link { text, at }))
        })
        .collect();
    let planned = if links.is_empty() {
        HashSet::new()
    } else {
        files().map(|f| place(f)).collect()
    };
    Links { links, planned }
}

/// Move the files as planned. A photo whose files can't all move is put back
/// as it was (none of its originals has left yet), and a file that can't go
/// back is named with both places. A file that isn't a photo's is refused
/// into `errors`, and the rest carries on. Links move with their text
/// unchanged; those that then point at the wrong place are pointed anew at
/// the end.
pub fn apply(plan: &[Planned]) -> Done {
    let mut done = Done::default();
    let links = note_links(plan);
    for p in plan {
        if let Some(e) = p.files.iter().find_map(|(a, b)| refuse_move(a, b)) {
            done.errors.push(e);
            continue;
        }
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        // Those that were copied: their originals are still there.
        let mut copied: Vec<(PathBuf, PathBuf)> = Vec::new();
        let before = stamps(&p.files);
        let mut proven = true;
        let mut failed = None;
        for (from, to) in &p.files {
            match move_file(from, to, &links, [&done.moves, &moved]) {
                Ok(proof) => {
                    if let Some(proof) = proof {
                        proven &= proof == Proof::Proven;
                        copied.push((from.clone(), to.clone()));
                    }
                    moved.push((from.clone(), to.clone()));
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        // The copy has what the file held before: a save since is only here.
        if failed.is_none() && !copied.is_empty() {
            failed = changed_since(&before).map(|file| {
                format!(
                    "{}: changed while it was being moved, so the photo stays where it was; move it again",
                    file.display()
                )
            });
        }
        if let Some(mut e) = failed {
            for file @ (from, to) in moved.iter().rev() {
                let back = if copied.contains(file) {
                    // Only the copy goes, and only while the original is there.
                    std::fs::symlink_metadata(from).and_then(|_| std::fs::remove_file(to))
                } else {
                    rename_new(to, from)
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
        if !proven {
            done.kept.extend(copied.into_iter().map(|(from, _)| from));
            continue;
        }
        for (from, to) in &copied {
            if let Err(e) = remove_original(from) {
                done.errors.push(in_both(from, to, &e));
                break;
            }
        }
    }
    repoint(&mut done, &links.links);
    done
}

/// Each original as it is before it is copied (`None`: it can't be asked).
pub(crate) type Stamps = Vec<(PathBuf, Option<Stamp>)>;

/// What a link says (`None`: a file), and the size and time of the file
/// itself, for a link the one it points at (`None`: that is away).
type Stamp = (Option<PathBuf>, Option<(u64, std::time::SystemTime)>);

pub(crate) fn stamps(files: &[(PathBuf, PathBuf)]) -> Stamps {
    files
        .iter()
        .map(|(from, _)| (from.clone(), stamp(from)))
        .collect()
}

fn stamp(file: &Path) -> Option<Stamp> {
    let is_link = std::fs::symlink_metadata(file).ok()?.is_symlink();
    let link = is_link.then(|| std::fs::read_link(file)).transpose().ok()?;
    let held = std::fs::metadata(file).ok();
    Some((link, held.and_then(|m| Some((m.len(), m.modified().ok()?)))))
}

/// The original that was saved again since `before`, or a sidecar the photo
/// got since its files were listed, asked right before the originals go: the
/// copy doesn't have that save (reviews 24 and 27).
pub(crate) fn changed_since(before: &Stamps) -> Option<PathBuf> {
    let changed = |(file, was): &(PathBuf, Option<Stamp>)| {
        let (Some((link, held)), Some((link_now, now))) = (was, stamp(file)) else {
            return false;
        };
        *link != link_now || now.is_some() && now != *held
    };
    if let Some((file, _)) = before.iter().find(|b| changed(b)) {
        return Some(file.clone());
    }
    let is_new = |f: &PathBuf| {
        f.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp"))
            && !before.iter().any(|(b, _)| b == f)
    };
    let (first, _) = before.first()?;
    super::companions(first).into_iter().find(is_new)
}

/// When nobody can say whether a file left: nothing more is removed.
fn in_both(from: &Path, to: &Path, e: &std::io::Error) -> String {
    format!(
        "{}: {e}; the photo may now be both there and at {}",
        from.display(),
        to.display()
    )
}

/// Point each link at where the file it pointed at is now, whether the link
/// moved or not: by a new link, or where none can be made, by a copy of that
/// file in its place. A link that stayed keeps a target that is still there,
/// unless that is another file that took its name.
fn repoint(done: &mut Done, links: &HashMap<PathBuf, Link>) {
    if links.is_empty() {
        return;
    }
    let went: HashMap<PathBuf, PathBuf> = done
        .moves
        .iter()
        .map(|(a, b)| (place(a), place(b)))
        .collect();
    let moved = done.moves.iter().cloned();
    let left: HashSet<&PathBuf> = done.moves.iter().map(|(a, _)| a).collect();
    let stayed = links.keys().filter(|from| !left.contains(from));
    let stayed: Vec<_> = stayed.map(|from| (from.clone(), from.clone())).collect();
    let taken: HashSet<PathBuf> = went.values().cloned().collect();
    for (from, at) in moved.chain(stayed).collect::<Vec<_>>() {
        let (Some(link), Ok(text)) = (links.get(&from), std::fs::read_link(&at)) else {
            continue;
        };
        if at == from && link.at.symlink_metadata().is_ok() && !taken.contains(&link.at) {
            continue;
        }
        let target = went.get(&link.at).unwrap_or(&link.at);
        let new = place(&at);
        let Some(dir) = new.parent() else {
            continue;
        };
        if place(&dir.join(&text)) == *target {
            continue;
        }
        let text = match target.file_name() {
            Some(name) if target.parent() == Some(dir) => Path::new(name),
            _ => target,
        };
        let pointed = relink(text, &at)
            .or_else(|_| amb_presets::files::write_atomic(&at, &std::fs::read(target)?));
        if let Err(e) = pointed {
            done.errors.push(format!(
                "{}: it is a link and couldn't be pointed at {} ({e})",
                at.display(),
                target.display()
            ));
        }
    }
}

/// Replace the link at `link` by one to `target`, made beside it first.
fn relink(target: &Path, link: &Path) -> std::io::Result<()> {
    let name = link.file_name().unwrap_or_default().to_string_lossy();
    let tmp = link.with_file_name(format!(".{name}.{}.amb-link", std::process::id()));
    link_file(target, &tmp)?;
    std::fs::rename(&tmp, link).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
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
                return remove_original(from).inspect_err(|e| {
                    if surely_not_done(e, false) {
                        let _ = std::fs::remove_file(to);
                    }
                });
            }
            // Another drive: no name is reserved there.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::CrossesDevices
                ) =>
            {
                return Err(e);
            }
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
/// `from` had. The reserved empty file goes only when it surely didn't.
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
    if surely_not_done(&failed, true) && there.is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = std::fs::remove_file(to);
    }
    Err(failed)
}

/// Whether an error says that the removal, or the `rename`, did not happen.
/// Any other (an I/O error, a time-out, a stale handle) says nothing, and
/// then nothing is removed.
pub(crate) fn surely_not_done(e: &std::io::Error, rename: bool) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        e.kind(),
        PermissionDenied | ReadOnlyFilesystem | ResourceBusy
    ) || rename
        && matches!(
            e.kind(),
            CrossesDevices | Unsupported | InvalidInput | StorageFull | AlreadyExists
        )
}

/// Get one file to its new place, never over another: a rename (`None`), or
/// across drives a checked copy, whose original stays for now, and how well
/// the copy is proven. `moves` are those made before it.
fn move_file(
    from: &Path,
    to: &Path,
    links: &Links,
    moves: [&[(PathBuf, PathBuf)]; 2],
) -> Result<Option<Proof>, String> {
    if to.exists() {
        return Err(taken(to));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    match rename_on_drive(from, to) {
        Ok(()) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken(to)),
        // Another drive, or one that refused: copy instead.
        Err(e) if surely_not_done(&e, true) => {}
        Err(e) => return Err(in_both(from, to, &e)),
    }
    match links.links.get(from) {
        Some(link) => move_link(from, to, link, &links.planned, moves),
        None => copy_across(from, to),
    }
    .map(Some)
}

fn taken(to: &Path) -> String {
    format!("{}: already exists", to.display())
}

/// [`rename_new`], which only works inside one drive. In the tests some
/// folders are another drive.
fn rename_on_drive(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if bad_disk::has(Fault::Unproven, to) || bad_disk::has(Fault::OtherDrive, to) {
        return Err(std::io::ErrorKind::CrossesDevices.into());
    }
    rename_new(from, to)
}

/// [`move_file`] of a link to another drive: what it reaches is copied, or
/// when that moves too (or is away), a link with the same text is made. Where
/// no link can be made, the contents go. The old link stays for now.
fn move_link(
    from: &Path,
    to: &Path,
    link: &Link,
    planned: &HashSet<PathBuf>,
    moves: [&[(PathBuf, PathBuf)]; 2],
) -> Result<Proof, String> {
    let reachable = from.exists();
    if reachable && !planned.contains(&link.at) {
        return copy_across(from, to);
    }
    if let Err(e) = link_file(&link.text, to) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(taken(to));
        }
        if reachable {
            return copy_across(from, to);
        }
        // What it points at has moved already: its contents are there.
        let mut before = moves.into_iter().flatten();
        let Some((_, file)) = before.find(|(a, _)| place(a) == link.at) else {
            return Err(format!(
                "{}: it is a link, and one can't be made at {} ({e})",
                from.display(),
                to.display()
            ));
        };
        return copy_across(file, to);
    }
    // A link made anew is as good as its drive.
    let proven = to.parent().is_none_or(crate::safety::can_prove);
    Ok(if proven {
        Proof::Proven
    } else {
        Proof::FromMemory
    })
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

fn link_file(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if bad_disk::has(Fault::NoLinks, link) {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
    #[cfg(not(any(unix, windows)))]
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Copy `from` to `to` and read the copy back. `from` stays.
pub(super) fn copy_across(from: &Path, to: &Path) -> Result<Proof, String> {
    import::copy_file(from, to)?;
    let proof = import::verify_copy(from, to).inspect_err(|_| {
        let _ = std::fs::remove_file(to);
    });
    #[cfg(test)]
    bad_disk::save_meanwhile(from);
    proof
}

/// Remove an original whose copy is in place. Gone already is done; after any
/// other error its copy stays, whatever the old name then shows: a network
/// drive can lose the answer of a removal that happened.
pub(crate) fn remove_original(from: &Path) -> std::io::Result<()> {
    let removed = std::fs::remove_file(from);
    #[cfg(test)]
    let removed = removed.and_then(|()| {
        if bad_disk::has(Fault::LostAnswer, from) {
            std::fs::write(from, b"")?;
            return Err(std::io::Error::other("the answer was lost"));
        }
        Ok(())
    });
    removed.or_else(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(e),
    })
}
