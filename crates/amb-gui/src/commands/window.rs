// SPDX-License-Identifier: GPL-3.0-or-later
//! The second window: the photo on another screen (`ui/viewer.html`). The
//! editor opens and closes it, and hears when the user closes it themselves.

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::*;

/// The second window's label (the capability lists it too).
const VIEWER: &str = "viewer";
/// Its size the first time, before the window-state plugin has one (px).
const VIEWER_SIZE: (f64, f64) = (1100.0, 760.0);

/// Opens or closes the second window; returns whether it is open after.
/// The editor hears `second-window-closed` when it is closed from its side.
#[tauri::command]
pub(crate) fn second_window(open: bool, app: tauri::AppHandle) -> Res<bool> {
    let existing = app.get_webview_window(VIEWER);
    if !open {
        if let Some(w) = existing {
            w.close()?;
        }
        return Ok(false);
    }
    if let Some(w) = existing {
        w.set_focus()?;
        return Ok(true);
    }
    let window = WebviewWindowBuilder::new(&app, VIEWER, WebviewUrl::App("viewer.html".into()))
        .title("Ambrotype — Viewer")
        .inner_size(VIEWER_SIZE.0, VIEWER_SIZE.1)
        .min_inner_size(320.0, 240.0)
        .background_color(tauri::window::Color(0x1b, 0x1c, 0x1f, 0xff))
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |e| {
        if matches!(e, WindowEvent::Destroyed) {
            let _ = handle.emit_to("main", "second-window-closed", ());
        }
    });
    Ok(true)
}

/// Whether the window with this label exists (the UI tests check it).
#[tauri::command]
pub(crate) fn window_open(label: String, app: tauri::AppHandle) -> bool {
    app.get_webview_window(&label).is_some()
}

/// Puts the second window in or out of full screen; returns whether it is
/// in full screen after. `None` flips it.
#[tauri::command]
pub(crate) fn second_window_fullscreen(on: Option<bool>, app: tauri::AppHandle) -> Res<bool> {
    let window = app
        .get_webview_window(VIEWER)
        .ok_or("the second window is not open")?;
    let on = on.unwrap_or(!window.is_fullscreen()?);
    window.set_fullscreen(on)?;
    Ok(on)
}
