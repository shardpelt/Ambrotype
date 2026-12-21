// SPDX-License-Identifier: GPL-3.0-or-later
// The collage maker's free arrangement: snapping a dragged frame.
// Alt is held only while moving: pressed on the frame it moves the photo instead.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/collage.js photo.dng

await t.step("a frame dragged near another's line snaps to it and shows a guide; Alt turns it off", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await collageFlow();
  await t.until("the collage maker", () => $("collage-dialog").open && collage.templates.length);
  toggleFree();
  // Two frames: the second well away from any line of the first or of the canvas.
  collage.t.cells = [[0.1, 0.1, 0.3, 0.3], [0.62, 0.5, 0.3, 0.2]];
  collage.cells = [null, null];
  collage.selected = -1;
  renderStage();
  const stage = $("col-stage");
  const scale = Number(stage.dataset.scale);
  const rects = () => cellRects(collage.t);
  const drag = async (altKey) => {
    collage.t.cells[1] = [0.62, 0.5, 0.3, 0.2];
    renderStage();
    const r = stage.querySelector('.col-cell[data-index="1"]').getBoundingClientRect();
    const [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
    const ev = (type, dy) => new PointerEvent(type, { clientX: x, clientY: y + dy, button: 0, pointerId: 9, altKey: altKey && type === "pointermove", bubbles: true });
    // The top line to 3 screen pixels below the first frame's top.
    const dy = (0.1 - 0.5) * collage.t.height * scale + 3;
    stage.querySelector('.col-cell[data-index="1"]').dispatchEvent(ev("pointerdown", 0));
    stage.dispatchEvent(ev("pointermove", dy));
    return { up: () => stage.dispatchEvent(ev("pointerup", dy)), dy };
  };
  let d = await drag(false);
  t.expect(Math.abs(rects()[1].y - rects()[0].y) <= 1, `snapped to the other frame's top: ${rects()[1].y} / ${rects()[0].y}`);
  t.expect(stage.querySelector(".col-guide.h"), "a guide line shows");
  d.up();
  t.expect(!stage.querySelector(".col-guide"), "the guide goes with the drag");
  d = await drag(true);
  t.expect(rects()[1].y - rects()[0].y >= 2, `Alt: no snapping (${rects()[1].y} / ${rects()[0].y})`);
  t.expect(!stage.querySelector(".col-guide"), "no guide with Alt");
  d.up();
  collage.dirty = false;
  closeCollage();
});

await t.step("Bring to front in a free collage moves the photo with its frame, even when fewer photos than frames are placed", async () => {
  await collageFlow();
  await t.until("the collage maker", () => $("collage-dialog").open && collage.templates.length);
  toggleFree();
  collage.t.cells = [[0.05, 0.05, 0.2, 0.2], [0.3, 0.05, 0.2, 0.2], [0.55, 0.05, 0.2, 0.2], [0.05, 0.5, 0.2, 0.2]];
  const photo = { path: ui.info.path, placement: defaultPlacement() };
  collage.cells = [photo];
  collage.selected = 0;
  restack(0, true);
  t.expect(collage.selected === 3, `the frame is on top: ${collage.selected}`);
  t.expect(collage.cells.length === 4 && collage.cells[3]?.path === photo.path, `the photo went with its frame: ${JSON.stringify(collage.cells.map((c) => c?.path ?? null))}`);
  t.expect(collage.cells.slice(0, 3).every((c) => !c), "the other frames stay empty");
  collage.dirty = false;
  closeCollage();
});

// Z1-90: the tray's pictures belong to `collage.small`, which hands them out
// again; the row must not free them when it is drawn again.
await t.step("Removing a photo from the collage tray keeps the others' pictures", async () => {
  await collageFlow();
  await t.until("the collage maker", () => $("collage-dialog").open && collage.templates.length);
  const dir = dirOf(ui.info.path);
  setTray([{ path: ui.info.path, name: "test" }, { path: `${dir}/more/other.dng`, name: "other" }, { path: `${dir}/.eyes/eyes.dng`, name: "eyes" }]);
  const imgs = () => [...collage.trayRow.cells.values()].map((c) => c.querySelector("img"));
  await t.until("the tray's pictures", () => imgs().length === 3 && imgs().every((i) => i.src), 30000);
  const revoked = [];
  const real = URL.revokeObjectURL;
  URL.revokeObjectURL = (u) => (revoked.push(u), real(u));
  try {
    [...collage.trayRow.cells.values()].at(-1).querySelector(".tray-remove").click();
    await t.until("two left", () => imgs().length === 2);
    const srcs = imgs().map((i) => i.src);
    const loads = await Promise.all(srcs.map((s) => new Promise((r) => { const i = new Image(); i.onload = () => r(true); i.onerror = () => r(false); i.src = s; })));
    const dead = srcs.filter((s) => revoked.includes(s)).length;
    t.expect(dead === 0, `pictures still shown were freed: ${dead} of ${srcs.length} (loads: ${loads})`);
    t.expect(loads.every(Boolean), `a shown tray picture no longer loads: ${loads}`);
  } finally {
    URL.revokeObjectURL = real;
  }
  collage.dirty = false;
  closeCollage();
});

// Z1-62: Batch looks at every photo's shape before the first page; for a whole library that takes long.
await t.step("Batch's button is a Stop while it measures the photos, and no page is made after it", async () => {
  await collageFlow();
  await t.until("the collage maker", () => $("collage-dialog").open && collage.templates.length);
  setTray(Array.from({ length: 200 }, (_, i) => ({ path: `/nowhere/${i}.dng`, name: String(i) })));
  const core = tauri.core;
  let measured = 0;
  let pages = 0;
  const answers = {
    thumbnail: async () => { measured++; await t.sleep(20); throw new Error("no such photo"); },
    export_collage_batch: async () => { pages++; return null; },
  };
  tauri.core = { ...core, invoke: (c, args) => (Object.hasOwn(answers, c) ? answers[c](args) : core.invoke(c, args)) };
  const button = $("col-batch");
  const label = button.textContent;
  try {
    const run = exportBatch();
    await t.until("a few measured", () => measured >= 8);
    t.expect(!button.disabled && button.textContent === "Stop", `the button is a live Stop: ${button.textContent}`);
    button.click();
    await run;
    t.expect(measured < 100 && pages === 0, `it stopped: ${measured} measured, ${pages} pages`);
    t.expect(button.textContent === label && !button.disabled, `and the button is back: ${button.textContent}`);
    await exportBatch();
    t.expect(pages === 1, `the next run goes through: ${pages}`);
  } finally {
    tauri.core = core;
  }
  setTray([]);
  collage.dirty = false;
  closeCollage();
});
