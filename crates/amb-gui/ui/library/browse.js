// SPDX-License-Identifier: GPL-3.0-or-later
// Other ways to browse the library: by date and by place.
//
// - Timeline: the years of the photos shown, and for one year a calendar of
//   each month with the days that have photos (a thumbnail and a count).
//   Clicking a day or a month shows just those photos in the grid; the date
//   chip in the bar takes the date filter off again.
// - The grid's scrubber: sorted by capture time, a strip at the grid's right
//   edge with the years; drag along it to jump through them.
// - Map: the photos with a place, as pins (grouped when close together).
//   Photos without one can be dragged onto the map, placed from a GPX
//   track, or guessed from the placed ones (guess-places.js); the place goes into their sidecars as Lightroom writes it.
//   Map images come from OpenStreetMap only when turned on (Settings →
//   General), since fetching them tells openstreetmap.org which area you
//   look at; off, the map is a plain grid of latitudes and longitudes.
"use strict";

const BROWSE_VIEWS = ["timeline", "map", "insights"];
const browseOn = () => lib.on && BROWSE_VIEWS.includes(cull.view);
const MONTHS = [tKey("January"), tKey("February"), tKey("March"), tKey("April"), tKey("May"), tKey("June"), tKey("July"), tKey("August"), tKey("September"), tKey("October"), tKey("November"), tKey("December")];
// The calendar's day letters, each told apart for a translation.
const WEEKDAYS = [tKey("M##Monday"), tKey("T##Tuesday"), tKey("W##Wednesday"), tKey("T##Thursday"), tKey("F##Friday"), tKey("S##Saturday"), tKey("S##Sunday")];

const browse = {
  year: null,
  map: { z: 2, x: 512, y: 512, fitted: false }, // zoom, and the centre in world pixels at that zoom
  near: null,
  tray: null, // the Map's photoRow of photos without a place
};

function renderBrowse() {
  const box = $("library-view");
  box.className = `library-view browse ${cull.view}`;
  browse.tray?.destroy();
  browse.tray = null;
  browseApplyScale();
  if (cull.view === "timeline") renderTimeline(box);
  else if (cull.view === "insights") renderInsights(box);
  else renderMap(box);
  renderCounts();
  renderPanel();
}

// ---------------------------------------------------------------- date filter

// "2026", "2026-07" or "2026-07-14" as words.
function dateWords(d) {
  const [y, m, day] = d.split("-");
  if (!m) return y;
  const vars = { day: Number(day), month: t(MONTHS[m - 1]), year: y };
  return day ? t("{day} {month} {year}", vars) : t("{month} {year}", vars);
}

// The bar's chip for a filter: what is shown, and how to see all again.
const filterChipWords = (words) => t("{words} · Show all ×", { words });

// Show only the photos taken on `date` (a prefix), in the grid; null shows
// them all again. `toGrid` false keeps the view (Back uses it).
function setDateFilter(date, toGrid = true) {
  lib.date = date;
  const chip = $("lib-date");
  chip.hidden = !date;
  chip.textContent = date ? filterChipWords(dateWords(date)) : "";
  // One step for Back, not one for the filter and one for the view.
  const held = nav.hold;
  nav.hold = true;
  try {
    renderLibrary();
    if (date && toGrid) setLibraryView("grid");
  } finally {
    nav.hold = held;
  }
  navNote();
}

// ---------------------------------------------------------------- timeline

function photosByDay(photos) {
  const days = new Map();
  let undated = 0;
  for (const p of photos) {
    const d = p.captured?.slice(0, 10);
    if (!d || d.length < 10) {
      undated++;
      continue;
    }
    if (!days.has(d)) days.set(d, []);
    days.get(d).push(p);
  }
  return { days, undated };
}

