// SPDX-License-Identifier: GPL-3.0-or-later
//! The `.lcp` files of an Adobe install: found in their folders, parsed when
//! a shot needs one, and the best match for it remembered.

use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A profile found for a shot.
#[derive(Debug, Clone)]
pub struct LcpMatch {
    pub file: Arc<LcpFile>,
    pub score: f64,
}

/// The `.lcp` files in a set of directories, parsed lazily (an Adobe install
/// has thousands).
#[derive(Debug, Default)]
pub struct LcpLibrary {
    pub files: Vec<PathBuf>,
    cache: Mutex<HashMap<PathBuf, Arc<LcpFile>>>,
    /// `find`'s answers, so each photo of a shoot doesn't scan the folder.
    found: Mutex<HashMap<FindKey, Answer>>,
    /// The folders `files` came from, looked at again when a lens had no
    /// profile and a folder has changed since.
    dirs: Vec<PathBuf>,
    /// Files that appeared in `dirs` after the scan.
    added: Mutex<Vec<PathBuf>>,
}

/// A remembered `find` answer. A miss is kept only while the folders'
/// newest modified time is `stamp`: a profile added while running is then
/// found without a restart.
#[derive(Debug, Clone)]
struct Answer {
    hit: Option<LcpMatch>,
    stamp: Option<std::time::SystemTime>,
}

/// The newest modified time of the folders under `dirs` (a file added or
/// removed changes its folder's). Files are not looked at.
fn dirs_stamp(dirs: &[PathBuf]) -> Option<std::time::SystemTime> {
    fn walk(dir: &Path, depth: usize, newest: &mut Option<std::time::SystemTime>) {
        if depth > 16 {
            return;
        }
        if let Ok(t) = std::fs::metadata(dir).and_then(|m| m.modified()) {
            *newest = (*newest).max(Some(t));
        }
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        for e in entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            walk(&e.path(), depth + 1, newest);
        }
    }
    let mut newest = None;
    dirs.iter().for_each(|d| walk(d, 0, &mut newest));
    newest
}

/// What `LcpFile::score` reads of a shot: the answer of `find` for equal
/// keys is equal.
type FindKey = (Option<String>, Option<String>, String, String, Option<u64>);

/// Most remembered `find` answers; the map is cleared when it is full.
const MAX_FOUND_CACHE: usize = 1024;

impl LcpLibrary {
    /// `AMB_LCP_DIRS` (OS path-list syntax), then Adobe's profile folders.
    pub fn default_dirs() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = std::env::var_os("AMB_LCP_DIRS")
            .map(|v| {
                std::env::split_paths(&v)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        const SUB: &str = "Adobe/CameraRaw/LensProfiles/1.0";
        if cfg!(windows) {
            for var in ["PROGRAMDATA", "APPDATA"] {
                if let Some(base) = std::env::var_os(var) {
                    let mut p = PathBuf::from(base);
                    p.extend(SUB.split('/'));
                    dirs.push(p);
                }
            }
        }
        if cfg!(target_os = "macos") {
            dirs.push(Path::new("/Library/Application Support").join(SUB));
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(
                    PathBuf::from(home)
                        .join("Library/Application Support")
                        .join(SUB),
                );
            }
        }
        dirs
    }

    /// Collect `*.lcp` paths under the directories, recursively, without
    /// parsing them. Missing directories are skipped.
    pub fn scan<P: AsRef<Path>>(dirs: impl IntoIterator<Item = P>) -> LcpLibrary {
        let dirs: Vec<P> = dirs.into_iter().collect();
        let mut files = Vec::new();
        for dir in &dirs {
            collect_lcp(dir.as_ref(), &mut files, 0);
        }
        files.sort();
        files.dedup();
        LcpLibrary {
            files,
            cache: Mutex::default(),
            found: Mutex::default(),
            dirs: dirs.iter().map(|d| d.as_ref().to_path_buf()).collect(),
            added: Mutex::default(),
        }
    }

