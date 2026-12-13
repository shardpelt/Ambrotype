// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb red-eye`: correct the red (or a pet's glowing) eyes pointed at.

use std::collections::BTreeMap;
use std::path::Path;

use amb_ops::red_eye::{Found, Options, find_file};
use amb_protocol::Command;

const USAGE_AT: &str = "--at takes X,Y;X,Y;… (a point on each eye, fractions of the photo as stored, before its crop and turn)";

fn points(text: &str) -> Result<Vec<[f64; 2]>, String> {
    text.split(';')
        .map(|p| {
            let (x, y) = p.split_once(',')?;
            let [x, y] = [x, y].map(|v| {
                v.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| (0.0..=1.0).contains(v))
            });
            Some([x?, y?])
        })
        .collect::<Option<_>>()
        .ok_or_else(|| USAGE_AT.to_string())
}

/// Find the pupil at each point of `--at`; with `--apply`, correct them all
/// as one undo step.
pub(crate) fn red_eye(
    photo: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<String, String> {
    let apply = options.contains_key("--apply");
    let number = |flag: &str, range: (f64, f64)| -> Result<Option<f64>, String> {
        let Some(text) = options.get(flag) else {
            return Ok(None);
        };
        let v = text.parse::<f64>().ok();
        v.filter(|v| (range.0..=range.1).contains(v))
            .map(Some)
            .ok_or_else(|| format!("{flag} takes a number from {} to {}", range.0, range.1))
    };
    let defaults = Options::default();
    let common = Options {
        radius: number("--radius", (0.0002, 0.25))?,
        pet: options.contains_key("--pet"),
        pupil_size: number("--pupil", (0.0, 100.0))?.unwrap_or(defaults.pupil_size),
        darken: number("--darken", (0.0, 100.0))?.unwrap_or(defaults.darken),
        catchlight: !options.contains_key("--no-catchlight"),
        ..defaults
    };
    let at = points(options.get("--at").ok_or(USAGE_AT)?)?;
    let eyes: Vec<Options> = at.iter().map(|&at| Options { at, ..common }).collect();
    let found = find_file(photo, &eyes)?;
    let commands: Vec<_> = found.iter().filter_map(Found::command).cloned().collect();

    let mut edit = amb_library::edit::load(photo).map_err(|e| e.to_string())?;
    let mut written = None;
    if !commands.is_empty() {
        edit.state
            .execute_grouped("Red eye", &commands)
            .map_err(|e| e.to_string())?;
        if apply {
            edit.save().map_err(|e| e.to_string())?;
            written = Some(edit.sidecar.clone());
        }
    }
    let what = |f: &Found| match f {
        Found::Pupil(_) => "found",
        Found::AsGiven(_) => "as given",
        Found::Already(_) => "already corrected",
        Found::Nothing => "nothing found",
    };
    if json {
        let points: Vec<_> = (at.iter().zip(&found))
            .map(|(at, f)| serde_json::json!({ "at": at, "result": what(f) }))
            .collect();
        return serde_json::to_string_pretty(&serde_json::json!({
            "points": points,
            "eyes": commands,
            "written": written,
        }))
        .map_err(|e| e.to_string());
    }
    let mut text = String::new();
    for (at, f) in at.iter().zip(&found) {
        text += &format!("{},{}: {}", at[0], at[1], what(f));
        if let Some(Command::AddRedEye { at, size, .. }) = f.command() {
            let wide = 200.0 * size[0];
            text += &format!(" ({:.3},{:.3}, {wide:.1}% of the width)", at[0], at[1]);
        }
        text.push('\n');
    }
    if found.contains(&Found::Nothing) {
        let other = if common.pet {
            "leave out --pet for a red pupil"
        } else {
            "--pet for a pet's eye"
        };
        text += &format!(
            "Where nothing was found, --radius R (a fraction of the width) takes the circle as given; {other}.\n"
        );
    }
    if let Some(path) = &written {
        text += &format!("saved {}\n", path.display());
    } else if !commands.is_empty() {
        text += "not applied (add --apply)\n";
    }
    Ok(text)
}
