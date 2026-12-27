// SPDX-License-Identifier: GPL-3.0-or-later
// The Plugins dialog: run plugins on the open photo, allow their permissions,
// install and remove them, share one as a pull request, and write
// instructions for the user's own AI to make a new one. Plugins live in
// src/plugins.rs and run sandboxed in crates/amb-plugin; their edits come
// back as ordinary commands (one undo step).
"use strict";

const pluginUi = {
  list: [],               // PluginEntry from src/plugins.rs
  selected: null,         // plugin id
  shared: "",             // fingerprint of the share plan on show
  params: new Map(),      // id -> { name: value } chosen this session
  recipes: {},            // id -> the user's saved recipes [{ name, params }]
  recipe: new Map(),      // id -> the recipe picked ("b:<name>" built in, "u:<name>" yours)
  batch: null,            // photo paths to run on, when opened from the library
  wired: false,
};

const pluginById = (id) => pluginUi.list.find((p) => p.id === id);


async function loadPlugins() {
  // Built-in plugins with their own place in the editor (their manifest's
  // "home": Surprise me…, a task, the Effects panel) aren't listed twice.
  pluginUi.list = (await invoke("plugins_list")).filter((p) => !(p.builtin && p.manifest?.home));
  pluginUi.recipes = await invoke("plugin_recipes").catch(() => ({}));
  if (!pluginById(pluginUi.selected)) pluginUi.selected = pluginUi.list[0]?.id ?? null;
}

function renderPluginList() {
  const list = $("plugins-list");
  list.replaceChildren();
  for (const p of pluginUi.list) {
    const b = el("button", { type: "button", class: "plugin-item" });
    b.setAttribute("role", "option");
    b.classList.toggle("on", p.id === pluginUi.selected);
    b.classList.toggle("broken", Boolean(p.error));
    const name = el("span", { translate: "no" }, p.manifest?.name ?? p.id);
    const tag = el("span", {
      class: "plugin-tag",
    }, p.error ? t("can't load") : p.builtin ? t("built-in") : t("yours"));
    b.append(name, tag);
    b.addEventListener("click", () => {
      pluginUi.selected = p.id;
      showPluginPanel("detail");
      renderPlugins();
    });
    list.append(b);
  }
  if (!pluginUi.list.length) list.append(el("p", { class: "hint" }, t("No plugins.")));
}

function paramValues(p) {
  if (!pluginUi.params.has(p.id)) pluginUi.params.set(p.id, {});
  const chosen = pluginUi.params.get(p.id);
  const out = {};
  for (const def of p.manifest?.params ?? []) out[def.name] = chosen[def.name] ?? def.default;
  return out;
}

// Controls generated from the manifest's parameters.
function renderPluginParams(p) {
  const box = $("plugin-params");
  box.replaceChildren();
  const values = paramValues(p);
  const chosen = pluginUi.params.get(p.id);
  for (const def of p.manifest?.params ?? []) {
    const row = el("label", { class: "plugin-param" });
    row.setAttribute("translate", "no");
    row.title = def.description || "";
    const label = el("span", {}, def.label);
    row.append(label);
    if (def.type === "number") {
      const range = el("input", { type: "range", min: def.min, max: def.max, step: def.step ?? "any", value: values[def.name] });
      const out = el("output", {}, values[def.name]);
      range.addEventListener("input", () => {
        chosen[def.name] = Number(range.value);
        out.textContent = range.value;
        detachRecipe(p);
      });
      range.addEventListener("dblclick", () => {
        delete chosen[def.name];
        range.value = def.default;
        out.textContent = def.default;
      });
      const pair = el("span", { class: "plugin-range" });
      pair.append(range, out);
      row.append(pair);
    } else if (def.type === "choice") {
      const sel = el("select");
      for (const o of def.options) sel.append(el("option", { value: o }, o));
      sel.value = values[def.name];
      sel.addEventListener("change", () => {
        chosen[def.name] = sel.value;
        detachRecipe(p);
      });
      row.append(sel);
    } else {
      row.classList.add("check");
      const box2 = el("input", { type: "checkbox", checked: Boolean(values[def.name]) });
      box2.addEventListener("change", () => {
        chosen[def.name] = box2.checked;
        detachRecipe(p);
      });
      row.prepend(box2);
    }
    box.append(row);
  }
}

