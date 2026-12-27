// SPDX-License-Identifier: GPL-3.0-or-later
//! Work on many photos: duplicates, bursts, sync, export, merges, contact sheets, conversion.

use crate::*;

/// Photos among `paths` that are the same file, alike, or one burst
/// (`amb_library::duplicates`), best first in each group. Progress goes to
/// the page as "duplicates-progress" ([done, total]).
#[tauri::command]
pub(crate) async fn library_find_duplicates(
    paths: Vec<String>,
    burst_seconds: f64,
    max_bits: u32,
    app: tauri::AppHandle,
) -> Res<Vec<amb_library::duplicates::Group>> {
    let run = jobs::DUPLICATES.start()?;
    let cache = app
        .path()
        .app_cache_dir()
        .ok()
        .map(|d| d.join("thumbnails"));
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        // The camera's preview, or the thumbnail the library shows.
        let thumb = |p: &Path| {
            amb_engine::raw::embedded_thumbnail(p, 256)
                .ok()
                .flatten()
                .or_else(|| {
                    let jpeg = folder::thumbnail(p, 256, cache.as_deref()).ok()?;
                    amb_library::duplicates::decode_jpeg(&jpeg)
                })
        };
        let progress = crate::progress::throttled(&app, "duplicates-progress");
        let options = amb_library::duplicates::Options {
            burst_seconds,
            max_bits: max_bits.min(20),
            stop: Some(jobs::DUPLICATES.stop_flag()),
        };
        let groups =
            amb_library::duplicates::find(folder::catalog(), &photos, options, &thumb, &progress);
        jobs::DUPLICATES.stopped()?;
        Ok(groups)
    })
    .await?
}

/// Best in each burst: the bursts among `paths` (photos from one camera
/// each within `burst_seconds` of the one before), each ranked by focus and
/// open eyes (amb_ops::burst), best first ("bursts-progress").
#[tauri::command]
pub(crate) async fn library_best_in_bursts(
    paths: Vec<String>,
    burst_seconds: f64,
    app: tauri::AppHandle,
) -> Res<amb_ops::burst::Bursts> {
    let run = jobs::BURSTS.start()?;
    let cache = app
        .path()
        .app_cache_dir()
        .ok()
        .map(|d| d.join("thumbnails"));
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let thumb = |p: &Path, edge: u32| {
            amb_engine::raw::embedded_thumbnail(p, edge)
                .ok()
                .flatten()
                .or_else(|| {
                    let jpeg = folder::thumbnail(p, edge, cache.as_deref()).ok()?;
                    amb_library::duplicates::decode_jpeg(&jpeg)
                })
        };
        let progress = crate::progress::throttled(&app, "bursts-progress");
        let found = amb_ops::burst::best_in_bursts_stoppable(
            folder::catalog(),
            &photos,
            burst_seconds,
            Some(jobs::BURSTS.stop_flag()),
            &thumb,
            &progress,
        );
        jobs::BURSTS.stopped()?;
        Ok(found)
    })
    .await?
}

/// Clean up (library → Organise): the photos among `paths` that may go,
/// each with why (amb_ops::cleanup). `skip` names tests to leave out.
#[tauri::command]
pub(crate) async fn library_cleanup(
    paths: Vec<String>,
    skip: Vec<String>,
    app: tauri::AppHandle,
) -> Res<Vec<amb_ops::cleanup::Suspect>> {
    let run = jobs::CLEANUP.start()?;
    let cache = app
        .path()
        .app_cache_dir()
        .ok()
        .map(|d| d.join("thumbnails"));
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let thumb = |p: &Path, edge: u32| {
            amb_engine::raw::embedded_thumbnail(p, edge)
                .ok()
                .flatten()
                .or_else(|| {
                    let jpeg = folder::thumbnail(p, edge, cache.as_deref()).ok()?;
                    amb_library::duplicates::decode_jpeg(&jpeg)
                })
        };
        let on = |t: &str| !skip.iter().any(|s| s == t);
        let options = amb_ops::cleanup::Options {
            duplicates: on("dupes"),
            burst_seconds: if on("bursts") { 2.0 } else { 0.0 },
            blurry: on("blurry"),
            eyes: on("eyes"),
            exposure: on("exposure"),
            rejected: on("rejected"),
            stop: Some(jobs::CLEANUP.stop_flag()),
            ..Default::default()
        };
        let progress = crate::progress::throttled(&app, "cleanup-progress");
        let found = amb_ops::cleanup::find(
            folder::catalog(),
            &photos,
            options,
            &|p| thumb(p, 256),
            &|p| thumb(p, 1280),
            &progress,
        );
        jobs::CLEANUP.stopped()?;
        Ok(found)
    })
    .await?
}

