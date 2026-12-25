// SPDX-License-Identifier: GPL-3.0-or-later
//! File care: moving, renaming and deleting photos together with what
//! belongs to them, so a raw never loses its sidecar, its JPEG twin or its
//! virtual copies.
//!
//! A photo's files are the files in its folder with its photo name
//! (`IMG_1.NEF`, `IMG_1.JPG`, `IMG_1.xmp`, `IMG_1.copy-2.xmp`, and for a
//! JPEG `IMG_1.jpg.xmp`), as Import groups them. A move or rename is
//! planned first, so the user sees every new name before anything happens;
//! nothing is overwritten (a taken name gets `-2`, `-3`, …). Deleting moves
//! the files to the system's trash. Photos moved outside the app can be
//! found again by name and size.

use crate::import;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod moving;
pub use moving::apply;
pub(crate) use moving::{
    Stamps, changed_since, place, remove_original, rename_new, stamps, surely_not_done,
};

/// Most paths in one call to the system's trash helper (PowerShell, the
/// Finder): Windows caps a command line near 32,000 characters, and a
/// Finder call that runs past its 2-minute timeout stops half done.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const TRASH_CHUNK: usize = 50;

/// A photo's files: its own first, then the others in its folder with its
/// photo name. A virtual copy stands for its photo.
pub fn companions(photo: &Path) -> Vec<PathBuf> {
    let main = amb_engine::source_path(photo);
    let Some(dir) = main.parent() else {
        return vec![main];
    };
    let stem = import::split_name(&main).0.to_lowercase();
    let mut out = vec![main.clone()];
    let mut others: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        // A link whose drive is away is the photo's too.
        .filter(|p| p.is_file() || p.is_symlink() && !p.exists())
        .filter(|p| p != &main && import::split_name(p).0.to_lowercase() == stem)
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    others.sort();
    out.extend(others);
    out
}

/// Where photos go.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    /// Into a folder, names kept.
    Move { folder: PathBuf },
    /// New names from a template (Import's tokens), in their folders.
    Rename { template: String },
    /// Into dated folders under `root` from a folder template such as
    /// `{yyyy}/{yyyy}-{mm}-{dd}`, names kept.
    Dated { root: PathBuf, template: String },
}

/// One photo's planned move: each of its files, old and new.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Planned {
    /// The photo as listed (a virtual copy's sidecar, or its file).
    pub photo: PathBuf,
    /// Where the photo as listed ends up.
    pub to: PathBuf,
    pub files: Vec<(PathBuf, PathBuf)>,
}

/// What applying a plan did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Done {
    pub photos: usize,
    pub files: usize,
    pub errors: Vec<String>,
    /// Every file moved, old and new: to follow them in the catalogue and
    /// collections, and to undo.
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// Originals that stayed though they count as moved: their copies, at the
    /// new place, can't be proven to be on the disk.
    pub kept: Vec<PathBuf>,
}

/// The one line `amb` says after a Move that kept originals (the editor has
/// the same words).
pub fn kept_line(n: usize) -> String {
    format!(
        "Originals left where they are: {n}. This drive can't show what it really stored, \
         so the copies can't be proven. Check them, then delete the originals yourself."
    )
}

/// Plan moving `photos` to `target`. Photos already where they'd go are
/// left out; a name taken by another file gets `-2`, `-3`, …
pub fn plan(photos: &[PathBuf], target: &Target) -> Result<Vec<Planned>, String> {
    if let Target::Rename { template } | Target::Dated { template, .. } = target {
        import::check_template(template)?;
    }
    // Each photo once (a photo and its virtual copies move together), in
    // capture order for {seq}.
    let mut seen = HashSet::new();
    let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for p in photos {
        let main = amb_engine::source_path(p);
        if seen.insert(main.clone()) {
            groups.push((p.clone(), companions(p)));
        }
    }
    let captured = |p: &Path| {
        amb_engine::raw::read_metadata(&amb_engine::source_path(p))
            .ok()
            .and_then(|(_, m)| m.date_time_original)
            .unwrap_or_default()
    };
    if matches!(target, Target::Rename { .. }) {
        groups.sort_by_cached_key(|(p, _)| (captured(p), p.clone()));
    }
    let moving: HashSet<PathBuf> = groups.iter().flat_map(|(_, f)| f.iter().cloned()).collect();
    // Photo names taken in each folder (by files staying, or planned).
    let mut taken: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut out = Vec::new();
    for (seq, (photo, files)) in groups.into_iter().enumerate() {
        let main = &files[0];
        let (stem, _) = import::split_name(main);
        let (dir, new_stem) = match target {
            Target::Move { folder } => (folder.clone(), stem.clone()),
            Target::Rename { template } => (
                main.parent().unwrap_or(Path::new("")).to_path_buf(),
                import::file_name(template, main, seq as u32 + 1)?,
            ),
            Target::Dated { root, template } => {
                let mut dir = root.clone();
                for part in template.split('/').filter(|p| !p.trim().is_empty()) {
                    dir.push(import::file_name(part, main, seq as u32 + 1)?);
                }
                (dir, stem.clone())
            }
        };
        let names = taken.entry(dir.clone()).or_insert_with(|| {
            std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| !moving.contains(p))
                .map(|p| import::split_name(&p).0.to_lowercase())
                .collect()
        });
        let mut chosen = new_stem.clone();
        let mut n = 2;
        while names.contains(&chosen.to_lowercase()) {
            chosen = format!("{new_stem}-{n}");
            n += 1;
        }
        names.insert(chosen.to_lowercase());
        let files: Vec<(PathBuf, PathBuf)> = files
            .iter()
            .map(|f| {
                let rest = import::split_name(f).1;
                (f.clone(), dir.join(format!("{chosen}{rest}")))
            })
            .collect();
        if files.iter().all(|(a, b)| a == b) {
            continue;
        }
        let to = files
            .iter()
            .find(|(a, _)| a == &photo)
            .map(|(_, b)| b.clone())
            .unwrap_or_else(|| files[0].1.clone());
        out.push(Planned { photo, to, files });
    }
    Ok(out)
}

/// A file this module may move or trash: a photo, a sidecar, or a file
/// named like a photo beside it (its companion). The page sends the paths,
/// so nothing else (a key, a document) can be moved by naming it.
pub fn is_photo_file(f: &Path) -> bool {
    if crate::folder::is_photo(f) || import::split_name(f).1.eq_ignore_ascii_case(".xmp") {
        return true;
    }
    let stem = import::split_name(f).0.to_lowercase();
    let Some(dir) = f.parent() else {
        return false;
    };
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .any(|p| {
            p != f && crate::folder::is_photo(&p) && import::split_name(&p).0.to_lowercase() == stem
        })
}

