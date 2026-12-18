// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding a camera's profile among the `.dcp` files on this computer.

use super::*;

// ---------------------------------------------------------------- finding

/// The camera profiles on this computer: `.dcp` files in the folders
/// Camera Raw installs them in and folders the user names.
#[derive(Debug, Default)]
pub struct ProfileLibrary {
    pub files: Vec<PathBuf>,
    /// path → (camera, name), read once.
    index: Mutex<HashMap<PathBuf, Option<(String, String)>>>,
    loaded: Mutex<HashMap<PathBuf, Arc<Dcp>>>,
}

/// A profile found for a camera.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Found {
    pub name: String,
    pub path: PathBuf,
}

/// Lower case, single spaces: how camera names are compared.
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether a profile's `UniqueCameraModel` names this camera.
pub fn same_camera(profile_camera: &str, make: &str, model: &str) -> bool {
    let p = norm(profile_camera);
    let (make, model) = (norm(make), norm(model));
    if p.is_empty() || model.is_empty() {
        return false;
    }
    let first = make.split(' ').next().unwrap_or("");
    p == model
        || p == format!("{make} {model}")
        || (!first.is_empty() && p == format!("{first} {model}"))
}

impl ProfileLibrary {
    /// `AMB_DCP_DIRS` (OS path-list syntax), then Camera Raw's profile
    /// folders.
    pub fn default_dirs() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = std::env::var_os("AMB_DCP_DIRS")
            .map(|v| {
                std::env::split_paths(&v)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        const SUB: &str = "Adobe/CameraRaw/CameraProfiles";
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

    /// The `.dcp` files under `dirs`, recursively.
    pub fn scan(dirs: &[PathBuf]) -> ProfileLibrary {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && depth < 8 {
                    walk(&p, out, depth + 1);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dcp")) {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        for d in dirs {
            walk(d, &mut files, 0);
        }
        files.sort();
        files.dedup();
        ProfileLibrary {
            files,
            ..Default::default()
        }
    }

    pub fn load_default() -> ProfileLibrary {
        ProfileLibrary::scan(&ProfileLibrary::default_dirs())
    }

    /// The camera and name of a `.dcp`, from the start of the file. The
    /// lock is held only for the lookups, not the read.
    fn header(&self, path: &Path) -> Option<(String, String)> {
        let lock = || self.index.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = lock().get(path) {
            return h.clone();
        }
        let h = read_start(path).and_then(|b| Dcp::read_header(&b).ok());
        lock().insert(path.to_path_buf(), h.clone());
        h
    }

    /// Every profile file for a camera, by name (stable: path order within
    /// a name).
    fn candidates(&self, make: &str, model: &str) -> Vec<Found> {
        let mut out: Vec<Found> = self
            .files
            .iter()
            .filter_map(|p| {
                let (camera, name) = self.header(p)?;
                same_camera(&camera, make, model).then(|| Found {
                    name: if name.is_empty() {
                        p.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    } else {
                        name
                    },
                    path: p.clone(),
                })
            })
            .collect();
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }

    /// The profiles for a camera, by name.
    pub fn for_camera(&self, make: &str, model: &str) -> Vec<Found> {
        let mut out = self.candidates(make, model);
        out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        out
    }

    /// The profile called `name` for a camera, loaded: the first of that
    /// name that loads (the index reads only the text tags, so a file with
    /// no colour matrix is listed but must not hide a good one).
    pub fn find(&self, make: &str, model: &str, name: &str) -> Option<Arc<Dcp>> {
        self.candidates(make, model)
            .into_iter()
            .filter(|f| f.name.eq_ignore_ascii_case(name.trim()))
            .find_map(|f| {
                if let Some(d) = self
                    .loaded
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&f.path)
                {
                    return Some(d.clone());
                }
                let d = Arc::new(Dcp::read(&f.path).ok()?);
                self.loaded
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(f.path, d.clone());
                Some(d)
            })
    }
}

/// How much of a `.dcp` the index reads. Real profiles (1.1 MB with their
/// tables) end their text tags by byte 430; 64 KiB is far more than that
/// and still reads a stray huge file in a moment.
const MAX_DCP_HEADER_BYTES: u64 = 64 << 10;

fn read_start(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_DCP_HEADER_BYTES)
        .read_to_end(&mut b)
        .ok()?;
    Some(b)
}
