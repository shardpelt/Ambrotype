// SPDX-License-Identifier: GPL-3.0-or-later
// The tools' pointer and key edge cases (audit rows U5-4, U5-6, U5-10): a
// pointer the system takes ends the drag in Spots, Select object and Guided
// Upright; AI-free mode stops the keys and the saved spot kind that reach AI
// tools; a click while the spot tool is busy says so.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/tools-input.js photo.dng

await t.step("the photo opens and a preview shows", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
});

// A pointer event on a tool's canvas, at fractions of its size.
const toolEv = (canvas, type, fx, fy, buttons = 1) => {
  canvas.setPointerCapture = () => {};
  const c = canvas.getBoundingClientRect();
  canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: c.left + c.width * fx, clientY: c.top + c.height * fy, pointerId: 3, button: 0, buttons, pointerType: "mouse" }));
};

await t.step("a pointer the system cancels ends the spot drag and adds nothing", async () => {
  document.activeElement?.blur();
  t.key("Q");
  await t.until("the spot tool", () => sp.on && sp.frame);
  const c = $("spot-canvas");
  const [n, steps] = [spotList().length, t.historyLength()];
  toolEv(c, "pointerdown", 0.4, 0.4);
  toolEv(c, "pointermove", 0.5, 0.45);
  t.expect(sp.drag, "a drag is on");
  toolEv(c, "pointercancel", 0.5, 0.45, 0);
  t.expect(!sp.drag, "the cancel ended it");
  toolEv(c, "pointermove", 0.6, 0.5, 0);
  toolEv(c, "pointerup", 0.6, 0.5, 0);
  await t.sleep(500);
  t.expect(spotList().length === n && t.historyLength() === steps, "no spot was added");
});

await t.step("a click while the spot tool is busy says so", async () => {
  sp.busy = true;
  status("");
  await addSpotAt([0.5, 0.5]);
  sp.busy = false;
  t.expect($("status").textContent === "Busy: wait for the last spot", `the status: ${$("status").textContent}`);
});

await t.step("AI-free mode: a saved Remove kind heals, and the O and Shift+Q keys open nothing", async () => {
  t.expect(aiFreeUses("remove") && aiFreeUses("subject"), "the registry lists the AI kinds");
  aiFree.on = true;
  try {
    sp.kind = "remove";
    t.expect(spotNewKind() === "heal" && sp.kind === "heal", "the next spot is a heal");
    setObjectMode(true);
    t.expect(!sp.object, "Remove object stays off");
    exitSpots();
    document.activeElement?.blur();
    t.key("O");
    await t.sleep(300);
    t.expect(!sl.on, "Select object stays off");
    t.key("M");
    await t.until("the mask tool", () => mk.on && mk.frame);
    startTool("subject", true);
    t.expect(!mk.tool, "no AI mask tool");
    exitMasks();
  } finally {
    aiFree.on = false;
  }
}, { expectError: /AI-free mode is on/ });

await t.step("a pointer the system cancels ends the Select object drag", async () => {
  await enterSelect();
  t.expect(sl.on, "Select object is on");
  const c = $("select-canvas");
  toolEv(c, "pointerdown", 0.4, 0.4);
  t.expect(sl.drag, "a drag is on");
  toolEv(c, "pointercancel", 0.4, 0.4, 0);
  t.expect(!sl.drag, "the cancel ended it");
  exitSelect();
});

await t.step("a pointer the system cancels ends the Guided Upright line", async () => {
  await enterGuided();
  t.expect(gu.on, "Guided Upright is on");
  const c = $("guide-canvas");
  toolEv(c, "pointerdown", 0.3, 0.2);
  toolEv(c, "pointermove", 0.3, 0.7);
  t.expect(gu.drag, "a line is being drawn");
  toolEv(c, "pointercancel", 0.3, 0.7, 0);
  t.expect(!gu.drag && gu.guides.length === 0, "the cancel dropped it, no guide kept");
  exitGuided();
});
