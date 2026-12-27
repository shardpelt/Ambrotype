// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb print`: photos on pages of a paper size in a layout, as one PDF to
//! print (`amb_ops::print`); `--list` shows the papers and layouts.

use std::collections::BTreeMap;
use std::path::PathBuf;

use amb_ops::print::{Options, run};

use crate::print_json;

/// Print the photos named (folders: the photos in them) to a PDF.
pub(crate) fn print(
    args: &[&str],
    options: &BTreeMap<&str, &str>,
    json: bool,
) -> Result<(), String> {
    if options.contains_key("--list") {
        return list(json);
    }
    let out = options
        .get("--out")
        .ok_or("print needs --out FILE.pdf (or --list)")?;
    let d = Options::default();
    let num = |key: &str, default: f64| -> Result<f64, String> {
        match options.get(key) {
            Some(v) => v
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| format!("bad {key} {v:?} (a number of millimetres)")),
            None => Ok(default),
        }
    };
    let o = Options {
        photos: crate::organise::photos(args)?,
        paper: options.get("--paper").map_or(d.paper, |p| p.to_string()),
        landscape: options.contains_key("--landscape"),
        layout: options.get("--layout").map_or(d.layout, |p| p.to_string()),
        margin_mm: num("--margin", d.margin_mm)?,
        gap_mm: num("--gap", d.gap_mm)?,
        dpi: match options.get("--dpi") {
            Some(v) => v.parse().map_err(|_| format!("bad --dpi {v:?}"))?,
            None => d.dpi,
        },
        fill: options.contains_key("--fill"),
        rotate: !options.contains_key("--no-rotate"),
        captions: options.contains_key("--captions"),
        out: PathBuf::from(out),
    };
    let line = crate::progress::line(json, |done, total| format!("Printing… {done} of {total}"));
    let report = run(&o, &line)?;
    if json {
        return print_json(&serde_json::to_value(&report).map_err(|e| e.to_string())?);
    }
    println!(
        "wrote {} ({} photo(s), {} page(s)){}",
        report.out.display(),
        report.photos,
        report.pages,
        crate::render::lacking(&report.not_rendered)
    );
    Ok(())
}

/// The papers and layouts there are.
fn list(json: bool) -> Result<(), String> {
    let papers = amb_export::paper::papers();
    let layouts = amb_export::paper::layouts();
    if json {
        return print_json(&serde_json::json!({ "papers": papers, "layouts": layouts }));
    }
    println!("Papers:");
    for p in papers {
        println!(
            "  {:<8} {} ({} × {} mm)",
            p.id, p.label, p.width_mm, p.height_mm
        );
    }
    println!("Layouts:");
    for l in layouts {
        println!("  {:<9} {} ({} a page)", l.id, l.label, l.cells.len());
    }
    Ok(())
}
