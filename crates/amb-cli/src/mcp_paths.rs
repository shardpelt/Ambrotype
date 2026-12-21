// SPDX-License-Identifier: GPL-3.0-or-later
//! Which paths an AI agent may name in an MCP tool call: the library folders
//! and the folders of catalogued photos, not the whole disk. A prompt-injected
//! agent could otherwise read any picture the user can (it goes to the model's
//! provider) or write a sidecar beside any file. `AMB_MCP_ANY_PATH=1` in the
//! server's environment turns the check off.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The setting that turns the check off.
pub(crate) const ANY_PATH_VAR: &str = "AMB_MCP_ANY_PATH";

static ANY_PATH: AtomicBool = AtomicBool::new(false);

/// Read the setting; the server calls it once at start.
pub(crate) fn init() {
    set_any_path(std::env::var(ANY_PATH_VAR).is_ok_and(|v| v == "1"));
}

pub(crate) fn set_any_path(on: bool) {
    ANY_PATH.store(on, Ordering::Relaxed);
}

/// The folders an agent may use: library folders, and folders with
/// catalogued photos (the catalogue is only opened when it exists).
fn folders() -> Vec<std::path::PathBuf> {
    let mut folders = amb_library::roots::default_path()
        .and_then(|f| amb_library::roots::load(&f).ok())
        .unwrap_or_default();
    if let Some(file) = amb_library::catalog::default_path().filter(|f| f.is_file()) {
        if let Ok(cat) = amb_library::catalog::Catalog::open(&file) {
            folders.extend(cat.folders().into_iter().map(|f| f.folder));
        }
    }
    folders
}

/// Whether `path` is inside one of `folders` (symlinks and `..` resolved).
fn within(path: &Path, folders: &[std::path::PathBuf]) -> bool {
    let Ok(real) = path.canonicalize() else {
        return false;
    };
    folders
        .iter()
        .any(|f| f.canonicalize().is_ok_and(|f| real.starts_with(f)))
}

/// `path` as it is, or the error that names the setting. The one check every
/// path argument of a tool goes through.
pub(crate) fn allowed(path: &Path) -> Result<(), String> {
    if ANY_PATH.load(Ordering::Relaxed) || within(path, &folders()) {
        return Ok(());
    }
    Err(format!(
        "{}: not in your library. Agents may use photos in the library folders and in folders of catalogued photos; \
         to allow any path, start the server with {ANY_PATH_VAR}=1.",
        path.display()
    ))
}

/// Folders in the app's config folder that hold what an edit may name.
const APP_FOLDERS: [&str; 3] = ["presets", "luts", "flat-fields"];

/// [`allowed`] for a file an edit names (a preset, a LUT, a flat-field): the
/// ones saved in the app itself pass too.
pub(crate) fn allowed_for_edit(path: &Path) -> Result<(), String> {
    let own: Vec<_> = amb_library::editor_config_dir()
        .map(|d| APP_FOLDERS.iter().map(|f| d.join(f)).collect())
        .unwrap_or_default();
    if within(path, &own) {
        return Ok(());
    }
    allowed(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_the_folders_pass() {
        let dir = std::env::temp_dir().join(format!("amb-mcp-paths-{}", std::process::id()));
        let (lib, other) = (dir.join("lib"), dir.join("other"));
        std::fs::create_dir_all(lib.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(lib.join("sub/a.jpg"), b"x").unwrap();
        std::fs::write(other.join("b.jpg"), b"x").unwrap();
        let folders = [lib.clone()];
        assert!(within(&lib.join("sub/a.jpg"), &folders));
        assert!(within(&lib.join("sub"), &folders));
        assert!(!within(&other.join("b.jpg"), &folders));
        // `..` out of the library is outside it.
        assert!(!within(&lib.join("../other/b.jpg"), &folders));
        // A file that isn't there is not allowed (callers check it exists first).
        assert!(!within(&lib.join("missing.jpg"), &folders));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