// Settings changed by hand are no longer the picked recipe (a ready-made one).
function detachRecipe(p) {
  if ((pluginUi.recipe.get(p.id) ?? "").startsWith("b:")) {
    pluginUi.recipe.set(p.id, "");
    $("plugin-recipe").value = "";
  }
}

function renderPluginDetail() {
  const p = pluginById(pluginUi.selected);
  $("plugin-detail").hidden = !p || !$("plugin-ai").hidden;
  if (!p) return;
  const m = p.manifest;
  // The plugin's name and description are its author's words.
  for (const id of ["plugin-name", "plugin-desc"]) $(id).setAttribute("translate", "no");
  $("plugin-name").textContent = m?.name ?? p.id;
  $("plugin-meta").textContent = m ? [m.version && `v${m.version}`, m.author && t("by {author}", { author: m.author }), p.builtin ? t("built in") : t("yours")].filter(Boolean).join(" · ") : "";
  $("plugin-desc").textContent = m?.description ?? "";
  $("plugin-perms").textContent = !m ? "" : p.permissions.length
    ? p.approved
      ? t("Asks to: {list}. (Allowed.)", { list: p.permissions.join("; ") })
      : t("Asks to: {list}.", { list: p.permissions.join("; ") })
    : t("Asks for no permissions: it sees only the photo's settings.");
  // A task plugin's buttons can run the editor's own commands: say which.
  const bound = (m?.task?.tools ?? []).filter((tool) => tool.command)
    .map((tool) => el("li", {}, el("span", { translate: "no" }, tool.label), `: ${toolCommandName(tool)}`));
  $("plugin-commands").hidden = !bound.length;
  $("plugin-commands").replaceChildren(t("Its buttons run these editor commands:"), el("ul", {}, ...bound));
  $("plugin-error").hidden = !p.error;
  if (p.error) lineError($("plugin-error"), p.error);
  else $("plugin-error").textContent = "";
  renderRecipes(p);
  renderPluginParams(p);
  const effect = m?.kind === "effect";
  $("plugin-run").disabled = Boolean(p.error) || !ui.info || (effect && Boolean(pluginUi.batch));
  $("plugin-as-preset").disabled = !ui.info;
  $("plugin-run").textContent = effect ? t("Add to photo") : pluginUi.batch ? t("Run on {photos}", { photos: plural(pluginUi.batch.length, "photo") }) : t("Run");
  $("plugin-run").title = !ui.info ? t("Open a photo first")
    : effect ? t("An effect is kept in the edit and rendered with the photo; change or remove it in the Effects panel")
    : t("Run it on the open photo (Undo takes it back)");
  $("plugin-defaults").hidden = !(m?.params?.length);
  $("plugin-own").hidden = p.builtin;
  $("plugin-share").disabled = Boolean(p.error);
  $("plugin-approve").hidden = true;
}

// Recipes: ready-made (from the manifest) and yours (saved in the settings).
function renderRecipes(p) {
  const sel = $("plugin-recipe");
  const builtIn = p.manifest?.recipes ?? [];
  const yours = pluginUi.recipes[p.id] ?? [];
  sel.replaceChildren(el("option", { value: "" }, t("— the settings below —")));
  for (const [label, list, tag] of [[tKey("Ready-made"), builtIn, "b"], [tKey("Yours"), yours, "u"]]) {
    if (!list.length) continue;
    const og = el("optgroup", { label: t(label) });
    for (const r of list) og.append(el("option", { value: `${tag}:${r.name}`, translate: "no" }, r.name));
    sel.append(og);
  }
  sel.value = pluginUi.recipe.get(p.id) ?? "";
  const picked = sel.value;
  $("plugin-recipe-delete").disabled = !picked.startsWith("u:");
  if (picked.startsWith("u:") && document.activeElement !== $("plugin-recipe-name")) $("plugin-recipe-name").value = picked.slice(2);
  $("plugin-recipes").hidden = !p.manifest || !(p.manifest.params ?? []).length;
}

function pickRecipe() {
  const p = pluginById(pluginUi.selected);
  const v = $("plugin-recipe").value;
  pluginUi.recipe.set(p.id, v);
  if (v) {
    const list = v.startsWith("b:") ? p.manifest.recipes : pluginUi.recipes[p.id] ?? [];
    const r = list.find((x) => x.name === v.slice(2));
    if (r) pluginUi.params.set(p.id, { ...r.params });
    $("plugin-recipe-name").value = v.startsWith("u:") ? v.slice(2) : "";
  }
  renderPluginDetail();
}

