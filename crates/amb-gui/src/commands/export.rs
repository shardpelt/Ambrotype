// SPDX-License-Identifier: GPL-3.0-or-later
//! Export, export presets, borders and captions, and Edit in another app.

use crate::*;

/// The fonts for text on exports: id and name.
#[tauri::command]
pub(crate) fn fonts() -> Vec<(&'static str, &'static str)> {
    amb_export::fonts::FONTS
        .iter()
        .map(|(id, name, _)| (*id, *name))
        .collect()
}

/// A font file, so the editor's previews use the same fonts as exports.
#[tauri::command]
pub(crate) fn font_data(id: String) -> Response {
    Response::new(amb_export::fonts::bytes(&id).to_vec())
}

/// A border caption as the open photo's export would set it, and the tokens.
#[tauri::command(async)]
pub(crate) fn caption_preview(
    template: String,
    state: tauri::State<'_, AppState>,
) -> Res<(String, Vec<(String, String)>)> {
    let guard = state.session();
    let text = guard
        .as_ref()
        .map(|s| s.caption_text(&template))
        .unwrap_or_default();
    let tokens = amb_export::border::CAPTION_TOKENS
        .iter()
        .map(|(t, d)| (t.to_string(), d.to_string()))
        .collect();
    Ok((text, tokens))
}

#[derive(Deserialize)]
pub(crate) struct ExportOptions {
    /// A flat master ("log" or "linear"): a 16-bit TIFF at the end of
    /// stage 2 (`amb_export::master`); format, depth and colour space are
    /// then ignored.
    #[serde(default)]
    pub(crate) master: Option<String>,
    pub(crate) format: String,
    pub(crate) quality: u8,
    pub(crate) bits: Option<u32>,
    pub(crate) color_space: String,
    #[serde(default)]
    pub(crate) long_edge: Option<u32>,
    /// Resize to a long or short edge, a width or height (px), megapixels
    /// or a percent; wins over `long_edge`.
    #[serde(default)]
    pub(crate) resize: Option<ResizeChoice>,
    /// Exact output size (a size preset); wins over the others.
    pub(crate) exact: Option<(u32, u32)>,
    pub(crate) sharpen: Option<String>,
    pub(crate) metadata: String,
    pub(crate) max_kb: Option<u64>,
    /// A frame around the photo.
    #[serde(default)]
    pub(crate) border: Option<amb_export::border::Border>,
    /// Put the photo's rating and keywords in the file's metadata.
    #[serde(default = "yes")]
    pub(crate) include_tags: bool,
    /// File names for a batch, as Import's templates (`{name}`, `{seq}`, ...).
    #[serde(default)]
    pub(crate) name_template: Option<String>,
    /// Text or a logo on the photo.
    #[serde(default)]
    pub(crate) watermark: Option<amb_export::watermark::Watermark>,
    /// JPEG chroma subsampling ("444", "422", "420"); none for automatic.
    #[serde(default)]
    pub(crate) subsampling: Option<String>,
    #[serde(default)]
    pub(crate) progressive: bool,
    /// AVIF encoder speed, 1 (slow, small) to 10.
    #[serde(default)]
    pub(crate) avif_speed: Option<u8>,
    /// Also a smaller JPEG beside it, at most this many megabytes.
    #[serde(default)]
    pub(crate) small_mb: Option<f64>,
}

pub(crate) fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ResizeChoice {
    /// long, short, width, height, mp or percent.
    pub(crate) mode: String,
    pub(crate) value: f64,
}

impl ResizeChoice {
    fn resize(&self) -> Res<amb_export::Resize> {
        use amb_export::Resize;
        let v = self.value;
        if !(v.is_finite() && v > 0.0) {
            return Err(format!("resize: {v} isn't a size").into());
        }
        let px = v.round().clamp(1.0, 65_535.0) as u32;
        Ok(match self.mode.as_str() {
            "long" => Resize::LongEdge(px),
            "short" => Resize::ShortEdge(px),
            "width" => Resize::Width(px),
            "height" => Resize::Height(px),
            "mp" => Resize::Megapixels(v),
            "percent" => Resize::Percent(v),
            other => return Err(format!("unknown resize {other:?}").into()),
        })
    }
}

