// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI models behind subject, background and people masks (Settings →
//! AI models): list, install, choose, add your own, remove (`amb-ai`).

use crate::*;

/// The models folder, next to the settings.
pub(crate) fn models_dir(state: &AppState) -> Res<PathBuf> {
    state
        .config_path
        .lock()
        .ok()
        .and_then(|p| {
            p.as_ref()
                .and_then(|p| p.parent().map(|d| d.join("models")))
        })
        .or_else(amb_ai::default_dir)
        .ok_or_else(|| "no settings folder".to_string())
        .map_err(Into::into)
}

#[derive(Serialize)]
pub(crate) struct ModelsList {
    pub(crate) tasks: Vec<(&'static str, &'static str)>,
    pub(crate) models: Vec<amb_ai::ModelState>,
    pub(crate) folder: String,
    /// Where models run: "on the GPU (name)" or "on the CPU (why)".
    pub(crate) runs_on: String,
}

fn list(state: &AppState) -> Res<ModelsList> {
    let dir = models_dir(state)?;
    Ok(ModelsList {
        tasks: amb_ai::TASKS.to_vec(),
        models: amb_ai::list(&dir),
        folder: dir.display().to_string(),
        runs_on: amb_ai::runs_on(),
    })
}

/// A change of model changes how masks render: the next preview runs it.
fn forget_renders(state: &AppState) {
    if let Ok(mut slot) = state.session.lock() {
        if let Some(s) = slot.as_mut() {
            s.forget_renders();
        }
    }
}

#[tauri::command]
pub(crate) fn ai_models(state: tauri::State<'_, AppState>) -> Res<ModelsList> {
    list(&state)
}

/// Download a model; `model-progress` events say how far it is.
#[tauri::command]
pub(crate) async fn ai_model_install(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<ModelsList> {
    use tauri::Emitter;
    let dir = models_dir(&state)?;
    let shown = id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let last = std::sync::atomic::AtomicU64::new(u64::MAX);
        amb_ai::install(&dir, &id, &|done, total| {
            let pct = (done * 100).checked_div(total).unwrap_or(0);
            if last.swap(pct, std::sync::atomic::Ordering::Relaxed) != pct {
                let _ = app.emit(
                    "model-progress",
                    serde_json::json!({ "id": id, "percent": pct }),
                );
            }
        })
    })
    .await?
    .map_err(|e| format!("{shown}: {e}"))?;
    list(&state)
}

/// Is AI-free mode on? (`amb_presets::ai_free`, saved in the config folder.)
#[tauri::command]
pub(crate) fn ai_free_get() -> bool {
    amb_presets::ai_free::on()
}

/// Turn AI-free mode on or off: saved, used at once, and renders made with
/// the other setting are forgotten so the picture shows what it now holds.
#[tauri::command]
pub(crate) fn ai_free_set(on: bool, state: tauri::State<'_, AppState>) -> Res<bool> {
    amb_library::ai_free::save(on)?;
    amb_presets::ai_free::set(on);
    forget_renders(&state);
    Ok(on)
}

/// What the editor needs to switch AI controls off, all from the registry
/// (`data/tags.json`): the mode, and which mask and spot kinds use a model.
#[derive(Serialize)]
pub(crate) struct AiFreeInfo {
    pub(crate) on: bool,
    pub(crate) mask_kinds: Vec<String>,
    pub(crate) mask_subtypes: Vec<String>,
    pub(crate) spot_kinds: Vec<String>,
}

#[tauri::command]
pub(crate) fn ai_free_info() -> AiFreeInfo {
    let reg = amb_presets::registry::Registry::builtin();
    AiFreeInfo {
        on: amb_presets::ai_free::on(),
        mask_kinds: reg.ai_mask_kinds().to_vec(),
        mask_subtypes: reg.ai_mask_subtypes().to_vec(),
        spot_kinds: reg.ai_spot_kinds().to_vec(),
    }
}

/// Will `path` carry AI marks (`amb_ops::ai_label`)? The open photo's
/// edit as it is now (saved or not), any other photo's sidecar. Its
/// `left_out` is what AI-free mode leaves out of the picture and exports.
#[tauri::command(async)]
pub(crate) fn ai_label(
    path: String,
    state: tauri::State<'_, AppState>,
) -> amb_ops::ai_label::AiLabel {
    let guard = state.session.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref().filter(|s| s.path == Path::new(&path)) {
        Some(s) => amb_ops::ai_label::check(s.state.settings()),
        None => amb_ops::ai_label::check_photo(Path::new(&path)),
    }
}

