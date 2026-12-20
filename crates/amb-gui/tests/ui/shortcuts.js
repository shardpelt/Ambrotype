// SPDX-License-Identifier: GPL-3.0-or-later
// Shortcut sets: loading a shared file applies the actions that exist and counts the rest.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/shortcuts.js photo.dng

let keysBefore = null;
await t.step("a shortcuts file with one known and one unknown action: the known one is kept, the unknown one counted", async () => {
  await t.until("the photo", () => ui.info, 60000);
  t.expect(KEY_ACTIONS.some((a) => a.id === "shortcuts-save") && KEY_ACTIONS.some((a) => a.id === "shortcuts-load"), "both are key actions");
  keysBefore = { ...ui.keybindings };
  await keysApplySet({ "auto-edit": ["Ctrl+Alt+Q"], "no-such-action": ["Ctrl+Alt+W"] });
  t.expect(ui.keybindings["auto-edit"]?.join() === "Ctrl+Alt+Q", "the known action has the loaded key");
  t.expect(!("no-such-action" in ui.keybindings), "the unknown one is not kept");
  t.expect($("toast").textContent.includes("Loaded 1 shortcut") && $("toast").textContent.includes("Skipped 1 unknown action"), `the note: ${$("toast").textContent}`);
  t.expect((await invoke("keybindings"))["auto-edit"]?.join() === "Ctrl+Alt+Q", "saved with the settings");
}, {
  // Back to what it was.
  cleanup: async () => {
    if (!keysBefore) return;
    ui.keybindings = keysBefore;
    await saveKeybindings();
    t.expect(!("auto-edit" in (await invoke("keybindings"))), "back to the default");
  },
});

await t.step("opening Settings twice still runs Save shortcuts once per click", async () => {
  const real = keysSave;
  let saved = 0;
  keysSave = async () => { saved++; };
  try {
    for (let i = 0; i < 2; i++) {
      const done = settingsFlow();
      await t.until("the settings dialog", () => $("settings-dialog").open);
      if (i === 1) $("keys-save").click();
      $("settings-dialog").close();
      await done;
    }
  } finally { keysSave = real; }
  t.expect(saved === 1, `Save shortcuts ran ${saved} times for one click (two opens)`);
});

await t.step("a click outside Settings closes it; a drag that ends outside doesn't", async () => {
  const done = settingsFlow();
  const dlg = $("settings-dialog");
  await t.until("the settings dialog", () => dlg.open);
  const r = dlg.getBoundingClientRect();
  const at = (type, x, y) => dlg.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true }));
  const inside = [r.left + 20, r.top + 20];
  const out = [Math.max(1, r.left - 5), Math.max(1, r.top - 5)];
  at("pointerdown", ...inside);
  dlg.dispatchEvent(new MouseEvent("click", { clientX: out[0], clientY: out[1], bubbles: true }));
  t.expect(dlg.open, "a drag from inside that ends outside leaves it open");
  at("pointerdown", ...out);
  dlg.dispatchEvent(new MouseEvent("click", { clientX: out[0], clientY: out[1], bubbles: true }));
  t.expect(!dlg.open, "a click outside closes it");
  if (dlg.open) dlg.close();
  await done;
});

await t.step("File has New Preset from This Photo, next to Save and Export", async () => {
  const file = MENU_BAR.find(([name]) => name === "File")[1];
  t.expect(file.indexOf("save-preset") === file.indexOf("save") + 1 && file.includes("export"), `File: ${file.join(", ")}`);
  t.expect(MENU_BAR.flatMap(([, items]) => items.flat(2)).filter((id) => id === "save-preset").length === 1, "in one menu only");
});