#[derive(Serialize)]
pub(crate) struct RollSync {
    pub(crate) changed: Vec<String>,
    pub(crate) errors: Vec<String>,
    pub(crate) state: Option<session::StateInfo>,
    /// How many scenes the roll had, and how many frames kept their own.
    pub(crate) scenes: usize,
    pub(crate) odd: usize,
}

/// Give a roll of negatives one conversion: each frame is analysed, and
/// its scene's baseline (the median, or a chosen frame) is stored on it
/// with Auto off; odd frames keep their own (`amb_ops::negative::roll`).
#[tauri::command]
pub(crate) async fn negative_sync(
    paths: Vec<String>,
    options: Option<amb_ops::negative::RollOptions>,
    state: tauri::State<'_, AppState>,
) -> Res<RollSync> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let photos: Vec<&Path> = paths.iter().map(Path::new).collect();
        // A frame that can't be analysed is left out of the roll and listed.
        let mut errors = Vec::new();
        let (mut ok_paths, mut frames) = (Vec::new(), Vec::new());
        let mut options = options.unwrap_or_default();
        let baseline = options.baseline;
        for (i, (path, a)) in paths
            .iter()
            .zip(amb_ops::negative::analyze_each(&photos))
            .enumerate()
        {
            match a {
                Ok(a) => {
                    if baseline == Some(i) {
                        options.baseline = Some(frames.len());
                    }
                    ok_paths.push(path);
                    frames.push(a);
                }
                Err(e) => errors.push(e),
            }
        }
        if baseline.is_some_and(|b| !ok_paths.iter().any(|p| **p == paths[b])) {
            options.baseline = None;
        }
        let plan = amb_ops::negative::roll(&frames, &options);
        let mut out = RollSync {
            changed: Vec::new(),
            errors,
            state: None,
            scenes: plan.iter().map(|f| f.scene + 1).max().unwrap_or(0),
            odd: plan.iter().filter(|f| f.odd).count(),
        };
        for (path, frame) in ok_paths.into_iter().zip(&plan) {
            let cmds = amb_ops::negative::commands(&frame.settings);
            let mut now = None;
            let result = library::open_or_file(
                &slot,
                Path::new(path),
                |s| {
                    s.execute(&cmds, Some("sync negative roll"))
                        .map(|_| out.state = Some(s.state_info()))
                },
                || library::paste_to_file(Path::new(path), &cmds),
                |s| now = Some(s.state_info()),
            );
            out.state = now.or(out.state.take());
            match result {
                Ok(()) => out.changed.push(path.clone()),
                Err(e) => out.errors.push(e),
            }
        }
        Ok(out)
    })
    .await?
}

/// The setting groups "Paste settings" offers.
#[tauri::command]
pub(crate) fn paste_groups() -> Vec<library::Group> {
    library::paste_groups()
}

#[derive(Serialize)]
pub(crate) struct Pasted {
    pub(crate) pasted: usize,
    pub(crate) errors: Vec<String>,
    /// The open photo's new state, when it was one of the targets.
    pub(crate) state: Option<session::StateInfo>,
}

