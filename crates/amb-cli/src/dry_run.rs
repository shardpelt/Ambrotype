// SPDX-License-Identifier: GPL-3.0-or-later
//! Which commands act on `--dry-run`. A command that would ignore the flag is
//! refused before it runs, so "dry" never means "wrote anyway".

use std::collections::BTreeMap;

/// The first word of each command that reads `dry_run`; `usage.rs` shows
/// `--dry-run` on exactly these (a test checks).
pub(crate) const DRY_RUN_COMMANDS: &[&str] = &[
    "render",
    "do",
    "edit",
    "negative",
    "import",
    "tag",
    "place",
    "cleanup",
    "move",
    "rename",
    "sort",
    "trash",
    "keywords",
    "plugin",
    "slideshow",
];

/// An error when `--dry-run` was given to a command that would ignore it.
pub(crate) fn check(positional: &[&str], options: &BTreeMap<&str, &str>) -> Result<(), String> {
    let Some(&cmd) = positional.first() else {
        return Ok(());
    };
    // Only these forms of a command read the flag.
    let acts = match cmd {
        "render" => options.contains_key("--out-dir"),
        "negative" => positional.get(1) == Some(&"split"),
        "plugin" => positional.get(1) == Some(&"run"),
        _ => DRY_RUN_COMMANDS.contains(&cmd),
    };
    if acts {
        return Ok(());
    }
    let sub = matches!(cmd, "negative" | "plugin")
        .then(|| positional.get(1))
        .flatten();
    Err(format!(
        "`--dry-run` is not supported by `amb {}`; nothing was changed.",
        [Some(&cmd), sub]
            .into_iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    ))
}
