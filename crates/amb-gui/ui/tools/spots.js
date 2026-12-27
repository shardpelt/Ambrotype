// SPDX-License-Identifier: GPL-3.0-or-later
// Spot removal (Lightroom's Remove tool: heal, clone and AI Remove). Plain JS, no build step.
//
// Every change is a protocol command (add_spot, set_spot, remove_spot) on
// Lightroom's RetouchAreas. Click the photo to add a spot: the engine suggests
// a donor (spot_source) that you can drag elsewhere. Drag a spot to move it;
// the wheel or [ ] resize the selected spot (or the next one). A brushed
// spot is drawn along its strokes and moves the same way. While a spot or
// its source is dragged, the preview renders an edited copy of the tag.
// Coordinates go through the mask tool's map (mask_frame, masks.js and mask-draw.js helpers).
"use strict";

const SPOT_TAG = "RetouchAreas";

const sp = {
  on: false,
  frame: null,
  selected: null,       // spot index
  drag: null,
  kind: "heal",         // for new spots
  size: 1.5,            // radius, % of the photo's width, for new spots
  feather: 50,
  opacity: 100,
  busy: false,
  // Remove object: the next drag draws a box round what to remove.
  object: false,
  // Visualise spots: the photo as white edges on black, to find dust.
  visualise: false,
  threshold: 50,
  edges: null,          // { key, data } cached for one preview and size
};

const spotList = () => ui.state?.spots?.spots ?? [];
const selectedSpot = () => (sp.selected == null ? null : spotList().find((s) => s.index === sp.selected) ?? null);
const sCanvas = (x, y) => toCanvas(x, y, sp.frame, "spot-canvas");
const sFrame = (px, py) => toFrame(px, py, sp.frame, "spot-canvas");
const spotRadiusPx = (r) => r * sp.frame.frame_width * pxScale(sp.frame, "spot-canvas");

// ---------------------------------------------------------------- drawing

