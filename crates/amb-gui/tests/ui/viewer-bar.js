// SPDX-License-Identifier: GPL-3.0-or-later
// While the next picture loads, the viewer's bar and info panel are about the
// picture on screen, the one their buttons change (Z1-276).
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/viewer-bar.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");

await t.step("the bar and the panel name the picture on screen, not the one loading", async () => {
  await startSlideshow([{ path: a, name: "test.dng" }, { path: b, name: "other.dng" }],
    { seconds: 4, shuffle: false, fullscreen: false, effect: "none", viewer: true }, { remember: false });
  const real = window.slideImage;
  const where = () => slides.el.querySelector(".ss-where").textContent;
  const file = () => slides.el.querySelector(".ss-info dd")?.textContent;
  try {
    window.slideImage = () => new Promise(() => {}); // the next one never comes
    stepSlide(1);
    showWhere();
    t.expect(where().startsWith("1 / 2 · test.dng"), `bar: ${where()}`);
    slides.el.querySelector(".ss-info").hidden = true;
    toggleViewerInfo(true);
    await t.until("the panel", file);
    t.expect(file() === "test.dng", `panel: ${file()}`);
  } finally {
    window.slideImage = real;
    toggleViewerInfo(false);
    await endSlideshow();
  }
});