/// Move `photos` and all their files to the system's trash. Returns how
/// many files went.
pub fn trash(photos: &[PathBuf]) -> Result<usize, String> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for p in photos {
        // A virtual copy alone goes on its own: its photo stays.
        let mine = if amb_engine::virtual_copy_of(p).is_some() {
            vec![p.clone()]
        } else {
            companions(p)
        };
        for f in mine {
            if seen.insert(f.clone()) {
                files.push(f);
            }
        }
    }
    // A link counts as the file it is, not what it points at.
    files.retain(|f| std::fs::symlink_metadata(f).is_ok());
    if files.is_empty() {
        return Ok(0);
    }
    // Every file is tried; the error names each that failed.
    trash_files(&files)?;
    // The helpers can answer "done" with files left (PowerShell gives the
    // last statement's result): what is still there decides.
    still_there(&files)?;
    Ok(files.len())
}

/// An error naming the files that are still on disk.
fn still_there(files: &[PathBuf]) -> Result<(), String> {
    let left: Vec<String> = files
        .iter()
        .filter(|f| std::fs::symlink_metadata(f).is_ok())
        .map(|f| f.display().to_string())
        .collect();
    match left.as_slice() {
        [] => Ok(()),
        [one] => Err(format!("{one}: couldn't be moved to the trash")),
        [first, ..] => Err(format!(
            "{} files couldn't be moved to the trash, {first} among them",
            left.len()
        )),
    }
}

/// [`trash`] for paths from the page: those that aren't a photo's files
/// are left out and named in the second value.
pub fn trash_checked(photos: &[PathBuf]) -> Result<(usize, Vec<String>), String> {
    let (ok, bad): (Vec<PathBuf>, Vec<PathBuf>) =
        photos.iter().cloned().partition(|p| is_photo_file(p));
    let refused = bad
        .iter()
        .map(|p| {
            format!(
                "{}: not a photo or one of its files, left alone",
                p.display()
            )
        })
        .collect();
    Ok((trash(&ok)?, refused))
}

/// Move exactly these files to the system's trash.
#[cfg(target_os = "linux")]
pub fn trash_files(files: &[PathBuf]) -> Result<(), String> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or("no home folder for the trash")?
        .join("Trash");
    linux_trash_all(files, &home)
}

/// Trash each file; one that fails doesn't stop the rest, and the error
/// names every failure.
#[cfg(target_os = "linux")]
fn linux_trash_all(files: &[PathBuf], home_trash: &Path) -> Result<(), String> {
    let errors: Vec<String> = files
        .iter()
        .filter_map(|f| linux_trash(f, home_trash).err())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// The freedesktop.org trash: the home trash on the home drive, otherwise
/// `.Trash-<uid>` at the top of the file's drive.
#[cfg(target_os = "linux")]
fn linux_trash(file: &Path, home_trash: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let err = |e: std::io::Error| format!("{}: {e}", file.display());
    // The folder is made absolute, the file itself is not followed: a link
    // goes to the trash as the link, never its target.
    let leaf = file
        .file_name()
        .ok_or_else(|| err(std::io::ErrorKind::InvalidInput.into()))?;
    let dir = file
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = std::fs::canonicalize(dir).map_err(err)?.join(leaf);
    let meta = std::fs::symlink_metadata(&file).map_err(err)?;
    let home_dev = std::fs::create_dir_all(home_trash)
        .and_then(|_| std::fs::metadata(home_trash))
        .map(|m| m.dev());
    let trash = if home_dev.as_ref().is_ok_and(|d| *d == meta.dev()) {
        home_trash.to_path_buf()
    } else {
        // The top of the file's drive: the last parent on the same device.
        let mut top = file.parent().unwrap_or(Path::new("/")).to_path_buf();
        while let Some(up) = top.parent() {
            if std::fs::metadata(up).map(|m| m.dev()).ok() != Some(meta.dev()) {
                break;
            }
            top = up.to_path_buf();
        }
        let uid = std::fs::metadata(std::env::var_os("HOME").unwrap_or_default())
            .map(|m| m.uid())
            .unwrap_or(0);
        top.join(format!(".Trash-{uid}"))
    };
    let (files_dir, info_dir) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files_dir).map_err(err)?;
    std::fs::create_dir_all(&info_dir).map_err(err)?;
    let name = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut pick = name.clone();
    let mut n = 2;
    while files_dir.join(&pick).exists() || info_dir.join(format!("{pick}.trashinfo")).exists() {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) => (s.to_string(), format!(".{e}")),
            None => (name.clone(), String::new()),
        };
        pick = format!("{stem}.{n}{ext}");
        n += 1;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let info = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_path(&file),
        iso_time(now)
    );
    std::fs::write(info_dir.join(format!("{pick}.trashinfo")), info).map_err(err)?;
    std::fs::rename(&file, files_dir.join(&pick)).map_err(|e| {
        let _ = std::fs::remove_file(info_dir.join(format!("{pick}.trashinfo")));
        err(e)
    })
}

#[cfg(target_os = "linux")]
fn percent_path(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str()
        .as_bytes()
        .iter()
        .map(|&b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Seconds since 1970 as "YYYY-MM-DDThh:mm:ss" (UTC).
#[cfg(target_os = "linux")]
fn iso_time(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The Finder's trash, so "Put Back" works.
#[cfg(target_os = "macos")]
pub fn trash_files(files: &[PathBuf]) -> Result<(), String> {
    each_chunk(files, |chunk| {
        run_helper("osascript", &["-e", &finder_script(chunk)])
    })
}

/// The AppleScript that moves `files` to the Finder's trash.
#[cfg(any(target_os = "macos", test))]
fn finder_script(files: &[PathBuf]) -> String {
    let list: Vec<String> = files
        .iter()
        .map(|f| {
            let s = f
                .display()
                .to_string()
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            format!("POSIX file \"{s}\"")
        })
        .collect();
    format!(
        "tell application \"Finder\" to delete {{{}}}",
        list.join(", ")
    )
}

/// The Recycle Bin.
#[cfg(target_os = "windows")]
pub fn trash_files(files: &[PathBuf]) -> Result<(), String> {
    each_chunk(files, |chunk| {
        let script = recycle_script(chunk);
        run_helper(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", &script],
        )
    })
}

/// `text` for between single quotes in PowerShell, where the curly quotes
/// (U+2018 to U+201B) end a text as `'` does: each is doubled.
#[cfg(any(target_os = "windows", test))]
fn powershell_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            out.push(c);
        }
    }
    out
}

