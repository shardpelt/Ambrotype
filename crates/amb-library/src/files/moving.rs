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

/// Move the files as planned. A photo whose files can't all be moved is put
/// back as it was, and a file that can't go back is named with both places. A
/// file that isn't a photo's is refused into `errors`, and the rest carries
/// on. Links move with their text unchanged; those that then point at the
/// wrong place are pointed anew at the end.
pub fn apply(plan: &[Planned]) -> Done {
    let mut done = Done::default();
    let links = note_links(plan);
    for p in plan {
        if let Some(e) = p.files.iter().find_map(|(a, b)| refuse_move(a, b)) {
            done.errors.push(e);
            continue;
        }
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        // The originals among them that stayed, their copies not proven.
        let mut kept: Vec<PathBuf> = Vec::new();
        let mut failed = None;
        // The folders the files were in, to go back to those and no others.
        let mut folders = Vec::new();
        for (from, to) in &p.files {
            let folder = folder_of(from);
            match move_file(from, to, &links, [&done.moves, &moved]) {
                Ok(proof) => {
                    if proof == Proof::FromMemory {
                        kept.push(from.clone());
                    }
                    moved.push((from.clone(), to.clone()));
                    folders.push(folder);
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(mut e) = failed {
            for ((from, to), folder) in moved.iter().zip(&folders).rev() {
                let back = if kept.contains(from) {
                    remove_copy(from, to)
                } else {
                    put_back(from, to, *folder, links.links.get(from))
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
    repoint(&mut done, &links.links);
    done
}

/// Point each moved link at where the file it pointed at is now: by a new
/// link, or where none can be made, by a copy of that file in its place.
fn repoint(done: &mut Done, links: &HashMap<PathBuf, Link>) {
    if links.is_empty() {
        return;
    }
    let went: HashMap<PathBuf, PathBuf> = done
        .moves
        .iter()
        .map(|(a, b)| (place(a), place(b)))
        .collect();
    for (from, to) in &done.moves {
        let (Some(link), Ok(text)) = (links.get(from), std::fs::read_link(to)) else {
            continue;
        };
        let target = went.get(&link.at).unwrap_or(&link.at);
        let new = place(to);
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
        let pointed = relink(text, to)
            .or_else(|_| amb_presets::files::write_atomic(to, &std::fs::read(target)?));
        if let Err(e) = pointed {
            done.errors.push(format!(
                "{}: it is a link and couldn't be pointed at {} ({e})",
                to.display(),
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
/// copy and then the original removed. `moves` are those made before it.
/// `FromMemory`: the copy is there but not proven, so the original stayed.
fn move_file(
    from: &Path,
    to: &Path,
    links: &Links,
    moves: [&[(PathBuf, PathBuf)]; 2],
) -> Result<Proof, String> {
    if to.exists() {
        return Err(taken(to));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    match rename_on_drive(from, to) {
        Ok(()) => return Ok(Proof::Proven),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken(to)),
        // Another drive: copy instead.
        Err(_) => {}
    }
    match links.links.get(from) {
        Some(link) => move_link(from, to, link, &links.planned, moves),
        None => move_by_copy(from, to),
    }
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
/// no link can be made, the contents go.
fn move_link(
    from: &Path,
    to: &Path,
    link: &Link,
    planned: &HashSet<PathBuf>,
    moves: [&[(PathBuf, PathBuf)]; 2],
) -> Result<Proof, String> {
    let reachable = from.exists();
    if reachable && !planned.contains(&link.at) {
        return move_by_copy(from, to);
    }
    if let Err(e) = link_file(&link.text, to) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(taken(to));
        }
        if reachable {
            return move_by_copy(from, to);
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
        import::copy_file(file, to)?;
        let proof = import::verify_copy(file, to).inspect_err(|_| {
            let _ = std::fs::remove_file(to);
        })?;
        if proof == Proof::Proven {
            remove_original(from, to)?;
        }
        return Ok(proof);
    }
    // Made anew on a drive that proves nothing: the old one stays, beside
    // the originals that do.
    if to
        .parent()
        .is_some_and(|dir| !crate::safety::can_prove(dir))
    {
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

/// Which folder `file` is in: the number of its drive on Unix, so an empty
/// mount folder isn't taken for the drive that was there. `None`: no folder.
pub(super) fn folder_of(file: &Path) -> Option<u64> {
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty());
    let meta = std::fs::metadata(dir.unwrap_or(Path::new("."))).ok()?;
    #[cfg(unix)]
    let drive = std::os::unix::fs::MetadataExt::dev(&meta);
    #[cfg(not(unix))]
    let drive = 0;
    meta.is_dir().then_some(drive)
}

/// Undo one file's move; `link` when it was one, to get its old text back.
/// Only into the `folder` it left ([`folder_of`]), never making one.
pub(super) fn put_back(
    from: &Path,
    to: &Path,
    folder: Option<u64>,
    link: Option<&Link>,
) -> Result<(), String> {
    if folder.is_none() || folder_of(from) != folder {
        return Err("its folder is gone, or is on another drive now".into());
    }
    match link {
        Some(link) if link_file(&link.text, from).is_ok() => {
            std::fs::remove_file(to).map_err(|e| e.to_string())
        }
        // Where no link can be made, it was only renamed.
        Some(_) => rename_new(to, from).map_err(|e| e.to_string()),
        None => {
            let none = Links {
                links: HashMap::new(),
                planned: HashSet::new(),
            };
            match move_file(to, from, &none, [&[], &[]])? {
                Proof::Proven => Ok(()),
                Proof::FromMemory => {
                    Err("it is back, but that copy can't be proven and stays".into())
                }
            }
        }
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
