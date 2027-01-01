// SPDX-License-Identifier: GPL-3.0-or-later
//! The darkroom aids that print the open photo several ways on one sheet:
//! the test strip, the ring-around, the step wedge and Pick Better's pair,
//! and placing a spot in a zone (`amb_ops::darkroom`).

use crate::*;

#[derive(Serialize)]
pub(crate) struct AidSheet {
    /// The sheet as a `data:` URL.
    pub(crate) image: String,
    pub(crate) aid: amb_ops::darkroom::Aid,
}

/// A test strip (`kind` "strip"), a ring-around ("ring"), a step wedge
/// ("wedge") or Pick Better's
/// pair ("pick": `setting`, centred on `value`, `step` each way; `None`s
/// are the defaults) of the open photo with its edit as it is now, plus
/// `with` (the settings earlier rounds of Pick Better moved, not applied
/// yet). Progress goes out as "darkroom-progress" [done, total].
#[tauri::command]
pub(crate) async fn darkroom_aid(
    kind: String,
    setting: Option<String>,
    value: Option<f64>,
    step: Option<f64>,
    with: Option<BTreeMap<String, f64>>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<AidSheet> {
    let (photo, mut settings) = {
        let guard = state.session();
        let s = guard.as_ref().ok_or("open a photo first")?;
        (s.path.clone(), s.state.settings().clone())
    };
    for (k, v) in with.unwrap_or_default() {
        settings.insert(k, Value::Number(v));
    }
    tauri::async_runtime::spawn_blocking(move || {
        use amb_ops::darkroom::{
            PickOptions, RingOptions, StripOptions, WedgeOptions, pick_pair, ring_around,
            step_wedge, test_strip,
        };
        let progress = crate::progress::throttled(&app, "darkroom-progress");
        let aid = match kind.as_str() {
            "strip" => test_strip(&photo, &settings, &StripOptions::default(), &progress)?,
            "ring" => ring_around(&photo, &settings, &RingOptions::default(), &progress)?,
            "wedge" => step_wedge(&photo, &settings, &WedgeOptions::default(), &progress)?,
            "pick" => {
                let o = PickOptions {
                    setting,
                    value,
                    step,
                    ..Default::default()
                };
                pick_pair(&photo, &settings, &o, &progress)?
            }
            other => {
                return Err(format!(
                    "unknown darkroom aid {other:?} (strip, ring, wedge, pick)"
                ));
            }
        };
        let image = format!("data:image/png;base64,{}", plugins::base64(&aid.png()?));
        Ok(AidSheet { image, aid })
    })
    .await?
    .map_err(Into::into)
}

/// One round of Pick Better: a setting and its first step.
#[derive(Serialize)]
pub(crate) struct PickRound {
    pub(crate) name: &'static str,
    pub(crate) step: f64,
}

/// The settings Pick Better goes through for the open photo, in order.
#[tauri::command(async)]
pub(crate) fn darkroom_pick_rounds(state: tauri::State<'_, AppState>) -> Res<Vec<PickRound>> {
    let guard = state.session();
    let s = guard.as_ref().ok_or("open a photo first")?;
    Ok(amb_ops::darkroom::pick_settings(s.state.settings())
        .into_iter()
        .map(|name| PickRound {
            name,
            step: amb_ops::darkroom::pick_step(name),
        })
        .collect())
}

/// The exposure that prints the spot `at` (fractions of the photo as shown)
/// in `zone` (0 to 10), from the open photo's edit as it is now. Nothing is
/// changed: the page applies `changes` as one undo step. Progress goes out
/// as "darkroom-progress" [done, total].
#[tauri::command]
pub(crate) async fn darkroom_place(
    at: [f64; 2],
    zone: u8,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<amb_ops::darkroom::Placed> {
    let (photo, settings) = {
        let guard = state.session();
        let s = guard.as_ref().ok_or("open a photo first")?;
        (s.path.clone(), s.state.settings().clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let progress = crate::progress::throttled(&app, "darkroom-progress");
        let o = amb_ops::darkroom::PlaceOptions {
            at,
            zone,
            ..Default::default()
        };
        amb_ops::darkroom::place_in_zone(&photo, &settings, &o, &progress)
    })
    .await?
    .map_err(Into::into)
}

/// The frames found in the open scan, with the scan to draw them on.
#[derive(Serialize)]
pub(crate) struct SplitPreview {
    /// The scan as a `data:` URL.
    pub(crate) image: String,
    /// The crops: left, top, right, bottom, as the settings hold them.
    pub(crate) frames: Vec<[f64; 4]>,
    /// The same as fractions of `image`.
    pub(crate) boxes: Vec<[f64; 4]>,
}

/// The frames in the open scan: `layout` "half" or "strip", `count` the
/// strip's number of frames when known. Nothing is written.
#[tauri::command]
pub(crate) async fn negative_split_preview(
    layout: String,
    count: Option<usize>,
    state: tauri::State<'_, AppState>,
) -> Res<SplitPreview> {
    use amb_engine::negative::frames::Layout;
    let layout = match layout.as_str() {
        "half" => Layout::Half,
        "strip" => Layout::Strip {
            count: count.filter(|n| *n >= 1),
        },
        other => return Err(format!("unknown layout {other:?} (half, strip)").into()),
    };
    let photo = {
        let guard = state.session();
        guard.as_ref().ok_or("open a photo first")?.path.clone()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let p = amb_ops::frames::preview(&photo, layout)?;
        Ok::<_, String>(SplitPreview {
            image: format!("data:image/png;base64,{}", plugins::base64(&p.png)),
            frames: p.crops,
            boxes: p.boxes,
        })
    })
    .await?
    .map_err(Into::into)
}

/// Virtual copies of the open photo for the frames after the first, each
/// with the edit as it is now (unsaved steps included) and its crop. The
/// page crops the open photo itself, as one undo step. Returns the copies'
/// paths.
#[tauri::command]
pub(crate) async fn negative_split_copies(
    crops: Vec<[f64; 4]>,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<String>> {
    let (photo, settings, keywords) = {
        let guard = state.session();
        let s = guard.as_ref().ok_or("open a photo first")?;
        (
            s.path.clone(),
            s.state.settings().clone(),
            s.info.keywords.clone(),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        let copies = amb_ops::frames::make_copies(&photo, &settings, &keywords, &crops)?;
        Ok::<_, String>(
            copies
                .into_iter()
                .map(|f| f.path.display().to_string())
                .collect(),
        )
    })
    .await?
    .map_err(Into::into)
}
