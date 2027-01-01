// SPDX-License-Identifier: GPL-3.0-or-later
// The photo on screen: the preview render loop, the histogram, the 1:1
// view and panning, the white-balance picker, soft proofing and clipping.
"use strict";

function previewSize(draft) {
  const v = $("viewer");
  // Side by side, what one half needs (side-by-side.js).
  const px = sbs.layout ? sbsEdge() : Math.max(v.clientWidth, v.clientHeight) * (window.devicePixelRatio || 1);
  const full = Math.min(2560, Math.max(512, Math.ceil(px)));
  return draft ? Math.max(512, Math.round(full * 0.6)) : full;
}

// A note on the photo while something slow runs, with the seconds so far,
// so a long AI Remove doesn't look forgotten. Shown after `after` ms;
// returns what ends it.
const workingNote = { timer: null, tick: null, count: 0 };
function showWorking(text, after = 800) {
  workingNote.count += 1;
  const el = $("working-note");
  const start = performance.now();
  clearTimeout(workingNote.timer);
  clearInterval(workingNote.tick);
  const draw = () => {
    const s = Math.round((performance.now() - start) / 1000);
    el.textContent = s >= 2 ? t("{text} {s} s", { text, s }) : text;
  };
  workingNote.timer = setTimeout(() => {
    draw();
    el.hidden = false;
    workingNote.tick = setInterval(draw, 1000);
  }, after);
  const mine = workingNote.count;
  return () => {
    if (mine !== workingNote.count) return;
    clearTimeout(workingNote.timer);
    clearInterval(workingNote.tick);
    el.hidden = true;
  };
}

function requestPreview(draft) {
  if (!ui.info) return;
  ui.preview.dirty = true;
  ui.preview.draft = draft;
  if (!ui.preview.inFlight) renderLoop();
}

// Wait for the render in flight: a command that closes the open photo (a move,
// the trash) would otherwise fail it with "no photo open".
async function previewSettled() {
  while (ui.preview.inFlight) await new Promise((r) => setTimeout(r, 20));
}

async function renderLoop() {
  ui.preview.inFlight = true;
  $("busy").hidden = false;
  // A render that fills an AI Remove spot can take a while.
  const done = showWorking(ui.preview.filling ? t("Filling in what you removed…") : t("Rendering…"), ui.preview.filling ? 300 : 2000);
  while (ui.preview.dirty) {
    ui.preview.dirty = false;
    const draft = ui.preview.draft;
    const uncropped = ui.crop.on || gu.on;
    try {
      if (ui.zoom.on) {
        // At 100%, a slider being dragged shows on a reduced copy, enlarged;
        // the full-size crop follows when it's released.
        if (draft) await renderRegionDraft();
        else await renderRegion();
        continue;
      }
      const overrides = ui.before ? {} : { ...ui.overrides };
      const maskOverlay = ui.before ? null : maskOverlayIndex();
      // The crop tool draws its rectangle on the whole photo, which
      // Constrain Crop would enlarge.
      if (ui.crop.on) Object.assign(overrides, { HasCrop: false, CropConstrainToWarp: false });
      Object.assign(overrides, guidedOverrides());
      const buf = await invoke("preview", {
        maxEdge: previewSize(draft),
        overrides,
        before: ui.before,
        clipping: ui.clipping,
        mask: maskOverlay == null ? null : { index: maskOverlay, outline: mk.outline },
        vectorscope: scope.mode === "vectorscope",
      });
      const { meta, jpeg } = splitFramed(buf);
      // A draft is smaller than the viewer; keep the image at its settled size
      // so the photo doesn't shrink while dragging. A settled render keeps the
      // old size too until its picture loads and fitPreview sizes it: cleared,
      // the old picture showed at its own size for a moment, and a click or
      // drag then landed on the wrong part of the photo.
      const img = $("preview");
      if (draft && !img.hidden && !img.style.width) {
        const r = img.getBoundingClientRect();
        img.style.width = `${r.width}px`;
        img.style.height = `${r.height}px`;
      }
      showJpeg(jpeg);
      if (!draft) secondRefresh();
      requestAnimationFrame(placeSplit);
      ui.preview.uncropped = uncropped;
      ui.preview.overlay = maskOverlay != null;
      // The whole photo as it looks, kept to show under the 100% view at once.
      if (!draft && !uncropped && !ui.before && !ui.clipping && maskOverlay == null) {
        if (ui.preview.fitUrl) URL.revokeObjectURL(ui.preview.fitUrl);
        ui.preview.fitUrl = URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" }));
        ui.preview.fitPath = ui.info.path;
      }
      if ((ui.split || sbs.layout) && !draft) await renderBefore(previewSize(false));
      scopeShow(meta);
      notRenderedShow(meta.not_rendered);
      darkroomRefresh(draft);
      ui.curve?.setHistogram(meta.histogram);
      const made = meta.gpu ? t("{w}×{h} preview in {ms} ms on the GPU", { w: meta.width, h: meta.height, ms: meta.millis }) : t("{w}×{h} preview in {ms} ms", { w: meta.width, h: meta.height, ms: meta.millis });
      status(meta.lens_profile ? t("{made}  ·  Lens: {lens}", { made, lens: meta.lens_profile }) : made, true);
      $("status").title = meta.gpu ? t("Developed on {gpu}", { gpu: meta.gpu }) :
        meta.cpu_reason ? t("Developed on the CPU: {why}", { why: meta.cpu_reason }) : t("Developed on the CPU (no GPU found)");
    } catch (e) {
      showError(e);
    }
  }
  $("busy").hidden = true;
  ui.preview.inFlight = false;
  ui.preview.filling = false;
  done();
}

