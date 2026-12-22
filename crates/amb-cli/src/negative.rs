// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb negative`: film stocks and a negative's conversion.

use crate::*;

pub(crate) fn negative_stocks(json: bool) {
    use amb_engine::negative::STOCKS;
    use amb_presets::stocks::texture;
    if json {
        let list: Vec<serde_json::Value> = STOCKS
            .iter()
            .filter_map(|s| {
                let t = texture(s.id)?;
                Some(serde_json::json!({
                    "id": s.id,
                    "name": s.name,
                    "black_and_white": s.black_and_white,
                    "description": s.description,
                    "grain_amount": t.grain_amount,
                    "grain_size": t.grain_size,
                    "grain_roughness": t.grain_roughness,
                    "halation": t.halation,
                    "bloom": t.bloom,
                }))
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&list).expect("serialises")
        );
        return;
    }
    for s in STOCKS {
        let Some(t) = texture(s.id) else { continue };
        println!(
            "{:<22} {:<22} {}{}\n{:<45}grain {} (size {}, roughness {}), halation {}, bloom {}",
            s.id,
            s.name,
            if s.black_and_white { "[B&W] " } else { "" },
            s.description,
            "",
            t.grain_amount,
            t.grain_size,
            t.grain_roughness,
            t.halation,
            t.bloom
        );
    }
    println!(
        "\nUse with: amb:NegativeConvert=True, amb:FilmStock=<id> (e.g. in a preset or `amb edit`)."
    );
}

/// `amb negative analyze`: per-frame analysis and the roll median, as `amb:` settings.
pub(crate) fn negative_analyze(
    raws: &[&str],
    out: Option<&Path>,
    slides: bool,
    json: bool,
) -> Result<(), String> {
    use amb_engine::negative::{self, Analysis, NegativeType};
    if let Some(out) = out {
        let sources: Vec<&Path> = raws.iter().map(Path::new).collect();
        amb_ops::output::refuse_own_files(&sources, out)?;
    }
    let kind = if slides {
        NegativeType::Positive
    } else {
        NegativeType::Color
    };
    let k = amb_engine::negative::DEFAULT_STRENGTHS;
    let mut frames: Vec<Analysis> = Vec::new();
    let mut readouts: Vec<serde_json::Value> = Vec::new();
    for raw in raws {
        let img = amb_engine::raw::load(Path::new(raw)).map_err(|e| format!("{raw}: {e}"))?;
        let a = negative::analyze_as(&img.rgb, img.width, img.height, kind, &k);
        let whole = negative::Scan {
            rgb: &img.rgb,
            width: img.width,
            height: img.height,
        };
        let stats = negative::scan_stats(whole, &a);
        readouts.push(
            serde_json::json!({ "photo": raw, "range": stats.range, "clipped": stats.clipped }),
        );
        if !json {
            println!(
                "{raw}: base {:.4} {:.4} {:.4} | shadow density {:.3} {:.3} {:.3} | highlight density {:.3} {:.3} {:.3} | midtone {:.3} | range {:.2} {:.2} {:.2} D | clipped {:.1} %",
                a.base[0],
                a.base[1],
                a.base[2],
                a.density_low[0],
                a.density_low[1],
                a.density_low[2],
                a.density_high[0],
                a.density_high[1],
                a.density_high[2],
                a.midtone,
                stats.range[0],
                stats.range[1],
                stats.range[2],
                stats.clipped * 100.0
            );
        }
        frames.push(a);
    }
    let mut settings = amb_ops::negative::frozen(&frames);
    if slides {
        settings.insert(
            "amb:NegativeType".into(),
            amb_presets::Value::Text("positive".into()),
        );
    }
    if json {
        let map: serde_json::Map<String, serde_json::Value> = settings
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    amb_presets::Value::Bool(b) => serde_json::Value::Bool(*b),
                    amb_presets::Value::Text(t) => serde_json::json!(t),
                    other => serde_json::json!(other.as_f64()),
                };
                (k.clone(), value)
            })
            .collect();
        let mut map = map;
        map.insert("frames".into(), readouts.into());
        println!(
            "{}",
            serde_json::to_string_pretty(&map).expect("serialises")
        );
    } else if frames.len() > 1 {
        println!("roll median over {} frames", frames.len());
    }
    if let Some(out) = out {
        settings.insert(
            "Name".into(),
            amb_presets::Value::Alt(vec![("x-default".into(), "Negative roll".into())]),
        );
        let packet = amb_presets::xmp_writer::write_packet(&settings, amb_presets::is_signed_tag);
        amb_presets::files::write_atomic(out, packet.as_bytes())
            .map_err(|e| format!("{}: {e}", out.display()))?;
        if !json {
            println!(
                "wrote {} (apply with `amb render <RAW> <OUT> --preset {}`; add amb:FilmStock to pick a look)",
                out.display(),
                out.display()
            );
        }
    }
    Ok(())
}

