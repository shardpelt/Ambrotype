// SPDX-License-Identifier: GPL-3.0-or-later
// The library: the raws of a folder as a grid, to sort, filter, select many,
// and rate, label and keyword them at once, paste one photo's edit onto
// others, export them, or start a collage with them. G switches between the
// library and the editor; Enter or a double-click opens a photo.
//
// It reads and writes the photos' XMP sidecars through src/library.rs; the
// open photo's changes go through its session, so the editor stays in step.
"use strict";

const lib = {
  dirs: [], // folder tiles shown before the photos (renderSubfolders)
  on: false,
  dir: null,
  loadChain: Promise.resolve(), // the folder load in progress; the next waits for it
  more: [],            // other folders shown with it
  photos: [],          // [{ path, name, rating, label, keywords, flag, edited, captured }]
  shown: [],           // after filter and sort
  selected: new Set(), // paths
  anchor: null,        // where a Shift-click range starts
  focus: null,         // the photo arrow keys move from
  cells: new Map(),    // path -> cell element
  urls: new Map(),     // `${path}|${edge}|${edited}` -> object URL
  queue: null,         // loadQueue: camera previews, four at a time (library-grid.js)
  editedQueue: null,   // loadQueue: renders of edited photos, one at a time, after the previews
  waiting: [],         // edited photos whose render comes once the previews are done
  near: null,          // nearView: loads the cells that scroll into view
  collection: null,    // the collection shown instead of the folder, by name
  smart: null,         // ... when it's a smart collection, its name too
  // A Lightroom catalogue's collection shown ({ catalogue, name }; lightroom.js).
  lightroom: null,
  expanded: new Set(), // stack ids shown open
  stackSizes: new Map(), // stack id -> photos in it
  copied: null,        // the photo "Copy settings" took its edit from
  groups: null,        // setting groups for Paste settings
  pick: null,          // only the photos in one Insights bar: { words, test } (insights.js)
  beforePick: null,    // what the filters show before it
  date: null,          // only photos taken then: "2026", "2026-07" or "2026-07-14" (browse.js)
  beforeDate: null,    // what the filters show before the date filter
  reading: null,       // the folder being read (a memory card can take a minute)
  wired: false,
};

const libraryOn = () => lib.on;
const libIndex = {};
const libTwinIndex = {};
// A raw's JPEG twin, shown in its place, is not in the listing itself.
const libPhoto = (path) => photoByPath(libIndex, lib.photos, path) ?? photoByPath(libTwinIndex, lib.twins?.photos ?? [], path);
// The photos an action is for: the library's selection, or in the editor
// the filmstrip's (Ctrl- and Shift-click there).
const selectedPhotos = () => (lib.on ? lib.shown.filter((p) => lib.selected.has(p.path)) : stripSelected());
const VIEWER_BUTTONS = ["btn-before", "btn-crop", "btn-masks", "btn-spots", "btn-zoom", "btn-wb", "btn-clip", "btn-frame", "btn-auto", "btn-select"];

// ---------------------------------------------------------------- show, load

async function toggleLibrary(on = !lib.on) {
  wireLibrary();
  if (on === lib.on) return;
  // One step for Back, not one for the task and one for the folder loaded.
  return navQuiet(() => showLibraryTask(on));
}

async function showLibraryTask(on) {
  if (on && ui.crop.on) await exitCrop(true);
  if (on) {
    exitMasks();
    exitSpots();
  }
  if (!on) setLibraryView("grid");
  lib.on = on;
  secondRefresh();
  // The library is only about organising: the editor's top bar goes, and
  // its name and task switcher come into the library's own bar.
  const tasks = $("task-bar");
  const brand = document.querySelector(".brand");
  if (on) $("lib-task-slot").append(brand, tasks);
  else {
    document.querySelector(".topbar").prepend(brand);
    brand.after(tasks);
  }
  $("workspace").hidden = on;
  $("library").hidden = !on;
  document.body.classList.toggle("library-mode", on);
  renderTasks();
  $("btn-library")?.classList.toggle("active", on);
  for (const id of VIEWER_BUTTONS) $(id).disabled = on || !ui.info;
  $("btn-export").disabled = !on && !ui.info;
  if (on) {
    boxTip($("lib-search"));
    const dir = ui.info ? dirOf(ui.info.path) : lib.dir;
    if (!lib.collection && dir && ((dir !== lib.dir && !lib.more.includes(dir)) || !lib.photos.length)) await loadLibrary(dir);
    else renderLibrary();
    // The open photo may have been edited since: its mark and thumbnail.
    const open = ui.info && libPhoto(ui.info.path);
    if (open) {
      const edited = Object.keys(ui.settings).length > 0;
      if (edited || open.edited) refreshThumb(open.path);
      photoChanged(open.path, { edited });
    }
    if (ui.info && libPhoto(ui.info.path)) {
      if (!lib.selected.size) select(ui.info.path, "only");
      revealPhoto(ui.info.path, "center");
    }
    $("library-grid").focus({ preventScroll: true });
  } else {
    requestPreview(false);
    if (ui.info) loadInfo();
  }
}

