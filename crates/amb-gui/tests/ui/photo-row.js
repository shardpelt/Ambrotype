// SPDX-License-Identifier: GPL-3.0-or-later
// The shared sideways row of photos (core/photo-row.js): the filmstrip and the Map's tray scroll
// with the wheel and with a drag, click as before, and the tray still drags a photo out.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/photo-row.js photo.dng

await t.step("the photo opens and the filmstrip shows it", async () => {
  await t.until("the photo", () => ui.info?.path, 60000);
  await t.until("a filmstrip cell", () => strip.cells.size > 0 && t.visible("#filmstrip"));
});

// A row that is too short for its photos, from the test (the fixture has few).
const narrow = (list, px) => {
  list.style.width = `${px}px`;
  list.style.flex = "none";
  list.scrollLeft = 0;
  t.expect(list.scrollWidth > list.clientWidth, `the row overflows: ${list.scrollWidth} > ${list.clientWidth}`);
};
const wheel = (list, init) => {
  const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, ...init });
  list.dispatchEvent(e);
  return e;
};
const drag = async (list, cell, dx) => {
  const at = cell.getBoundingClientRect();
  const ev = (type, x) => cell.dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: x, clientY: at.top + 10, pointerId: 7, button: 0, pointerType: "mouse" }));
  ev("pointerdown", at.left + 40);
  ev("pointermove", at.left + 40 + dx / 2);
  ev("pointermove", at.left + 40 + dx);
  ev("pointerup", at.left + 40 + dx);
  cell.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await t.sleep(50);
};

let was = null; // what the filmstrip step changes, put back in its cleanup
await t.step("filmstrip: the wheel and a drag scroll sideways, a click opens", async () => {
  const list = $("filmstrip-list");
  was = [strip.photos, openPath];
  const second = { path: `${ui.info.path}#2`, name: "second" };
  strip.photos = [...strip.photos, second];
  renderStrip();
  narrow(list, 60);
  const e = wheel(list, { deltaY: 60 });
  t.expect(e.defaultPrevented, "the wheel is taken while the row can scroll");
  await t.until("scrolled sideways by the wheel", () => list.scrollLeft > 0);
  list.classList.add("dragging"); // no smooth scrolling in the test's reads
  list.scrollLeft = list.scrollWidth;
  await t.sleep(50);
  t.expect(!wheel(list, { deltaY: 60 }).defaultPrevented, "at the end the wheel is left to the page");
  list.scrollLeft = 0;
  await t.sleep(50);
  list.classList.remove("dragging");
  let opened = null;
  openPath = async (path) => { opened = path; return true; };
  const first = strip.cells.get(second.path);
  const x0 = list.scrollLeft;
  await drag(list, first, -40);
  t.expect(list.scrollLeft > x0 && opened === null, `a sideways drag moves along and opens nothing: ${list.scrollLeft}`);
  strip.cells.get(second.path).dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await t.sleep(20);
  t.expect(opened === second.path, `a plain click opens: ${opened}`);
}, {
  cleanup: async () => {
    if (!was) return;
    openPath = was[1];
    $("filmstrip-list").removeAttribute("style");
    strip.photos = was[0];
    renderStrip();
  },
});

await t.step("Map tray: the wheel and a drag scroll, a click selects, a drag up still drags out", async () => {
  await openFolder(dirOf(ui.info.path));
  await t.until("the grid", () => libraryOn() && lib.photos.length > 0);
  t.click('#lib-views [data-view="map"]');
  await t.until("the tray", () => document.querySelector(".map-tray .map-thumb"));
  const tray = document.querySelector(".map-tray");
  const thumb = tray.querySelector(".map-thumb");
  narrow(tray, 90);
  t.expect(thumb.draggable, "photos can be dragged out");
  const e = wheel(tray, { deltaY: 40 });
  t.expect(e.defaultPrevented, "the wheel is taken");
  await t.until("scrolled by the wheel", () => tray.scrollLeft > 0);
  tray.scrollLeft = 0;
  const before = [...lib.selected].join("|");
  await drag(tray, thumb, -40);
  t.expect(tray.scrollLeft > 0, `a sideways drag scrolls the tray: ${tray.scrollLeft}`);
  t.expect([...lib.selected].join("|") === before, "and selects nothing");
  thumb.click();
  t.expect(lib.selected.has(thumb.dataset.path) && thumb.classList.contains("selected"), "a plain click selects");
  // dragstart after a press: up is left to the browser, sideways scrolls instead.
  const at = thumb.getBoundingClientRect();
  const dragStart = (dx, dy) => {
    thumb.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: at.left + 20, clientY: at.top + 20, pointerId: 8, button: 0, pointerType: "mouse" }));
    const ev = new Event("dragstart", { bubbles: true, cancelable: true });
    const got = [];
    Object.assign(ev, { clientX: at.left + 20 + dx, clientY: at.top + 20 + dy, dataTransfer: { setData: (k, v) => got.push([k, v]) } });
    thumb.dispatchEvent(ev);
    thumb.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, pointerId: 8 }));
    return { prevented: ev.defaultPrevented, got };
  };
  const up = dragStart(3, -30);
  t.expect(!up.prevented && up.got[0]?.[0] === "text/x-amb-photo" && up.got[0][1] === thumb.dataset.path, "mostly vertical: the native drag starts and carries the photo");
  const side = dragStart(30, 3);
  t.expect(side.prevented && !side.got.length, "mostly sideways: the native drag is cancelled");
  tray.removeAttribute("style");
});