function drawSpots() {
  const c = $("spot-canvas");
  if (!sp.on || c.hidden) return;
  const dpr = window.devicePixelRatio || 1;
  const w = c.clientWidth;
  const h = c.clientHeight;
  if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
    c.width = Math.round(w * dpr);
    c.height = Math.round(h * dpr);
  }
  const g = c.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, h);
  if (!sp.frame || !ui.preview.url) return;
  if (sp.visualise) drawEdges(c, dpr);
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#f0b45a";
  const circle = ([x, y], r, colour, dash = []) => {
    g.setLineDash(dash);
    g.beginPath();
    g.arc(x, y, r, 0, 2 * Math.PI);
    g.strokeStyle = "rgba(0,0,0,0.55)";
    g.lineWidth = 3;
    g.stroke();
    g.strokeStyle = colour;
    g.lineWidth = 1.5;
    g.stroke();
    g.setLineDash([]);
  };
  // A brushed spot: its strokes, and the selected one's source as the same
  // strokes, dashed, where they copy from.
  const lines = (pts) => {
    g.beginPath();
    for (const line of pts) {
      const [first, ...rest] = line.map(([x, y]) => sCanvas(x, y));
      g.moveTo(...first);
      for (const p of rest) g.lineTo(...p);
      if (!rest.length) g.lineTo(first[0] + 0.1, first[1]);
    }
  };
  const brush = (pts, r, colour, dash = []) => {
    lines(pts);
    g.lineCap = g.lineJoin = "round";
    g.setLineDash([]);
    g.lineWidth = 2 * r;
    g.strokeStyle = dash.length ? "rgba(255,255,255,0.08)" : "rgba(255,255,255,0.18)";
    g.stroke();
    g.setLineDash(dash);
    g.lineWidth = 1.5;
    g.strokeStyle = colour;
    g.stroke();
    g.setLineDash([]);
  };
  for (const s of shownSpots()) {
    if (s.shape !== "brush" || !s.active || !s.strokes) continue;
    const sel = s.index === sp.selected;
    const r = spotRadiusPx(s.radius ?? sp.size / 100);
    const colour = sel ? accent : "rgba(255,255,255,0.8)";
    if (s.source && sel) brush(sourceStrokes(s), r, colour, [5, 4]);
    brush(s.strokes, r, colour);
  }
  for (const s of shownSpots()) {
    if (s.shape !== "round" || !s.active) continue;
    const sel = s.index === sp.selected;
    const at = sCanvas(s.at[0], s.at[1]);
    const r = spotRadiusPx(s.radius);
    const colour = sel ? accent : "#fff";
    if (s.source && sel) {
      const src = sCanvas(s.source[0], s.source[1]);
      // A line between the circles' edges, with the source dashed.
      const dx = at[0] - src[0];
      const dy = at[1] - src[1];
      const d = Math.hypot(dx, dy) || 1;
      if (d > 2 * r) {
        g.beginPath();
        g.moveTo(src[0] + (dx / d) * r, src[1] + (dy / d) * r);
        g.lineTo(at[0] - (dx / d) * r, at[1] - (dy / d) * r);
        g.strokeStyle = "rgba(255,255,255,0.8)";
        g.lineWidth = 1;
        g.stroke();
      }
      circle(src, r, colour, [5, 4]);
    }
    circle(at, r, colour);
  }
  // Remove object: the box being drawn.
  if (sp.drag?.box) {
    const [x0, y0] = sp.drag.start;
    const [x1, y1] = sp.drag.path.at(-1);
    g.setLineDash([6, 4]);
    g.lineWidth = 2;
    g.strokeStyle = "rgba(255,255,255,0.9)";
    g.fillStyle = "rgba(255,80,80,0.15)";
    g.fillRect(Math.min(x0, x1), Math.min(y0, y1), Math.abs(x1 - x0), Math.abs(y1 - y0));
    g.strokeRect(Math.min(x0, x1), Math.min(y0, y1), Math.abs(x1 - x0), Math.abs(y1 - y0));
    g.setLineDash([]);
  }
  // A brushed spot being painted.
  const path = sp.drag?.add && !sp.drag.box ? sp.drag.path : null;
  if (path?.length > 1) {
    g.beginPath();
    g.moveTo(...path[0]);
    for (const p of path.slice(1)) g.lineTo(...p);
    g.lineCap = g.lineJoin = "round";
    g.lineWidth = 2 * spotRadiusPx(sp.size / 100);
    g.strokeStyle = "rgba(255,255,255,0.35)";
    g.stroke();
  }
  // The next spot's size, under the pointer.
  if (sp.hover && !sp.drag && !sp.object) circle(sp.hover, spotRadiusPx(sp.size / 100), "rgba(255,255,255,0.6)", [2, 3]);
}

// Lightroom's Visualize Spots: edges of the preview, white on black, so dust
// and specks stand out. Higher thresholds show only stronger edges.
function drawEdges(c, dpr) {
  const img = $("preview");
  if (!img.naturalWidth) return;
  const r = viewRect("spot-canvas");
  const [x0, y0] = [Math.round(r.left * dpr), Math.round(r.top * dpr)];
  const [w, h] = [Math.max(1, Math.round(r.width * dpr)), Math.max(1, Math.round(r.height * dpr))];
  const key = `${ui.preview.url}|${w}x${h}|${sp.threshold}`;
  if (sp.edges?.key !== key) {
    const off = new OffscreenCanvas(w, h);
    const og = off.getContext("2d", { willReadFrequently: true });
    og.drawImage(img, 0, 0, w, h);
    const src = og.getImageData(0, 0, w, h).data;
    const lum = new Float32Array(w * h);
    for (let i = 0; i < w * h; i++) lum[i] = 0.299 * src[4 * i] + 0.587 * src[4 * i + 1] + 0.114 * src[4 * i + 2];
    const out = og.createImageData(w, h);
    // Sobel edges; the threshold (0..100) takes away the weaker ones.
    const cut = sp.threshold * 1.2;
    const at = (x, y) => lum[Math.min(h - 1, Math.max(0, y)) * w + Math.min(w - 1, Math.max(0, x))];
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const gx = at(x + 1, y - 1) + 2 * at(x + 1, y) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2 * at(x - 1, y) - at(x - 1, y + 1);
        const gy = at(x - 1, y + 1) + 2 * at(x, y + 1) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2 * at(x, y - 1) - at(x + 1, y - 1);
        const v = Math.max(0, Math.min(255, (Math.hypot(gx, gy) - cut) * 2));
        const o = 4 * (y * w + x);
        out.data[o] = out.data[o + 1] = out.data[o + 2] = v;
        out.data[o + 3] = 255;
      }
    }
    sp.edges = { key, data: out };
  }
  c.getContext("2d").putImageData(sp.edges.data, x0, y0);
}

