// SPDX-License-Identifier: GPL-3.0-or-later
//! Develop presets, size presets, mask effects, LUTs, Auto, Match look and Surprise me.

use crate::*;
use commands::select::long_job_on;

/// Pick reference photos for Match look.
#[tauri::command]
pub(crate) async fn pick_references(app: tauri::AppHandle) -> Vec<String> {
    app.dialog()
        .file()
        .set_title("Reference photos: the look to match")
        .add_filter("Photos", &folder::photo_extensions())
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
        .collect()
}

#[derive(Serialize)]
pub(crate) struct MatchLine {
    pub(crate) name: String,
    pub(crate) label: String,
    pub(crate) before: String,
    pub(crate) after: String,
}

/// What Match look proposes: the commands, the same as readable lines,
/// and how close it gets.
#[derive(Serialize)]
pub(crate) struct MatchProposal {
    pub(crate) commands: Vec<Command>,
    pub(crate) lines: Vec<MatchLine>,
    pub(crate) before: f64,
    pub(crate) after: f64,
    pub(crate) renders: usize,
    /// Why each setting moved (the "Why these changes" card).
    pub(crate) reasons: Vec<amb_engine::matching::Reason>,
}

/// What Auto proposes: the commands, and why each setting moved.
#[derive(Serialize)]
pub(crate) struct AutoProposal {
    pub(crate) commands: Vec<Command>,
    pub(crate) reasons: Vec<amb_engine::matching::Reason>,
}

/// Auto for the open photo: the commands for its tone and/or white balance,
/// with the reasons for them.
#[tauri::command]
pub(crate) async fn auto_settings(
    tone: bool,
    white: bool,
    state: tauri::State<'_, AppState>,
) -> Res<AutoProposal> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let result = long_job_on(
            &slot,
            |s| s.developed_work(lens),
            |w| Ok(w.auto(tone, white)),
            |_, _, result| Ok(result),
        )?;
        Ok(AutoProposal {
            commands: amb_library::look::commands(&result.changes),
            reasons: result.reasons,
        })
    })
    .await?
}

/// Find the settings that make the open photo look like `references`.
#[tauri::command]
pub(crate) async fn match_look(
    references: Vec<String>,
    parts: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Res<MatchProposal> {
    use amb_engine::matching::Part;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let parts = parts
            .iter()
            .map(|p| Part::parse(p).ok_or_else(|| format!("unknown part {p:?}")))
            .collect::<Result<Vec<_>, _>>()?;
        let paths: Vec<&Path> = references.iter().map(Path::new).collect();
        let target = amb_library::look::target_look(&paths)?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let opts = amb_engine::matching::MatchOptions {
            parts,
            ..Default::default()
        };
        let (result, current, shot) = long_job_on(
            &slot,
            |s| s.developed_work(lens),
            |w| Ok(w.match_look(&target, &opts)),
            |s, w, result| Ok((result, w.work.settings.clone(), s.info())),
        )?;
        let catalog = amb_protocol::catalog::Catalog::builtin();
        let registry = amb_presets::registry::Registry::builtin();
        let lines = result
            .changes
            .iter()
            .filter(|(name, _)| name != "WhiteBalance")
            .map(|(name, v)| {
                // Unset white balance is the camera's.
                let as_shot = match name.as_str() {
                    "Temperature" => Some(shot.as_shot_temperature.round()),
                    "Tint" => Some(shot.as_shot_tint.round()),
                    _ => None,
                };
                let old = current.get(name).cloned().or_else(|| {
                    as_shot
                        .or_else(|| registry.numeric_default(name))
                        .map(Value::Number)
                });
                MatchLine {
                    name: name.clone(),
                    label: catalog
                        .text(name)
                        .map_or_else(|| name.clone(), |t| t.label.clone()),
                    before: amb_protocol::convert::display(name, old.as_ref()),
                    after: amb_protocol::convert::display(name, Some(v)),
                }
            })
            .collect();
        Ok(MatchProposal {
            commands: amb_library::look::commands(&result.changes),
            lines,
            before: result.before,
            after: result.after,
            renders: result.evaluations,
            reasons: result.reasons,
        })
    })
    .await?
}

/// The presets starred as favourites (paths).
#[tauri::command]
pub(crate) fn preset_favourites(state: tauri::State<'_, AppState>) -> Res<Vec<String>> {
    state.prefs(|p| p.preset_favourites.clone())
}