/// Export choices saved under a name (the dialog's fields, as it shows them).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ExportPreset {
    pub(crate) name: String,
    pub(crate) fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Serialize)]
pub(crate) struct Exported {
    pub(crate) path: String,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) bytes: u64,
    pub(crate) quality: u8,
    /// The smaller copy: its path and size in bytes.
    pub(crate) small: Option<(String, u64)>,
    /// The AI parts AI-free mode left out of the file; the UI words the
    /// sentence, so it is translated.
    pub(crate) left_out: Vec<String>,
    /// The effects that failed, so the file lacks them.
    pub(crate) not_rendered: Vec<String>,
}

/// A file written, and the effects that failed, so it lacks them.
#[derive(Serialize)]
pub(crate) struct Saved {
    pub(crate) path: String,
    pub(crate) not_rendered: Vec<String>,
}

/// "Share before/after…": a page with the photo before and after its edit
/// and a bar to drag (`Session::compare_page`), saved where the user picks;
/// `None` when they cancel.
#[tauri::command]
pub(crate) async fn share_compare(
    app: tauri::AppHandle,
    dir: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Res<Option<Saved>> {
    let stem = {
        let guard = state.session();
        let s = guard.as_ref().ok_or("open a photo first")?;
        s.path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "photo".into())
    };
    let name = format!("{stem}-before-after.html");
    // A UI test saves without asking.
    let out = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join(&name))
    } else {
        let mut dialog = app.dialog().file();
        if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
            dialog = dialog.set_directory(d);
        }
        dialog
            .set_title("Share before and after")
            .set_file_name(&name)
            .add_filter("Web page", &["html"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    };
    let Some(out) = out else {
        return Ok(None);
    };
    crate::state::refuse_source_photo(&out)?;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = locked(&slot);
        let s = guard.as_mut().ok_or("no photo open")?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let not_rendered = s.compare_page(&out, 2048, lens)?;
        Ok(Some(Saved {
            path: out.display().to_string(),
            not_rendered,
        }))
    })
    .await?
}

/// "Export Edit Replay…": a video of the open photo's edit from its
/// History (`amb_ops::replay`), saved where the user picks; `None` when
/// they cancel. Progress goes out as "replay-progress" [done, total].
#[tauri::command]
pub(crate) async fn export_replay(
    app: tauri::AppHandle,
    dir: Option<String>,
    long_edge: Option<usize>,
    state: tauri::State<'_, AppState>,
) -> Res<Option<amb_ops::replay::Replay>> {
    let photo = {
        let guard = state.session();
        guard.as_ref().ok_or("open a photo first")?.path.clone()
    };
    // The History as it is now, with the photo's last change.
    save_open_edits(&state.session)?;
    let stem = photo
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "photo".into());
    let name = format!("{stem}-replay.mp4");
    let out = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join(&name))
    } else {
        let mut dialog = app.dialog().file();
        if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
            dialog = dialog.set_directory(d);
        }
        dialog
            .set_title("Export Edit Replay")
            .set_file_name(&name)
            .add_filter("MP4 video", &["mp4"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    };
    let Some(out) = out else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let o = amb_ops::replay::ReplayOptions {
            long_edge: long_edge.unwrap_or(1080).clamp(240, 4096),
            ..Default::default()
        };
        let progress = crate::progress::throttled(&app, "replay-progress");
        amb_ops::replay::replay(&photo, &out, &o, amb_gpu::full::shared(), &progress).map(
            |mut r| {
                r.path = Some(out.display().to_string());
                Some(r)
            },
        )
    })
    .await?
    .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn pick_export_path(
    app: tauri::AppHandle,
    suggested: String,
    format: String,
    dir: Option<String>,
) -> Option<String> {
    let ext = amb_export::Format::from_name(&format)?.extension();
    // A UI test saves without asking.
    if let Some(t) = crate::uitest::current() {
        return Some(
            t.out_dir
                .join(format!("{suggested}.{ext}"))
                .display()
                .to_string(),
        );
    }
    let mut dialog = app.dialog().file();
    // Next to the photo: an app opened from the Finder starts in `/`.
    if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
        dialog = dialog.set_directory(d);
    }
    dialog
        .set_title("Export")
        .set_file_name(format!("{suggested}.{ext}"))
        .add_filter(format.to_uppercase(), &[ext])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[tauri::command]