function setVisualise(on) {
  sp.visualise = on;
  $("spot-visualise").checked = on;
  $("spot-threshold").disabled = !on;
  drawSpots();
}

// The spots with a drag applied, so the circles and strokes follow the pointer.
function shownSpots() {
  const d = sp.drag;
  if (!d?.moved) return spotList();
  return spotList().map((s) => {
    if (s.index !== d.spot) return s;
    const moved = { ...s, ...d.patch };
    if (s.strokes && d.patch.at) moved.strokes = shiftStrokes(s.strokes, d.patch.at[0] - s.at[0], d.patch.at[1] - s.at[1]);
    return moved;
  });
}

const shiftStrokes = (strokes, dx, dy) => strokes.map((line) => line.map(([x, y]) => [x + dx, y + dy]));
// A brushed spot's strokes moved to where they copy from.
const sourceStrokes = (s) => shiftStrokes(s.strokes, s.source[0] - s.at[0], s.source[1] - s.at[1]);

// ---------------------------------------------------------------- panel

function renderSpotPanel() {
  if (!sp.on) return;
  const list = spotList();
  if (sp.selected != null && !list.some((s) => s.index === sp.selected)) sp.selected = null;
  const s = selectedSpot();
  for (const b of document.querySelectorAll("#spot-kind button")) {
    const kind = s ? spotKind(s) : sp.kind;
    b.classList.toggle("active", b.dataset.kind === kind);
  }
  const set = (id, v) => {
    $(id).value = v;
    $(`${id}-num`).value = id === "spot-size" ? Number(v).toFixed(1) : Math.round(v);
  };
  set("spot-size", s?.radius != null ? s.radius * 100 : sp.size);
  set("spot-feather", s ? s.feather : sp.feather);
  set("spot-opacity", s ? s.opacity : sp.opacity);
  $("spot-delete").disabled = !s;
  $("spot-clear").disabled = !list.length;
  const legacy = ui.state?.spots?.legacy;
  const made = list.filter((x) => x.kind === "generative").length;
  $("spot-count").textContent = legacy ? t("{n} spot(s), {legacy} older", { n: list.length, legacy }) : t("{n} spot(s)", { n: list.length });
  $("spot-hint").textContent = sp.object
    ? t("Click the object (Alt-click for just a part), or drag a box round it: its outline is found (SAM 2.1 for a click, Settings → AI models), and AI Remove fills all of it in one spot.")
    : s
    ? [s.note && `${s.note}.`, t("Drag the spot or its source to move them. Delete removes it; click elsewhere for a new one.")].filter(Boolean).join(" ")
    : [
      t("Click a blemish to remove it, or drag over a longer one; Shift-drag along a straight scratch; Alt-drag a box to look harder for dust there. Drag a spot to move it, or its dashed source to pick where it copies from. [ and ] or the wheel change the size."),
      sp.kind === "remove" && t("Remove fills it with what belongs there (AI Remove, Settings → AI models); until its model is installed, it is healed from a nearby area."),
      made && t("{n} spot(s) were filled by Lightroom's Generative Remove; AI Remove fills them here.", { n: made }),
    ].filter(Boolean).join(" ");
  drawSpots();
}

function spotValue(key, v) {
  const s = selectedSpot();
  if (key === "size") {
    if (s) run([{ cmd: "set_spot", spot: s.index, values: { radius: v / 100 } }]);
    else sp.size = v;
  } else if (s) {
    run([{ cmd: "set_spot", spot: s.index, values: { [key]: v } }]);
  } else {
    sp[key] = v;
  }
  renderSpotPanel();
}