function drawHistogram(h) {
  ui.histogram = h;
  if (scope.mode === "vectorscope") return scopeDraw();
  const c = $("histogram");
  const dpr = window.devicePixelRatio || 1;
  c.width = c.clientWidth * dpr;
  c.height = c.clientHeight * dpr;
  const g = c.getContext("2d");
  g.clearRect(0, 0, c.width, c.height);
  const max = Math.max(1, ...h.flatMap((ch) => ch.slice(2, 254)));
  g.globalCompositeOperation = "lighter";
  const colours = ["rgba(230,70,70,0.75)", "rgba(80,200,90,0.75)", "rgba(80,120,240,0.75)"];
  h.forEach((ch, i) => {
    g.fillStyle = colours[i];
    g.beginPath();
    g.moveTo(0, c.height);
    ch.forEach((n, x) => g.lineTo((x / 255) * c.width, c.height - Math.min(1, n / max) * c.height * 0.95));
    g.lineTo(c.width, c.height);
    g.fill();
  });
  g.globalCompositeOperation = "source-over";
}

// ---------------------------------------------------------------- 100% view, pickers

function splitFramed(buf) {
  const bytes = new Uint8Array(buf);
  const len = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, true);
  const meta = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + len)));
  return { meta, jpeg: bytes.subarray(4 + len) };
}

// The whole photo fills the viewer, scaled up too (a small photo, or a
// preview smaller than the screen), keeping its shape.
function fitPreview() {
  const img = $("preview");
  if (sbs.layout) return ui.zoom.on ? placeRegion() : placeSideBySide();
  if (ui.zoom.on || !img.naturalWidth) return placeSplit();
  const v = $("viewer");
  const s = Math.min(v.clientWidth / img.naturalWidth, v.clientHeight / img.naturalHeight);
  const [w, h] = [`${Math.floor(img.naturalWidth * s)}px`, `${Math.floor(img.naturalHeight * s)}px`];
  if (img.style.width !== w) img.style.width = w;
  if (img.style.height !== h) img.style.height = h;
  placeSplit();
}

