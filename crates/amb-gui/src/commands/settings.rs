// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings, shortcuts, About and feedback.

use crate::*;

/// Where feedback goes: a pre-filled GitHub issue (nothing is sent until the
/// user submits it there).
pub(crate) const FEEDBACK_URL: &str = "https://github.com/shardpelt/Ambrotype/issues/new";

/// Or, for people without a GitHub account, an email to the project.
pub(crate) const FEEDBACK_EMAIL: &str = "ambrotypeapp@gmail.com";

/// A pre-filled email with the feedback.
fn feedback_mailto(kind: &str, title: &str, body: &str) -> String {
    format!(
        "mailto:{FEEDBACK_EMAIL}?subject={}&body={}",
        percent_encode(&format!("[Ambrotype {kind}] {}", title.trim())),
        percent_encode(body)
    )
}

/// `body` cut to `max` bytes (whole characters), saying so.
fn shortened(mut body: String, max: usize) -> String {
    if body.len() > max {
        let mut cut = max;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body.truncate(cut);
        body.push_str("\n… (shortened; Copy report in the Feedback dialog has all of it)");
    }
    body
}

pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The feedback text that would be sent (shown to the user before opening).
#[tauri::command]
pub(crate) fn feedback_body(
    kind: String,
    text: String,
    include_context: bool,
    state: tauri::State<'_, AppState>,
) -> String {
    let mut body = format!("**Kind:** {kind}\n\n{}\n", text.trim());
    if include_context {
        body.push_str("\n**Context** (added by Ambrotype; no photo is attached)\n");
        match state.session.lock().ok().as_ref().and_then(|g| g.as_ref()) {
            Some(s) => body.push_str(&s.feedback_context(true)),
            None => body.push_str(&format!(
                "- Ambrotype {} on {} ({}), no photo open\n",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
        }
    }
    body
}

/// The new-issue address for a piece of feedback. It goes through the
/// repository's issue forms (`.github/ISSUE_TEMPLATE`): their labels apply
/// for anyone, where a `labels=` in the address only works for maintainers.
/// The text fills the form's first box (`what`).
fn feedback_url(kind: &str, title: &str, body: &str) -> String {
    let template = if kind == "Idea" {
        "feature.yml"
    } else {
        "bug.yml"
    };
    let mut url = format!(
        "{FEEDBACK_URL}?template={template}&title={}&what={}",
        percent_encode(&format!("[{kind}] {}", title.trim())),
        percent_encode(body)
    );
    if template == "bug.yml" {
        url.push_str(&format!(
            "&system={}&version={}",
            percent_encode(&format!(
                "{} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
            percent_encode(env!("CARGO_PKG_VERSION"))
        ));
    }
    url
}

/// Open the pre-filled GitHub issue in the browser, or (`email`) a
/// pre-filled email in the user's mail app.
#[tauri::command]
pub(crate) fn open_feedback(
    app: tauri::AppHandle,
    kind: String,
    title: String,
    body: String,
    email: Option<bool>,
) -> Res<()> {
    // Keep addresses within what browsers, GitHub and mail apps accept
    // (some mail apps stop at about 2000 characters).
    let url = if email.unwrap_or(false) {
        feedback_mailto(&kind, &title, &shortened(body, 1500))
    } else {
        feedback_url(&kind, &title, &shortened(body, 6000))
    };
    app.opener().open_url(url, None::<&str>).map_err(Into::into)
}

/// The keyboard shortcuts the user changed (the UI knows the defaults).
#[tauri::command]
pub(crate) fn keybindings(state: tauri::State<'_, AppState>) -> Res<keys::Bindings> {
    state.prefs(|p| p.keybindings.clone())
}

#[tauri::command]
pub(crate) fn set_keybindings(
    bindings: keys::Bindings,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let clean = keys::validate(&bindings)?;
    state.change_prefs(|p| p.keybindings = clean)?;
    Ok(())
}

/// Save the changed shortcuts to a file chosen in a dialog, to share.
#[tauri::command]
pub(crate) async fn save_shortcuts(
    bindings: keys::Bindings,
    app: tauri::AppHandle,
) -> Res<Option<String>> {
    let text = keys::to_file(&bindings)?;
    let Some(path) = app
        .dialog()
        .file()
        .set_title("Save your keyboard shortcuts")
        .set_file_name("shortcuts.json")
        .add_filter("Shortcut sets", &["json"])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path.display().to_string()))
}

/// Read a shared shortcuts file chosen in a dialog (the editor checks its
/// actions and applies it).
#[tauri::command]
pub(crate) async fn load_shortcuts(app: tauri::AppHandle) -> Res<Option<keys::Bindings>> {
    let Some(path) = app
        .dialog()
        .file()
        .set_title("Load keyboard shortcuts")
        .add_filter("Shortcut sets", &["json"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    keys::from_file(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()).into())
}

#[derive(Serialize)]
pub(crate) struct SettingsInfo {
    pub(crate) version: &'static str,
    pub(crate) folder: Option<String>,
}

/// For the Settings dialog: the app version and where its settings live.
#[tauri::command]
pub(crate) fn settings_info(state: tauri::State<'_, AppState>) -> SettingsInfo {
    let folder = state
        .config_path
        .lock()
        .ok()
        .and_then(|p| Some(p.as_ref()?.parent()?.display().to_string()));
    SettingsInfo {
        version: env!("CARGO_PKG_VERSION"),
        folder,
    }
}

/// Where the source code is (the GPL's "corresponding source").
pub(crate) const SOURCE_URL: &str = "https://github.com/shardpelt/Ambrotype";

/// For Settings → About: the licence and notices, built into the app so
/// they can be read offline.
#[tauri::command]
pub(crate) fn about_text(which: String) -> Res<&'static str> {
    match which.as_str() {
        "licence" => Ok(include_str!("../../../../LICENSE")),
        "notice" => Ok(include_str!("../../../../NOTICE")),
        _ => Err(format!("no text {which:?}").into()),
    }
}

#[tauri::command]
pub(crate) fn open_source_page(app: tauri::AppHandle) -> Res<()> {
    app.opener()
        .open_url(SOURCE_URL, None::<&str>)
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) fn open_settings_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let folder = settings_info(state)
        .folder
        .ok_or("the settings folder isn't available")?;
    std::fs::create_dir_all(&folder)?;
    app.opener()
        .open_path(folder, None::<&str>)
        .map_err(Into::into)
}

// ---------------------------------------------------------------- custom interfaces

/// Where installed custom interfaces live: `interfaces/<name>/` in the settings folder.
pub(crate) fn interfaces_dir(state: &AppState) -> Res<PathBuf> {
    let path = state.config_path.lock()?;
    path.as_ref()
        .and_then(|p| p.parent())
        .map(|d| d.join("interfaces"))
        .ok_or_else(|| "the settings folder isn't available".into())
}

#[derive(Serialize)]
pub(crate) struct InterfaceEntry {
    pub(crate) path: PathBuf,
    #[serde(flatten)]
    pub(crate) manifest: crate::interface::Manifest,
}

#[derive(Serialize)]
pub(crate) struct Interfaces {
    /// The one chosen, if not the built-in.
    pub(crate) active: Option<PathBuf>,
    pub(crate) installed: Vec<InterfaceEntry>,
    pub(crate) folder: PathBuf,
}

#[tauri::command]
pub(crate) fn interfaces(state: tauri::State<'_, AppState>) -> Res<Interfaces> {
    let folder = interfaces_dir(state.inner())?;
    let mut installed: Vec<InterfaceEntry> = std::fs::read_dir(&folder)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| crate::interface::is_interface(p))
                .map(|path| InterfaceEntry {
                    manifest: crate::interface::manifest(&path),
                    path,
                })
                .collect()
        })
        .unwrap_or_default();
    installed.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Interfaces {
        active: state.prefs(|p| p.interface.clone())?,
        installed,
        folder,
    })
}

