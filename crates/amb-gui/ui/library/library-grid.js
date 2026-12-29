// SPDX-License-Identifier: GPL-3.0-or-later
// The library's grid: filtering and sorting the photos, drawing the tiles,
// and loading their thumbnails. Split out of library.js.
"use strict";

// ---------------------------------------------------------------- filter, sort, grid

// Image files a camera writes besides its raws (a DNG counts as a raw).
const RASTER_FILE = /\.(jpe?g|png|tiff?|webp|heic|heif|avif|jxl|gif|bmp)$/i;

// Raws and their JPEG twins are one photo in the lists, shown as the raw.
// JPEG only shows the twins instead, and "JPEG if there is one" shows each
// raw's twin in its place; the twins are asked for once per listing. A
// virtual copy (IMG.copy-2.xmp, photo.jpg.copy-2.xmp) goes with its photo.
function photosOfFileKind(kind, preferJpeg = false) {
  if (kind === "raw") return lib.photos.filter((p) => !libIsRaster(p));
  if (kind !== "jpeg" && !preferJpeg) return lib.photos;
  loadTwins();
  if (kind === "jpeg") return [...lib.photos.filter(libIsRaster), ...lib.twins.photos];
  return lib.photos.map((p) => lib.twins.byRaw.get(p.path) ?? p);
}

const libIsRaster = (p) => RASTER_FILE.test(p.path.replace(/\.copy-\d+\.xmp$/i, ""));

// The listing's JPEG twins into lib.twins; done when the promise is.
function loadTwins() {
  if (lib.twins?.of === lib.photos) return lib.twins.ready;
  const of = lib.photos;
  lib.twins = { of, photos: [], byRaw: new Map(), ready: Promise.resolve() };
  const raws = of.filter((p) => p.copy == null && !libIsRaster(p)).map((p) => p.path);
  if (raws.length) {
    lib.twins.ready = invoke("library_twin_jpegs", { paths: raws }).then((photos) => {
      if (lib.twins?.of !== of) return;
      // Each twin by its raw: the same folder and name.
      const stem = (path) => path.replace(/\.[^./\\]+$/, "").toLowerCase();
      const twinOf = new Map(photos.map((t) => [stem(t.path), t]));
      lib.twins.photos = photos;
      for (const r of raws) if (twinOf.has(stem(r))) lib.twins.byRaw.set(r, twinOf.get(stem(r)));
      renderLibrary();
    }).catch((e) => console.warn("JPEG twins:", e));
  }
  return lib.twins.ready;
}

function applyView() {
  const f = {
    rating: $("lib-filter-rating").value,
    label: $("lib-filter-label").value,
    flag: $("lib-filter-flag").value,
    edited: $("lib-filter-edited").value,
    text: $("lib-search").value.trim().toLowerCase(),
  };
  const aliasNames = f.text ? kwtAliasNames(f.text) : new Set();
  let shown = photosOfFileKind($("lib-filter-file").value, $("lib-prefer-jpeg").checked).filter((p) => {
    if (f.rating === "unrated" ? p.rating : (p.rating ?? 0) < Number(f.rating)) return false;
    if (f.label === "none" ? p.label : f.label !== "all" && p.label !== f.label) return false;
    if (f.flag === "unflagged" ? p.flag : f.flag === "kept" ? p.flag === "reject" : f.flag !== "all" && p.flag !== f.flag) return false;
    if (f.edited === "edited" && !p.edited) return false;
    if (f.edited === "unedited" && p.edited) return false;
    if (f.text && !lib.found && !kwtMatches(p, f.text, aliasNames)) return false;
    return true;
  });
  // A smart search shows its finds, best first.
  // ...for the photos it searched: another folder or collection drops it.
  if (lib.found && lib.found.of !== lib.photos) {
    lib.found = null;
    $("lib-smart-chip").hidden = true;
  }
  if (lib.found) {
    const rank = lib.found.rank;
    shown = shown.filter((p) => rank.has(p.path)).sort((a, b) => rank.get(a.path) - rank.get(b.path));
  }
  lib.beforeDate = shown;
  if (lib.date) shown = shown.filter((p) => p.captured?.startsWith(lib.date));
  lib.beforePick = shown;
  if (lib.pick) shown = shown.filter(lib.pick.test);
  const sort = $("lib-sort").value;
  // In the listing's order; a JPEG twin (not in it) by its name.
  const at = new Map(lib.photos.map((p, i) => [p, i]));
  const twins = $("lib-filter-file").value === "jpeg" || $("lib-prefer-jpeg").checked;
  const byName = twins
    ? (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })
    : (a, b) => at.get(a) - at.get(b);
  if (!lib.found) shown.sort(libSortCompare(sort, byName));
  if ($("lib-reverse").checked && !lib.found) shown.reverse();
  // A closed stack shows only its top photo (or its first one shown).
  lib.stackSizes = new Map();
  for (const p of lib.photos) if (p.stack) lib.stackSizes.set(p.stack.id, (lib.stackSizes.get(p.stack.id) ?? 0) + 1);
  const shownTop = new Map();
  for (const p of shown) {
    if (!p.stack || lib.expanded.has(p.stack.id)) continue;
    const have = shownTop.get(p.stack.id);
    if (!have || (p.stack.top && !have.stack.top)) shownTop.set(p.stack.id, p);
  }
  lib.shown = shown.filter((p) => !p.stack || lib.expanded.has(p.stack.id) || shownTop.get(p.stack.id) === p);
}

