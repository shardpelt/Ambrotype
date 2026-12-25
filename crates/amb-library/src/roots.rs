// SPDX-License-Identifier: GPL-3.0-or-later
//! The library folders: folders, or whole drives, whose photos the
//! catalogue keeps indexed (`Catalog::index`), so they can be browsed and
//! searched together, also while a drive is unplugged. The list is the
//! user's, so it lives in `library-folders.json` beside the collections, not
//! in the catalogue (which is only a cache):
//!
//! ```json
//! { "format": "ambrotype-library-folders/1", "folders": ["/Volumes/Photos"] }
//! ```

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "ambrotype-library-folders/1";

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    format: String,
    folders: Vec<PathBuf>,
}

/// Where the editor keeps the list: its config folder.
pub fn default_path() -> Option<PathBuf> {
    Some(
        crate::collections::editor_dir()?
            .parent()?
            .join("library-folders.json"),
    )
}

/// The library folders in `file`; none when it doesn't exist yet. A file
/// that can't be read or parsed is an error, so `add` never writes over it.
pub fn load(file: &Path) -> Result<Vec<PathBuf>, String> {
    let bad = |e: String| {
        format!(
            "The library folders list ({}) can't be read: {e}. Fix or remove the file, then try again.",
            file.display()
        )
    };
    match amb_presets::files::read_existing(file).map_err(|e| bad(e.to_string()))? {
        None => Ok(Vec::new()),
        Some(t) => serde_json::from_str::<File>(&t)
            .map(|f| f.folders)
            .map_err(|e| bad(e.to_string())),
    }
}

fn save(file: &Path, folders: &[PathBuf]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&File {
        format: FORMAT.into(),
        folders: folders.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    amb_presets::files::write_atomic(file, text.as_bytes())
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Add `folder` (it must exist now). A folder inside one already listed
/// adds nothing; listed folders inside it are replaced by it.
pub fn add(file: &Path, folder: &Path) -> Result<Vec<PathBuf>, String> {
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut folders = load(file)?;
    if folders.iter().any(|f| folder.starts_with(f)) {
        return Ok(folders);
    }
    folders.retain(|f| !f.starts_with(&folder));
    folders.push(folder);
    folders.sort();
    save(file, &folders)?;
    Ok(folders)
}

/// The paths `folder` may be kept under: as given, and as [`add`] keeps it
/// (links followed; on Windows with `\\?\` in front, which is also worked out
/// for a drive that isn't plugged in).
pub fn kept_as(folder: &Path) -> Vec<PathBuf> {
    let mut all = vec![folder.to_path_buf()];
    let full = std::fs::canonicalize(folder).unwrap_or_else(|_| {
        let text = folder.to_string_lossy();
        if cfg!(windows) && text.as_bytes().get(1) == Some(&b':') {
            PathBuf::from(format!(r"\\?\{text}"))
        } else {
            folder.to_path_buf()
        }
    });
    if full != folder {
        all.push(full);
    }
    all
}

/// Stop indexing `folder`; its photos stay in the catalogue until forgotten.
pub fn remove(file: &Path, folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut folders = load(file)?;
    let named = kept_as(folder);
    folders.retain(|f| !named.contains(f));
    save(file, &folders)?;
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_inside_others_are_not_listed_twice() {
        let dir = std::env::temp_dir().join(format!("amb-roots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, sub, b) = (dir.join("a"), dir.join("a/2026"), dir.join("b"));
        for d in [&a, &sub, &b] {
            std::fs::create_dir_all(d).unwrap();
        }
        let (a, sub, b) = (
            a.canonicalize().unwrap(),
            sub.canonicalize().unwrap(),
            b.canonicalize().unwrap(),
        );
        let file = dir.join("library-folders.json");
        assert!(load(&file).unwrap().is_empty());
        assert_eq!(add(&file, &sub).unwrap(), vec![sub.clone()]);
        // The parent replaces the folder inside it; adding that again changes nothing.
        assert_eq!(add(&file, &a).unwrap(), vec![a.clone()]);
        assert_eq!(add(&file, &sub).unwrap(), vec![a.clone()]);
        assert_eq!(add(&file, &b).unwrap(), [a.clone(), b.clone()]);
        assert!(add(&file, &dir.join("nowhere")).is_err());
        assert_eq!(remove(&file, &a).unwrap(), vec![b.clone()]);
        assert_eq!(load(&file).unwrap(), [b]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `add` keeps the full path; the folder named as it was added goes too.
    #[cfg(unix)]
    #[test]
    fn a_folder_added_through_a_link_is_removed_through_it() {
        let dir = std::env::temp_dir().join(format!("amb-roots-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(dir.join("real"), &link).unwrap();
        let file = dir.join("library-folders.json");
        assert_eq!(add(&file, &link).unwrap().len(), 1);
        assert!(remove(&file, &link).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_list_is_an_error_and_stays_as_it_is() {
        let dir = std::env::temp_dir().join(format!("amb-roots-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let file = dir.join("library-folders.json");
        std::fs::write(&file, b"{ not json").unwrap();
        assert!(load(&file).is_err());
        assert!(add(&file, &dir.join("a")).is_err());
        assert!(remove(&file, &dir.join("a")).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
        // Bytes that are no text fail the read itself, not the parse.
        std::fs::write(&file, [0xff]).unwrap();
        assert!(load(&file).is_err());
        assert!(add(&file, &dir.join("a")).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), [0xff]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
