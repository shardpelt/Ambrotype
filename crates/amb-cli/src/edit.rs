// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb edit` and `amb do`: undoable edits to a photo's sidecar.

use crate::*;

/// Read a JSON argument file, or stdin for `-`.
pub(crate) fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
            .map_err(|e| format!("stdin: {e}"))?;
        Ok(text)
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
    }
}

/// `amb edit`: returns what to print, so it can be tested without a process.
/// How an edit's report is printed.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Output {
    Text,
    /// Net changes only, one line each.
    Brief,
    Json,
}

pub(crate) fn report_output(
    report: &amb_protocol::edit::EditReport,
    output: Output,
) -> Result<String, String> {
    match output {
        Output::Json => serde_json::to_string_pretty(&report.to_json()).map_err(|e| e.to_string()),
        Output::Brief => Ok(report.to_brief()),
        Output::Text => Ok(report.to_text().trim_end().to_string()),
    }
}

pub(crate) fn edit_output(
    sidecar: &Path,
    commands: &str,
    out: Option<&Path>,
    dry_run: bool,
    ai_ok: bool,
    output: Output,
) -> Result<String, String> {
    // A sidecar that isn't written yet starts from the edit its photo keeps
    // inside (a DNG's, a JPEG's), not from nothing.
    let report = amb_library::edit::run_file(&amb_protocol::edit::EditRequest {
        sidecar,
        commands,
        out,
        dry_run,
        ai_ok,
    })
    .map_err(|e| e.to_string())?;
    report_output(&report, output)
}

pub(crate) fn edit(
    sidecar: &Path,
    commands: &str,
    out: Option<&Path>,
    dry_run: bool,
    ai_ok: bool,
    output: Output,
) -> Result<(), String> {
    let commands = read_input(commands)?;
    println!(
        "{}",
        edit_output(sidecar, &commands, out, dry_run, ai_ok, output)?
    );
    Ok(())
}

/// A refusal for a photo that isn't there (an `.xmp` itself may be new):
/// a typo in a name would otherwise leave an orphan sidecar.
pub(crate) fn photo_exists(target: &Path) -> Result<(), String> {
    let is_xmp = target
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xmp"));
    if is_xmp || target.is_file() {
        Ok(())
    } else {
        Err(format!("{}: no such photo", target.display()))
    }
}

/// `amb do`: a compact edit line on a photo (or its sidecar, an `.xmp`
/// itself), with a brief report.
pub(crate) fn do_edits(
    target: &Path,
    edits: &str,
    dry_run: bool,
    ai_ok: bool,
    json: bool,
) -> Result<String, String> {
    photo_exists(target)?;
    let commands = amb_library::edit::Commands {
        text: edits,
        compact: true,
        dry_run,
        ai_ok,
    };
    let report = amb_library::edit::run(target, &commands).map_err(|e| e.to_string())?;
    report_output(&report, if json { Output::Json } else { Output::Brief })
}
