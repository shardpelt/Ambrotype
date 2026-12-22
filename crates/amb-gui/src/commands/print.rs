// SPDX-License-Identifier: GPL-3.0-or-later
//! File → Print…: the papers and layouts to choose from, and the PDF
//! itself (`amb_ops::print`), saved where the user picks.

use crate::*;

#[derive(Serialize)]
pub(crate) struct PrintChoices {
    papers: &'static [amb_export::paper::Paper],
    layouts: &'static [amb_export::paper::Layout],
}

/// The papers and layouts the Print dialog offers (`data/papers.json`,
/// `data/print-layouts.json`).
#[tauri::command]
pub(crate) fn print_options() -> PrintChoices {
    PrintChoices {
        papers: amb_export::paper::papers(),
        layouts: amb_export::paper::layouts(),
    }
}

/// The Print dialog's choices, as `amb print`'s flags.
#[derive(Debug, Deserialize)]
pub(crate) struct PrintRequest {
    paths: Vec<String>,
    paper: String,
    landscape: bool,
    layout: String,
    margin_mm: f64,
    gap_mm: f64,
    captions: bool,
    fill: bool,
    rotate: bool,
}

/// The picked name with `.pdf`, which some Linux dialogs don't add. The dialog
/// didn't ask about that name, so a file that has it stays.
fn with_pdf(out: PathBuf) -> Result<PathBuf, String> {
    if out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Ok(out);
    }
    let mut name = out.into_os_string();
    name.push(".pdf");
    let out = PathBuf::from(name);
    if out.exists() {
        return Err(format!(
            "{} already exists; choose another name",
            out.display()
        ));
    }
    Ok(out)
}

/// The photos on pages in a PDF, saved where the user picks; `None` when
/// they cancel. Progress goes to the page as "print-progress".
#[tauri::command]
pub(crate) async fn print_pdf(
    app: tauri::AppHandle,
    options: PrintRequest,
    dir: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Res<Option<amb_ops::print::Report>> {
    let name = "print.pdf";
    let out = if let Some(t) = crate::uitest::current() {
        Some(t.out_dir.join(name))
    } else {
        let mut dialog = app.dialog().file();
        if let Some(d) = dir.filter(|d| Path::new(d).is_dir()) {
            dialog = dialog.set_directory(d);
        }
        dialog
            .set_title("Save the PDF")
            .set_file_name(name)
            .add_filter("PDF", &["pdf"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    };
    let Some(out) = out else {
        return Ok(None);
    };
    let out = with_pdf(out)?;
    crate::state::refuse_source_photo(&out)?;
    state.set_last_pdf(out.clone());
    let o = amb_ops::print::Options {
        photos: options.paths.iter().map(PathBuf::from).collect(),
        paper: options.paper,
        landscape: options.landscape,
        layout: options.layout,
        margin_mm: options.margin_mm,
        gap_mm: options.gap_mm,
        fill: options.fill,
        rotate: options.rotate,
        captions: options.captions,
        out,
        ..Default::default()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let progress = crate::progress::throttled(&app, "print-progress");
        Ok(Some(amb_ops::print::run(&o, &progress)?))
    })
    .await?
}

/// Show a PDF the dialog just saved in the system's viewer.
#[tauri::command]
pub(crate) fn print_open(
    app: tauri::AppHandle,
    path: String,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    if !state.is_last_pdf(Path::new(&path)) {
        return Err("only the PDF just saved can be opened from here".into());
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| format!("couldn't open it: {e}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_name_gets_pdf_and_never_a_file_that_is_there() {
        let dir = std::env::temp_dir().join(format!("amb-print-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("album.pdf");
        std::fs::write(&there, b"x").unwrap();
        // Picked by its own name, the dialog has asked.
        assert_eq!(with_pdf(there.clone()).unwrap(), there);
        assert_eq!(with_pdf(dir.join("a.b")).unwrap(), dir.join("a.b.pdf"));
        assert!(with_pdf(dir.join("album")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
