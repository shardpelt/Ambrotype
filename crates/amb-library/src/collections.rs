// SPDX-License-Identifier: GPL-3.0-or-later
//! Collections: named lists of photos from any folders, like Lightroom's
//! collections. With no catalogue, each is a small JSON file in a folder
//! (the editor uses its config folder):
//!
//! ```json
//! { "format": "ambrotype-collection/1", "name": "Portfolio", "photos": ["/photos/a.nef"] }
//! ```
//!
//! A collection may sit in a set (`"set": "Travel"`), as Lightroom's
//! collection sets group them; sets are just that name.
//!
//! Photos are kept by full path, in the order they were added. A photo
//! that has been moved or deleted stays listed until it is removed, and
//! [`Collection::missing`] reports it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "ambrotype-collection/1";

/// The folder the editor keeps its collections in (its config folder), for
/// tools that work without it: `~/.config/org.ambrotype.editor/collections`
/// on Linux, under `~/Library/Application Support` on macOS and `%APPDATA%`
/// on Windows.
pub fn editor_dir() -> Option<PathBuf> {
    Some(crate::editor_config_dir()?.join("collections"))
}

/// A collection as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub format: String,
    pub name: String,
    /// The collection set it is in, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    pub photos: Vec<PathBuf>,
}

/// A collection in a listing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub name: String,
    pub set: Option<String>,
    pub count: usize,
}

impl From<Collection> for Summary {
    fn from(c: Collection) -> Summary {
        Summary {
            count: c.photos.len(),
            name: c.name,
            set: c.set,
        }
    }
}

impl Collection {
    pub fn new(name: &str) -> Collection {
        Collection {
            format: FORMAT.into(),
            name: name.trim().to_string(),
            set: None,
            photos: Vec::new(),
        }
    }

    /// The photos that are no longer where they were added from.
    pub fn missing(&self) -> Vec<&Path> {
        self.photos
            .iter()
            .filter(|p| !p.is_file())
            .map(PathBuf::as_path)
            .collect()
    }
}

/// The file name for a collection name: letters, digits, `-` and `_`.
fn file_for(dir: &Path, name: &str) -> PathBuf {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    dir.join(format!(
        "{}.json",
        if slug.is_empty() { "collection" } else { &slug }
    ))
}

fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a collection needs a name".into());
    }
    if name.chars().count() > 100 {
        return Err("collection names are at most 100 characters".into());
    }
    Ok(name)
}

/// Every collection in `dir`, by name.
pub fn all(dir: &Path) -> Vec<Collection> {
    let mut out: Vec<Collection> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter_map(|t| serde_json::from_str::<Collection>(&t).ok())
        .filter(|c| c.format == FORMAT)
        .collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    out
}

/// The collections in `dir` and how many photos each has.
pub fn list(dir: &Path) -> Vec<Summary> {
    all(dir).into_iter().map(Summary::from).collect()
}

/// The collection called `name` (any case), if there is one. A collection
/// file that can't be read or parsed is an error: skipping it would let
/// `add` make a second file beside the broken one.
pub fn find(dir: &Path, name: &str) -> Result<Option<(PathBuf, Collection)>, String> {
    let want = name.trim().to_lowercase();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        let Some(c) = parse(&p)? else { continue };
        if c.name.to_lowercase() == want {
            return Ok(Some((p, c)));
        }
    }
    Ok(None)
}

/// The collection in `path`; `None` for a file that isn't one. One that
/// can't be read or parsed is an error.
fn parse(path: &Path) -> Result<Option<Collection>, String> {
    if !path.extension().is_some_and(|e| e == "json") {
        return Ok(None);
    }
    let bad = |e: String| {
        format!(
            "The collection file {} can't be read: {e}. Fix or remove it, then try again.",
            path.display()
        )
    };
    let Some(text) = amb_presets::files::read_existing(path).map_err(|e| bad(e.to_string()))?
    else {
        return Ok(None);
    };
    // A JSON file of another format is not ours to judge.
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    if v.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Ok(None);
    }
    serde_json::from_value(v)
        .map(Some)
        .map_err(|e| bad(e.to_string()))
}

fn write(path: &Path, c: &Collection) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let text = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    amb_presets::files::write_atomic(path, text.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// A free file for a new collection (another name may share the slug).
fn new_file(dir: &Path, name: &str) -> PathBuf {
    let base = file_for(dir, name);
    let stem = base
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    (1..)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                dir.join(format!("{stem}-{n}.json"))
            }
        })
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// Add `photos` to the collection `name`, making it if needed. Photos
/// already in it stay where they are. Returns the collection.
pub fn add(dir: &Path, name: &str, photos: &[PathBuf]) -> Result<Collection, String> {
    let name = check_name(name)?;
    let (path, mut c) =
        find(dir, name)?.unwrap_or_else(|| (new_file(dir, name), Collection::new(name)));
    // A set, so adding n photos to n is linear, not n squared.
    let mut have: std::collections::HashSet<PathBuf> = c.photos.iter().cloned().collect();
    for p in photos {
        if have.insert(p.clone()) {
            c.photos.push(p.clone());
        }
    }
    write(&path, &c)?;
    Ok(c)
}