/// Give `targets` the settings of `source` in `groups` (Lightroom's Sync).
/// The open photo gets them as one undo step; the others in their sidecars.
#[tauri::command]
pub(crate) async fn paste_settings(
    source: String,
    targets: Vec<String>,
    groups: Vec<String>,
    ai_ok: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Res<Pasted> {
    let slot = state.session.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // The source's edit as it is now (the open photo's unsaved edits too).
        save_open_edits(&slot)?;
        let source_xmp = session::sidecar_path(Path::new(&source));
        let cmds = library::paste_commands(&source_xmp, &groups);
        let open = library::open_state(&slot);
        let jobs: Vec<_> = targets
            .iter()
            .filter(|t| **t != source)
            .map(|t| (Path::new(t), &cmds[..]))
            .collect();
        library::ask_first_ai(ai_ok, open.as_ref().map(|(p, s)| (p.as_path(), s)), &jobs)?;
        let mut out = Pasted {
            pasted: 0,
            errors: Vec::new(),
            state: None,
        };
        for target in targets.iter().filter(|t| **t != source) {
            let mut now = None;
            let result = library::open_or_file(
                &slot,
                Path::new(target),
                |s| {
                    s.execute_asking(&cmds, Some("paste settings"), true)
                        .map(|_| out.state = Some(s.state_info()))
                },
                || library::paste_to_file(Path::new(target), &cmds),
                |s| now = Some(s.state_info()),
            );
            out.state = now.or(out.state.take());
            match result {
                Ok(()) => out.pasted += 1,
                Err(e) => out.errors.push(e),
            }
        }
        Ok(out)
    })
    .await?
}

#[derive(Clone, Serialize)]
pub(crate) struct LibraryProgress {
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) name: String,
}

/// Export many photos with the same export choices, each with its own edit,
/// rating and keywords, into a folder the user picks. One failure doesn't
/// stop the rest.
#[tauri::command]
pub(crate) async fn export_photos(
    app: tauri::AppHandle,
    paths: Vec<String>,
    options: ExportOptions,
    dir: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Res<Option<library::ExportedMany>> {
    let mut dialog = app.dialog().file();
    // Where the last export went.
    if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
        dialog = dialog.set_directory(d);
    }
    let Some(dir) = dialog
        .set_title("Export the selected photos to…")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let run = jobs::EXPORT.start()?;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        save_open_edits(&slot)?;
        let settings = export_settings(&options)?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let template = options
            .name_template
            .as_deref()
            .filter(|t| !t.trim().is_empty());
        if let Some(t) = template {
            amb_library::import::check_template(t)?;
        }
        let out = library::export_many(
            &paths,
            &dir,
            template,
            &settings,
            options.include_tags,
            lens,
            &mut crate::progress::throttled_named(&app, "library-progress"),
        );
        Ok(Some(out))
    })
    .await?
}

/// Photo Merge > HDR: merge the photos into a DNG next to them, and with
/// `auto_tone` give it the built-in Auto tone (saved to its sidecar).
#[tauri::command]
pub(crate) async fn merge_hdr(
    paths: Vec<String>,
    align: bool,
    deghost: String,
    auto_tone: bool,
) -> Res<amb_ops::merge::HdrReport> {
    use amb_ops::merge::{self, Deghost, HdrOptions};
    tauri::async_runtime::spawn_blocking(move || {
        let opts = HdrOptions {
            align,
            deghost: Deghost::parse(&deghost).ok_or("unknown deghost level")?,
        };
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let report = merge::hdr(&photos, &opts, None)?;
        if auto_tone {
            auto_tone_merged(&report.output)?;
        }
        Ok(report)
    })
    .await?
}

/// Photo Merge > Focus stack: stack the photos (focused at different
/// distances) into a DNG next to them.
#[tauri::command]
pub(crate) async fn merge_focus(
    paths: Vec<String>,
    align: bool,
) -> Res<amb_ops::merge::FocusReport> {
    use amb_ops::merge::{self, FocusOptions};
    tauri::async_runtime::spawn_blocking(move || {
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        Ok(merge::focus(&photos, &FocusOptions { align }, None)?)
    })
    .await?
}

/// What `photo_denoise` did: the finished photos, and a line for each that
/// failed (the others are kept).
#[derive(Serialize)]
pub(crate) struct Denoised {
    pub(crate) reports: Vec<amb_ops::denoise::Report>,
    pub(crate) errors: Vec<String>,
}

