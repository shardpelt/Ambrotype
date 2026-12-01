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

await t.step("a light theme gets the darker --ai, unless it sets its own", async () => {
  const ai = () => getComputedStyle(document.documentElement).getPropertyValue("--ai").trim();
  const was = findLook("theme", ui.looks?.active_theme)?.data ?? null;
  try {
    applyTheme({ scheme: "light", tokens: {} });
    t.expect(ai() === "#7c3aed", `light default, got ${ai()}`);
    applyTheme({ scheme: "light", tokens: { ai: "#123456" } });
    t.expect(ai() === "#123456", "the theme's own token wins");
  } finally {
    applyTheme(was);
  }
  t.expect(ai() !== "#7c3aed", "dark back to its own tint");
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

await t.step("a batch (apply_to_photos) asks too, and No leaves the photo unchanged", async () => {
  asked.length = 0;
  window.askYes = async (m) => { asked.push(m); return false; };
  let r;
  try {
    r = await aiAsking((aiOk) => invoke("apply_to_photos", { paths: [ui.info.path], commands: ai, label: "ai test", aiOk }));
  } finally {
    window.askYes = real;
  }
  t.expect(r === null, "the batch was not done");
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

await t.step("aiAsking returns null when the person says No, and passes other errors on", async () => {
  window.askYes = async () => false;
  const calls = [];
  try {
    const r = await aiAsking(async (aiOk) => { calls.push(aiOk); throw "ai-ask"; });
    t.expect(r === null && calls.length === 1 && calls[0] === false, `got ${r}, calls ${calls}`);
    let other = null;
    await aiAsking(async () => { throw "boom"; }).catch((e) => { other = e; });
    t.expect(other === "boom", "other errors are thrown on");
  } finally {
    window.askYes = real;
  }
});

await t.step("the photo is put back for the next script", async () => {
  t.expect(await run([{ cmd: "reset_param", name: "EnhanceDenoiseLumaAmount" }]), "reset");
  await t.until("clean", () => !t.setting("EnhanceDenoiseLumaAmount"));
  await invoke("save_sidecar");
});