function showJpeg(jpeg) {
  const url = URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" }));
  const img = $("preview");
  img.onload = fitPreview;
  img.src = url;
  img.hidden = ui.crop.on;
  if (ui.preview.url) URL.revokeObjectURL(ui.preview.url);
  ui.preview.url = url;
}

// A crop of the full-size render around (cx, cy), at 100% or a zoom box's
// scale (regionSize).
async function renderRegion() {
  status(t("Rendering {zoom}…", { zoom: zoomLabel() }), true);
  const [width, height] = regionSize();
  const at = { cx: ui.zoom.cx, cy: ui.zoom.cy, width, height };
  const { meta, jpeg } = splitFramed(await invoke("region", {
    ...at,
    before: ui.before,
    clipping: ui.clipping,
  }));
  // 100% was switched off (or another photo opened) while this rendered.
  if (!ui.zoom.on) {
    requestPreview(false);
    return;
  }
  ui.zoom.meta = meta;
  notRenderedShow(meta.not_rendered);
  ui.zoom.full = { path: ui.info.path, w: meta.full_width, h: meta.full_height };
  $("preview").style.visibility = "";
  // Now the real full size is known (a crop changes it): if that moves the
  // centre much, render again around the new one.
  const [u, v] = clampZoomCentre(ui.zoom.cx, ui.zoom.cy, meta);
  const moved = Math.abs(u - ui.zoom.cx) * meta.full_width > meta.width / 6 || Math.abs(v - ui.zoom.cy) * meta.full_height > meta.height / 6;
  [ui.zoom.cx, ui.zoom.cy] = [u, v];
  showJpeg(jpeg);
  $("viewer").classList.add("actual");
  placeRegion();
  // Side by side: the before photo's same crop, beside it.
  if (sbs.layout && !moved) await renderBefore(0, at);
  if (moved) requestPreview(false);
  status(t("{zoom}: {w}×{h} in {ms} ms", { zoom: zoomLabel(), w: meta.full_width, h: meta.full_height, ms: meta.millis }), true);
}

// The zoomed crop with the slider being dragged, from a reduced copy.
async function renderRegionDraft() {
  if (!ui.zoom.meta) return;
  const [width, height] = regionSize();
  const { meta, jpeg } = splitFramed(await invoke("region_draft", {
    cx: ui.zoom.cx, cy: ui.zoom.cy, width, height,
    overrides: { ...ui.overrides },
  }));
  if (!ui.zoom.on) return;
  ui.zoom.meta = meta;
  notRenderedShow(meta.not_rendered);
  showJpeg(jpeg);
  placeRegion();
  status(t("{zoom} draft in {ms} ms (full detail when the slider is released)", { zoom: zoomLabel(), ms: meta.millis }), true);
}

// Screen pixels per full-size pixel: 1 at 100%; a zoom box (right-drag)
// fills the viewer with the box instead. `m` gives the full size, else the
// photo's own size stands in until the first crop arrives.
function zoomScale(m = ui.zoom.meta) {
  const box = ui.zoom.box;
  if (!box) return 1;
  const v = photoArea();
  const dpr = window.devicePixelRatio || 1;
  const fw = m?.full_width ?? ui.info?.width ?? 1;
  const fh = m?.full_height ?? ui.info?.height ?? 1;
  const s = Math.min((v.w * dpr) / (box.w * fw), (v.h * dpr) / (box.h * fh)) * 0.96;
  return Math.min(8, Math.max(0.05, s));
}

const zoomLabel = () => `${Math.round(zoomScale() * 100)}%`;

// The full-size area to render: 1.5× what the viewer shows, so a short pan
// doesn't show empty space; at most 4096 pixels a side.
function regionSize() {
  const v = photoArea();
  const dpr = window.devicePixelRatio || 1;
  const s = zoomScale();
  return [v.w, v.h].map((n) => Math.min(4096, Math.round((n * dpr * 1.5) / s)));
}