function renderTimeline(box) {
  browse.near?.stop();
  const { days, undated } = photosByDay(lib.beforeDate ?? lib.shown);
  const years = new Map();
  for (const [d, ps] of days) years.set(d.slice(0, 4), (years.get(d.slice(0, 4)) ?? 0) + ps.length);
  const yearList = [...years.keys()].sort();
  if (!yearList.length) {
    box.replaceChildren(el("p", { class: "hint browse-empty" }, t("None of the photos shown has a capture date.")));
    return;
  }
  if (!years.has(browse.year)) browse.year = lib.date?.slice(0, 4) ?? yearList[yearList.length - 1];
  // The years, as bars as tall as their share.
  let most = 0;
  for (const n of years.values()) if (n > most) most = n;
  const strip = el("div", { class: "tl-years" });
  for (const y of yearList) {
    const b = el("button", { type: "button", class: "tl-year", title: t("{n} photos in {year}", { n: years.get(y), year: y }) });
    b.classList.toggle("on", y === browse.year);
    const bar = el("span", { class: "tl-bar" });
    bar.style.height = `${Math.max(8, (years.get(y) / most) * 100)}%`;
    b.append(bar, el("span", {}, y));
    b.addEventListener("click", () => {
      browse.year = y;
      renderTimeline(box);
    });
    b.addEventListener("dblclick", () => setDateFilter(y));
    strip.append(b);
  }
  const head = el("div", { class: "tl-head" });
  const all = el("button", { type: "button", class: "small" }, t("Show all of {year}", { year: browse.year }));
  all.addEventListener("click", () => setDateFilter(browse.year));
  head.append(el("b", {}, t("{year} · {n} photos", { year: browse.year, n: years.get(browse.year) })), all);
  if (undated) head.append(el("span", { class: "hint" }, t("{n} without a date", { n: undated })));
  // The year's months as calendars.
  const months = el("div", { class: "tl-months" });
  browse.near = nearView(box, "200px", (cell) => {
    const p = libPhoto(cell.dataset.path);
    if (p) bigImage(p, 256, false).then((u) => { cell.style.backgroundImage = `url(${u})`; }).catch(() => {});
  });
  for (let m = 1; m <= 12; m++) months.append(monthCalendar(browse.year, m, days));
  box.replaceChildren(strip, head, months);
}

function monthCalendar(year, month, days) {
  const mm = String(month).padStart(2, "0");
  const prefix = `${year}-${mm}`;
  const count = [...days].filter(([d]) => d.startsWith(prefix)).reduce((n, [, ps]) => n + ps.length, 0);
  const block = el("section", { class: "tl-month" });
  block.classList.toggle("empty", !count);
  const title = el("button", { type: "button", class: "tl-month-title", disabled: !count });
  title.append(el("b", {}, t(MONTHS[month - 1])), count ? ` ${count}` : "");
  title.title = count ? t("Show the {n} photos of {month} {year}", { n: count, month: t(MONTHS[month - 1]), year }) : "";
  title.addEventListener("click", () => setDateFilter(prefix));
  const grid = el("div", { class: "tl-days" });
  for (const d of WEEKDAYS) grid.append(el("span", { class: "tl-dow" }, t(d)));
  // Monday first.
  const lead = (new Date(Date.UTC(year, month - 1, 1)).getUTCDay() + 6) % 7;
  for (let i = 0; i < lead; i++) grid.append(el("span"));
  const length = new Date(Date.UTC(year, month, 0)).getUTCDate();
  for (let day = 1; day <= length; day++) {
    const date = `${prefix}-${String(day).padStart(2, "0")}`;
    const ps = days.get(date);
    const cell = el(ps ? "button" : "span", { class: "tl-day" });
    cell.append(el("span", { class: "tl-num" }, day));
    if (ps) {
      cell.type = "button";
      cell.classList.add("has");
      cell.title = t("{date}: {photos}", { date: dateWords(date), photos: plural(ps.length, "photo") });
      cell.append(el("span", { class: "tl-count" }, ps.length));
      cell.dataset.path = ps[0].path;
      browse.near.watch(cell);
      cell.addEventListener("click", () => setDateFilter(date));
    }
    grid.append(cell);
  }
  block.append(title, grid);
  return block;
}

// ---------------------------------------------------------------- scrubber

// The years along the grid's right edge, when sorted by capture time.
function renderScrubber() {
  const strip = $("lib-scrubber");
  const photos = lib.shown;
  const on = lib.on && cull.view === "grid" && $("lib-sort").value === "captured" && photos.length > 40;
  strip.hidden = !on;
  if (!on) return;
  const marks = [];
  let last = null;
  photos.forEach((p, i) => {
    const y = p.captured?.slice(0, 4);
    if (y && y !== last) {
      marks.push([y, i]);
      last = y;
    }
  });
  strip.replaceChildren(...marks.map(([y, i]) => {
    const m = el("span", { class: "scrub-mark" }, y);
    m.style.top = `${(i / photos.length) * 100}%`;
    return m;
  }), el("span", { class: "scrub-tip", hidden: true }));
}

