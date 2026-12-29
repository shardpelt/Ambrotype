// SPDX-License-Identifier: GPL-3.0-or-later
// The filmstrip: the other photos in the open photo's folder, under the photo.
// Click one, or use ← →, to open it; edits to the photo you leave are saved
// to its sidecar first (src/commands/photo.rs `open_photo`). Thumbnails are the
// previews cameras embed (src/folder.rs), then, for photos with edits, a render
// of the edit (cached until the sidecar changes); the open photo's own cell
// shows its current edit. Ctrl- (⌘-) and Shift-click select photos instead of
// opening one; right-click then applies a preset, pastes settings, exports or
// converts them all, or runs a plugin on them.
"use strict";

// Edited previews kept (about 20 KB each); the oldest are let go.
const STRIP_EDITED_KEPT = 200;

const strip = {
  dir: null,
  photos: [],          // [{ path, name, rating, edited }]
  cells: new Map(),    // path -> cell element
  edited: new Map(),   // path -> data URL of its last edited preview (this session)
  queue: null,         // loadQueue: camera previews, three at a time
  editedQueue: null,   // loadQueue: renders of edits, one at a time, after the previews
  waiting: [],         // edited photos whose render comes once the previews are done
  row: null,           // the photoRow (core/photo-row.js), made by wireFilmstrip
  current: null,       // the open photo's path in the strip
  hidden: false,
  selected: new Set(), // paths picked with Ctrl- or Shift-click
  anchor: null,        // where a Shift-click range starts
  loading: 0,          // counts loadFolder calls: only the newest answer is kept
};

const stripIndex = {};
const stripPhoto = (path) => photoByPath(stripIndex, strip.photos, path);
const stripSelected = () => strip.photos.filter((p) => strip.selected.has(p.path));

// Ctrl-click toggles a photo, Shift-click picks the range from where the last
// range started (or the open photo); the open photo joins a new selection.
function stripSelect(path, how) {
  if (!strip.selected.size && ui.info?.path && path !== ui.info.path) strip.selected.add(ui.info.path);
  pickPath(strip, strip.photos.map((p) => p.path), path, how, ui.info?.path);
  markSelected();
}

function stripClearSelection() {
  strip.selected.clear();
  strip.anchor = null;
  markSelected();
}

function markSelected() {
  stripMark();
  const n = strip.selected.size;
  $("filmstrip-count").textContent = n ? t("{n} selected", { n }) : strip.photos.length ? t("{n} photos", { n: strip.photos.length }) : "";
}

// Right-click a filmstrip photo: actions for the selection (or that photo).
function stripMenu(e, p) {
  e.preventDefault();
  if (!strip.selected.has(p.path)) {
    pickPath(strip, strip.photos.map((x) => x.path), p.path, "only");
    markSelected();
  }
  const paths = stripSelected().map((x) => x.path);
  const n = paths.length;
  const many = (one, more) => (n > 1 ? t(more, { n }) : t(one));
  contextMenu(e, [
    p.path !== ui.info?.path && [t("Open"), () => openPath(p.path)],
    [many(tKey("Apply a preset…"), tKey("Apply a preset to {n} photos…")), () => presetsOnPhotos(paths)],
    lib.copied && [many(tKey("Paste settings…"), tKey("Paste settings onto {n} photos…")), () => libraryPasteSettings()],
    [many(tKey("Export…"), tKey("Export {n} photos…")), () => libraryExport()],
    [many(tKey("Convert to JPEG…"), tKey("Convert {n} raws to JPEGs…")), () => convertRawsFlow()],
    [many(tKey("Run a plugin…"), tKey("Run a plugin on {n} photos…")), () => stripPlugins(p, paths)],
    null,
    [t("Copy the open photo's settings"), () => libraryCopySettings()],
    n > 1 && [t("Clear the selection"), () => stripClearSelection()],
  ].filter((x) => x !== false && x !== undefined));
}

// One photo: open it, so effect plugins can add to it; several: a batch.
async function stripPlugins(p, paths) {
  if (paths.length > 1) return pluginsFlow(paths).catch(showError);
  if (p.path !== ui.info?.path && !(await openPath(p.path))) return;
  pluginsFlow().catch(showError);
}

function stripVisible() {
  return Boolean(ui.info) && !strip.hidden && ui.layout?.filmstrip !== false;
}

function applyStripVisibility() {
  $("filmstrip").hidden = !stripVisible();
}

