// SPDX-License-Identifier: GPL-3.0-or-later
// The library's compare view (C): the select beside a candidate, split left
// and right or top and bottom, either way round. G or Esc goes back to the
// grid. (One photo large is the grid zoomed all the way in: grid-zoom.js.)
//
// In compare, rating, label and flag keys act on the active photo (the one
// with the accent frame), not on the whole selection.
//
// "Raw | JPEG" is compare with a raw as the select and the JPEG the camera
// saved with it as the candidate, to choose between their colours.
"use strict";

const cull = {
  view: "grid",     // "grid", "compare", browse.js's "timeline" or "map", or "insights"
  active: null,     // the photo keys act on
  select: null,     // compare: the left photo
  candidate: null,  // compare: the right photo
  pair: false,      // compare: the select is a raw, the candidate its JPEG twin
  // compare: where the candidate is, beside the select: "right", "left",
  // "down" or "up". Kept on this computer.
  split: ["right", "left", "down", "up"].includes(store.text("amb.compareSplit")) ? store.text("amb.compareSplit") : "right",
  developing: Promise.resolve(), // the pairs' raws, one at a time
  loads: new Map(), // `${path}|${edge}|${edited}` -> Promise<url>
  zoom: null,       // the zoom of compare's photos (viewer-zoom.js's makeZoom), made once in wireCull
};

const cullOn = () => lib.on && cull.view === "compare";

// The photos the panel and the rating keys act on.
function libraryTargets() {
  if (!cullOn()) return selectedPhotos();
  const p = libPhoto(cull.active);
  return p ? [p] : [];
}

// `pair`: a raw and its JPEG twin, for compare to show.
function setLibraryView(view, pair = null) {
  if (!lib.on) return false;
  const order = lib.shown.map((p) => p.path);
  if (!order.length && !pair && view !== "grid" && !BROWSE_VIEWS.includes(view)) return false;
  const sel = selectedPhotos().map((p) => p.path);
  // Going from one view to another keeps the active photo.
  const focus = cullOn() && order.includes(cull.active) ? cull.active
    : lib.focus && order.includes(lib.focus) ? lib.focus : sel[0] ?? order[0];
  cull.pair = Boolean(pair);
  if (pair) {
    [cull.select, cull.candidate] = pair;
    cull.active = cull.select;
  } else if (view === "compare") {
    cull.select = sel[0] ?? focus;
    const after = order[order.indexOf(cull.select) + 1] ?? order[order.indexOf(cull.select) - 1];
    cull.candidate = sel.find((p) => p !== cull.select) ?? after ?? cull.select;
    cull.active = cull.candidate;
  }
  cull.view = view;
  navNote();
  // Not over the empty library's "Drop a folder" (no folder yet).
  $("library-view").hidden = view === "grid" || !$("library-empty").hidden;
  $("library-grid").hidden = view !== "grid";
  for (const b of document.querySelectorAll("#lib-views button")) b.classList.toggle("on", b.dataset.view === view);
  if (view === "grid") {
    if (cull.active && order.includes(cull.active)) {
      lib.focus = cull.active;
      renderSelection();
      revealPhoto(cull.active);
    }
    $("library-grid").focus({ preventScroll: true });
  } else if (BROWSE_VIEWS.includes(view)) {
    renderBrowse();
  } else {
    renderCull();
  }
  renderScrubber();
  return true;
}

// ---------------------------------------------------------------- drawing

function renderCull() {
  const box = $("library-view");
  cull.zoom?.reset();
  box.className = `library-view ${cull.view}`;
  if (cull.view === "compare") {
    const [select, candidate] = cull.pair ? [tKey("Raw"), tKey("JPEG")] : [tKey("Select"), tKey("Candidate")];
    const tiles = [cullTile(cull.select, { tag: select }), cullTile(cull.candidate, { tag: candidate })];
    if (cull.split === "left" || cull.split === "up") tiles.reverse();
    box.dataset.split = cull.split;
    box.replaceChildren(...tiles, compareSplitBar());
  }
  renderCounts();
  renderPanel();
  $("library-view").focus({ preventScroll: true });
}

// Which way compare splits: the candidate right, left, below or above.
const COMPARE_SPLITS = [
  ["right", "◧", tKey("Side by side, the candidate on the right")],
  ["left", "◨", tKey("Side by side, the candidate on the left")],
  ["down", "⬒", tKey("Above and below, the candidate below")],
  ["up", "⬓", tKey("Above and below, the candidate above")],
];

function compareSplitBar() {
  const bar = el("div", { class: "compare-split", role: "group", "aria-label": t("Split") });
  for (const [split, icon, title] of COMPARE_SPLITS) {
    const b = el("button", { type: "button", class: "small", title: t(title) }, icon);
    b.dataset.split = split;
    b.classList.toggle("on", split === cull.split);
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      setCompareSplit(split);
    });
    bar.append(b);
  }
  return bar;
}

