// SPDX-License-Identifier: GPL-3.0-or-later
// Settings → General → Interface: the built-in interface, or a custom one
// (a folder with an index.html; src/interface.rs) shown in its place. A
// custom one is code with the app's full reach, so choosing it asks first.
"use strict";

async function renderInterfaces() {
  const sel = $("settings-interface");
  try {
    const info = await invoke("interfaces");
    const name = (i) => i.name ?? fileName(i.path);
    const opts = [{ value: "", text: t("Built-in") }, ...info.installed.map((i) => ({ value: i.path, text: name(i), own: true }))];
    if (info.active && !info.installed.some((i) => i.path === info.active)) opts.push({ value: info.active, text: info.active, own: true });
    sel.replaceChildren(...opts.map((o) => el("option", { value: o.value, translate: o.own ? "no" : null }, o.text)));
    sel.value = info.active ?? "";
    $("settings-interface-share").disabled = !info.active;
  } catch (e) {
    showError(e);
  }
}

async function useInterface(path) {
  if (path && !await askYes(
    t("Show this interface instead of the built-in one?\n\n"
    + "It's a program with the app's full reach (your photos, edits and settings): use your own, or one you have read.\n\n"
    + "To come back: its own way back, the menu bar's Interface → Back to the Built-in Interface, or start Ambrotype with --builtin-ui."),
  )) {
    renderInterfaces();
    return;
  }
  try {
    await invoke("set_interface", { path: path || null });
  } catch (e) {
    showError(e);
    renderInterfaces();
  }
}

// Offer the chosen interface to the hub: show what would be sent, then send
// it with the GitHub CLI or in the browser, as plugins do.
async function shareInterface() {
  const path = $("settings-interface").value;
  if (!path) return;
  try {
    const plan = await invoke("interface_share_plan", { path });
    const how = plan.gh_user
      ? t("as a pull request from @{user} (the GitHub CLI on this computer)", { user: plan.gh_user })
      : t("through GitHub's upload page in your browser (drag the files from the folder that opens, then “Propose changes”)");
    const list = plan.files.slice(0, 12).map((f) => `  ${f.path}`).join("\n") + (plan.files.length > 12 ? `\n  ${t("… {n} more", { n: plan.files.length - 12 })}` : "");
    if (!await askYes(t("Send {n} files to {target} in {repo}, {how}?\n\n{list}\n\nThe hub's reviewers read it before anyone can install it.", { n: plan.files.length, target: plan.target, repo: plan.repo, how, list }))) return;
    const url = await invoke("share_interface", { path, browser: !plan.gh_user, fingerprint: plan.fingerprint });
    toast(plan.gh_user ? t("Pull request: {url}", { url }) : t("GitHub's upload page is open in your browser"));
  } catch (e) {
    showError(e);
  }
}

function wireInterfaces() {
  $("settings-interface-share").addEventListener("click", shareInterface);
  $("settings-interface").addEventListener("change", (e) => useInterface(e.target.value));
  $("settings-interface-pick").addEventListener("click", async () => {
    const path = await invoke("pick_interface_folder");
    if (path) useInterface(path);
  });
  $("settings-interface-folder").addEventListener("click", () => invoke("open_interfaces_folder").catch(showError));
}