// How the bar's Sort orders two photos: `byName` breaks ties; what a photo
// doesn't know (no capture time, an unreadable file) comes last.
function libSortCompare(sort, byName) {
  const last = (key) => (a, b) => (a[key] ?? Infinity) - (b[key] ?? Infinity) || byName(a, b);
  const by = {
    // "YYYY-MM-DD HH:MM:SS" sorts as text; "~" is past every digit (localeCompare puts it first).
    captured: (a, b) => {
      const [x, y] = [a.captured ?? "~", b.captured ?? "~"];
      return (x < y ? -1 : x > y ? 1 : 0) || byName(a, b);
    },
    modified: last("modified"),
    size: last("size"),
    rating: (a, b) => (b.rating ?? 0) - (a.rating ?? 0) || byName(a, b),
    edited: (a, b) => Number(b.edited) - Number(a.edited) || byName(a, b),
  };
  return by[sort] ?? byName;
}

// Open or close a stack in the grid.
function toggleStack(id) {
  if (lib.expanded.has(id)) lib.expanded.delete(id);
  else lib.expanded.add(id);
  renderLibrary();
}

// Selected photos into one stack, the first (or the focused) on top.
async function stackSelection() {
  const sel = libraryTargets();
  if (sel.length < 2) return toast(t("Select two or more photos to stack."), true);
  const top = sel.find((p) => p.path === lib.focus) ?? sel[0];
  const id = `s${Date.now().toString(36)}`;
  await setStacks([[top.path], sel.filter((p) => p !== top).map((p) => p.path)], id);
  lib.expanded.delete(id);
  status(t("Stacked {n} photos", { n: sel.length }));
  renderLibrary();
}

// Take the selected photos out of their stacks (all of a closed stack).
async function unstackSelection() {
  const ids = new Set(libraryTargets().map((p) => p.stack?.id).filter(Boolean));
  if (!ids.size) return toast(t("None of the selected photos is in a stack."), true);
  const paths = lib.photos.filter((p) => p.stack && ids.has(p.stack.id)).map((p) => p.path);
  await setStacks([[], paths], "");
  status(t("Unstacked {n} photos", { n: paths.length }));
  renderLibrary();
}

// Write stacks: `[tops, rest]` path lists into stack `id` ("" for none).
// Throws on the first failure.
async function writeStacks([tops, rest], id) {
  for (const [paths, top] of [[tops, true], [rest, false]]) {
    if (!paths.length) continue;
    const updates = await setInfo(paths, { stack: { id, top: id ? top : false } });
    for (const u of updates) {
      const p = libPhoto(u.path);
      if (p) p.stack = u.info.stack ?? null;
    }
  }
}

async function setStacks(groups, id) {
  try {
    await writeStacks(groups, id);
  } catch (e) {
    showError(e);
  }
}

// How many photos or groups a bulk job sends between two progress lines.
const BULK_CHUNK = 200;

