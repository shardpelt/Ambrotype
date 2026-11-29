// SPDX-License-Identifier: GPL-3.0-or-later
// Check library (library → Organise): verify the files against their
// checksums (silent corruption), check that a backup folder holds the
// photos, and see where the space goes (amb_library::safety, commands in
// src/commands/safety.rs). Damaged and missing photos can be clicked to
// show them in the grid. Nothing here writes to a photo.
"use strict";

const safe = { tab: "verify", busy: false };
const SAFE_LIST_MAX = 200; // paths listed before "and N more"
const SAFE_OLDER = [[0, tKey("Check every file")], [30, tKey("Only files not checked for 30 days")]];
const SAFE_UNITS = [[1e12, tKey("{n} TB")], [1e9, tKey("{n} GB")], [1e6, tKey("{n} MB")], [1e3, tKey("{n} KB")]];

function safeSize(bytes) {
  const [unit, text] = SAFE_UNITS.find(([u]) => bytes >= u) ?? [1, tKey("{n} B")];
  return t(text, { n: unit === 1 ? bytes : (bytes / unit).toFixed(1) });
}

function openSafety() {
  if (!libraryOn()) return;
  $("lib-organise-menu").open = false;
  const scope = $("safety-scope");
  scope.replaceChildren(el("option", { value: "" }, t("The whole library")));
  if (lib.dir) scope.append(el("option", { value: lib.dir, translate: "no" }, t("The folder shown: {name}", { name: fileName(lib.dir) })));
  scope.value = lib.dir ?? "";
  $("safety-older").replaceChildren(...SAFE_OLDER.map(([days, label]) => el("option", { value: String(days) }, t(label))));
  safeTab("verify");
  $("safety-dialog").showModal();
}

function safeTab(tab) {
  safe.tab = tab;
  for (const b of $("safety-tabs").querySelectorAll("button")) b.classList.toggle("active", b.dataset.tab === tab);
  $("safety-verify-opts").hidden = tab !== "verify";
  $("safety-backup-opts").hidden = tab !== "backup";
  $("safety-scope-row").hidden = tab === "space";
  $("safety-run").hidden = tab === "space";
  $("safety-run").textContent = tab === "verify" ? t("Verify files") : t("Choose the backup folder…");
  $("safety-result").replaceChildren();
  $("safety-status").textContent = "";
  $("safety-error").textContent = "";
  if (tab === "space") safeRun();
}

function safeFolders() {
  const dir = $("safety-scope").value;
  return dir ? [dir] : [];
}

async function safeRun() {
  if (safe.busy) return;
  $("safety-error").textContent = "";
  $("safety-result").replaceChildren();
  let call;
  if (safe.tab === "backup") {
    const root = await invoke("pick_folder", { title: t("The folder holding the backup") });
    if (!root) return;
    call = () => invoke("safety_backup_check", { root, folders: safeFolders() }).then(safeShowBackup);
  } else if (safe.tab === "verify") {
    call = () => invoke("safety_verify", { folders: safeFolders(), olderThanDays: Number($("safety-older").value) }).then(safeShowVerify);
  } else {
    call = () => invoke("safety_space").then(safeShowSpace);
  }
  safe.busy = true;
  $("safety-stop").hidden = safe.tab === "space";
  $("safety-status").textContent = t("Working…");
  const ok = await withBusy($("safety-run"), $("safety-error"), call);
  safe.busy = false;
  $("safety-stop").hidden = true;
  if (!ok) $("safety-status").textContent = "";
}

function safePaths(title, paths) {
  if (!paths.length) return [];
  const shown = paths.slice(0, SAFE_LIST_MAX).map((p) => el("button", { type: "button", class: "small safety-path", title: p, translate: "no", "data-path": p }, p));
  if (paths.length > SAFE_LIST_MAX) shown.push(el("p", { class: "hint" }, t("and {n} more", { n: paths.length - SAFE_LIST_MAX })));
  return [el("h3", {}, `${title} (${paths.length})`), el("div", { class: "safety-paths" }, ...shown)];
}

function safeShowVerify(r) {
  const parts = [t("{checked} checked ({n} new, {c} changed by other apps), {bytes} read", { checked: r.checked, n: r.new, c: r.changed, bytes: safeSize(r.bytes) })];
  if (r.skipped) parts.push(t("{n} checked lately, left out", { n: r.skipped }));
  if (r.offline) parts.push(t("{n} on drives that are not plugged in, left out", { n: r.offline }));
  if (r.stopped) parts.push(t("Stopped before the end"));
  $("safety-status").textContent = "";
  const good = !r.damaged.length && !r.missing.length;
  $("safety-result").replaceChildren(
    el("p", { class: good ? "safety-good" : "safety-bad" }, good ? t("Every file checked is as it was.") : t("Some files need a look.")),
    el("p", { class: "hint" }, `${parts.join(" · ")}.`),
    ...safePaths(t("Damaged: the bytes changed, the date did not"), r.damaged),
    ...safePaths(t("Missing"), r.missing),
  );
}

function safeShowBackup(r) {
  const parts = [t("{n} have an identical copy in the backup", { n: r.found })];
  if (r.offline) parts.push(t("{n} on drives that are not plugged in, left out", { n: r.offline }));
  if (r.stopped) parts.push(t("Stopped before the end"));
  $("safety-status").textContent = "";
  const good = !r.missing.length && !r.different.length;
  $("safety-result").replaceChildren(
    el("p", { class: good ? "safety-good" : "safety-bad" }, good ? t("The backup holds every photo.") : t("The backup is not complete.")),
    el("p", { class: "hint" }, `${parts.join(" · ")}.`),
    ...safePaths(t("Not in the backup"), r.missing),
    ...safePaths(t("In the backup, but different"), r.different),
  );
}

function safeShowSpace(r) {
  $("safety-status").textContent = "";
  const table = (title, rows, own) => el("div", { class: "safety-space" },
    el("h3", {}, title),
    el("table", {}, ...rows.slice(0, 30).map(([name, bytes, photos]) => el("tr", {},
      el("td", own ? { translate: "no" } : {}, name === "Unknown" ? t("Unknown") : name),
      el("td", { class: "num" }, safeSize(bytes)),
      el("td", { class: "num" }, plural(photos, "photo"))))));
  $("safety-result").replaceChildren(
    table(t("By folder"), r.by_folder, true),
    table(t("By year"), r.by_year, false),
    table(t("By camera"), r.by_camera, true),
  );
}

// Show a photo: its folder in the grid with the photo selected.
async function safeShow(path) {
  $("safety-dialog").close();
  try {
    await loadLibrary(dirOf(path));
    if (!libPhoto(path)) return toast(t("This photo is not in its folder any more."), true);
    select(path, "only");
    lib.cells.get(path)?.scrollIntoView({ block: "center" });
  } catch (e) {
    showError(e);
  }
}

function wireSafety() {
  $("lib-safety").addEventListener("click", openSafety);
  $("safety-close").addEventListener("click", () => $("safety-dialog").close());
  $("safety-run").addEventListener("click", safeRun);
  $("safety-stop").addEventListener("click", () => invoke("safety_stop"));
  for (const b of $("safety-tabs").querySelectorAll("button")) b.addEventListener("click", () => safeTab(b.dataset.tab));
  $("safety-result").addEventListener("click", (e) => {
    const path = e.target.closest?.(".safety-path")?.dataset.path;
    if (path) safeShow(path);
  });
  tauri.event.listen("safety-progress", (e) => {
    const [done, total] = e.payload;
    if ($("safety-dialog").open && total) $("safety-status").textContent = t("{done} of {total}", { done, total });
  });
}