async function saveRecipe() {
  const p = pluginById(pluginUi.selected);
  const name = $("plugin-recipe-name").value.trim();
  if (!name) {
    $("plugin-recipe-name").focus();
    return toast(t("Give the recipe a name first."), true);
  }
  const have = (pluginUi.recipes[p.id] ?? []).some((r) => r.name.toLowerCase() === name.toLowerCase());
  if (have && !(await askYes(t("Replace “{name}”?", { name })))) return;
  try {
    pluginUi.recipes = await invoke("save_plugin_recipe", { id: p.id, name, params: paramValues(p) });
    pluginUi.recipe.set(p.id, `u:${name}`);
    renderPluginDetail();
    toast(t("Saved the recipe “{name}”", { name }));
  } catch (e) {
    showError(e);
  }
}

async function deleteRecipe() {
  const p = pluginById(pluginUi.selected);
  const v = pluginUi.recipe.get(p.id) ?? "";
  if (!v.startsWith("u:")) return;
  if (!(await askYes(t("Delete the recipe “{name}”?", { name: v.slice(2) })))) return;
  try {
    pluginUi.recipes = await invoke("delete_plugin_recipe", { id: p.id, name: v.slice(2) });
    pluginUi.recipe.set(p.id, "");
    $("plugin-recipe-name").value = "";
    renderPluginDetail();
  } catch (e) {
    showError(e);
  }
}

function renderPlugins() {
  renderPluginList();
  renderPluginDetail();
}

function showPluginPanel(which) {
  $("plugin-share-panel").hidden = which !== "share";
  $("plugin-ai").hidden = which !== "ai";
  $("plugin-detail").hidden = which === "ai";
  if (which !== "result") {
    $("plugin-result").textContent = "";
    $("plugin-log").hidden = true;
  }
}

// Run on each photo selected in the library, with its own settings.
async function runPluginBatch(p) {
  const paths = pluginUi.batch;
  $("plugin-result").textContent = t("Running…");
  const off = await tauri.event.listen("library-progress", (e) => {
    const q = e.payload;
    if (q.done < q.total) $("plugin-result").textContent = t("Running on {n} of {total}: {name}", { n: q.done + 1, total: q.total, name: q.name });
  });
  try {
    const at = ui.info?.path;
    const r = await aiAsking((aiOk) => invoke("run_plugin_many", { id: p.id, params: paramValues(p), paths, aiOk }));
    if (!r) {
      $("plugin-result").textContent = "";
      return;
    }
    for (const path of r.changed) {
      photoChanged(path, { edited: true });
      refreshThumb(path);
    }
    if (r.state && ui.info?.path === at) {
      setState(r.state);
      requestPreview(false);
    }
    const v = { n: r.changed.length, photos: plural(paths.length, "photo"), failed: r.errors.length, error: r.errors[0] };
    const note = r.errors.length ? t("Changed {n} of {photos} · {failed} failed: {error}", v) : t("Changed {n} of {photos}", v);
    $("plugin-result").textContent = [r.message, note].filter(Boolean).join(" · ");
    toast(t("{name}: {note}", { name: p.manifest.name, note }), r.errors.length > 0);
  } finally {
    off();
  }
}

async function runSelectedPlugin() {
  const p = pluginById(pluginUi.selected);
  if (!p || (!ui.info && !pluginUi.batch)) return;
  $("plugin-run").disabled = true;
  $("plugin-result").textContent = t("Running…");
  try {
    if (p.manifest.kind === "effect") {
      const list = effectsOf(currentValue("amb:Effects"));
      list.push({ plugin: p.id, params: paramValues(p), amount: 100, seed: Math.floor(Math.random() * 2 ** 31) });
      await run([{ cmd: "set_param", name: "amb:Effects", value: JSON.stringify(list) }], `add ${p.manifest.name}`);
      $("plugin-result").textContent = t("Added. Change it or take it off in Develop → Effects.");
      return;
    }
    if (pluginUi.batch) return await runPluginBatch(p);
    const r = await queueEdit(() => aiAsking((aiOk) => invoke("run_plugin", { id: p.id, params: paramValues(p), aiOk })));
    if (!r) {
      $("plugin-result").textContent = "";
      return;
    }
    setState(r.state);
    requestPreview(false);
    const note = r.message || (r.edits ? t("{n} change(s)", { n: r.edits }) : t("No changes"));
    $("plugin-result").textContent = [note, ...r.notes].join(" · ");
    toast(t("{name}: {note}", { name: p.manifest.name, note }));
    $("plugin-log").hidden = !r.log.length;
    $("plugin-log").querySelector("pre").textContent = r.log.join("\n");
  } catch (e) {
    if (String(e) === "needs-approval") {
      $("plugin-result").textContent = "";
      $("plugin-approve-name").textContent = p.manifest.name;
      $("plugin-approve-list").replaceChildren(...p.permissions.map((perm) => el("li", {}, perm)));
      $("plugin-approve").hidden = false;
      $("plugin-approve").scrollIntoView({ block: "nearest" });
    } else {
      lineError($("plugin-result"), e);
    }
  } finally {
    $("plugin-run").disabled = false;
  }
}