// Stack many groups, `[[tops, rest], id]` each. Stops at the first error and
// says how far it got, so a drive that went away isn't 30,000 toasts.
async function stackGroups(items) {
  for (const [done, [groups, id]] of items.entries()) {
    if (done % BULK_CHUNK === 0) status(t("{done} of {total}", { done: done.toLocaleString(), total: items.length.toLocaleString() }));
    try {
      await writeStacks(groups, id);
    } catch (e) {
      toast(t("Stacked {done} of {total}; stopped at {error}", { done: done.toLocaleString(), total: items.length.toLocaleString(), error: t(String(e)) }), true);
      return done;
    }
  }
  return items.length;
}

// Pick the first of each group and reject the rest, BULK_CHUNK photos at a
// time. True when all were written; on an error the count so far is shown.
async function flagPickReject(keep, rest) {
  const total = keep.length + rest.length;
  let done = 0;
  for (const [paths, flag] of [[keep, "pick"], [rest, "reject"]]) {
    for (let i = 0; i < paths.length; i += BULK_CHUNK) {
      status(t("{done} of {total}", { done: done.toLocaleString(), total: total.toLocaleString() }));
      try {
        const chunk = paths.slice(i, i + BULK_CHUNK);
        for (const u of await setInfo(chunk, { flag })) photoChanged(u.path, { flag: u.info.flag ?? null });
        done += chunk.length;
      } catch (e) {
        toast(t("Flagged {done} of {total}; stopped at {error}", { done: done.toLocaleString(), total: total.toLocaleString(), error: t(String(e)) }), true);
        return false;
      }
    }
  }
  return true;
}

// Stack the shown photos taken within `seconds` of the one before, by capture time.
async function autoStack() {
  const answer = await askName(t("Auto-stack by capture time"), t("Photos taken within this many seconds of the one before go into one stack (bursts, brackets). Photos already in a stack are left alone."), "5");
  const gap = Number(answer);
  if (answer === null || !(gap > 0)) return;
  const time = (p) => (p.captured ? Date.parse(p.captured.replace(" ", "T")) : NaN);
  const photos = lib.photos.filter((p) => !p.stack && !Number.isNaN(time(p))).sort((a, b) => time(a) - time(b));
  const groups = [];
  for (const p of photos) {
    const g = groups[groups.length - 1];
    if (g && time(p) - time(g[g.length - 1]) <= gap * 1000) g.push(p);
    else groups.push([p]);
  }
  const stacks = groups.filter((g) => g.length > 1);
  await stackGroups(stacks.map((g, i) => [[[g[0].path], g.slice(1).map((p) => p.path)], `s${Date.now().toString(36)}${i}`]));
  status(stacks.length ? t("Made {stacks} of {n} photos", { stacks: plural(stacks.length, "stack"), n: stacks.reduce((n, g) => n + g.length, 0) }) : t("No photos close enough in time to stack"));
  renderLibrary();
}

// The grid draws only the rows on screen and a few around them, between two
// spacers that stand in for the rest, so a folder of 100 000 photos scrolls
// like one of 100. Every cell is a square frame plus a caption, so a row's
// place follows from the column count.
const GRID_GAP = 10;
const GRID_PAD = 12;
const GRID_OVERSCAN = 4;

// The folders inside the one shown come first in the grid, as tiles (the
// folder above it as ".."); a click opens one.
async function renderSubfolders() {
  const dir = lib.dir;
  lib.dirs = [];
  renderRange(true);
  // Only for one folder on its own (not a collection, All photos or a search).
  if (!dir || lib.collection || lib.smart || lib.lightroom || lib.more.length) return;
  let subs = [];
  try {
    subs = await invoke("library_subfolders", { dir });
  } catch { /* none shown */ }
  if (lib.dir !== dir || lib.collection || lib.smart || lib.lightroom) return;
  const sep = dir.includes("\\") ? "\\" : "/";
  const trimmed = dir.replace(/[\\/]+$/, "");
  const parent = trimmed.includes(sep) ? trimmed.slice(0, trimmed.lastIndexOf(sep)) || sep : null;
  lib.dirs = [...(parent ? [{ path: parent, name: "..", up: true }] : []), ...subs];
  renderRange(true);
}

