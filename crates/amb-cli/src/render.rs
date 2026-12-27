// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb render`: develop and export one photo or many, and the camera profiles it uses.

use crate::*;

/// Camera profiles: `--dcp-dir`, or `AMB_DCP_DIRS` and Camera Raw's folders.
pub(crate) fn profile_library(
    options: &BTreeMap<&str, &str>,
) -> amb_engine::profile::ProfileLibrary {
    use amb_engine::profile::ProfileLibrary;
    match options.get("--dcp-dir") {
        Some(dir) => ProfileLibrary::scan(&[PathBuf::from(dir)]),
        None => ProfileLibrary::load_default(),
    }
}

/// `amb profile list`: the profiles for a raw's camera.
pub(crate) fn profile_list(
    raw: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<(), String> {
    let source = amb_engine::source_path(raw);
    let (_, meta) = amb_engine::raw::read_metadata(&source)
        .map_err(|e| format!("{}: {e}", source.display()))?;
    let lib = profile_library(options);
    let found = lib.for_camera(&meta.make, &meta.model);
    let ours = amb_engine::looks::names(&meta.make, &meta.model);
    if json {
        return print_json(&serde_json::json!({
            "make": meta.make, "model": meta.model, "dcp_files": lib.files.len(), "profiles": found, "ours": ours,
        }));
    }
    println!(
        "{} {}: {} profile(s) among {} .dcp file(s)",
        meta.make,
        meta.model,
        found.len(),
        lib.files.len()
    );
    for f in found {
        println!("  {}  ({})", f.name, f.path.display());
    }
    println!("Our own matches of Lightroom's: {}", ours.join(", "));
    Ok(())
}

/// Where `input`'s own edit is, to read as a preset at 100 %: its sidecar (or
/// a linked catalogue's copy), else the photo itself when it carries its edit
/// inside, as Lightroom keeps a DNG's ([`amb_ops::render::read_edit`]). A
/// photo whose packet holds no edit has none: a Lightroom export's settings
/// are in its pixels already, and read from the file as a preset they would
/// be applied again.
fn own_edit(input: &Path) -> Option<String> {
    let sidecar = amb_engine::sidecar_path(input);
    if sidecar.is_file() || amb_presets::linked::get(&sidecar).is_some() {
        return Some(sidecar.display().to_string());
    }
    let edit = amb_ops::render::read_edit(input).ok()?;
    (edit.xmp.is_some() && !edit.state.settings().is_empty()).then(|| input.display().to_string())
}

/// [`own_edit`] for a render, unless a preset is given: none must mean there
/// is none, so a sidecar that can't be read (a link to a drive that is away)
/// is an error, not a picture without the edit.
pub(crate) fn edit_unless(preset: bool, input: &Path) -> Result<Option<String>, String> {
    if preset {
        return Ok(None);
    }
    let own = own_edit(input);
    if own.is_none() {
        amb_ops::render::read_edit(input)?;
    }
    Ok(own)
}

/// The edit a reading command develops `input` with: `--preset`, else the
/// photo's own ([`edit_unless`]).
pub(crate) fn edit_or_preset(
    options: &BTreeMap<&str, &str>,
    input: &Path,
) -> Result<Option<String>, String> {
    match options.get("--preset") {
        Some(p) => Ok(Some(p.to_string())),
        None => edit_unless(false, input),
    }
}

/// `amb_ops::output::refuse_own_files` for one photo.
/// The end of a summary line for effects that failed, as the batch export says
/// them; empty without one.
pub(crate) fn lacking(not_rendered: &[String]) -> String {
    if not_rendered.is_empty() {
        String::new()
    } else {
        format!(", not rendered: {}", not_rendered.join("; "))
    }
}

pub(crate) fn refuse_own_files(photo: &Path, out: &Path) -> Result<(), String> {
    amb_ops::output::refuse_own_files(&[photo], out)
}

pub(crate) fn render(
    input: &Path,
    out: &Path,
    preset: Option<&str>,
    amount: Option<&str>,
    look: Option<&str>,
    calibration: Option<&str>,
    options: &BTreeMap<&str, &str>,
) -> Result<(), String> {
    use amb_engine::{pipeline, raw};
    refuse_own_files(input, out)?;
    if options.contains_key("--small-copy") {
        refuse_own_files(input, &amb_export::small_path(out))?;
    }
    let start = std::time::Instant::now();
    // A virtual copy (IMG.copy-2.xmp) renders its photo.
    let source = amb_engine::source_path(input);
    let mut img = raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let wb = if img.rendered {
        "rendered image: relative white balance (IncrementalTemperature/Tint)".to_string()
    } else {
        let (t, tint) = pipeline::as_shot_temp_tint(&img);
        format!("as shot: {t:.0} K, tint {tint:+.0}")
    };
    // Masks and the crop use the stored orientation, so say when it isn't upright.
    let turned = match img.metadata.orientation {
        2 => " | stored mirrored",
        3 => " | stored upside down",
        4 => " | stored mirrored upside down",
        5 => " | stored turned and mirrored",
        6 => " | stored turned left (shown turned 90° clockwise)",
        7 => " | stored turned and mirrored",
        8 => " | stored turned right (shown turned 90° counter-clockwise)",
        _ => "",
    };
    println!(
        "{} {} | {}x{} | {wb}{turned}",
        img.make, img.model, img.width, img.height
    );
    // The photo's own edit, as Lightroom exports it, unless a preset is given.
    let own = edit_unless(preset.is_some(), input)?;
    let own_edit = own.is_some();
    let preset = preset.or(own.as_deref());
    let (develop, mut not_rendered, notes) =
        develop_settings(&mut img, preset, amount, look, calibration, options)?;
    for n in notes {
        println!("{n}");
    }
    let mut export = export_settings(out, options)?;
    // As the editor's export does by default; `--metadata` says what of it goes in.
    export.tags = amb_ops::render::photo_tags(input)?;
    let (developed, on) = match export.master {
        Some(_) => (
            amb_ops::render::developed(&img, &develop, &export),
            Err("a master is made on the CPU".to_string()),
        ),
        None => amb_gpu::full::render(amb_gpu::full::shared(), &img, &develop),
    };
    not_rendered.extend(amb_engine::plugin_effects::failures(&develop.effects));
    let report = amb_export::export(&developed, &img.metadata, &export, out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "wrote {} ({}, {}x{}, {}, {}, {:.1} MB) in {:.2}s",
        out.display(),
        match report.format {
            amb_export::Format::Jpeg | amb_export::Format::Avif => format!(
                "{} q{}",
                report.format.extension().to_uppercase(),
                report.quality
            ),
            f => f.extension().to_uppercase(),
        },
        report.width,
        report.height,
        match report.bit_depth {
            amb_export::BitDepth::Eight => "8-bit",
            amb_export::BitDepth::Sixteen => "16-bit",
            amb_export::BitDepth::Float32 => "32-bit float",
        },
        report
            .color_space
            .profile_name()
            .trim_end_matches(" (Ambrotype)"),
        report.bytes as f64 / 1e6,
        start.elapsed().as_secs_f64()
    );
    if let Some(small) = &report.small {
        println!(
            "wrote {} (JPG q{}, {}x{}, {:.1} MB)",
            small.path.display(),
            small.quality,
            small.width,
            small.height,
            small.bytes as f64 / 1e6
        );
    }
    if let Ok(gpu) = on {
        println!("developed on the GPU ({gpu})");
    }
    // What AI-free mode left out: of the photo's own edit, or of the preset.
    let left = match preset {
        _ if own_edit => amb_engine::ai_free::left_out_of(input),
        Some(path) if amb_presets::ai_free::on() => load(Path::new(path))
            .map(|p| amb_engine::ai_free::left_out(&p.settings))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    if let Some(w) = amb_ops::ai_label::left_out_warning(&left) {
        println!("warning: {w}");
    }
    if !not_rendered.is_empty() {
        println!(
            "not rendered yet ({}): {}",
            not_rendered.len(),
            not_rendered.join(", ")
        );
    }
    Ok(())
}

/// One photo with its own edit (or `--preset`) into `out`, quietly, for the
/// batch export (`export_batch.rs`); returns what of the edit failed to
/// render. With its own edit it renders as the editor's batch export does
/// ([`amb_ops::render::photo`]).
pub(crate) fn render_quiet(
    input: &Path,
    out: &Path,
    export: &amb_export::ExportSettings,
    options: &BTreeMap<&str, &str>,
    sources: &amb_ops::render::Sources,
) -> Result<Vec<String>, String> {
    refuse_own_files(input, out)?;
    let flags = ["--preset", "--amount", "--look", "--calibration"];
    if !flags.iter().any(|f| options.contains_key(f)) {
        let o = amb_ops::render::PhotoOptions { include_tags: true };
        return amb_ops::render::photo(input, out, export, sources, &o).map(|r| r.not_rendered);
    }
    let source = amb_engine::source_path(input);
    let mut img =
        amb_engine::raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let preset = options.get("--preset").map(|p| p.to_string());
    let own = edit_unless(preset.is_some(), input)?;
    let (develop, _, _) = develop_settings(
        &mut img,
        preset.as_deref().or(own.as_deref()),
        options.get("--amount").copied(),
        options.get("--look").copied(),
        options.get("--calibration").copied(),
        options,
    )?;
    let developed = amb_ops::render::developed(&img, &develop, export);
    let mut export = export.clone();
    export.tags = amb_ops::render::photo_tags(input)?;
    amb_export::export(&developed, &img.metadata, &export, out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(amb_engine::plugin_effects::failures(&develop.effects))
}

/// The lens sources (`--lens-db`, `--lcp-dir`) when `lens`, and the camera
/// profiles (`--dcp-dir`) when `dcp`; what isn't asked for stays empty, as
/// loading it takes time.
pub(crate) fn sources(
    options: &BTreeMap<&str, &str>,
    lens: bool,
    dcp: bool,
) -> Result<amb_ops::render::Sources, String> {
    let mut sources = amb_ops::render::Sources::default();
    if lens {
        let (db, lcp) = lens_sources(options)?;
        sources.db = db;
        sources.lcp = (!lcp.files.is_empty()).then_some(lcp);
    }
    if dcp {
        sources.dcp = profile_library(options);
    }
    Ok(sources)
}

/// The develop settings for `img` from a preset or sidecar (at `amount`),
/// with its lens and camera profiles found; what wasn't rendered, and notes
/// on what was used.
#[allow(clippy::type_complexity)]
pub(crate) fn develop_settings(
    img: &mut amb_engine::raw::CameraImage,
    preset: Option<&str>,
    amount: Option<&str>,
    look: Option<&str>,
    calibration: Option<&str>,
    options: &BTreeMap<&str, &str>,
) -> Result<
    (
        amb_engine::pipeline::DevelopSettings,
        Vec<String>,
        Vec<String>,
    ),
    String,
> {
    let mut notes = Vec::new();
    let mut settings = std::collections::BTreeMap::new();
    if let Some(path) = preset {
        let preset = load(Path::new(path))?;
        let amount = match amount {
            Some(a) => {
                a.trim_end_matches('%')
                    .parse::<f64>()
                    .map_err(|_| format!("bad --amount {a:?}"))?
                    / 100.0
            }
            None => 1.0,
        };
        settings =
            amb_presets::amount::apply(&settings, &preset.settings, amount, Registry::builtin());
        let file = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        notes.push(match preset.name() {
            Some(name) => format!("preset: {name} at {:.0}%", amount * 100.0),
            None => format!("edit: {file} at {:.0}%", amount * 100.0),
        });
    }
    let (develop, not_rendered, more) = develop_from(img, &settings, look, calibration, options)?;
    notes.extend(more);
    Ok((develop, not_rendered, notes))
}

/// [`develop_settings`] from a settings map.
#[allow(clippy::type_complexity)]
pub(crate) fn develop_from(
    img: &mut amb_engine::raw::CameraImage,
    settings: &amb_engine::matching::Settings,
    look: Option<&str>,
    calibration: Option<&str>,
    options: &BTreeMap<&str, &str>,
) -> Result<
    (
        amb_engine::pipeline::DevelopSettings,
        Vec<String>,
        Vec<String>,
    ),
    String,
> {
    use amb_engine::pipeline;
    let mut notes = Vec::new();
    let (mut develop, not_rendered) = pipeline::DevelopSettings::from_settings(settings);
    develop.base_look = match look.unwrap_or("default") {
        "default" => pipeline::BaseLook::Default,
        "linear" => pipeline::BaseLook::Linear,
        other => return Err(format!("unknown --look {other:?} (default, linear)")),
    };
    if let Some(path) = calibration {
        develop.calibration =
            amb_engine::calibration::Calibration::from_json_file(Path::new(path))?;
    }
    let wants_lens = develop.lens.profile_enable || develop.lens.auto_ca;
    let wants_dcp = develop.profile_name.is_some() && !img.rendered;
    // (A Transform needs the camera's crop factor, which the lens database
    // knows.)
    let wants_db = wants_lens || develop.transform != Default::default();
    let sources = sources(options, wants_db, wants_dcp)?;
    amb_ops::render::resolve(img, &mut develop, &sources);
    if wants_lens {
        let lens = img.shot.lens_model.as_deref().unwrap_or("unknown lens");
        match &develop.lens.for_image(img).profile {
            Some(c) => notes.push(format!("lens profile: {}", c.description)),
            None if develop.lens.profile_enable => notes.push(format!(
                "lens profile: none found for {lens} ({}); profile corrections skipped",
                if sources.db.is_none() && sources.lcp.is_none() {
                    "no lensfun database or LCP files found, see `amb lens match`"
                } else {
                    "not in the lensfun database or your LCP files"
                }
            )),
            None => {}
        }
    }
    if let Some(look) = develop.raw_look {
        notes.push(format!("look: {look} (our own match)"));
    }
    if develop.profile_name.is_some() {
        let note = amb_engine::looks::profile_note(img, &develop);
        match (&develop.camera_profile, note) {
            (Some(p), _) => notes.push(format!("camera profile: {} ({})", p.name, p.camera)),
            (None, Some(note)) => notes.push(format!("camera profile: {note}")),
            _ => {}
        }
    }
    Ok((develop, not_rendered, notes))
}

/// Parse an optional numeric option.
pub(crate) fn number_option(
    options: &BTreeMap<&str, &str>,
    name: &str,
) -> Result<Option<f64>, String> {
    options
        .get(name)
        .map(|v| {
            v.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
                .ok_or_else(|| format!("bad {name} {v:?} (a positive number)"))
        })
        .transpose()
}

/// Export settings from the output path and the export options.
/// `amb render A.nef B.nef ... --out-dir DIR`: each raw to DIR/<name>.<ext>.
pub(crate) fn render_many(
    inputs: &[&str],
    dir: &Path,
    options: &BTreeMap<&str, &str>,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    let ext = match options.get("--format") {
        Some(f) => amb_export::Format::from_name(f)
            .ok_or_else(|| format!("unknown --format {f:?}"))?
            .extension(),
        None => "jpg",
    };
    if !dry_run {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let template = options.get("--name").copied();
    if let Some(t) = template {
        amb_library::import::check_template(t)?;
    }
    let mut failed = Vec::new();
    let small = options.contains_key("--small-copy");
    let mut folder = amb_ops::OutFolder::open(dir, inputs.iter().map(Path::new));
    let mut planned = Vec::new();
    for (i, input) in inputs.iter().enumerate() {
        let input = Path::new(input);
        let stem = match template {
            Some(t) => amb_library::import::file_name(t, input, i as u32 + 1)?,
            None => input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("photo")
                .to_string(),
        };
        // Two photos with one name both stay, and only this photo's own
        // earlier export is replaced. The settings noted are never the same
        // as a batch export's or a conversion's: neither takes this as done.
        let (amb_ops::Place::Write(out) | amb_ops::Place::Done(out)) =
            folder.place(input, &stem, ext, "render", true, small);
        if dry_run {
            planned.push(amb_ops::export_batch::Job {
                source: input.to_path_buf(),
                out,
                folder: String::new(),
            });
            continue;
        }
        print!("[{}/{}] ", i + 1, inputs.len());
        let result = render(
            input,
            &out,
            options.get("--preset").copied(),
            options.get("--amount").copied(),
            options.get("--look").copied(),
            options.get("--calibration").copied(),
            options,
        );
        // One bad file doesn't stop the batch.
        match result {
            Ok(()) => folder.made(&out, input, "render", small),
            Err(e) => {
                println!("failed: {e}");
                failed.push(input.display().to_string());
            }
        }
    }
    if dry_run {
        crate::export_batch::would_write(&planned, &[], json);
        return Ok(());
    }
    if let Err(w) = folder.save() {
        println!("warning: {w}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {} failed: {}",
            failed.len(),
            inputs.len(),
            failed.join(", ")
        ))
    }
}

/// `--master`: the flat master's curve, refusing what doesn't go with one.
fn master_option(
    out: &Path,
    options: &BTreeMap<&str, &str>,
) -> Result<Option<amb_export::MasterCurve>, String> {
    use amb_export::Format;
    let master = match options.get("--master") {
        Some(m) => Some(
            amb_export::MasterCurve::from_name(m)
                .ok_or_else(|| format!("bad --master {m:?} (log or linear)"))?,
        ),
        None => None,
    };
    if master.is_some() {
        if let Some(f) = ["--format", "--bits", "--color-space", "--quality"]
            .into_iter()
            .find(|f| options.contains_key(f))
        {
            return Err(format!(
                "--master writes a 16-bit TIFF in ProPhoto; {f} doesn't apply to it"
            ));
        }
        if Format::from_path(out) != Some(Format::Tiff) {
            return Err(format!(
                "{}: a master is a 16-bit TIFF; name the file .tif",
                out.display()
            ));
        }
    }
    Ok(master)
}

pub(crate) fn export_settings(
    out: &Path,
    options: &BTreeMap<&str, &str>,
) -> Result<amb_export::ExportSettings, String> {
    use amb_export::{BitDepth, ExportSettings, Format, MetadataPolicy, Resize, Subsampling};
    let master = master_option(out, options)?;
    let format = match options.get("--format") {
        Some(f) => Format::from_name(f).ok_or_else(|| format!("unknown --format {f:?}"))?,
        None => Format::from_path(out).ok_or_else(|| {
            format!(
                "{}: unknown output type (use .jpg, .png, .tif, .webp, .avif, .exr or .jxl, or --format)",
                out.display()
            )
        })?,
    };
    let mut s = ExportSettings::new(format);
    s.master = master;
    let int = |key: &str| -> Result<Option<u32>, String> {
        options
            .get(key)
            .map(|v| v.parse::<u32>().map_err(|_| format!("bad {key} {v:?}")))
            .transpose()
    };
    let float = |key: &str| -> Result<Option<f64>, String> {
        options
            .get(key)
            .map(|v| v.parse::<f64>().map_err(|_| format!("bad {key} {v:?}")))
            .transpose()
    };
    if let Some(q) = int("--quality")? {
        s.quality = q.clamp(1, 100) as u8;
    }
    if let Some(b) = int("--bits")? {
        s.bit_depth =
            Some(BitDepth::from_bits(b).ok_or_else(|| format!("bad --bits {b} (8, 16 or 32)"))?);
    }
    if let Some(cs) = options.get("--color-space") {
        s.color_space = amb_color::space::OutputSpace::from_id(cs).ok_or_else(|| {
            format!("unknown --color-space {cs:?} (srgb, p3, adobergb, prophoto, rec2020)")
        })?;
    }
    if let Some(ss) = options.get("--subsampling") {
        s.subsampling = Some(match ss.replace(':', "").as_str() {
            "444" => Subsampling::S444,
            "422" => Subsampling::S422,
            "420" => Subsampling::S420,
            _ => return Err(format!("bad --subsampling {ss:?} (444, 422, 420)")),
        });
    }
    s.progressive = options.contains_key("--progressive");
    s.enlarge = options.contains_key("--enlarge");
    let sizes = [
        int("--long-edge")?.map(Resize::LongEdge),
        int("--short-edge")?.map(Resize::ShortEdge),
        int("--width")?.map(Resize::Width),
        int("--height")?.map(Resize::Height),
        float("--megapixels")?.map(Resize::Megapixels),
        float("--percent")?.map(Resize::Percent),
        options
            .get("--fit")
            .map(|v| {
                v.split_once(['x', 'X'])
                    .and_then(|(w, h)| Some(Resize::Fit(w.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| format!("bad --fit {v:?} (e.g. 2048x2048)"))
            })
            .transpose()?,
        options
            .get("--exact")
            .map(|v| {
                v.split_once(['x', 'X'])
                    .and_then(|(w, h)| Some(Resize::Exact(w.parse().ok()?, h.parse().ok()?)))
                    .filter(|r| !matches!(r, Resize::Exact(0, _) | Resize::Exact(_, 0)))
                    .ok_or_else(|| format!("bad --exact {v:?} (e.g. 1080x1350)"))
            })
            .transpose()?,
    ];
    let mut chosen = sizes.into_iter().flatten();
    if let Some(r) = chosen.next() {
        if chosen.next().is_some() {
            return Err("use only one of --long-edge, --short-edge, --width, --height, --fit, --exact, --megapixels, --percent".into());
        }
        s.resize = r;
    }
    if let Some(sh) = options.get("--sharpen") {
        s.sharpen = Some(amb_export::parse_sharpen(sh).ok_or_else(|| {
            format!("bad --sharpen {sh:?} (screen|matte|glossy[:low|standard|high])")
        })?);
    }
    if let Some(m) = options.get("--metadata") {
        s.metadata = MetadataPolicy::from_id(m)
            .ok_or_else(|| format!("bad --metadata {m:?} (all, no-location, copyright, none)"))?;
    }
    if let Some(size) = options.get("--max-size") {
        if format != Format::Jpeg {
            return Err("--max-size works with JPEG only".into());
        }
        s.max_bytes = Some(file_size("--max-size", size)?);
    }
    if let Some(size) = options.get("--small-copy") {
        s.small_copy = Some(file_size("--small-copy", size)?);
    }
    if let Some(speed) = int("--avif-speed")? {
        s.avif_speed = speed.clamp(1, 10) as u8;
    }
    if let Some(r) = options.get("--rating") {
        let r: u8 = r
            .parse()
            .ok()
            .filter(|r| (1..=5).contains(r))
            .ok_or_else(|| format!("bad --rating {r:?} (1 to 5)"))?;
        s.tags.rating = Some(r);
    }
    if let Some(k) = options.get("--keywords") {
        s.tags.keywords = k
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(String::from)
            .collect();
    }
    if let Some(w) = options.get("--watermark") {
        s.watermark = Some(crate::watermark::mark_from(w, options)?);
    }
    if let Some(b) = options.get("--border") {
        s.border = Some(if b.ends_with(".json") {
            let text = std::fs::read_to_string(b).map_err(|e| format!("{b}: {e}"))?;
            amb_export::border::Border::from_json(&text).map_err(|e| format!("{b}: {e}"))?
        } else {
            amb_export::border::Border::from_spec(b)?
        });
    }
    if let Some(c) = options.get("--border-caption") {
        let b = s
            .border
            .as_mut()
            .ok_or("--border-caption needs a --border with room at the bottom")?;
        let text = if c.trim().is_empty() {
            amb_export::border::DEFAULT_CAPTION
        } else {
            c
        };
        b.caption = Some(amb_export::border::Caption::new(text));
        // A frame of one width gets a deeper bottom for the caption.
        if b.bottom.is_none() {
            b.bottom = Some(b.width * 3.0);
        }
        b.validate()?;
    }
    Ok(s)
}

/// A file size: "500k", "2M", "2.5mb" or bytes.
fn file_size(key: &str, size: &str) -> Result<u64, String> {
    let lower = size.trim().to_ascii_lowercase();
    let lower = lower.strip_suffix('b').unwrap_or(&lower);
    let (num, mult) = if let Some(n) = lower.strip_suffix('k') {
        (n, 1e3)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1e6)
    } else {
        (lower, 1.0)
    };
    num.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| (v * mult) as u64)
        .ok_or_else(|| format!("bad {key} {size:?} (e.g. 500k, 2M)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dng_without_a_sidecar_renders_its_own_edit() {
        // Lightroom keeps a DNG's edit inside it (the trial kit's DNGs too).
        let dir = std::env::temp_dir().join(format!("amb-cli-own-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = amb_testkit::patterns::generate("ramp").unwrap();
        let plain = dir.join("plain.dng");
        amb_testkit::dng::write(&plain, &img, &Default::default()).unwrap();
        let settings = std::collections::BTreeMap::from([(
            "Exposure2012".to_string(),
            amb_presets::Value::Number(1.0),
        )]);
        let xmp = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
        let edited = dir.join("edited.dng");
        let opts = amb_testkit::dng::DngOptions {
            xmp: Some(&xmp),
            ..Default::default()
        };
        amb_testkit::dng::write(&edited, &img, &opts).unwrap();
        assert_eq!(own_edit(&plain), None);
        assert_eq!(own_edit(&edited), Some(edited.display().to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