await t.step("filmstrip: Ctrl and Shift select, the open photo joins, a range keeps its start", async () => {
  const was = strip.photos;
  const [two, three] = [`${ui.info.path}#2`, `${ui.info.path}#3`];
  strip.photos = [...was, { path: two, name: "second" }, { path: three, name: "third" }];
  renderStrip();
  const click = (path, mods) => strip.cells.get(path).dispatchEvent(new MouseEvent("click", { bubbles: true, ...mods }));
  click(two, { ctrlKey: true });
  t.expect(strip.selected.has(ui.info.path) && strip.selected.has(two) && strip.selected.size === 2, "the open photo joins the Ctrl-click");
  click(three, { shiftKey: true });
  t.expect(strip.selected.size === 3, `the range is picked: ${strip.selected.size}`);
  t.expect(strip.anchor === two, `the range keeps its start: ${strip.anchor}`);
  stripClearSelection();
  strip.photos = was;
  renderStrip();
});

await t.step("Export in Develop takes the photos picked in the filmstrip", async () => {
  await toggleLibrary(false);
  const was = strip.photos;
  const two = `${ui.info.path}#2`;
  strip.photos = [...was, { path: two, name: "second" }];
  renderStrip();
  // What the dialog says it exports, and the master it starts with.
  const opened = async (open) => {
    open();
    await t.until("the export dialog", () => $("export-dialog").open);
    const got = [$("export-dialog").querySelector("h2").textContent, t.visible("#export-form .batch-name"), $("export-form").master.value].join("|");
    $("export-form").master.value = "";
    $("export-dialog").close("cancel");
    await t.until("closed", () => !$("export-dialog").open);
    return got;
  };
  const button = () => t.click("#btn-export");
  const one = await opened(button);
  t.expect(one === "Export|false|", `nothing picked, the open photo: ${one}`);
  strip.cells.get(two).dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
  const both = await opened(button);
  t.expect(both === "Export 2 photos|true|", `two picked: ${both}`);
  const master = await opened(() => KEY_ACTIONS.find((a) => a.id === "export-master").run());
  t.expect(master === "Export 2 photos|true|log", `their masters: ${master}`);
  stripClearSelection();
  strip.photos = was;
  renderStrip();
});