/// `amb negative sync`: one conversion for a roll (roll baseline): each
/// scene's median, odd frames their own; `--apply` writes every sidecar.
pub(crate) fn negative_sync(
    photos: &[&str],
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<(), String> {
    use amb_ops::negative::{RollOptions, analyze_files, commands, roll};
    let paths: Vec<&Path> = photos.iter().map(Path::new).collect();
    let baseline = match options.get("--baseline") {
        Some(b) => Some(
            paths
                .iter()
                .position(|p| *p == Path::new(b))
                .ok_or_else(|| format!("--baseline {b} is not one of the photos"))?,
        ),
        None => None,
    };
    let o = RollOptions {
        scenes: !options.contains_key("--no-scenes"),
        odd: !options.contains_key("--no-odd"),
        own_midtone: options.contains_key("--own-midtone"),
        baseline,
    };
    let analyzed = analyze_files(&paths);
    for (p, why) in &analyzed.failed {
        eprintln!("left out: {} ({why})", p.display());
    }
    if analyzed.analyses.is_empty() {
        return Err(analyzed
            .failed
            .first()
            .map_or("no frames to sync".into(), |f| f.1.clone()));
    }
    // The frames that worked; the baseline is one of them or an error.
    let o =
        RollOptions {
            baseline: match o.baseline {
                Some(b) => Some(analyzed.kept.iter().position(|&k| k == b).ok_or_else(|| {
                    format!("--baseline {} could not be read", paths[b].display())
                })?),
                None => None,
            },
            ..o
        };
    let paths: Vec<&Path> = analyzed.kept.iter().map(|&i| paths[i]).collect();
    let plan = roll(&analyzed.analyses, &o);
    let apply = options.contains_key("--apply");
    let mut written = Vec::new();
    let mut failed = 0;
    if apply {
        for (photo, frame) in paths.iter().zip(&plan) {
            // One photo's error doesn't stop the roll.
            let one = || -> Result<String, String> {
                crate::edit::photo_exists(photo)?;
                let mut edit = amb_library::edit::load(photo).map_err(|e| e.to_string())?;
                edit.state
                    .execute_grouped("Sync negative roll", &commands(&frame.settings))
                    .map_err(|e| e.to_string())?;
                edit.save().map_err(|e| e.to_string())?;
                Ok(edit.sidecar.display().to_string())
            };
            match one() {
                Ok(sidecar) => written.push(sidecar),
                Err(e) => {
                    eprintln!("{e}");
                    failed += 1;
                }
            }
        }
    }
    let outcome = || match failed {
        0 => Ok(()),
        n => Err(format!("{n} photo(s) not written")),
    };
    if json {
        let frames: Vec<serde_json::Value> = paths
            .iter()
            .zip(&plan)
            .map(|(p, f)| {
                serde_json::json!({
                    "photo": p.display().to_string(),
                    "scene": f.scene,
                    "odd": f.odd,
                    "settings": f.settings,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "frames": frames, "written": written })
            )
            .map_err(|e| e.to_string())?
        );
        return outcome();
    }
    for (p, f) in paths.iter().zip(&plan) {
        println!(
            "{}: scene {}{}",
            p.display(),
            f.scene + 1,
            if f.odd { ", odd: keeps its own" } else { "" }
        );
    }
    println!(
        "{}",
        if apply {
            format!("wrote {} sidecar(s)", written.len())
        } else {
            "not applied (add --apply)".into()
        }
    );
    outcome()
}

/// `amb negative probe`: the range and clipping of a negative as its edit
/// converts it, and the density and zone at a point of the photo as shown
/// (`--at X,Y`, fractions from the top left).
pub(crate) fn negative_probe(
    photo: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<String, String> {
    use amb_engine::raw;
    let at = parse_at(options.get("--at").ok_or("probe needs --at X,Y (0 to 1)")?)?;
    let source = amb_engine::source_path(photo);
    let img = raw::load(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let orientation = img.metadata.orientation;
    let mut img = raw::downscale(&img, PROBE_EDGE);
    let sidecar = amb_engine::sidecar_path(photo);
    let edit = options
        .get("--preset")
        .map(|p| p.to_string())
        .or_else(|| sidecar.is_file().then(|| sidecar.display().to_string()));
    let (develop, ..) = develop_settings(&mut img, edit.as_deref(), None, None, None, options)?;
    let stored = amb_export::geometry::stored_fraction(orientation, at[0], at[1]);
    let readout =
        amb_engine::pipeline::negative_readout(&img, &develop, Some([stored.0, stored.1]))
            .ok_or("The film negative conversion is off for this photo (amb:NegativeConvert).")?;
    if json {
        return serde_json::to_string_pretty(&readout).map_err(|e| e.to_string());
    }
    let (s, p) = (readout.stats, readout.probe.ok_or("no probe")?);
    Ok(format!(
        "range {:.2} {:.2} {:.2} D | clipped at scan {:.1} %\nat {:.3},{:.3}: zone {} | density {:.2} {:.2} {:.2}",
        s.range[0],
        s.range[1],
        s.range[2],
        s.clipped * 100.0,
        at[0],
        at[1],
        amb_engine::negative::ZONE_NAMES[usize::from(p.zone)],
        p.density[0],
        p.density[1],
        p.density[2]
    ))
}

/// The long edge a probe develops the scan at: the editor's preview size.
const PROBE_EDGE: usize = 1024;

/// `X,Y` as two fractions of the photo.
fn parse_at(text: &str) -> Result<[f64; 2], String> {
    let bad = || format!("--at wants X,Y as fractions of the photo (0 to 1), not {text:?}");
    let (x, y) = text.split_once(',').ok_or_else(bad)?;
    let x: f64 = x.trim().parse().map_err(|_| bad())?;
    let y: f64 = y.trim().parse().map_err(|_| bad())?;
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err(bad());
    }
    Ok([x, y])
}

/// `amb negative strip`, `ring`, `wedge` and `pick` (`kind`): the photo printed
/// several ways on one PNG (`amb_ops::darkroom`), one cell per line in the
/// text.
pub(crate) fn negative_aid(
    kind: &str,
    photo: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<String, String> {
    use amb_ops::darkroom::{
        PickOptions, RingOptions, StripOptions, WedgeOptions, pick_pair, ring_around,
        sidecar_settings, step_wedge, test_strip,
    };
    let out = options
        .get("--out")
        .ok_or("this needs --out FILE.png (the sheet)")?;
    crate::render::refuse_own_files(photo, Path::new(out))?;
    let number = |name: &str| -> Result<Option<f64>, String> {
        options
            .get(name)
            .map(|v| {
                v.parse::<f64>()
                    .map_err(|_| format!("{name} {v:?}: a number"))
            })
            .transpose()
    };
    let size = number("--size")?.map(|v| v as u32);
    let settings = sidecar_settings(photo)?;
    let progress = crate::progress::line(json, |n, total| format!("{n}/{total} prints"));
    let setting = options.get("--setting").map(|s| s.to_string());
    let aid = match kind {
        "ring" => {
            let d = RingOptions::default();
            let o = RingOptions {
                step: number("--step")?.unwrap_or(d.step),
                size: size.unwrap_or(d.size),
                ..d
            };
            ring_around(photo, &settings, &o, &progress)?
        }
        "wedge" => {
            let d = WedgeOptions::default();
            let o = WedgeOptions {
                steps: number("--steps")?.map_or(d.steps, |v| v as usize),
                step: number("--step")?.unwrap_or(d.step),
                size: size.unwrap_or(d.size),
            };
            step_wedge(photo, &settings, &o, &progress)?
        }
        "pick" => {
            let d = PickOptions::default();
            let o = PickOptions {
                setting,
                value: number("--value")?,
                step: number("--step")?,
                size: size.unwrap_or(d.size),
            };
            pick_pair(photo, &settings, &o, &progress)?
        }
        _ => {
            let d = StripOptions::default();
            let o = StripOptions {
                steps: number("--steps")?.map_or(d.steps, |v| v as usize),
                step: number("--step")?.unwrap_or(d.step),
                setting,
                size: size.unwrap_or(d.size),
            };
            test_strip(photo, &settings, &o, &progress)?
        }
    };
    amb_presets::files::write_atomic(Path::new(out), &aid.png()?)
        .map_err(|e| format!("{out}: {e}"))?;
    if json {
        return serde_json::to_string_pretty(&aid).map_err(|e| e.to_string());
    }
    let mut lines = vec![format!("wrote {out} ({} x {} px)", aid.width, aid.height)];
    for c in &aid.cells {
        let changes: Vec<String> = c
            .changes
            .iter()
            .map(|(k, v)| format!("{k}={v:.2}"))
            .collect();
        lines.push(format!("{:<14} {}", c.label, changes.join(" ")));
    }
    Ok(lines.join("\n"))
}

/// A zone as `5` or `V` (0 to X).
fn parse_zone(text: &str) -> Result<u8, String> {
    let names = amb_engine::negative::ZONE_NAMES;
    let by_name = names.iter().position(|n| n.eq_ignore_ascii_case(text));
    let by_number = text
        .parse::<u8>()
        .ok()
        .filter(|n| usize::from(*n) < names.len());
    by_number
        .or(by_name.map(|i| i as u8))
        .ok_or_else(|| format!("--zone wants 0 to 10 or 0 to X (Roman), not {text:?}"))
}

/// `amb negative place`: the exposure that prints the spot at `--at` in
/// `--zone` (`amb_ops::darkroom::place_in_zone`), from the sidecar's edit.
/// Nothing is written.
pub(crate) fn negative_place(
    photo: &Path,
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<String, String> {
    use amb_ops::darkroom::{PlaceOptions, place_in_zone, sidecar_settings};
    let at = parse_at(options.get("--at").ok_or("place needs --at X,Y (0 to 1)")?)?;
    let zone = parse_zone(
        options
            .get("--zone")
            .ok_or("place needs --zone N (0 to X)")?,
    )?;
    let d = PlaceOptions::default();
    let size = match options.get("--size") {
        Some(v) => v.parse().map_err(|_| format!("--size {v:?}: a number"))?,
        None => d.size,
    };
    let o = PlaceOptions {
        at,
        zone,
        setting: options.get("--setting").map(|s| s.to_string()),
        size,
    };
    let progress = crate::progress::line(json, |n, total| format!("{n}/{total} prints"));
    let p = place_in_zone(photo, &sidecar_settings(photo)?, &o, &progress)?;
    if json {
        return serde_json::to_string_pretty(&p).map_err(|e| e.to_string());
    }
    let name = |z: f64| amb_engine::negative::ZONE_NAMES[z.round().clamp(0.0, 10.0) as usize];
    Ok(format!(
        "{} {:.2} -> {:.2}\nzone {} ({:.1}) -> {} ({:.1}){}",
        p.setting,
        p.from,
        p.to,
        name(p.zone_before),
        p.zone_before,
        name(p.zone_after),
        p.zone_after,
        if p.reached {
            ""
        } else {
            "\nThe setting's range ends before this zone."
        }
    ))
}

/// `amb negative split`: a half-frame or strip scan into its frames.
pub(crate) fn negative_split(
    photo: &Path,
    options: &BTreeMap<&str, &str>,
    dry_run: bool,
    json: bool,
) -> Result<(), String> {
    use amb_engine::negative::frames::Layout;
    let count = match options.get("--frames") {
        Some(v) => Some(
            v.parse::<usize>()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or_else(|| format!("--frames {v:?}: a number, 1 or more"))?,
        ),
        None => None,
    };
    let layout = if options.contains_key("--half") {
        if count.is_some() {
            return Err("--half is two frames; leave out --frames".into());
        }
        Layout::Half
    } else {
        Layout::Strip { count }
    };
    let report = amb_ops::frames::split(photo, &amb_ops::frames::Options { layout, dry_run })?;
    if json {
        return print_json(&serde_json::to_value(&report).map_err(|e| e.to_string())?);
    }
    for (i, f) in report.frames.iter().enumerate() {
        println!(
            "frame {}: {}  crop {:.4} {:.4} {:.4} {:.4}",
            i + 1,
            f.path.display(),
            f.crop[0],
            f.crop[1],
            f.crop[2],
            f.crop[3]
        );
    }
    if dry_run {
        println!("dry run: nothing written");
    }
    Ok(())
}
