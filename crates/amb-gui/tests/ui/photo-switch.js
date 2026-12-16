// SPDX-License-Identifier: GPL-3.0-or-later
// A change made for one photo never lands on another: a run for a photo that
// is not open is refused, and Auto started on A and followed at once by
// opening B leaves B's history alone.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/photo-switch.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");
const steps0 = t.historyLength();
// Auto started on A: it lands on A or is refused, never on B.
let auto = null;

await t.step("a run for a photo that is not open is refused and changes nothing", async () => {
  const ok = await run([{ cmd: "set_param", name: "Exposure2012", value: 1 }], null, { path: "/not/open.dng" });
  t.expect(ok === false, "run says it did not apply");
  t.expect(t.historyLength() === steps0, "no history step");
});

await t.step("Auto on A, then opening B at once, leaves B alone", async () => {
  auto = autoFlow(true, false);
  const opened = openPath(b);
  await opened;
  await t.until("B open", () => ui.info?.path === b, 60000);
  const steps = t.historyLength();
  await new Promise((r) => setTimeout(r, 1500));
  t.expect(t.historyLength() === steps && steps === 0, `B has ${t.historyLength()} steps`);
}, { expectError: true });

await t.step("info saved for A is refused while B is open", async () => {
  let refused = false;
  await invoke("set_photo_info", { path: a, info: { ...infoState.info, title: "not B" } }).catch(() => { refused = true; });
  t.expect(refused, "the save refused");
  t.expect((await invoke("photo_info")).info.title !== "not B", "B's title unchanged");
});

await t.step("A is put back for the next script", async () => {
  await openPath(a);
  await t.until("A open", () => ui.info?.path === a, 60000);
  await auto;
  // Auto's step, if it landed (it may have been refused, as B opened first),
  // is saved with A. Undoing it would leave a redo list in the
  // sidecar that the next script trips over, so reset what Auto set instead.
  const names = ["Exposure2012", "Contrast2012", "Highlights2012", "Shadows2012", "Whites2012", "Blacks2012", "Vibrance"];
  // Sent as a custom interface does, naming no photo: that still works.
  setState((await invoke("execute", { commands: names.map((name) => ({ cmd: "reset_param", name })), group: "reset A" })).state);
  await t.until("A as it was", () => names.every((n) => !t.setting(n)));
  await invoke("save_sidecar");
});
