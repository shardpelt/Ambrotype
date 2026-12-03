// SPDX-License-Identifier: GPL-3.0-or-later
// Colour-grading wheels widget (Lightroom "Color Grading"). Plain JS, no build step.
//
//   const wheels = AmbWheels.create(container, { onInput(changes), onCommit(changes) });
//   wheels.set({ SplitToningShadowHue: 210, SplitToningShadowSaturation: 35 });   // missing = 0
//
// Each wheel edits a hue, a saturation and a luminance, by Lightroom's names
// (wheelSetting below: the shadow and highlight wheels' hue and saturation are
// its split-toning settings, the rest ColorGrade{Region}{Hue|Sat|Lum}):
// hue 0..359 is the angle (0 = red pointing right, increasing counter-clockwise:
// yellow 60, green 120, cyan 180, blue 240, magenta 300 — the same HSV hues as
// the app's rainbow hue slider), saturation 0..100 is the distance from the
// centre, luminance −100..100 is the slider under the wheel.
"use strict";

(function () {
  const REGIONS = [
    { key: "Midtone", label: tKey("Midtones"), short: "Mid" },
    { key: "Shadow", label: tKey("Shadows"), short: "Shadows" },
    { key: "Highlight", label: tKey("Highlights"), short: "Highs" },
    { key: "Global", label: tKey("Global"), short: "Global" },
  ];
  const VIEWS = [
    { key: "3way", label: tKey("3-Way"), title: tKey("Shadows, midtones and highlights together") },
    { key: "Shadow", label: tKey("Shadows"), title: tKey("Shadows") },
    { key: "Midtone", label: tKey("Mid"), title: tKey("Midtones") },
    { key: "Highlight", label: tKey("Highs"), title: tKey("Highlights") },
    { key: "Global", label: tKey("Global"), title: tKey("Global") },
  ];
  // The setting a wheel's part edits, as amb_presets::color_grading::wheel names it.
  const wheelSetting = (region, k) => (region === "Shadow" || region === "Highlight") && k !== "Lum"
    ? `SplitToning${region}${k === "Sat" ? "Saturation" : "Hue"}`
    : `ColorGrade${region}${k}`;
  const TAGS = REGIONS.flatMap((r) => ["Hue", "Sat", "Lum"].map((k) => wheelSetting(r.key, k)));
  const RAINBOW = "linear-gradient(90deg,#e04848,#e6d33a,#4fbf4f,#3fc6c6,#4170e0,#d64fb5,#e04848)";
  const LUM_TRACK = "linear-gradient(90deg,#111,#888,#eee)";
  const WHEEL_VALUE = 0.8;  // HSV value of the painted wheel: bright but not glaring on a dark UI
  const GRAB = 10;          // CSS px around the puck that grabs it without jumping

  // ------------------------------------------------------------ colour helpers

  // HSV (h in degrees, s and v 0..1) to [r, g, b] 0..255.
  function hsv(h, s, v) {
    const f = (n) => {
      const k = (n + h / 60) % 6;
      return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    };
    return [f(5) * 255, f(3) * 255, f(1) * 255];
  }
  const rgbCss = ([r, g, b]) => `rgb(${Math.round(r)},${Math.round(g)},${Math.round(b)})`;

  // The wheel bitmap for a diameter in device pixels: hue around, saturation outwards,
  // anti-aliased rim. Cached, since every wheel of the same size looks the same.
  const wheelCache = new Map();
  function wheelImage(d) {
    if (wheelCache.has(d)) return wheelCache.get(d);
    const c = el("canvas");
    c.width = c.height = d;
    const g = c.getContext("2d");
    const img = g.createImageData(d, d);
    const r = d / 2;
    for (let y = 0; y < d; y++) {
      for (let x = 0; x < d; x++) {
        const dx = x + 0.5 - r;
        const dy = r - (y + 0.5);       // y up, so hue increases counter-clockwise
        const dist = Math.hypot(dx, dy);
        const alpha = Math.min(1, Math.max(0, r - dist));
        if (!alpha) continue;
        const hue = (Math.atan2(dy, dx) * 180 / Math.PI + 360) % 360;
        const [R, G, B] = hsv(hue, Math.min(1, dist / r), WHEEL_VALUE);
        const i = (y * d + x) * 4;
        img.data[i] = R; img.data[i + 1] = G; img.data[i + 2] = B; img.data[i + 3] = alpha * 255;
      }
    }
    g.putImageData(img, 0, 0);
    wheelCache.set(d, c);
    return c;
  }

  const num = (v) => {
    const n = Number(v);
    return Number.isFinite(n) ? n : 0;
  };
  const signed = (v) => (v > 0 ? "+" + v : String(v));

  // ------------------------------------------------------------ one wheel

  // The functions below take one wheel's state and parts, `wh` (made in
  // makeWheel): its `region`, `emit`, `value` ({ Hue, Sat, Lum }), `drag`
  // ({ start, offset: [dx, dy] } while the puck is dragged), `diameter` (CSS px),
  // and its elements.

  const wheelTag = (wh, k) => wheelSetting(wh.region.key, k);

  // A labelled range slider with a numeric readout; drag = input, release = commit,
  // double-click = reset to 0.
  function wheelSlider(wh, label, key, track) {
    // The range and the full name are the registry's.
    const def = ui.defs.get(wheelTag(wh, key));
    const row = el("label", { class: "amb-wheel-row", title: t(def.label) });
    const text = el("span", {}, t(label));
    const input = el("input", { type: "range" });
    input.min = def.min; input.max = def.max; input.step = def.step;
    if (track) input.style.setProperty("--track", track);
    const out = el("output");
    row.append(text, input, out);
    const value = wh.value;
    let start = null;
    input.addEventListener("pointerdown", () => (start = { ...value }));
    input.addEventListener("input", () => {
      if (!start) start = { ...value };
      value[key] = Number(input.value);
      wheelRender(wh);
      wh.emit("input", { [wheelTag(wh, key)]: value[key] });
    });
    input.addEventListener("change", () => {
      value[key] = Number(input.value);
      wheelRender(wh);
      if (!start || start[key] !== value[key]) wh.emit("commit", { [wheelTag(wh, key)]: value[key] });
      start = null;
    });
    input.addEventListener("dblclick", () => {
      if (value[key] === 0) return;
      value[key] = 0;
      wheelRender(wh);
      wh.emit("commit", { [wheelTag(wh, key)]: 0 });
    });
    return { row, input, out };
  }

  // ---------------------------------------------------- drawing

  function wheelResize(wh) {
    const w = Math.floor(wh.disc.clientWidth);
    if (!w) return;
    const dpr = window.devicePixelRatio || 1;
    wh.diameter = w;
    wh.canvas.style.width = wh.canvas.style.height = w + "px";
    wh.canvas.width = wh.canvas.height = Math.round(w * dpr);
    wheelDraw(wh);
  }

  const wheelRadius = (wh) => wh.diameter / 2 - 1;
  function wheelPuckPos(wh, hue = wh.value.Hue, sat = wh.value.Sat) {
    const a = (hue * Math.PI) / 180;
    const r = (sat / 100) * wheelRadius(wh);
    return [wh.diameter / 2 + Math.cos(a) * r, wh.diameter / 2 - Math.sin(a) * r];
  }

  function wheelDraw(wh) {
    const { canvas, g, diameter, value } = wh;
    if (!diameter) return;
    const dpr = canvas.width / diameter;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, canvas.width, canvas.height);
    const inset = Math.round(dpr); // keep the rim 1 CSS px inside the canvas
    g.drawImage(wheelImage(canvas.width - 2 * inset), inset, inset);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const c = diameter / 2;
    // Centre mark, so "no tint" is easy to find.
    g.strokeStyle = "rgba(0,0,0,0.35)";
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(c - 4, c); g.lineTo(c + 4, c);
    g.moveTo(c, c - 4); g.lineTo(c, c + 4);
    g.stroke();
    // Puck: the chosen colour, with a light ring and a dark halo for contrast.
    const [px, py] = wheelPuckPos(wh);
    const pr = diameter > 150 ? 7 : 5.5;
    g.beginPath();
    g.arc(px, py, pr + 1.5, 0, Math.PI * 2);
    g.fillStyle = "rgba(0,0,0,0.55)";
    g.fill();
    g.beginPath();
    g.arc(px, py, pr, 0, Math.PI * 2);
    g.fillStyle = rgbCss(hsv(value.Hue, value.Sat / 100, WHEEL_VALUE));
    g.fill();
    g.lineWidth = 2;
    g.strokeStyle = wh.drag ? "#fff" : "#e6e6e8";
    g.stroke();
  }

  // Sync the sliders, readout and canvas with `value`.
  function wheelRender(wh) {
    const { rows, value } = wh;
    for (const k of ["Hue", "Sat", "Lum"]) {
      rows[k].input.value = value[k];
      rows[k].out.textContent = k === "Lum" ? signed(value[k]) : String(value[k]);
    }
    rows.Sat.input.style.setProperty("--track",
      `linear-gradient(90deg,#808080,${rgbCss(hsv(value.Hue, 1, 0.9))})`);
    wh.readout.textContent = t("H {hue} · S {sat}", { hue: value.Hue, sat: value.Sat });
    wh.name.classList.toggle("changed", value.Sat !== 0 || value.Lum !== 0);
    wheelDraw(wh);
  }

  // ---------------------------------------------------- interaction

  // Move the puck to a canvas position. Shift keeps the hue (Lightroom), changing
  // saturation only.
  function wheelMoveTo(wh, x, y, keepHue) {
    const { value } = wh;
    const dx = x - wh.diameter / 2;
    const dy = wh.diameter / 2 - y;
    const sat = Math.min(100, Math.round((Math.hypot(dx, dy) / wheelRadius(wh)) * 100));
    const hue = keepHue ? value.Hue : Math.round((Math.atan2(dy, dx) * 180 / Math.PI + 360) % 360) % 360;
    if (hue === value.Hue && sat === value.Sat) return false;
    value.Hue = hue;
    value.Sat = sat;
    return true;
  }

  const wheelHueSat = (wh) => ({ [wheelTag(wh, "Hue")]: wh.value.Hue, [wheelTag(wh, "Sat")]: wh.value.Sat });

  // A press at canvas (x, y): on the wheel or the puck it starts a drag (the puck
  // keeps its offset so it does not jump; elsewhere it jumps to the pointer).
  // False when the press missed.
  function wheelPress(wh, x, y, keepHue) {
    const [px, py] = wheelPuckPos(wh);
    const c = wh.diameter / 2;
    if (Math.hypot(x - c, y - c) > wheelRadius(wh) + GRAB && Math.hypot(x - px, y - py) > GRAB) return false;
    const onPuck = Math.hypot(x - px, y - py) <= GRAB;
    wh.drag = { start: { ...wh.value }, offset: onPuck ? [px - x, py - y] : [0, 0] };
    wh.el.classList.add("dragging");
    if (!onPuck && wheelMoveTo(wh, x, y, keepHue)) { wheelRender(wh); wh.emit("input", wheelHueSat(wh)); } else wheelDraw(wh);
    return true;
  }

  function wheelEndDrag(wh) {
    if (!wh.drag) return;
    const { start } = wh.drag;
    wh.drag = null;
    wh.el.classList.remove("dragging");
    wheelDraw(wh);
    const changes = {};
    if (start.Hue !== wh.value.Hue) changes[wheelTag(wh, "Hue")] = wh.value.Hue;
    if (start.Sat !== wh.value.Sat) changes[wheelTag(wh, "Sat")] = wh.value.Sat;
    if (Object.keys(changes).length) wh.emit("commit", changes);
  }

  function makeWheel(region, emit) {
    const wh = { region, emit, value: { Hue: 0, Sat: 0, Lum: 0 }, drag: null, diameter: 0 };
    const { value } = wh;
    const tag = (k) => wheelTag(wh, k);

    const root = el("div", { class: "amb-wheel" });
    root.dataset.region = region.key;
    const head = el("div", { class: "amb-wheel-head" });
    const name = el("span", { class: "amb-wheel-name" }, t(region.label));
    const readout = el("span", { class: "amb-wheel-val" });
    head.append(name, readout);

    const disc = el("div", { class: "amb-wheel-disc" });
    const canvas = el("canvas", { title: t("Drag to set hue and saturation · Shift-drag: saturation only · double-click to reset") });
    disc.append(canvas);
    Object.assign(wh, { el: root, name, readout, disc, canvas, g: canvas.getContext("2d") });

    wh.rows = {
      Hue: wheelSlider(wh, tKey("Hue"), "Hue", RAINBOW),
      Sat: wheelSlider(wh, tKey("Saturation"), "Sat", null),
      Lum: wheelSlider(wh, tKey("Luminance"), "Lum", LUM_TRACK),
    };
    const { rows } = wh;
    rows.Hue.row.classList.add("amb-detail");
    rows.Sat.row.classList.add("amb-detail");
    root.append(head, disc, rows.Hue.row, rows.Sat.row, rows.Lum.row);

    function local(e) {
      const r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    }

    canvas.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || !wh.diameter) return;
      const [x, y] = local(e);
      if (!wheelPress(wh, x, y, e.shiftKey)) return;
      canvas.setPointerCapture(e.pointerId);
      e.preventDefault();
    });

    canvas.addEventListener("pointermove", (e) => {
      if (!wh.drag) return;
      const [x, y] = local(e);
      if (wheelMoveTo(wh, x + wh.drag.offset[0], y + wh.drag.offset[1], e.shiftKey)) {
        wheelRender(wh);
        emit("input", wheelHueSat(wh));
      }
    });

    canvas.addEventListener("pointerup", () => wheelEndDrag(wh));
    canvas.addEventListener("pointercancel", () => wheelEndDrag(wh));

    canvas.addEventListener("dblclick", () => {
      if (value.Hue === 0 && value.Sat === 0) return;
      const changes = {};
      if (value.Hue !== 0) changes[tag("Hue")] = 0;
      if (value.Sat !== 0) changes[tag("Sat")] = 0;
      value.Hue = 0;
      value.Sat = 0;
      wheelRender(wh);
      emit("commit", changes);
    });

    // Next frame: resizing the canvas inside the callback loops the observer.
    const resize = () => wheelResize(wh);
    const observer = new ResizeObserver(() => requestAnimationFrame(resize));
    observer.observe(disc);
    wheelRender(wh);

    return {
      el: root,
      region: region.key,
      dragging: () => Boolean(wh.drag),
      set(values) {
        for (const k of ["Hue", "Sat", "Lum"]) value[k] = Math.round(num(values ? values[tag(k)] : 0));
        value.Hue = ((value.Hue % 360) + 360) % 360;
        wheelRender(wh);
      },
      get: () => ({ [tag("Hue")]: value.Hue, [tag("Sat")]: value.Sat, [tag("Lum")]: value.Lum }),
      refresh: resize,
      destroy: () => observer.disconnect(),
    };
  }

  // ------------------------------------------------------------ widget

  function create(container, options = {}) {
    const onInput = options.onInput || (() => {});
    const onCommit = options.onCommit || (() => {});
    const emit = (kind, changes) => (kind === "input" ? onInput : onCommit)({ ...changes });

    const root = el("div", { class: "amb-wheels" });
    const tabs = el("div", { class: "amb-tabs" });
    const body = el("div", { class: "amb-wheels-body" });
    const wheels = REGIONS.map((r) => makeWheel(r, emit));
    for (const w of wheels) body.append(w.el);
    const tabButtons = new Map();
    for (const v of VIEWS) {
      const b = el("button", { type: "button", title: t(v.title) }, t(v.label));
      b.addEventListener("click", () => view(v.key));
      tabButtons.set(v.key, b);
      tabs.append(b);
    }
    root.append(tabs, body);
    container.append(root);

    let current = null;
    function view(key) {
      if (key === undefined) return current;
      if (!tabButtons.has(key)) throw new Error(`AmbWheels: unknown view ${key}`);
      current = key;
      body.dataset.view = key;
      for (const [k, b] of tabButtons) b.classList.toggle("active", k === key);
      for (const w of wheels) w.el.hidden = key === "3way" ? w.region === "Global" : w.region !== key;
      // Hidden wheels have no size; the ResizeObserver redraws them as they appear.
      return current;
    }
    view(VIEWS.some((v) => v.key === options.view) ? options.view : "3way");

    return {
      element: root,
      /** Load values from the app state: { SplitToningShadowHue: 210, ... }; missing = 0.
       *  A wheel being dragged keeps its values. */
      set(values) { for (const w of wheels) if (!w.dragging()) w.set(values || {}); },
      /** All twelve values. */
      get() { return Object.assign({}, ...wheels.map((w) => w.get())); },
      /** Current view ("3way", "Shadow", "Midtone", "Highlight", "Global"); with an argument, switch. */
      view,
      refresh() { for (const w of wheels) w.refresh(); },
      destroy() { for (const w of wheels) w.destroy(); root.remove(); },
    };
  }

  window.AmbWheels = { create, TAGS, hsv };
})();