/// Star or unstar a preset.
#[tauri::command]
pub(crate) fn set_preset_favourite(
    path: String,
    on: bool,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    state.change_prefs(|p| {
        let list = &mut p.preset_favourites;
        list.retain(|p| *p != path);
        if on {
            list.push(path);
        }
    })
}

#[derive(Serialize)]
pub(crate) struct HiddenPresets {
    pub(crate) presets: Vec<String>,
    pub(crate) groups: Vec<String>,
}

/// The presets and groups the user hid.
#[tauri::command]
pub(crate) fn preset_hidden(state: tauri::State<'_, AppState>) -> Res<HiddenPresets> {
    state.prefs(|p| HiddenPresets {
        presets: p.preset_hidden.clone(),
        groups: p.preset_hidden_groups.clone(),
    })
}

/// Hide or unhide one preset.
#[tauri::command]
pub(crate) fn set_preset_hidden(
    path: String,
    on: bool,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    state.change_prefs(|p| {
        p.preset_hidden.retain(|x| *x != path);
        if on {
            p.preset_hidden.push(path);
        }
    })
}

/// Hide or unhide a whole group.
#[tauri::command]
pub(crate) fn set_preset_group_hidden(
    group: String,
    on: bool,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    state.change_prefs(|p| {
        p.preset_hidden_groups.retain(|x| *x != group);
        if on {
            p.preset_hidden_groups.push(group);
        }
    })
}

/// Bring every hidden preset and group back.
#[tauri::command]
pub(crate) fn unhide_all_presets(state: tauri::State<'_, AppState>) -> Res<()> {
    state.change_prefs(|p| {
        p.preset_hidden.clear();
        p.preset_hidden_groups.clear();
    })
}

/// Move a preset saved in the app to the trash. Refused for anything outside
/// the app's own presets folder: other folders' files belong to other programs.
#[tauri::command]
pub(crate) fn delete_preset(path: String, state: tauri::State<'_, AppState>) -> Res<()> {
    let file = PathBuf::from(&path);
    let own = own_presets_dir(state.inner());
    if !own.is_some_and(|o| preset_files::preset_deletable(&file, &o)) {
        return Err("Only presets saved in Ambrotype can be deleted here. Hide it instead.".into());
    }
    let real = std::fs::canonicalize(&file)?;
    amb_library::files::trash_files(&[real])?;
    state.change_prefs(|p| {
        p.preset_favourites.retain(|x| *x != path);
        p.preset_hidden.retain(|x| *x != path);
    })
}

#[derive(Serialize)]
pub(crate) struct MaskEffects {
    pub(crate) builtin: Vec<MaskEffect>,
    pub(crate) mine: Vec<MaskEffect>,
}

/// The built-in mask effects and the user's.
#[tauri::command]
pub(crate) fn mask_effects(state: tauri::State<'_, AppState>) -> Res<MaskEffects> {
    #[derive(Deserialize)]
    struct File {
        effects: Vec<MaskEffect>,
    }
    let file: File = serde_json::from_str(BUILTIN_MASK_EFFECTS)?;
    Ok(MaskEffects {
        builtin: file.effects,
        mine: state.prefs(|p| p.mask_effects.clone())?,
    })
}

/// Save (or replace) one of the user's mask effects.
#[tauri::command]
pub(crate) fn save_mask_effect(
    name: String,
    values: BTreeMap<String, f64>,
    state: tauri::State<'_, AppState>,
) -> Res<MaskEffects> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("give the effect a name".into());
    }
    let values: BTreeMap<String, f64> = values
        .into_iter()
        .filter(|(k, v)| v.is_finite() && amb_presets::masks::local_slider(k).is_some())
        .collect();
    state.change_prefs(|p| {
        let list = &mut p.mask_effects;
        list.retain(|e| e.name != name);
        list.push(MaskEffect { name, values });
        list.sort_by_key(|e| e.name.to_lowercase());
    })?;
    mask_effects(state)
}