// The view's centre (fractions of the photo) kept where the view stays on
// the photo: near an edge it stops at the edge, and a side smaller than the
// viewer stays centred. `m` gives the full size (else the photo's own).
function clampZoomCentre(u, v, m = ui.zoom.meta) {
  const view = photoArea();
  const k = zoomScale(m) / (window.devicePixelRatio || 1);
  const fw = m?.full_width ?? ui.info?.width ?? 1;
  const fh = m?.full_height ?? ui.info?.height ?? 1;
  const clamp = (c, half) => (half >= 0.5 ? 0.5 : Math.min(1 - half, Math.max(half, c)));
  return [clamp(u, view.w / 2 / k / fw), clamp(v, view.h / 2 / k / fh)];
}

// The whole photo enlarged under the 100% view: shown the moment you zoom in,
// and wherever a drag goes past the sharp area until it's rendered.
function placeUnder(dx = 0, dy = 0) {
  const under = $("zoom-under");
  if (under.hidden || !under.naturalWidth) return;
  const f = zoomFull(under);
  const [fw, fh] = [f.full_width, f.full_height];
  const k = zoomScale(f) / (window.devicePixelRatio || 1);
  const v = photoArea();
  const [u, w] = clampZoomCentre(ui.zoom.cx - dx / k / fw, ui.zoom.cy - dy / k / fh, f);
  under.style.width = `${fw * k}px`;
  under.style.height = `${fh * k}px`;
  under.style.left = `${v.x + v.w / 2 - u * fw * k}px`;
  under.style.top = `${v.y + v.h / 2 - w * fh * k}px`;
}

// The full size the zoomed view works in: the last crop's, else the photo's
// known size, else its width and the shape of `img` (a whole-photo render).
function zoomFull(img) {
  if (ui.zoom.meta) return ui.zoom.meta;
  const known = ui.zoom.full?.path === ui.info?.path ? ui.zoom.full : null;
  const fw = known?.w ?? ui.info.width;
  return { full_width: fw, full_height: known?.h ?? fw * (img.naturalHeight / img.naturalWidth) };
}

// The part of the viewer the photo fills: all of it, or After's half side
// by side (side-by-side.js). In pixels from the viewer's corner, or with
// `client` in the window's.
function photoArea(client = false) {
  const v = $("viewer");
  const a = sbs.layout ? sbsPanes().after : { x: 0, y: 0, w: v.clientWidth, h: v.clientHeight };
  if (!client) return a;
  const r = v.getBoundingClientRect();
  return { left: r.left + a.x, top: r.top + a.y, width: a.w, height: a.h };
}

// Position the crop so (cx, cy) sits in the viewport centre, moved by
// (dx, dy) screen pixels while dragging, never past the photo's edges.
function placeRegion(dx = pan.dx, dy = pan.dy) {
  placeUnder(dx, dy);
  placeSideBySide(dx, dy);
  const m = ui.zoom.meta;
  if (!m) return;
  const v = photoArea();
  const dpr = window.devicePixelRatio || 1;
  const k = zoomScale(m) / dpr;
  const img = $("preview");
  img.style.width = `${m.width * k}px`;
  img.style.height = `${m.height * k}px`;
  const [u, w] = clampZoomCentre(ui.zoom.cx - dx / k / m.full_width, ui.zoom.cy - dy / k / m.full_height, m);
  img.style.left = `${v.x + v.w / 2 - (u * m.full_width - m.x) * k}px`;
  img.style.top = `${v.y + v.h / 2 - (w * m.full_height - m.y) * k}px`;
}