/// The PowerShell that moves `files` to the Recycle Bin. It goes on past
/// a file that fails and exits 1 if any did (on its own, PowerShell's exit
/// code is only the last file's).
#[cfg(any(target_os = "windows", test))]
fn recycle_script(files: &[PathBuf]) -> String {
    let list: Vec<String> = files
        .iter()
        .map(|f| format!("'{}'", powershell_text(&f.display().to_string())))
        .collect();
    format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; $failed = 0; foreach ($f in @({})) {{ try {{ [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($f, 'OnlyErrorDialogs', 'SendToRecycleBin') }} catch {{ $failed = 1; [Console]::Error.WriteLine(\"${{f}}: $($_.Exception.Message)\") }} }}; exit $failed",
        list.join(", ")
    )
}

/// Run `helper` on each chunk of `files`; a chunk that fails doesn't stop
/// the next, and the error holds every failure.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn each_chunk(
    files: &[PathBuf],
    helper: impl Fn(&[PathBuf]) -> Result<(), String>,
) -> Result<(), String> {
    let errors: Vec<String> = files
        .chunks(TRASH_CHUNK)
        .filter_map(|c| helper(c).err())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Run a trash helper; its error output is the message when it fails.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_helper(program: &str, args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn trash_files(_files: &[PathBuf]) -> Result<(), String> {
    Err("there is no trash on this system".into())
}

/// Missing photos (path, size they had) found in `folder` or its
/// subfolders by name and size: (old path, new path). A name found more
/// than once with that size is left alone.
pub fn find_moved(missing: &[(PathBuf, i64)], folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut found: HashMap<(String, u64), Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(t) if t.is_file() => {
                    let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    found.entry((name.to_lowercase(), len)).or_default().push(p);
                }
                _ => {}
            }
        }
    }
    missing
        .iter()
        .filter_map(|(old, size)| {
            let name = old.file_name()?.to_string_lossy().to_lowercase();
            match found.get(&(name, *size as u64))?.as_slice() {
                [one] => Some((old.clone(), one.clone())),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::moving::{after_failed_rename, copy_across};
    use super::*;
    use crate::safety::bad_disk::{self, Fault};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(dir: &Path, names: &[&str]) {
        for n in names {
            std::fs::write(dir.join(n), n.as_bytes()).unwrap();
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_rename_never_replaces_a_file() {
        let d = folder("rename-new");
        touch(&d, &["a.NEF", "b.NEF"]);
        let taken = rename_new(&d.join("a.NEF"), &d.join("b.NEF")).unwrap_err();
        assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(d.join("a.NEF")).unwrap(), b"a.NEF");
        assert_eq!(std::fs::read(d.join("b.NEF")).unwrap(), b"b.NEF");
        // A rename that fails leaves no reserved name behind.
        assert!(rename_new(&d.join("gone"), &d.join("c.NEF")).is_err());
        assert_eq!(names(&d), ["a.NEF", "b.NEF"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_rename_that_reports_an_error_never_loses_the_file() {
        let d = folder("lost-answer");
        let failed = || std::io::Error::other("the answer was lost");
        let (from, to) = (d.join("a"), d.join("b"));
        let refused = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        // Nobody can say: nothing is removed, and both places are named.
        std::fs::write(&to, b"").unwrap();
        assert!(after_failed_rename(&from, &to, 5, failed()).is_err());
        assert!(to.exists());
        // It happened: `to` is the only copy.
        std::fs::write(&to, b"photo").unwrap();
        assert!(after_failed_rename(&from, &to, 5, failed()).is_ok());
        assert_eq!(std::fs::read(&to).unwrap(), b"photo");
        // It didn't, and a file that isn't ours to remove is there.
        touch(&d, &["a"]);
        assert!(after_failed_rename(&from, &to, 5, failed()).is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"photo");
        // It surely didn't: the reserved name goes.
        std::fs::write(&to, b"").unwrap();
        assert!(after_failed_rename(&from, &to, 5, refused()).is_err());
        assert_eq!(names(&d), ["a"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_read_only_file_moves() {
        let d = folder("read-only");
        touch(&d, &["a.NEF"]);
        let mut only = std::fs::metadata(d.join("a.NEF")).unwrap().permissions();
        only.set_readonly(true);
        std::fs::set_permissions(d.join("a.NEF"), only).unwrap();
        rename_new(&d.join("a.NEF"), &d.join("b.NEF")).unwrap();
        assert_eq!(names(&d), ["b.NEF"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_copies_to_one_name_leave_one_whole_file() {
        let d = folder("two-copies");
        let bytes = [vec![b'a'; 100_000], vec![b'b'; 100_000]];
        std::fs::write(d.join("a"), &bytes[0]).unwrap();
        std::fs::write(d.join("b"), &bytes[1]).unwrap();
        // Again and again, for the two to meet.
        for i in 0..50 {
            let to = d.join(format!("{i}.NEF"));
            let start = std::sync::Barrier::new(2);
            let done: Vec<_> = std::thread::scope(|s| {
                ["a", "b"]
                    .map(|n| {
                        let (from, to, start) = (d.join(n), &to, &start);
                        s.spawn(move || {
                            start.wait();
                            import::copy_file(&from, to)
                        })
                    })
                    .map(|t| t.join().unwrap())
                    .into()
            });
            let won: Vec<usize> = (0..2).filter(|&n| done[n].is_ok()).collect();
            assert_eq!(won.len(), 1, "round {i}: {done:?}");
            let lost = done[1 - won[0]].as_ref().unwrap_err();
            assert!(lost.contains("already exists"), "{lost}");
            assert_eq!(std::fs::read(&to).unwrap(), bytes[won[0]]);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_stored_wrong_keeps_the_original() {
        let d = folder("bad-copy");
        touch(&d, &["a.NEF"]);
        let other = d.join("other-drive");
        crate::safety::bad_disk::add(&other);
        let why = copy_across(&d.join("a.NEF"), &other.join("a.NEF")).unwrap_err();
        assert!(why.contains("doesn't match"), "{why}");
        assert_eq!(std::fs::read(d.join("a.NEF")).unwrap(), b"a.NEF");
        assert!(names(&other).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_sidecar_never_stays_behind_alone() {
        let d = folder("goes-last");
        touch(&d, &["a.NEF", "a.xmp"]);
        let (far, odd) = (d.join("far"), d.join("odd"));
        bad_disk::set(Fault::OtherDrive, &far);
        bad_disk::add_unproven(&odd);
        let done = apply(&[Planned {
            photo: d.join("a.NEF"),
            to: far.join("a.NEF"),
            files: vec![
                (d.join("a.NEF"), far.join("a.NEF")),
                (d.join("a.xmp"), odd.join("a.xmp")),
            ],
        }]);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!(done.kept, [d.join("a.NEF"), d.join("a.xmp")]);
        assert!(d.join("a.NEF").is_file() && d.join("a.xmp").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_photo_that_fails_across_drives_never_left() {
        let d = folder("never-left");
        touch(&d, &["a.NEF", "a.xmp"]);
        let far = d.join("far");
        std::fs::create_dir_all(&far).unwrap();
        std::fs::write(far.join("a.xmp"), b"theirs").unwrap();
        bad_disk::set(Fault::OtherDrive, &far);
        // A copy put back would not be read-only; the original left alone is.
        let mut only_read = std::fs::metadata(d.join("a.NEF")).unwrap().permissions();
        only_read.set_readonly(true);
        std::fs::set_permissions(d.join("a.NEF"), only_read).unwrap();
        let files = ["a.NEF", "a.xmp"]
            .map(|n| (d.join(n), far.join(n)))
            .to_vec();
        let done = apply(&[Planned {
            photo: d.join("a.NEF"),
            to: far.join("a.NEF"),
            files,
        }]);
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        assert_eq!(names(&far), ["a.xmp"]);
        let first = std::fs::metadata(d.join("a.NEF")).unwrap();
        assert!(first.permissions().readonly(), "not the original");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The removal happens, reports an error, and the old name still shows (a
    /// network drive's cache): the copy is then the only one.
    #[test]
    fn a_removal_that_reports_an_error_never_loses_both() {
        let d = folder("lost-removal");
        touch(&d, &["a.NEF", "a.xmp"]);
        let far = d.join("far");
        bad_disk::set(Fault::OtherDrive, &far);
        bad_disk::set(Fault::LostAnswer, &d.join("a.NEF"));
        let photos = [d.join("a.NEF")];
        let folder = far.clone();
        let done = apply(&plan(&photos, &Target::Move { folder }).unwrap());
        assert_eq!(text(far.join("a.NEF")), "a.NEF");
        assert_eq!(text(far.join("a.xmp")), "a.xmp");
        // No removal after the one nobody can tell about.
        assert_eq!(text(d.join("a.xmp")), "a.xmp");
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        for place in [d.join("a.NEF"), far.join("a.NEF")] {
            let place = place.display().to_string();
            assert!(done.errors[0].contains(&place), "{:?}", done.errors);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_whose_photo_stayed_follows_its_target() {
        let d = folder("links-stayed");
        std::fs::create_dir_all(d.join("to")).unwrap();
        touch(&d, &["a.NEF", "b.NEF", "b.xmp", "to/a.NEF"]);
        std::os::unix::fs::symlink("b.xmp", d.join("a.xmp")).unwrap();
        let plan = |n: &str, x: &str| Planned {
            photo: d.join(n),
            to: d.join("to").join(n),
            files: [x, n].map(|f| (d.join(f), d.join("to").join(f))).to_vec(),
        };
        // a's place is taken after its link moved; b moves.
        let done = apply(&[plan("a.NEF", "a.xmp"), plan("b.NEF", "b.xmp")]);
        assert_eq!(
            (done.photos, done.errors.len()),
            (1, 1),
            "{:?}",
            done.errors
        );
        assert!(d.join("a.xmp").is_symlink());
        assert_eq!(text(d.join("a.xmp")), "b.xmp");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An edit saved after its sidecar was copied is only in the original.
    #[test]
    fn an_edit_saved_during_a_move_to_another_drive_is_kept() {
        let d = folder("saved-meanwhile");
        touch(&d, &["a.xmp", "a.NEF", "b.NEF"]);
        let far = d.join("far");
        bad_disk::set(Fault::OtherDrive, &far);
        bad_disk::set(Fault::SavedMeanwhile, &d.join("a.xmp"));
        let plan = |names: &[&str]| Planned {
            photo: d.join(names[0]),
            to: far.join(names[0]),
            files: names.iter().map(|n| (d.join(n), far.join(n))).collect(),
        };
        let done = apply(&[plan(&["a.xmp", "a.NEF"]), plan(&["b.NEF"])]);
        assert_eq!((done.photos, done.errors.len()), (1, 1));
        assert!(
            done.errors[0].contains("a.xmp: changed while"),
            "{:?}",
            done.errors
        );
        assert_eq!(std::fs::read(d.join("a.xmp")).unwrap(), b"a new edit");
        assert!(d.join("a.NEF").is_file());
        assert_eq!(names(&far), ["b.NEF"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A linked sidecar that another program replaces, and a photo's first
    /// sidecar, made while it waited for its turn.
    #[cfg(unix)]
    #[test]
    fn a_replaced_link_and_a_first_sidecar_keep_the_photo_in_its_place() {
        let d = folder("saved-link");
        touch(&d, &["a.NEF", "b.NEF", "c.NEF", "c.xmp", "master"]);
        std::os::unix::fs::symlink("master", d.join("a.xmp")).unwrap();
        let far = d.join("far");
        bad_disk::set(Fault::OtherDrive, &far);
        bad_disk::set(Fault::SavedMeanwhile, &d.join("a.xmp"));
        let photos = ["a.NEF", "b.NEF", "c.NEF"].map(|n| d.join(n));
        let plan = plan(
            &photos,
            &Target::Move {
                folder: far.clone(),
            },
        );
        std::fs::write(d.join("b.xmp"), "a first edit").unwrap();
        let done = apply(&plan.unwrap());
        assert_eq!((done.photos, done.errors.len()), (1, 2));
        for (error, name) in done.errors.iter().zip(["a.xmp", "b.xmp"]) {
            assert!(error.contains(&format!("{name}: changed while")), "{error}");
        }
        assert_eq!(std::fs::read(d.join("a.xmp")).unwrap(), b"a new edit");
        assert!(d.join("a.NEF").is_file() && d.join("b.NEF").is_file());
        assert_eq!(names(&far), ["c.NEF", "c.xmp"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Renumbered photos take each other's names: a link follows its own
    /// target, not the file that has the name now.
    #[cfg(unix)]
    #[test]
    fn links_of_renumbered_photos_keep_their_own_target() {
        let d = folder("links-renumbered");
        touch(&d, &["2.NEF", "3.NEF", "4.NEF", "4.xmp", "master.xmp"]);
        std::os::unix::fs::symlink("4.xmp", d.join("2.xmp")).unwrap();
        std::os::unix::fs::symlink("master.xmp", d.join("3.xmp")).unwrap();
        let plan = |a: &str, b: &str| Planned {
            photo: d.join(format!("{a}.NEF")),
            to: d.join(format!("{b}.NEF")),
            files: ["xmp", "NEF"]
                .map(|e| (d.join(format!("{a}.{e}")), d.join(format!("{b}.{e}"))))
                .to_vec(),
        };
        let done = apply(&[plan("2", "1"), plan("3", "2"), plan("4", "3")]);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        let read = |n: &str| std::fs::read_to_string(d.join(n)).unwrap();
        assert_eq!(read("1.xmp"), "4.xmp");
        assert_eq!(read("2.xmp"), "master.xmp");
        assert_eq!(read("3.xmp"), "4.xmp");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// No name is reserved on another drive: the answer comes at once.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_rename_to_another_drive_reserves_nothing() {
        let d = folder("cross");
        touch(&d, &["a.NEF"]);
        let other = Path::new("/dev/shm").join(format!("amb-cross-{}", std::process::id()));
        if std::fs::create_dir_all(&other).is_err() {
            eprintln!("skipped: no /dev/shm here");
            return;
        }
        // A file made and removed again would still change the folder's time.
        let old = std::time::SystemTime::UNIX_EPOCH;
        std::fs::File::open(&other)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let why = rename_new(&d.join("a.NEF"), &other.join("a.NEF")).unwrap_err();
        assert_eq!(why.kind(), std::io::ErrorKind::CrossesDevices);
        assert_eq!(std::fs::metadata(&other).unwrap().modified().unwrap(), old);
        let _ = std::fs::remove_dir_all(&other);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// `plan` and `apply` a move of `photos` to `to`, which must go well.
    #[cfg(unix)]
    fn moved_to(d: &Path, photos: &[&str], to: &Path) -> Done {
        let photos: Vec<PathBuf> = photos.iter().map(|p| d.join(p)).collect();
        let folder = to.to_path_buf();
        let done = apply(&plan(&photos, &Target::Move { folder }).unwrap());
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        done
    }

    fn text(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_another_photo_of_the_move_follows_it() {
        for order in [["a.NEF", "b.NEF"], ["b.NEF", "a.NEF"]] {
            let d = folder("links-photos");
            touch(&d, &["a.NEF", "b.NEF", "b.xmp"]);
            std::os::unix::fs::symlink("b.xmp", d.join("a.xmp")).unwrap();
            // In place, both renamed.
            let template = "t-{seq}".to_string();
            let photos = order.map(|p| d.join(p));
            let done = apply(&plan(&photos, &Target::Rename { template }).unwrap());
            assert!(done.errors.is_empty(), "{:?}", done.errors);
            assert_eq!(text(d.join("t-0001.xmp")), "b.xmp");
            // And to another folder, on this drive and another.
            for (from, to, other) in [
                (d.clone(), "sorted", false),
                (d.join("sorted"), "far", true),
            ] {
                let to = d.join(to);
                if other {
                    bad_disk::set(Fault::OtherDrive, &to);
                }
                moved_to(&from, &["t-0001.NEF", "t-0002.NEF"], &to);
                assert_eq!(text(to.join("t-0001.xmp")), "b.xmp");
                assert!(to.join("t-0001.xmp").is_symlink());
            }
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_link_still_reaches_the_file() {
        use std::os::unix::fs::symlink;
        let d = folder("links-chain");
        std::fs::create_dir_all(d.join("store")).unwrap();
        touch(&d, &["a.NEF", "a.JPG", "store/x.xmp"]);
        symlink(d.join("store/x.xmp"), d.join("a.xmp")).unwrap();
        symlink("a.xmp", d.join("a.jpg.xmp")).unwrap();
        let to = d.join("sorted");
        moved_to(&d, &["a.NEF"], &to);
        assert_eq!(text(to.join("a.jpg.xmp")), "store/x.xmp");
        assert_eq!(
            std::fs::read_link(to.join("a.jpg.xmp")).unwrap(),
            Path::new("a.xmp")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_beside_its_folder_does_not_go_through_the_old_one() {
        use std::os::unix::fs::symlink;
        let d = folder("links-dotdot");
        for sub in ["raw", "sel"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        touch(&d, &["raw/x.NEF"]);
        symlink("../raw/x.NEF", d.join("sel/x.NEF")).unwrap();
        moved_to(&d, &["sel/x.NEF"], &d.join("pick"));
        std::fs::remove_dir(d.join("sel")).unwrap();
        assert_eq!(text(d.join("pick/x.NEF")), "raw/x.NEF");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn where_no_link_can_be_made_the_contents_go() {
        use std::os::unix::fs::symlink;
        for other in [false, true] {
            let d = folder("links-none");
            std::fs::create_dir_all(d.join("store")).unwrap();
            touch(&d, &["a.NEF", "a.JPG", "store/a.xmp"]);
            symlink("store/a.xmp", d.join("a.xmp")).unwrap();
            // A link to a file that moves too.
            symlink("a.xmp", d.join("a.jpg.xmp")).unwrap();
            let to = d.join("sorted");
            bad_disk::set(Fault::NoLinks, &to);
            if other {
                bad_disk::set(Fault::OtherDrive, &to);
            }
            moved_to(&d, &["a.NEF"], &to);
            for name in ["a.xmp", "a.jpg.xmp"] {
                // On one drive the link to its neighbour still works as it is.
                let as_it_is = name == "a.jpg.xmp" && !other;
                assert_eq!(to.join(name).is_symlink(), as_it_is, "{name}");
                assert_eq!(text(to.join(name)), "store/a.xmp", "{name}");
            }
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_new_link_whose_removal_answer_is_lost_is_kept() {
        let d = folder("links-lost");
        touch(&d, &["a.NEF"]);
        std::os::unix::fs::symlink("/nowhere/a.xmp", d.join("a.xmp")).unwrap();
        let to = d.join("sorted");
        bad_disk::set(Fault::OtherDrive, &to);
        bad_disk::set(Fault::LostAnswer, &d.join("a.xmp"));
        let photos = [d.join("a.NEF")];
        let folder = to.clone();
        let done = apply(&plan(&photos, &Target::Move { folder }).unwrap());
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        assert!(to.join("a.xmp").is_symlink() && !d.join("a.xmp").is_symlink());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_that_cannot_be_proven_keeps_both() {
        let d = folder("unproven-copy");
        touch(&d, &["a.NEF"]);
        let other = d.join("other-drive");
        crate::safety::bad_disk::add_unproven(&other);
        let planned = plan(
            &[d.join("a.NEF")],
            &Target::Move {
                folder: other.clone(),
            },
        )
        .unwrap();
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!((done.photos, done.files), (1, 1));
        assert_eq!(done.kept, [d.join("a.NEF")]);
        assert_eq!(done.moves, [(d.join("a.NEF"), other.join("a.NEF"))]);
        assert_eq!(std::fs::read(d.join("a.NEF")).unwrap(), b"a.NEF");
        assert_eq!(std::fs::read(other.join("a.NEF")).unwrap(), b"a.NEF");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_half_way_failure_after_a_kept_file_leaves_no_copy() {
        let d = folder("unproven-half");
        touch(&d, &["a.NEF", "a.JPG", "a.xmp"]);
        let other = d.join("other-drive");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("a.xmp"), b"theirs").unwrap();
        crate::safety::bad_disk::add_unproven(&other);
        // A copy put back would not be read-only; the original left alone is.
        let mut only_read = std::fs::metadata(d.join("a.NEF")).unwrap().permissions();
        only_read.set_readonly(true);
        std::fs::set_permissions(d.join("a.NEF"), only_read).unwrap();
        let files = ["a.NEF", "a.JPG", "a.xmp"]
            .map(|n| (d.join(n), other.join(n)))
            .to_vec();
        let done = apply(&[Planned {
            photo: d.join("a.NEF"),
            to: other.join("a.NEF"),
            files,
        }]);
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        assert!(
            done.errors[0].ends_with("already exists"),
            "{:?}",
            done.errors
        );
        assert!(done.kept.is_empty() && done.moves.is_empty());
        assert_eq!(names(&d), ["a.JPG", "a.NEF", "a.xmp", "other-drive"]);
        assert_eq!(names(&other), ["a.xmp"]);
        let first = std::fs::metadata(d.join("a.NEF")).unwrap();
        assert!(first.permissions().readonly(), "not the original");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_beside_an_original_that_is_kept() {
        let d = folder("unproven-link");
        std::fs::create_dir_all(d.join("store")).unwrap();
        touch(&d, &["a.NEF", "store/a.xmp"]);
        std::os::unix::fs::symlink("store/a.xmp", d.join("a.xmp")).unwrap();
        let other = d.join("other-drive");
        crate::safety::bad_disk::add_unproven(&other);
        let planned = plan(
            &[d.join("a.NEF")],
            &Target::Move {
                folder: other.clone(),
            },
        )
        .unwrap();
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert!(d.join("a.xmp").is_symlink() && !other.join("a.xmp").is_symlink());
        assert_eq!(std::fs::read(other.join("a.xmp")).unwrap(), b"store/a.xmp");
        assert_eq!(done.kept.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_moved_relative_link_still_reaches_its_file() {
        let d = folder("relative-link");
        std::fs::create_dir_all(d.join("store")).unwrap();
        touch(&d, &["a.NEF", "store/a.xmp"]);
        std::os::unix::fs::symlink("store/a.xmp", d.join("a.xmp")).unwrap();
        let to = d.join("sorted");
        let planned = plan(&[d.join("a.NEF")], &Target::Move { folder: to.clone() }).unwrap();
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert!(to.join("a.xmp").is_symlink() && !d.join("a.xmp").is_symlink());
        assert_eq!(std::fs::read(to.join("a.xmp")).unwrap(), b"store/a.xmp");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn links_reach_their_target_when_both_move() {
        use std::os::unix::fs::symlink;
        let d = folder("links-both");
        std::fs::create_dir_all(d.join("store")).unwrap();
        touch(&d, &["a.NEF", "a.xmp", "b.JPG", "store/c.xmp", "c.NEF"]);
        symlink("a.xmp", d.join("a.jpg.xmp")).unwrap();
        symlink(d.join("a.xmp"), d.join("a.pp3")).unwrap();
        symlink("b.JPG", d.join("b.tif")).unwrap();
        symlink("store/c.xmp", d.join("c.xmp")).unwrap();
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        let photos = [d.join("a.NEF"), d.join("b.tif"), d.join("c.NEF")];
        let to = d.join("sorted");
        let planned = plan(&photos, &Target::Move { folder: to.clone() }).unwrap();
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!(read(to.join("a.jpg.xmp")), "a.xmp");
        assert_eq!(read(to.join("a.pp3")), "a.xmp");
        assert_eq!(read(to.join("b.tif")), "b.JPG");
        assert_eq!(read(to.join("c.xmp")), "store/c.xmp");
        let rename = Target::Rename {
            template: "trip-{seq}".into(),
        };
        let planned = plan(&[to.join("a.NEF")], &rename).unwrap();
        assert!(apply(&planned).errors.is_empty());
        assert_eq!(read(to.join("trip-0001.jpg.xmp")), "a.xmp");
        assert_eq!(read(to.join("trip-0001.pp3")), "a.xmp");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_back_has_the_target_it_had() {
        let d = folder("links-back");
        std::fs::create_dir_all(d.join("to")).unwrap();
        touch(&d, &["a.NEF", "a.xmp", "to/taken.xmp"]);
        std::os::unix::fs::symlink("a.xmp", d.join("a.jpg.xmp")).unwrap();
        std::os::unix::fs::symlink("a.xmp", d.join("a.z.xmp")).unwrap();
        // The last link's place is taken, after the file and a link moved.
        let file = |n: &str, to: &str| (d.join(n), d.join("to").join(to));
        let done = apply(&[Planned {
            photo: d.join("a.NEF"),
            to: d.join("to/a.NEF"),
            files: vec![
                file("a.NEF", "a.NEF"),
                file("a.xmp", "b.xmp"),
                file("a.jpg.xmp", "b.jpg.xmp"),
                file("a.z.xmp", "taken.xmp"),
            ],
        }]);
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        for link in ["a.jpg.xmp", "a.z.xmp"] {
            assert_eq!(
                std::fs::read_link(d.join(link)).unwrap(),
                Path::new("a.xmp")
            );
        }
        assert_eq!(names(&d.join("to")), ["taken.xmp"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_whose_drive_is_away_moves_with_its_photo() {
        use std::os::unix::fs::symlink;
        let d = folder("links-away");
        touch(&d, &["a.NEF"]);
        symlink("/nowhere/a.xmp", d.join("a.xmp")).unwrap();
        symlink("away/a.dop", d.join("a.dop")).unwrap();
        let to = d.join("sorted");
        let planned = plan(&[d.join("a.NEF")], &Target::Move { folder: to.clone() }).unwrap();
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!(done.files, 3);
        let target = |n: &str| std::fs::read_link(to.join(n)).unwrap();
        assert_eq!(target("a.xmp"), Path::new("/nowhere/a.xmp"));
        assert_eq!(target("a.dop"), moving::place(&d).join("away/a.dop"));
        // To another drive, where there is one to try: made anew there.
        let other = Path::new("/dev/shm").join(format!("amb-links-{}", std::process::id()));
        if std::fs::create_dir_all(&other).is_ok() {
            let target = Target::Move {
                folder: other.clone(),
            };
            let done = apply(&plan(&[to.join("a.NEF")], &target).unwrap());
            assert!(done.errors.is_empty(), "{:?}", done.errors);
            assert_eq!(
                std::fs::read_link(other.join("a.xmp")).unwrap(),
                Path::new("/nowhere/a.xmp")
            );
            let _ = std::fs::remove_dir_all(&other);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_helpers_get_a_bounded_list_and_report_every_failure() {
        // 300 files with long Windows paths: in one call, 36,000 characters.
        let files: Vec<PathBuf> = (0..300)
            .map(|i| {
                PathBuf::from(format!(
                    "C:\\Users\\someone\\Pictures\\2026\\{}\\DSC_{i:05}.NEF",
                    "x".repeat(80)
                ))
            })
            .collect();
        let chunks: Vec<&[PathBuf]> = files.chunks(TRASH_CHUNK).collect();
        assert_eq!(chunks.len(), 6);
        for c in chunks {
            let ps = recycle_script(c);
            assert!(ps.len() < 32_000, "{} characters", ps.len());
            assert!(ps.contains("catch") && ps.ends_with("exit $failed"), "{ps}");
            assert!(finder_script(c).len() < 32_000);
        }
        let odd = [PathBuf::from("it's \"here\".jpg")];
        assert!(recycle_script(&odd).contains("@('it''s \"here\".jpg')"));
        // PowerShell ends a text at a curly quote too: undoubled, the rest
        // of the name would run as code.
        let curly = [PathBuf::from(
            "Anna\u{2019}s, $(calc), \u{201a}\u{201b}\u{2018}.jpg",
        )];
        assert!(recycle_script(&curly).contains(
            "@('Anna\u{2019}\u{2019}s, $(calc), \u{201a}\u{201a}\u{201b}\u{201b}\u{2018}\u{2018}.jpg')"
        ));
        assert!(finder_script(&odd).contains(r#"POSIX file "it's \"here\".jpg""#));
    }

    #[test]
    fn files_still_there_after_trashing_are_an_error() {
        let dir = folder("still-there");
        touch(&dir, &["a.NEF", "b.NEF"]);
        let gone = dir.join("gone.NEF");
        assert!(still_there(std::slice::from_ref(&gone)).is_ok());
        let one = still_there(&[gone.clone(), dir.join("a.NEF")]).unwrap_err();
        assert!(one.contains("a.NEF"), "{one}");
        let two = still_there(&[dir.join("a.NEF"), dir.join("b.NEF")]).unwrap_err();
        assert!(two.starts_with("2 files"), "{two}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_that_are_not_a_photos_are_refused_and_the_rest_moves() {
        let d = folder("refuse");
        let dest = d.join("to");
        touch(&d, &["a.jpg", "notes.txt"]);
        let plan = |name: &str| Planned {
            photo: d.join(name),
            to: dest.join(name),
            files: vec![(d.join(name), dest.join(name))],
        };
        let done = apply(&[plan("notes.txt"), plan("a.jpg")]);
        assert_eq!((done.photos, done.errors.len()), (1, 1));
        assert!(d.join("notes.txt").is_file() && dest.join("a.jpg").is_file());
        let (n, refused) = trash_checked(&[d.join("notes.txt")]).unwrap();
        assert_eq!((n, refused.len()), (0, 1));
        assert!(d.join("notes.txt").is_file());
        // A new name that changes the kind of file is refused too.
        touch(&d, &["b.jpg"]);
        let bad = Planned {
            photo: d.join("b.jpg"),
            to: d.join("b.sh"),
            files: vec![(d.join("b.jpg"), d.join("b.sh"))],
        };
        assert_eq!(apply(&[bad]).errors.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_photo_that_cannot_move_whole_is_put_back() {
        let d = folder("rollback");
        touch(&d, &["IMG_1.NEF", "IMG_1.JPG", "IMG_1.xmp"]);
        let to = d.join("sorted");
        std::fs::create_dir_all(&to).unwrap();
        // The last companion's place is taken: the two before it have moved by then.
        std::fs::write(to.join("IMG_1.xmp"), b"theirs").unwrap();
        let files = ["IMG_1.NEF", "IMG_1.JPG", "IMG_1.xmp"]
            .map(|n| (d.join(n), to.join(n)))
            .to_vec();
        let planned = [Planned {
            photo: d.join("IMG_1.NEF"),
            to: to.join("IMG_1.NEF"),
            files,
        }];
        let done = apply(&planned);
        assert_eq!((done.photos, done.files), (0, 0));
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        assert!(
            done.errors[0].contains("already exists"),
            "{:?}",
            done.errors
        );
        assert!(done.moves.is_empty());
        assert_eq!(names(&d), ["IMG_1.JPG", "IMG_1.NEF", "IMG_1.xmp", "sorted"]);
        assert_eq!(names(&to), ["IMG_1.xmp"]);
        assert_eq!(std::fs::read(to.join("IMG_1.xmp")).unwrap(), b"theirs");
        assert_eq!(std::fs::read(d.join("IMG_1.NEF")).unwrap(), b"IMG_1.NEF");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_cannot_be_put_back_is_named_with_both_places() {
        let d = folder("stuck");
        std::fs::create_dir_all(d.join("d")).unwrap();
        touch(&d, &["a.NEF", "b.NEF", "c.NEF", "d/c.NEF"]);
        let to = d.join("d");
        // The second file's new folder takes the first one's old name, and the
        // third one's place is taken: the first can't go back.
        let files = vec![
            (d.join("a.NEF"), to.join("a.NEF")),
            (d.join("b.NEF"), d.join("a.NEF/b.NEF")),
            (d.join("c.NEF"), to.join("c.NEF")),
        ];
        let done = apply(&[Planned {
            photo: d.join("a.NEF"),
            to: to.join("a.NEF"),
            files,
        }]);
        assert_eq!(done.errors.len(), 1, "{:?}", done.errors);
        for place in [to.join("a.NEF"), d.join("a.NEF")] {
            let place = place.display().to_string();
            assert!(done.errors[0].contains(&place), "{:?}", done.errors);
        }
        assert!(to.join("a.NEF").is_file() && d.join("b.NEF").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_photo_moves_with_its_sidecar_jpeg_and_copies() {
        let d = folder("move");
        touch(
            &d,
            &[
                "IMG_1.NEF",
                "IMG_1.JPG",
                "IMG_1.xmp",
                "IMG_1.copy-2.xmp",
                "IMG_10.NEF",
                "b.jpg",
                "b.jpg.xmp",
            ],
        );
        assert_eq!(companions(&d.join("IMG_1.NEF")).len(), 4);
        // A virtual copy stands for its photo.
        assert_eq!(
            companions(&d.join("IMG_1.copy-2.xmp"))[0],
            d.join("IMG_1.NEF")
        );
        let to = d.join("sorted");
        touch(&d, &[]);
        std::fs::create_dir_all(&to).unwrap();
        touch(&to, &["IMG_1.NEF"]);
        let photos = [
            d.join("IMG_1.NEF"),
            d.join("IMG_1.copy-2.xmp"),
            d.join("b.jpg"),
        ];
        let planned = plan(&photos, &Target::Move { folder: to.clone() }).unwrap();
        assert_eq!(planned.len(), 2, "a photo and its copy move once");
        // The name is taken there: -2.
        assert_eq!(planned[0].to, to.join("IMG_1-2.NEF"));
        let done = apply(&planned);
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        assert_eq!(done.files, 6);
        assert_eq!(names(&d), ["IMG_10.NEF", "sorted"]);
        assert_eq!(
            names(&to),
            [
                "IMG_1-2.JPG",
                "IMG_1-2.NEF",
                "IMG_1-2.copy-2.xmp",
                "IMG_1-2.xmp",
                "IMG_1.NEF",
                "b.jpg",
                "b.jpg.xmp"
            ]
        );
        // Undo: the moves backwards.
        let back: Vec<Planned> = vec![Planned {
            photo: PathBuf::new(),
            to: PathBuf::new(),
            files: done
                .moves
                .iter()
                .map(|(a, b)| (b.clone(), a.clone()))
                .collect(),
        }];
        assert!(apply(&back).errors.is_empty());
        assert_eq!(names(&d).len(), 8);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rename_and_dated_folders_use_imports_tokens() {
        let d = folder("rename");
        touch(&d, &["a.jpg", "a.jpg.xmp", "b.jpg"]);
        let photos = [d.join("a.jpg"), d.join("b.jpg")];
        let renamed = plan(
            &photos,
            &Target::Rename {
                template: "trip-{seq}".into(),
            },
        )
        .unwrap();
        let new: Vec<_> = renamed
            .iter()
            .map(|p| p.to.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(new, ["trip-0001.jpg", "trip-0002.jpg"]);
        assert_eq!(renamed[0].files[1].1, d.join("trip-0001.jpg.xmp"));
        // These files have no capture time: their modified date is used.
        let dated = plan(
            &photos,
            &Target::Dated {
                root: d.clone(),
                template: "{yyyy}/{mm}".into(),
            },
        )
        .unwrap();
        assert_eq!(
            dated[0]
                .to
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
            d
        );
        assert!(plan_err("{nope}", &photos));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn plan_err(t: &str, photos: &[PathBuf]) -> bool {
        plan(photos, &Target::Rename { template: t.into() }).is_err()
    }

    #[test]
    fn moved_photos_are_found_by_name_and_size() {
        let d = folder("missing");
        std::fs::create_dir_all(d.join("new/deep")).unwrap();
        touch(&d.join("new/deep"), &["IMG_1.NEF", "IMG_2.NEF"]);
        touch(&d.join("new"), &["IMG_2.NEF"]);
        let missing = [
            (d.join("old/IMG_1.NEF"), 9),
            (d.join("old/IMG_2.NEF"), 9),
            (d.join("old/IMG_3.NEF"), 9),
        ];
        let found = find_moved(&missing, &d);
        // IMG_2 is there twice: left alone.
        assert_eq!(
            found,
            [(d.join("old/IMG_1.NEF"), d.join("new/deep/IMG_1.NEF"))]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deleting_moves_to_the_trash_with_its_files() {
        let d = folder("trash");
        let data = d.join("data");
        let into = |photo: &Path| {
            for f in companions(photo) {
                linux_trash(&f, &data.join("Trash")).unwrap();
            }
        };
        touch(&d, &["IMG_1.NEF", "IMG_1.xmp", "IMG_2.NEF"]);
        into(&d.join("IMG_1.NEF"));
        assert_eq!(names(&d), ["IMG_2.NEF", "data"]);
        assert_eq!(names(&data.join("Trash/files")), ["IMG_1.NEF", "IMG_1.xmp"]);
        let info = std::fs::read_to_string(data.join("Trash/info/IMG_1.NEF.trashinfo")).unwrap();
        assert!(
            info.contains("Path=/") && info.contains("IMG_1.NEF") && info.contains("DeletionDate="),
            "{info}"
        );
        // The same name again gets a number.
        touch(&d, &["IMG_1.NEF"]);
        into(&d.join("IMG_1.NEF"));
        assert!(data.join("Trash/files/IMG_1.2.NEF").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn trash_goes_on_past_a_failed_file_and_takes_a_link_as_the_link() {
        let d = folder("trash-more");
        let trash = d.join("Trash");
        touch(&d, &["a.NEF", "c.NEF", "target.NEF"]);
        std::os::unix::fs::symlink(d.join("target.NEF"), d.join("link.NEF")).unwrap();
        let err = linux_trash_all(
            &[
                d.join("a.NEF"),
                d.join("nope.NEF"),
                d.join("link.NEF"),
                d.join("c.NEF"),
            ],
            &trash,
        )
        .unwrap_err();
        assert!(err.contains("nope.NEF") && !err.contains("a.NEF"), "{err}");
        assert_eq!(names(&trash.join("files")), ["a.NEF", "c.NEF", "link.NEF"]);
        // The link went, its target is where it was.
        assert_eq!(names(&d), ["Trash", "target.NEF"]);
        assert!(trash.join("files/link.NEF").is_symlink());
        let _ = std::fs::remove_dir_all(&d);
    }
}