function wireScrubber() {
  const strip = $("lib-scrubber");
  const at = (e) => {
    const r = strip.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
    const i = Math.min(lib.shown.length - 1, Math.floor(f * lib.shown.length));
    const { cols, rowH } = gridMetrics();
    $("library-grid").scrollTop = Math.floor((i + (lib.dirs?.length ?? 0)) / cols) * rowH;
    const tip = strip.querySelector(".scrub-tip");
    const c = lib.shown[i]?.captured;
    tip.hidden = !c;
    tip.textContent = c ? dateWords(c.slice(0, 7)) : "";
    tip.style.top = `${f * 100}%`;
  };
  strip.addEventListener("pointerdown", (e) => {
    strip.setPointerCapture(e.pointerId);
    strip.classList.add("dragging");
    at(e);
  });
  strip.addEventListener("pointermove", (e) => {
    if (strip.hasPointerCapture(e.pointerId)) at(e);
  });
  const end = () => {
    strip.classList.remove("dragging");
    const tip = strip.querySelector(".scrub-tip");
    if (tip) tip.hidden = true;
  };
  strip.addEventListener("pointerup", end);
  strip.addEventListener("pointercancel", end);
}

// ---------------------------------------------------------------- map

const TILE = 256;
const mapTilesWanted = () => {
  return store.text("amb.mapTiles") === "1";
};

