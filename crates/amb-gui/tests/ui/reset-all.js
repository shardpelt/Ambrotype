// SPDX-License-Identifier: GPL-3.0-or-later
// An edit read without its history (an older version, Lightroom) shows in
// History as an edit, and Reset all takes any edit back to the defaults in
// one step that Undo brings back.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/reset-all.js photo.dng

await t.until("the photo", () => ui.state, 60000);

await t.step("an edit without its history is not \"No edits yet\"", async () => {
  await run([{ cmd: "set_param", name: "Exposure2012", value: 0.7 }]);
  const real = ui.state;
  setState({ ...real, history: [], redo_history: [], history_changes: [], history_trimmed: true, can_undo: false });
  const rows = [...document.querySelectorAll("#history-list li")];
  t.expect(rows.length === 1 && rows[0].textContent === window.t("Earlier edits"), `History starts at the edit it had: ${rows.map((r) => r.textContent)}`);
  t.expect(!document.querySelector("#history-list li.hint"), "no \"No edits yet\" under it");
  setState(real);
});

await t.step("Reset all: one step back to the defaults, undoable", async () => {
  const action = KEY_ACTIONS.find((a) => a.id === "reset-all");
  t.expect(action?.keys.includes("Ctrl+Shift+R"), "a key action with Ctrl+Shift+R");
  const steps = ui.state.history.length;
  await action.run();
  await t.until("the edit reset", () => Object.keys(ui.settings).length === 0);
  t.expect(ui.state.history.length === steps + 1, "one step in History");
  t.expect(document.querySelector("#history-list li.current").textContent.startsWith(window.t("Reset all")), "named Reset all");
  await run([{ cmd: "undo" }]);
  t.expect(ui.settings.Exposure2012 === 0.7, "Undo brings the edit back");
});
