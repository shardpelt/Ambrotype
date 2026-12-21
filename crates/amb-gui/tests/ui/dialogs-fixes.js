// SPDX-License-Identifier: GPL-3.0-or-later
// Dialogs: Enter in a text box, replacing a saved name, removing a model,
// installing a model twice, a late Hub answer, and a failed export's message.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/dialogs-fixes.js photo.dng

// Answers some commands through `answers[cmd](args)`; the rest go to Rust. Call the result to put the real one back.
// (tauri.core is frozen, so the whole object is swapped.)
const stubCommands = (answers) => {
  const core = tauri.core;
  tauri.core = { ...core, invoke: (c, args) => (Object.hasOwn(answers, c) ? answers[c](args) : core.invoke(c, args)) };
  return () => { tauri.core = core; };
};
const enterIn = (input) => input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));

await t.step("removing a model asks first", async () => {
  await t.until("the photo", () => ui.info, 60000);
  const asked = [];
  const removed = [];
  const askReal = window.askYes;
  const restore = stubCommands({ ai_model_remove: (a) => (removed.push(a.id), Promise.resolve({ tasks: [], models: [] })) });
  try {
    window.askYes = async (q) => (asked.push(q), false);
    await modelRemove({ id: "m1", name: "Model One", custom: false });
    t.expect(asked.length === 1 && removed.length === 0, `no => nothing removed (asked ${asked.length}, removed ${removed.length})`);
    window.askYes = async (q) => (asked.push(q), true);
    await modelRemove({ id: "m2", name: "Mine", custom: true });
    t.expect(removed.join() === "m2" && asked[1].includes("Your own model"), `yes => removed: ${removed}; ${asked[1]}`);
  } finally { window.askYes = askReal; restore(); }
});

await t.step("a model installs once however often Install is clicked, and a failed start recovers", async () => {
  let installs = 0;
  let release;
  const held = new Promise((r) => (release = r));
  const none = { tasks: [], models: [] };
  const restore = stubCommands({ ai_models: () => Promise.resolve(none), ai_model_install: () => (installs++, held) });
  const m = { id: "ui-test-model", name: "Test model", task: "subject", total_bytes: 1e6 };
  try {
    const first = installModel(m);
    await installModel(m);
    release(none);
    await first;
    t.expect(installs === 1, `${installs} downloads started`);
  } finally { restore(); }
  const broken = stubCommands({ ai_models: () => Promise.reject("offline") });
  try {
    await installModel({ ...m, id: "ui-test-model-2" });
    t.expect(models.progress["ui-test-model-2"] == null, "no row stuck at Downloading… 0%");
  } finally { broken(); }
}, { expectError: /^offline$/ }); // the failed install says so in the models line

await t.step("saving an export preset under a name in use asks to replace it; Enter in the name box is OK", async () => {
  await invoke("save_export_preset", { name: "UI test preset", fields: {} });
  const asked = [];
  const askReal = window.askYes;
  let saved = 0;
  const restore = stubCommands({ save_export_preset: () => (saved++, Promise.resolve()) });
  window.askYes = async (q) => (asked.push(q), false);
  try {
    const flow = exportFlow();
    await t.until("the export dialog", () => $("export-dialog").open && [...$("export-form").export_preset.options].some((o) => o.value === "UI test preset"));
    t.click("#export-preset-save");
    await t.until("the name box", () => $("name-dialog").open);
    const input = $("name-dialog").querySelector('input[name="value"]');
    input.value = "UI test preset";
    enterIn(input);
    await t.until("asked", () => asked.length === 1);
    await t.until("the name box closed", () => !$("name-dialog").open);
    t.expect(asked[0].includes("UI test preset") && saved === 0, `asked ${asked.length}, saved ${saved}`);
    $("export-dialog").close("cancel");
    await flow;
  } finally { window.askYes = askReal; restore(); await invoke("delete_export_preset", { name: "UI test preset" }).catch(() => {}); }
});

await t.step("saving a watermark under a name in use asks to replace it", async () => {
  const asked = [];
  const askReal = window.askYes;
  let saved = 0;
  const was = wmk.saved;
  wmk.saved = [{ name: "Signature", mark: {} }];
  wmkField("text").value = "© me";
  wmkField("name").value = "signature";
  const restore = stubCommands({ save_watermark: () => (saved++, Promise.resolve(wmk.saved)) });
  window.askYes = async (q) => (asked.push(q), false);
  try {
    await wmkSave();
    t.expect(asked.length === 1 && saved === 0, `asked ${asked.length}, saved ${saved}`);
    wmkField("name").value = "Another";
    await wmkSave();
    t.expect(asked.length === 1 && saved === 1, `a new name saves without asking (asked ${asked.length}, saved ${saved})`);
  } finally { window.askYes = askReal; restore(); wmk.saved = was; wmkField("text").value = ""; wmkField("name").value = ""; }
});

await t.step("Enter in the Hub's search box keeps the Hub open", async () => {
  const restore = stubCommands({ hub_browse: () => Promise.resolve({ url: "x", entries: [] }) });
  try {
    const flow = hubFlow();
    await t.until("the hub", () => $("hub-dialog").open);
    enterIn($("hub-search"));
    await t.sleep(100);
    t.expect($("hub-dialog").open, "still open after Enter");
    $("hub-dialog").close();
    await flow;
  } finally { restore(); }
});

await t.step("a Hub that can't be reached says so in a line-error line", async () => {
  const restore = stubCommands({ hub_browse: () => Promise.reject("offline") });
  try {
    const flow = hubFlow();
    await t.until("the line", () => $("hub-status").classList.contains("line-error"));
    t.expect($("hub-status").textContent.includes("offline"), `says why: ${$("hub-status").textContent}`);
    $("hub-dialog").close();
    await flow;
  } finally { restore(); }
}, { expectError: /offline/ });

await t.step("a Hub answer that comes after a close and reopen is dropped", async () => {
  let release;
  const held = new Promise((r) => (release = r));
  const entry = { kind: "theme", name: "OLDCARD", author: "a", description: "d", license: "MIT", id: "old" };
  const restore = stubCommands({ hub_browse: (a) => (a === undefined && browseCalls++ === 0 ? held : Promise.resolve({ url: "https://new.example", entries: [] })) });
  let browseCalls = 0;
  try {
    const first = hubFlow();
    await t.until("the hub", () => $("hub-dialog").open);
    $("hub-dialog").close();
    await first;
    const second = hubFlow();
    await t.until("the new answer", () => $("hub-address").textContent === "https://new.example");
    release({ url: "https://old.example", entries: [entry] });
    await t.sleep(100);
    t.expect($("hub-address").textContent === "https://new.example" && !$("hub-grid").textContent.includes("OLDCARD"), `the old answer drew: ${$("hub-address").textContent}`);
    $("hub-dialog").close();
    await second;
  } finally { restore(); }
});

await t.step("a failed export keeps its reason in a dialog until OK", async () => {
  const restore = stubCommands({ export: () => Promise.reject("Couldn't write /Photos/##Out/a.jpg: disk full") });
  try {
    const flow = exportFlow();
    await t.until("the export dialog", () => $("export-dialog").open);
    t.click("#export-go");
    await t.until("the error dialog", () => $("export-error-dialog").open, 30000);
    t.expect($("export-error-text").textContent === "Couldn't write /Photos/##Out/a.jpg: disk full", $("export-error-text").textContent);
    $("export-error-dialog").close("ok");
    await flow;
  } finally { restore(); }
}, { expectError: /disk full/ });
