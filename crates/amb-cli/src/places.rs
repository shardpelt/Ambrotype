// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb place`: where photos were taken, from a GPS track (`--gpx`) or
//! guessed from the photos that have a place (`--guess`), and the names of
//! the places (`--names`, from OpenStreetMap, only when asked).

use std::path::PathBuf;

use crate::organise::{Options, photos, report_errors};
use crate::print_json;

/// `amb place --gpx`: where photos were taken, from a GPS track.
pub(crate) fn place(
    args: &[&str],
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let photos = photos(args)?;
    if options.contains_key("--guess") {
        return guess_places(photos, options, dry_run, json);
    }
    if options.contains_key("--names") {
        return place_names(&photos, options.contains_key("--replace"), dry_run, json);
    }
    let gpx = options
        .get("--gpx")
        .ok_or("place needs --gpx TRACK.gpx, --guess or --names")?;
    let text = std::fs::read_to_string(gpx).map_err(|e| format!("{gpx}: {e}"))?;
    let track = amb_library::gpx::parse(&text)?;
    let hours: f64 = match options.get("--offset") {
        Some(o) => o
            .trim_start_matches('+')
            .parse()
            .map_err(|_| format!("--offset {o}: hours, e.g. 2 or -5"))?,
        None => 0.0,
    };
    let report = amb_library::gpx::place_photos(
        &track,
        &photos,
        &amb_library::gpx::PlaceOptions {
            offset_minutes: (hours * 60.0).round() as i64,
            replace: options.contains_key("--replace"),
            dry_run,
        },
    );
    if json {
        print_json(&serde_json::to_value(&report).map_err(|e| e.to_string())?)?;
        return report_errors(&report.errors);
    }
    for p in &report.placed {
        println!("{}  {:.5},{:.5}", p.path.display(), p.lat, p.lon);
    }
    eprintln!(
        "{} {} · {} already had a place (--replace to redo) · {} taken while the track wasn't recording",
        if dry_run { "Would place" } else { "Placed" },
        report.placed.len(),
        report.kept,
        report.unplaced
    );
    report_errors(&report.errors)
}

/// `amb place --guess`: places from the photos that have one (by time, or
/// by look for photos the search model indexed); see amb_library::places.
/// A plan unless `--apply`.
fn guess_places(
    photos: Vec<PathBuf>,
    options: &Options,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let number = |key: &str, default: f64| -> Result<f64, String> {
        options.get(key).map_or(Ok(default), |v| {
            v.trim_start_matches('+')
                .replace('−', "-")
                .parse()
                .map_err(|_| format!("{key} {v}: a number"))
        })
    };
    let within = number("--within", 30.0)?;
    let clock = number("--clock", 0.0)?;
    let cat = crate::organise::open_catalog(options)?;
    let records = cat.records(&photos);
    let model = crate::models::models_dir()
        .ok()
        .and_then(|d| amb_ai::chosen(&d, "search").ok())
        .map(|s| s.id);
    let vectors = match &model {
        Some(m) => cat.vectors(m, &photos),
        None => vec![None; photos.len()],
    };
    let list: Vec<_> = photos
        .into_iter()
        .zip(records)
        .zip(vectors)
        .map(|((p, r), v)| (p, r, v))
        .collect();
    let guesses = amb_library::places::guess(&list, within, clock * 60.0);
    // Guesses are not facts: they are written only with --apply (the editor
    // shows them to confirm, too).
    let write = options.contains_key("--apply") && !dry_run;
    let errors = write_guesses(&guesses, write);
    if json {
        return print_json(&serde_json::json!({ "guesses": guesses, "written": write }));
    }
    for g in &guesses {
        println!("{}  {:.5},{:.5}  {}", g.path.display(), g.lat, g.lon, g.why);
    }
    let without = list.iter().filter(|(_, r, _)| r.place().is_none()).count();
    eprintln!(
        "{} {} of {without} without a place{}",
        if write { "Placed" } else { "Would place" },
        guesses.len(),
        if write {
            ""
        } else {
            " (--apply to write them)"
        }
    );
    report_errors(&errors)
}

/// Write each guess into its photo's sidecar when `write`; the errors, one
/// per photo that failed (the others are written).
fn write_guesses(guesses: &[amb_library::places::Guess], write: bool) -> Vec<String> {
    if !write {
        return Vec::new();
    }
    let mut errors = Vec::new();
    for g in guesses {
        let change = amb_library::info::InfoChange {
            gps: Some(format!("{:.6},{:.6}", g.lat, g.lon)),
            ..Default::default()
        };
        if let Err(e) = amb_library::info::change_info(&g.path, &change) {
            errors.push(format!("{}: {e}", g.path.display()));
        }
    }
    errors
}

/// `amb place --names`: the city, state and country of each photo's place,
/// from OpenStreetMap, written into its sidecar (see amb_library::places).
fn place_names(photos: &[PathBuf], replace: bool, dry_run: bool, json: bool) -> Result<(), String> {
    let line = crate::progress::line(json, |done, total| {
        format!("Looking up names… {done} of {total}")
    });
    let report = amb_library::places::add_names(
        photos,
        &amb_library::places::NamesOptions { replace, dry_run },
        &line,
    )?;
    if json {
        return print_json(&serde_json::to_value(&report).map_err(|e| e.to_string())?);
    }
    for (path, why) in &report.failed {
        eprintln!("{}: {why}", path.display());
    }
    if dry_run {
        for path in &report.planned {
            println!("{}", path.display());
        }
        println!(
            "Would look up names for {} · {} without a place · {} already named (--replace to redo)",
            report.planned.len(),
            report.skipped_no_place,
            report.skipped_named,
        );
        return Ok(());
    }
    println!(
        "{} named · {} without a place · {} already named (--replace to redo) · {} failed",
        report.named,
        report.skipped_no_place,
        report.skipped_named,
        report.failed.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_are_written_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("amb-place-guess-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a.dng");
        std::fs::write(&photo, b"x").unwrap();
        let guess = amb_library::places::Guess {
            path: photo.clone(),
            lat: 52.37,
            lon: 4.89,
            by: "time",
            from: dir.join("b.dng"),
            why: "test".into(),
        };
        assert!(write_guesses(std::slice::from_ref(&guess), false).is_empty());
        assert!(!dir.join("a.xmp").exists(), "a plan wrote a place");
        assert!(write_guesses(std::slice::from_ref(&guess), true).is_empty());
        assert_eq!(
            crate::organise::read_info(&photo).gps.as_deref(),
            Some("52.370000,4.890000")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
