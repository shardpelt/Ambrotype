// SPDX-License-Identifier: GPL-3.0-or-later
// The Masking panel: open it by its key, draw a linear, a radial and a brush
// mask with the pointer, set a mask's slider, rename, hide, invert and delete
// a mask, click a polygon, paint with Auto mask. Each change is one history
// step that Ctrl+Z undoes. No AI masks.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/masks.js photo.dng

await t.step("the photo opens and a preview shows", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
});

// Pointer events on the mask canvas from (fx0, fy0) to (fx1, fy1), as fractions of its size.
const maskDrag = async ([fx0, fy0], [fx1, fy1]) => {
  const canvas = $("mask-canvas");
  canvas.setPointerCapture = () => {}; // the pointer is made up here
  const c = canvas.getBoundingClientRect();
  const at = (fx, fy) => [c.left + c.width * fx, c.top + c.height * fy];
  const ev = (type, [x, y], buttons) => canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, pointerId: 7, button: 0, buttons, pointerType: "mouse" }));
  ev("pointerdown", at(fx0, fy0), 1);
  for (const f of [0.25, 0.5, 0.75, 1]) {
    ev("pointermove", at(fx0 + (fx1 - fx0) * f, fy0 + (fy1 - fy0) * f), 1);
    await t.sleep(20);
  }
  ev("pointerup", at(fx1, fy1), 0);
};

let steps0 = 0;
let masks0 = 0;

// The panel draws a change once it has read the mask's frame back, a moment
// after the edit holds it: what it shows is waited for, not read at once.
const maskSlider = (tag) => t.until(`the panel's ${tag} slider`, () =>
  $("mask-sliders").querySelector(`label[title="${tag}"]`)?.closest(".row")?.querySelector('input[type="range"]'));

// Draw a mask with the key `key`, and wait for it to be the newest one.
const drawMask = async (key, from, to, kind) => {
  const steps = t.historyLength();
  const n = maskList().length;
  document.activeElement?.blur();
  t.key(key);
  await t.until(`the ${kind} tool`, () => mk.tool === kind);
  await maskDrag(from, to);
  await t.until(`a ${kind} mask`, () => maskList().length === n + 1 && mk.selected === n);
  await t.until("a history step", () => t.historyLength() === steps + 1);
  t.expect(maskList()[n].parts[0].kind === kind, `the part is ${maskList()[n].parts[0].kind}`);
  t.expect(t.setting(MASK_TAG).length === n + 1, "the edit holds the mask");
};

await t.step("M opens the Masking panel", async () => {
  document.activeElement?.blur();
  t.key("M");
  await t.until("the mask tool", () => mk.on && mk.frame && t.visible("#mask-panel") && t.visible("#mask-canvas"), 30000);
  steps0 = t.historyLength();
  masks0 = maskList().length;
  t.expect($("mask-new").querySelectorAll("button").length >= 3, "the kinds of new mask");
});

await t.step("a dragged linear gradient is one history step; Ctrl+Z undoes it", async () => {
  await drawMask("L", [0.3, 0.5], [0.7, 0.5], "linear");
  t.expect(!mk.tool, "the tool stops after one gradient");
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === masks0 && t.historyLength() === steps0);
});

await t.step("a dragged radial gradient is one history step; Ctrl+Z undoes it", async () => {
  await drawMask("Shift+R", [0.5, 0.5], [0.7, 0.7], "radial");
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === masks0 && t.historyLength() === steps0);
});

await t.step("turning a radial keeps its shape: its corners turn, as Lightroom keeps them", async () => {
  await drawMask("Shift+R", [0.5, 0.5], [0.6, 0.75], "radial");
  const i = mk.selected;
  const before = maskList()[i].parts[0];
  const r0 = radialAxes(before);
  const steps = t.historyLength();
  const angle = await t.until("an Angle slider on the radial", () =>
    [...$("mask-part-settings").querySelectorAll('input[type="range"]')].find((x) => Number(x.min) === -180));
  angle.value = "30";
  angle.dispatchEvent(new Event("input", { bubbles: true }));
  angle.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("turned", () => maskList()[i].parts[0].Angle === 30 && t.historyLength() === steps + 1, 30000);
  const after = maskList()[i].parts[0];
  const r1 = radialAxes(after);
  t.expect(Math.abs(r1.a - r0.a) < 0.5 && Math.abs(r1.b - r0.b) < 0.5, `same half-axes: ${r0.a}x${r0.b} then ${r1.a}x${r1.b}`);
  t.expect(Math.abs(r1.cx - r0.cx) < 1e-6 && Math.abs(r1.cy - r0.cy) < 1e-6, "same centre");
  t.expect(Math.abs(after.Left - before.Left) > 1e-4, "the corners moved with the turn");
  t.key("Ctrl+Z");
  await t.until("turn undone", () => (maskList()[i].parts[0].Angle ?? 0) === 0 && t.historyLength() === steps);
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === masks0);
});

