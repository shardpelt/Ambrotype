// SPDX-License-Identifier: GPL-3.0-or-later
// A library folder is indexed again when the window gets focus, at most once
// a REINDEX_MIN_SECONDS, so search and smart collections catch up with
// changes made by other programs.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/reindex.js photo.dng

const first = await t.until("the photo", () => ui.info?.path, 60000);
const dir = dirOf(first);

let finished = 0;
await tauri.event.listen("index-finished", () => finished++);
const focus = () => window.dispatchEvent(new Event("focus"));

await t.step("a library folder is added and indexed", async () => {
  await invoke("add_library_folder", { path: dir });
  await t.until("the first index", () => finished >= 1, 60000);
});

await t.step("focus indexes the library folders again", async () => {
  const before = finished;
  focus();
  await t.until("an index after focus", () => finished > before, 60000);
});

await t.step("a second focus within the minimum waits", async () => {
  const before = finished;
  focus();
  await new Promise((r) => setTimeout(r, 1500));
  t.expect(finished === before, "no new index");
});

await t.step("the folder is left as it was", async () => {
  await invoke("remove_library_folder", { path: dir, forget: false });
});