// The folders shown with each folder last time, kept between runs.
const SAVED_MORE = "amb.lib.more";

function savedMore(dir) {
  return store.get(SAVED_MORE, {})[dir] ?? [];
}

function saveMore(dir, more) {
  const all = store.get(SAVED_MORE, {});
  delete all[dir];
  if (more.length) all[dir] = more;
  // The most recent few dozen folders.
  const keys = Object.keys(all);
  for (const k of keys.slice(0, Math.max(0, keys.length - 40))) delete all[k];
  store.set(SAVED_MORE, all);
}

// Show a folder; `more` folders are shown with it (kept on a reload of the
// same folder, and the ones shown with it last time otherwise, unless given).
// One at a time, so a quick second change (or Back) can't land before the
// first has finished.
function loadLibrary(dir, more) {
  lib.loadChain = lib.loadChain.then(() => loadLibraryNow(dir, more), () => loadLibraryNow(dir, more));
  return lib.loadChain;
}

// While a folder is read the library says so, in place of its "Choose
// folder" prompt (which would only start another read).
function showReading(dir) {
  lib.reading = dir;
  $("library-reading").hidden = !dir;
  $("library-reading-dir").textContent = dir ?? "";
  if (dir) $("library-empty").hidden = true;
}

async function loadLibraryNow(dir, more = dir === lib.dir ? lib.more : savedMore(dir)) {
  // A reload of the folder shown (a file changed, a filter) keeps its grid.
  if (dir !== lib.dir || !lib.photos.length) showReading(dir);
  lib.dir = dir;
  lib.more = more.filter((d) => d !== dir);
  if (dir) saveMore(dir, lib.more);
  lib.collection = null;
  lib.smart = null;
  lib.lightroom = null;
  const folder = $("library-folder");
  folder.textContent = dir ?? "";
  folder.title = [dir, ...lib.more].filter(Boolean).join("\n");
  $("lib-drop-folders").hidden = !lib.more.length;
  $("lib-drop-folders").textContent = t("{n} more ×", { n: lib.more.length });
  $("library-count").textContent = t("Reading the folder…");
  try {
    lib.photos = await invoke("library_list", { dir, more: lib.more, subfolders: $("lib-subfolders").checked });
  } catch (e) {
    lib.photos = [];
    toast(t("Couldn't read the folder: {error}", { error: e }), true);
  } finally {
    showReading(null);
  }
  const keep = new Set(lib.photos.map((p) => p.path));
  lib.selected = new Set([...lib.selected].filter((p) => keep.has(p)));
  renderLibrary();
  renderSubfolders();
  renderFolderTree();
  watchShownFolders();
  if (typeof renderCollectionControls === "function") renderCollectionControls();
}

async function chooseLibraryFolder() {
  const dir = await invoke("library_pick_folder");
  if (!dir) return;
  lib.selected.clear();
  await loadLibrary(dir);
}

// Show another folder alongside the ones shown.
async function addLibraryFolder() {
  const dir = await invoke("library_pick_folder");
  if (!dir) return;
  if (!lib.dir || lib.collection) return loadLibrary(dir, []);
  if (dir !== lib.dir && !lib.more.includes(dir)) await loadLibrary(lib.dir, [...lib.more, dir]);
}

// ---------------------------------------------------------------- selection

// how: "only" (a plain click), "toggle" (Ctrl/Cmd), "range" (Shift).
function select(path, how = "only") {
  pickPath(lib, lib.shown.map((p) => p.path), path, how);
  lib.focus = path;
  renderSelection();
}

function librarySelectAll() {
  lib.selected = new Set(lib.shown.map((p) => p.path));
  renderSelection();
}

function librarySelectNone() {
  lib.selected.clear();
  renderSelection();
}

