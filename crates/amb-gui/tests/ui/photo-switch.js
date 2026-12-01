// SPDX-License-Identifier: GPL-3.0-or-later
// A change worked out for one photo stays with it when another photo opens
// meanwhile: edits, Auto's settings and info saves name their photo, and
// Rust refuses them once another is open (Session::check_photo).
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/photo-switch.js photo.dng
// (with a folder "more" holding a photo next to it: amb testimage ramp more/other.dng)

await t.step("the photo opens", async () => {
  await t.until("the photo", () => ui.info, 60000);
});

const first = ui.info.path;
const sep = first.includes("\\") ? "\\" : "/";
const other = `${dirOf(first)}${sep}more${sep}other.dng`;
const before = t.setting("Exposure2012") ?? 0;

await t.step("an edit still waiting lands on its photo, not the one opened next", async () => {
  let release;
  const later = new Promise((r) => { release = r; });
  const edit = run(later.then(() => [{ cmd: "set_param", name: "Exposure2012", value: 0.7 }]), "late edit");
  // Rust's answer for the first photo comes after the switch was asked for.
  setTimeout(release, 2000);
  t.expect(await openPath(other), "the other photo opens");
  t.expect(await edit, "the edit is applied");
  t.expect(ui.info.path === other, "the other photo open");
  t.expect(t.historyLength() === 0 && t.setting("Exposure2012") !== 0.7, `no step on the other photo (history ${t.historyLength()}, Exposure ${t.setting("Exposure2012")})`);
});

await t.step("commands made for another photo are refused", async () => {
  const applied = await run([{ cmd: "set_param", name: "Exposure2012", value: 0.4 }], "for the first photo", { path: first });
  t.expect(applied === false, "run says it wasn't applied");
  t.expect(t.historyLength() === 0 && t.setting("Exposure2012") !== 0.4, "the open photo unchanged");
});

await t.step("info loaded for one photo isn't saved over another's", async () => {
  const theirs = await t.invoke("photo_info");
  t.expect(theirs.path === other, "photo_info names the open photo");
  let refused = false;
  await t.invoke("set_photo_info", { path: first, info: { ...theirs.info, title: "not this photo" } }).catch(() => { refused = true; });
  t.expect(refused, "a save for the first photo is refused");
  t.expect((await t.invoke("photo_info")).info.title !== "not this photo", "the open photo's title unchanged");
});

await t.step("back on the first photo, the waiting edit is there", async () => {
  t.expect(await openPath(first), "the first photo opens");
  t.expect(t.setting("Exposure2012") === 0.7, `Exposure 0.7 on the first photo (${t.setting("Exposure2012")})`);
  await run([{ cmd: "set_param", name: "Exposure2012", value: before }], "clean up");
  await invoke("save_sidecar");
});
