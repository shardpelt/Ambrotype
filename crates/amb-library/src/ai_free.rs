// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved AI-free setting (`amb_presets::ai_free` is the switch itself):
//! `ai-free.json` in the editor's config folder, `{"ai_free": true}`.
//!
//! A missing file means off. A file that exists but can't be read or parsed
//! means ON: someone who asked for AI-free photos is trusted over
//! convenience, so a damaged file never lets a model run. So does having no
//! settings folder to look in (no `HOME`): the file can't say "off".

use std::path::{Path, PathBuf};

const FILE: &str = "ai-free.json";

fn path() -> Option<PathBuf> {
    crate::editor_config_dir().map(|d| d.join(FILE))
}

/// The saved setting.
pub fn load() -> bool {
    load_at(path().as_deref())
}

/// The setting from `file`; with no place to look, ON.
fn load_at(file: Option<&Path>) -> bool {
    file.is_none_or(load_from)
}

/// Which folder `path` looks in, for a message.
const FOLDER_TRIED: &str = if cfg!(windows) {
    "%APPDATA%\\org.ambrotype.editor"
} else if cfg!(target_os = "macos") {
    "$HOME/Library/Application Support/org.ambrotype.editor"
} else {
    "$XDG_CONFIG_HOME/org.ambrotype.editor or $HOME/.config/org.ambrotype.editor"
};

/// Save the setting.
pub fn save(on: bool) -> Result<(), String> {
    let p = path().ok_or_else(|| {
        format!(
            "No settings folder to save to: looked for {FOLDER_TRIED}, and its variable isn't set"
        )
    })?;
    save_to(&p, on)
}

pub(crate) fn load_from(path: &Path) -> bool {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("ai_free").and_then(|b| b.as_bool()))
            .unwrap_or(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

pub(crate) fn save_to(path: &Path, on: bool) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't save the setting: {e}"))?;
    }
    amb_presets::files::write_atomic(
        path,
        serde_json::json!({ "ai_free": on }).to_string().as_bytes(),
    )
    .map_err(|e| format!("Can't save the setting: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_settings_folder_means_on() {
        assert!(load_at(None), "nowhere to look is on");
        let dir = std::env::temp_dir().join(format!("amb-aifree-none-{}", std::process::id()));
        assert!(
            !load_at(Some(&dir.join(FILE))),
            "a folder with no file is off"
        );
    }

    #[test]
    fn missing_is_off_saved_is_kept_and_damaged_is_on() {
        let dir = std::env::temp_dir().join(format!("amb-aifree-{}", std::process::id()));
        let file = dir.join(FILE);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!load_from(&file), "missing file is off");
        save_to(&file, true).unwrap();
        assert!(load_from(&file));
        save_to(&file, false).unwrap();
        assert!(!load_from(&file));
        std::fs::write(&file, "not json").unwrap();
        assert!(load_from(&file), "unparsable file is on");
        std::fs::write(&file, "{}").unwrap();
        assert!(load_from(&file), "a file without the key is on");
        // A directory where the file should be: exists, can't be read.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(load_from(&file), "unreadable file is on");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