// The panel's name for a spot's kind: Lightroom's content-aware and
// generative spots are Remove spots.
function spotKind(s) {
  return s.kind === "content-aware" || s.kind === "generative" ? "remove" : s.kind;
}

function setSpotKind(kind) {
  const s = selectedSpot();
  if (s) run([{ cmd: "set_spot", spot: s.index, values: { kind } }]);
  else sp.kind = kind;
  renderSpotPanel();
}

function spotSize(dir) {
  const s = selectedSpot();
  const cur = s?.radius != null ? s.radius * 100 : sp.size;
  const next = Math.min(25, Math.max(0.2, cur * (dir > 0 ? 1.15 : 1 / 1.15)));
  spotValue("size", Math.round(next * 100) / 100);
}

// ---------------------------------------------------------------- pointer

function hitSpot(px, py) {
  // Within a spot's radius (8 px at least) of its centre, or of a brushed
  // spot's strokes.
  const near = (t, pts) => {
    const r = Math.max(8, spotRadiusPx(t.radius ?? sp.size / 100));
    return pts.some(([fx, fy]) => {
      const [x, y] = sCanvas(fx, fy);
      return Math.hypot(px - x, py - y) <= r;
    });
  };
  const points = (t, source) => {
    if (t.shape === "round") return [source ? t.source : t.at];
    if (!t.strokes) return [];
    return (source ? sourceStrokes(t) : t.strokes).flat();
  };
  // The selected spot's source first, then any spot (topmost last).
  const s = selectedSpot();
  if (s?.source && s.at && near(s, points(s, true))) return { spot: s.index, part: "source" };
  for (const t of [...spotList()].reverse()) {
    if (t.at && near(t, points(t, false))) return { spot: t.index, part: "at" };
  }
  return null;
}

// Preview the spot list with one spot's position or source changed.
function previewSpotDrag(d) {
  const areas = JSON.parse(JSON.stringify(ui.settings[SPOT_TAG] ?? []));
  const a = areas[d.spot];
  if (!a) return;
  const f6 = (v) => String(Math.round(v * 1e6) / 1e6);
  if (d.part === "source") {
    a.SourceX = f6(d.patch.source[0]);
    a.OffsetY = f6(d.patch.source[1]);
  } else {
    const e = [].concat(a.Masks ?? []).find((m) => m.What === "Mask/Ellipse");
    if (e) {
      e.X = f6(d.patch.at[0]);
      e.Y = f6(d.patch.at[1]);
    } else {
      // A brushed spot: every dab of its strokes moves by the drag.
      const [dx, dy] = [d.patch.at[0] - d.orig.at[0], d.patch.at[1] - d.orig.at[1]];
      for (const m of [].concat(a.Masks ?? [])) {
        if (m.What !== "Mask/Paint" || !Array.isArray(m.Dabs)) continue;
        m.Dabs = m.Dabs.map((t) => {
          const [k, x, y] = String(t).trim().split(/\s+/);
          return k === "d" ? `d ${(Number(x) + dx).toFixed(6)} ${(Number(y) + dy).toFixed(6)}` : t;
        });
      }
    }
    if (d.patch.source) {
      a.SourceX = f6(d.patch.source[0]);
      a.OffsetY = f6(d.patch.source[1]);
    }
  }
  ui.overrides[SPOT_TAG] = areas;
  requestPreview(true);
}

// The kind new spots get: a Remove spot needs a model, so with AI-free mode
// on it is a heal (the kind buttons are off, but sp.kind may still be Remove).
function spotNewKind() {
  if (aiFree.on && aiFreeUses(sp.kind)) sp.kind = "heal";
  return sp.kind;
}

const spotBusyNote = () => status(t("Busy: wait for the last spot"));

