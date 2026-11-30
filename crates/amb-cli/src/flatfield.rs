// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb flatfield`: flat-field profiles made from a shot of the bare light
//! source and kept by name (`amb_library::flat_fields`); a photo uses one
//! through the `amb:FlatField` setting.

use amb_library::flat_fields;
use std::path::{Path, PathBuf};

use crate::organise::Options;
use crate::print_json;

const USAGE: &str = "flatfield make <BARE_LIGHT_PHOTO> --name NAME [--json] | list [--json]";

fn dir() -> Result<PathBuf, String> {
    flat_fields::editor_dir().ok_or_else(|| "no config folder (set HOME)".into())
}

pub(crate) fn flatfield(args: &[&str], options: &Options, json: bool) -> Result<(), String> {
    match args {
        ["make", shot] => {
            let name = options
                .get("--name")
                .ok_or("give the profile a name with --name")?;
            make(Path::new(shot), name, json)
        }
        ["list"] | [] => list(json),
        _ => Err(USAGE.into()),
    }
}

fn make(shot: &Path, name: &str, json: bool) -> Result<(), String> {
    let saved = amb_ops::flat_field::make_and_save(shot, name, &dir()?)?;
    if json {
        return print_json(&serde_json::json!({ "name": saved.name, "path": saved.path }));
    }
    println!(
        "Saved the flat-field profile “{}” to {}.\nUse it with: amb do PHOTO \"amb:FlatField={}\"",
        saved.name,
        saved.path.display(),
        saved.path.display()
    );
    Ok(())
}

fn list(json: bool) -> Result<(), String> {
    let all = flat_fields::list(&dir()?);
    if json {
        return print_json(&serde_json::to_value(&all).map_err(|e| e.to_string())?);
    }
    if all.is_empty() {
        println!(
            "No flat-field profiles yet. `amb flatfield make BARE_LIGHT_PHOTO --name NAME` makes one."
        );
    }
    for s in &all {
        println!("{}  {}", s.name, s.path.display());
    }
    Ok(())
}
