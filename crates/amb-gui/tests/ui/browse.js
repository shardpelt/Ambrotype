// SPDX-License-Identifier: GPL-3.0-or-later
// The library's other views: Timeline and Map; placing a photo on the map;
// the slideshow.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/browse.js photo.dng
// (with a folder "more" holding a photo next to it: amb testimage ramp more/other.dng)

await t.step("Open folder shows a folder in the library", async () => {
  await t.until("the photo", () => ui.info, 60000);
  t.expect(t.visible("#btn-open-folder-empty") || !t.visible("#empty"), "the button on the start screen");
  await openFolder(dirOf(ui.info.path));
  await t.until("the grid", () => libraryOn() && lib.photos.length > 0);
});

await t.step("a second Open folder while one is reading doesn't ask again", async () => {
  const first = openFolder(lib.dir);
  t.expect(t.visible("#library-reading") && !t.visible("#library-empty"), "says it's reading, no Choose folder");
  t.expect((await openFolder(lib.dir)) === false, "the second is turned away");
  t.expect(await first, "the first opens");
  t.expect(!t.visible("#library-reading") && lib.photos.length > 0, "done reading");
});

await t.step("the library has no editor top bar, but keeps the tasks", async () => {
  t.expect(document.querySelector(".topbar").getBoundingClientRect().height === 0, "the top bar gone");
  t.expect($("lib-task-slot").contains($("task-bar")) && t.visible("#task-bar"), "the tasks in the library bar");
});

await t.step("Timeline opens", async () => {
  t.click('#lib-views [data-view="timeline"]');
  await t.until("the timeline", () => document.querySelector(".tl-months, .browse-empty"));
  t.log(document.querySelector(".tl-head b")?.textContent ?? "no dates");
});

// Insights needs two photos for its split: the second folder is shown too, and hidden again after.
let moreShown = false;
const moreToggle = async () => {
  await toggleTreeFolder(`${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`);
  moreShown = !moreShown;
};
await t.step("Insights counts the photos shown; a bar shows just those", async () => {
  await moreToggle();
  await t.until("both folders", () => lib.shown.length >= 2);
  t.click('#lib-views [data-view="insights"]');
  await t.until("the charts", () => document.querySelector(".in-charts"));
  const n = (lib.beforePick ?? lib.shown).length;
  t.expect(document.querySelector(".in-head b").textContent === plural(n, "photo"), "the count (1 photo, 3 photos)");
  t.expect(document.querySelectorAll(".in-card").length >= 5, "a chart per field");
  await t.until("advice or why not", () => document.querySelector(".in-notes")?.textContent);
  // The advice itself, from 40 made-up shots of a fast lens kept stopped down.
  const shots = Array.from({ length: 40 }, (_, i) => ({ lens: "35mm F1.4", aperture: i ? 4 : 1.4, focal: 35, iso: 200, shutter: 0.002, captured: "2026-05-04 12:00:00", rating: null, flag: null }));
  const notes = await t.invoke("insights_advice", { photos: shots });
  t.expect(notes.advice.some((n) => n.title.includes("rarely wide open")) && notes.challenges.length >= 2, JSON.stringify(notes).slice(0, 200));
  t.expect(notes.summary?.text.includes("everyday life") && Array.isArray(notes.gear), "the summary and gear: " + JSON.stringify(notes.summary));
  // Split by: two groups side by side (two made-up years).
  const ps = lib.beforePick ?? lib.shown;
  t.expect(ps.length >= 2, `two photos shown (${ps.length}): the suite makes two folders`);
  // The test photos have no exposure info: a made-up aperture draws a bar to click.
  for (const p of ps) p.aperture ??= 2.8;
  {
    const was = ps.map((p) => p.captured);
    ps[0].captured = "2024-05-04 12:00:00";
    ps[1].captured = "2025-05-04 12:00:00";
    insights.split = "year";
    await renderInsights($("library-view"));
    t.expect(document.querySelectorAll(".in-key").length === 2 && document.querySelector(".in-group"), "two years side by side");
    insights.split = null;
    ps.forEach((p, i) => { p.captured = was[i]; });
    await renderInsights($("library-view"));
  }
  const bar = document.querySelector(".in-bar:not(:disabled)");
  t.log(document.querySelector(".in-usual")?.textContent ?? "no usual settings");
  t.expect(bar, "a bar to click");
  {
    bar.click();
    await t.until("the grid with the bar's photos", () => cull.view === "grid" && t.visible("#lib-pick"));
    t.expect(lib.shown.length >= 1 && lib.shown.length <= n, "a part of them");
    // Back returns to Insights, in the library, without the filter.
    navBack();
    await t.until("Insights again", () => cull.view === "insights" && !lib.pick && libraryOn());
    navGo(1);
    await t.until("the bar's photos again", () => cull.view === "grid" && lib.pick);
    t.click("#lib-pick");
    await t.until("all again", () => !lib.pick && $("lib-pick").hidden);
  }
}, {
  cleanup: async () => {
    if (moreShown) await moreToggle();
    await t.until("one folder again", () => lib.shown.length === 1);
  },
});

