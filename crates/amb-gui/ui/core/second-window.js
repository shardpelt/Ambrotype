// SPDX-License-Identifier: GPL-3.0-or-later
// Window → Second window: the photo on another screen (viewer.html, its page
// is viewer/viewer.js). This is the main window's side: open and close it,
// keep the menu tick, and tell it when to draw again. Every refresh comes
// through secondRefresh, called where a new preview is drawn, a photo's info
// or edit changes (photoChanged) and the library's selection changes.
"use strict";

const second = { open: false, timer: null };

// The delay that gathers a burst of changes into one refresh (ms).
const SECOND_DEBOUNCE_MS = 150;

// What the second window should show: the open photo in Develop, the
// selected (or focused) photo in the library; path null when there is none.
function secondTarget() {
  let t = { mode: "develop", path: ui.info?.path ?? null };
  if (libraryOn()) {
    const path = lib.focus && lib.selected.has(lib.focus) ? lib.focus : [...lib.selected][0] ?? null;
    t = { mode: "library", path };
  }
  const open = t.path != null && t.path === ui.info?.path;
  const rating = libPhoto(t.path)?.rating ?? (open ? infoState.info.rating : null) ?? 0;
  return { ...t, open, rating };
}

function secondRefresh() {
  if (!second.open) return;
  clearTimeout(second.timer);
  second.timer = setTimeout(() => {
    tauri.event.emitTo("viewer", "viewer-refresh", secondTarget()).catch(() => {});
  }, SECOND_DEBOUNCE_MS);
}

async function secondToggle() {
  try {
    second.open = await invoke("second_window", { open: !second.open });
    if (second.open) secondRefresh();
  } catch (e) {
    showError(e);
  }
  syncMenu();
}

function wireSecondWindow() {
  // Closed from its own side: the tick follows.
  tauri.event.listen("second-window-closed", () => {
    second.open = false;
    syncMenu();
  });
  // A window that has just opened asks what to show.
  tauri.event.listen("viewer-ready", () => {
    second.open = true;
    secondRefresh();
  });
}