async function allowSelectedPlugin() {
  const p = pluginById(pluginUi.selected);
  if (!p) return;
  try {
    pluginUi.list = await invoke("approve_plugin", { id: p.id, fingerprint: p.fingerprint });
    renderPlugins();
    await runSelectedPlugin();
  } catch (e) {
    showError(e);
  }
}

async function installPlugin() {
  try {
    const r = await invoke("install_plugin");
    if (!r) return;
    [pluginUi.list, pluginUi.selected] = r;
    showPluginPanel("detail");
    renderPlugins();
    toast(t("Installed {name}", { name: pluginById(pluginUi.selected)?.manifest?.name ?? pluginUi.selected }));
  } catch (e) {
    showError(e);
  }
}

async function removeSelectedPlugin() {
  const p = pluginById(pluginUi.selected);
  if (!p || p.builtin) return;
  if (!await askYes(t("Remove {name}? Its folder is deleted.", { name: p.manifest?.name ?? p.id }))) return;
  try {
    pluginUi.list = await invoke("remove_plugin", { id: p.id });
    pluginUi.selected = pluginUi.list[0]?.id ?? null;
    renderPlugins();
  } catch (e) {
    showError(e);
  }
}

// Sharing: show exactly what would be sent, then send it only when asked.
async function shareSelectedPlugin() {
  const p = pluginById(pluginUi.selected);
  if (!p) return;
  try {
    const plan = await invoke("plugin_share_plan", { id: p.id });
    pluginUi.shared = plan.fingerprint;
    showPluginPanel("share");
    $("share-what").textContent = t("These files go to {target} in {repo}, as a pull request from your GitHub account. The hub's reviewers check it before anyone can install it.", { target: plan.target, repo: plan.repo });
    $("share-files").replaceChildren(...plan.files.map((f) => el("li", {}, `${f.path}  (${f.bytes < 1000 ? f.bytes + " B" : Math.round(f.bytes / 1000) + " KB"})`)));
    $("share-warn").hidden = plan.has_source;
    $("share-warn").textContent = t("There is no source code in the folder. Reviewers need it to check and rebuild plugin.wasm; add the plugin's src/ and Cargo.toml.");
    $("share-gh").hidden = !plan.gh_user;
    $("share-gh").textContent = plan.gh_user ? t("Send pull request as @{user}", { user: plan.gh_user }) : "";
    $("share-how").textContent = plan.gh_user
      ? t("The GitHub CLI on this computer sends it with your own login: it forks the hub, adds the files in one commit and opens the pull request.")
      : t("In the browser: GitHub's upload page opens with the plugin's folder next to it. Drag the files in and choose “Propose changes”. (Or install the GitHub CLI and run `gh auth login` to send it from here.)");
  } catch (e) {
    showError(e);
  }
}

async function sendShare(browser) {
  const p = pluginById(pluginUi.selected);
  if (!p) return;
  $("share-how").textContent = browser ? t("Opening GitHub…") : t("Sending…");
  try {
    const url = await invoke("share_plugin", { id: p.id, browser, fingerprint: pluginUi.shared });
    toast(browser ? t("GitHub's upload page is open in your browser") : t("Pull request opened"));
    $("share-how").textContent = browser ? t("Opened {url}", { url }) : t("Pull request: {url}", { url });
  } catch (e) {
    lineError($("share-how"), e);
  }
}