await t.step("a photo dropped on the map gets a place", async () => {
  t.click('#lib-views [data-view="map"]');
  await t.until("the map", () => document.querySelector("#library-view .map"));
  const p = libPhoto(ui.info.path);
  await placePhotos([p.path], "48.858400,2.294500");
  await t.until("a pin", () => document.querySelectorAll(".map-pin").length > 0);
  const listed = await t.invoke("library_list", { dir: lib.dir, more: [], subfolders: false });
  t.expect(listed.find((q) => q.path === p.path)?.gps?.[0] === 48.8584, "the place in the sidecar");
});

await t.step("the Map moves with a drag, zooms with the wheel, and a short press does nothing", async () => {
  const map = document.querySelector("#library-view .map");
  const m = browse.map;
  const r = map.getBoundingClientRect();
  const at = (dx, dy) => ({ clientX: r.left + 40 + dx, clientY: r.top + 40 + dy, button: 0, pointerId: 7, bubbles: true });
  const press = (dx, dy) => {
    map.dispatchEvent(new PointerEvent("pointerdown", at(0, 0)));
    map.dispatchEvent(new PointerEvent("pointermove", at(dx, dy)));
    map.dispatchEvent(new PointerEvent("pointerup", at(dx, dy)));
  };
  const before = { z: m.z, x: m.x, y: m.y };
  press(2, 1);
  t.expect(m.z === before.z && m.x === before.x && m.y === before.y, "a press under 4 px changes nothing");
  press(100, 0);
  t.expect(Math.abs(m.x - (before.x - 100)) < 1, `dragged 100 px: ${before.x} to ${m.x}`);
  const z0 = m.z;
  const wheel = (init) => map.dispatchEvent(new WheelEvent("wheel", { clientX: r.left + 40, clientY: r.top + 40, bubbles: true, cancelable: true, ...init }));
  const e = new WheelEvent("wheel", { deltaY: -100, clientX: r.left + 40, clientY: r.top + 40, bubbles: true, cancelable: true });
  map.dispatchEvent(e);
  t.expect(m.z > z0 && e.defaultPrevented, `the wheel zooms in: ${z0} to ${m.z}`);
  const x0 = m.x;
  wheel({ deltaX: 30, deltaY: 7.5 });
  t.expect(m.x === x0 + 30, "two fingers on a trackpad move the map");
  t.expect(map.closest("#library-view").scrollLeft === 0 && $("library-grid").scrollLeft === 0 && document.scrollingElement.scrollLeft === 0, "the page doesn't scroll sideways");
  m.z = MAP_MAX_Z;
  wheel({ deltaY: -100 });
  t.expect(m.z <= MAP_MAX_Z, "zoom stops at the tile source's last level");
  for (let i = 0; i < 40; i++) wheel({ deltaY: 100 });
  t.expect(m.z >= MAP_MIN_Z && m.y >= map.clientHeight / 2 - 1 && m.y <= TILE * 2 ** m.z - map.clientHeight / 2 + 1, `zoomed out to the limit: ${m.z}`);
  const z1 = m.z;
  map.dispatchEvent(new MouseEvent("dblclick", { clientX: r.left + 40, clientY: r.top + 40, bubbles: true }));
  t.expect(m.z > z1, "double-click zooms in");
  t.key("Ctrl+=");
  t.expect(m.z > z1 + 1, "Ctrl + zooms the Map");
});

await t.step("Guess places lists guesses to confirm, writing nothing until then", async () => {
  const flow = guessPlacesFlow();
  await t.until("the guesses", () => $("guess-dialog").open && !$("guess-count").textContent.startsWith("Guessing"));
  t.log($("guess-count").textContent);
  const before = lib.shown.filter((p) => p.gps).length;
  $("guess-dialog").close("cancel");
  await flow;
  t.expect(lib.shown.filter((p) => p.gps).length === before, "nothing written on Cancel");
});

await t.step("Remove place takes it out again", async () => {
  select(ui.info.path, "only");
  await placePhotos([ui.info.path], "");
  t.expect(!libPhoto(ui.info.path).gps, "no place");
  t.key("Escape");
  await t.until("the grid", () => cull.view === "grid");
  t.expect(getComputedStyle($("library-view")).display === "none", "the map gone from the screen");
});

await t.step("a place typed or pasted for a photo: numbers, degrees, map links", async () => {
  const cases = [
    ["52.3731, 4.8922", "52.373100,4.892200"],
    ["52°22'23\"N 4°53'32\"E", "52.373056,4.892222"],
    ["https://www.google.com/maps/place/Dam/@52.3731,4.8922,17z", "52.373100,4.892200"],
    ["https://www.openstreetmap.org/?mlat=-33.8568&mlon=151.2153#map=17/-33.8568/151.2153", "-33.856800,151.215300"],
    ["https://maps.apple.com/?ll=40.7484,-73.9857&q=Empire", "40.748400,-73.985700"],
    ["hello", null],
    ["95, 10", null],
  ];
  for (const [text, want] of cases) t.expect(parsePlace(text) === want, `${text} → ${parsePlace(text)}`);
  select(ui.info.path, "only");
  setLibraryView("grid");
  renderPanel();
  const input = $("lib-place");
  input.value = "https://www.google.com/maps/@48.8584,2.2945,15z";
  input.dispatchEvent(new Event("change"));
  await t.until("the place set", () => libPhoto(ui.info.path).gps?.[0] === 48.8584);
  t.click("#lib-place-clear");
  await t.until("and cleared", () => !libPhoto(ui.info.path).gps);
  // Pick…: a map to click, or a search (coordinates here, so nothing is asked online).
  const pick = pickPlace(null, "test");
  await t.until("the picker", () => $("pick-dialog").open && $("pick-map").clientWidth > 0);
  t.expect($("pick-ok").disabled, "nothing to use yet");
  const r = $("pick-map").getBoundingClientRect();
  $("pick-map").dispatchEvent(new PointerEvent("pointerdown", { clientX: r.left + 100, clientY: r.top + 100, button: 0, pointerId: 1, bubbles: true }));
  $("pick-map").dispatchEvent(new PointerEvent("pointerup", { clientX: r.left + 100, clientY: r.top + 100, button: 0, pointerId: 1, bubbles: true }));
  t.expect(picker.pin && !$("pick-ok").disabled && !document.querySelector(".pick-pin").hidden, "a click puts the pin");
  $("pick-search").value = "48.8584, 2.2945";
  await searchPlace();
  t.expect(Math.abs(picker.pin[0] - 48.8584) < 1e-6, "coordinates typed in the search go there");
  $("pick-dialog").close("ok");
  t.expect((await pick) === "48.858400,2.294500", "the place chosen comes back");
});