#[tauri::command]
pub(crate) fn delete_mask_effect(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Res<MaskEffects> {
    state.change_prefs(|p| p.mask_effects.retain(|e| e.name != name))?;
    mask_effects(state)
}

#[tauri::command]
pub(crate) async fn presets(state: tauri::State<'_, AppState>) -> Res<Vec<PresetEntry>> {
    let dirs = preset_folders(state.inner())?;
    let own = own_presets_dir(state.inner());
    tauri::async_runtime::spawn_blocking(move || preset_files::scan_presets(&dirs, own.as_deref()))
        .await
        .map_err(Into::into)
}

/// The folders presets are read from: the ones added, and the app's own
/// ("Save as preset…") when it exists.
fn preset_folders(state: &AppState) -> Res<Vec<PathBuf>> {
    let mut dirs = locked(&state.preset_dirs).clone();
    if let Some(own) = own_presets_dir(state).filter(|d| d.is_dir() && !dirs.contains(d)) {
        dirs.push(own);
    }
    Ok(dirs)
}

pub(crate) fn own_presets_dir(state: &AppState) -> Option<PathBuf> {
    let path = locked(&state.config_path);
    Some(path.as_ref()?.parent()?.join("presets"))
}

/// Save the open photo's edit as a preset (crop, masks and geometry left
/// out) in the app's presets folder; returns the presets list.
#[tauri::command]
pub(crate) async fn save_preset(
    name: String,
    group: String,
    replace: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<PresetEntry>> {
    let dir = own_presets_dir(state.inner()).ok_or("the settings folder isn't available")?;
    let settings = {
        let guard = state.session();
        guard
            .as_ref()
            .ok_or("open a photo first")?
            .state
            .settings()
            .clone()
    };
    tauri::async_runtime::spawn_blocking(move || {
        preset_files::save_preset(&dir, &name, &group, &settings, true, replace == Some(true))
    })
    .await??;
    presets(state).await
}

/// What a pasted Fujifilm-style recipe became.
#[derive(serde::Serialize)]
pub(crate) struct FujiPreset {
    name: String,
    sensor: String,
    notes: Vec<String>,
    path: String,
    presets: Vec<PresetEntry>,
}

/// A pasted Fujifilm-style recipe, recreated through the Film recipe plugin
/// and saved as a preset in the "Fuji" group (`amb_plugin::fuji`). `sensor`
/// is used when the recipe doesn't name one.
#[tauri::command]
pub(crate) async fn fuji_recipe(
    text: String,
    sensor: Option<String>,
    name: String,
    state: tauri::State<'_, AppState>,
) -> Res<FujiPreset> {
    let dir = own_presets_dir(state.inner()).ok_or("the settings folder isn't available")?;
    let (name, sensor, notes, path) = tauri::async_runtime::spawn_blocking(move || {
        let sensor = sensor
            .as_deref()
            .and_then(amb_plugin::fuji::Sensor::from_name);
        let made = amb_plugin::fuji::recreate(&text, sensor)?;
        let name = Some(name.trim().to_string())
            .filter(|n| !n.is_empty())
            .or(made.recipe.name.clone())
            .unwrap_or_else(|| "Fuji recipe".into());
        let path = preset_files::save_preset(&dir, &name, "Fuji", &made.settings, true, true)?;
        Ok::<_, String>((
            name,
            made.recipe.sensor.name().to_string(),
            made.recipe.notes,
            path.display().to_string(),
        ))
    })
    .await??;
    Ok(FujiPreset {
        name,
        sensor,
        notes,
        path,
        presets: presets(state).await?,
    })
}

/// "Save to…": the preset into a folder the user picks (a synced folder, to
/// have it on every computer), which joins the preset folders. `None` when
/// they cancel.
#[tauri::command]
pub(crate) async fn save_preset_to(
    app: tauri::AppHandle,
    name: String,
    group: String,
    dir: Option<String>,
    replace: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Option<Vec<PresetEntry>>> {
    let settings = {
        let guard = state.session();
        guard
            .as_ref()
            .ok_or("open a photo first")?
            .state
            .settings()
            .clone()
    };
    // A UI test saves into its own folder without asking.
    let folder = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join("presets"))
    } else {
        let mut dialog = app.dialog().file().set_title("Save the preset in…");
        if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
            dialog = dialog.set_directory(d);
        }
        dialog
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    };
    let Some(folder) = folder else {
        return Ok(None);
    };
    let target = folder.clone();
    tauri::async_runtime::spawn_blocking(move || {
        preset_files::save_preset(
            &target,
            &name,
            &group,
            &settings,
            false,
            replace == Some(true),
        )
    })
    .await??;
    // Listed from now on, unless a preset folder already holds it. The
    // settings path is read first: save_config takes it before preset_dirs,
    // so taking it while holding preset_dirs could deadlock.
    let own = own_presets_dir(state.inner());
    {
        let mut dirs = locked(&state.preset_dirs);
        if !dirs.iter().chain(own.iter()).any(|d| folder.starts_with(d)) {
            dirs.push(folder);
        }
    }
    save_config(state.inner())?;
    presets(state).await.map(Some)
}