    pub fn scan_default() -> LcpLibrary {
        LcpLibrary::scan(LcpLibrary::default_dirs())
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// A profile by file name, case-insensitive (Lightroom records
    /// `crs:LensProfileFilename`, e.g. `NIKON D800E (Nikon AF-S NIKKOR 24-70mm
    /// f2.8G ED) - RAW.lcp`). A path in `name` is ignored.
    pub fn find_by_filename(&self, name: &str) -> Option<&Path> {
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
        if name.is_empty() {
            return None;
        }
        let want = name.to_lowercase();
        self.files
            .iter()
            .find(|p| {
                p.file_name()
                    .is_some_and(|f| f.to_string_lossy().to_lowercase() == want)
            })
            .map(PathBuf::as_path)
    }

    /// Parse a profile (cached).
    pub fn load(&self, path: &Path) -> Result<Arc<LcpFile>, Error> {
        if let Some(f) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
        {
            return Ok(f.clone());
        }
        let file = Arc::new(LcpFile::parse(path)?);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), file.clone());
        Ok(file)
    }

    /// The best profile for the shot's lens. Candidates are prefiltered
    /// cheaply — by file name, else by file text — on the lens name's
    /// distinctive tokens (its focal length), then parsed and scored.
    pub fn find(&self, shot: &ShotInfo) -> Option<LcpMatch> {
        let key = (
            shot.lens_make.clone(),
            shot.lens_model.clone(),
            shot.camera_make.clone(),
            shot.camera_model.clone(),
            shot.crop_factor.map(f64::to_bits),
        );
        let lock = || self.found.lock().unwrap_or_else(|e| e.into_inner());
        let known = lock().get(&key).cloned();
        let stamp = match known {
            Some(a) if a.hit.is_some() => return a.hit,
            Some(a) => {
                let now = dirs_stamp(&self.dirs);
                if now == a.stamp {
                    return None;
                }
                self.rescan();
                now
            }
            None => dirs_stamp(&self.dirs),
        };
        let found = self.find_uncached(shot);
        let mut map = lock();
        if map.len() >= MAX_FOUND_CACHE {
            map.clear();
        }
        map.insert(
            key,
            Answer {
                hit: found.clone(),
                stamp,
            },
        );
        found
    }

    /// Pick up the profiles added to the folders since the scan.
    fn rescan(&self) {
        let mut now = Vec::new();
        self.dirs.iter().for_each(|d| collect_lcp(d, &mut now, 0));
        now.retain(|p| self.files.binary_search(p).is_err());
        *self.added.lock().unwrap_or_else(|e| e.into_inner()) = now;
    }

    fn find_uncached(&self, shot: &ShotInfo) -> Option<LcpMatch> {
        let lens_model = shot.lens_model.as_deref()?;
        let makers = names::maker_words(
            shot.lens_make
                .as_deref()
                .into_iter()
                .chain([shot.camera_make.as_str()]),
        );
        let tokens: Vec<String> = names::tokens(lens_model)
            .into_iter()
            .filter(|t| !makers.contains(t))
            .collect();
        let mut needles: Vec<String> = tokens
            .iter()
            .filter_map(|t| t.strip_suffix("mm").filter(|_| names::is_focal(t)))
            .map(str::to_string)
            .collect();
        if needles.is_empty() {
            needles.extend(
                tokens
                    .iter()
                    .filter(|t| t.chars().count() >= 3)
                    .max_by_key(|t| t.chars().count())
                    .cloned(),
            );
        }
        if needles.is_empty() {
            return None;
        }
        let has_all = |hay: &str| needles.iter().all(|n| hay.contains(n.as_str()));
        let added = self.added.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let files = || self.files.iter().chain(added.iter());
        let mut candidates: Vec<&PathBuf> = files()
            .filter(|p| {
                p.file_name()
                    .is_some_and(|f| has_all(&f.to_string_lossy().to_lowercase()))
            })
            .collect();
        if candidates.is_empty() {
            candidates = files()
                .filter(|p| {
                    amb_presets::files::read_limited(p, MAX_PROFILE_BYTES)
                        .is_ok_and(|b| has_all(&String::from_utf8_lossy(&b).to_lowercase()))
                })
                .collect();
        }
        let mut best: Option<LcpMatch> = None;
        for path in candidates {
            let Ok(file) = self.load(path) else {
                continue;
            };
            let Some(score) = file.score(shot) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| score > b.score) {
                best = Some(LcpMatch { file, score });
            }
        }
        best
    }
}

fn collect_lcp(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    // Guard against symlink loops.
    if depth > 16 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lcp(&path, out, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lcp"))
        {
            out.push(path);
        }
    }
}
