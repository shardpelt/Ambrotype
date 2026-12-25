// SPDX-License-Identifier: GPL-3.0-or-later
//! Styles: saved looks that fit themselves to each photo
//! (`amb_library::styles`, `amb_ops::style`).

use crate::*;
use amb_engine::matching::{Focus, MatchOptions};
use amb_library::styles;
use commands::select::long_job_on;

/// A saved style as the dialog lists it.
#[derive(Serialize)]
pub(crate) struct StyleSummary {
    pub(crate) name: String,
    pub(crate) focus: Focus,
    pub(crate) references: Vec<String>,
}

impl From<&styles::Style> for StyleSummary {
    fn from(s: &styles::Style) -> Self {
        StyleSummary {
            name: s.name.clone(),
            focus: s.focus,
            references: s.references.clone(),
        }
    }
}

fn dir() -> Res<PathBuf> {
    Ok(styles::editor_dir().ok_or("no config folder for the styles")?)
}

fn find(name: &str) -> Res<styles::Style> {
    Ok(styles::find(&dir()?, name)?.1)
}

#[tauri::command]
pub(crate) fn styles_list() -> Res<Vec<StyleSummary>> {
    let all = styles::list(&dir()?);
    Ok(all.iter().map(|(_, s)| StyleSummary::from(s)).collect())
}

/// Measure `references` and keep their look as a style.
#[tauri::command]
pub(crate) async fn style_save(
    name: String,
    references: Vec<String>,
    focus: String,
) -> Res<StyleSummary> {
    let dir = dir()?;
    tauri::async_runtime::spawn_blocking(move || {
        let focus = Focus::parse(&focus).ok_or_else(|| format!("unknown focus {focus:?}"))?;
        let paths: Vec<&Path> = references.iter().map(Path::new).collect();
        let style = styles::from_photos(&name, &paths, focus)?;
        styles::save(&dir, &style)?;
        Ok(StyleSummary::from(&style))
    })
    .await?
}

#[tauri::command]
pub(crate) fn style_delete(name: String) -> Res<()> {
    Ok(styles::delete(&dir()?, &name)?)
}

/// The match for the open photo (its own lens, camera profile and Upright).
fn solve_open(
    w: &session::DevelopedWork,
    style: &styles::Style,
) -> amb_engine::matching::MatchResult {
    let opts = MatchOptions {
        parts: style.focus.parts(),
        weights: style.focus.weights(),
        ..Default::default()
    };
    w.match_look(&style.look, &opts)
}

/// The commands that take the open photo to the style at `amount` (1.0 =
/// 100 %); the page runs them as one undo step.
#[tauri::command]
pub(crate) async fn style_apply(
    name: String,
    amount: f64,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<Command>> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let style = find(&name)?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        long_job_on(
            &slot,
            |s| s.developed_work(lens),
            |w| Ok(solve_open(w, &style)),
            |_, w, result| Ok(styles::commands(&w.work.settings, &result, amount)),
        )
    })
    .await?
}

#[derive(Serialize)]
pub(crate) struct StyleBatch {
    #[serde(flatten)]
    pub(crate) report: amb_ops::style::Report,
    /// The open photo's new state, when it was one of the photos.
    pub(crate) state: Option<session::StateInfo>,
}