/// Offer a preset to the hub: GitHub opens with it filled in as a new file
/// (a pull request), or, when it's too big for a link, on the hub's upload
/// page with the file shown in its folder to drag there. Returns which.
#[tauri::command]
pub(crate) fn preset_submit(
    app: tauri::AppHandle,
    path: String,
    name: String,
    state: tauri::State<'_, AppState>,
) -> Res<&'static str> {
    use tauri_plugin_opener::OpenerExt;
    let folders = preset_folders(state.inner())?;
    let text = preset_files::submittable_preset(Path::new(&path), &folders)?;
    let index = crate::commands::hub::hub_index(state.inner());
    match crate::hub::submit_preset_url(&index, &name, &text)? {
        Ok(url) => {
            app.opener().open_url(url, None::<&str>)?;
            Ok("link")
        }
        Err(upload) => {
            app.opener().open_url(upload, None::<&str>)?;
            let _ = app.opener().reveal_item_in_dir(&path);
            Ok("upload")
        }
    }
}

/// Show a file (a preset, a photo) in the system's file manager.
#[tauri::command]
pub(crate) fn reveal_file(app: tauri::AppHandle, path: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().reveal_item_in_dir(&path).map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn add_preset_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<PresetEntry>> {
    if let Some(dir) = app
        .dialog()
        .file()
        .set_title("Add a preset folder")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
    {
        {
            let mut dirs = locked(&state.preset_dirs);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        save_config(state.inner())?;
    }
    presets(state).await
}

/// Built-in size presets followed by the user's.
#[tauri::command]
pub(crate) fn size_presets(state: tauri::State<'_, AppState>) -> Res<Vec<SizePreset>> {
    state.prefs(|p| sizes::all(&p.size_presets))
}

/// Add a user size preset (or a clone of a built-in), or update one.
#[tauri::command]
pub(crate) fn save_size_preset(
    preset: SizePreset,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<SizePreset>> {
    state.change_prefs(|p| sizes::upsert(&mut p.size_presets, &preset))??;
    size_presets(state)
}

#[tauri::command]
pub(crate) fn delete_size_preset(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<SizePreset>> {
    state.change_prefs(|p| sizes::remove(&mut p.size_presets, &id))??;
    size_presets(state)
}

/// Where the user keeps `.cube` files for the LUT menu.
pub(crate) fn luts_dir(state: &AppState) -> Option<PathBuf> {
    let path = locked(&state.config_path);
    Some(path.as_ref()?.parent()?.join("luts"))
}

#[derive(Serialize)]
pub(crate) struct LutEntry {
    pub(crate) name: String,
    pub(crate) path: String,
}

/// The `.cube` files in the LUT folder (and its subfolders), by name.
#[tauri::command]
pub(crate) fn luts_list(state: tauri::State<'_, AppState>) -> Vec<LutEntry> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<LutEntry>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 3 {
                walk(&p, depth + 1, out);
            } else if p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("cube"))
            {
                out.push(LutEntry {
                    name: p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    path: p.display().to_string(),
                });
            }
        }
    }
    let mut out = Vec::new();
    if let Some(dir) = luts_dir(&state) {
        walk(&dir, 0, &mut out);
    }
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

/// Pick a `.cube` file anywhere.
#[tauri::command]
pub(crate) async fn pick_lut(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose a LUT")
        .add_filter("LUT (.cube)", &["cube", "CUBE"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// Open the LUT folder (made if missing), to drop `.cube` files in.
#[tauri::command]
pub(crate) fn open_luts_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let dir = luts_dir(&state).ok_or("the LUT folder isn't available")?;
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .map_err(Into::into)
}

/// Run the same edit commands on several photos (a preset on the whole
/// folder): the open one through its session (one undo step), the others
/// into their sidecars.
#[tauri::command]
pub(crate) async fn apply_to_photos(
    paths: Vec<String>,
    commands: Vec<Command>,
    label: String,
    ai_ok: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<RollSync> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let open = library::open_state(&slot);
        let jobs: Vec<_> = paths
            .iter()
            .map(|p| (Path::new(p), &commands[..]))
            .collect();
        library::ask_first_ai(ai_ok, open.as_ref().map(|(p, s)| (p.as_path(), s)), &jobs)?;
        let mut out = RollSync {
            changed: Vec::new(),
            errors: Vec::new(),
            state: None,
            scenes: 0,
            odd: 0,
        };
        for path in &paths {
            // The lock is for the open photo only; other sidecars are written without it.
            let open = {
                let mut guard = locked(&slot);
                guard
                    .as_mut()
                    .filter(|s| s.path == Path::new(path))
                    .map(|s| {
                        s.execute_asking(&commands, Some(&label), ai_ok.unwrap_or(false))
                            .map(|_| out.state = Some(s.state_info()))
                    })
            };
            let result = match open {
                Some(r) => r,
                None => library::paste_to_file(Path::new(path), &commands),
            };
            match result {
                Ok(()) => out.changed.push(path.clone()),
                Err(e) => out.errors.push(format!("{path}: {e}")),
            }
        }
        Ok(out)
    })
    .await?
}

#[derive(Serialize)]
pub(crate) struct Variant {
    pub(crate) seed: u64,
    pub(crate) commands: Vec<Command>,
    /// A small preview, as a `data:` URL.
    pub(crate) image: String,
}

/// Small previews of the open photo with each preset in `paths` applied
/// (at `amount`), as `data:` URLs; `None` for a preset that can't be read.
/// Nothing is applied.
#[tauri::command]
pub(crate) async fn preset_thumbnails(
    paths: Vec<String>,
    amount: f64,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<Option<String>>> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        // Under the lock: the edits and what each preview needs; the renders run without it.
        let jobs: Vec<Option<_>> = {
            let mut guard = locked(&slot);
            let s = guard.as_mut().ok_or("open a photo first")?;
            paths
                .iter()
                .take(64)
                .map(|path| {
                    let commands = [Command::ApplyPreset {
                        path: path.clone(),
                        amount,
                        include_groups: None,
                        exclude_groups: None,
                    }];
                    let mut trial = s.state.clone();
                    trial.execute_all(&commands).ok()?;
                    let overrides: BTreeMap<String, Value> = trial
                        .settings()
                        .iter()
                        .filter(|(k, v)| s.state.settings().get(*k) != Some(*v))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    Some(s.preview_job(160, &overrides, false, false, lens, None))
                })
                .collect()
        };
        Ok(jobs
            .into_iter()
            .map(|job| {
                let p = job?.render(None);
                Some(format!(
                    "data:image/jpeg;base64,{}",
                    plugins::base64(&p.jpeg)
                ))
            })
            .collect())
    })
    .await?
}

