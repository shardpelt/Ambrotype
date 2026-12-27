// SPDX-License-Identifier: GPL-3.0-or-later
// The assistant answers after another photo was opened: its edits, its state
// and its Undo button stay with the photo it was asked about (Z1-272).
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/assistant-switch.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");

async function open(path) {
  await openPath(path);
  await t.until("opened", () => ui.info?.path === path, 60000);
}

// Ask on A with a stand-in answer of two edits, the photo's state taken from
// `answer()` at the end; `meanwhile` runs before it comes.
async function ask(meanwhile, answer) {
  await open(a);
  await assistantFlow();
  const core = tauri.core;
  let release = null;
  const sent = [];
  tauri.core = { ...core, invoke: (c, args) => {
    if (c === "assistant_ask") return new Promise((r) => (release = () => r({ history: [], shown: [{ role: "assistant", text: "Done." }], edits: 2, tokens_in: 1, tokens_out: 1, held: [], ...answer() })));
    if (c === "execute") sent.push(args.path);
    return core.invoke(c, args);
  } };
  try {
    $("assistant-input").value = "warmer";
    const done = askAssistant();
    await t.until("asked", () => release);
    await meanwhile();
    release();
    await done;
    return sent;
  } finally { tauri.core = core; }
}
const undoButtons = () => $("assistant-log").querySelectorAll("button").length;

await t.step("the answer for A, with B open: no state, no Undo button, and a line saying where the edits are", async () => {
  await open(a);
  await run([{ cmd: "set_param", name: "Contrast2012", value: 5 }]);
  await run([{ cmd: "set_param", name: "Shadows2012", value: 5 }]);
  await ask(() => open(b), () => ({ state: null }));
  t.expect(undoButtons() === 0, `${undoButtons()} Undo buttons on B`);
  t.expect($("assistant-log").textContent.includes("History panel"), $("assistant-log").textContent);
});

await t.step("held edits are not run on B", async () => {
  const sent = await ask(() => open(b), () => ({ state: null, edits: 0, held: [{ cmd: "set_param", name: "Exposure2012", value: 1 }] }));
  t.expect(sent.length === 0, `execute for ${sent}`);
  t.expect(t.historyLength() === 0, `B has ${t.historyLength()} steps`);
});

await t.step("with A still open the answer's state is taken and Undo takes the two edits back", async () => {
  await open(a);
  const before = t.historyLength();
  $("assistant-log").replaceChildren();
  asst.photo = null;
  await ask(async () => {}, () => ({ state: { ...ui.state, history: [...ui.state.history] } }));
  t.expect(undoButtons() === 1, `${undoButtons()} Undo buttons`);
  $("assistant-log").querySelector("button").click();
  await t.until("undone", () => t.historyLength() === before - 2);
});
