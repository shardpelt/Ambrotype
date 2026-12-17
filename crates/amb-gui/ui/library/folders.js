// SPDX-License-Identifier: GPL-3.0-or-later
// The Folders panel beside the library grid: the library folders (whole
// drives too) and their subfolders, with photo counts from the catalogue.
// They're indexed in the background at start, and again when an unplugged
// drive comes back (src/commands/catalog.rs). An unplugged drive's folders
// stay, greyed out; showing one lists its photos as they were last read.
"use strict";

const tree = { roots: [], folders: [], open: new Set(), offline: new Set(), loaded: false, dropTimer: 0, autoIndex: true };

// How often to look for a library drive that was plugged back in.
const DRIVE_CHECK_MS = 30000;
// How long photos dragged over a closed folder wait before it opens.
const DROP_OPEN_MS = 800;
// Search and smart collections answer from what was last indexed, so a photo
// changed by another program (or `amb`) shows up only after an index. When
// the window gets focus the library folders are indexed again (a stat per
// photo, no reads when nothing changed), at most this often.
const REINDEX_MIN_SECONDS = 60;

async function loadFolderTree() {
  try {
    const r = await invoke("library_folders");
    const back = r.roots.filter((x) => !x.offline && tree.offline.has(x.path));
    tree.roots = r.roots;
    tree.folders = r.folders;
    tree.offline = new Set(r.roots.filter((x) => x.offline).map((x) => x.path));
    if (!tree.loaded) for (const x of r.roots) tree.open.add(x.path);
    tree.loaded = true;
    renderFolderTree();
    if (back.length && !r.indexing && tree.autoIndex) await invoke("index_library");
    loadLightroom();
  } catch (e) {
    console.warn("library folders:", e);
    showError(e);
  }
}

// The folders under each library folder as a tree; folders without photos
// of their own are filled in between, and each counts its subfolders' photos.
function folderTreeNodes() {
  const sep = tree.roots.some((r) => r.path.includes("\\")) ? "\\" : "/";
  return tree.roots.map((root) => {
    const top = { path: root.path, name: root.path, own: 0, children: new Map(), offline: root.offline, root: true };
    for (const f of tree.folders) {
      if (f.folder !== root.path && !f.folder.startsWith(root.path.replace(/[\\/]$/, "") + sep)) continue;
      let node = top;
      const rel = f.folder.slice(root.path.length).split(/[\\/]/).filter(Boolean);
      for (const part of rel) {
        if (!node.children.has(part)) {
          node.children.set(part, { path: node.path.replace(/[\\/]$/, "") + sep + part, name: part, own: 0, children: new Map(), offline: root.offline });
        }
        node = node.children.get(part);
      }
      node.own += f.photos;
    }
    return top;
  });
}

function folderTotal(node) {
  return node.own + [...node.children.values()].reduce((n, c) => n + folderTotal(c), 0);
}

function renderFolderTree() {
  const list = $("tree-list");
  list.replaceChildren(...folderTreeNodes().map(folderTreeItem));
  $("tree-empty").hidden = tree.roots.length > 0;
  syncTreeMode();
  renderLightroom();
}

function folderTreeItem(node) {
  const li = el("li");
  const row = el("div", { class: "tree-row", title: node.path });
  row.classList.toggle("offline", node.offline);
  const shown = !lib.collection && !lib.smart && !lib.lightroom && (lib.dir === node.path || lib.more.includes(node.path));
  row.classList.toggle("current", shown);
  const kids = [...node.children.values()].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
  const open = tree.open.has(node.path);
  row.dataset.path = node.path;
  if (kids.length) row.dataset.kids = "1";
  const twist = el("span", { class: "twist" }, kids.length ? (open ? "▾" : "▸") : "");
  twist.addEventListener("click", (e) => {
    e.stopPropagation();
    if (open) tree.open.delete(node.path);
    else tree.open.add(node.path);
    renderFolderTree();
  });
  const name = el("span", { class: "tree-name", translate: "no" }, node.root ? folderName(node.path) ?? node.path : node.name);
  const count = el("span", { class: "tree-count" }, folderTotal(node).toLocaleString());
  row.append(twist, name, count);
  if (node.root) {
    const remove = el("button", { type: "button", class: "small tree-remove", title: t("Remove from the library folders") }, "×");
    remove.addEventListener("click", (e) => {
      e.stopPropagation();
      removeLibraryFolder(node.path);
    });
    row.append(remove);
  }
  // Ctrl (⌘)-click: show this folder too, or not any more.
  row.addEventListener("click", (e) => (e.ctrlKey || e.metaKey ? toggleTreeFolder(node.path) : showTreeFolder(node.path)));
  if (!node.offline) wireFolderDrop(row, node, kids.length > 0 && !open);
  li.append(row);
  if (open && kids.length) {
    const ul = el("ul");
    ul.append(...kids.map(folderTreeItem));
    li.append(ul);
  }
  return li;
}

// Photos dragged here move into the folder; hovering a closed one opens it.
function wireFolderDrop(row, node, closed) {
  const leave = () => {
    row.classList.remove("drop-target");
    clearTimeout(tree.dropTimer);
  };
  row.addEventListener("dragover", (e) => {
    if (!e.dataTransfer.types.includes("text/x-amb-photo")) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    if (row.classList.contains("drop-target")) return;
    row.classList.add("drop-target");
    clearTimeout(tree.dropTimer);
    if (closed) {
      tree.dropTimer = setTimeout(() => {
        tree.open.add(node.path);
        renderFolderTree();
      }, DROP_OPEN_MS);
    }
  });
  row.addEventListener("dragleave", leave);
  row.addEventListener("drop", (e) => {
    const path = e.dataTransfer.getData("text/x-amb-photo");
    leave();
    if (!path) return;
    e.preventDefault();
    // The selection moves together.
    movePhotosTo(lib.selected.has(path) ? [...lib.selected] : [path], node.path);
  });
}

