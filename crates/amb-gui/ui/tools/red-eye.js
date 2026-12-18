// SPDX-License-Identifier: GPL-3.0-or-later
// Red eye (Lightroom's Red Eye tool: red eyes and pet eyes, Pupil size and
// Darken). Click an eye and the engine finds its pupil (red_eye_at); drag
// from the pupil's middle to its edge where it can't. Drag a corrected eye to
// move it. Every change is a protocol command (add_red_eye, set_red_eye,
// remove_red_eye) on Lightroom's RedEyeInfo; a drag previews an edited copy.
// Coordinates go through the mask tool's map (mask-draw.js), as the spots' do.
"use strict";

const RED_EYE_TAG = "RedEyeInfo";
// A pointer that moves less than this (px) clicks.
const RED_EYE_CLICK = 5;

const redEye = {
  on: false,
  frame: null,
  selected: null,      // an eye's index
  drag: null,
  hover: null,
  busy: false,
  // For new eyes.
  pet: false,
  pupil_size: 50,
  darken: 50,
  catchlight: true,
};

const redEyeList = () => ui.state?.red_eyes?.eyes ?? [];
const redEyeSelected = () => redEyeList().find((e) => e.index === redEye.selected) ?? null;
const redEyeToCanvas = (x, y) => toCanvas(x, y, redEye.frame, "red-eye-canvas");
const redEyeToFrame = (px, py) => toFrame(px, py, redEye.frame, "red-eye-canvas");

// ---------------------------------------------------------------- drawing

// An eye's radius on screen: its longer side, so a turned photo is right too.
function redEyeRadius(e) {
  const f = redEye.frame;
  return Math.max(e.size[0] * f.frame_width, e.size[1] * f.frame_height) * pxScale(f, "red-eye-canvas");
}

function redEyeDraw() {
  const c = $("red-eye-canvas");
  if (!redEye.on || c.hidden) return;
  const dpr = window.devicePixelRatio || 1;
  const [w, h] = [Math.round(c.clientWidth * dpr), Math.round(c.clientHeight * dpr)];
  if (c.width !== w || c.height !== h) [c.width, c.height] = [w, h];
  const g = c.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, c.clientWidth, c.clientHeight);
  if (!redEye.frame || !ui.preview.url) return;
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#f0b45a";
  const circle = ([x, y], r, colour) => {
    for (const [stroke, width] of [["rgba(0,0,0,0.55)", 3], [colour, 1.5]]) {
      g.beginPath();
      g.arc(x, y, r, 0, 2 * Math.PI);
      g.strokeStyle = stroke;
      g.lineWidth = width;
      g.stroke();
    }
  };
  const d = redEye.drag;
  for (const e of redEyeList()) {
    const at = d?.eye === e.index && d.to ? d.to : e.at;
    // Just outside the pupil, so the line doesn't cover what it did.
    circle(redEyeToCanvas(...at), redEyeRadius(e) * 1.6 + 3, e.index === redEye.selected ? accent : "#fff");
  }
  if (d?.add && d.radius > RED_EYE_CLICK) circle(d.start, d.radius, accent);
}

// ---------------------------------------------------------------- panel