function setCompareSplit(split) {
  cull.split = split;
  store.setText("amb.compareSplit", split);
  if (cull.view === "compare") renderCull();
}

function cullTile(path, { tag } = {}) {
  const p = libPhoto(path);
  const tile = el("figure", { class: "cull-tile" });
  if (!p) return tile;
  tile.dataset.path = path;
  tile.classList.toggle("active", path === cull.active);
  tile.classList.toggle("rejected", p.flag === "reject");
  const frame = el("div", { class: "cull-frame" });
  const img = el("img", { alt: p.name, draggable: "false" });
  // The raw of a pair shows only as we develop it: the picture inside an
  // unedited raw is the camera's own JPEG, the same as the other half.
  const develop = cull.pair && path === cull.select;
  const url = develop ? null : cachedThumb(p);
  if (url) img.src = url;
  frame.append(img);
  const cap = el("figcaption", { class: "cull-caption" });
  const flag = el("span", { class: "lib-flag" });
  showFlag(flag, p.flag);
  const stars = el("span", { class: "lib-stars" }, p.rating ? "★".repeat(p.rating) : "");
  const label = el("span", { class: "film-label", hidden: !p.label });
  if (p.label) label.style.background = LABEL_COLOURS[p.label] ?? "var(--muted)";
  const named = (what) => t("{tag}: {name}", { tag: t(what), name: p.name });
  const name = el("span", { class: "cull-name", translate: tag ? null : "no" }, develop ? named(tKey("Raw, developing…")) : tag ? named(tag) : p.name);
  cap.append(flag, stars, label, name);
  tile.append(frame, cap);
  tile.addEventListener("click", (e) => {
    // The end of a drag round a zoomed photo isn't a click.
    if ($("library-view").dataset.dragged) return delete $("library-view").dataset.dragged;
    const was = cull.active === path;
    cull.active = path;
    for (const other of $("library-view").querySelectorAll(".cull-tile")) other.classList.toggle("active", other.dataset.path === path);
    renderPanel();
    // A click on the photo: 100 % there and back (once it's the active one).
    if (was && e.target.closest(".cull-frame")) cull.zoom?.toggleFull(e.clientX, e.clientY);
  });
  tile.addEventListener("dblclick", () => libraryOpen(path));
  const edge = cullEdge();
  if (develop) {
    // One at a time, and not the ones stepped past meanwhile: a raw takes
    // seconds and a lot of memory.
    const load = cull.developing.then(() => (tile.isConnected ? bigImage(p, edge, true) : null));
    cull.developing = load.catch(() => {});
    load.then((u) => {
      if (!u) return;
      img.src = u;
      name.textContent = named(tag);
    }).catch((e) => {
      name.textContent = named(tKey("Raw, couldn't be developed"));
      showError(e);
    });
    return tile;
  }
  // A large camera preview, then the edit's render when the photo has one.
  let rendered = false;
  bigImage(p, edge, false).then((u) => {
    if (!rendered && !img.dataset.sharp) img.src = u;
  }).catch(() => {});
  if (p.edited) {
    bigImage(p, edge, true).then((u) => {
      rendered = true;
      if (!img.dataset.sharp) img.src = u;
    }).catch(() => {});
  }
  return tile;
}

// Cached sizes: 1024 or 2048 pixels on the long edge. A pair is large from
// the start: cullSharper would bring the camera's picture for the raw.
function cullEdge() {
  if (cull.pair) return 2048;
  const box = $("library-view");
  const want = Math.max(box.clientWidth / 2, box.clientHeight) * (window.devicePixelRatio || 1);
  return want > 1100 ? 2048 : 1024;
}

function bigImage(p, edge, edited) {
  const key = `${p.path}|${edge}|${edited}`;
  if (lib.urls.has(key)) return Promise.resolve(lib.urls.get(key));
  if (!cull.loads.has(key)) {
    const call = edited && p.path === ui.info?.path
      ? invoke("edited_thumbnail", { path: p.path, edge })
      : invoke("thumbnail", { path: p.path, edge, edited });
    cull.loads.set(key, call.then((buf) => {
      const url = URL.createObjectURL(new Blob([new Uint8Array(buf)], { type: "image/jpeg" }));
      keepThumbUrl(key, url);
      return url;
    }).finally(() => cull.loads.delete(key)));
  }
  return cull.loads.get(key);
}

function updateCullTile(path) {
  if (!cullOn()) return;
  const tile = [...$("library-view").querySelectorAll(".cull-tile")].find((t) => t.dataset.path === path);
  if (!tile) return;
  const p = libPhoto(path);
  showFlag(tile.querySelector(".lib-flag"), p.flag);
  tile.querySelector(".lib-stars").textContent = p.rating ? "★".repeat(p.rating) : "";
  const label = tile.querySelector(".film-label");
  label.hidden = !p.label;
  label.style.background = p.label ? LABEL_COLOURS[p.label] ?? "var(--muted)" : "";
  tile.classList.toggle("rejected", p.flag === "reject");
}