/// Take `photos` out of the collection `name`.
pub fn remove(dir: &Path, name: &str, photos: &[PathBuf]) -> Result<Collection, String> {
    let (path, mut c) = find(dir, name)?.ok_or_else(|| format!("no collection {name:?}"))?;
    let gone: std::collections::HashSet<&PathBuf> = photos.iter().collect();
    c.photos.retain(|p| !gone.contains(p));
    write(&path, &c)?;
    Ok(c)
}

/// Rename a collection (its file keeps its name).
pub fn rename(dir: &Path, from: &str, to: &str) -> Result<Collection, String> {
    let to = check_name(to)?;
    if from.trim().to_lowercase() != to.to_lowercase() && find(dir, to)?.is_some() {
        return Err(format!("there is already a collection {to:?}"));
    }
    let (path, mut c) = find(dir, from)?.ok_or_else(|| format!("no collection {from:?}"))?;
    c.name = to.to_string();
    write(&path, &c)?;
    Ok(c)
}

/// Put a collection in the set `set` (empty: in no set).
pub fn move_to_set(dir: &Path, name: &str, set: &str) -> Result<Collection, String> {
    let (path, mut c) = find(dir, name)?.ok_or_else(|| format!("no collection {name:?}"))?;
    let set = set.trim();
    c.set = (!set.is_empty()).then(|| set.to_string());
    write(&path, &c)?;
    Ok(c)
}

/// Photos moved or renamed: `moves` (old path, new path) are followed in
/// every collection. A collection that can't be written goes in `errors`.
pub fn relink(dir: &Path, moves: &[(PathBuf, PathBuf)]) -> Relinked {
    let map: std::collections::HashMap<&PathBuf, &PathBuf> =
        moves.iter().map(|(a, b)| (a, b)).collect();
    let mut out = Relinked::default();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let mut c = match parse(&path) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(e) => {
                out.errors.push(e);
                continue;
            }
        };
        let mut touched = false;
        for p in &mut c.photos {
            if let Some(to) = map.get(p) {
                *p = (*to).clone();
                touched = true;
            }
        }
        if touched {
            match write(&path, &c) {
                Ok(_) => out.changed += 1,
                Err(e) => out.errors.push(format!("{}: {e}", path.display())),
            }
        }
    }
    out
}

/// What [`relink`] did.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Relinked {
    /// Collections that now point at the moved photos.
    pub changed: usize,
    pub errors: Vec<String>,
}

