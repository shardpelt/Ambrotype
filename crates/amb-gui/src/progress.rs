// SPDX-License-Identifier: GPL-3.0-or-later
//! Progress events for long editor commands, sent to the page at a pace it can draw.

use serde::Serialize;

/// The least time between two events of one job, in milliseconds (the last one always goes).
const EVENT_GAP_MS: u128 = 200;

/// Send `payload` to the page as `event`, at most every 200 ms; the call with `last` set always sends.
pub(crate) fn throttled_payload<P: Serialize + Clone + Send>(
    app: &tauri::AppHandle,
    event: &'static str,
) -> impl Fn(P, bool) + Send + Sync + 'static {
    use tauri::Emitter;
    let app = app.clone();
    let last = std::sync::Mutex::new(std::time::Instant::now());
    move |payload, last_one| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if last_one || last.elapsed().as_millis() > EVENT_GAP_MS {
            *last = std::time::Instant::now();
            let _ = app.emit(event, payload);
        }
    }
}

/// A progress callback that sends `[done, total]` to the page as `event`, at most every 200 ms (and always at the end).
pub(crate) fn throttled(
    app: &tauri::AppHandle,
    event: &'static str,
) -> impl Fn(usize, usize) + Send + Sync + 'static {
    let send = throttled_payload(app, event);
    move |done, total| send([done, total], done == total)
}

/// As [`throttled`], for a callback that also names the photo: the page gets `{ done, total, name }`.
pub(crate) fn throttled_named(
    app: &tauri::AppHandle,
    event: &'static str,
) -> impl Fn(usize, usize, &str) + Send + Sync + 'static {
    let send = throttled_payload(app, event);
    move |done, total, name| {
        let name = name.to_string();
        send(
            crate::commands::batch::LibraryProgress { done, total, name },
            done == total,
        )
    }
}