await t.step("a brush stroke makes a brush mask as one step; Ctrl+Z undoes it", async () => {
  await drawMask("B", [0.3, 0.3], [0.6, 0.6], "brush");
  t.expect(maskList()[masks0].parts[0].strokes >= 1, "a stroke");
  // The brush stays on to paint more; Esc stops it, and the panel stays.
  t.key("Escape");
  await t.until("the brush stopped", () => !mk.tool);
  t.expect(mk.on, "the Masking panel is still open");
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === masks0 && t.historyLength() === steps0);
});

await t.step("a mask's slider sets its correction, as one step", async () => {
  await drawMask("L", [0.3, 0.5], [0.7, 0.5], "linear");
  const steps = t.historyLength();
  const tag = "LocalExposure2012";
  const input = await maskSlider(tag);
  t.expect(!selectedMask().sliders[tag], "no exposure to begin with");
  const v = Number(input.max) / 2;
  input.value = String(v);
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("the mask's exposure", () => selectedMask()?.sliders[tag] === v, 30000);
  t.expect(t.setting(MASK_TAG)[mk.selected].LocalExposure2012 !== undefined, "the edit holds the correction");
  await t.until("a history step", () => t.historyLength() === steps + 1);
  t.key("Ctrl+Z");
  await t.until("undone", () => !selectedMask()?.sliders[tag] && t.historyLength() === steps);
});

await t.step("a mask has a Glow slider, and moving it sets amb:LocalGlow", async () => {
  const steps = t.historyLength();
  const tag = "amb:LocalGlow";
  const input = await maskSlider(tag);
  t.expect(!selectedMask().sliders[tag], "no glow to begin with");
  input.value = "40";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("the mask's glow", () => selectedMask()?.sliders[tag] === 40, 30000);
  t.expect(t.setting(MASK_TAG)[mk.selected][tag] !== undefined, "the edit holds the correction");
  t.key("Ctrl+Z");
  await t.until("undone", () => !selectedMask()?.sliders[tag] && t.historyLength() === steps);
});

await t.step("a mask has its own colour grading, folded until it is used", async () => {
  const steps = t.historyLength();
  const tag = "LocalColorGradeShadowSat";
  const input = await maskSlider(tag);
  t.expect(!input.closest("details").open, "a grading slider in a folded section");
  input.value = "50";
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("the mask's grading", () => selectedMask()?.sliders[tag] === 50, 30000);
  t.expect(Number(t.setting(MASK_TAG)[mk.selected][tag]) === 50, "held as Lightroom holds it, a whole number");
  await t.until("the section open", () => $("mask-sliders").querySelector("details")?.open);
  const blending = await maskSlider("LocalColorGradeBlending");
  t.expect(blending.value === "50", "Blending starts at its default");
  t.key("Ctrl+Z");
  await t.until("undone", () => !selectedMask()?.sliders[tag] && t.historyLength() === steps);
});

await t.step("rename, hide and invert a mask, each one step", async () => {
  const i = masks0;
  const row = () => $("mask-list").querySelectorAll(".mask-row")[i];
  // Rename: double-click the name, type, Enter.
  let steps = t.historyLength();
  row().querySelector(".mask-name").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  const box = row().querySelector('input[type="text"]');
  t.expect(box, "a name box");
  box.value = "Sky grad";
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await t.until("renamed", () => maskList()[i].name === "Sky grad" && t.historyLength() === steps + 1);
  // Hide: the eye box, clicked (the row's own click once redrew the list
  // before the box's change came, and the click did nothing).
  steps = t.historyLength();
  row().querySelector('input[type="checkbox"]').click();
  await t.until("hidden", () => maskList()[i].active === false && t.historyLength() === steps + 1);
  // Invert the part.
  steps = t.historyLength();
  const inv = $("mask-parts").querySelector('input[type="checkbox"]');
  inv.checked = true;
  inv.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("inverted", () => maskList()[i].parts[0].invert === true && t.historyLength() === steps + 1);
  for (let k = 0; k < 3; k++) t.key("Ctrl+Z");
  await t.until("all undone", () => maskList()[i].name !== "Sky grad" && maskList()[i].active && !maskList()[i].parts[0].invert);
});

await t.step("the × deletes the mask as one step; Ctrl+Z brings it back", async () => {
  const steps = t.historyLength();
  const n = maskList().length;
  t.click($("mask-list").querySelectorAll(".mask-row .icon-x")[n - 1]);
  await t.until("deleted", () => maskList().length === n - 1 && t.historyLength() === steps + 1);
  t.key("Ctrl+Z");
  await t.until("back", () => maskList().length === n);
  // Leave nothing behind for the scripts that follow.
  while (t.historyLength() > steps0) {
    const len = t.historyLength();
    t.key("Ctrl+Z");
    await t.until("one more undo", () => t.historyLength() < len);
  }
  t.expect(maskList().length === masks0, "the masks as they were");
});

