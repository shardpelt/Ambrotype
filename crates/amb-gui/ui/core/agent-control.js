// SPDX-License-Identifier: GPL-3.0-or-later
// Let AI agents drive the editor: the setting (Settings → AI models, the
// `agent-control` key action) and the answers to the requests an agent sends
// over the control port (`amb editor actions|run|state`, the MCP tools
// editor_actions, editor_run, editor_state). Rust (src/agent_control.rs) owns the
// port and sends each request as an `agent-request` event; this lists the key
// actions, runs one the way a menu item runs it (menu.js), or reads the state,
// and answers with `agent_reply`. Edits an action makes are the page's own
// `run([...])`, so Undo takes them back as for a person.
// docs/design/ai-control.md.
"use strict";

// `answer` sends a reply to Rust; a field so the UI test can see what is sent.
// `running` counts actions an agent started that haven't finished, so a question
// they ask (askYes) says an agent asked it.
const agent = { on: false, listening: false, running: 0, answer: (req, json) => invoke("agent_reply", { req, json }) };

// How long a request waits to see whether its action fails at once, before it is
// answered as started (Rust gives up on the page after 5 s). An action that opens
// a dialog goes on after the answer.
const AGENT_SETTLE_MS = 1500;

// Actions an agent can't list or run, and why.
const AGENT_DENY = {
  "agent-control": "an agent doesn't switch its own access on or off",
  "edit-in": "it starts another program and writes a file next to the photo without asking",
  "ai-free-toggle": "only the person turns AI-free mode on or off (docs/design/ai-free.md)",
};

const agentActions = () => KEY_ACTIONS.filter((a) => !AGENT_DENY[a.id]);

// The key actions, as the menu would grey them out.
function agentList() {
  const actions = agentActions().map((a) => {
    const item = { id: a.id, label: actionLabel(a), group: t(a.group), enabled: menuItemOn(a.id) };
    if (a.isOn) item.on = menuItemTick(a.id);
    return item;
  });
  return { ok: true, actions };
}

// What is on screen: the open photo, the task, the tool and the library's selection.
function agentState() {
  const tools = { crop: "crop", masks: "masks", spots: "spots", redeye: "red eye", select: "select" };
  return { ok: true, photo: ui.info?.path ?? null, view: currentTask(), tool: tools[keyContext()] ?? null, library_selection_count: lib.selected.size };
}

// Why an action can't run now, in words for the agent.
function agentWhyNot(a) {
  if (needsPhoto(a) && !ui.info) return t("open a photo first");
  return t("it works in: {where}", { where: contextsOf(a).join(", ") });
}

async function agentRun(id) {
  const a = KEY_ACTIONS.find((x) => x.id === id);
  if (!a) return { ok: false, error: t("No action “{id}”. Ask for the actions list.", { id }) };
  if (AGENT_DENY[id]) return { ok: false, error: t("Not allowed for agents: {why}", { why: AGENT_DENY[id] }) };
  if (!menuItemOn(id)) return { ok: false, error: t("Not available now: {action} ({why})", { action: actionLabel(a), why: agentWhyNot(a) }) };
  let late = false;
  let started;
  // Counted before the call: an action may ask its question before its first await.
  agent.running++;
  try {
    started = menuRunAction(id);
  } catch (e) {
    agent.running--;
    return { ok: false, error: String(e?.message ?? e) };
  }
  Promise.resolve(started).finally(() => { agent.running--; }).catch(() => {});
  if (started === false) return { ok: false, error: t("Not available now: {action} ({why})", { action: actionLabel(a), why: agentWhyNot(a) }) };
  const failed = await Promise.race([
    Promise.resolve(started).then(() => null, (e) => (late ? (showError(e), null) : String(e?.message ?? e))),
    new Promise((resolve) => setTimeout(() => { late = true; resolve(null); }, AGENT_SETTLE_MS)),
  ]);
  requestAnimationFrame(syncMenu);
  return failed ? { ok: false, error: failed } : { ok: true };
}

// One request from the port: answer it, whatever happens.
async function agentHandle({ req, op, id }) {
  let reply;
  try {
    reply = op === "actions" ? agentList() : op === "state" ? agentState() : op === "run" ? await agentRun(id) : { ok: false, error: `Unknown op ${op}` };
  } catch (e) {
    reply = { ok: false, error: String(e?.message ?? e) };
  }
  await agent.answer(req, JSON.stringify(reply)).catch(() => {});
}

function agentShow(info) {
  agent.on = info.on;
  agent.listening = info.listening;
  $("agent-control-switch").checked = info.on;
  $("agent-badge").hidden = !info.on;
}

async function agentControlLoad() {
  agentShow(await invoke("agent_control_get"));
}

async function agentControlSet(on) {
  try {
    agentShow(await invoke("agent_control_set", { on }));
  } catch (e) {
    showError(e);
    await agentControlLoad().catch(() => {});
    return;
  }
  syncMenu();
  toast(agent.on ? t("AI agents can now drive the editor.") : t("AI agents can no longer drive the editor."));
}

const agentControlToggle = () => agentControlSet(!agent.on);

function wireAgentControl() {
  $("agent-control-switch").addEventListener("change", (e) => agentControlSet(e.target.checked));
  $("agent-badge").addEventListener("click", () => agentControlSet(false));
  tauri.event.listen("agent-request", (e) => agentHandle(e.payload));
}
