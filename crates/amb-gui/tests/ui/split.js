// SPDX-License-Identifier: GPL-3.0-or-later
// Split into frames: the dialog finds the frames of a scan (Half-frame pair
// always has two), draws a box on each, and Split crops the open photo to
// frame 1 as one undo step and makes a virtual copy for frame 2.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/split.js photo.dng

await t.step("the photo opens and a preview shows", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
});

await t.step("Split into frames is a key action and a Film Negative button", async () => {
  t.expect(KEY_ACTIONS.some((a) => a.id === "split-frames"), "the key action");
  t.expect(SECTION_ACTIONS.some((a) => a.section === "Conversion" && /Split into frames/.test(a.label)), "the panel button");
});

await t.step("Half-frame pair: two boxes, and Split crops the photo and makes a copy", async () => {
  const steps = t.historyLength();
  splitOpen();
  await t.until("the dialog", () => $("split-dialog").open);
  $("split-layout").value = "half";
  $("split-layout").dispatchEvent(new Event("change"));
  await t.until("two boxes", () => document.querySelectorAll("#split-stage .split-box").length === 2, 60000);
  t.expect(!$("split-go").disabled, "Split is on");
  t.expect($("split-count").disabled, "the count is for strips");
  $("split-go").click();
  await t.until("the dialog closed", () => !$("split-dialog").open, 60000);
  await t.until("the crop", () => asBool(currentValue("HasCrop")) && Number(currentValue("CropRight")) < 0.6, 60000);
  t.expect(t.historyLength() === steps + 1, "one undo step");
  const photos = await invoke("folder_photos", { path: ui.info.path });
  const copy = photos.find((p) => p.copy);
  t.expect(copy, "a virtual copy of frame 2");
  // Leave the folder as it was.
  await invoke("delete_virtual_copy", { path: copy.path });
  t.key("Ctrl+Z");
});
