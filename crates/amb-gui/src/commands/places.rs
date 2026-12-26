// SPDX-License-Identifier: GPL-3.0-or-later
//! Places: where photos were taken, for the library's map. Set by hand
//! (dropped on the map) or from a GPX track; kept in the sidecars as
//! Lightroom keeps them (`exif:GPSLatitude`, `exif:GPSLongitude`).

use crate::*;
use commands::library::{InfoUpdate, change_one};

#[tauri::command]
pub(crate) async fn pick_gpx(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose a GPS track")
        .add_filter("GPS tracks", &["gpx", "GPX"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// OpenStreetMap's copyright page, which its map images ask to link to.
#[tauri::command]
pub(crate) fn open_osm_copyright(app: tauri::AppHandle) -> Res<()> {
    app.opener()
        .open_url("https://www.openstreetmap.org/copyright", None::<&str>)
        .map_err(Into::into)
}

/// What matching a track did.
#[derive(Serialize)]
pub(crate) struct GpxMatch {
    pub(crate) updates: Vec<InfoUpdate>,
    /// Photos whose sidecar couldn't be written.
    pub(crate) errors: Vec<String>,
    /// Taken while the track wasn't recording, or with no capture time.
    pub(crate) unplaced: usize,
    /// Already had a place, and `replace` wasn't asked for.
    pub(crate) kept: usize,
    /// The track's first and last times (UTC, "YYYY-MM-DD HH:MM").
    pub(crate) track: [String; 2],
}

/// Place `paths` from the GPX file `gpx`, the camera clock being
/// `offset_minutes` ahead of UTC. Photos with a place keep it unless
/// `replace`.
#[tauri::command]
pub(crate) async fn library_match_gpx(
    gpx: String,
    paths: Vec<String>,
    offset_minutes: i64,
    replace: bool,
    state: tauri::State<'_, AppState>,
) -> Res<GpxMatch> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let text = std::fs::read_to_string(&gpx).map_err(|e| format!("{gpx}: {e}"))?;
        let track = amb_library::gpx::parse(&text)?;
        let mut out = GpxMatch {
            updates: Vec::new(),
            errors: Vec::new(),
            unplaced: 0,
            kept: 0,
            track: [track.points[0].0, track.points[track.points.len() - 1].0].map(utc_text),
        };
        let records =
            folder::catalog().records(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        for (path, record) in paths.into_iter().zip(records) {
            if !replace && record.place().is_some() {
                out.kept += 1;
                continue;
            }
            let at = record.shot.captured.as_deref();
            let Some((lat, lon)) = at.and_then(|c| track.place(c, offset_minutes)) else {
                out.unplaced += 1;
                continue;
            };
            let change = library::InfoChange {
                gps: Some(format!("{lat:.6},{lon:.6}")),
                ..Default::default()
            };
            match change_one(&slot, &path, &change) {
                Ok(info) => out.updates.push(InfoUpdate { path, info }),
                Err(e) => out.errors.push(format!("{path}: {}", e.text())),
            }
        }
        Ok(out)
    })
    .await?
}

/// Guess places for those of `paths` without one, from those with one:
/// taken within `within` minutes (the unplaced photos' clocks moved by
/// `offset` minutes first), or looking the same (photos the search model
/// has indexed). Nothing is written; the editor shows them to confirm.
#[tauri::command]
pub(crate) async fn library_guess_places(
    paths: Vec<String>,
    within: f64,
    offset: f64,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<amb_library::places::Guess>> {
    let model = crate::commands::models::models_dir(state.inner())
        .ok()
        .and_then(|d| amb_ai::chosen(&d, "search").ok())
        .map(|s| s.id);
    tauri::async_runtime::spawn_blocking(move || {
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let cat = folder::catalog();
        let records = cat.records(&paths);
        let vectors = match &model {
            Some(m) => cat.vectors(m, &paths),
            None => vec![None; paths.len()],
        };
        let photos: Vec<_> = paths
            .into_iter()
            .zip(records)
            .zip(vectors)
            .map(|((p, r), v)| (p, r, v))
            .collect();
        Ok(amb_library::places::guess(&photos, within, offset))
    })
    .await?
}

pub(crate) use amb_library::places::Found;

/// Places matching `query` ("Dam Square, Amsterdam"), from OpenStreetMap's
/// Nominatim; asked only when someone searches (it tells openstreetmap.org
/// what was searched), at most eight.
#[tauri::command]
pub(crate) async fn geocode(query: String) -> Res<Vec<Found>> {
    tauri::async_runtime::spawn_blocking(move || Ok(amb_library::places::search(&query)?)).await?
}

/// What adding place names did, and the names the photos have now.
#[derive(Serialize)]
pub(crate) struct PlaceNamesResult {
    #[serde(flatten)]
    report: amb_library::places::NamesReport,
    updates: Vec<InfoUpdate>,
}

/// Add the city, state and country of the photos' places to their sidecars,
/// from OpenStreetMap (asked only when the person asks). Photos with a
/// City or Country keep them unless `replace`. Progress: `place-names-progress`.
#[tauri::command]
pub(crate) async fn library_place_names(
    paths: Vec<String>,
    replace: bool,
    app: tauri::AppHandle,
) -> Res<PlaceNamesResult> {
    let run = jobs::PLACES.start()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let progress = crate::progress::throttled(&app, "place-names-progress");
        let report = amb_library::places::add_names(
            &paths,
            &amb_library::places::NamesOptions {
                replace,
                dry_run: false,
            },
            &progress,
        )?;
        let updates = paths
            .iter()
            .filter_map(|p| {
                let info = amb_engine::sidecar_text(p)
                    .as_deref()
                    .map(amb_protocol::sidecar::read_info)?;
                (info.city.is_some() || info.country.is_some()).then(|| InfoUpdate {
                    path: p.display().to_string(),
                    info,
                })
            })
            .collect();
        Ok(PlaceNamesResult { report, updates })
    })
    .await?
}

/// UTC seconds as "YYYY-MM-DD HH:MM".
fn utc_text(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // Civil date from days since 1970 (the inverse of days_from_civil).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn utc_text_reads_back() {
        let s = amb_library::gpx::local_seconds("2026-02-28 23:59:00").unwrap();
        assert_eq!(super::utc_text(s), "2026-02-28 23:59");
        assert_eq!(super::utc_text(s + 120), "2026-03-01 00:01");
    }
}