/// Surprise me: `count` random looks from the built-in Random look plugin
/// (seeds `seed`, `seed + 1`, ...), each with a small preview of the photo
/// in it. Nothing is applied.
#[tauri::command]
pub(crate) async fn surprise(
    seed: u64,
    count: usize,
    params: serde_json::Map<String, serde_json::Value>,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<Variant>> {
    let plugin = plugins::find(plugins_dir(state.inner()).as_deref(), "random-look")?;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        // The plugin runs without the lock: only its contexts are made under it.
        let (path, contexts) = {
            let mut guard = locked(&slot);
            let s = guard.as_mut().ok_or("open a photo first")?;
            let contexts: Vec<_> = (0..count.min(12) as u64)
                .map(|i| {
                    let seed = seed.wrapping_add(i);
                    (seed, s.plugin_context(&plugin.manifest.permissions, seed))
                })
                .collect();
            (s.path.display().to_string(), contexts)
        };
        let looks = contexts
            .into_iter()
            .map(|(seed, ctx)| Ok((seed, plugin.run(&ctx, &params)?.commands)))
            .collect::<Res<Vec<_>>>()?;
        // Locked again for the trial edits and what each preview needs; the renders run without it.
        let jobs = {
            let mut guard = locked(&slot);
            let s = guard.as_mut().ok_or("open a photo first")?;
            s.ensure_open(&path)?;
            looks
                .into_iter()
                .map(|(seed, commands)| {
                    // The look on a copy of the edit, shown as overrides.
                    let mut trial = s.state.clone();
                    trial.execute_all(&commands)?;
                    let overrides: BTreeMap<String, Value> = trial
                        .settings()
                        .iter()
                        .filter(|(k, v)| s.state.settings().get(*k) != Some(*v))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    let job = s.preview_job(240, &overrides, false, false, lens, None);
                    Ok((seed, commands, job))
                })
                .collect::<Res<Vec<_>>>()?
        };
        Ok(jobs
            .into_iter()
            .map(|(seed, commands, job)| {
                let p = job.render(None);
                Variant {
                    seed,
                    commands,
                    image: format!("data:image/jpeg;base64,{}", plugins::base64(&p.jpeg)),
                }
            })
            .collect())
    })
    .await?
}