// `box` (fractions of the photo's width and height) zooms to fit that area;
// without it, 100%.
// `quiet`: show it at once but let the caller ask for the sharp render.
function setZoom(on, u = 0.5, v = 0.5, box = null, quiet = false) {
  ui.zoom.on = on;
  ui.zoom.box = on ? box : null;
  ui.zoom.meta = null;
  [ui.zoom.cx, ui.zoom.cy] = on ? clampZoomCentre(u, v, null) : [u, v];
  const img = $("preview");
  const under = $("zoom-under");
  // Zooming in shows the whole photo enlarged at once, the sharp crop on top
  // when it arrives (renderRegion).
  const quick = on && ui.preview.fitUrl && ui.preview.fitPath === ui.info?.path;
  under.hidden = !quick;
  if (quick) {
    under.onload = () => placeUnder();
    under.src = ui.preview.fitUrl;
    $("viewer").classList.add("actual");
    img.style.visibility = "hidden";
    placeUnder();
  }
  if (!on) {
    $("viewer").classList.remove("actual");
    img.style.visibility = "";
    // The whole photo at once, not the zoomed crop stretched until it renders.
    if (ui.preview.fitUrl && ui.preview.fitPath === ui.info?.path) img.src = ui.preview.fitUrl;
  }
  $("btn-zoom").classList.toggle("active", on);
  if (!on) for (const k of ["width", "height", "left", "top"]) img.style[k] = "";
  placeSideBySide();
  if (!quiet) requestPreview(false);
}

// Zoom by `factor` keeping the point under (x, y) where it is: a wheel,
// a pinch, Ctrl + and −. From the whole photo up to 800 %; back at the
// whole photo it fits again. The picture follows at once (the enlarged
// preview), the sharp render once zooming stops.
const zoomStep = { timer: null };
function zoomBy(factor, x, y) {
  if (!ui.info) return;
  // Side by side, a point on Before zooms at the same point of the photo.
  [x, y] = sbsToAfter(x, y);
  const r = photoArea(true);
  const dpr = window.devicePixelRatio || 1;
  const known = ui.zoom.full?.path === ui.info.path ? ui.zoom.full : null;
  const fw = ui.zoom.meta?.full_width ?? known?.w ?? ui.info.width ?? 1;
  const fh = ui.zoom.meta?.full_height ?? known?.h ?? ui.info.height ?? 1;
  // The whole photo's scale: fitted (side by side filled: covering its half).
  const fit = (sbs.layout === "fill" ? Math.max : Math.min)((r.width * dpr) / fw, (r.height * dpr) / fh);
  const s = ui.zoom.on ? zoomScale() : fit;
  const s2 = Math.min(8, s * factor);
  if (s2 <= fit * 1.02) {
    if (ui.zoom.on) setZoom(false);
    return;
  }
  // From the view's centre to the pointer, in screen pixels.
  const dx = (x - (r.left + r.width / 2)) * dpr;
  const dy = (y - (r.top + r.height / 2)) * dpr;
  const [pu, pv] = ui.zoom.on ? [ui.zoom.cx + dx / (s * fw), ui.zoom.cy + dy / (s * fh)] : photoAt(x, y);
  const box = { w: (r.width * dpr * 0.96) / (s2 * fw), h: (r.height * dpr * 0.96) / (s2 * fh) };
  const [u, v] = [pu - dx / (s2 * fw), pv - dy / (s2 * fh)];
  if (ui.zoom.on) {
    // Already zoomed (a pinch sends one event a frame): scale and move what
    // shows, the sharp crop on the enlarged photo. setZoom would drop the
    // crop and reload the enlarged photo each time, and the picture flickered.
    ui.zoom.box = box;
    [ui.zoom.cx, ui.zoom.cy] = clampZoomCentre(u, v);
    placeRegion();
  } else setZoom(true, u, v, box, true);
  clearTimeout(zoomStep.timer);
  zoomStep.timer = setTimeout(() => requestPreview(false), 160);
  status(t("Zoom {zoom}", { zoom: zoomLabel() }), true);
}

// Ctrl + and Ctrl − at the middle of the photo.
function zoomKey(dir) {
  const r = photoArea(true);
  zoomBy(dir > 0 ? 1.5 : 1 / 1.5, r.left + r.width / 2, r.top + r.height / 2);
}