// Instructions for the user's own AI assistant (no keys or accounts here).
async function updateAiPrompt() {
  const want = $("ai-request").value.trim() || "<describe what it should do>";
  let folder = "<your Ambrotype settings folder>/plugins";
  try {
    const info = await invoke("settings_info");
    if (info.folder) folder = `${info.folder}/plugins`;
  } catch {}
  const slug = (want.toLowerCase().match(/[a-z0-9]+/g) ?? ["my", "plugin"]).slice(0, 4).join("-");
  $("ai-prompt").value = `Make an Ambrotype plugin that does this: ${want}

Ambrotype is an open-source raw photo editor: https://github.com/shardpelt/Ambrotype
Plugins are small Rust programs built to WebAssembly. First read docs/ai/plugins.md and docs/ai/settings-reference.md in that repo (clone it if you haven't).

1. Create the plugin: \`cargo run -p amb-cli -- plugin new "${folder}/${slug}"\` (from the Ambrotype repo).
2. Write src/lib.rs and plugin.json: a good name, a one-line description, parameters the user can set, and only the permissions it needs. Use only setting names from the settings reference.
3. Run \`cargo test\` in the plugin folder, then \`cargo run -p amb-cli -- plugin build "${folder}/${slug}"\`, and fix anything it reports.
4. Tell me what it does and which parameters it has. I'll press Reload in Ambrotype's Plugins dialog to try it.`;
}

function wirePlugins() {
  if (pluginUi.wired) return;
  pluginUi.wired = true;
  $("plugin-run").addEventListener("click", runSelectedPlugin);
  $("plugin-defaults").addEventListener("click", () => {
    pluginUi.params.delete(pluginUi.selected);
    pluginUi.recipe.set(pluginUi.selected, "");
    renderPluginDetail();
  });
  $("plugin-recipe").addEventListener("change", pickRecipe);
  $("plugin-recipe-save").addEventListener("click", saveRecipe);
  $("plugin-recipe-name").addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    e.stopPropagation();
    saveRecipe();
  });
  $("plugin-recipe-delete").addEventListener("click", deleteRecipe);
  $("plugin-as-preset").addEventListener("click", () => {
    const v = pluginUi.recipe.get(pluginUi.selected) ?? "";
    savePresetFlow(v ? v.slice(2) : $("plugin-recipe-name").value.trim());
  });
  $("plugin-allow").addEventListener("click", allowSelectedPlugin);
  $("plugin-deny").addEventListener("click", () => ($("plugin-approve").hidden = true));
  $("plugin-folder").addEventListener("click", () => invoke("open_plugins_folder", { id: pluginUi.selected }).catch(showError));
  $("plugin-remove").addEventListener("click", removeSelectedPlugin);
  $("plugin-share").addEventListener("click", shareSelectedPlugin);
  $("share-gh").addEventListener("click", () => sendShare(false));
  $("share-browser").addEventListener("click", () => sendShare(true));
  $("share-cancel").addEventListener("click", () => showPluginPanel("detail"));
  $("plugins-install").addEventListener("click", installPlugin);
  $("plugins-hub").addEventListener("click", async () => {
    await hubFlow("plugin");
    await loadPlugins();
    renderPlugins();
  });
  $("plugins-open").addEventListener("click", () => invoke("open_plugins_folder", { id: null }).catch(showError));
  $("plugins-reload").addEventListener("click", async () => {
    await loadPlugins();
    renderPlugins();
  });
  $("plugins-ai").addEventListener("click", () => {
    showPluginPanel("ai");
    updateAiPrompt();
    $("ai-request").focus();
  });
  $("ai-request").addEventListener("input", updateAiPrompt);
  $("ai-back").addEventListener("click", () => {
    showPluginPanel("detail");
    renderPluginDetail();
  });
  $("ai-copy").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText($("ai-prompt").value);
      toast(t("Copied: paste it into your AI assistant"));
    } catch {
      $("ai-prompt").select();
      toast(t("Select all and copy (Ctrl+C)"), true);
    }
  });
}

// `paths` (the filmstrip's selection) is the batch; else, from the library,
// the selected photos.
async function pluginsFlow(paths) {
  wirePlugins();
  const sel = paths?.length ? paths : libraryOn() ? selectedPhotos().map((p) => p.path) : [];
  pluginUi.batch = sel.length ? sel : null;
  $("plugin-run").textContent = pluginUi.batch ? t("Run on {photos}", { photos: plural(sel.length, "photo") }) : t("Run");
  await loadPlugins();
  showPluginPanel("detail");
  renderPlugins();
  $("plugins-dialog").showModal();
}