async function addSpotAt(pt) {
  if (sp.busy) return spotBusyNote();
  sp.busy = true;
  const path = ui.info.path; // the donor is found on this photo
  try {
    const radius = sp.size / 100;
    const kind = spotNewKind();
    // A Remove spot has no source.
    const source = kind === "remove" ? undefined : await invoke("spot_source", { x: pt[0], y: pt[1], radius });
    const before = spotList().length;
    await run([{
      cmd: "add_spot", at: pt, radius, kind, source, source_auto: true,
      feather: sp.feather, opacity: sp.opacity,
    }], null, { path });
    if (spotList().length > before) sp.selected = spotList()[spotList().length - 1].index;
    renderSpotPanel();
  } catch (e) {
    showError(e);
  } finally {
    sp.busy = false;
  }
}

// A brushed spot along `points` (frame fractions): the donor is searched for
// the stroke's own shape, and the stroke's centre copies from there.
async function addBrushedSpot(points) {
  if (points.length < 2) return;
  if (sp.busy) return spotBusyNote();
  sp.busy = true;
  const path = ui.info.path; // the donor is found on this photo
  try {
    const radius = sp.size / 100;
    const kind = spotNewKind();
    const xs = points.map((p) => p[0]);
    const ys = points.map((p) => p[1]);
    const centre = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
    const source = kind === "remove" ? undefined : await invoke("spot_source", { x: centre[0], y: centre[1], radius, points, feather: sp.feather });
    const before = spotList().length;
    await run([{
      cmd: "add_spot", at: centre, radius, kind, source, source_auto: true,
      feather: sp.feather, opacity: sp.opacity, points,
    }], null, { path });
    if (spotList().length > before) sp.selected = spotList()[spotList().length - 1].index;
    renderSpotPanel();
  } catch (e) {
    showError(e);
  } finally {
    sp.busy = false;
  }
}

// The system took the pointer (a touch or pen gesture): drop the drag, add and move nothing.
function spotCancelDrag() {
  if (!sp.drag) return;
  sp.drag = null;
  delete ui.overrides[SPOT_TAG];
  requestPreview(false);
  drawSpots();
}