function renderSelection() {
  for (const [path, cell] of lib.cells) {
    cell.classList.toggle("selected", lib.selected.has(path));
    cell.classList.toggle("focus", path === lib.focus);
  }
  renderCounts();
  renderPanel();
  secondRefresh();
}

// Arrow keys move through the grid (Shift extends the selection).
function moveFocus(key, extend) {
  const order = lib.shown.map((p) => p.path);
  if (!order.length) return;
  const { cols } = gridMetrics();
  const at = Math.max(0, order.indexOf(lib.focus));
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[key];
  const next = order[Math.min(order.length - 1, Math.max(0, at + step))];
  // Shift+arrow back towards the anchor shrinks: the old range goes first.
  const from = order.indexOf(lib.anchor);
  if (extend && from >= 0) for (const p of order.slice(Math.min(from, at), Math.max(from, at) + 1)) lib.selected.delete(p);
  select(next, extend ? "range" : "only");
  revealPhoto(next);
}

// ---------------------------------------------------------------- the panel: rate, label, keywords

function renderPanel() {
  // In compare the panel is about the active photo.
  const sel = libraryTargets();
  const n = sel.length;
  const active = cullOn();
  $("lib-sel-count").textContent = active ? (sel[0] ? t("{name} (active)", { name: sel[0].name }) : t("No active photo"))
    : n ? t("{photos} selected", { photos: plural(n, "photo") }) : t("Nothing selected");
  $("lib-hint").textContent = active
    ? t("Changes go to the active photo (the framed one). Click a photo to make it active; G or Esc goes back to the grid.")
    : t("Click to select, Shift for a range, Ctrl (⌘) for more. Changes go to every selected photo's .xmp at once.");
  // What can't be done for this selection is left out rather than greyed.
  for (const el of $("library-panel").querySelectorAll("[data-needs]")) {
    const need = el.dataset.needs;
    el.classList.toggle("needs-off", need === "one" ? n !== 1 : need === "many" ? n < 2
      : need === "paste" ? !lib.copied || !sel.some((p) => p.path !== lib.copied) : n === 0);
  }
  $("library-panel").classList.toggle("empty", !n && !active);
  $("lib-hint").hidden = Boolean(n) && !active;
  // What the selection has in common.
  const same = (f) => (n && sel.every((p) => f(p) === f(sel[0])) ? f(sel[0]) : undefined);
  const rating = same((p) => p.rating ?? 0);
  for (const b of $("lib-rating").querySelectorAll("button[data-stars]")) {
    b.classList.toggle("on", rating !== undefined && Number(b.dataset.stars) <= rating);
    b.classList.toggle("mixed", n > 1 && rating === undefined);
  }
  const label = same((p) => p.label ?? null);
  for (const b of $("lib-labels").querySelectorAll("button")) b.classList.toggle("on", label !== undefined && b.dataset.label === label);
  const flag = same((p) => p.flag ?? "");
  for (const b of $("lib-flags").querySelectorAll("button")) b.classList.toggle("on", flag !== undefined && b.dataset.flag === flag);
  // Keywords: on all of them (× removes), or on some (+ adds to the rest).
  const counts = new Map();
  for (const p of sel) for (const k of p.keywords) {
    const key = k.toLowerCase();
    counts.set(key, { name: counts.get(key)?.name ?? k, n: (counts.get(key)?.n ?? 0) + 1 });
  }
  const chips = $("lib-keywords");
  chips.replaceChildren(...[...counts.values()].sort((a, b) => b.n - a.n || a.name.localeCompare(b.name)).map(({ name, n: count }) => {
    const all = count === n;
    const chip = el("span", { class: `tag-chip${all ? "" : " partial"}`, translate: "no", title: all ? t("On every selected photo") : t("On {n} of {total}", { n: count, total: n }) }, name);
    if (!all) {
      const add = el("button", { type: "button", title: t("Add \"{name}\" to all {n}", { name, n }) }, "+");
      add.addEventListener("click", () => libraryChange({ add_keywords: [name] }));
      chip.append(add);
    }
    const x = el("button", { type: "button", title: t("Remove \"{name}\" from the selection", { name }) }, "×");
    x.addEventListener("click", () => libraryChange({ remove_keywords: [name] }));
    chip.append(x);
    return chip;
  }));
  $("lib-tag-input").disabled = n === 0;
  // Recent keywords not on every selected photo yet: one click adds.
  const recent = n ? infoState.recent.filter((k) => counts.get(k.toLowerCase())?.n !== n).slice(0, 12) : [];
  $("lib-tag-recent").replaceChildren(...recent.map((k) => {
    const b = el("button", { type: "button", class: "tag-recent", translate: "no", title: t("Add \"{name}\" to the {n} selected", { name: k, n }) }, `+ ${k}`);
    b.addEventListener("click", () => libraryChange({ add_keywords: [k] }));
    return b;
  }));
  renderPlaceField(sel);
  // Title and the like: the shared text, or empty with "(mixed)".
  for (const f of $("lib-meta").querySelectorAll("[data-meta]")) {
    const v = same((p) => p[f.dataset.meta] ?? "");
    if (document.activeElement !== f) f.value = v ?? "";
    f.placeholder = n > 1 && v === undefined ? t("(mixed)") : "";
  }
  $("lib-tag-suggest").replaceChildren(...infoState.recent.slice(0, 60).map((k) => el("option", { value: k })));
  $("lib-copied").textContent = lib.copied ? t("Copied from {name}", { name: fileName(lib.copied) }) : "";
  $("lib-export").textContent = n > 1 ? t("Export {n} photos…", { n }) : t("Export…");
  $("lib-vcopy-delete").hidden = !(n && sel.every((p) => p.copy));
  $("lib-paste").textContent = n ? t("Paste settings to {n}…", { n: sel.filter((p) => p.path !== lib.copied).length }) : t("Paste settings…");
}