// Move the 1:1 view by a share of the viewer's size (arrow keys), or by
// pixels (scrolling, a trackpad). The picture moves at once; the new area
// is rendered once the moving stops.
const pan = { dx: 0, dy: 0, timer: null };
function panPixels(dx, dy) {
  const m = ui.zoom.meta;
  if (!ui.zoom.on || !m) return;
  pan.dx -= dx;
  pan.dy -= dy;
  placeRegion(pan.dx, pan.dy);
  clearTimeout(pan.timer);
  pan.timer = setTimeout(() => {
    const dpr = window.devicePixelRatio || 1;
    const meta = ui.zoom.meta;
    const k = zoomScale(meta);
    [ui.zoom.cx, ui.zoom.cy] = clampZoomCentre(ui.zoom.cx - (pan.dx * dpr) / k / meta.full_width, ui.zoom.cy - (pan.dy * dpr) / k / meta.full_height, meta);
    pan.dx = pan.dy = 0;
    requestPreview(false);
  }, 180);
}

function panZoom(fx, fy) {
  const v = photoArea();
  panPixels(fx * v.w, fy * v.h);
}

// Where a click lands, as fractions (u, v) of the upright photo.
function photoPoint(e) {
  const img = $("preview");
  const r = img.getBoundingClientRect();
  const fx = (e.clientX - r.left) / r.width;
  const fy = (e.clientY - r.top) / r.height;
  if (ui.zoom.on && ui.zoom.meta) {
    const m = ui.zoom.meta;
    return [(m.x + fx * m.width) / m.full_width, (m.y + fy * m.height) / m.full_height];
  }
  return [fx, fy];
}

// A click while picking: white balance, or a film negative's base.
async function pickAt(u, v) {
  const what = ui.picking;
  setPicking(false);
  try {
    const r = await queueEdit(() => invoke(what === "base" ? "pick_film_base" : "pick_white", { u, v }));
    if (!r) return;
    setState(r.state);
    toast(r.notes.join(" "));
    requestPreview(false);
  } catch (e) {
    showError(e);
  }
}

// `what`: "white" (the white-balance picker), "base" (a negative's film
// base), "meter" (the box a negative is measured in), or false to stop picking.
function setPicking(what) {
  // A picker, or a tool (each starts by stopping the picker), ends side by side.
  sbsSet(null);
  ui.picking = Boolean(ui.info) && what ? (what === true ? "white" : what) : false;
  $("viewer").classList.toggle("picking", Boolean(ui.picking));
  $("btn-wb").classList.toggle("active", ui.picking === "white");
  document.querySelectorAll(".pick-base").forEach((b) => b.classList.toggle("active", ui.picking === "base"));
  document.querySelectorAll(".pick-meter").forEach((b) => b.classList.toggle("active", ui.picking === "meter"));
  showMeterBox();
  if (ui.picking === "white") status(t("Click a neutral grey or white spot (Esc to cancel)"));
  if (ui.picking === "base") status(t("Click the clear film between frames (Esc to cancel)"));
  if (ui.picking === "meter") status(t("Drag a box round the part to measure (Esc to cancel)"));
}

// Soft proofing: the photo as it will export to a colour space (colours
// beyond it clipped as the export clips them), with a gamut warning.
async function toggleProof(on = !ui.proofOn) {
  if (!ui.info && on) return;
  ui.proofOn = on;
  $("proof-bar").hidden = !on;
  await applyProof();
}

async function applyProof() {
  try {
    await invoke("set_proof", {
      space: ui.proofOn ? $("proof-space").value : null,
      warn: $("proof-warn").checked,
    });
  } catch (e) {
    showError(e);
  }
  requestPreview(false);
}

function toggleClipping() {
  if (!ui.info) return;
  ui.clipping = !ui.clipping;
  $("btn-clip").classList.toggle("active", ui.clipping);
  requestPreview(false);
}