/// AI Denoise: each raw into a new DNG beside it (amb_ops::denoise),
/// `amount` (0–100) of it; "denoise-progress" says [photo, photos, tiles
/// done, tiles] as it goes.
#[tauri::command]
pub(crate) async fn photo_denoise(
    paths: Vec<String>,
    amount: f32,
    app: tauri::AppHandle,
) -> Res<Denoised> {
    let run = jobs::DENOISE.start()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let n = paths.len();
        let send = crate::progress::throttled_payload(&app, "denoise-progress");
        let mut out = Denoised {
            reports: Vec::new(),
            errors: Vec::new(),
        };
        for (i, p) in paths.iter().enumerate() {
            let progress = |done: usize, total: usize| send([i + 1, n, done, total], done == total);
            match amb_ops::denoise::denoise(Path::new(p), None, amount, &progress) {
                Ok(r) => out.reports.push(r),
                Err(e) => out.errors.push(format!("{p}: {e}")),
            }
        }
        Ok(out)
    })
    .await?
}

/// Photo Merge > Panorama: stitch the photos into a DNG next to them, each
/// corrected with its lens profile first when `lens_corrections` is on, and
/// with `auto_tone` give it the built-in Auto tone.
#[tauri::command]
pub(crate) async fn merge_pano(
    paths: Vec<String>,
    projection: String,
    auto_crop: bool,
    lens_corrections: bool,
    auto_tone: bool,
    state: tauri::State<'_, AppState>,
) -> Res<amb_ops::merge::PanoReport> {
    use amb_ops::merge::{self, Lenses, PanoOptions, Projection};
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let opts = PanoOptions {
            projection: Projection::parse(&projection).ok_or("unknown projection")?,
            auto_crop,
        };
        let sources = lens.get().unwrap_or_else(|| empty_lens());
        let lenses = Lenses {
            lcp: sources.lcp.as_ref(),
            db: sources.db.as_ref(),
            correct: lens_corrections,
        };
        let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let report = merge::pano(&photos, &opts, None, lenses)?;
        if auto_tone {
            auto_tone_merged(&report.output)?;
        }
        Ok(report)
    })
    .await?
}

/// Give a merged photo the built-in Auto tone, saved to its sidecar (the
/// user asked for it in the merge dialog: no separate approval).
pub(crate) fn auto_tone_merged(path: &Path) -> Res<()> {
    let plugin = plugins::builtin("auto-tone").ok_or("Auto tone is missing")?;
    let mut s = Session::open(path)?;
    let ctx = s.plugin_context(&plugin.manifest.permissions, 1);
    let out = plugin.run(&ctx, &serde_json::Map::new())?;
    if !out.commands.is_empty() {
        s.execute(&out.commands, Some("Auto tone"))?;
        s.save_sidecar()?;
    }
    Ok(())
}

/// The contact sheet dialog's choices.
#[derive(Debug, Deserialize)]
pub(crate) struct ContactOptions {
    style: String,
    columns: usize,
    paper: String,
    landscape: bool,
    title: String,
    format: String,
}

/// Contact sheets of `paths` (`amb_library::contact`), saved where the user
/// picks; the pages written, `None` when they cancel.
#[tauri::command]
pub(crate) async fn contact_sheet(
    app: tauri::AppHandle,
    paths: Vec<String>,
    options: ContactOptions,
    dir: Option<String>,
) -> Res<Option<Vec<String>>> {
    use amb_export::contact::{Sheet, Style, paper};
    let format = amb_export::Format::from_name(&options.format).ok_or("unknown format")?;
    let name = format!("contact-sheet.{}", format.extension());
    let out = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join(&name))
    } else {
        let mut dialog = app.dialog().file();
        if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
            dialog = dialog.set_directory(d);
        }
        dialog
            .set_title("Save the contact sheet")
            .set_file_name(&name)
            .add_filter(format.extension().to_uppercase(), &[format.extension()])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    };
    let Some(out) = out else {
        return Ok(None);
    };
    let (width, height) = paper(&options.paper).ok_or("unknown paper size")?;
    let mut sheet = Sheet {
        width,
        height,
        columns: options.columns.clamp(1, 20),
        style: Style::from_name(&options.style).ok_or("unknown style")?,
        title: options.title.trim().to_string(),
    };
    if options.landscape {
        (sheet.width, sheet.height) = (sheet.height, sheet.width);
    }
    let photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let export = amb_export::ExportSettings::new(format);
        let sources: Vec<&Path> = photos.iter().map(PathBuf::as_path).collect();
        let files = amb_library::contact::files(photos.len(), &sheet, &out);
        amb_ops::output::refuse_own_outputs(&sources, &files, false)?;
        let written = amb_library::contact::write(&photos, &sheet, &export, &out)?;
        Ok(Some(
            written
                .pages
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
        ))
    })
    .await?
}

