// SPDX-License-Identifier: GPL-3.0-or-later
// Red eye: on the synthetic eyes, a click finds a red and a pet's pupil, the
// sliders and a drag change one, and each change is one step.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/red-eye.js photo.dng
// with `amb testimage eyes` in .eyes/eyes.dng beside the photo.

// The photo's colour at a fraction of the frame, from the preview.
const colourAt = (x, y) => {
  const img = $("preview");
  const c = el("canvas", { width: String(img.naturalWidth), height: String(img.naturalHeight) });
  const g = c.getContext("2d");
  g.drawImage(img, 0, 0);
  return [...g.getImageData(Math.round(x * c.width), Math.round(y * c.height), 1, 1).data].slice(0, 3);
};
// A press at a fraction of the frame, with moves to more of them.
const press = (...points) => {
  const c = $("red-eye-canvas");
  const r = c.getBoundingClientRect();
  const fire = (type, [x, y]) => {
    const [px, py] = redEyeToCanvas(x, y);
    c.dispatchEvent(new PointerEvent(type, { clientX: r.left + px, clientY: r.top + py, button: 0, bubbles: true, pointerId: 1 }));
  };
  fire("pointerdown", points[0]);
  for (const p of points.slice(1)) fire("pointermove", p);
  fire("pointerup", points.at(-1));
};
const near = (a, b, by) => Math.abs(a - b) <= by;

await t.step("the eyes open", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await openPath(`${dirOf(ui.info.path)}/.eyes/eyes.dng`);
  await t.until("the eyes", () => fileName(ui.info.path) === "eyes.dng", 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0 && colourAt(0.318, 0.306)[0] > 150, 60000);
});

await t.step("Shift+E opens Red eye, and a click on a red pupil makes it dark in one step", async () => {
  t.key("Shift+E");
  await t.until("the tool", () => redEye.on && !$("red-eye-panel").hidden && redEye.frame);
  const steps = t.historyLength();
  press([0.3125, 0.3]);
  await t.until("the red eye", () => redEyeList().length === 1, 30000);
  const e = redEyeList()[0];
  t.expect(e.kind === "red" && near(e.at[0], 0.3125, 0.002) && near(e.at[1], 0.3, 0.003), `the pupil: ${JSON.stringify(e)}`);
  t.expect(near(e.size[0], 22 / 1600, 0.002), `its size: ${e.size}`);
  t.expect(t.historyLength() === steps + 1, "one history step");
  t.expect(redEye.selected === 0 && !$("red-eye-delete").disabled, "it is selected");
  await t.until("a dark pupil in the preview", () => colourAt(0.318, 0.306).every((v) => v < 70), 30000);
});

await t.step("a pet's eye, its sliders, and a click on skin", async () => {
  t.click('#red-eye-kind [data-kind="pet"]');
  await t.until("the red eye turned to a pet's", () => redEyeList()[0].kind === "pet");
  t.key("Ctrl+Z");
  await t.until("and back", () => redEyeList()[0].kind === "red");
  // Nothing selected: the choice is the next eye's.
  redEye.selected = null;
  t.click('#red-eye-kind [data-kind="pet"]');
  t.expect(!$("red-eye-catchlight-row").hidden, "a pet eye has a catchlight");
  press([0.6875, 0.7]);
  await t.until("the pet eye", () => redEyeList().length === 2, 30000);
  t.expect(redEyeList()[1].kind === "pet", "a pet eye");
  await t.until("a dark pupil in the preview", () => colourAt(0.682, 0.7).every((v) => v < 70), 30000);
  $("red-eye-darken").value = "80";
  $("red-eye-darken").dispatchEvent(new Event("change"));
  await t.until("Darken 80", () => near(redEyeList()[1].darken, 80, 0.01));
  $("red-eye-pupil-num").value = "20";
  $("red-eye-pupil-num").dispatchEvent(new Event("change"));
  await t.until("Pupil size 20", () => near(redEyeList()[1].pupil_size, 20, 0.01));
  // Skin has no pupil: a note, and nothing added.
  $("toast").hidden = true;
  press([0.05, 0.5]);
  await t.until("its note", () => !$("toast").hidden, 30000);
  t.expect($("toast").textContent.startsWith("No pupil found"), `the note: ${$("toast").textContent}`);
  t.expect(redEyeList().length === 2, "nothing added");
});

await t.step("a drawn circle is taken as given, moves by dragging, and Delete removes it", async () => {
  press([0.05, 0.5], [0.06, 0.5], [0.07, 0.5]);
  await t.until("the drawn eye", () => redEyeList().length === 3, 30000);
  t.expect(near(redEyeList()[2].size[0], 0.02, 0.003), `its size: ${redEyeList()[2].size}`);
  press([0.05, 0.5], [0.08, 0.5], [0.1, 0.55]);
  await t.until("it moved", () => near(redEyeList()[2].at[0], 0.1, 0.003) && near(redEyeList()[2].at[1], 0.55, 0.005), 30000);
  t.key("Delete");
  await t.until("it is gone", () => redEyeList().length === 2);
});

await t.step("Remove all is one step, and Escape leaves", async () => {
  const steps = t.historyLength();
  t.click("#red-eye-clear");
  await t.until("none left", () => redEyeList().length === 0);
  t.expect(t.historyLength() === steps + 1, "one history step");
  t.key("Escape");
  await t.until("the tool closed", () => !redEye.on && $("red-eye-panel").hidden && $("red-eye-canvas").hidden);
  // Opening another tool leaves this one.
  t.key("Shift+E");
  await t.until("the tool", () => redEye.on);
  t.key("Q");
  await t.until("spot removal instead", () => sp.on && !redEye.on);
  t.click("#spot-red-eye");
  await t.until("and back by its button", () => redEye.on && !sp.on);
  t.click("#red-eye-done");
  t.expect(!redEye.on, "Done closes it");
});
