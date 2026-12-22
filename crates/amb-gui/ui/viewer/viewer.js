// SPDX-License-Identifier: GPL-3.0-or-later
// The second window's page (viewer.html): the photo the main window has open
// (as edited, in Develop) or has selected (in the library), fit to this
// window. The main window sends `viewer-refresh`
// (core/second-window.js). Double-click is full screen, Esc leaves it, F
// shows the file name and rating. Fit only: makeZoom (library/viewer-zoom.js)
// needs the library's scripts, which this page doesn't load.
// This is the one script app.js doesn't start: its last line does.
"use strict";

// The long edge of the render, as the main window caps it (px).
const SV_EDGE_MIN = 512;
const SV_EDGE_MAX = 2560;
// Waits for the window to stop being resized before drawing again (ms).
const SV_RESIZE_MS = 200;

const sv = { target: null, token: 0, url: null, info: false, timer: null };

// The render size: the window times the screen's scale, capped.
function svEdge() {
  const px = Math.max(innerWidth, innerHeight) * (window.devicePixelRatio || 1);
  return Math.min(SV_EDGE_MAX, Math.max(SV_EDGE_MIN, Math.ceil(px)));
}

// JPEG bytes of the target: the edit as the main window has it (Develop),
// or the photo's picture the library's viewer gets (`thumbnail`).
async function svFetch(t) {
  const edge = svEdge();
  if (t.mode === "develop") {
    const buf = await invoke("preview", { maxEdge: edge, overrides: {}, before: false, clipping: false });
    const bytes = new Uint8Array(buf);
    const len = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, true);
    return bytes.subarray(4 + len);
  }
  if (t.open) return new Uint8Array(await invoke("edited_thumbnail", { path: t.path, edge }));
  const get = (edited) => invoke("thumbnail", { path: t.path, edge, edited });
  return new Uint8Array(await get(true).catch(() => get(false)));
}

function svInfoText() {
  const t = sv.target;
  if (!t?.path) return "";
  return t.rating ? `${fileName(t.path)}  ${"★".repeat(t.rating)}` : fileName(t.path);
}

function svShowInfo() {
  const line = $("second-info");
  line.textContent = svInfoText();
  line.hidden = !sv.info || !line.textContent;
}

async function svRender() {
  const tg = sv.target;
  const token = ++sv.token;
  $("second-hint").hidden = Boolean(tg?.path);
  svShowInfo();
  if (!tg?.path) {
    $("second-hint").textContent = t("Open a photo in the main window"); // not an earlier error
    $("second-img").hidden = true;
    return;
  }
  try {
    const jpeg = await svFetch(tg);
    if (token !== sv.token) return; // a newer one is on its way
    const url = URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" }));
    const img = $("second-img");
    img.src = url;
    img.hidden = false;
    if (sv.url) URL.revokeObjectURL(sv.url);
    sv.url = url;
  } catch (e) {
    if (token === sv.token) {
      $("second-img").hidden = true; // not the last photo under this one's error
      lineError($("second-hint"), t("Couldn't show this photo: {why}", { why: tError(String(e)) }));
      $("second-hint").hidden = false;
    }
  }
}

function wireSecondViewer() {
  tauri.event.listen("viewer-refresh", (e) => {
    sv.target = e.payload;
    svRender();
  });
  // A resize draws again at the new size, once it settles.
  addEventListener("resize", () => {
    clearTimeout(sv.timer);
    sv.timer = setTimeout(svRender, SV_RESIZE_MS);
  });
  document.addEventListener("dblclick", () => invoke("second_window_fullscreen", {}).catch(showError));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") invoke("second_window_fullscreen", { on: false }).catch(() => {});
    else if (e.key === "f" || e.key === "F") {
      sv.info = !sv.info;
      svShowInfo();
    }
  });
  // Words in the user's language, then ask the main window what to show.
  (async () => {
    lang.list = await invoke("language_list").catch(() => []);
    await langSet(langResolve(langChoice())).catch(() => {});
    await tauri.event.emitTo("main", "viewer-ready", null);
  })();
}

wireSecondViewer();