// The library bar's "JPEG if there is one" holds here too: a raw shot
// with a JPEG is its JPEG in the filmstrip, so ← → go through the JPEGs.
async function stripPhotos(photos) {
  if (!$("lib-prefer-jpeg")?.checked) return photos;
  const raws = photos.filter((p) => p.copy == null && !RASTER_FILE.test(p.path)).map((p) => p.path);
  if (!raws.length) return photos;
  try {
    const twins = await invoke("library_twin_jpegs", { paths: raws });
    const stem = (path) => path.replace(/\.[^./\\]+$/, "").toLowerCase();
    const byStem = new Map(twins.map((t) => [stem(t.path), t]));
    return photos.map((p) => (p.copy == null && byStem.has(stem(p.path)) && !RASTER_FILE.test(p.path) ? byStem.get(stem(p.path)) : p));
  } catch (e) {
    console.warn("JPEG twins:", e);
    return photos;
  }
}

// The switch is in the library bar and the filmstrip bar, wired at start
// (not when the library first opens), and remembered on this computer.
function wirePreferJpeg() {
  const inLib = $("lib-prefer-jpeg");
  const inStrip = $("strip-prefer-jpeg");
  let on = false;
  on = store.text("amb.preferJpeg") === "1";
  inLib.checked = inStrip.checked = on;
  const changed = (from) => {
    inLib.checked = inStrip.checked = from.checked;
    store.setText("amb.preferJpeg", from.checked ? "1" : "0");
    if (libraryOn()) renderLibrary();
    if (ui.info?.path) stripFollowJpeg(ui.info.path).catch(showError);
  };
  inLib.addEventListener("change", () => changed(inLib));
  inStrip.addEventListener("change", () => changed(inStrip));
}

// The open photo follows the switch, as an export is of the open photo: the
// strip marked the JPEG while its raw stayed open, and was exported.
async function stripFollowJpeg(open) {
  await loadFolder(open, true);
  if (libraryOn() || ui.info?.path !== open) return;
  const twin = strip.photos[stripIndexOf(open)];
  if (twin && twin.path !== open) await openPath(twin.path);
}

document.addEventListener("DOMContentLoaded", wirePreferJpeg);

// Selected photos that are no longer in the folder (the row shows only a window of it).
function stripPruneSelected() {
  const known = new Set(strip.photos.map((p) => p.path));
  for (const path of strip.selected) if (!known.has(path)) strip.selected.delete(path);
}

async function loadFolder(path, force = false) {
  const dir = dirOf(path);
  if (!force && dir === strip.dir && strip.photos.some((p) => p.path === path)) return markCurrent();
  if (dir !== strip.dir) strip.edited.clear();
  strip.dir = dir;
  const seq = ++strip.loading;
  try {
    const photos = await stripPhotos(await invoke("folder_photos", { path }));
    if (seq !== strip.loading) return;
    strip.photos = photos;
  } catch (e) {
    if (seq !== strip.loading) return;
    strip.photos = [];
    toast(t("Couldn't list the folder: {why}", { why: e }), true);
  }
  renderStrip();
  watchShownFolders();
}

// Watch the folders on screen, so photos added or removed outside the app
// (a card copy, another program) show up without ↻.
function watchShownFolders() {
  const dirs = new Set([strip.dir, ...(lib.collection || lib.smart ? [] : [lib.dir, ...(lib.more ?? [])])].filter(Boolean));
  invoke("watch_folders", { dirs: [...dirs], recursive: $("lib-subfolders").checked }).catch(() => {});
}

async function folderChanged() {
  if (libraryOn() && lib.dir && !lib.collection && !lib.smart) await loadLibrary(lib.dir);
  if (ui.info?.path) await loadFolder(ui.info.path, true);
}

function starText(n) {
  return n ? "★".repeat(n) : "";
}

// Settings → General: a filmstrip photo's stars can be clicked to rate it
// (hovering shows the missing ones in grey); on unless turned off.
function stripStarsClickable() {
  return store.text("amb.stripStars") !== "0";
}

function renderStars(box, rating) {
  const n = rating ?? 0;
  box.classList.toggle("editable", stripStarsClickable());
  if (!stripStarsClickable()) {
    box.textContent = starText(n);
    return;
  }
  box.replaceChildren(...[1, 2, 3, 4, 5].map((k) => {
    const s = el("span", { title: plural(k, "star") }, "★");
    s.dataset.stars = k;
    s.classList.toggle("on", k <= n);
    return s;
  }));
}