await t.step("Collage tray: a sideways drag scrolls, a drag up takes a photo out, a click fills a cell", async () => {
  await collageFlow();
  await t.until("the collage maker", () => $("collage-dialog").open && collage.templates.length);
  const list = $("col-tray");
  // The fourth is the real photo, so the cell it fills can draw it.
  const paths = [1, 2, 3, 4, 5, 6].map((i) => (i === 4 ? ui.info.path : `${ui.info.path}#${i}`));
  collage.tray = paths.map((path, i) => ({ path, name: `p${i + 1}` }));
  collage.groups = null;
  collage.cells = [];
  renderTray();
  narrow(list, 200);
  const cellOf = (i) => collage.trayRow.cells.get(paths[i - 1]);
  await drag(list, cellOf(2), -40);
  t.expect(list.scrollLeft > 0, `a sideways drag scrolls the tray: ${list.scrollLeft}`);
  t.expect(!collage.cells.some((c) => c?.path), "and fills nothing");
  // A press that moves up: the collage's own drag, with its ghost.
  const cell = cellOf(3);
  const at = cell.getBoundingClientRect();
  const ev = (type, dy) => cell.dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: at.left + 20, clientY: at.top + 20 + dy, pointerId: 9, button: 0, buttons: type === "pointerup" ? 0 : 1, pointerType: "mouse" }));
  const x0 = list.scrollLeft;
  ev("pointerdown", 0);
  ev("pointermove", -30);
  ev("pointermove", -50);
  t.expect(document.querySelector(".col-ghost") && list.scrollLeft === x0, "a drag up shows the ghost and doesn't scroll");
  ev("pointerup", -50);
  t.expect(!document.querySelector(".col-ghost"), "letting go ends it");
  cell.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  t.expect(!collage.cells.some((c) => c?.path), "the click that ends a drag fills nothing");
  const four = cellOf(4);
  four.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: 1, clientY: 1, pointerId: 10, button: 0, buttons: 1, pointerType: "mouse" }));
  four.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: 1, clientY: 1, pointerId: 10, button: 0, pointerType: "mouse" }));
  four.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  t.expect(collage.cells.some((c) => c?.path === ui.info.path), "a click fills a cell");
  // Its photo zooms as every view does (wirePinchZoom): a wheel notch in,
  // a pinch (Ctrl + wheel) out again.
  const i = collage.cells.findIndex((c) => c?.path === ui.info.path);
  // The cell is looked up each time: the stage draws its cells again once
  // the photo's larger copy arrives.
  const filled = () => $("col-stage").querySelector(`.col-cell[data-index="${i}"]`);
  await t.until("the filled cell drawn", filled, 30000);
  const spin = (deltaY, ctrlKey) => {
    const r = filled().getBoundingClientRect();
    filled().dispatchEvent(new WheelEvent("wheel", { deltaY, ctrlKey, bubbles: true, cancelable: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
  };
  spin(-100, false);
  await t.until("a wheel notch zooms the photo in", () => collage.cells[i].placement.zoom > 1.2, 30000);
  const zoomed = collage.cells[i].placement.zoom;
  spin(40, true);
  await t.until("a pinch zooms it out", () => collage.cells[i].placement.zoom < zoomed, 30000);
  list.removeAttribute("style");
  setTray([]);
  closeCollage();
});

await t.step("Collage of every photo shown: the library's photos fill the tray, for Batch's pages", async () => {
  const was = lib.shown;
  lib.shown = [1, 2, 3, 4, 5].map((i) => ({ path: `${ui.info.path}#${i}`, name: `s${i}` }));
  await libraryCollage(true);
  await t.until("the collage maker", () => $("collage-dialog").open);
  t.expect(collage.tray.length === 5, `every photo shown is in the tray: ${collage.tray.length}`);
  t.expect(!$("col-batch").disabled, "Export pages… is ready");
  t.expect(t.visible("#col-batch-shown"), "the Batch section offers it too");
  lib.shown = was;
  setTray([]);
  closeCollage();
});

await t.step("a long row builds a window around the open photo, with +N more cells that move it", async () => {
  const host = el("div");
  document.body.append(host);
  const photos = Array.from({ length: 30 }, (_, i) => ({ path: `/x/${i}.dng`, name: `p${i}` }));
  let current = "/x/15.dng";
  const row = photoRow(host, { max: 10, isCurrent: (p) => p.path === current });
  try {
    row.set(photos);
    t.expect(row.cells.size === 10 && row.cells.has("/x/15.dng"), `ten cells, the open photo inside: ${row.cells.size}`);
    const more = [...host.querySelectorAll(".photo-row-more")].map((b) => b.textContent);
    t.expect(more.length === 2 && more[0].includes("10") && more[1].includes("10"), `a "+N more" at each end: ${more}`);
    host.querySelector(".photo-row-more:last-child").click();
    t.expect(row.cells.has("/x/24.dng") && !row.cells.has("/x/10.dng") && row.cells.size === 10, "the end cell moves the window on");
    current = "/x/0.dng";
    row.set(photos);
    t.expect(row.cells.has("/x/0.dng") && !host.querySelector(".photo-row-more:first-child"), "the first photo: no cut at the start");
    row.reveal("/x/25.dng");
    t.expect(row.cells.has("/x/25.dng"), "reveal moves the window to a photo outside it");
  } finally {
    row.destroy();
    host.remove();
  }
});
