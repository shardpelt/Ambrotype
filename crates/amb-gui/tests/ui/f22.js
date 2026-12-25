// SPDX-License-Identifier: GPL-3.0-or-later
// The UI at real load (audit card F22): Select object and Guided Upright
// close on the next photo; the viewer's rating lands on the photo on screen;
// a photo is found by path in one step; the Map fits a million photos; a key
// brings back the built-in look.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/f22.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");

await t.step("Select object and Guided Upright close when the next photo opens", async () => {
  await enterSelect();
  t.expect(sl.on && !$("select-panel").hidden, "Select object is on");
  await openPath(b);
  t.expect(!sl.on && $("select-panel").hidden, "Select object closed on the next photo");
  await enterGuided();
  t.expect(gu.on && !$("guided-panel").hidden, "Guided Upright is on");
  await openPath(a);
  t.expect(!gu.on && $("guided-panel").hidden, "Guided Upright closed on the next photo");
});

await t.step("in the viewer a rating lands on the photo on screen", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(a));
  const pa = libPhoto(a);
  const pb = { path: b, name: "other.dng" };
  await startSlideshow([pa, pb], { seconds: 4, shuffle: false, fullscreen: false, effect: "none", viewer: true }, { remember: false });
  t.expect(slides.shown?.path === a, "the first photo is on screen");
  // Two quick steps: only the last one is drawn.
  showSlide(0);
  await showSlide(1);
  t.expect(slides.shown?.path === b, "the second photo is on screen after two quick calls");
  // A step to the other photo is on its way; a rating still goes to the one shown.
  const step = showSlide(0);
  await viewerChange({ rating: 4 });
  await step;
  t.expect(!pa.rating && pb.rating === 4, `the rating went to the photo that was on screen, not the one being loaded (a: ${pa.rating}, b: ${pb.rating})`);
  t.expect(slides.shown?.path === a, "and the step then landed");
  await endSlideshow();
  t.expect(slides.list.length === 0, "the list is cleared when the viewer ends");
  await setInfo([b], { rating: 0 });
});

await t.step("a photo is found by path in one step; a rating over everything shows on every cell", async () => {
  const real = lib.photos;
  const many = Array.from({ length: 30000 }, (_, i) => ({ path: `/x/${i}.dng`, name: `${i}.dng` }));
  lib.photos = many;
  const start = performance.now();
  for (let i = 0; i < many.length; i++) if (libPhoto(many[i].path) !== many[i]) t.expect(false, `wrong photo for ${i}`);
  const ms = performance.now() - start;
  lib.photos = real;
  t.expect(ms < 500, `30000 lookups took ${Math.round(ms)} ms`);
  await t.until("the grid", () => libPhoto(a) === real.find((p) => p.path === a));
  lib.selected = new Set(lib.shown.map((p) => p.path));
  await libraryChange({ rating: 2 });
  t.expect(lib.shown.every((p) => p.rating === 2), "every photo has the new rating");
  t.expect(lib.shown.every((p) => lib.cells.get(p.path)?.querySelector(".lib-stars").textContent === "★★"), "every cell shows it");
  await libraryChange({ rating: 0 });
  select(a, "only");
});

await t.step("the Map fits a million photos without spreading them", async () => {
  // A million: WebKit still takes a spread of 500,000 values, V8 far fewer.
  const placed = Array.from({ length: 1000000 }, (_, i) => ({ path: `/x/${i}.dng`, gps: [(i % 170) - 85, (i % 350) - 175] }));
  browse.map.fitted = false;
  fitMap(placed, { clientWidth: 800, clientHeight: 600 });
  t.expect(browse.map.fitted && browse.map.z >= 1 && Number.isFinite(browse.map.x), `fitted at zoom ${browse.map.z}`);
  browse.map.fitted = false;
});

await t.step("the reset-look key action brings back the built-in look", async () => {
  const action = KEY_ACTIONS.find((x) => x.id === "reset-look");
  t.expect(action && keysFor(action).includes("Ctrl+Alt+L"), "the key action is there, on Ctrl+Alt+L");
  const before = await invoke("looks");
  await invoke("set_active_look", { layout: "builtin:film-lab", theme: "builtin:van-gogh" });
  t.expect((await invoke("looks")).active_theme === "builtin:van-gogh", "another look is active");
  // The action reloads the page afterwards, which would end this script.
  t.expect(await resetLook(), "reset saved");
  const now = await invoke("looks");
  t.expect(now.active_layout === "builtin:classic" && now.active_theme === "builtin:dark", `the built-in look is active (${now.active_layout}, ${now.active_theme})`);
  t.expect(before.layouts.some((x) => x.id === now.active_layout), "and it is a layout that exists");
});