/// The style on many photos. The open photo gets it as one undo step; the
/// others in their sidecars. Progress goes to the page as "style-progress".
#[tauri::command]
pub(crate) async fn styles_apply_batch(
    name: String,
    photos: Vec<String>,
    amount: f64,
    // Only the open photo can be asked: a style solves tone and colour on each
    // photo and never sets an AI part in the others.
    ai_ok: Option<bool>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<StyleBatch> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let style = find(&name)?;
        save_open_edits(&slot)?;
        let progress = crate::progress::throttled(&app, "style-progress");
        let total = photos.len();
        let mut batch = StyleBatch {
            report: Default::default(),
            state: None,
        };
        let mut open = {
            let guard = locked(&slot);
            guard
                .as_ref()
                .and_then(|s| photos.iter().find(|p| Path::new(p) == s.path).cloned())
        };
        if let Some(path) = open.clone() {
            let lens = lens.get().unwrap_or_else(|| empty_lens());
            let applied = on_open_photo(&slot, Path::new(&path), || {
                long_job_on(
                    &slot,
                    |s| s.developed_work(lens),
                    |w| Ok(solve_open(w, &style)),
                    |s, w, result| {
                        if s.path != Path::new(&path) {
                            return Err(session::PHOTO_CHANGED.into());
                        }
                        let cmds = styles::commands(&w.work.settings, &result, amount);
                        if cmds.is_empty() {
                            batch.report.unchanged.push(PathBuf::from(&path));
                            return Ok(());
                        }
                        s.execute_asking(
                            &cmds,
                            Some(&format!("Style: {}", style.name)),
                            ai_ok.unwrap_or(false),
                        )?;
                        batch.state = Some(s.state_info());
                        s.save_sidecar()?;
                        batch.report.changed.push(PathBuf::from(&path));
                        Ok(())
                    },
                )
            });
            match applied {
                Ok(true) => {}
                // It was closed meanwhile: it is done with the rest, in its
                // sidecar (its edits were saved above).
                Ok(false) => open = None,
                Err(e) if e.text() == session::AI_ASK => return Err(e),
                // Its error; the rest go on.
                Err(e) => batch.report.errors.push(format!("{path}: {}", e.text())),
            }
        }
        if open.is_some() {
            progress(1, total);
        }
        let rest: Vec<PathBuf> = photos
            .iter()
            .filter(|p| open.as_ref() != Some(*p))
            .map(PathBuf::from)
            .collect();
        let done = total - rest.len();
        let r = amb_ops::style::apply(
            &amb_ops::style::Options {
                photos: &rest,
                style: &style,
                amount,
            },
            &|d, t| progress(done + d, done + t),
        );
        batch.report.changed.extend(r.changed);
        batch.report.unchanged.extend(r.unchanged);
        batch.report.errors.extend(r.errors);
        Ok(batch)
    })
    .await?
}

/// `attempt` a long job on the open photo at `path`, again when that photo
/// was closed and opened again meanwhile. False when it failed because the
/// photo isn't the open one any more.
fn on_open_photo(
    slot: &Mutex<Option<Session>>,
    path: &Path,
    mut attempt: impl FnMut() -> Res<()>,
) -> Res<bool> {
    loop {
        let applied = attempt();
        let still_open = locked(slot).as_ref().is_some_and(|s| s.path == path);
        match applied {
            Ok(()) => return Ok(true),
            Err(_) if !still_open => return Ok(false),
            // The same photo, opened again: work it out on this opening.
            Err(e) if e.text() == session::PHOTO_CHANGED => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_closed_and_opened_again_is_not_another_photo() {
        let dir = std::env::temp_dir().join(format!("amb-gui-restyle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let [a, b] = ["a.png", "b.png"].map(|name| {
            let p = dir.join(name);
            image::RgbImage::from_pixel(32, 32, image::Rgb([90, 120, 150]))
                .save(&p)
                .unwrap();
            p
        });
        let slot = Mutex::new(Some(Session::open(&a).unwrap()));
        // Opens `next` while the first attempt's job runs.
        let run = |next: &Path| {
            let (mut tries, mut done) = (0, 0);
            let applied = on_open_photo(&slot, &a, || {
                tries += 1;
                long_job_on(
                    &slot,
                    |s| s.work(),
                    |_| {
                        if tries == 1 {
                            *locked(&slot) = Some(Session::open(next).unwrap());
                        }
                        Ok(())
                    },
                    |_, _, ()| {
                        done += 1;
                        Ok(())
                    },
                )
            });
            (applied.ok(), done)
        };
        assert_eq!(run(&a), (Some(true), 1));
        assert_eq!(run(&b), (Some(false), 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