await t.step("dragging the grid moves through it; a drag doesn't select", async () => {
  const grid = $("library-grid");
  grid.scrollTop = 0;
  librarySelectNone();
  // Folder tiles come first; the photo may be a row further down.
  revealPhoto(lib.shown[0].path);
  // The grid redraws its rows after a change; add room to scroll after that.
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  // (Padding, not a child: the grid redraws its rows once its scroll bar
  // shows, which would take a child away.)
  grid.style.paddingBottom = "4000px";
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const start = grid.scrollTop;
  const cell = grid.querySelector(".lib-cell:not(.lib-dir)");
  const at = cell.getBoundingClientRect();
  const ev = (type, y) => cell.dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: at.left + 20, clientY: y, pointerId: 9, button: 0, pointerType: "mouse" }));
  ev("pointerdown", at.top + 200);
  ev("pointermove", at.top + 180);
  ev("pointermove", at.top - 100);
  ev("pointerup", at.top - 100);
  cell.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await new Promise((r) => setTimeout(r, 50));
  const moved = grid.scrollTop - start;
  grid.style.paddingBottom = "";
  t.expect(moved > 100, `moved down: ${moved}`);
  t.expect(lib.selected.size === 0, "nothing selected");
});

await t.step("the grid shows the folders inside this one first, as tiles; a click opens one", async () => {
  const dir = lib.dir;
  const tile = (name) => [...$("library-grid").querySelectorAll(".lib-dir")].find((c) => c.querySelector(".lib-name").textContent === name);
  await t.until("the more tile", () => tile("more"));
  const cells = [...$("library-grid").querySelectorAll(".lib-cell")];
  t.expect(cells.indexOf(tile("more")) < cells.findIndex((c) => !c.classList.contains("lib-dir")), "before the photos");
  t.expect(tile("more").querySelector(".lib-dir-count").textContent === "1 photo", tile("more").textContent);
  t.click(tile("more").querySelector(".lib-frame"));
  await t.until("the folder more", () => lib.dir !== dir && lib.dir.endsWith("more") && lib.photos.length === 1);
  await t.until("its tiles: only ..", () => lib.dirs.length === 1 && tile(".. (up)"));
  t.click(tile(".. (up)").querySelector(".lib-frame"));
  await t.until("back up", () => lib.dir.replace(/[\\/]+$/, "") === dir.replace(/[\\/]+$/, ""));
  await t.until("the more tile again", () => tile("more"));
});

await t.step("Back in the library returns to the folder before; Forward mirrors it", async () => {
  const dir = lib.dir;
  const same = (a, b) => a.replace(/[\\/]+$/, "") === b.replace(/[\\/]+$/, "");
  const tile = (name) => [...$("library-grid").querySelectorAll(".lib-dir")].find((c) => c.querySelector(".lib-name").textContent === name);
  t.click(tile("more").querySelector(".lib-frame"));
  await t.until("the folder more", () => lib.dir.endsWith("more") && lib.photos.length === 1);
  t.key("Alt+ArrowLeft");
  await t.until("the first folder again", () => same(lib.dir, dir) && lib.photos.length > 0);
  t.expect(libraryOn() && currentTask() === "library", "still the Library");
  t.key("Alt+ArrowRight");
  await t.until("the subfolder again", () => lib.dir.endsWith("more") && lib.photos.length === 1);
  t.key("Alt+ArrowLeft");
  await t.until("the first folder, as the next steps expect", () => same(lib.dir, dir) && tile("more"));
});

await t.step("double-click a folder in the tree: it closes, and opens again", async () => {
  // A stand-in library folder with one folder inside.
  const saved = { roots: tree.roots, folders: tree.folders, open: new Set(tree.open) };
  tree.roots = [{ path: "/photos", offline: false }];
  tree.folders = [{ folder: "/photos/trip", photos: 3 }];
  tree.open = new Set(["/photos"]);
  renderFolderTree();
  const row = () => [...$("tree-list").querySelectorAll(".tree-row")].find((r) => r.dataset.path === "/photos");
  const dbl = () => row().querySelector(".tree-name").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  t.expect($("tree-list").textContent.includes("trip"), "trip shown");
  dbl();
  t.expect(!$("tree-list").textContent.includes("trip"), "closed");
  dbl();
  t.expect($("tree-list").textContent.includes("trip"), "open again");
  Object.assign(tree, saved);
  renderFolderTree();
});