async function showTreeFolder(path) {
  lib.selected.clear();
  await loadLibrary(path, []);
  renderFolderTree();
}

async function toggleTreeFolder(path) {
  if (!lib.dir || lib.collection || lib.smart) return showTreeFolder(path);
  if (path === lib.dir) {
    // The first folder leaves; the next one shown takes its place.
    if (!lib.more.length) return;
    const [next, ...rest] = lib.more;
    await loadLibrary(next, rest);
  } else {
    const more = lib.more.includes(path) ? lib.more.filter((d) => d !== path) : [...lib.more, path];
    await loadLibrary(lib.dir, more);
  }
  renderFolderTree();
}

// Folders | All photos, like a phone's gallery: every photo the library
// knows, in one timeline, or a folder at a time.
async function setTreeMode(all) {
  if (all) {
    await showCollection(ALL_PHOTOS);
    if (cull.view === "grid") $("lib-sort").value = "captured";
    $("lib-reverse").checked = true;
    renderLibrary();
  } else {
    await showCollection("");
  }
  syncTreeMode();
}

function syncTreeMode() {
  const all = lib.smart === ALL_PHOTOS;
  $("tree-mode-all").classList.toggle("on", all);
  $("tree-mode-folders").classList.toggle("on", !all);
  $("tree-mode-all").setAttribute("aria-selected", all);
  $("tree-mode-folders").setAttribute("aria-selected", !all);
}

async function addLibraryRoot() {
  const dir = await invoke("library_pick_folder");
  if (!dir) return;
  try {
    await invoke("add_library_folder", { path: dir });
    tree.open.add(dir);
    await loadFolderTree();
  } catch (e) {
    showError(e);
  }
}

async function removeLibraryFolder(path) {
  if (!await askYes(t("Remove “{path}” from the library folders? Its photos leave the catalogue; the files stay where they are.", { path }))) return;
  try {
    await invoke("remove_library_folder", { path, forget: true });
    await loadFolderTree();
  } catch (e) {
    showError(e);
  }
}

// The two background settings in Settings → General: both saved in the
// settings file, read by the loop on each pass.
async function folderIndexPrefsShow() {
  try {
    const b = await invoke("library_background");
    tree.autoIndex = b.auto_index;
    $("settings-auto-index").checked = b.auto_index;
    $("settings-prefetch").checked = b.prefetch_thumbnails;
  } catch (e) {
    console.warn("background settings:", e);
  }
}

async function folderIndexPrefsSave() {
  try {
    await invoke("set_library_background", {
      settings: { auto_index: $("settings-auto-index").checked, prefetch_thumbnails: $("settings-prefetch").checked },
    });
    await folderIndexPrefsShow();
  } catch (e) {
    showError(e);
  }
}

function wireIndexPrefs() {
  $("settings-auto-index").addEventListener("change", folderIndexPrefsSave);
  $("settings-prefetch").addEventListener("change", folderIndexPrefsSave);
  folderIndexPrefsShow();
}

function wireFolderTree() {
  wireLightroom();
  // Double-click a folder with folders inside: open or close it. On the list,
  // not the row: the first click redraws the tree.
  $("tree-list").addEventListener("dblclick", (e) => {
    const row = e.target.closest?.(".tree-row");
    if (!row?.dataset.kids || e.target.closest("button")) return;
    const path = row.dataset.path;
    if (tree.open.has(path)) tree.open.delete(path);
    else tree.open.add(path);
    renderFolderTree();
  });
  $("tree-add").addEventListener("click", addLibraryRoot);
  $("tree-mode-folders").addEventListener("click", () => setTreeMode(false));
  $("tree-mode-all").addEventListener("click", () => setTreeMode(true));
  const progress = $("tree-progress");
  tauri.event.listen("index-progress", (e) => {
    const { folder, done, total, background } = e.payload;
    progress.hidden = false;
    if (background) {
      progress.textContent = t("Indexing in the background… {done} of {total}", { done: done.toLocaleString(), total: total.toLocaleString() });
      return;
    }
    progress.textContent = t("Indexing {name}: {done} of {total} photos", { name: folderName(folder) ?? folder, done: done.toLocaleString(), total: total.toLocaleString() });
  });
  tauri.event.listen("index-done", () => loadFolderTree());
  tauri.event.listen("index-finished", () => {
    progress.hidden = true;
    loadFolderTree();
    // A folder shown while its drive was away: show it from the drive now.
    if (libraryOn() && lib.dir && !lib.collection && lib.photos.some((p) => p.offline)) loadLibrary(lib.dir);
  });
  let lastReindex = 0;
  window.addEventListener("focus", async () => {
    if (!tree.autoIndex || Date.now() - lastReindex < REINDEX_MIN_SECONDS * 1000) return;
    lastReindex = Date.now();
    try {
      // False when a run is already going: that one brings them up to date.
      await invoke("index_library", { quiet: true });
    } catch (e) {
      console.warn("re-index on focus:", e);
    }
  });
  loadFolderTree();
  // Indexed in the background a little after start (src/background.rs), so
  // the first photo opens first.
  wireIndexPrefs();
  setInterval(loadFolderTree, DRIVE_CHECK_MS);
}