function wireSpots() {
  $("spot-visualise").addEventListener("change", (e) => setVisualise(e.target.checked));
  $("spot-threshold").addEventListener("input", (e) => {
    sp.threshold = Number(e.target.value);
    drawSpots();
  });
  const c = $("spot-canvas");
  const at = (e) => {
    const r = c.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  c.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || !sp.frame) return;
    e.preventDefault();
    c.setPointerCapture(e.pointerId);
    const [px, py] = at(e);
    const hit = sp.object ? null : hitSpot(px, py);
    if (sp.object) {
      sp.drag = { add: true, box: true, part: e.altKey, start: [px, py], path: [[px, py]] };
    } else if (e.altKey && !hit) {
      // Alt-drag: a box to look harder for dust in (spots-dust.js).
      sp.drag = { add: true, box: true, area: true, start: [px, py], path: [[px, py]] };
    } else if (hit) {
      sp.selected = hit.spot;
      const s = selectedSpot();
      sp.drag = { ...hit, start: sFrame(px, py), orig: s, moved: false, patch: {} };
      renderSpotPanel();
    } else {
      // Shift: a straight line, healed along the scratch it finds.
      sp.drag = { add: true, line: e.shiftKey, start: [px, py], path: [[px, py]] };
    }
  });
  c.addEventListener("pointermove", (e) => {
    const [px, py] = at(e);
    sp.hover = [px, py];
    const d = sp.drag;
    if (d?.add) d.line || d.box ? (d.path = [d.start, [px, py]]) : d.path.push([px, py]);
    if (d && !d.add) {
      const pt = sFrame(px, py);
      const dx = pt[0] - d.start[0];
      const dy = pt[1] - d.start[1];
      if (!d.moved && Math.hypot(dx, dy) < 0.002) return;
      d.moved = true;
      const o = d.orig;
      if (d.part === "source") {
        d.patch = { source: [o.source[0] + dx, o.source[1] + dy] };
      } else {
        // Moving a spot keeps its source where it was relative to it.
        d.patch = { at: [o.at[0] + dx, o.at[1] + dy] };
        if (o.source) d.patch.source = [o.source[0] + dx, o.source[1] + dy];
      }
      previewSpotDrag(d);
    }
    drawSpots();
  });
  c.addEventListener("pointerleave", () => {
    sp.hover = null;
    drawSpots();
  });
  c.addEventListener("pointercancel", spotCancelDrag);
  c.addEventListener("lostpointercapture", spotCancelDrag);
  c.addEventListener("pointerup", (e) => {
    const d = sp.drag;
    sp.drag = null;
    if (!d) return;
    if (d.box) {
      const [px, py] = at(e);
      const [a, b] = [sFrame(...d.start), sFrame(px, py)];
      if (d.area) {
        if (Math.hypot(px - d.start[0], py - d.start[1]) < 8) addSpotAt(b);
        else dustFindIn(a, b);
        drawSpots();
        return;
      }
      // A click selects the object under it (SAM); a drag, what is in the box.
      if (Math.hypot(px - d.start[0], py - d.start[1]) < 8) removeObject({ point: a, part: d.part });
      else removeObject({ rect: [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[0], b[0]), Math.max(a[1], b[1])] });
      return;
    }
    if (d.add) {
      const [px, py] = at(e);
      const far = Math.max(...d.path.map(([x, y]) => Math.hypot(x - d.start[0], y - d.start[1])));
      if (sp.selected != null) {
        // A click off every spot first drops the selection.
        sp.selected = null;
        renderSpotPanel();
      }
      // A click adds a round spot; a drag paints a brushed one.
      if (d.line && far >= 6) healLine(sFrame(...d.start), sFrame(px, py));
      else if (far < 6) addSpotAt(sFrame(px, py));
      else if (dustGuided.brush) dustFindAlong(d.path.map(([x, y]) => sFrame(x, y)));
      else addBrushedSpot(d.path.map(([x, y]) => sFrame(x, y)));
      drawSpots();
      return;
    }
    delete ui.overrides[SPOT_TAG];
    if (!d.moved) return;
    const values = d.part === "source" ? { source: d.patch.source } : { at: d.patch.at };
    if (d.part !== "source" && d.patch.source && !d.orig.source_auto) values.source = d.patch.source;
    run([{ cmd: "set_spot", spot: d.spot, values }]);
  });
  c.addEventListener("wheel", (e) => {
    // Ctrl + scroll zooms (the viewer's).
    if (e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    spotSize(e.deltaY < 0 ? 1 : -1);
  }, { passive: false });
  for (const b of document.querySelectorAll("#spot-kind button")) b.addEventListener("click", () => setSpotKind(b.dataset.kind));
  const slider = (id, key, digits) => {
    const range = $(id);
    const num = $(`${id}-num`);
    range.addEventListener("input", () => {
      num.value = Number(range.value).toFixed(digits);
      // The next spot's size follows the slider as it moves (the circle
      // under the pointer shows it); a selected spot changes on release.
      if (key === "size" && !selectedSpot()) {
        sp.size = Number(range.value);
        drawSpots();
      }
    });
    range.addEventListener("change", () => spotValue(key, Number(range.value)));
    num.addEventListener("change", () => {
      const v = Math.min(Number(range.max), Math.max(Number(range.min), Number(num.value.replace(",", "."))));
      if (Number.isFinite(v)) spotValue(key, v);
    });
  };
  slider("spot-size", "size", 1);
  slider("spot-feather", "feather", 0);
  slider("spot-opacity", "opacity", 0);
  $("spot-delete").addEventListener("click", deleteSpot);
  $("spot-dust").addEventListener("click", findDust);
  $("spot-object").addEventListener("click", () => setObjectMode(!sp.object));
  $("spot-clear").addEventListener("click", () => {
    const n = spotList().length;
    if (!n) return;
    const cmds = spotList().map((s) => s.index).sort((a, b) => b - a).map((spot) => ({ cmd: "remove_spot", spot }));
    run(cmds, "remove all spots");
    sp.selected = null;
  });
  $("spot-done").addEventListener("click", () => exitSpots());
  $("preview").addEventListener("load", () => drawSpots());
  new ResizeObserver(() => drawSpots()).observe($("viewer"));
}