/// Show a custom interface (a folder with an `index.html`), or the built-in
/// one with none. The window switches at once; the choice is kept.
#[tauri::command]
pub(crate) fn set_interface(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: Option<String>,
) -> Res<()> {
    let dir = path.map(PathBuf::from);
    if let Some(d) = &dir {
        if !crate::interface::is_interface(d) {
            return Err(format!("{} has no index.html", d.display()).into());
        }
    }
    state.change_prefs(|p| p.interface = dir.clone())?;
    show_interface(&app, dir)
}

/// Point the window at a custom interface, or the built-in one with none.
pub(crate) fn show_interface(app: &tauri::AppHandle, dir: Option<PathBuf>) -> Res<()> {
    let custom = dir.is_some();
    crate::interface::set_active(dir);
    // The photo that's open opens again in the new page, edits and all.
    let state = app.state::<AppState>();
    let open = state
        .session
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.path.display().to_string()));
    if let (Some(path), Ok(mut initial)) = (open, state.initial_path.lock()) {
        initial.get_or_insert(path);
    }
    // The built-in interface puts up its own menus when it loads.
    if custom {
        crate::commands::menu::interface_menu(app)?;
    }
    let url = if custom {
        crate::interface::custom_url()
    } else {
        crate::interface::builtin_url()
    };
    let window = app.get_webview_window("main").ok_or("no main window")?;
    window
        .navigate(url.parse().map_err(|e| format!("{e}"))?)
        .map_err(Into::into)
}