function makeDirCell(d) {
  const cell = el("div", { class: "lib-cell lib-dir" });
  cell.dataset.dir = d.path;
  cell.title = d.up ? t("Up to {path}", { path: d.path })
    : `${d.path}\n${d.folders ? t("{photos}, and folders: click to open", { photos: plural(d.photos, "photo") }) : t("{photos}: click to open", { photos: plural(d.photos, "photo") })}`;
  const frame = el("div", { class: "lib-frame" });
  frame.append(el("span", { class: "lib-dir-icon" }, d.up ? "↑" : "📁"));
  const meta = el("div", { class: "lib-meta" });
  if (!d.up) meta.append(el("span", { class: "lib-dir-count" }, `${plural(d.photos, "photo")}${d.folders ? " +" : ""}`));
  cell.append(frame, meta, el("div", { class: "lib-name", translate: d.up ? null : "no" }, d.up ? t(".. (up)") : d.name));
  return cell;
}

function renderLibrary() {
  applyView();
  // A folder or collection shown is a step for Back.
  navNote();
  if (lib.collection || lib.smart || lib.lightroom) lib.dirs = [];
  const grid = $("library-grid");
  lib.near?.stop();
  lib.queue.clear();
  lib.editedQueue.clear();
  lib.waiting = [];
  lib.cells.clear();
  lib.rangeKey = null;
  $("library-empty").hidden = Boolean(lib.dir || lib.collection || lib.reading);
  // Timeline, Map or a cull view has nothing to show over it either.
  if (!$("library-empty").hidden) $("library-view").hidden = true;
  else $("library-view").hidden = cull.view === "grid";
  // What just scrolled into view loads first: after a fast scroll the photos
  // passed on the way wait behind the ones on screen.
  let seen = [];
  lib.near = nearView(grid, "300px 0px", (cell) => seen.push(cell.dataset.path), () => lib.queue.front(seen.splice(0)));
  lib.spacers = [0, 1].map(() => el("div", { class: "lib-spacer" }));
  grid.replaceChildren(...lib.spacers);
  renderRange(true);
  // The caption's height, measured once, places every row.
  const cell = lib.cells.values().next().value;
  if (cell && !lib.cellExtra) {
    lib.cellExtra = cell.offsetHeight - cell.querySelector(".lib-frame").offsetHeight;
    renderRange(true);
  }
  renderCounts();
  renderSelection();
  renderScrubber();
  if (browseOn()) renderBrowse();
}

function gridMetrics() {
  const grid = $("library-grid");
  const thumb = Number($("lib-size").value);
  const width = Math.max(thumb, grid.clientWidth - 2 * GRID_PAD);
  const cols = Math.max(1, Math.floor((width + GRID_GAP) / (thumb + GRID_GAP)));
  const extra = lib.cellExtra ?? 44;
  let cellW = (width - (cols - 1) * GRID_GAP) / cols;
  // One photo per row: no taller than the grid, so it shows whole.
  if (cols === 1 && grid.clientHeight) cellW = Math.max(56, Math.min(cellW, grid.clientHeight - 2 * GRID_PAD - extra));
  return { cols, rowH: cellW + extra + GRID_GAP, frameH: cellW };
}

// Draw the rows in view; cells already drawn are kept, with their pictures.
function renderRange(force = false) {
  const grid = $("library-grid");
  if (!lib.spacers) return;
  const { cols, rowH, frameH } = gridMetrics();
  grid.classList.toggle("one-photo", cols === 1);
  grid.style.setProperty("--frame-h", `${frameH}px`);
  // Folder tiles first, then the photos.
  const dirs = lib.dirs ?? [];
  const rows = Math.ceil((dirs.length + lib.shown.length) / cols);
  const first = Math.max(0, Math.floor((grid.scrollTop - GRID_PAD) / rowH) - GRID_OVERSCAN);
  const last = Math.min(rows, Math.ceil((grid.scrollTop + grid.clientHeight) / rowH) + GRID_OVERSCAN);
  const key = `${first}:${last}:${cols}:${Math.round(rowH)}:${dirs.length}`;
  if (!force && key === lib.rangeKey) return;
  lib.rangeKey = key;
  // A spacer is a grid row too: the gap after it is part of its height.
  const [top, bottom] = lib.spacers;
  top.hidden = first === 0;
  top.style.height = `${first * rowH - GRID_GAP}px`;
  bottom.hidden = last >= rows;
  bottom.style.height = `${(rows - last) * rowH - GRID_GAP}px`;
  const cells = new Map();
  for (let i = first * cols; i < Math.min(last * cols, dirs.length + lib.shown.length); i++) {
    if (i < dirs.length) {
      const key = `dir:${dirs[i].path}:${dirs[i].up ? 1 : 0}`;
      cells.set(key, lib.cells.get(key) ?? makeDirCell(dirs[i]));
    } else {
      const p = lib.shown[i - dirs.length];
      cells.set(p.path, lib.cells.get(p.path) ?? makeCell(p));
    }
  }
  lib.cells = cells;
  grid.replaceChildren(top, ...cells.values(), bottom);
  lib.near.stop();
  for (const cell of cells.values()) if (cell.querySelector("img") && !cell.querySelector("img").getAttribute("src")) lib.near.watch(cell);
}

