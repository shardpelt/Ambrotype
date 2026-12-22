// SPDX-License-Identifier: GPL-3.0-or-later
// Connect an AI app (Help menu, Ctrl+K): any app that runs MCP servers
// gets Ambrotype's tools from `amb mcp`, on the user's own AI plan; any
// command-line agent can run `amb` in a terminal. The apps listed are data
// (ai-apps.json), not a choice of maker. A command-line agent can be
// started in that terminal, told where the built-in guides are; the
// guides (amb docs) can be read here too. Rust side: src/commands/connect.rs.
"use strict";

const connect = { apps: null, amb: null };

// A command-line word for a path: as it is, or quoted for the system's shell.
function shellWord(p) {
  if (!/[\s"'$`&()]/.test(p)) return p;
  return /^[A-Za-z]:\\/.test(p) ? `"${p}"` : `'${p.replace(/'/g, "'\\''")}'`;
}

function connectSnippet(app) {
  const amb = connect.amb;
  if (app.snippet === "json") return JSON.stringify({ mcpServers: { ambrotype: { command: amb, args: ["mcp"] } } }, null, 2);
  if (app.snippet === "vscode") return JSON.stringify({ servers: { ambrotype: { type: "stdio", command: amb, args: ["mcp"] } } }, null, 2);
  return app.snippet.replace("{amb}", () => shellWord(amb)); // a `$` in the path is no pattern
}

function renderConnect() {
  const app = connect.apps[Number($("connect-app").value)] ?? connect.apps[0];
  $("connect-where").textContent = app.where;
  $("connect-snippet").textContent = connect.amb ? connectSnippet(app) : "";
  $("connect-agent").hidden = !app.agent;
  $("connect-agent").textContent = t("Start {name} here", { name: app.name.replace(/ \(.*\)$/, "") });
  $("connect-agent").title = app.agent ? t("Opens a terminal in the folder and runs {command}, told where Ambrotype's guides are, to edit photos or to change the editor itself (see the choice beside it)", { command: app.agent.replace(" {prompt}", "") }) : "";
  $("connect-aim").hidden = !app.agent;
  $("connect-agent-hint").hidden = !app.agent;
}

async function readGuide(name) {
  try {
    const text = await invoke("ai_guide", { name });
    $("guide-title").textContent = text.split("\n", 1)[0].replace(/^#\s*/, "");
    $("guide-text").textContent = text;
    $("guide-dialog").showModal();
    $("guide-text").scrollTop = 0;
  } catch (e) {
    showError(e);
  }
}

// `what` names what was copied ("The guide"): through t() here, so callers mark it with tKey().
async function copyText(text, what) {
  try {
    await navigator.clipboard.writeText(text);
    toast(t("{what} copied", { what: t(what) }));
  } catch (e) {
    showError(e);
  }
}

async function connectFlow() {
  if (!connect.apps) connect.apps = (await (await fetch("ai-apps.json")).json()).apps;
  const info = await invoke("ai_connect_info");
  connect.amb = info.amb;
  $("connect-command").value = info.amb ? `${shellWord(info.amb)} mcp` : "";
  $("connect-missing").hidden = Boolean(info.amb);
  for (const id of ["connect-copy-command", "connect-copy"]) $(id).disabled = !info.amb;
  $("connect-folder").textContent = info.folder;
  $("connect-app").replaceChildren(...connect.apps.map((a, i) => el("option", { value: i }, a.name)));
  const guides = await invoke("ai_guides");
  $("connect-guide").replaceChildren(...guides.map((g) => el("option", { value: g.name }, `${g.name}: ${g.about}`)));
  renderConnect();
  $("connect-dialog").showModal();
}

function wireConnect() {
  $("connect-app").addEventListener("change", renderConnect);
  $("connect-copy-command").addEventListener("click", () => copyText($("connect-command").value, tKey("The command")));
  $("connect-copy").addEventListener("click", () => copyText($("connect-snippet").textContent, tKey("The setup")));
  $("assistant-connect").addEventListener("click", () => connectFlow().catch(showError));
  $("connect-terminal").addEventListener("click", () => invoke("open_terminal", { agent: null, aim: null }).catch(showError));
  $("connect-agent").addEventListener("click", () => {
    const app = connect.apps[Number($("connect-app").value)];
    invoke("open_terminal", { agent: app?.agent ?? null, aim: $("connect-aim").value }).catch(showError);
  });
  $("connect-read").addEventListener("click", () => readGuide($("connect-guide").value));
  $("guide-copy").addEventListener("click", () => copyText($("guide-text").textContent, tKey("The guide")));
}