// ---------------------------------------------------------------- a raw and its JPEG

// The photos shown that have both files, each as [raw, JPEG].
function cullPairs() {
  const rawOf = new Map([...lib.twins.byRaw].map(([raw, twin]) => [twin.path, raw]));
  return lib.shown.map((p) => (lib.twins.byRaw.has(p.path) ? p.path : rawOf.get(p.path)))
    .filter(Boolean).map((raw) => [raw, lib.twins.byRaw.get(raw).path]);
}

// The one of the two that the grid shows is selected, so the panel's other
// actions are about this photo.
function cullShowPair(pair) {
  const shown = lib.shown.find((p) => pair.includes(p.path));
  if (shown) select(shown.path, "only");
  setLibraryView("compare", pair);
}

// "Raw | JPEG" (the library bar, the filmstrip's bar, search): the open or
// focused photo as both.
async function cullComparePair() {
  const wasOn = libraryOn();
  const at = wasOn ? [cullOn() && cull.active, lib.focus, selectedPhotos()[0]?.path].find((p) => p && libPhoto(p)) : ui.info?.path;
  if (!at) return toast(t("Select a photo first."), true);
  await toggleLibrary(true);
  await loadTwins();
  // The open photo may not be in the collection or folder the library shows.
  if (!libPhoto(at)) {
    await loadLibrary(dirOf(at));
    await loadTwins();
  }
  const found = [...lib.twins.byRaw].find(([raw, twin]) => raw === at || twin.path === at);
  if (found) return cullShowPair([found[0], found[1].path]);
  if (!wasOn) await toggleLibrary(false);
  toast(t("No raw and JPEG pair for {name} in its folder.", { name: fileName(at) }));
}

// ---------------------------------------------------------------- moving

function cullArrow(key) {
  cull.zoom?.reset();
  const order = lib.shown.map((p) => p.path);
  const step = key === "ArrowLeft" ? -1 : key === "ArrowRight" ? 1 : 0;
  if (cull.pair) {
    const pairs = cullPairs();
    const next = step && pairs[pairs.findIndex(([raw]) => raw === cull.select) + step];
    if (next) cullShowPair(next);
    return;
  }
  if (cull.view === "compare") {
    if (step) {
      // The candidate steps through the shown photos, past the select.
      let i = order.indexOf(cull.candidate) + step;
      if (order[i] === cull.select) i += step;
      if (i < 0 || i >= order.length) return;
      cull.candidate = order[i];
      cull.active = cull.candidate;
    } else if (key === "ArrowDown") {
      [cull.select, cull.candidate] = [cull.candidate, cull.select];
      cull.active = cull.candidate;
    } else if (key === "ArrowUp") {
      compareMakeSelect();
      return;
    }
  } else {
    return;
  }
  renderCull();
}

// The candidate becomes the select; the next photo the candidate.
function compareMakeSelect() {
  const order = lib.shown.map((p) => p.path);
  cull.select = cull.candidate;
  let i = order.indexOf(cull.select) + 1;
  if (i >= order.length) i = order.indexOf(cull.select) - 1;
  cull.candidate = order[Math.max(0, i)] ?? cull.select;
  cull.active = cull.candidate;
  renderCull();
}

// Esc and G: back to the grid first.
function cullLeave() {
  cull.zoom?.reset();
  return lib.on && cull.view !== "grid" ? setLibraryView("grid") : false;
}

// Ctrl + − 0 in compare (true when they were the ones to use it).
function cullZoomKey(dir) {
  if (!cullOn() || !cull.zoom) return false;
  if (dir) cull.zoom.step(dir);
  else cull.zoom.reset();
  return true;
}

// Zoomed past the picture's detail: fetch the photo larger, once.
async function cullSharper(img) {
  if (cull.pair || img.dataset.sharp) return;
  img.dataset.sharp = "1";
  const p = libPhoto(img.closest(".cull-tile")?.dataset.path);
  if (!p) return;
  const url = await zoomBigger(p, img);
  if (url && img.isConnected) img.src = url;
}

// Wheel, pinch, drag and keys zoom compare's two photos together.
function wireCull() {
  const box = $("library-view");
  cull.zoom = makeZoom({
    host: box,
    images: () => [...box.querySelectorAll(".cull-frame img")],
    // The photo's box: the one under the point (compare has two), else the first.
    frame: (cx, cy) => {
      const frames = [...box.querySelectorAll(".cull-frame")].map((f) => f.getBoundingClientRect());
      return frames.find((r) => cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom) ?? frames[0] ?? { left: 0, top: 0, width: 1, height: 1 };
    },
    sharper: cullSharper,
    active: (e) => cullOn() && !e.target.closest(".compare-split, .cull-caption"),
  });
  cull.zoom.wire();
  $("lib-pair").addEventListener("click", () => cullComparePair().catch(showError));
  for (const b of document.querySelectorAll("#lib-views button")) b.addEventListener("click", () => setLibraryView(b.dataset.view));
}