// A star on a filmstrip photo: that rating (the same one again clears it).
async function rateFromStrip(p, k) {
  const rating = (p.rating ?? 0) === k ? 0 : k;
  if (p.path === ui.info?.path) return setRating(rating);
  try {
    const [u] = await setInfo([p.path], { rating });
    photoChanged(p.path, { rating: u?.info.rating ?? (rating || null) });
    status(rating ? t("Rated {name} {stars}", { name: p.name, stars: "★".repeat(rating) }) : t("Rating cleared: {name}", { name: p.name }));
  } catch (e) {
    showError(e);
  }
}

// One photo's cell: preview, flag, stars, label, "edited" dot and name.
function stripCell(p) {
  const stars = el("span", { class: "film-stars" });
  renderStars(stars, p.rating);
  stars.addEventListener("click", (e) => {
    const k = Number(e.target.dataset?.stars);
    if (!k) return;
    e.stopPropagation();
    rateFromStrip(p, k);
  });
  const label = el("span", { class: "film-label", hidden: !p.label, title: p.label ? t("{colour} label", { colour: t(p.label) }) : "" });
  if (p.label) label.style.background = (Object.hasOwn(LABEL_COLOURS, p.label) ? LABEL_COLOURS[p.label] : "var(--muted)");
  const flag = el("span", { class: "film-flag" });
  showFlag(flag, p.flag);
  const img = el("img", { alt: "", draggable: "false" });
  if (strip.edited.has(p.path)) img.src = strip.edited.get(p.path);
  const cell = el("button", { type: "button", class: "film-cell", title: p.name },
    img,
    el("span", { class: "film-meta" }, flag, stars, label, el("span", { class: "film-edited", title: t("Has edits"), hidden: !p.edited })),
    el("span", { class: "film-name", translate: "no" }, p.name));
  cell.classList.toggle("rejected", p.flag === "reject");
  return cell;
}

// A click on a photo opens it (the selection ends); one that won't open is marked.
async function stripOpen(p) {
  if (strip.selected.size) stripClearSelection();
  if (p.path === (ui.wanted ?? ui.info?.path)) return;
  if ((await openPath(p.path)) === false) {
    p.broken = true;
    strip.cells.get(p.path)?.classList.add("broken");
  }
}

function renderStrip() {
  strip.queue.clear();
  strip.editedQueue.clear();
  strip.waiting = [];
  strip.row.set(strip.photos);
  // A new folder starts with nothing selected.
  stripPruneSelected();
  markSelected();
  markCurrent();
}

// At most three thumbnails at a time, nearest first.
function queueThumb(path) {
  strip.queue.add(path);
}

// A photo was turned: fetch its thumbnail again.
function stripTurned(path) {
  if (!strip.cells.has(path)) return;
  strip.edited.delete(path);
  strip.queue.front([path]);
}

function stripLoadThumb(path) {
  const cell = strip.cells.get(path);
  if (!cell || strip.edited.has(path)) return;
  return invoke("thumbnail", { path })
    .then((buf) => {
      const img = cell.querySelector("img");
      if (strip.edited.has(path) || strip.cells.get(path) !== cell) return; // the cell went while this came
      setPicture(img, URL.createObjectURL(new Blob([new Uint8Array(buf)], { type: "image/jpeg" })));
      if (stripPhoto(path)?.edited) strip.waiting.push(path);
    })
    .catch(() => cell.classList.add("no-thumb"));
}

// Renders of edits (slower: the raw is decoded) one at a time, after the previews.
function stripLoadEdited(path) {
  const cell = strip.cells.get(path);
  if (!cell || strip.edited.has(path) || path === ui.info?.path) return;
  return invoke("thumbnail", { path, edited: true })
    .then((buf) => {
      if (!strip.edited.has(path) && strip.cells.get(path) === cell) setPicture(cell.querySelector("img"), URL.createObjectURL(new Blob([new Uint8Array(buf)], { type: "image/jpeg" })));
    });
}

// Where the open photo is in the filmstrip: itself, or (a raw shown by its
// JPEG, or the other way round) its twin of the same name.
function stripIndexOf(path) {
  const i = strip.photos.findIndex((p) => p.path === path);
  if (i >= 0 || !path) return i;
  const stem = path.replace(/\.[^./\\]+$/, "").toLowerCase();
  return strip.photos.findIndex((p) => p.copy == null && p.path.replace(/\.[^./\\]+$/, "").toLowerCase() === stem);
}

// The row's "selected" and "current" classes, from the two sets of state.
function stripMark() {
  strip.current = strip.photos[stripIndexOf(ui.info?.path)]?.path;
  strip.row.mark();
}

function markCurrent() {
  stripMark();
  if (strip.current) strip.row.reveal(strip.current);
  const i = stripIndexOf(strip.current);
  $("filmstrip-pos").textContent = i >= 0 ? `${i + 1} / ${strip.photos.length}` : "";
}