// Settings → General: scrolling on the whole photo steps through the folder.
function wheelSteps() {
  return store.text("amb.wheelPhotos") === "1";
}

// After a drag of (dx, dy) screen pixels at 100%: move the centre by it
// (in full-size pixels) and fetch the new crop.
function panBy(dx, dy) {
  const m = ui.zoom.meta;
  if (!m) return;
  const dpr = window.devicePixelRatio || 1;
  const k = zoomScale(m);
  [ui.zoom.cx, ui.zoom.cy] = clampZoomCentre(ui.zoom.cx - (dx * dpr) / k / m.full_width, ui.zoom.cy - (dy * dpr) / k / m.full_height, m);
  requestPreview(false);
}

function wireViewer() {
  const img = $("preview");
  let drag = null;
  // After layout, so resizing the photo doesn't loop the observer.
  new ResizeObserver(() => requestAnimationFrame(fitPreview)).observe($("viewer"));
  wireMeterArea();
  wireSideBySide();
  // The webview's own menu can't save the photo (and would copy the small
  // preview): right-click shows the photo's menu instead (Copy image, Export…).
  $("viewer").addEventListener("contextmenu", (e) => {
    e.preventDefault();
    // The tools' own canvases use right-click. With box zoom on, a right
    // click that doesn't drag shows the menu (quickzoom.js).
    if (ui.info && (e.target === img || e.target === $("viewer")) && !boxZoomWanted()) photoMenu(e);
  });
  // A mouse wheel or a pinch zooms at the pointer (core/pinch.js); two
  // fingers on a trackpad move the zoomed view. On the whole photo, if
  // Settings asks, scrolling goes to the next or previous photo instead.
  const wheel = { sum: 0, at: 0 };
  const stepping = (e) => {
    if (ui.zoom.on || !wheelSteps() || keyContext() !== "main" || !ui.info) return false;
    // One photo per notch, or per good swipe on a trackpad.
    wheel.sum += e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
    if (Math.abs(wheel.sum) >= 50 && Date.now() - wheel.at > 250) {
      wheel.at = Date.now();
      stepPhoto(Math.sign(wheel.sum));
      wheel.sum = 0;
    }
    return true;
  };
  wirePinchZoom($("viewer"), {
    active: () => Boolean(ui.info) && !qz.loupe,
    zoom: zoomBy,
    wheel: stepping,
    scroll: (dx, dy, e) => {
      if (stepping(e)) return true;
      if (!ui.zoom.on) return false;
      panPixels(dx, dy);
      return true;
    },
  });
  img.addEventListener("mousedown", (e) => {
    if (e.button !== 0 || !ui.info) return;
    e.preventDefault();
    drag = { x: e.clientX, y: e.clientY, moved: false, from: ui.picking === "meter" ? photoPoint(e) : null };
  });
  window.addEventListener("mousemove", (e) => {
    if (!drag) return;
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
    if (drag.from && ui.picking === "meter") return drag.moved && showMeterBox(drag, e);
    if (ui.zoom.on && drag.moved) {
      img.classList.add("panning");
      placeRegion(dx, dy);
    }
  });
  window.addEventListener("mouseup", (e) => {
    if (!drag) return;
    const d = drag;
    drag = null;
    img.classList.remove("panning");
    if (d.from && ui.picking === "meter") return d.moved ? meterAreaDrawn(d.from, photoPoint(e)) : setPicking(false);
    if (ui.zoom.on && d.moved && ui.zoom.meta) {
      panBy(e.clientX - d.x, e.clientY - d.y);
      return;
    }
    if (d.moved) return;
    if (!ui.zoom.on && !ui.picking && onFrameBorder(e)) return showFrameSettings(true);
    const [u, v] = photoPoint(e);
    if (ui.picking) pickAt(u, v);
    else setZoom(!ui.zoom.on, u, v);
  });
}
