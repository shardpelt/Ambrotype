// SPDX-License-Identifier: GPL-3.0-or-later
// Window → Second window: the key action opens the viewer window, the menu
// tick follows, and closing it (from our side) takes it away again.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/second-window.js photo.dng

await t.until("the photo", () => ui.info?.path, 60000);

await t.step("the second window opens from its key action", async () => {
  t.expect(!(await invoke("window_open", { label: "viewer" })), "closed at the start");
  KEY_ACTIONS.find((a) => a.id === "second-window").run();
  await t.until("the window", () => invoke("window_open", { label: "viewer" }), 15000);
  t.expect(second.open, "the tick is on");
  t.expect(menuItemTick("second-window"), "the menu ticks it");
});

await t.step("it closes again", async () => {
  KEY_ACTIONS.find((a) => a.id === "second-window").run();
  await t.until("the window gone", async () => !(await invoke("window_open", { label: "viewer" })), 15000);
  t.expect(!second.open, "the tick is off");
});