await t.step("Folders | All photos, and Ctrl-click shows more folders together", async () => {
  const dir = lib.dir;
  await setTreeMode(true);
  t.expect(lib.smart === ALL_PHOTOS && $("tree-mode-all").classList.contains("on"), "All photos");
  t.expect($("lib-sort").value === "captured" && $("lib-reverse").checked, "newest first");
  await setTreeMode(false);
  t.expect(!lib.smart && lib.dir === dir && $("tree-mode-folders").classList.contains("on"), "back to the folder");
  const one = lib.photos.length;
  // CI makes it: a folder "more" next to the test photo, with one photo.
  const parent = `${dir}${dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  t.expect(lib.more.includes(parent) && lib.photos.length > one, `two folders: ${lib.photos.length} photos`);
  await toggleTreeFolder(parent);
  t.expect(!lib.more.includes(parent) && lib.photos.length === one, "one folder again");
  $("lib-sort").value = "name";
  $("lib-reverse").checked = false;
  renderLibrary();
});

await t.step("Filter → File: raws only, or JPEGs only (a raw's JPEG twin in its place)", async () => {
  const all = lib.shown.length;
  const f = $("lib-filter-file");
  f.value = "raw";
  f.dispatchEvent(new Event("change"));
  t.expect(lib.shown.every((p) => !/\.(jpe?g|png|tiff?|webp)$/i.test(p.path)), "raws only");
  t.expect($("lib-filter-summary").textContent.includes("1"), `the filter counts: ${$("lib-filter-summary").textContent}`);
  f.value = "jpeg";
  f.dispatchEvent(new Event("change"));
  await t.until("the JPEG list", () => lib.twins?.of === lib.photos);
  t.expect(lib.shown.every((p) => /\.(jpe?g|png|tiff?|webp|heic|heif|avif|jxl|gif|bmp)$/i.test(p.path)), `JPEGs only: ${lib.shown.map((p) => p.name).join(", ")}`);
  f.value = "all";
  f.dispatchEvent(new Event("change"));
  t.expect(lib.shown.length === all, "all again");
  // The toggle: each raw's JPEG when it has one, the rest as they are.
  if ($("lib-prefer-jpeg").checked) t.click("#lib-prefer-jpeg");
  t.click("#lib-prefer-jpeg");
  await t.until("the twins asked for", () => lib.twins?.of === lib.photos);
  t.expect(lib.shown.length === all, `as many photos: ${lib.shown.length}`);
  t.expect($("strip-prefer-jpeg").checked, "the filmstrip's switch follows");
  t.click("#lib-prefer-jpeg");
  t.expect(!$("lib-prefer-jpeg").checked && !$("strip-prefer-jpeg").checked && lib.shown.length === all, "off again");
});

await t.step("JPEG if there is one: the twin JPEG shows its thumbnail", async () => {
  const home = lib.dir;
  const sep = home.includes("\\") ? "\\" : "/";
  // tools/ui-tests.sh makes it: .twin/twin.dng and its twin.jpg.
  await openFolder(`${home}${sep}.twin`);
  await t.until("the twin's folder", () => lib.photos.some((p) => p.path.endsWith("twin.dng")));
  if (!$("lib-prefer-jpeg").checked) t.click("#lib-prefer-jpeg");
  await t.until("the twin in its raw's place", () => lib.shown.some((p) => p.path.endsWith("twin.jpg")));
  const twin = lib.shown.find((p) => p.path.endsWith("twin.jpg")).path;
  await t.until("its thumbnail", () => lib.cells.get(twin)?.querySelector("img")?.getAttribute("src"), 30000);
  t.click("#lib-prefer-jpeg");
  await openFolder(home);
  await t.until("back home", () => lib.dir === home);
});

await t.step("a Lightroom catalogue opens in place: its folder and collection, with its edits, nothing written", async () => {
  const dir = lib.dir;
  const sep = dir.includes("\\") ? "\\" : "/";
  // CI makes it (amb lrcat sample): more/other.dng rated 4, Red, Exposure +1.
  const catalogue = `${dir}${sep}more${sep}Sample.lrcat`;
  t.expect(t.visible("#tree-lr-add"), "the Lightroom + in the Folders panel");
  // Left open by a run that stopped: closed first.
  for (const c of await invoke("lightroom_catalogues")) await invoke("lightroom_close", { path: c.catalogue });
  // tools/ui-tests.sh makes it (amb lrcat sample): a missing one fails.
  const opened = await invoke("lightroom_open", { path: catalogue });
  t.expect(opened.photos === 1 && opened.collections.length === 1, `${opened.photos} photo, ${opened.collections.length} collection`);
  await loadLightroom();
  const rows = [...$("tree-lr-list").querySelectorAll(".tree-row")];
  t.expect(rows.length === 3, `catalogue, folder and collection: ${rows.map((r) => r.textContent).join(" | ")}`);
  // Its folder: the photo with Lightroom's rating, label and edit.
  rows[1].click();
  await t.until("its folder", () => lib.photos.length === 1 && lib.photos[0].path.endsWith("other.dng"));
  const p = lib.photos[0];
  t.expect(p.rating === 4 && p.label === "Red" && p.edited, `from the catalogue: ${JSON.stringify({ rating: p.rating, label: p.label, edited: p.edited })}`);
  // Its collection, shown like one of ours.
  [...$("tree-lr-list").querySelectorAll(".tree-row")][2].click();
  await t.until("the collection", () => lib.lightroom?.name === "Selects" && lib.photos.length === 1 && lib.photos[0].path.endsWith("other.dng"));
  t.expect($("library-folder").textContent === "Lightroom: Selects", $("library-folder").textContent);
  // Closed, the photo is as its own files say.
  await invoke("lightroom_close", { path: opened.catalogue });
  await loadLightroom();
  t.expect($("tree-lr-list").children.length === 0 && t.visible("#tree-lr-empty"), "closed");
  await loadLibrary(dir, []);
});

await t.step("View (V): the photos full screen, ← → and the screen's sides step, Esc ends on the photo got to", async () => {
  const dir = lib.dir;
  const more = `${dir}${dir.includes("\\") ? "\\" : "/"}more`;
  await loadLibrary(dir, [more]);
  t.expect(lib.shown.length >= 2, `${lib.shown.length} photos`);
  select(lib.shown[0].path);
  t.click("#lib-view");
  await t.until("the viewer", () => document.querySelector(".slideshow.viewer") && slides.on);
  t.expect(slides.at === 0 && !document.querySelector('.slideshow [data-do="pause"]'), "from the focused photo, no timer");
  const key = (k) => window.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
  key("ArrowRight");
  await t.until("the next photo", () => slides.at === 1);
  const el = document.querySelector(".slideshow.viewer");
  el.dispatchEvent(new MouseEvent("click", { clientX: innerWidth * 0.1, clientY: innerHeight / 2, bubbles: true }));
  await t.until("back by the left side", () => slides.at === 0);
  await t.until("the picture", () => vz.z.fitted());
  el.dispatchEvent(new MouseEvent("click", { clientX: innerWidth / 2, clientY: innerHeight / 2, bubbles: true }));
  t.expect(slides.on, "a click in the middle doesn't end it");
  // It zooms in there, as Develop does; a wheel and Ctrl − zoom too; a click goes back.
  t.expect(vz.z.s > 1 && el.classList.contains("zoomed"), `zoomed by a click: ${vz.z.s}`);
  el.dispatchEvent(new MouseEvent("click", { clientX: innerWidth / 2, clientY: innerHeight / 2, bubbles: true }));
  t.expect(vz.z.s === 1, "back to the whole photo");
  el.dispatchEvent(new WheelEvent("wheel", { deltaY: -100, deltaMode: 0, clientX: innerWidth / 3, clientY: innerHeight / 3, bubbles: true, cancelable: true }));
  t.expect(Math.abs(vz.z.s - 1.25) < 0.01, `a wheel notch zooms: ${vz.z.s}`);
  el.dispatchEvent(new WheelEvent("wheel", { deltaY: -10, ctrlKey: true, clientX: innerWidth / 2, clientY: innerHeight / 2, bubbles: true, cancelable: true }));
  t.expect(vz.z.s > 1.3, `a pinch zooms: ${vz.z.s}`);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "0", ctrlKey: true, bubbles: true }));
  t.expect(vz.z.s === 1, "Ctrl 0 fits");
  el.dispatchEvent(new MouseEvent("click", { clientX: innerWidth * 0.9, clientY: innerHeight / 2, bubbles: true }));
  await t.until("on by the right side", () => slides.at === 1 && slides.shown === slides.list[1]); // a rating goes to the photo drawn, not the one loading
  // Rating, flag and keywords while viewing; the info panel shows the shot.
  const shown = slides.list[1];
  key("3");
  await t.until("rated 3", () => shown.rating === 3);
  t.expect(lib.photos.find((p) => p.path === shown.path)?.rating === 3, "the library has it too");
  t.expect(document.querySelector(".ss-where").textContent.includes("★★★"), `the bar shows it: ${document.querySelector(".ss-where").textContent}`);
  key("p");
  await t.until("picked", () => shown.flag === "pick");
  // (Open or shut as last time: shut first.)
  if (!document.querySelector(".ss-info").hidden) key("i");
  key("i");
  await t.until("the info panel", () => !document.querySelector(".ss-info").hidden && document.querySelector(".ss-info dl"));
  t.expect(document.querySelector(".ss-info").textContent.includes("Camera"), "the shot");
  const input = document.querySelector(".ss-info input");
  input.value = "viewer-test";
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await t.until("the keyword", () => shown.keywords?.includes("viewer-test") && document.querySelector(".ss-chip"));
  t.expect(slides.at === 1, "typing didn't step");
  [...document.querySelectorAll(".ss-chip")].find((c) => c.textContent.includes("viewer-test")).querySelector("button").click();
  await t.until("the keyword gone", () => !shown.keywords?.includes("viewer-test"));
  key("0");
  key("u");
  await t.until("back as it was", () => !shown.rating && !shown.flag);
  key("i");
  t.expect(document.querySelector(".ss-info").hidden, "I hides the panel");
  // Turning: the bar's button, then Ctrl+[ back; written in the sidecar.
  const orientation = async () => (await invoke("library_set_info", { paths: [shown.path], change: {} })).updates[0].info.orientation ?? 1;
  const before = await orientation();
  const src = () => document.querySelector(".slideshow .ss-img.shown")?.src;
  const was = src();
  document.querySelector('.slideshow [data-do="right"]').click();
  await t.until("shown turned", () => src() && src() !== was, 20000);
  t.expect((await orientation()) !== before, "rotated right");
  t.expect(slides.at === 1, "still on the same photo");
  const turned = src();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "[", ctrlKey: true, bubbles: true }));
  await t.until("shown back", () => src() && src() !== turned, 20000);
  t.expect((await orientation()) === before, "Ctrl+[ turns it back");
  const at = slides.list[1].path;
  key("Escape");
  await t.until("the viewer gone", () => !slides.on && !document.querySelector(".slideshow"));
  t.expect(lib.focus === at && lib.selected.has(at), "the photo got to is selected");
  await loadLibrary(dir, []);
});

await t.step("Rotate right in the library turns the selected photo, written in its sidecar; Rotate left turns it back", async () => {
  const path = lib.shown[0].path;
  select(path);
  const orientation = async () => (await invoke("library_set_info", { paths: [path], change: {} })).updates[0].info.orientation ?? 1;
  const start = await orientation();
  t.key("Ctrl+]");
  await t.until("turned", async () => (await orientation()) !== start, 20000);
  t.key("Ctrl+[");
  await t.until("back", async () => (await orientation()) === start, 20000);
});

await t.step("Sync negative roll asks how: scenes, odd frames, a baseline frame", async () => {
  const parent = `${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  await t.until("both folders", () => lib.shown.length >= 2);
  lib.selected = new Set(lib.shown.map((p) => p.path));
  lib.focus = ui.info.path;
  const flow = syncNegativeRoll();
  await t.until("the dialog", () => $("roll-dialog").open);
  t.expect($("roll-scenes").checked && $("roll-odd").checked && !$("roll-own-midtone").checked, "scenes and odd frames on");
  t.expect(!$("roll-baseline").disabled && $("roll-baseline-label").textContent.includes(fileName(ui.info.path)), $("roll-baseline-label").textContent);
  // Cancelled: the test photos are not negatives, and later scripts use them.
  $("roll-dialog").close("cancel");
  await flow;
  t.expect(!ui.settings["amb:NegativeConvert"], "nothing changed");
  await toggleTreeFolder(parent);
  lib.selected.clear();
});

await t.step("Best in each burst: the best marked with why, the rest dimmed; Done clears it", async () => {
  const parent = `${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  await t.until("both folders", () => lib.shown.length >= 2);
  renderLibrary();
  const paths = lib.shown.map((p) => p.path).filter((p) => lib.cells.has(p)).slice(0, 2);
  t.expect(paths.length === 2, `two photos on screen: ${lib.shown.length} shown, ${lib.cells.size} drawn`);
  // The real search: these two weren't taken in one burst.
  const found = await t.invoke("library_best_in_bursts", { paths, burstSeconds: 2 });
  t.expect(Array.isArray(found.bursts) && found.faces === false, JSON.stringify(found));
  // A burst as it would come back.
  bcull.bursts = [[...paths]];
  bcull.notes = new Map([[paths[0], "sharpest"], [paths[1], "soft"]]);
  bcull.faces = false;
  setCull(true);
  const cell = (p) => lib.cells.get(p);
  t.expect(cell(paths[0]).classList.contains("cull-best") && cell(paths[1]).classList.contains("cull-rest"), "best marked, the rest dimmed");
  t.expect(cell(paths[0]).querySelector(".lib-cull").textContent.includes("sharpest"), "says why");
  t.expect(t.visible("#cull-bar") && $("cull-text").textContent.includes("YuNet"), $("cull-text").textContent);
  cell(paths[1]).querySelector(".lib-cull").click();
  t.expect(bcull.best.has(paths[1]) && cell(paths[0]).classList.contains("cull-rest"), "a click keeps that one instead");
  t.click("#cull-done");
  t.expect(!t.visible("#cull-bar") && !cell(paths[0]).classList.contains("cull-rest") && !cell(paths[1]).querySelector(".lib-cull"), "Done clears it");
  t.expect(KEY_ACTIONS.some((a) => a.id === "best-in-bursts"), "a command, for search");
  await toggleTreeFolder(parent);
});

await t.step("Contact sheet: the selection as film strips on a page", async () => {
  lib.selected = new Set(lib.shown.map((p) => p.path));
  const flow = contactSheetFlow();
  await t.until("the dialog", () => $("contact-dialog").open);
  $("contact-title").value = "Test roll";
  $("contact-dialog").close("ok");
  $("toast").hidden = true;
  await flow;
  t.expect($("toast").textContent.startsWith("Saved the contact sheet"), `the note: ${$("toast").textContent}`);
  lib.selected.clear();
});

await t.step("Smart search without a search model says where to get one; the grid stays as it was", async () => {
  const before = lib.shown.length;
  $("lib-search").value = "a ship at sea";
  $("toast").hidden = true;
  await smartSearch();
  t.expect(!lib.found && $("toast").textContent.includes("AI models"), `the note: ${$("toast").textContent}`);
  $("lib-search").value = "";
  renderLibrary();
  t.expect(lib.shown.length === before, "the same photos shown");
}, { expectError: /search model|AI models/ });

// Takes the applied preset off again: later steps and scripts use the same photos.
// The open photo with the editor's own undo; the others in their files.
let presetPaths = null;
const presetTakeOff = async () => {
  const paths = presetPaths;
  presetPaths = null;
  const others = paths.filter((p) => p !== ui.info.path);
  if (others.length) await t.invoke("apply_to_photos", { paths: others, label: "undo", commands: [{ cmd: "undo" }] });
  if (paths.includes(ui.info.path)) await run([{ cmd: "undo" }]);
};
await t.step("right-click in the library: a preset onto the selected photos, one step each", async () => {
  lib.selected = new Set(lib.shown.map((p) => p.path));
  const paths = [...lib.selected];
  const cell = document.querySelector(".lib-cell:not(.lib-dir)");
  cell.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 60, clientY: 60 }));
  const items = [...document.querySelectorAll(".ctx-menu button")].map((b) => b.textContent);
  document.querySelector(".ctx-menu")?.remove();
  t.expect(items.some((i) => i.startsWith("Apply a preset")) && items.some((i) => i.startsWith("Export")), items.join(", "));
  // A preset made for the test (a fresh setup has none): Exposure +1.
  await run([{ cmd: "set_param", name: "Exposure2012", value: 1 }], "test");
  ui.presets = await t.invoke("save_preset", { name: "Test brighter", group: "Tests" });
  await run([{ cmd: "undo" }]);
  const flow = presetsOnPhotos(paths);
  await t.until("the picker", () => $("preset-pick-dialog").open);
  const first = $("preset-pick-list").querySelector("button");
  t.expect(first, "presets to pick from");
  first.click();
  presetPaths = paths;
  await flow;
  t.expect($("toast").textContent.includes("applied to"), `the note: ${$("toast").textContent}`);
  await presetTakeOff();
  t.expect(!ui.settings.Exposure2012, `the photo as it was: ${ui.settings.Exposure2012}`);
}, {
  cleanup: async () => {
    if (presetPaths) await presetTakeOff();
    lib.selected.clear();
  },
});

await t.step("Convert raws: Like … picks which edited photo to match", async () => {
  const parent = `${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  await t.until("both folders", () => lib.shown.length >= 2);
  const [a, b] = lib.shown.slice(0, 2);
  const was = [a.edited, b.edited];
  a.edited = b.edited = true;
  lib.selected.clear();
  lib.focus = a.path;
  const flow = convertRawsFlow();
  await t.until("the dialog", () => $("convert-dialog").open);
  const picks = [...$("convert-like-pick").querySelectorAll("button")];
  t.expect(picks.length === 2 && picks[0].classList.contains("current"), `${picks.length} to pick from`);
  picks[1].click();
  t.expect($("convert-like-label").textContent.includes(fileName(b.path)) && picks[1].classList.contains("current"), $("convert-like-label").textContent);
  t.expect($("convert-dialog").querySelector("form").convert_look.value === "like", "picking one chooses Like");
  $("convert-dialog").querySelector("form").convert_look.value = "camera";
  $("convert-dialog").close("cancel");
  await flow;
  [a.edited, b.edited] = was;
  await toggleTreeFolder(parent);
});

await t.step("Convert raws: the photos shown to JPEGs, on Auto", async () => {
  lib.selected.clear();
  const flow = convertRawsFlow();
  await t.until("the dialog", () => $("convert-dialog").open);
  t.expect($("convert-like").disabled || lib.focus, "Like needs a photo picked first");
  t.expect($("convert-style").disabled === !$("convert-style-name").options.length, "A style is offered only when styles are saved");
  $("convert-dialog").querySelector("form").convert_look.value = "auto";
  // The test photos' own edits stay as they are, for the later steps and scripts.
  $("convert-edits").checked = false;
  $("convert-dialog").close("ok");
  $("toast").hidden = true;
  await flow;
  t.expect($("toast").textContent.includes("JPEG") && !$("toast").classList.contains("error"), `the note: ${$("toast").textContent}`);
});

await t.step("Rated photos shows every rated photo, best first", async () => {
  select(ui.info.path, "only");
  await libraryChange({ rating: 4 });
  $("lib-source").value = RATED;
  $("lib-source").dispatchEvent(new Event("change"));
  await t.until("all photos", () => lib.smart === ALL_PHOTOS && lib.photos.length > 0, 30000);
  t.expect($("lib-filter-rating").value === "1" && $("lib-sort").value === "rating", "one star and up, by rating");
  t.expect(lib.shown.every((p) => (p.rating ?? 0) >= 1), "only rated photos");
  t.expect($("lib-source").value === RATED, "the list says Rated photos");
  await showCollection("");
  $("lib-filter-rating").value = "0";
  $("lib-sort").value = "name";
  renderLibrary();
  await t.until("the folder", () => libPhoto(ui.info.path));
  select(ui.info.path, "only");
  await libraryChange({ rating: 0 });
});

await t.step("Auto-advance: a rating from the keyboard goes on to the next photo", async () => {
  const parent = `${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  const order = lib.shown.map((p) => p.path);
  t.expect(order.length >= 2, `two photos: ${order.length}`);
  $("settings-auto-advance").checked = true;
  $("settings-auto-advance").dispatchEvent(new Event("change"));
  select(order[0], "only");
  await rateKey(2);
  await t.until("the next photo selected", () => lib.focus === order[1] && libraryTargets().length === 1);
  t.expect(libPhoto(order[0]).rating === 2, "the first rated");
  $("settings-auto-advance").checked = false;
  $("settings-auto-advance").dispatchEvent(new Event("change"));
  select(order[0], "only");
  await rateKey(0);
  t.expect(lib.focus === order[0], "off: it stays");
  await toggleTreeFolder(parent);
  select(ui.info.path, "only");
});

await t.step("the library runs a slideshow; Esc ends it", async () => {
  t.key("Ctrl+Enter");
  await t.until("the Slideshow dialog", () => $("slideshow-dialog").open);
  const f = $("slideshow-form").elements;
  f.fullscreen.checked = false;
  f.effect.value = "random";
  f.seconds.value = 1;
  t.click("#slideshow-start");
  await t.until("a photo on screen", () => document.querySelector(".slideshow .ss-img.shown")?.src);
  t.key(" ");
  t.expect(slides.paused, "Space pauses");
  t.key("Escape");
  t.expect(!document.querySelector(".slideshow") && !slides.on, "Esc ends it");
});

await t.step("Develop opens the library's photo, from another folder too", async () => {
  const first = ui.info.path;
  const parent = `${lib.dir}${lib.dir.includes("\\") ? "\\" : "/"}more`;
  await toggleTreeFolder(parent);
  const other = lib.shown.find((p) => p.path !== first);
  t.expect(other, "a second photo shown");
  select(other.path, "only");
  await switchTask("develop");
  await t.until("the other photo in the editor", () => !libraryOn() && ui.info?.path === other.path, 60000);
  await switchTask("library");
  await libraryOpen(first);
  await t.until("the first photo again", () => ui.info?.path === first, 60000);
  await switchTask("library");
  // The view bar: Grid, Insights, Timeline, Map, Compare; no Loupe (E zooms the grid to one photo).
  const order = [...document.querySelectorAll("#lib-views button")].map((b) => b.dataset.view).join();
  t.expect(order === "grid,insights,timeline,map,compare", `the view bar: ${order}`);
  t.expect(!document.querySelector('#lib-views [data-view="loupe"]'), "no Loupe button");
  setLibraryView("compare");
  const shownImgs = () => [...$("library-view").querySelectorAll(".cull-frame img")];
  const scaleOf = (img) => Number(/scale\(([\d.]+)\)/.exec(img.style.transform)?.[1] ?? 1);
  const lv = $("library-view").getBoundingClientRect();
  // In the library the zoom keys don't wait for a photo open in Develop.
  t.expect(["zoom-in", "zoom-out", "zoom-fit"].every((id) => !needsPhoto(KEY_ACTIONS.find((a) => a.id === id))), "zoom keys need no open photo in the library");
  // Compare splits either way: the candidate below puts the tiles in one column.
  await t.until("both pictures", () => shownImgs().length === 2 && shownImgs().every((i) => i.naturalWidth));
  $("library-view").dispatchEvent(new WheelEvent("wheel", { deltaY: -100, deltaMode: 0, clientX: lv.left + 40, clientY: lv.top + 40, bubbles: true, cancelable: true }));
  const [za, zb] = shownImgs();
  t.expect(scaleOf(za) > 1 && za.style.transform === zb.style.transform, `compare zooms both together: ${za.style.transform} | ${zb.style.transform}`);
  cull.zoom.reset();
  const was = cull.split;
  document.querySelector('.compare-split [data-split="down"]').click();
  const [a, b] = [...$("library-view").querySelectorAll(".cull-tile")].map((x) => x.getBoundingClientRect());
  t.expect(b.top >= a.bottom - 4 && Math.abs(a.left - b.left) < 4, "the candidate below the select");
  document.querySelector('.compare-split [data-split="left"]').click();
  const tiles = [...$("library-view").querySelectorAll(".cull-tile")];
  t.expect(tiles[0].dataset.path === cull.candidate && tiles[0].getBoundingClientRect().left < tiles[1].getBoundingClientRect().left, "the candidate on the left");
  setCompareSplit(was);
  setLibraryView("grid");
  if (lib.more.includes(parent)) await toggleTreeFolder(parent);
  t.expect(libraryOn() && !lib.more.length, "back in the library, one folder");
});

await t.step("the editor gets its top bar back", async () => {
  await toggleLibrary(false);
  t.expect(document.querySelector(".topbar").getBoundingClientRect().height > 30, "the top bar");
  t.expect(document.querySelector(".topbar").contains($("task-bar")), "the tasks in it");
  t.key("Ctrl+Enter");
  t.expect(!$("slideshow-dialog").open, "no slideshow in the editor");
});

await t.step("one change reaches the grid and the filmstrip", async () => {
  await openFolder(dirOf(ui.info.path));
  await t.until("the grid", () => libraryOn() && lib.cells.has(ui.info.path));
  const path = ui.info.path;
  const was = libPhoto(path).rating ?? null;
  photoChanged(path, { rating: 4 });
  t.expect(libPhoto(path).rating === 4, "the library's copy");
  t.expect(lib.cells.get(path).querySelector(".lib-stars").textContent === "★★★★", "the grid cell");
  t.expect(strip.photos.find((p) => p.path === path)?.rating === 4, "the filmstrip's copy");
  photoChanged(path, { rating: was });
});