// Web Mercator: degrees to world pixels at zoom `z`, and back.
function project(lat, lon, z) {
  const w = TILE * 2 ** z;
  const s = Math.sin((Math.max(-85.05, Math.min(85.05, lat)) * Math.PI) / 180);
  return [((lon + 180) / 360) * w, (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * w];
}

function unproject(x, y, z) {
  const w = TILE * 2 ** z;
  const lon = (x / w) * 360 - 180;
  const n = Math.PI - (2 * Math.PI * y) / w;
  return [(180 / Math.PI) * Math.atan(Math.sinh(n)), ((lon + 540) % 360) - 180];
}

// A photo's place from its sidecar change, or the camera's.
function placeOf(p) {
  return p.gps ?? p.camera_gps ?? null;
}

function renderMap(box) {
  browse.near?.stop();
  const placed = lib.shown.filter((p) => placeOf(p));
  const unplaced = lib.shown.filter((p) => !placeOf(p));
  if (!browse.map.fitted) fitMap(placed, box);
  const map = el("div", { class: "map", tabindex: 0 });
  map.append(
    el("div", { class: "map-tiles" }),
    el("div", { class: "map-pins" }),
  );
  const bar = el("div", { class: "map-bar" });
  const button = (text, title, fn) => {
    const b = el("button", { type: "button", class: "small", title: title }, text);
    b.addEventListener("click", fn);
    bar.append(b);
    return b;
  };
  button("+", t("Zoom in"), () => zoomMap(1));
  button("−", t("Zoom out"), () => zoomMap(-1));
  button(t("Fit"), t("Show every placed photo"), () => {
    browse.map.fitted = false;
    renderMap(box);
  });
  button(t("Match GPX track…"), t("Place photos from a GPS track recorded while shooting (the selected ones, or all shown)"), matchGpx);
  button(t("Guess places…"), t("Photos without a place get one from photos taken around the same time, or that look the same; you confirm each"), guessPlacesFlow);
  const names = button(t("Add place names"), t("Look up the city and country of each photo's place on OpenStreetMap and keep them in its sidecar (the selected photos, or all shown)"), placeNamesFlow);
  names.dataset.placeNames = "1";
  const clear = button(t("Remove place"), t("Take the place out of the selected photos' sidecars (a camera's own GPS stays)"), () => placePhotos(selectedPhotos().map((p) => p.path), ""));
  clear.hidden = !selectedPhotos().some((p) => p.gps);
  bar.append(el("span", { class: "hint" }, unplaced.length
    ? t("{n} placed · {m} without a place", { n: placed.length, m: unplaced.length })
    : t("{n} placed", { n: placed.length })));
  const credit = el("button", { type: "button", class: "map-credit" });
  if (mapTilesWanted()) {
    credit.textContent = t("© OpenStreetMap contributors");
    credit.title = t("Map data and images: OpenStreetMap (open the copyright page)");
    credit.addEventListener("click", () => invoke("open_osm_copyright").catch(showError));
  } else {
    credit.textContent = t("No map images · turn them on");
    credit.title = t("Show OpenStreetMap's map images behind the pins. The map then asks openstreetmap.org for the area shown.");
    credit.addEventListener("click", () => {
      $("settings-map-tiles").checked = true;
      setMapTiles(true);
    });
  }
  map.append(credit);
  // Photos without a place: drag them onto the map.
  const tray = el("div", { class: "map-tray" });
  if (unplaced.length) {
    tray.append(el("span", { class: "hint" }, t("Drag onto the map to place (the selection moves together):")));
    const row = photoRow(tray, {
      cell: (p) => el("img", { class: "map-thumb", alt: p.name, title: p.name }),
      thumb: (p, img) => bigImage(p, 256, false).then((u) => { img.src = u; }).catch(() => {}),
      open: (p) => pickFromTray(p, "only", row),
      select: (p, how) => pickFromTray(p, how, row),
      isSelected: (p) => lib.selected.has(p.path),
      dragOut: (p, e) => e.dataTransfer.setData("text/x-amb-photo", p.path),
    });
    browse.tray = row;
    row.set(unplaced.slice(0, 500));
  }
  box.replaceChildren(bar, map, tray);
  tray.hidden = !unplaced.length;
  wireMap(map);
  drawMap();
}

// A click on a tray photo selects it, as in the grid.
function pickFromTray(p, how, row) {
  select(p.path, how);
  row.mark();
  renderPanel();
}

// Zoom and centre to show every placed photo.
function fitMap(placed, box) {
  const m = browse.map;
  m.fitted = true;
  if (!placed.length) {
    Object.assign(m, { z: 2 }, { x: TILE * 2, y: TILE * 2 * 0.62 });
    return;
  }
  const w = Math.max(200, box.clientWidth - 40), h = Math.max(200, box.clientHeight - 160);
  for (let z = 16; z >= 1; z--) {
    // One loop, not Math.min(...xs): a spread of 100k+ values throws.
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    for (const p of placed) {
      const [x, y] = project(...placeOf(p), z);
      if (x < x0) x0 = x;
      if (x > x1) x1 = x;
      if (y < y0) y0 = y;
      if (y > y1) y1 = y;
    }
    if (x1 - x0 <= w * 0.8 && y1 - y0 <= h * 0.8) {
      Object.assign(m, { z, x: (x0 + x1) / 2, y: (y0 + y1) / 2 });
      return;
    }
  }
  Object.assign(m, { z: 1, x: TILE, y: TILE });
}

function zoomMap(step, at = null) {
  const mapBox = document.querySelector("#library-view .map");
  if (!mapBox) return;
  mapZoomAt(browse.map, mapBox, 2 ** step, ...(at ?? []));
  drawMap();
}

function drawMap() {
  const mapBox = document.querySelector("#library-view .map");
  if (!mapBox) return;
  const m = browse.map;
  const W = mapBox.clientWidth, H = mapBox.clientHeight;
  mapClamp(m, H);
  const world = TILE * 2 ** m.z;
  const left = m.x - W / 2, top = m.y - H / 2;
  mapTiles(mapBox.querySelector(".map-tiles"), m, W, H);
  // Pins, grouped when closer than about a pin's width.
  const cell = 44;
  const groups = new Map();
  for (const p of lib.shown) {
    const at = placeOf(p);
    if (!at) continue;
    let [x, y] = project(at[0], at[1], m.z);
    x -= left;
    // The nearest copy of the world, when it wraps.
    x -= Math.round((x - W / 2) / world) * world;
    y -= top;
    if (x < -cell || y < -cell || x > W + cell || y > H + cell) continue;
    const key = `${Math.floor(x / cell)}:${Math.floor(y / cell)}`;
    const g = groups.get(key) ?? { x: 0, y: 0, photos: [] };
    g.x += x;
    g.y += y;
    g.photos.push(p);
    groups.set(key, g);
  }
  // Neighbouring cells' groups that would overlap become one.
  const merged = [];
  for (const g of groups.values()) {
    const near = merged.find((h) => Math.hypot(h.x / h.photos.length - g.x / g.photos.length, h.y / h.photos.length - g.y / g.photos.length) < 30);
    if (!near) {
      merged.push(g);
      continue;
    }
    near.x += g.x;
    near.y += g.y;
    for (const p of g.photos) near.photos.push(p); // a spread of 150k throws
  }
  const pins = mapBox.querySelector(".map-pins");
  pins.replaceChildren(...merged.map((g) => {
    const n = g.photos.length;
    const pin = el("button", { type: "button", class: "map-pin" }, n > 1 ? n : "");
    pin.style.left = `${g.x / n}px`;
    pin.style.top = `${g.y / n}px`;
    pin.classList.toggle("selected", g.photos.some((p) => lib.selected.has(p.path)));
    pin.classList.toggle("one", n === 1);
    pin.title = n === 1 ? g.photos[0].name : t("{n} photos: {names}", { n, names: g.photos.slice(0, 3).map((p) => p.name).join(", ") + (n > 3 ? "…" : "") });
    pinDragAttach(pin, g.photos);
    pin.addEventListener("pointerenter", () => showPinPeek(pin, g.photos[0]));
    pin.addEventListener("pointerleave", hidePinPeek);
    pin.addEventListener("click", (e) => {
      e.stopPropagation();
      if (!(e.ctrlKey || e.metaKey)) lib.selected.clear();
      for (const p of g.photos) lib.selected.add(p.path);
      lib.focus = g.photos[0].path;
      renderPanel();
      renderCounts();
      drawMap();
      status(n > 1
        ? t("{photos} here selected · double-click a pin to zoom in", { photos: plural(n, "photo") })
        : t("{photos} here selected · double-click a pin to open it", { photos: plural(n, "photo") }));
    });
    pin.addEventListener("dblclick", (e) => {
      e.stopPropagation();
      if (n === 1) return libraryOpen(g.photos[0].path);
      zoomMap(2, [e.clientX, e.clientY]);
    });
    return pin;
  }));
}

// Lines every few degrees, for when there are no map images.
function graticule(left, top, W, H, z) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "map-grid");
  svg.setAttribute("width", W);
  svg.setAttribute("height", H);
  const step = [30, 30, 20, 10, 5, 2, 1, 1, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005, 0.002, 0.001, 0.001, 0.0005][Math.round(z)] ?? 0.001;
  // Longitudes not wrapped, so a view across the date line still counts up.
  const world = TILE * 2 ** z;
  const lonLeft = (left / world) * 360 - 180, lonRight = ((left + W) / world) * 360 - 180;
  const latTop = unproject(0, Math.max(0, top), z)[0], latBottom = unproject(0, Math.min(world, top + H), z)[0];
  const wrap = (lon) => ((((lon + 180) % 360) + 360) % 360) - 180;
  const line = (x1, y1, x2, y2, label, lx, ly) => {
    const l = document.createElementNS(svg.namespaceURI, "line");
    Object.entries({ x1, y1, x2, y2 }).forEach(([k, v]) => l.setAttribute(k, v));
    const t = document.createElementNS(svg.namespaceURI, "text");
    t.setAttribute("x", lx);
    t.setAttribute("y", ly);
    t.textContent = label;
    svg.append(l, t);
  };
  const fmt = (v, pos, neg) => `${Math.abs(+v.toFixed(4))}°${v < 0 ? neg : pos}`;
  for (let lon = Math.ceil(lonLeft / step) * step; lon <= lonRight; lon += step) {
    const x = ((lon + 180) / 360) * world - left;
    line(x, 0, x, H, fmt(wrap(lon), "E", "W"), x + 3, H - 6);
  }
  for (let lat = Math.ceil(latBottom / step) * step; lat <= latTop; lat += step) {
    const y = project(lat, 0, z)[1] - top;
    line(0, y, W, y, fmt(lat, "N", "S"), 4, y - 3);
  }
  return svg;
}

