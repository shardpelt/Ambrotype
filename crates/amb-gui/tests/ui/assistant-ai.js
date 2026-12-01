// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant holds an edit that adds a photo's first AI part; the page
// then asks the editor's own question (No leaves the photo alone, Yes makes
// the edit as one undo step). No model runs: assistantRunHeld is called
// with the command the model would have asked for.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/assistant-ai.js photo.dng

await t.until("the photo", () => ui.info?.path, 60000);
t.expect(!aiFree.on, "AI-free mode is off for this script");
asst.photo = ui.info.path;
const steps0 = t.historyLength();
const held = [{ cmd: "set_param", name: "EnhanceDenoiseLumaAmount", value: 40 }];
const real = window.askYes;
const asked = [];

await t.step("No leaves the photo alone", async () => {
  window.askYes = async (m) => { asked.push(m); return false; };
  try {
    t.expect((await assistantRunHeld(held)) === false, "not applied");
  } finally {
    window.askYes = real;
  }
  t.expect(asked.length === 1, `asked ${asked.length} times`);
  t.expect(t.historyLength() === steps0, "no history step");
  t.expect(!t.setting("EnhanceDenoiseLumaAmount"), "setting not set");
});

await t.step("Yes makes it as one undo step", async () => {
  asked.length = 0;
  window.askYes = async (m) => { asked.push(m); return true; };
  try {
    t.expect((await assistantRunHeld(held)) === true, "applied");
  } finally {
    window.askYes = real;
  }
  t.expect(asked.length === 1, `asked ${asked.length} times`);
  t.expect(Number(t.setting("EnhanceDenoiseLumaAmount")) === 40, `setting is ${t.setting("EnhanceDenoiseLumaAmount")}`);
  t.expect(t.historyLength() === steps0 + 1, "one history step");
});

await t.step("the photo is put back for the next script", async () => {
  t.expect(await run([{ cmd: "reset_param", name: "EnhanceDenoiseLumaAmount" }]), "reset");
  await t.until("clean", () => !t.setting("EnhanceDenoiseLumaAmount"));
  await invoke("save_sidecar");
});