// Rate, label or keyword the whole selection.
async function libraryChange(change) {
  const paths = libraryTargets().map((p) => p.path);
  if (!paths.length) return;
  try {
    const updates = await setInfo(paths, change);
    for (const u of updates) {
      photoChanged(u.path, { rating: u.info.rating, label: u.info.label, keywords: u.info.keywords, flag: u.info.flag ?? null, stack: u.info.stack ?? null,
        title: u.info.title, caption: u.info.caption, creator: u.info.creator, copyright: u.info.copyright });
    }
    if (ui.info && paths.includes(ui.info.path)) loadInfo();
    // Keywords just used come first among the recent ones.
    for (const k of [...(change.add_keywords ?? [])].reverse()) {
      infoState.recent = [k, ...infoState.recent.filter((r) => r.toLowerCase() !== k.toLowerCase())];
    }
    const what = change.rating !== undefined ? (change.rating ? t("Rated {stars}", { stars: "★".repeat(change.rating) }) : t("Rating cleared"))
      : change.label !== undefined ? (change.label ? t("{label} label", { label: t(change.label) }) : t("Label removed"))
      : change.flag !== undefined ? t(FLAG_DONE[change.flag])
      : change.add_keywords || change.remove_keywords ? t("Keywords changed")
      : t("Saved");
    status(t("{what}: {photos}", { what, photos: plural(updates.length, "photo") }));
    applyViewKeepingCells();
  } catch (e) {
    showError(e);
  }
}

// After a change, the filter may hide photos: redraw only if the shown set changed.
function applyViewKeepingCells() {
  const before = lib.shown.map((p) => p.path).join("\n");
  applyView();
  if (lib.shown.map((p) => p.path).join("\n") !== before) renderLibrary();
  else renderSelection();
}

// Keys: in the library they act on the selection; in the editor on the open photo.
function rateKey(n) {
  if (lib.on) return advancing(libraryChange({ rating: n }));
  return ui.info ? advancing(setRating(n)) : false;
}

function labelKey(label) {
  if (lib.on) {
    const sel = libraryTargets();
    if (!sel.length) return false;
    return advancing(libraryChange({ label: sel.every((p) => p.label === label) ? "" : label }));
  }
  return ui.info ? advancing(setLabel(label)) : false;
}

function flagKey(flag) {
  if (lib.on) return libraryTargets().length ? advancing(libraryChange({ flag })) : false;
  return ui.info ? advancing(setFlag(flag)) : false;
}

// Auto-advance (Settings → General): after rating one photo from the
// keyboard, go to the next, to cull a card quickly. Not with several
// selected, nor in compare.
function autoAdvanceOn() {
  return store.text("amb.autoAdvance") === "1";
}

function advancing(change) {
  if (!autoAdvanceOn()) return change;
  let next = null;
  if (!lib.on) next = "editor";
  else if (!cullOn() && libraryTargets().length === 1) {
    // Chosen before the change: a filter may hide the photo just rated.
    const order = lib.shown.map((p) => p.path);
    next = order[order.indexOf(lib.focus) + 1] ?? null;
    // At once, not after the write: the change already holds its paths, and a
    // second key pressed meanwhile must land on this next photo.
    if (next) {
      select(next, "only");
      revealPhoto(next);
    }
    return change;
  }
  if (next === "editor") Promise.resolve(change).then(() => stepPhoto(1));
  return change;
}