pub(crate) async fn export(
    path: String,
    options: ExportOptions,
    state: tauri::State<'_, AppState>,
) -> Res<Exported> {
    let slot = state.session.clone();
    let lens = state.lens.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut s = export_settings(&options)?;
        if options.include_tags {
            if let Some(info) = locked(&slot).as_ref().map(|s| s.info.clone()) {
                s.tags = amb_ops::render::tags(&info);
            }
        }
        let mut guard = locked(&slot);
        let session = guard.as_mut().ok_or("no photo open")?;
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        crate::state::refuse_source_photo(Path::new(&path))?;
        amb_ops::output::refuse_own_files(&[&session.path], Path::new(&path))?;
        let label = amb_ops::ai_label::check(session.state.settings());
        let r = session.export(Path::new(&path), &s, lens)?;
        Ok(Exported {
            left_out: label.left_out,
            not_rendered: r.not_rendered,
            path,
            width: r.width,
            height: r.height,
            bytes: r.bytes,
            quality: r.quality,
            small: r.small.map(|c| (c.path.display().to_string(), c.bytes)),
        })
    })
    .await?
}

/// The export dialog's choices as export settings (without the photo's tags).
pub(crate) fn export_settings(options: &ExportOptions) -> Res<amb_export::ExportSettings> {
    use amb_export::{BitDepth, ExportSettings, Format, MetadataPolicy, Resize};
    {
        let format = Format::from_name(&options.format)
            .ok_or(format!("unknown format {}", options.format))?;
        let mut s = ExportSettings::new(format);
        if let Some(m) = options.master.as_deref().filter(|m| !m.is_empty()) {
            s.master = Some(
                amb_export::MasterCurve::from_name(m)
                    .ok_or(format!("unknown master {m:?} (log or linear)"))?,
            );
            s.format = Format::Tiff;
        }
        s.quality = options.quality.clamp(1, 100);
        s.bit_depth = options.bits.and_then(BitDepth::from_bits);
        s.color_space = amb_color::space::OutputSpace::from_id(&options.color_space)
            .ok_or(format!("unknown colour space {}", options.color_space))?;
        if let Some((w, h)) = options.exact.filter(|(w, h)| *w > 0 && *h > 0) {
            s.resize = Resize::Exact(w, h);
        } else if let Some(r) = &options.resize {
            s.resize = r.resize()?;
        } else if let Some(edge) = options.long_edge.filter(|e| *e > 0) {
            s.resize = Resize::LongEdge(edge);
        }
        s.sharpen = options
            .sharpen
            .as_deref()
            .and_then(amb_export::parse_sharpen);
        s.metadata =
            MetadataPolicy::from_id(&options.metadata).unwrap_or(MetadataPolicy::AllExceptLocation);
        if let Some(b) = &options.border {
            b.validate()?;
            s.border = Some(b.clone());
        }
        if let Some(w) = &options.watermark {
            w.validate()?;
            s.watermark = Some(w.clone());
        }
        s.subsampling = match options.subsampling.as_deref() {
            None | Some("") => None,
            Some("444") => Some(amb_export::Subsampling::S444),
            Some("422") => Some(amb_export::Subsampling::S422),
            Some("420") => Some(amb_export::Subsampling::S420),
            Some(other) => return Err(format!("unknown subsampling {other:?}").into()),
        };
        s.progressive = options.progressive;
        if let Some(speed) = options.avif_speed {
            s.avif_speed = speed.clamp(1, 10);
        }
        s.max_bytes = options
            .max_kb
            .filter(|k| *k > 0 && format == Format::Jpeg)
            .map(|k| k * 1000);
        s.small_copy = options
            .small_mb
            .filter(|m| m.is_finite() && *m > 0.0)
            .map(|m| (m * 1e6) as u64);
        Ok(s)
    }
}

/// The user's export presets, by name.
#[tauri::command]
pub(crate) fn export_presets(state: tauri::State<'_, AppState>) -> Res<Vec<ExportPreset>> {
    state.prefs(|p| p.export_presets.clone())
}