/// The most a style's Amount can be, in percent (as `amb style --amount`).
const STYLE_MAX_PERCENT: f64 = 150.0;

/// The Convert raws dialog's choices.
#[derive(Debug, Deserialize)]
pub(crate) struct ConvertOptions {
    /// `camera`, `auto`, `like` or `style`.
    look: String,
    /// For `like`: the photo to match.
    like: Option<String>,
    /// For `style`: the saved style's name, and its Amount in percent (100 if none).
    #[serde(default)]
    style: Option<String>,
    #[serde(default)]
    amount: Option<f64>,
    /// Long side in pixels; 0 for full size.
    long_edge: u32,
    quality: u8,
    edits: bool,
    /// Only the best of each burst.
    #[serde(default)]
    best_of_bursts: bool,
}

/// Raws to JPEGs (`amb_ops::convert`) in a folder the user picks; what
/// was done, `None` when they cancel. "convert-progress" tells how far.
#[tauri::command]
pub(crate) async fn convert_raws(
    app: tauri::AppHandle,
    paths: Vec<String>,
    options: ConvertOptions,
) -> Res<Option<amb_ops::convert::Converted>> {
    use amb_ops::convert::{self, Look};
    let look = match options.look.as_str() {
        "camera" => Look::Camera,
        "auto" => Look::Auto,
        "like" => Look::Like(PathBuf::from(
            options.like.ok_or("pick the photo to match first")?,
        )),
        "style" => {
            let name = options.style.ok_or("pick the style first")?;
            let dir = amb_library::styles::editor_dir().ok_or("no config folder for the styles")?;
            let (_, style) = amb_library::styles::find(&dir, &name)?;
            let percent = options.amount.unwrap_or(100.0);
            Look::Style(
                Box::new(style),
                percent.clamp(0.0, STYLE_MAX_PERCENT) / 100.0,
            )
        }
        other => return Err(format!("unknown look {other}").into()),
    };
    let out = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join("converted"))
    } else {
        app.dialog()
            .file()
            .set_title("Put the JPEGs in…")
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    };
    let Some(out) = out else {
        return Ok(None);
    };
    let run = jobs::CONVERT.start()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        let mut export = amb_export::ExportSettings::new(amb_export::Format::Jpeg);
        export.quality = options.quality.clamp(1, 100);
        export.metadata = amb_export::MetadataPolicy::All;
        if options.long_edge > 0 {
            export.resize = amb_export::Resize::LongEdge(options.long_edge);
        }
        let mut photos: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let mut left_out = 0;
        if options.best_of_bursts {
            (photos, left_out) = convert::best_of_bursts(folder::catalog(), &photos);
        }
        let mut done = convert::convert(
            &photos,
            &look,
            &export,
            &out,
            options.edits,
            amb_gpu::full::shared(),
            &crate::progress::throttled(&app, "convert-progress"),
        );
        done.left_out = left_out;
        Ok(Some(done))
    })
    .await?
}

/// Set by Stop in the Batch export dialog; read between photos.
static BATCH_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What a batch export of a folder would do, for the dialog's count line.
#[derive(Serialize)]
pub(crate) struct BatchPlan {
    photos: usize,
    folders: usize,
    /// The folders below the source in the order photos are written, each with how many photos
    /// in a row (not one entry per photo), for "212 of 1,240 · day 2".
    runs: Vec<(String, usize)>,
}