function redEyeRender() {
  if (!redEye.on) return;
  const list = redEyeList();
  const e = redEyeSelected();
  if (!e) redEye.selected = null;
  const pet = e ? e.kind === "pet" : redEye.pet;
  for (const b of document.querySelectorAll("#red-eye-kind button")) b.classList.toggle("active", (b.dataset.kind === "pet") === pet);
  for (const key of ["pupil_size", "darken"]) {
    const id = `red-eye-${key === "darken" ? "darken" : "pupil"}`;
    const v = Math.round((e ?? redEye)[key]);
    $(id).value = v;
    $(`${id}-num`).value = v;
  }
  $("red-eye-catchlight").checked = (e ?? redEye).catchlight ?? true;
  $("red-eye-catchlight-row").hidden = !pet;
  $("red-eye-delete").disabled = !e;
  $("red-eye-clear").disabled = !list.length;
  $("red-eye-count").textContent = plural(list.length, "eye");
  const off = ui.state?.red_eyes?.on === false && list.length > 0;
  $("red-eye-hint").textContent = off
    ? t("Red eye is switched off in this photo's edit (Red eye on), so these corrections don't show.")
    : e
      ? t("Drag the eye to move its correction. Delete removes it; click another eye to correct that one.")
      : pet
        ? t("Click a pet's glowing pupil. Where it isn't found, drag from its middle to its edge.")
        : t("Click a red pupil. Where it isn't found, drag from its middle to its edge.");
  redEyeDraw();
}

// A control's new value: the selected eye's, else the next one's.
function redEyeSet(values) {
  const e = redEyeSelected();
  if (e) run([{ cmd: "set_red_eye", eye: e.index, values }]);
  else Object.assign(redEye, values);
  redEyeRender();
}

function redEyeDelete() {
  const e = redEyeSelected();
  if (!e) return;
  redEye.selected = null;
  run([{ cmd: "remove_red_eye", eye: e.index }]);
}

// ---------------------------------------------------------------- pointer

function redEyeHit(px, py) {
  const near = redEyeList().filter((e) => {
    const [x, y] = redEyeToCanvas(...e.at);
    return Math.hypot(px - x, py - y) <= Math.max(8, redEyeRadius(e) * 1.6 + 3);
  });
  return near.at(-1) ?? null;
}

// Correct the eye at `at` (frame fractions); `radius` (a fraction of the
// width) when it was drawn.
async function redEyeAdd(at, radius = null) {
  if (redEye.busy) return;
  redEye.busy = true;
  const before = redEyeList().length;
  try {
    const { pet, pupil_size: pupilSize, darken, catchlight } = redEye;
    const r = await queueEdit(() => invoke("red_eye_at", { eye: { at, radius, pet, pupil_size: pupilSize, darken, catchlight } }));
    if (!r) return;
    setState(r.state);
    const list = redEyeList();
    if (list.length > before) {
      redEye.selected = list.at(-1).index;
      requestPreview(false);
    } else if (r.notes.length) {
      toast(r.notes[0]);
    }
  } catch (err) {
    showError(err);
  } finally {
    redEye.busy = false;
    redEyeRender();
  }
}

// The tag with one eye moved, for the preview while it is dragged.
function redEyePreview(index, [x, y]) {
  const list = [...(ui.settings[RED_EYE_TAG] ?? [])];
  list[index] = String(list[index])
    .replace(/(^|,\s*)x = [^,]*/, `$1x = ${x.toFixed(6)}`)
    .replace(/(^|,\s*)y = [^,]*/, `$1y = ${y.toFixed(6)}`);
  ui.overrides[RED_EYE_TAG] = list;
  requestPreview(true);
}

function wireRedEyeCanvas() {
  const c = $("red-eye-canvas");
  const at = (e) => {
    const r = c.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  c.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || !redEye.frame || redEye.busy) return;
    e.preventDefault();
    try { c.setPointerCapture(e.pointerId); } catch { /* a synthetic pointer */ }
    const start = at(e);
    const hit = redEyeHit(...start);
    redEye.selected = hit?.index ?? null;
    redEye.drag = hit ? { eye: hit.index, start, from: hit.at } : { add: true, start, radius: 0 };
    redEyeRender();
  });
  c.addEventListener("pointermove", (e) => {
    const d = redEye.drag;
    if (!d) return;
    const p = at(e);
    const far = Math.hypot(p[0] - d.start[0], p[1] - d.start[1]);
    if (d.add) {
      d.radius = far;
    } else if (d.to || far >= RED_EYE_CLICK) {
      const [a, b] = [redEyeToFrame(...d.start), redEyeToFrame(...p)];
      d.to = [d.from[0] + b[0] - a[0], d.from[1] + b[1] - a[1]];
      redEyePreview(d.eye, d.to);
    }
    redEyeDraw();
  });
  c.addEventListener("pointerup", () => {
    const d = redEye.drag;
    redEye.drag = null;
    if (!d) return;
    if (d.add) {
      const px = redEye.frame.frame_width * pxScale(redEye.frame, "red-eye-canvas");
      redEyeAdd(redEyeToFrame(...d.start), d.radius > RED_EYE_CLICK ? d.radius / px : null);
    } else if (d.to) {
      delete ui.overrides[RED_EYE_TAG];
      run([{ cmd: "set_red_eye", eye: d.eye, values: { at: d.to } }]);
    }
    redEyeDraw();
  });
}

