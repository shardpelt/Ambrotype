// SPDX-License-Identifier: GPL-3.0-or-later
//! Rendering the preview and the 1:1 view.

use crate::*;

#[derive(Serialize)]
pub(crate) struct PreviewMeta {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) histogram: [Vec<u32>; 3],
    /// Empty, and left out, unless the page asked for it (the vectorscope is shown).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) vectorscope: Vec<u32>,
    pub(crate) millis: u128,
    pub(crate) lens_profile: Option<String>,
    /// The GPU's name, or why this preview was rendered on the CPU.
    pub(crate) gpu: Option<String>,
    pub(crate) cpu_reason: Option<String>,
    /// The effects that failed, so the picture lacks them.
    pub(crate) not_rendered: Vec<String>,
}

/// The mask the editor shows in red on the photo: its position, and whether
/// as an outline rather than a tint.
#[derive(serde::Deserialize)]
pub(crate) struct MaskShown {
    index: usize,
    outline: bool,
}

/// Preview JPEG with a JSON header: `[u32 LE header length][header JSON][JPEG]`.
#[tauri::command]
pub(crate) async fn preview(
    max_edge: usize,
    overrides: BTreeMap<String, serde_json::Value>,
    before: bool,
    clipping: bool,
    mask: Option<MaskShown>,
    vectorscope: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Response> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    let gpu = state.gpu.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let overrides: BTreeMap<String, Value> = overrides
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), to_value(v)?)))
            .collect();
        let mut guard = locked(&slot);
        let s = guard.as_mut().ok_or("no photo open")?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let gpu = gpu.get().copied().flatten();
        let p = s.preview_masked(
            max_edge,
            &overrides,
            before,
            clipping,
            lens,
            mask.map(|m| (m.index, m.outline)),
            gpu,
        );
        let meta = serde_json::to_vec(&PreviewMeta {
            width: p.width,
            height: p.height,
            histogram: p.histogram,
            vectorscope: if vectorscope == Some(true) {
                p.vectorscope
            } else {
                Vec::new()
            },
            millis: p.millis,
            lens_profile: p.lens_profile,
            gpu: p.gpu.as_ref().and_then(|g| g.as_ref().ok().cloned()),
            cpu_reason: p.gpu.and_then(Result::err),
            not_rendered: p.not_rendered,
        })?;
        let jpeg = p.jpeg?;
        let mut out = Vec::with_capacity(4 + meta.len() + jpeg.len());
        out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
        out.extend_from_slice(&meta);
        out.extend_from_slice(&jpeg);
        Ok(Response::new(out))
    })
    .await?
}

#[derive(Serialize)]
pub(crate) struct RegionMeta {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) full_width: usize,
    pub(crate) full_height: usize,
    pub(crate) millis: u128,
    /// As `PreviewMeta::not_rendered`.
    pub(crate) not_rendered: Vec<String>,
}

/// A reduced 1:1 crop with uncommitted slider changes, for the 100% view
/// while a slider moves (framed like `region`).
#[tauri::command]
pub(crate) async fn region_draft(
    cx: f64,
    cy: f64,
    width: usize,
    height: usize,
    overrides: BTreeMap<String, serde_json::Value>,
    state: tauri::State<'_, AppState>,
) -> Res<Response> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let overrides: BTreeMap<String, Value> = overrides
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), to_value(v)?)))
            .collect();
        let mut guard = locked(&slot);
        let s = guard.as_mut().ok_or("no photo open")?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let r = s.region_draft(cx, cy, width, height, &overrides, lens);
        framed_region(&r)
    })
    .await?
}

/// A region as the page reads it: the length of its JSON facts, the facts,
/// then the JPEG.
pub(crate) fn framed_region(r: &session::Region) -> Res<Response> {
    let meta = serde_json::to_vec(&RegionMeta {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        full_width: r.full_width,
        full_height: r.full_height,
        millis: r.millis,
        not_rendered: r.not_rendered.clone(),
    })?;
    let jpeg = r.jpeg.as_ref().map_err(Clone::clone)?;
    let mut out = Vec::with_capacity(4 + meta.len() + jpeg.len());
    out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend_from_slice(&meta);
    out.extend_from_slice(jpeg);
    Ok(Response::new(out))
}

/// 1:1 crop for the 100% view, framed like `preview`: `[u32 LE len][JSON][JPEG]`.
#[tauri::command]
pub(crate) async fn region(
    cx: f64,
    cy: f64,
    width: usize,
    height: usize,
    before: bool,
    clipping: bool,
    state: tauri::State<'_, AppState>,
) -> Res<Response> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = locked(&slot);
        let s = guard.as_mut().ok_or("no photo open")?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let r = s.region(cx, cy, width, height, before, clipping, lens);
        framed_region(&r)
    })
    .await?
}

/// Soft proofing: show the photo as it exports to `space` (an output space
/// id), with the colours beyond it marked when `warn`; `None` turns it off.
#[tauri::command(async)]
pub(crate) fn set_proof(
    space: Option<String>,
    warn: bool,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let proof = match space {
        Some(id) => Some((
            amb_color::space::OutputSpace::from_id(&id)
                .ok_or(format!("unknown colour space {id}"))?,
            warn,
        )),
        None => None,
    };
    *locked(&state.proof) = proof;
    if let Some(s) = state.session().as_mut() {
        s.set_proof(proof);
    }
    Ok(())
}

/// Peek at the negative: the preview shows the scan as it is (the conversion
/// off) while `on`. Nothing is saved and there is no undo step; the page asks
/// for a fresh preview afterwards.
#[tauri::command(async)]
pub(crate) fn set_peek_negative(on: bool, state: tauri::State<'_, AppState>) -> Res<()> {
    let mut guard = state.session();
    let s = guard.as_mut().ok_or("open a photo first")?;
    s.set_peek_negative(on);
    Ok(())
}
