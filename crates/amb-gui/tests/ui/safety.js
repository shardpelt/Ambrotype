// SPDX-License-Identifier: GPL-3.0-or-later
// Check library: Verify files on the test folder, then Space.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/safety.js photo.dng

const first = await t.until("the photo", () => ui.info?.path, 60000);

await t.step("the library shows the photo", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(first));
});

await t.step("Verify files reads the folder and finds nothing wrong", async () => {
  t.click("#lib-organise-menu summary");
  t.click("#lib-safety");
  await t.until("the dialog", () => $("safety-dialog").open);
  $("safety-scope").value = dirOf(first);
  t.click("#safety-run");
  await t.until("the answer", () => $("safety-result").querySelector(".safety-good"), 60000);
  t.expect(!$("safety-result").querySelector(".safety-path"), "no damaged or missing photo listed");
  t.expect($("safety-error").textContent === "", "no error");
});

await t.step("Space lists the photo's folder", async () => {
  t.click("#safety-tabs [data-tab=space]");
  await t.until("the tables", () => $("safety-result").querySelector(".safety-space"));
  t.expect($("safety-result").querySelectorAll(".safety-space").length === 3, "three tables");
  $("safety-dialog").close();
});