/// What sharing the interface in `path` to the hub would send.
#[tauri::command]
pub(crate) async fn interface_share_plan(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Res<crate::plugins::SharePlan> {
    let index = crate::commands::hub::hub_index(state.inner());
    crate::share_gate::inside(Path::new(&path), &interfaces_dir(state.inner())?)?;
    let plan = tauri::async_runtime::spawn_blocking(move || {
        crate::interface::share_plan(Path::new(&path), &index)
    })
    .await??;
    Ok(state.share_gate.show(plan))
}

/// Share an interface as a pull request to the hub, like a plugin: with the
/// GitHub CLI, or in the browser (GitHub's upload page, with the folder shown).
#[tauri::command]
pub(crate) async fn share_interface(
    path: String,
    browser: bool,
    fingerprint: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<String> {
    let index = crate::commands::hub::hub_index(state.inner());
    let folder = path.clone();
    crate::share_gate::inside(Path::new(&path), &interfaces_dir(state.inner())?)?;
    let plan = tauri::async_runtime::spawn_blocking(move || {
        crate::interface::share_plan(Path::new(&path), &index)
    })
    .await??;
    state.share_gate.allow(&plan, &fingerprint)?;
    let url = if browser {
        plan.upload_url
    } else {
        tauri::async_runtime::spawn_blocking(move || crate::plugins::share(&plan)).await??
    };
    if browser {
        let _ = app.opener().open_path(folder, None::<&str>);
    }
    app.opener().open_url(url.clone(), None::<&str>)?;
    Ok(url)
}

#[tauri::command]
pub(crate) async fn pick_interface_folder(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose an interface folder (with an index.html)")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[tauri::command]
pub(crate) fn open_interfaces_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Res<()> {
    let folder = interfaces_dir(state.inner())?;
    std::fs::create_dir_all(&folder)?;
    app.opener()
        .open_path(folder.display().to_string(), None::<&str>)
        .map_err(Into::into)
}

/// Use the monitor profile chosen in Settings, reading the desktop's
/// profile for the window's monitor when it is Automatic. Runs on the main
/// (GTK) thread. Says whether what is in use changed.
pub(crate) fn recheck_monitor(app: &tauri::AppHandle) -> (monitor::Status, bool) {
    let choice = app
        .state::<AppState>()
        .prefs(|p| p.monitor.clone())
        .unwrap_or_default();
    let desktop = (choice == monitor::Choice::Auto)
        .then(|| window_centre(app))
        .flatten()
        .and_then(|(x, y)| monitor::desktop_profile(x, y));
    monitor::update(&choice, desktop)
}

/// The middle of the main window, in logical pixels.
fn window_centre(app: &tauri::AppHandle) -> Option<(i32, i32)> {
    let w = app.get_webview_window("main")?;
    let (pos, size, scale) = (
        w.outer_position().ok()?,
        w.outer_size().ok()?,
        w.scale_factor().ok()?,
    );
    let x = (pos.x as f64 + size.width as f64 / 2.0) / scale;
    let y = (pos.y as f64 + size.height as f64 / 2.0) / scale;
    Some((x as i32, y as i32))
}

/// `recheck_monitor` from a command: on the main thread, waited for.
async fn recheck_monitor_now(app: tauri::AppHandle) -> Res<monitor::Status> {
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(recheck_monitor(&handle).0);
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())
    })
    .await?
    .map_err(Into::into)
}