function makeCell(p) {
  const cell = el("div", { class: "lib-cell" });
  cell.dataset.path = p.path;
  cell.title = [p.name, p.captured, p.keywords.join(", "), p.offline && t("Offline: its drive isn't plugged in")].filter(Boolean).join("\n");
  cell.classList.toggle("offline", Boolean(p.offline));
  // Dragged onto a folder in the Folders panel it moves, onto the map it is placed.
  cell.draggable = !p.offline;
  cell.addEventListener("dragstart", (e) => {
    e.dataTransfer.setData("text/x-amb-photo", p.path);
    e.dataTransfer.effectAllowed = "move";
  });
  const frame = el("div", { class: "lib-frame" });
  frame.append(el("img", { alt: "", draggable: "false" }));
  const meta = el("div", { class: "lib-meta" });
  meta.append(
    el("span", { class: "lib-flag" }),
    el("span", { class: "lib-stars" }),
    el("span", { class: "lib-edited", title: t("Has edits") }),
  );
  const name = el("div", { class: "lib-name", translate: "no" }, p.name);
  cell.append(frame, meta, name);
  if (p.stack) {
    const open = lib.expanded.has(p.stack.id);
    const badge = el("button", {
      type: "button",
      class: `lib-stack${open ? " open" : ""}${p.stack.top ? " top" : ""}`,
      title: open ? t("Close this stack") : t("Open this stack"),
    }, `⧉ ${lib.stackSizes.get(p.stack.id) ?? 1}`);
    badge.addEventListener("click", (e) => {
      e.stopPropagation();
      toggleStack(p.stack.id);
    });
    frame.append(badge);
  }
  lib.cells.set(p.path, cell);
  updateCell(p);
  cell.classList.toggle("selected", lib.selected.has(p.path));
  cell.classList.toggle("focus", p.path === lib.focus);
  const url = cachedThumb(p);
  if (url) cell.querySelector("img").src = url;
  return cell;
}

// Scroll so a photo is in view, drawing it if it wasn't.
function revealPhoto(path, block = "nearest") {
  const grid = $("library-grid");
  const at = lib.shown.findIndex((p) => p.path === path);
  if (at < 0) return;
  const i = at + (lib.dirs?.length ?? 0);
  const { cols, rowH } = gridMetrics();
  const y = GRID_PAD + Math.floor(i / cols) * rowH;
  const h = rowH - GRID_GAP;
  if (block === "center") grid.scrollTop = y - (grid.clientHeight - h) / 2;
  else if (y < grid.scrollTop) grid.scrollTop = y - GRID_PAD;
  else if (y + h > grid.scrollTop + grid.clientHeight) grid.scrollTop = y + h - grid.clientHeight + GRID_PAD;
  renderRange();
}

// Pictures are kept for the photos seen lately; older ones are let go (and
// fetched again from the disk cache if they come back into view).
const THUMB_URLS_KEPT = 3000;

function keepThumbUrl(key, url) {
  lib.urls.set(key, url);
  if (lib.urls.size <= THUMB_URLS_KEPT) return;
  for (const [k, u] of lib.urls) {
    if (lib.urls.size <= THUMB_URLS_KEPT * 0.8) break;
    if (lib.cells.has(k.split("|").slice(0, -2).join("|"))) continue;
    URL.revokeObjectURL(u);
    lib.urls.delete(k);
  }
}

function updateCell(p) {
  const cell = lib.cells.get(p.path);
  if (!cell) return;
  cell.querySelector(".lib-stars").textContent = p.rating ? "★".repeat(p.rating) : "";
  cell.querySelector(".lib-edited").hidden = !p.edited;
  showFlag(cell.querySelector(".lib-flag"), p.flag);
  cell.classList.toggle("rejected", p.flag === "reject");
  cell.style.setProperty("--label", p.label ? LABEL_COLOURS[p.label] ?? "var(--muted)" : "transparent");
  cell.classList.toggle("labelled", Boolean(p.label));
  cell.classList.toggle("open", p.path === ui.info?.path);
  cullCell(cell, p);
}

