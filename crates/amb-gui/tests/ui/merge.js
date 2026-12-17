// SPDX-License-Identifier: GPL-3.0-or-later
// Photo Merge > Focus stack: the key action asks for two photos; the dialog
// shows its controls and Cancel closes it without merging.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/merge.js photo.dng

const first = await t.until("the photo", () => ui.info?.path, 60000);

await t.step("the library shows the photo", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(first));
  select(first, "only");
});

await t.step("Focus stack with one photo asks for two and stays closed", async () => {
  $("toast").hidden = true;
  $("toast").textContent = "";
  KEY_ACTIONS.find((a) => a.id === "merge-focus").run();
  await t.sleep(200);
  t.expect(!$("focus-dialog").open, "focus-dialog stays closed");
  t.expect(!$("toast").hidden && /two or more/i.test($("toast").textContent), "it says to select two or more");
}, { expectError: /two or more/i });

await t.step("the dialog names the photos, has Align on and a Merge button", async () => {
  const asked = mergeFocusAsk([{ name: "a.dng" }, { name: "b.dng" }]);
  await t.until("focus-dialog", () => $("focus-dialog").open, 10000);
  t.expect(/a\.dng, b\.dng/.test($("focus-what").textContent), "names both photos");
  t.expect($("focus-align").type === "checkbox" && $("focus-align").checked, "Align is on");
  t.expect(t.visible($("focus-go")), "Merge is there");
  $("focus-dialog").close("cancel");
  t.expect((await asked) === "cancel", "Cancel answers cancel");
  t.expect(!$("focus-dialog").open, "focus-dialog closed");
});
