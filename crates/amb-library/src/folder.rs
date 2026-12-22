// SPDX-License-Identifier: GPL-3.0-or-later
//! The photos in a folder: raws and rendered images (JPEG, PNG, TIFF,
//! WebP), in name order, with their virtual copies, as the library, the
//! filmstrip and the catalogue list them.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub use amb_engine::raw::RAW_EXTENSIONS;

pub(crate) fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Every extension the editor opens: raws, then rendered images.
pub fn photo_extensions() -> Vec<&'static str> {
    RAW_EXTENSIONS
        .iter()
        .chain(amb_engine::raster::EXTENSIONS)
        .copied()
        .collect()
}

/// A folder inside the one shown, for the library's folder strip.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Subfolder {
    pub path: std::path::PathBuf,
    pub name: String,
    /// Photos directly in it.
    pub photos: usize,
    /// It has folders of its own.
    pub folders: bool,
}

/// The folders directly inside `dir`, by name (hidden ones left out).
pub fn subfolders(dir: &Path) -> Vec<Subfolder> {
    let dirs = |d: &Path| -> Vec<std::path::PathBuf> {
        std::fs::read_dir(d)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .filter(|p| {
                        !p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out: Vec<Subfolder> = dirs(dir)
        .into_iter()
        .map(|path| {
            let photos = std::fs::read_dir(&path)
                .map(|rd| rd.flatten().filter(|e| is_photo(&e.path())).count())
                .unwrap_or(0);
            Subfolder {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                folders: !dirs(&path).is_empty(),
                photos,
                path,
            }
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

pub fn is_photo(path: &Path) -> bool {
    is_raw(path) || amb_engine::raster::is_raster(path)
}

/// A JPEG shot together with a raw of the same name: like Lightroom, the
/// pair is one photo, the raw.
fn is_raw_companion(path: &Path, raw_stems: &std::collections::HashSet<String>) -> bool {
    let jpeg = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg"));
    jpeg && path
        .file_stem()
        .is_some_and(|s| raw_stems.contains(&s.to_string_lossy().to_lowercase()))
}

/// The JPEGs shot with these raws (the same name next to them, `.jpg` or
/// `.jpeg` in any case), which the photo lists leave out; in the raws' order.
pub fn raw_twins(raws: &[PathBuf]) -> Vec<PathBuf> {
    let mut by_dir: std::collections::HashMap<PathBuf, Vec<PathBuf>> = Default::default();
    let mut out = Vec::new();
    for raw in raws.iter().filter(|p| is_raw(p)) {
        let Some(dir) = raw.parent() else { continue };
        let jpegs = by_dir.entry(dir.to_path_buf()).or_insert_with(|| {
            std::fs::read_dir(dir)
                .map(|e| {
                    e.flatten()
                        .map(|e| e.path())
                        .filter(|p| !hidden(p))
                        .filter(|p| {
                            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                                matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg")
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        let stem = raw.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        if let Some(j) = jpegs
            .iter()
            .find(|j| j.file_stem().map(|s| s.to_string_lossy().to_lowercase()) == stem)
        {
            out.push(j.clone());
        }
    }
    out
}

/// Compare names the way people expect: "IMG_2" before "IMG_10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The photos in `dir`, in name order, each virtual copy right after its
/// photo; a JPEG with a raw of the same name is left out (the raw stands
/// for both). Hidden files are skipped.
pub fn photo_paths(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_photo(p))
        .filter(|p| !hidden(p))
        .collect();
    let raw_stems: std::collections::HashSet<String> = found
        .iter()
        .filter(|p| is_raw(p))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .collect();
    let mut paths: Vec<PathBuf> = found
        .into_iter()
        .filter(|p| !is_raw_companion(p, &raw_stems))
        .collect();
    paths.sort_by(|a, b| natural(&file_name(a), &file_name(b)));
    // Virtual copies right after their photo, in number order.
    let mut copies = copies_in(dir, &paths);
    copies.sort_by_key(|(_, _, n)| *n);
    let mut ordered = Vec::with_capacity(paths.len() + copies.len());
    let mut by_photo: std::collections::HashMap<PathBuf, Vec<PathBuf>> =
        std::collections::HashMap::new();
    for (c, photo, _) in copies {
        by_photo.entry(photo).or_default().push(c);
    }
    for p in paths {
        let mine = by_photo.remove(&p);
        ordered.push(p);
        ordered.extend(mine.into_iter().flatten());
    }
    Ok(ordered)
}

/// A photo with its folder relative to the walk's root.
pub type TreePhotos = Vec<(PathBuf, String)>;

/// The photos in `dir` and all its subfolders (hidden ones left out): the
/// folder's own first, then each subfolder's in name order. Each comes with
/// its folder relative to `dir` ("" for `dir`'s own, "2026-07/b" deeper).
/// A subfolder that can't be read is skipped; `tree_paths_checked` names it.
pub fn tree_paths(dir: &Path) -> Result<TreePhotos, String> {
    tree_paths_checked(dir).map(|(photos, _)| photos)
}

/// `tree_paths`, and the subfolders that could not be read (their photos
/// are not in the list, and are not known to be gone). Folder links are
/// followed, each real folder once, so a link up the tree or to a sibling
/// doesn't list its photos again.
pub fn tree_paths_checked(dir: &Path) -> Result<(TreePhotos, Vec<PathBuf>), String> {
    let mut seen = std::collections::HashSet::new();
    let mut unreadable = Vec::new();
    let mut out = Vec::new();
    walk(dir, "", &mut seen, &mut out, &mut unreadable)?;
    Ok((out, unreadable))
}

/// One folder of `tree_paths_checked`; an error only when `dir` can't be listed.
fn walk(
    dir: &Path,
    rel: &str,
    seen: &mut std::collections::HashSet<PathBuf>,
    out: &mut TreePhotos,
    unreadable: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let mut photos = photo_paths(dir)?;
    let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !hidden(p))
        .collect();
    seen.insert(std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()));
    out.extend(photos.drain(..).map(|p| (p, rel.to_string())));
    subdirs.sort_by(|a, b| natural(&file_name(a), &file_name(b)));
    for sub in subdirs {
        let real = std::fs::canonicalize(&sub).unwrap_or_else(|_| sub.clone());
        if seen.contains(&real) {
            continue;
        }
        let name = file_name(&sub);
        let inner = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        // Named, not an error: the rest of the tree is still listed.
        if walk(&sub, &inner, seen, out, unreadable).is_err() {
            unreadable.push(sub);
        }
    }
    Ok(())
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn hidden(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

/// The virtual copies in `dir` of the photos `photos` (sidecars named
/// `<photo>.copy-N.xmp`), each with the photo it belongs to.
fn copies_in(dir: &Path, photos: &[PathBuf]) -> Vec<(PathBuf, PathBuf, u32)> {
    let photos: std::collections::HashSet<&PathBuf> = photos.iter().collect();
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let (photo, n) = amb_engine::virtual_copy_of(&p)?;
            photos.contains(&photo).then_some((p, photo, n))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_s_jpeg_twin_is_found() {
        let dir = std::env::temp_dir().join(format!("amb-twins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["A.NEF", "A.JPG", "B.nef", "C.jpg", "._A.JPG"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let twins = raw_twins(&[dir.join("A.NEF"), dir.join("B.nef"), dir.join("C.jpg")]);
        assert_eq!(twins, [dir.join("A.JPG")]);
        // The lists show the raw alone.
        assert!(!photo_paths(&dir).unwrap().contains(&dir.join("A.JPG")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subfolders_with_their_photo_counts() {
        let dir = std::env::temp_dir().join(format!("amb-subfolders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["Trip", "beach/day 1", ".hidden"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["Trip/a.NEF", "Trip/b.jpg", "Trip/notes.txt", "a.NEF"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let subs = subfolders(&dir);
        let seen: Vec<_> = subs
            .iter()
            .map(|s| (s.name.as_str(), s.photos, s.folders))
            .collect();
        assert_eq!(seen, [("beach", 0, true), ("Trip", 2, false)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_order() {
        let mut names = vec![
            "IMG_10.NEF",
            "img_2.nef",
            "IMG_1.NEF",
            "DSC_0100.NEF",
            "DSC_099.NEF",
        ];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(
            names,
            [
                "DSC_099.NEF",
                "DSC_0100.NEF",
                "IMG_1.NEF",
                "img_2.nef",
                "IMG_10.NEF"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn folder_links_are_followed_once_and_an_unreadable_folder_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("amb-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = dir.join("lib");
        std::fs::create_dir_all(lib.join("a")).unwrap();
        std::fs::create_dir_all(lib.join("locked")).unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        for f in [
            "lib/1.NEF",
            "lib/a/2.NEF",
            "elsewhere/3.NEF",
            "lib/locked/4.NEF",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        // A link up the tree, one to a sibling folder, and one that doubles a folder.
        std::os::unix::fs::symlink(&lib, lib.join("a/up")).unwrap();
        std::os::unix::fs::symlink(&lib, lib.join("loop")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), lib.join("more")).unwrap();
        std::os::unix::fs::symlink(lib.join("a"), lib.join("again")).unwrap();
        let locked = lib.join("locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::read_dir(&locked).is_ok();
        let walked = tree_paths_checked(&lib);
        let plain = tree_paths(&lib);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (found, skipped) = walked.unwrap();
        let mut names: Vec<String> = found.iter().map(|(p, _)| file_name(p)).collect();
        names.sort();
        // Each real folder once; the linked sibling is a folder of the library.
        let want: &[&str] = if readable {
            &["1.NEF", "2.NEF", "3.NEF", "4.NEF"]
        } else {
            &["1.NEF", "2.NEF", "3.NEF"]
        };
        assert_eq!(names, want, "{found:?}");
        assert_eq!(skipped.is_empty(), readable);
        // The plain list is the same photos.
        assert_eq!(plain.unwrap().len(), want.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn folder_with_copies(tag: &str, raws: usize) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("amb-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut photos = Vec::new();
        for i in 0..raws {
            let raw = dir.join(format!("IMG_{i}.NEF"));
            std::fs::write(&raw, b"x").unwrap();
            for n in [2, 3] {
                std::fs::write(dir.join(format!("IMG_{i}.copy-{n}.xmp")), b"x").unwrap();
            }
            photos.push(raw);
        }
        (dir, photos)
    }

    #[test]
    fn copies_of_a_folder_match_one_by_one() {
        let (dir, photos) = folder_with_copies("copies-in", 3);
        let mut got = copies_in(&dir, &photos);
        got.sort();
        let want: Vec<_> = (0..3)
            .flat_map(|i| [(i, 2), (i, 3)])
            .map(|(i, n)| {
                let copy = dir.join(format!("IMG_{i}.copy-{n}.xmp"));
                (copy, dir.join(format!("IMG_{i}.NEF")), n)
            })
            .collect();
        assert_eq!(got, want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// E2-8 (review 6): `photo_paths` puts each photo's copies after it by
    /// going through every copy for every photo, so a folder with copies
    /// still lists in time that grows with its square (debug build: 2000
    /// raws with two copies each 1.0 s, 6000 raws 8.8 s).
    #[test]
    fn a_folder_with_copies_lists_in_linear_time() {
        let time = |n: usize| {
            let (dir, _) = folder_with_copies(&format!("copies-scale-{n}"), n);
            let t = std::time::Instant::now();
            let got = photo_paths(&dir).unwrap();
            let took = t.elapsed().as_secs_f64();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(got.len(), 3 * n);
            took
        };
        // The best of three each: a busy machine only ever adds time.
        let best = |n| (0..3).map(|_| time(n)).fold(f64::MAX, f64::min);
        let (small, big) = (best(300), best(6000));
        // Twenty times the photos: about 20 times the time if linear, 400 if
        // not. The limit leaves a busy machine room on both sides.
        assert!(
            big < 100.0 * small,
            "300 raws {small:.3} s, 6000 raws {big:.3} s"
        );
    }

    #[test]
    #[ignore = "timing"]
    fn time_copies_in() {
        let (dir, photos) = folder_with_copies("copies-time", 2000);
        let t = std::time::Instant::now();
        assert_eq!(copies_in(&dir, &photos).len(), 4000);
        eprintln!("copies_in {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
