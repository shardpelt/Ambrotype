// SPDX-License-Identifier: GPL-3.0-or-later
// "Why these changes": Auto shows a card with a line for each setting that
// moved, Esc closes it, the key action brings it back and an edit closes it.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/explain.js photo.dng

await t.step("the photo opens", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
  store.remove("amb.explain");
});

await t.step("Auto shows the card with at least one line", async () => {
  await t.setSlider("Exposure2012", -2);
  await autoFlow(true, false);
  await t.until("the card", () => $("explain-card"));
  t.expect(document.querySelectorAll("#explain-card .explain-line").length >= 1, "a line");
  t.expect(!$("explain-card").textContent.includes("{"), "no placeholder left");
});

await t.step("Esc closes it and the key action brings it back", async () => {
  t.key("Escape");
  await t.until("closed", () => !$("explain-card"));
  t.expect(KEY_ACTIONS.some((a) => a.id === "explain-last"), "the key action");
  explainLast();
  await t.until("the card again", () => $("explain-card"));
});

await t.step("the next edit closes it", async () => {
  await t.setSlider("Contrast2012", 10);
  await t.until("closed", () => !$("explain-card"));
});

await t.step("the setting turns it off", async () => {
  explainSet(false);
  await t.setSlider("Exposure2012", -2);
  await autoFlow(true, false);
  t.expect(!$("explain-card"), "no card while off");
  explainSet(true);
});