/// Delete a collection (not its photos).
pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    let (path, _) = find(dir, name)?.ok_or_else(|| format!("no collection {name:?}"))?;
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photos(range: std::ops::Range<usize>) -> Vec<PathBuf> {
        range
            .map(|i| PathBuf::from(format!("/p/{i}.nef")))
            .collect()
    }

    #[test]
    fn add_and_remove_keep_order_and_drop_duplicates() {
        let dir = temp("order");
        add(&dir, "Big", &photos(0..1000)).unwrap();
        // Half old, half new, one repeated inside the new ones.
        let mut more = photos(500..1500);
        more.push(PathBuf::from("/p/1400.nef"));
        let c = add(&dir, "Big", &more).unwrap();
        assert_eq!(c.photos, photos(0..1500));
        let c = remove(
            &dir,
            "Big",
            &photos(0..1500).into_iter().step_by(2).collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            c.photos,
            photos(0..1500)
                .into_iter()
                .skip(1)
                .step_by(2)
                .collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `cargo test -p amb-library -- --ignored --nocapture add_100k`
    #[test]
    #[ignore = "timing"]
    fn add_100k_to_100k() {
        let dir = temp("100k");
        add(&dir, "Big", &photos(0..100_000)).unwrap();
        let t = std::time::Instant::now();
        let c = add(&dir, "Big", &photos(50_000..150_000)).unwrap();
        let added = t.elapsed();
        let t = std::time::Instant::now();
        let c = remove(&dir, "Big", &photos(0..100_000)).unwrap_or(c);
        eprintln!(
            "add 100k to 100k: {added:?}; remove 100k: {:?}",
            t.elapsed()
        );
        assert_eq!(c.photos.len(), 50_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sets_group_collections() {
        let dir = temp("sets");
        add(&dir, "Rome", &[PathBuf::from("/p/a.nef")]).unwrap();
        add(&dir, "Notes", &[]).unwrap();
        let c = move_to_set(&dir, "rome", " Travel ").unwrap();
        assert_eq!(c.set.as_deref(), Some("Travel"));
        let l = list(&dir);
        assert_eq!(l[0].set, None);
        assert_eq!(
            (l[1].name.as_str(), l[1].set.as_deref()),
            ("Rome", Some("Travel"))
        );
        // Renaming and adding keep the set; an empty set takes it out.
        add(&dir, "Rome", &[PathBuf::from("/p/b.nef")]).unwrap();
        assert_eq!(
            rename(&dir, "Rome", "Roma").unwrap().set.as_deref(),
            Some("Travel")
        );
        assert_eq!(move_to_set(&dir, "Roma", "").unwrap().set, None);
        // Files without a set still read.
        let text = std::fs::read_to_string(find(&dir, "Notes").unwrap().unwrap().0).unwrap();
        assert!(!text.contains("\"set\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relink_follows_moves_and_reports() {
        let dir = temp("relink");
        let moves = [(PathBuf::from("/p/a.nef"), PathBuf::from("/q/a.nef"))];
        add(&dir, "Rome", &[PathBuf::from("/p/a.nef")]).unwrap();
        let r = relink(&dir, &moves);
        assert_eq!((r.changed, r.errors.len()), (1, 0));
        assert_eq!(
            find(&dir, "Rome").unwrap().unwrap().1.photos,
            [PathBuf::from("/q/a.nef")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relink_reports_a_collection_it_cannot_read_and_goes_on() {
        let dir = temp("relink-bad");
        let moves = [(PathBuf::from("/p/a.nef"), PathBuf::from("/q/a.nef"))];
        add(&dir, "Rome", &[PathBuf::from("/p/a.nef")]).unwrap();
        std::fs::write(dir.join("paris.json"), "{\"photos\": [").unwrap();
        std::fs::write(dir.join("other.json"), "{}").unwrap();
        let r = relink(&dir, &moves);
        assert_eq!((r.changed, r.errors.len()), (1, 1), "{:?}", r.errors);
        assert!(r.errors[0].contains("paris.json"), "{:?}", r.errors);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn relink_reports_a_collection_it_cannot_write() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("relink-fail");
        add(&dir, "Rome", &[PathBuf::from("/p/a.nef")]).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root writes anywhere; the case can't be made there.
        if std::fs::write(dir.join("probe"), "").is_ok() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let moves = [(PathBuf::from("/p/a.nef"), PathBuf::from("/q/a.nef"))];
        let r = relink(&dir, &moves);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!((r.changed, r.errors.len()), (0, 1));
        assert!(r.errors[0].contains("rome.json"), "{:?}", r.errors);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amb-coll-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn add_remove_rename_delete() {
        let dir = temp("crud");
        let (a, b) = (
            PathBuf::from("/photos/a.nef"),
            PathBuf::from("/other/b.nef"),
        );
        assert!(list(&dir).is_empty());
        add(&dir, "Best of 2026", std::slice::from_ref(&a)).unwrap();
        let c = add(&dir, "best of 2026", &[b.clone(), a.clone()]).unwrap();
        assert_eq!(c.photos, [a.clone(), b.clone()]);
        assert_eq!(c.name, "Best of 2026");
        assert!(dir.join("best-of-2026.json").is_file());
        // A name with the same slug gets its own file.
        add(&dir, "Best of: 2026", std::slice::from_ref(&b)).unwrap();
        assert_eq!(
            list(&dir),
            [
                Summary {
                    name: "Best of 2026".into(),
                    set: None,
                    count: 2
                },
                Summary {
                    name: "Best of: 2026".into(),
                    set: None,
                    count: 1
                },
            ]
        );
        assert_eq!(c.missing().len(), 2);
        let c = remove(&dir, "Best of 2026", std::slice::from_ref(&a)).unwrap();
        assert_eq!(c.photos, std::slice::from_ref(&b));
        assert!(
            rename(&dir, "Best of 2026", "best of: 2026")
                .unwrap_err()
                .contains("already")
        );
        rename(&dir, "Best of 2026", "Portfolio").unwrap();
        assert_eq!(find(&dir, "portfolio").unwrap().unwrap().1.photos, [b]);
        delete(&dir, "Portfolio").unwrap();
        assert!(find(&dir, "Portfolio").unwrap().is_none());
        assert!(add(&dir, "  ", &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_collection_file_stops_add_from_making_a_second() {
        let dir = temp("broken");
        add(&dir, "Portfolio", &[PathBuf::from("/p/a.nef")]).unwrap();
        let file = dir.join("portfolio.json");
        std::fs::write(&file, b"{ not json").unwrap();
        assert!(find(&dir, "Portfolio").is_err());
        assert!(add(&dir, "Portfolio", &[PathBuf::from("/p/b.nef")]).is_err());
        assert!(!dir.join("portfolio-2.json").exists());
        assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
        // Bytes that are no text fail the read itself, not the parse.
        std::fs::write(&file, [0xff]).unwrap();
        assert!(add(&dir, "Portfolio", &[PathBuf::from("/p/b.nef")]).is_err());
        assert!(!dir.join("portfolio-2.json").exists());
        assert_eq!(std::fs::read(&file).unwrap(), [0xff]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