// The open photo's cell shows its edit: a small copy of each finished preview.
function stripShowPreview(img) {
  const path = ui.info?.path;
  const cell = path && strip.cells.get(path);
  if (!cell || !img.naturalWidth) return;
  const k = 256 / Math.max(img.naturalWidth, img.naturalHeight);
  const c = el("canvas");
  c.width = Math.max(1, Math.round(img.naturalWidth * k));
  c.height = Math.max(1, Math.round(img.naturalHeight * k));
  c.getContext("2d").drawImage(img, 0, 0, c.width, c.height);
  const url = c.toDataURL("image/jpeg", 0.8);
  strip.edited.delete(path);
  strip.edited.set(path, url);
  if (strip.edited.size > STRIP_EDITED_KEPT) strip.edited.delete(strip.edited.keys().next().value);
  setPicture(cell.querySelector("img"), url);
}

// The strip's copy of a photo and its cell's marks, after a change (the
// "photo-changed" event).
function stripUpdate(path, { rating, label, edited, keywords, flag, gps } = {}) {
  const p = stripPhoto(path);
  const cell = p && strip.cells.get(p.path);
  if (!cell) return;
  if (rating !== undefined) {
    p.rating = rating;
    renderStars(cell.querySelector(".film-stars"), rating);
  }
  if (label !== undefined) {
    p.label = label;
    const mark = cell.querySelector(".film-label");
    mark.hidden = !label;
    mark.style.background = label ? (Object.hasOwn(LABEL_COLOURS, label) ? LABEL_COLOURS[label] : "var(--muted)") : "";
  }
  if (edited !== undefined) {
    p.edited = edited;
    cell.querySelector(".film-edited").hidden = !edited;
  }
  if (keywords !== undefined) p.keywords = keywords;
  if (gps !== undefined) p.gps = gps;
  if (flag !== undefined) {
    p.flag = flag;
    showFlag(cell.querySelector(".film-flag"), flag);
    cell.classList.toggle("rejected", flag === "reject");
  }
}

// Files that wouldn't open are skipped (and marked) when stepping.
async function stepPhoto(delta) {
  if (strip.stepping) return;
  strip.stepping = true;
  try {
    let i = stripIndexOf(ui.info?.path);
    if (i < 0) return;
    for (i += delta; i >= 0 && i < strip.photos.length; i += delta) {
      const p = strip.photos[i];
      if (p.broken) continue;
      if ((await openPath(p.path)) !== false) return;
      p.broken = true;
      strip.cells.get(p.path)?.classList.add("broken");
    }
  } finally {
    strip.stepping = false;
  }
}

function toggleFilmstrip() {
  strip.hidden = !strip.hidden;
  applyStripVisibility();
  if (stripVisible()) markCurrent();
  requestPreview(false);
}

function wireFilmstrip() {
  const pref = $("settings-strip-stars");
  pref.checked = stripStarsClickable();
  pref.addEventListener("change", () => {
    store.setText("amb.stripStars", pref.checked ? "1" : "0");
    for (const p of strip.photos) {
      const el = strip.cells.get(p.path)?.querySelector(".film-stars");
      if (el) renderStars(el, p.rating);
    }
  });
  strip.editedQueue = loadQueue(1, stripLoadEdited);
  strip.queue = loadQueue(3, stripLoadThumb, () => {
    for (const path of strip.waiting.splice(0)) strip.editedQueue.add(path);
  });
  strip.row = photoRow($("filmstrip-list"), {
    cell: stripCell,
    thumb: (p) => { if (!strip.edited.has(p.path)) queueThumb(p.path); },
    open: stripOpen,
    select: (p, how) => stripSelect(p.path, how),
    isSelected: (p) => strip.selected.has(p.path),
    isCurrent: (p) => p.path === strip.current,
    menu: stripMenu,
    ownsPictures: true,
  });
  strip.cells = strip.row.cells;
  document.addEventListener("photo-changed", (e) => stripUpdate(e.detail.path, e.detail.changes));
  $("strip-pair").addEventListener("click", () => cullComparePair().catch(showError));
  $("filmstrip-prev").addEventListener("click", () => stepPhoto(-1));
  $("filmstrip-next").addEventListener("click", () => stepPhoto(1));
  $("preview").addEventListener("load", () => {
    if (!ui.preview.draft && !ui.preview.uncropped && !ui.before && !ui.zoom.on && !ui.clipping && !ui.preview.overlay) stripShowPreview($("preview"));
  });
}