const pinPeek = { img: null };
function showPinPeek(pin, p) {
  pinPeek.img ??= el("img", { class: "map-peek", alt: "" });
  pinPeek.img.removeAttribute("src");
  const r = pin.getBoundingClientRect();
  Object.assign(pinPeek.img.style, { left: `${r.left + r.width / 2}px`, top: `${r.top}px` });
  document.body.append(pinPeek.img);
  bigImage(p, 256, p.edited).then((u) => { if (pinPeek.img.isConnected) pinPeek.img.src = u; }).catch(() => {});
}
const hidePinPeek = () => pinPeek.img?.remove();

function wireMap(mapBox) {
  mapAttach(mapBox, browse.map, { redraw: drawMap });
  // Dropped photos are placed where they land.
  mapBox.addEventListener("dragover", (e) => {
    if (e.dataTransfer.types.includes("text/x-amb-photo")) e.preventDefault();
  });
  mapBox.addEventListener("drop", (e) => {
    const path = e.dataTransfer.getData("text/x-amb-photo");
    if (!path) return;
    e.preventDefault();
    const paths = lib.selected.has(path) ? [...lib.selected] : [path];
    placePhotos(paths, mapPlaceAt(mapBox, e.clientX, e.clientY));
  });
  // Right-click: put the selected photos here.
  mapBox.addEventListener("contextmenu", async (e) => {
    e.preventDefault();
    const sel = selectedPhotos();
    if (!sel.length) return status(t("Select photos first, then right-click where they were taken"));
    // A two-finger tap is a right-click: don't overwrite places without asking.
    const placed = sel.filter((p) => p.gps).length;
    if (placed && !(await askYes(t("Place {photos} here? {placed} already have a place.", { photos: plural(sel.length, "photo"), placed })))) return;
    placePhotos(sel.map((p) => p.path), mapPlaceAt(mapBox, e.clientX, e.clientY));
  });
}