#[tauri::command]
pub(crate) fn ai_model_use(id: String, state: tauri::State<'_, AppState>) -> Res<ModelsList> {
    amb_ai::choose(&models_dir(&state)?, &id)?;
    forget_renders(&state);
    list(&state)
}

#[tauri::command]
pub(crate) fn ai_model_remove(id: String, state: tauri::State<'_, AppState>) -> Res<ModelsList> {
    amb_ai::remove(&models_dir(&state)?, &id)?;
    forget_renders(&state);
    list(&state)
}

#[tauri::command]
pub(crate) async fn pick_model_file(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Your own model (ONNX)")
        .add_filter("ONNX model", &["onnx"])
        .blocking_pick_file()
        .and_then(|f| f.into_path().ok())
        .map(|p| p.display().to_string())
}

/// Add the user's own model (checked that it runs first).
#[tauri::command]
pub(crate) async fn ai_model_add(
    file: String,
    model: serde_json::Value,
    state: tauri::State<'_, AppState>,
) -> Res<ModelsList> {
    let dir = models_dir(&state)?;
    let m: amb_ai::CustomModel = serde_json::from_value(model)?;
    tauri::async_runtime::spawn_blocking(move || amb_ai::add_custom(&dir, Path::new(&file), m))
        .await??;
    list(&state)
}

/// What a smart search found: the photos, best first, with their scores.
#[derive(Serialize)]
pub(crate) struct SmartFound {
    found: Vec<(String, f32)>,
    model: String,
    indexed: usize,
}

/// The loaded search model, kept between searches (loading takes a second).
static SEARCH_MODEL: std::sync::Mutex<Option<std::sync::Arc<amb_ai::search::Embedder>>> =
    std::sync::Mutex::new(None);

/// The chosen search model, loaded once; `what` needs it (for the note
/// when it isn't installed).
pub(crate) fn search_model(
    dir: &Path,
    what: &str,
) -> Result<std::sync::Arc<amb_ai::search::Embedder>, String> {
    let spec = amb_ai::chosen(dir, "search")?;
    if !amb_ai::list(dir)
        .iter()
        .any(|m| m.spec.id == spec.id && m.installed)
    {
        return Err(format!(
            "{what} needs a search model: Settings → AI models → Search."
        ));
    }
    let mut slot = SEARCH_MODEL.lock().map_err(|e| e.to_string())?;
    Ok(match slot.as_ref().filter(|m| m.spec.id == spec.id) {
        Some(m) => m.clone(),
        None => {
            let m = std::sync::Arc::new(amb_ai::search::Embedder::load(dir, &spec)?);
            *slot = Some(m.clone());
            m
        }
    })
}

/// Smart search over `paths`: by `query`'s words, or for photos `like` one of
/// them, with the chosen search model. Photos not indexed yet are indexed
/// first ("smart-progress" tells how far), and kept in the catalogue.
#[tauri::command]
pub(crate) async fn smart_search(
    paths: Vec<String>,
    query: Option<String>,
    like: Option<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<SmartFound> {
    let dir = models_dir(state.inner())?;
    tauri::async_runtime::spawn_blocking(move || {
        let model = search_model(&dir, "Smart search")?;
        let spec = model.spec.clone();
        let cat = folder::catalog();
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let embed = |px: &amb_library::search::Pixels| model.image(&px.0, px.1, px.2);
        let indexed = amb_library::search::index(cat, &spec.id, &photos, &embed, &|done, total| {
            let _ = tauri::Emitter::emit(&app, "smart-progress", [done, total]);
        });
        let target = match (&like, &query) {
            (Some(l), _) => cat
                .vectors(&spec.id, &[PathBuf::from(l)])
                .pop()
                .flatten()
                .ok_or("couldn't read that photo")?,
            (None, Some(q)) => model.text(q)?,
            (None, None) => return Err("nothing to search for".into()),
        };
        let others: Vec<PathBuf> = photos
            .into_iter()
            .filter(|p| like.as_deref() != Some(p.to_string_lossy().as_ref()))
            .collect();
        let found = amb_library::search::rank(cat, &spec.id, &others, &target)
            .into_iter()
            .map(|(p, s)| (p.display().to_string(), s))
            .collect();
        Ok(SmartFound {
            found,
            model: spec.name,
            indexed,
        })
    })
    .await?
}
