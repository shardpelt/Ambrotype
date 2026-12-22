// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb sweep` (the Lightroom measurement kit) and `amb testimage`.

use crate::*;

pub(crate) fn selected_plan(groups: Option<&[&str]>) -> Result<Vec<amb_testkit::Sweep>, String> {
    let plan = amb_testkit::default_plan();
    let Some(groups) = groups else {
        return Ok(plan);
    };
    let known: Vec<&str> = plan.iter().map(|s| s.group).collect();
    if let Some(bad) = groups.iter().find(|g| !known.contains(g)) {
        let mut known = known;
        known.dedup();
        return Err(format!(
            "unknown sweep group {bad:?}; known: {}",
            known.join(", ")
        ));
    }
    Ok(plan
        .into_iter()
        .filter(|s| groups.contains(&s.group))
        .collect())
}

pub(crate) fn sweep_plan(groups: Option<&[&str]>, json: bool) -> Result<(), String> {
    let plan = selected_plan(groups)?;
    if json {
        let sweeps: Vec<_> = plan
            .iter()
            .map(|s| {
                serde_json::json!({
                    "group": s.group, "tag": s.tag, "values": s.values,
                    "extra": s.extra.iter().map(|(k, v)| (k.clone(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>(),
                })
            })
            .collect();
        let steps: usize = plan.iter().map(|s| s.values.len()).sum();
        return print_json(&serde_json::json!({"sweeps": sweeps, "steps_per_image": steps}));
    }
    let mut steps = 0;
    for sweep in &plan {
        // A look (profile) shows its Amount too.
        let values: Vec<String> = sweep
            .values
            .iter()
            .map(|v| {
                let text = amb_testkit::value_text(v);
                match v.as_struct().and_then(|l| l.get("Amount")?.as_f64()) {
                    Some(a) => format!("{text} {}%", a * 100.0),
                    None => text,
                }
            })
            .collect();
        let extra: Vec<String> = sweep
            .extra
            .iter()
            .map(|(k, v)| format!("{k}={}", amb_testkit::value_text(v)))
            .collect();
        println!(
            "{:<14} {:<28} [{}]{}{}",
            sweep.group,
            sweep.tag,
            values.join(", "),
            if extra.is_empty() {
                String::new()
            } else {
                format!("  with {}", extra.join(", "))
            },
            if sweep.only.is_empty() {
                String::new()
            } else {
                format!("  ({} raws only)", sweep.only.join("/"))
            }
        );
        steps += sweep.values.len();
    }
    // Sweeps for some raw types only make the count a maximum.
    let at_most = if plan.iter().any(|s| !s.only.is_empty()) {
        "at most "
    } else {
        ""
    };
    println!(
        "\n{} sweeps, {at_most}{steps} steps per input image (+1 baseline)",
        plan.len()
    );
    Ok(())
}

pub(crate) fn sweep_generate(
    raws: &[&str],
    synthetic: Option<&str>,
    out: &Path,
    groups: Option<&[&str]>,
    json: bool,
) -> Result<(), String> {
    let plan = selected_plan(groups)?;
    let mut inputs: Vec<amb_testkit::Input> = raws
        .iter()
        .map(|r| amb_testkit::Input::Raw(PathBuf::from(r)))
        .collect();
    if let Some(patterns) = synthetic {
        inputs.extend(
            patterns
                .split(',')
                .map(|p| amb_testkit::Input::Synthetic(p.trim().to_string())),
        );
    }
    if inputs.is_empty() {
        return Err("give raw files and/or --synthetic <patterns>".into());
    }
    let summary = amb_testkit::generate(&inputs, &plan, out).map_err(|e| e.to_string())?;
    if json {
        return print_json(&serde_json::json!({
            "dir": out, "files": summary.files, "manifest": summary.manifest,
        }));
    }
    println!("wrote {} files to {}", summary.files, out.display());
    println!("manifest: {}", summary.manifest.display());
    println!(
        "next: import the folder into Lightroom Classic (Add, with 'read metadata'), then batch-export"
    );
    Ok(())
}

pub(crate) fn testimage(pattern: &str, out: &Path) -> Result<(), String> {
    let image = amb_testkit::patterns::generate(pattern).ok_or_else(|| {
        format!(
            "unknown pattern {pattern:?}; known: {}",
            amb_testkit::patterns::NAMES.join(", ")
        )
    })?;
    let opts = amb_testkit::dng::DngOptions {
        exposure_time: amb_testkit::patterns::exposure_time(pattern),
        ..Default::default()
    };
    if out.exists() {
        return Err(format!(
            "{} already exists; choose another name",
            out.display()
        ));
    }
    amb_testkit::dng::write(out, &image, &opts).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "wrote {}x{} {pattern} target to {}",
        image.width,
        image.height,
        out.display()
    );
    Ok(())
}
