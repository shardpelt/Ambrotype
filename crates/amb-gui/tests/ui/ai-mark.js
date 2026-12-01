// SPDX-License-Identifier: GPL-3.0-or-later
// AI tools carry the "AI" tag, and the first AI part in a clean photo asks
// once (No leaves the edit alone, Yes applies it). No model runs: the check is
// on the setting EnhanceDenoiseLumaAmount, which only needs its AI flag.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/ai-mark.js photo.dng

await t.until("the photo", () => ui.info?.path, 60000);
t.expect(!aiFree.on, "AI-free mode is off for this script");
const steps0 = t.historyLength();
const ai = [{ cmd: "set_param", name: "EnhanceDenoiseLumaAmount", value: 40 }];

await t.step("a marked control shows the AI tag and the shared tint", async () => {
  const btn = $("btn-select");
  t.expect(getComputedStyle(btn, "::after").content.includes("AI"), "the AI tag");
  t.expect(getComputedStyle(document.documentElement).getPropertyValue("--ai").trim() !== "", "--ai is defined");
});

const real = window.askYes;
const asked = [];
await t.step("No to the question leaves the photo alone", async () => {
  window.askYes = async (m) => { asked.push(m); return false; };
  try {
    t.expect((await run(ai)) === false, "run says not applied");
  } finally {
    window.askYes = real;
  }
  t.expect(asked.length === 1 && asked[0].includes("labelled AI"), asked.join());
  t.expect(t.historyLength() === steps0, "no history step");
  t.expect(!t.setting("EnhanceDenoiseLumaAmount"), "setting not set");
});

await t.step("Yes applies it, and a second AI step does not ask again", async () => {
  asked.length = 0;
  window.askYes = async (m) => { asked.push(m); return true; };
  try {
    t.expect(await run(ai), "applied");
    t.expect(await run([{ cmd: "set_param", name: "EnhanceDenoiseLumaAmount", value: 60 }]), "second applied");
  } finally {
    window.askYes = real;
  }
  t.expect(asked.length === 1, `asked ${asked.length} times`);
  t.expect(t.historyLength() > steps0, "history step added");
});

await t.step("the photo is put back for the next script", async () => {
  t.expect(await run([{ cmd: "reset_param", name: "EnhanceDenoiseLumaAmount" }]), "reset");
  await t.until("clean", () => !t.setting("EnhanceDenoiseLumaAmount"));
  await invoke("save_sidecar");
});