/// Save (or replace) an export preset.
#[tauri::command]
pub(crate) fn save_export_preset(
    name: String,
    fields: serde_json::Map<String, serde_json::Value>,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("give the preset a name".into());
    }
    state.change_prefs(|p| {
        let list = &mut p.export_presets;
        list.retain(|p| p.name != name);
        list.push(ExportPreset { name, fields });
        list.sort_by_key(|p| p.name.to_lowercase());
    })
}

#[tauri::command]
pub(crate) fn delete_export_preset(name: String, state: tauri::State<'_, AppState>) -> Res<()> {
    state.change_prefs(|p| p.export_presets.retain(|p| p.name != name))
}

/// Built-in border presets followed by the user's.
#[tauri::command]
pub(crate) fn border_presets(state: tauri::State<'_, AppState>) -> Res<Vec<borders::BorderPreset>> {
    state.prefs(|p| borders::all(&p.border_presets))
}

/// Add or update a border preset of the user's; returns the list and the saved id.
#[tauri::command]
pub(crate) fn save_border_preset(
    preset: borders::BorderPreset,
    state: tauri::State<'_, AppState>,
) -> Res<(Vec<borders::BorderPreset>, String)> {
    let id = state.change_prefs(|p| borders::upsert(&mut p.border_presets, &preset))??;
    Ok((border_presets(state)?, id))
}

#[tauri::command]
pub(crate) fn delete_border_preset(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Res<Vec<borders::BorderPreset>> {
    state.change_prefs(|p| borders::remove(&mut p.border_presets, &id))??;
    border_presets(state)
}

/// Save a border preset as a file to share (`ambrotype-border/1`).
#[tauri::command]
pub(crate) async fn share_border_preset(
    app: tauri::AppHandle,
    border: amb_export::border::Border,
) -> Res<Option<String>> {
    border.validate()?;
    let Some(path) = app
        .dialog()
        .file()
        .set_title("Share this border")
        .set_file_name(format!("{}.json", border.name))
        .add_filter("Borders", &["json"])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    crate::state::refuse_source_photo(&path)?;
    let text = serde_json::to_string_pretty(&border)? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path.display().to_string()))
}