// One click on the mask canvas, at fractions of its size.
const maskClick = ([fx, fy]) => {
  const canvas = $("mask-canvas");
  canvas.setPointerCapture = () => {};
  const c = canvas.getBoundingClientRect();
  const [x, y] = [c.left + c.width * fx, c.top + c.height * fy];
  for (const [type, buttons] of [["pointerdown", 1], ["pointerup", 0]]) {
    canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, pointerId: 7, button: 0, buttons, pointerType: "mouse" }));
  }
};

await t.step("a polygon clicked corner by corner is one step; Ctrl+Z undoes it", async () => {
  const steps = t.historyLength();
  const n = maskList().length;
  document.activeElement?.blur();
  t.key("Shift+L");
  await t.until("the polygon tool", () => mk.tool === "polygon");
  // Apart in time, so no two clicks make a double-click.
  for (const p of [[0.3, 0.3], [0.7, 0.3], [0.6, 0.7], [0.35, 0.65]]) {
    maskClick(p);
    await t.sleep(450);
  }
  t.key("Backspace");
  t.expect(maskPoly.points.length === 3, "Backspace takes back a corner");
  maskClick([0.3, 0.3]); // the first corner closes it
  await t.until("a polygon mask", () => maskList().length === n + 1 && mk.selected === n);
  await t.until("a history step", () => t.historyLength() === steps + 1);
  const part = maskList()[n].parts[0];
  t.expect(part.kind === "polygon" && part.points.length === 3, `the part is ${part.kind} with ${part.points?.length} corners`);
  t.expect(!mk.tool, "the tool stops when the outline closes");
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === n && t.historyLength() === steps);
});

await t.step("A ticks Auto mask, and a brush stroke carries it", async () => {
  const n = maskList().length;
  const steps = t.historyLength();
  const was = mk.brush.auto;
  document.activeElement?.blur();
  t.key("B");
  await t.until("the brush tool", () => mk.tool === "brush");
  if (!mk.brush.auto) t.key("A");
  await t.until("Auto mask ticked", () => mk.brush.auto && $("mask-auto")?.checked);
  await maskDrag([0.3, 0.3], [0.6, 0.6]);
  await t.until("a brush mask", () => maskList().length === n + 1 && t.historyLength() === steps + 1);
  const stroke = t.setting(MASK_TAG)[n].CorrectionMasks[0].Masks[0];
  t.expect(String(stroke["amb:AutoMask"]) === "true", `the stroke is an auto-mask one: ${JSON.stringify(stroke["amb:AutoMask"])}`);
  t.key("Escape");
  await t.until("the brush stopped", () => !mk.tool);
  t.key("Ctrl+Z");
  await t.until("undone", () => maskList().length === n && t.historyLength() === steps);
  if (mk.brush.auto !== was) maskAutoToggle();
});

// A pointer event on the mask canvas, at fractions of its size.
const maskEv = (type, [fx, fy], buttons) => {
  const canvas = $("mask-canvas");
  canvas.setPointerCapture = () => {};
  const c = canvas.getBoundingClientRect();
  canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: c.left + c.width * fx, clientY: c.top + c.height * fy, pointerId: 7, button: 0, buttons, pointerType: "mouse" }));
};

// Undo back to the history length `steps`.
const undoTo = async (steps) => {
  while (t.historyLength() > steps) {
    const len = t.historyLength();
    t.key("Ctrl+Z");
    await t.until("one more undo", () => t.historyLength() < len);
  }
};

await t.step("Esc in the middle of a drag cancels it: releasing adds no mask", async () => {
  const n = maskList().length;
  const steps = t.historyLength();
  document.activeElement?.blur();
  t.key("Shift+R");
  await t.until("the radial tool", () => mk.tool === "radial");
  maskEv("pointerdown", [0.5, 0.5], 1);
  maskEv("pointermove", [0.7, 0.7], 1);
  t.key("Escape");
  await t.until("the tool stopped", () => !mk.tool && !mk.drag);
  maskEv("pointerup", [0.7, 0.7], 0);
  await t.sleep(600);
  t.expect(maskList().length === n && t.historyLength() === steps, "nothing was added");
});