function keywordsKey() {
  if (lib.on) return $("lib-tag-input").disabled ? false : $("lib-tag-input").focus();
  return ui.info ? $("tag-input").focus() : false;
}

function addLibraryTyped() {
  const input = $("lib-tag-input");
  const parts = input.value.split(",").map((k) => k.trim()).filter(Boolean);
  input.value = "";
  if (parts.length) libraryChange({ add_keywords: parts });
}

// ---------------------------------------------------------------- wiring

function wireLibrary() {
  lib.editedQueue = loadQueue(1, libLoadEdited);
  lib.queue = loadQueue(4, libLoadThumb, libDrainEdited);
  const advance = $("settings-auto-advance");
  advance.checked = autoAdvanceOn();
  advance.addEventListener("change", () => {
    store.setText("amb.autoAdvance", advance.checked ? "1" : "0");
  });
  if (lib.wired) return;
  lib.wired = true;
  tauri.event.listen("library-unread", (e) => toast(t("Couldn't read the folder: {error}", { error: e.payload }), true));
  wireBrowse();
  wireDuplicates();
  wireCleanup();
  wireSafety();
  wireBatchExport();
  wireBursts();
  wireOrganise();
  wireKeywordTree();
  $("lib-settings").addEventListener("click", () => $("btn-settings").click());
  // Title, caption, creator and copyright for the selection, when a field is left.
  $("lib-stack").addEventListener("click", stackSelection);
  $("lib-unstack").addEventListener("click", unstackSelection);
  $("lib-autostack").addEventListener("click", autoStack);
  wirePlaceField();
  wireMapPins();
  wirePlaceNames();
  wirePlacePicker();
  for (const f of $("lib-meta").querySelectorAll("[data-meta]")) {
    f.addEventListener("change", () => libraryChange({ [f.dataset.meta]: f.value.trim() }));
    f.addEventListener("keydown", (e) => e.stopPropagation());
  }
  const grid = $("library-grid");
  // Rows come and go as the grid scrolls or changes width.
  grid.addEventListener("scroll", () => requestAnimationFrame(() => renderRange()), { passive: true });
  // A frame later: a scroll bar coming or going changes the width again.
  new ResizeObserver(() => requestAnimationFrame(() => renderRange())).observe(grid);
  grid.addEventListener("click", (e) => {
    const cell = e.target.closest(".lib-cell");
    if (!cell) {
      if (e.target === grid) librarySelectNone();
      return;
    }
    if (cell.dataset.dir) return loadLibrary(cell.dataset.dir, []);
    select(cell.dataset.path, e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "only");
  });
  // Press and drag the grid up and down, as on a touch screen.
  dragToScroll(grid, "y", () => cull.view === "grid");
  // Shift-click selects photos, not text.
  grid.addEventListener("mousedown", (e) => {
    if (e.shiftKey || e.detail > 1) e.preventDefault();
  });
  // Right-click a photo: copy it, its path, find it, open it, export.
  grid.addEventListener("contextmenu", (e) => {
    const cell = e.target.closest(".lib-cell");
    if (!cell || cell.dataset.dir) return;
    const path = cell.dataset.path;
    if (!lib.selected.has(path)) select(path, "only");
    const sel = selectedPhotos();
    contextMenu(e, [
      [t("Copy image"), () => copyImage(path)],
      [sel.length > 1 ? t("Copy {n} file paths", { n: sel.length }) : t("Copy file path"), () => copyPath(sel.map((p) => p.path))],
      [t("Show in folder"), () => invoke("reveal_file", { path }).catch(showError)],
      [t("Open in the editor"), () => libraryOpen(path)],
      [t("Find similar photos"), () => smartSearch(path)],
      null,
      [sel.length > 1 ? t("Apply a preset to {n} photos…", { n: sel.length }) : t("Apply a preset…"), () => presetsOnPhotos(sel.map((p) => p.path))],
      lib.copied ? [sel.length > 1 ? t("Paste settings onto {n} photos…", { n: sel.length }) : t("Paste settings…"), () => libraryPasteSettings()] : false,
      [sel.length > 1 ? t("Export {n} photos…", { n: sel.length }) : t("Export…"), () => libraryExport()],
    ].filter((x) => x !== false));
  });
  grid.addEventListener("dblclick", (e) => {
    const cell = e.target.closest(".lib-cell");
    if (cell?.dataset.path) libraryOpen(cell.dataset.path);
  });
  document.addEventListener("keydown", (e) => {
    if (!lib.on || document.querySelector("dialog[open]") || e.target.matches("input, select, textarea")) return;
    if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      if (cullOn()) cullArrow(e.key);
      else moveFocus(e.key, e.shiftKey);
    }
  }, true);
  for (const b of $("lib-flags").querySelectorAll("button")) b.addEventListener("click", () => libraryChange({ flag: b.dataset.flag }));
  for (const id of ["lib-filter-rating", "lib-filter-label", "lib-filter-flag", "lib-filter-edited", "lib-filter-file", "lib-sort", "lib-reverse"]) $(id).addEventListener("change", renderLibrary);
  let searchTimer;
  $("lib-search").addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(renderLibrary, 150);
  });
  $("lib-choose").addEventListener("click", chooseLibraryFolder);
  $("lib-choose-empty").addEventListener("click", chooseLibraryFolder);
  $("lib-reload").addEventListener("click", reloadLibraryView);
  $("lib-import").addEventListener("click", () => importFlow());
  $("lib-lrcat").addEventListener("click", () => lrcatFlow());
  $("lib-add-folder").addEventListener("click", () => addLibraryFolder());
  $("lib-drop-folders").addEventListener("click", () => loadLibrary(lib.dir, []));
  for (const b of $("lib-rating").querySelectorAll("button[data-stars]")) {
    b.addEventListener("click", () => libraryChange({ rating: Number(b.dataset.stars) }));
  }
  $("lib-rating-clear").addEventListener("click", () => libraryChange({ rating: 0 }));
  for (const l of LABELS) {
    const at = LABELS.indexOf(l);
    const b = el("button", { type: "button", title: at < 4 ? t("{label} label ({key})", { label: t(l), key: 6 + at }) : t("{label} label", { label: t(l) }) });
    b.dataset.label = l;
    b.style.setProperty("--swatch", LABEL_COLOURS[l]);
    b.addEventListener("click", () => labelKey(l));
    $("lib-labels").append(b);
  }
  $("lib-label-clear").addEventListener("click", () => libraryChange({ label: "" }));
  const input = $("lib-tag-input");
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === ",") {
      e.preventDefault();
      addLibraryTyped();
    } else if (e.key === "Escape") {
      input.value = "";
      input.blur();
    }
  });
  input.addEventListener("input", (e) => {
    if (e.inputType === "insertReplacementText" || (!e.inputType && infoState.recent.includes(input.value))) addLibraryTyped();
  });
  $("lib-open").addEventListener("click", libraryOpenFocused);
  $("lib-copy").addEventListener("click", libraryCopySettings);
  $("lib-paste").addEventListener("click", libraryPasteSettings);
  $("lib-negative-sync").addEventListener("click", () => syncNegativeRoll());
  $("lib-contact").addEventListener("click", () => contactSheetFlow());
  $("lib-convert").addEventListener("click", () => convertRawsFlow());
  tauri.event.listen("convert-progress", (e) => {
    const [done, total] = e.payload;
    status(t("Converting: {done} of {total}…", { done, total }), true);
  });
  $("lib-smart").addEventListener("click", () => smartSearch());
  $("lib-smart-chip").addEventListener("click", clearSmartSearch);
  $("lib-search").addEventListener("keydown", (e) => {
    // Typing filters by name and keywords as you go; Enter searches what is in the photos.
    if (e.key === "Enter") smartSearch();
  });
  tauri.event.listen("smart-progress", (e) => {
    const [done, total] = e.payload;
    status(t("Indexing photos for smart search (once): {done} of {total}…", { done, total }), true);
  });
  $("lib-plugin").addEventListener("click", () => pluginsFlow().catch(showError));
  $("lib-vcopy").addEventListener("click", virtualCopyKey);
  $("lib-vcopy-delete").addEventListener("click", libraryDeleteCopies);
  $("lib-export").addEventListener("click", () => libraryExport());
  $("lib-collage").addEventListener("click", libraryCollage);
  $("lib-hdr").addEventListener("click", libraryMergeHdr);
  $("lib-pano").addEventListener("click", libraryMergePano);
  $("lib-focus").addEventListener("click", libraryMergeFocus);
  wireLibraryZoom();
  wireCull();
  wireCollections();
}