/// Read a shared border file; the dialog then saves it as one of the user's.
#[tauri::command]
pub(crate) async fn import_border_preset(
    app: tauri::AppHandle,
) -> Res<Option<amb_export::border::Border>> {
    let Some(path) = app
        .dialog()
        .file()
        .set_title("Open a border")
        .add_filter("Borders", &["json"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    amb_export::border::Border::from_json(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
        .map_err(Into::into)
}

/// A PNG logo for the export watermark.
#[tauri::command]
pub(crate) async fn pick_watermark_image(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose a logo")
        .add_filter("PNG", &["png", "PNG"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// The Edit in settings.
#[tauri::command]
pub(crate) fn edit_in_settings(state: tauri::State<'_, AppState>) -> Res<EditIn> {
    state.prefs(|p| p.edit_in.clone())
}

#[tauri::command]
pub(crate) fn set_edit_in(settings: EditIn, state: tauri::State<'_, AppState>) -> Res<EditIn> {
    amb_color::space::OutputSpace::from_id(&settings.color_space)
        .ok_or(format!("unknown colour space {}", settings.color_space))?;
    if !matches!(settings.bits, 8 | 16) {
        return Err("8 or 16 bits".into());
    }
    let settings = EditIn {
        app: settings
            .app
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty()),
        ..settings
    };
    state.change_prefs(|p| p.edit_in = settings.clone())?;
    Ok(settings)
}

/// Choose the app to edit in.
#[tauri::command]
pub(crate) async fn pick_edit_app(app: tauri::AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().set_title("Edit in: choose the app");
    if cfg!(target_os = "macos") {
        dialog = dialog.set_directory("/Applications");
    }
    dialog
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// After an export, as Lightroom's Post-Processing: show the files in their
/// folder, or open them in the app for Edit in (the system's default when
/// none is set).
#[tauri::command]
pub(crate) fn after_export(
    paths: Vec<String>,
    action: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    if paths.is_empty() {
        return Ok(());
    }
    match action.as_str() {
        "" => Ok(()),
        "reveal" => app.opener().reveal_items_in_dir(&paths).map_err(Into::into),
        "open" => {
            let with = state.prefs(|p| p.edit_in.app.clone()).ok().flatten();
            // A batch could start hundreds of windows: the first few.
            for p in paths.iter().take(12) {
                app.opener()
                    .open_path(p, with.clone())
                    .map_err(|e| format!("{p}: {e}"))?;
            }
            Ok(())
        }
        other => Err(format!("unknown after-export action {other:?}").into()),
    }
}

/// Edit the open photo in another app: write it, as edited, to a TIFF next
/// to it (`IMG_0001-Edit.tif`, then `-Edit-2`, …) and open that there.
/// The TIFF then shows in the folder like any photo, stacked with the
/// original when the setting is on.
#[tauri::command]
pub(crate) async fn edit_in(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<Saved> {
    let settings = state.prefs(|p| p.edit_in.clone())?;
    let slot = state.session.clone();
    let lens = state.lens.clone();
    let (path, not_rendered) = tauri::async_runtime::spawn_blocking(move || -> Res<_> {
        use amb_export::{BitDepth, ExportSettings, Format, MetadataPolicy};
        let mut s = ExportSettings::new(Format::Tiff);
        s.bit_depth = BitDepth::from_bits(settings.bits);
        s.color_space = amb_color::space::OutputSpace::from_id(&settings.color_space)
            .unwrap_or(amb_color::space::OutputSpace::ProPhoto);
        s.metadata = MetadataPolicy::All;
        let mut guard = locked(&slot);
        let session = guard.as_mut().ok_or("no photo open")?;
        let i = &session.info;
        s.tags = amb_ops::render::tags(i);
        let out = session::edit_copy_path(&session.path);
        let lens = lens.get().unwrap_or_else(|| empty_lens());
        let not_rendered = session.export(&out, &s, lens)?.not_rendered;
        if settings.stack {
            // The original's info is the session's: a new stack is saved through it.
            if let Some(info) = amb_library::info::stack_with(&session.info, &out)? {
                session.set_info(&info)?;
            }
        }
        Ok((out, not_rendered))
    })
    .await??;
    let with = state.prefs(|p| p.edit_in.app.clone()).ok().flatten();
    app.opener()
        .open_path(path.display().to_string(), with)
        .map_err(|e| format!("wrote {}, but couldn't open it: {e}", path.display()))?;
    Ok(Saved {
        path: path.display().to_string(),
        not_rendered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_export::{Format, Resize};
    use serde_json::json;

    /// The options the dialog sends, with `extra` fields on top.
    fn options(extra: serde_json::Value) -> ExportOptions {
        let mut o = json!({
            "format": "jpeg",
            "quality": 80,
            "bits": null,
            "color_space": "srgb",
            "exact": null,
            "sharpen": null,
            "metadata": "all-except-location",
            "max_kb": null,
        });
        o.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(o).ok().unwrap()
    }

    #[test]
    fn export_settings_a_jpeg_at_quality_80() {
        let s = export_settings(&options(json!({}))).ok().unwrap();
        assert_eq!(s.format, Format::Jpeg);
        assert_eq!(s.quality, 80);
        assert_eq!(s.resize, Resize::None);
    }

    #[test]
    fn export_settings_resize_names_the_resize() {
        let s = export_settings(&options(json!({"resize": {"mode": "short", "value": 800}})))
            .ok()
            .unwrap();
        assert_eq!(s.resize, Resize::ShortEdge(800));
        // An exact size wins over the rest.
        let s = export_settings(&options(
            json!({"exact": [1080, 1350], "long_edge": 500, "resize": {"mode": "mp", "value": 2}}),
        ))
        .ok()
        .unwrap();
        assert_eq!(s.resize, Resize::Exact(1080, 1350));
    }

    #[test]
    fn export_settings_unknown_names_are_errors() {
        assert!(export_settings(&options(json!({"format": "bmp2"}))).is_err());
        assert!(export_settings(&options(json!({"color_space": "ntsc"}))).is_err());
        assert!(
            export_settings(&options(json!({"resize": {"mode": "inch", "value": 2}}))).is_err()
        );
    }
}