await t.step("two quick brush strokes make one mask with both strokes", async () => {
  const n = maskList().length;
  const steps = t.historyLength();
  document.activeElement?.blur();
  t.key("B");
  await t.until("the brush tool", () => mk.tool === "brush");
  for (const y of [0.3, 0.5]) {
    maskEv("pointerdown", [0.3, y], 1);
    maskEv("pointermove", [0.6, y], 1);
    maskEv("pointerup", [0.6, y], 0);
  }
  await t.until("both strokes in", () => maskList().length >= n + 1 && maskList()[n].parts[0].strokes >= 2, 30000);
  await t.sleep(300);
  t.expect(maskList().length === n + 1, `one mask, not ${maskList().length - n}`);
  t.key("Escape");
  await undoTo(steps);
});

await t.step("Add brush part on another mask starts a new part, not the one painted before", async () => {
  const n = maskList().length;
  const steps = t.historyLength();
  await drawMask("B", [0.3, 0.3], [0.6, 0.3], "brush");
  t.key("Escape");
  await drawMask("B", [0.3, 0.6], [0.6, 0.6], "brush");
  t.key("Escape");
  await t.until("both brush masks", () => maskList().length === n + 2 && !mk.tool);
  selectMask(n);
  startTool("brush", false);
  await maskDrag([0.3, 0.45], [0.6, 0.45]);
  await t.until("a new part on the first mask", () => maskList()[n].parts.length === 2, 30000);
  t.expect(maskList()[n + 1].parts.length === 1, "the other mask untouched");
  t.key("Escape");
  await undoTo(steps);
});

await t.step("renaming a mask: Escape keeps the name even when the box blurs, Enter saves once", async () => {
  await drawMask("L", [0.3, 0.5], [0.7, 0.5], "linear");
  const i = maskList().length - 1;
  const steps = t.historyLength();
  const row = () => $("mask-list").querySelectorAll(".mask-row")[i];
  const rename = (text) => {
    row().querySelector(".mask-name").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    const box = row().querySelector('input[type="text"]');
    box.value = text;
    return box;
  };
  const was = maskList()[i].name;
  let box = rename("Cancelled");
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  box.dispatchEvent(new Event("blur"));
  await t.sleep(400);
  t.expect(maskList()[i].name === was && t.historyLength() === steps, "Escape then blur saves nothing");
  box = rename("Saved once");
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  box.dispatchEvent(new Event("blur"));
  await t.until("renamed", () => maskList()[i].name === "Saved once");
  await t.sleep(400);
  t.expect(t.historyLength() === steps + 1, `one history step, not ${t.historyLength() - steps}`);
  await undoTo(steps - 1);
});

await t.step("double-clicking a mask slider puts the setting's default back", async () => {
  await drawMask("Shift+R", [0.5, 0.5], [0.7, 0.7], "radial");
  const feather = () => [...$("mask-panel").querySelectorAll(".mask-slider")].find((r) => r.querySelector("label").textContent === "Feather");
  const input = feather().querySelector('input[type="range"]');
  input.value = "80";
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await t.until("feather 80", () => selectedPart().Feather === 80);
  feather().querySelector('input[type="range"]').dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await t.until("feather back to its default", () => selectedPart().Feather === maskDefault("Feather"));
  await undoTo(steps0);
});

await t.step("Shift+O shows the mask as an outline; a slider drag hides the overlay, a mask drag does not", async () => {
  await drawMask("Shift+R", [0.5, 0.5], [0.7, 0.7], "radial");
  const calls = [];
  const core = tauri.core;
  tauri.core = { ...core, invoke: (cmd, args) => (cmd === "preview" && calls.push(args), core.invoke(cmd, args)) };
  try {
    t.key("Shift+O");
    await t.until("outline on, overlay on", () => mk.outline && mk.overlay && $("mask-outline").checked);
    await t.until("a preview asks for the outline", () => calls.some((a) => a.mask?.outline === true && a.mask.index === mk.selected), 30000);
    t.expect(maskOverlayIndex() === mk.selected, "the overlay shows");
    // A mask slider is a develop slider: the red steps aside while it is held.
    const input = [...$("mask-panel").querySelectorAll('input[type="range"]')][0];
    input.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerId: 3, button: 0 }));
    t.expect(maskOverlayIndex() === null, "the overlay hides while a slider is held");
    input.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 3, button: 0 }));
    t.expect(maskOverlayIndex() === mk.selected, "the overlay is back on release");
    // A drag on the photo (a handle or a brush) does not hide it.
    await maskDrag([0.55, 0.5], [0.6, 0.5]);
    t.expect(maskOverlayIndex() === mk.selected, "a drag on the photo keeps the overlay");
  } finally {
    tauri.core = core;
    t.key("Shift+O");
  }
  await t.until("outline off", () => !mk.outline);
  await undoTo(steps0);
});

await t.step("Esc leaves the Masking panel", async () => {
  t.key("Escape");
  await t.until("closed", () => !mk.on && !t.visible("#mask-panel"));
});