// "latitude,longitude" of a point on the map.
function mapPlaceAt(mapBox, cx, cy) {
  const m = browse.map;
  const r = mapBox.getBoundingClientRect();
  const [lat, lon] = unproject(m.x - r.width / 2 + (cx - r.left), m.y - r.height / 2 + (cy - r.top), m.z);
  return `${lat.toFixed(6)},${lon.toFixed(6)}`;
}

// Set (or with "" remove) the place of `paths`, in their sidecars.
async function placePhotos(paths, gps) {
  if (!paths.length) return;
  try {
    const updates = await setInfo(paths, { gps });
    takePlaces(updates);
    status(gps ? t("Placed {photos} at {gps}", { photos: plural(updates.length, "photo"), gps }) : t("Place removed from {photos}", { photos: plural(updates.length, "photo") }));
    renderBrowse();
  } catch (e) {
    showError(e);
  }
}

function takePlaces(updates) {
  for (const u of updates) {
    const p = libPhoto(u.path);
    if (!p) continue;
    const at = u.info.gps?.split(",").map(Number);
    p.gps = at?.length === 2 && at.every(Number.isFinite) ? at : null;
  }
}

async function matchGpx() {
  const gpx = await invoke("pick_gpx");
  if (!gpx) return;
  const targets = selectedPhotos().length ? selectedPhotos() : lib.shown;
  // The camera's clock was most likely on this computer's time zone then.
  const first = targets.find((p) => p.captured)?.captured;
  const guess = first ? -new Date(first.replace(" ", "T")).getTimezoneOffset() / 60 : -new Date().getTimezoneOffset() / 60;
  const answer = await askName(t("Camera clock"),
    t("How many hours the camera's clock was ahead of UTC (GPS tracks keep UTC): 2 for Amsterdam in summer, −5 for New York in winter, 0 if the camera was set to UTC."),
    String(guess));
  if (answer === null) return;
  const hours = Number(answer.replace("−", "-").replace(",", "."));
  if (!Number.isFinite(hours) || Math.abs(hours) > 14) return toast(t("That isn't a number of hours"), true);
  status(t("Matching the track…"));
  try {
    const r = await invoke("library_match_gpx", { gpx, paths: targets.map((p) => p.path), offsetMinutes: Math.round(hours * 60), replace: false });
    takePlaces(r.updates);
    const parts = [t("Placed {photos}", { photos: plural(r.updates.length, "photo") })];
    if (r.kept) parts.push(t("{n} already had a place", { n: r.kept }));
    if (r.unplaced) parts.push(t("{n} taken while the track wasn't recording (it runs {from} to {to} UTC)", { n: r.unplaced, from: r.track[0], to: r.track[1] }));
    toast(parts.join(" · "), !r.updates.length);
    if (r.errors.length) showError(r.errors[0]);
    browse.map.fitted = false;
    renderBrowse();
  } catch (e) {
    showError(e);
  }
}

function setMapTiles(on) {
  store.setText("amb.mapTiles", on ? "1" : "0");
  if (browseOn() && cull.view === "map") renderBrowse();
}

function wireBrowse() {
  wireScrubber();
  wireInsights();
  wireBrowseZoom();
  $("lib-date").addEventListener("click", () => setDateFilter(null));
  const pref = $("settings-map-tiles");
  pref.checked = mapTilesWanted();
  pref.addEventListener("change", () => setMapTiles(pref.checked));
  new ResizeObserver(() => browseOn() && cull.view === "map" && drawMap()).observe($("library-view"));
}