// ---------------------------------------------------------------- enter / leave

async function enterRedEye() {
  if (!ui.info || redEye.on) return;
  exitSelect();
  if (ui.crop.on) await exitCrop(true);
  exitMasks();
  exitSpots();
  exitGuided();
  setPicking(false);
  try {
    redEye.frame = await invoke("mask_frame");
  } catch (e) {
    showError(e);
    return;
  }
  redEye.on = true;
  $("red-eye-canvas").hidden = false;
  $("red-eye-panel").hidden = false;
  $("btn-wb").disabled = true;
  status(t("Red eye: click a pupil"));
  redEyeRender();
}

// Also from exitSpots, which every other tool calls as it opens.
function exitRedEye() {
  if (!redEye.on) return;
  redEye.on = false;
  redEye.drag = null;
  redEye.selected = null;
  const moved = RED_EYE_TAG in ui.overrides;
  delete ui.overrides[RED_EYE_TAG];
  $("red-eye-canvas").hidden = true;
  $("red-eye-panel").hidden = true;
  $("btn-wb").disabled = !ui.info;
  status(t("Ready"));
  if (moved) requestPreview(false);
}

function toggleRedEye() {
  if (redEye.on) exitRedEye();
  else enterRedEye();
}

// The edit changed: its crop may have moved the photo under the circles.
function redEyeStateChanged() {
  if (!redEye.on) return;
  invoke("mask_frame").then((f) => { redEye.frame = f; }).catch(showError).finally(redEyeRender);
}

function wireRedEye() {
  wireRedEyeCanvas();
  for (const b of document.querySelectorAll("#red-eye-kind button")) b.addEventListener("click", () => redEyeSet({ pet: b.dataset.kind === "pet" }));
  for (const [id, key] of [["red-eye-pupil", "pupil_size"], ["red-eye-darken", "darken"]]) {
    const [range, num] = [$(id), $(`${id}-num`)];
    range.addEventListener("input", () => { num.value = range.value; });
    range.addEventListener("change", () => redEyeSet({ [key]: Number(range.value) }));
    num.addEventListener("change", () => {
      const v = Number(num.value.replace(",", "."));
      if (Number.isFinite(v)) redEyeSet({ [key]: Math.min(100, Math.max(0, v)) });
      else redEyeRender();
    });
  }
  $("red-eye-catchlight").addEventListener("change", (e) => redEyeSet({ catchlight: e.target.checked }));
  $("red-eye-delete").addEventListener("click", redEyeDelete);
  $("red-eye-clear").addEventListener("click", () => {
    const cmds = redEyeList().map((e) => e.index).sort((a, b) => b - a).map((eye) => ({ cmd: "remove_red_eye", eye }));
    redEye.selected = null;
    if (cmds.length) run(cmds, "remove all red eyes");
  });
  $("red-eye-done").addEventListener("click", exitRedEye);
  $("spot-red-eye").addEventListener("click", enterRedEye);
  $("preview").addEventListener("load", redEyeDraw);
  new ResizeObserver(redEyeDraw).observe($("viewer"));
}