// A straight scratch: the line moves onto it and is healed in pieces.
async function healLine(from, to) {
  try {
    const r = await queueEdit(() => invoke("heal_line", { from, to }));
    if (!r) return;
    setState(r.state);
    requestPreview(false);
    drawSpots();
  } catch (err) {
    showError(err);
  }
}

// Remove object: the next drag draws a box; Esc or the button again cancels.
function setObjectMode(on) {
  // A key reaches it though its button is off.
  if (on && aiFree.on) return toast(t("AI-free mode is on: this tool is off."), true);
  sp.object = on;
  $("spot-object").classList.toggle("active", on);
  $("spot-canvas").classList.toggle("boxing", on);
  status(on ? t("Remove object: click it, or drag a box round it") : t("Spot removal: click a blemish"));
  renderSpotPanel();
}

// The object clicked ({ point }) or boxed ({ rect }) is outlined (SAM, or
// the Subject model on the box), and one AI Remove spot covers all of it
// (removing an object in pieces brings it back).
async function removeObject(target) {
  setObjectMode(false);
  sp.busy = true;
  status(t("Finding the object…"));
  $("busy").hidden = false;
  const done = showWorking(t("Finding the object to remove…"));
  try {
    const before = spotList().length;
    const r = await queueEdit(() => aiAsking((aiOk) => invoke("remove_object", { ...target, aiOk })));
    if (!r) return;
    setState(r.state);
    ui.preview.filling = true;
    done();
    if (spotList().length > before) sp.selected = spotList()[spotList().length - 1].index;
    toast(r.notes.join(" "));
    requestPreview(false);
    renderSpotPanel();
  } catch (err) {
    showError(err);
  } finally {
    done();
    sp.busy = false;
    $("busy").hidden = true;
    status("");
    drawSpots();
  }
}

// Dust and hairs on the scan, healed as spots in one undo step.
async function findDust() {
  const b = $("spot-dust");
  b.disabled = true;
  try {
    const r = await queueEdit(() => invoke("find_dust"));
    if (!r) return;
    setState(r.state);
    toast(r.notes.join(" "));
    requestPreview(false);
    drawSpots();
  } catch (err) {
    showError(err);
  } finally {
    b.disabled = false;
  }
}

function deleteSpot() {
  const s = selectedSpot();
  if (!s) return;
  sp.selected = null;
  run([{ cmd: "remove_spot", spot: s.index }]);
}

// ---------------------------------------------------------------- enter / leave

async function enterSpots() {
  if (!ui.info || sp.on) return;
  if (typeof exitSelect === "function") exitSelect();
  if (ui.crop.on) await exitCrop(true);
  exitMasks();
  exitGuided();
  exitRedEye();
  setPicking(false);
  try {
    sp.frame = await invoke("mask_frame");
  } catch (e) {
    showError(e);
    return;
  }
  sp.on = true;
  $("spot-canvas").hidden = false;
  $("spot-panel").hidden = false;
  $("btn-spots").classList.add("active");
  // Zoom stays: retouching wants a close look.
  $("btn-wb").disabled = true;
  status(t("Spot removal: click a blemish"));
  renderSpotPanel();
}

function exitSpots() {
  exitRedEye();
  if (!sp.on) return;
  if (sp.object) setObjectMode(false);
  sp.on = false;
  sp.drag = null;
  delete ui.overrides[SPOT_TAG];
  $("spot-canvas").hidden = true;
  $("spot-panel").hidden = true;
  $("btn-spots").classList.remove("active");
  $("btn-wb").disabled = !ui.info;
  status(t("Ready"));
  requestPreview(false);
}

function toggleSpots() {
  if (sp.on) exitSpots();
  else enterSpots();
}

function spotsStateChanged() {
  if (!sp.on) return;
  invoke("mask_frame").then((f) => {
    sp.frame = f;
    renderSpotPanel();
  }).catch(() => renderSpotPanel());
}

function spotsPhotoChanged() {
  sp.selected = null;
  if (sp.on) exitSpots();
}