/// The monitor profile in use (Settings), found again.
#[tauri::command]
pub(crate) async fn monitor_profile(app: tauri::AppHandle) -> Res<monitor::Status> {
    recheck_monitor_now(app).await
}

/// Choose how the preview matches the monitor; returns what is in use.
#[tauri::command]
pub(crate) async fn set_monitor_profile(
    choice: monitor::Choice,
    app: tauri::AppHandle,
) -> Res<monitor::Status> {
    {
        let state = app.state::<AppState>();
        state.change_prefs(|p| p.monitor = choice)?;
    }
    recheck_monitor_now(app).await
}

#[tauri::command]
pub(crate) async fn pick_monitor_profile(app: tauri::AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose your monitor's colour profile")
        .add_filter("ICC profiles", &["icc", "icm", "ICC", "ICM"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn feedback_by_email_needs_no_account() {
        let url = super::feedback_mailto("Bug", " It crashes ", "Line 1\nLine & 2");
        assert!(
            url.starts_with("mailto:ambrotypeapp@gmail.com?subject="),
            "{url}"
        );
        assert!(
            url.contains("%5BAmbrotype%20Bug%5D%20It%20crashes&body=Line%201%0ALine%20%26%202"),
            "{url}"
        );
        let long = super::shortened("é".repeat(1000), 1501);
        assert!(long.len() < 1600 && long.ends_with("all of it)"), "{long}");
    }

    /// The address names an issue form that exists, and fields it has.
    #[test]
    fn feedback_fills_the_repository_issue_forms() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/ISSUE_TEMPLATE");
        for (kind, template) in [
            ("Bug", "bug.yml"),
            ("Idea", "feature.yml"),
            ("Slow", "bug.yml"),
        ] {
            let url = super::feedback_url(kind, " It crashes ", "Line 1\nLine & 2");
            assert!(url.starts_with(super::FEEDBACK_URL), "{url}");
            assert!(url.contains(&format!("template={template}&")), "{url}");
            assert!(
                url.contains(&format!("title=%5B{kind}%5D%20It%20crashes&")),
                "{url}"
            );
            assert!(url.contains("what=Line%201%0ALine%20%26%202"), "{url}");
            assert!(!url.contains("labels="), "{url}");
            let form = std::fs::read_to_string(root.join(template)).unwrap();
            for field in url.split('&').skip(2).map(|p| p.split('=').next().unwrap()) {
                assert!(
                    form.contains(&format!("id: {field}\n")),
                    "{template} has no field {field}"
                );
            }
        }
    }
}

/// Puts the window in or out of full screen (the slideshow); returns whether
/// it was full screen before.
#[tauri::command]
pub(crate) fn window_fullscreen(on: bool, app: tauri::AppHandle) -> Res<bool> {
    let window = app.get_webview_window("main").ok_or("no main window")?;
    let was = window.is_fullscreen()?;
    window.set_fullscreen(on)?;
    Ok(was)
}
