// SPDX-License-Identifier: GPL-3.0-or-later
// Let AI agents drive the editor: the setting starts and stops the control port
// (and its file), an agent's requests are answered as a menu item would run
// them, an action that edits is undone by Ctrl+Z, and what an agent may not do
// is refused. A script in the page can't open sockets, so the requests go to
// the page's handlers (agentList, agentRun, agentState) as the port's events
// would; `amb editor` against a running editor is checked by hand (docs/ai/mcp.md).
// It leaves the setting off, as every script after it expects.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/agent-control.js photo.dng

await t.step("the photo opens; the setting starts off and nothing listens", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
  if (agent.on) await agentControlSet(false);
  const info = await invoke("agent_control_get");
  t.expect(!info.on && !info.listening && !info.file, `off: ${JSON.stringify(info)}`);
  t.expect(!$("agent-control-switch").checked, "the Settings switch is off");
  t.expect(!t.visible("#agent-badge"), "no badge in the top bar while off");
  t.expect(KEY_ACTIONS.some((a) => a.id === "agent-control" && a.isOn), "a key action, so search finds it");
});

await t.step("turning it on listens and writes the file; turning it off removes it", async () => {
  await agentControlSet(true);
  let info = await invoke("agent_control_get");
  t.expect(info.on && info.listening && info.file, `on: ${JSON.stringify(info)}`);
  t.expect($("agent-control-switch").checked, "the Settings switch is on");
  t.expect(t.visible("#agent-badge"), "the top bar shows a badge while on");
  await agentControlSet(false);
  info = await invoke("agent_control_get");
  t.expect(!info.on && !info.listening && !info.file, `off again: ${JSON.stringify(info)}`);
  await agentControlSet(true);
  t.expect((await invoke("agent_control_get")).file, "on again: the file is back");
});

await t.step("the badge turns it off with one click", async () => {
  t.click("#agent-badge");
  await t.until("off", async () => !(await invoke("agent_control_get")).on);
  t.expect(!t.visible("#agent-badge"), "the badge is gone");
  await agentControlSet(true);
});

await t.step("a question asked while an agent's action runs says an agent asked", async () => {
  const dialog = window.__TAURI__.dialog;
  const ask = dialog.ask;
  let asked = "";
  dialog.ask = async (message) => { asked = message; return false; };
  try {
    agent.running++;
    await askYes("Delete it?");
    agent.running--;
    t.expect(asked.startsWith(window.t("An AI agent asked for this.")) && asked.endsWith("Delete it?"), `asked: ${asked}`);
    await askYes("Delete it?");
    t.expect(asked === "Delete it?", `a person's own question has no note: ${asked}`);
  } finally {
    dialog.ask = ask;
  }
});

await t.step("the list holds the actions with their state, without what is denied", async () => {
  const { ok, actions } = agentList();
  t.expect(ok && actions.length > 50, `${actions.length} actions`);
  const auto = actions.find((a) => a.id === "auto-edit");
  t.expect(auto && auto.enabled && auto.label && auto.group, `Auto edit: ${JSON.stringify(auto)}`);
  t.expect(actions.find((a) => a.id === "crop-apply")?.enabled === false, "Apply the crop is not available outside the crop tool");
  t.expect(typeof actions.find((a) => a.id === "before")?.on === "boolean", "a toggle says whether it is on");
  for (const id of Object.keys(AGENT_DENY)) t.expect(!actions.some((a) => a.id === id), `${id} is not listed`);
});

await t.step("an edit action runs, and Ctrl+Z undoes it", async () => {
  const steps = t.historyLength();
  const before = t.setting("Vibrance");
  const r = await agentRun("auto-edit");
  t.expect(r.ok, `ran: ${JSON.stringify(r)}`);
  // The answer comes once the action has started; Auto edit goes on for a while after it.
  await t.until("the edit", () => t.historyLength() === steps + 1, 120000);
  t.expect(t.setting("Vibrance") !== before, "Auto edit changed the photo");
  t.key("Ctrl+Z");
  await t.until("undone", () => t.historyLength() === steps, 60000);
  t.expect(t.setting("Vibrance") === before, "back as it was");
});

await t.step("what can't run now, what is denied and what doesn't exist say so", async () => {
  const steps = t.historyLength();
  const off = await agentRun("crop-apply");
  t.expect(!off.ok && off.error.startsWith("Not available now:"), `not available: ${JSON.stringify(off)}`);
  const denied = await agentRun("agent-control");
  t.expect(!denied.ok && denied.error.startsWith("Not allowed for agents:"), `denied: ${JSON.stringify(denied)}`);
  t.expect(agent.on, "the denied action did not switch anything");
  const free = aiFree.on;
  await aiFreeSet(true);
  const ai = await agentRun("ai-free-toggle");
  t.expect(!ai.ok && ai.error.startsWith("Not allowed for agents:"), `denied: ${JSON.stringify(ai)}`);
  t.expect(aiFree.on && await invoke("ai_free_get"), "AI-free mode is still on");
  await aiFreeSet(free);
  const none = await agentRun("no-such-action");
  t.expect(!none.ok && none.error.includes("no-such-action"), `unknown: ${JSON.stringify(none)}`);
  t.expect(t.historyLength() === steps, "none of them edited");
});

await t.step("the state follows the tool an action opened", async () => {
  let s = agentState();
  t.expect(s.ok && s.photo === ui.info.path && s.tool === null && s.view && s.library_selection_count === 0, `state: ${JSON.stringify(s)}`);
  t.expect((await agentRun("crop")).ok, "the crop tool opens");
  await t.until("the crop tool", () => ui.crop.on);
  s = agentState();
  t.expect(s.tool === "crop", `the tool: ${s.tool}`);
  t.expect((await agentRun("crop-cancel")).ok, "and closes");
  await t.until("the crop tool closed", () => !ui.crop.on);
  t.expect(agentState().tool === null, "no tool");
});

await t.step("a request that arrives as the port's event is answered through agent_reply", async () => {
  const asked = [];
  const real = agent.answer;
  agent.answer = (req, json) => (asked.push({ req, json }), Promise.resolve());
  try {
    await tauri.event.emit("agent-request", { req: 4242, op: "state", id: null });
    await t.until("the reply", () => asked.length > 0);
  } finally {
    agent.answer = real;
  }
  const reply = JSON.parse(asked[0].json);
  t.expect(asked[0].req === 4242 && reply.ok && "library_selection_count" in reply, `reply: ${asked[0].json}`);
});

await t.step("an edit written outside the editor is announced", async () => {
  const core = tauri.core;
  tauri.core = { ...core, invoke: (cmd, args) => (cmd === "reload_sidecar" ? Promise.resolve({ state: ui.state, changes: 1 }) : core.invoke(cmd, args)) };
  $("toast").hidden = true;
  $("toast").textContent = "";
  try {
    await sidecarChanged();
  } finally { tauri.core = core; }
  t.expect(!$("toast").hidden && $("toast").textContent.includes("changed outside Ambrotype"), `the note: ${$("toast").textContent}`);
});

await t.step("turning the setting off leaves no file", async () => {
  await agentControlSet(false);
  const info = await invoke("agent_control_get");
  t.expect(!info.on && !info.listening && !info.file, `off: ${JSON.stringify(info)}`);
});
