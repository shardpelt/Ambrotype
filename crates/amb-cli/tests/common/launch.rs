// SPDX-License-Identifier: GPL-3.0-or-later
//! Starts `amb` for the end-to-end tests, kept away from the settings of
//! whoever runs them.
// Each test binary uses only part of this.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// `amb` with a settings folder of this test run's own.
pub fn amb() -> Command {
    let dir = std::env::temp_dir().join(format!("amb-cli-settings-{}", std::process::id()));
    amb_in(&dir)
}

/// `amb` with its settings under `dir`, whatever the system: Linux looks in
/// `XDG_CONFIG_HOME`, macOS in `HOME`, Windows in `APPDATA`.
pub fn amb_in(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_amb"));
    for var in [
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "HOME",
        "USERPROFILE",
        "APPDATA",
    ] {
        command.env(var, dir);
    }
    command.env_remove("AMB_CATALOG");
    command
}

/// The editor's folder in the settings folder `dir`.
pub fn editor_dir(dir: &Path) -> PathBuf {
    let config = if cfg!(target_os = "macos") {
        dir.join("Library/Application Support")
    } else {
        dir.to_path_buf()
    };
    config.join("org.ambrotype.editor")
}