/// The folder to put a batch export in; a UI test gets one of its own.
#[tauri::command]
pub(crate) async fn batch_export_pick(
    app: tauri::AppHandle,
    dir: Option<String>,
) -> Option<String> {
    if let Some(t) = crate::uitest::current() {
        return Some(t.out_dir.join("batch").display().to_string());
    }
    let mut dialog = app.dialog().file().set_title("Put the smaller copies in…");
    if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
        dialog = dialog.set_directory(d);
    }
    dialog
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// `folders` as (folder, how many in a row), so a long export is a short list.
fn folder_runs<'a>(folders: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let mut runs: Vec<(String, usize)> = Vec::new();
    for f in folders {
        match runs.last_mut() {
            Some((last, n)) if last == f => *n += 1,
            _ => runs.push((f.to_string(), 1)),
        }
    }
    runs
}

/// How many photos, in how many folders, a batch export of `from` would write.
#[tauri::command]
pub(crate) async fn batch_export_plan(
    from: String,
    to: Option<String>,
    recursive: bool,
    keep_structure: bool,
) -> Res<BatchPlan> {
    tauri::async_runtime::spawn_blocking(move || {
        let options = amb_ops::export_batch::Options {
            recursive,
            keep_structure,
            ..Default::default()
        };
        let to = to.map(PathBuf::from).unwrap_or_default();
        let jobs = amb_ops::export_batch::plan(&[PathBuf::from(from)], &to, &options)?;
        let folders: std::collections::HashSet<&str> =
            jobs.iter().map(|j| j.folder.as_str()).collect();
        Ok(BatchPlan {
            photos: jobs.len(),
            folders: folders.len(),
            runs: folder_runs(jobs.iter().map(|j| j.folder.as_str())),
        })
    })
    .await?
}

#[derive(Deserialize)]
pub(crate) struct BatchExportOptions {
    from: String,
    to: String,
    recursive: bool,
    keep_structure: bool,
    skip_existing: bool,
    export: ExportOptions,
}

/// Library → Batch export…: `amb_ops::export_batch` on a folder, each photo
/// with its own edit, rating and keywords. "batch-export-progress" tells
/// [done, total]; `batch_export_stop` ends it after the photos under way.
#[tauri::command]
pub(crate) async fn batch_export(
    app: tauri::AppHandle,
    options: BatchExportOptions,
    state: tauri::State<'_, AppState>,
) -> Res<amb_ops::export_batch::Report> {
    use std::sync::atomic::Ordering;
    let run = jobs::BATCH_EXPORT.start()?;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    BATCH_STOP.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let _run = run;
        save_open_edits(&slot)?;
        let export = export_settings(&options.export)?;
        let batch = amb_ops::export_batch::Options {
            recursive: options.recursive,
            keep_structure: options.keep_structure,
            skip_existing: options.skip_existing,
            export,
        };
        let to = PathBuf::from(&options.to);
        let (jobs, unread) = amb_ops::export_batch::plan_with_warnings(
            &[PathBuf::from(&options.from)],
            &to,
            &batch,
        )?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let o = amb_ops::render::PhotoOptions {
            include_tags: options.export.include_tags,
        };
        let render = |photo: &Path, out: &Path, settings: &amb_export::ExportSettings| {
            amb_ops::render::photo(photo, out, settings, lens, &o).map(|r| r.not_rendered)
        };
        let progress = crate::progress::throttled(&app, "batch-export-progress");
        let mut report = amb_ops::export_batch::run(&jobs, &batch, &render, &progress, &BATCH_STOP);
        report.warnings.splice(0..0, unread);
        Ok(report)
    })
    .await?
}

/// Stop a running Find duplicates, Best in bursts, Clean up or collage pages (`kind`: `duplicates`,
/// `bursts`, `cleanup` or `collage`) after the photo under way. The first three end with "Stopped";
/// collage pages already written are kept and reported.
#[tauri::command]
pub(crate) fn stop_job(kind: String) -> Res<()> {
    let job = jobs::stoppable(&kind).ok_or("that job can't be stopped")?;
    job.stop_flag()
        .store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub(crate) fn batch_export_stop() {
    BATCH_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_export_plan_is_a_short_list_of_runs() {
        let folders = ["a"; 5000].into_iter().chain(["b"; 3]).chain(["a"]);
        assert_eq!(
            folder_runs(folders),
            [
                ("a".to_string(), 5000),
                ("b".to_string(), 3),
                ("a".to_string(), 1)
            ]
        );
    }
}