function renderCounts() {
  const n = lib.photos.length;
  const shown = lib.shown.length;
  const sel = selectedPhotos().length;
  $("library-count").textContent = !lib.dir && !lib.collection ? "" : [
    plural(n, "photo"),
    shown !== n ? t("{n} shown", { n: shown }) : "",
    sel ? t("{n} selected", { n: sel }) : "",
  ].filter(Boolean).join(" · ");
}

// ---------------------------------------------------------------- thumbnails

function thumbEdge() {
  const px = Number($("lib-size").value) * (window.devicePixelRatio || 1);
  return px > 1000 ? 2048 : px > 500 ? 1024 : px > 300 ? 512 : 256;
}

function cachedThumb(p) {
  const edge = thumbEdge();
  return lib.urls.get(`${p.path}|${edge}|true`) ?? lib.urls.get(`${p.path}|${edge}|false`);
}

// Camera previews first (quick), then renders of edited photos one at a time.
function libLoadThumb(path) {
  const edge = thumbEdge();
  const p = libPhoto(path);
  const cell = lib.cells.get(path);
  if (!p || !cell) return;
  if (p.edited && lib.urls.has(`${path}|${edge}|true`)) return;
  const key = `${path}|${edge}|false`;
  if (lib.urls.has(key)) {
    if (p.edited) lib.waiting.push(path);
    return;
  }
  return invoke("thumbnail", { path, edge })
    .then((buf) => {
      const url = URL.createObjectURL(new Blob([new Uint8Array(buf)], { type: "image/jpeg" }));
      keepThumbUrl(key, url);
      if (!lib.urls.has(`${path}|${edge}|true`)) cell.querySelector("img").src = url;
      if (p.edited) lib.waiting.push(path);
    })
    .catch(() => cell.classList.add("no-thumb"));
}

function libLoadEdited(path) {
  const edge = thumbEdge();
  const key = `${path}|${edge}|true`;
  const cell = lib.cells.get(path);
  if (!cell || lib.urls.has(key)) return;
  // The open photo's current edit lives in its session.
  const call = path === ui.info?.path
    ? invoke("edited_thumbnail", { path, edge })
    : invoke("thumbnail", { path, edge, edited: true });
  return call.then((buf) => {
    const url = URL.createObjectURL(new Blob([new Uint8Array(buf)], { type: "image/jpeg" }));
    keepThumbUrl(key, url);
    cell.querySelector("img").src = url;
  });
}

// The previews are done: the renders of edits go next.
function libDrainEdited() {
  for (const path of lib.waiting.splice(0)) lib.editedQueue.add(path);
}

// Let go of a photo's pictures (matching `which`), freeing their memory.
function forgetThumbs(path, which) {
  for (const [key, url] of [...lib.urls]) {
    if (!key.startsWith(`${path}|`) || !which(key)) continue;
    URL.revokeObjectURL(url);
    lib.urls.delete(key);
  }
}

// A photo was turned: its camera preview and its render both turn.
function turnedThumb(path) {
  forgetThumbs(path, () => true);
  if (lib.cells.has(path)) lib.queue.front([path]);
}

// Edits changed: show the new renders when they come. One walk over the kept
// thumbnails for the whole set: a bulk change names 100,000 photos (Z1-277).
function refreshThumbs(paths) {
  const set = new Set(paths);
  for (const [key, url] of lib.urls) {
    // A key is `path|edge|edited`; a path may hold a "|" itself.
    if (!key.endsWith("|true") || !set.has(key.slice(0, key.lastIndexOf("|", key.length - 6)))) continue;
    URL.revokeObjectURL(url);
    lib.urls.delete(key);
  }
  for (const path of set) lib.waiting.push(path);
  if (lib.queue.idle()) libDrainEdited();
}

const refreshThumb = (path) => refreshThumbs([path]);

// A photo changed elsewhere (core.js `photoChanged`): its library copy, cell
// and cull tile. Wired at startup, before any folder is read.
function wireLibraryChanges() {
  document.addEventListener("photo-changed", ({ detail: { path, changes } }) => {
    const p = libPhoto(path);
    if (!p) return;
    Object.assign(p, changes);
    updateCell(p);
    updateCullTile(path);
  });
}
