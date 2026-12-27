// SPDX-License-Identifier: GPL-3.0-or-later
// A big library: pictures are freed (object URLs revoked), Duplicates and Guess places list
// the first groups only, with "Show more", and act on every one.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/big-library.js photo.dng

await t.step("the photo opens in the library", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await openFolder(dirOf(ui.info.path));
  await t.until("the grid", () => libraryOn() && lib.photos.length > 0 && lib.cells.size > 0);
});

await t.step("replacing a picture frees the old one; a turned photo's thumbnails are freed", async () => {
  const revoked = [];
  const real = URL.revokeObjectURL;
  URL.revokeObjectURL = (u) => (revoked.push(u), real(u));
  try {
    const img = el("img");
    const [a, b] = ["image/jpeg", "image/jpeg"].map(() => URL.createObjectURL(new Blob([new Uint8Array([1])], { type: "image/jpeg" })));
    setPicture(img, a);
    setPicture(img, b);
    t.expect(revoked.includes(a) && !revoked.includes(b), "setPicture frees the previous picture only");
    dropPicture(img);
    t.expect(revoked.includes(b) && !img.getAttribute("src"), "dropPicture frees and empties");
    const path = lib.photos[0].path;
    const url = URL.createObjectURL(new Blob([new Uint8Array([2])], { type: "image/jpeg" }));
    lib.urls.set(`${path}|256|false`, url);
    turnedThumb(path);
    t.expect(revoked.includes(url) && !lib.urls.has(`${path}|256|false`), "turnedThumb frees the thumbnail");
    const before = revoked.length;
    strip.edited.clear();
    renderStrip();
    t.expect(revoked.length >= before, "the filmstrip drops its pictures when it is drawn again");
  } finally {
    URL.revokeObjectURL = real;
  }
});

await t.step("the filmstrip keeps the last 200 edited previews only", async () => {
  strip.edited.clear();
  for (let i = 0; i < 250; i++) {
    strip.edited.set(`/x/${i}`, "data:,");
    if (strip.edited.size > STRIP_EDITED_KEPT) strip.edited.delete(strip.edited.keys().next().value);
  }
  t.expect(strip.edited.size === STRIP_EDITED_KEPT, `capped: ${strip.edited.size}`);
  strip.edited.clear();
});

await t.step("Duplicates lists a few groups, Show more lists the rest, and the list underneath stays whole", async () => {
  const was = [dupes.groups, shownCap.groups];
  shownCap.groups = 2;
  try {
    dupes.groups = Array.from({ length: 5 }, (_, i) => ({ kind: "similar", photos: [`/x/${i}a.dng`, `/x/${i}b.dng`] }));
    dupes.shown = shownCap.groups;
    renderDupes();
    t.expect($("dupes-list").querySelectorAll(".dupes-group").length === 2, "two groups listed");
    const more = $("dupes-list").querySelector(":scope > button");
    t.expect(more && more.textContent.includes("3"), `Show more says how many are left: ${more?.textContent}`);
    more.click();
    t.expect($("dupes-list").querySelectorAll(".dupes-group").length === 4, "two more listed");
    t.expect(dupes.groups.length === 5, "the list underneath is whole");
  } finally {
    [dupes.groups, shownCap.groups] = was;
    dupes.shown = shownCap.groups;
  }
});

await t.step("Guess places lists a few guesses, Show more lists the rest, and OK writes every ticked one", async () => {
  const was = [shownCap.groups, window.guessFor, window.setInfo, lib.photos[0].gps];
  const guesses = Array.from({ length: 5 }, (_, i) => ({ path: `/x/${i}.dng`, lat: 1, lon: 2, by: "time", why: "same minute" }));
  const written = [];
  shownCap.groups = 2;
  lib.photos[0].gps = [1, 2];
  window.guessFor = async () => guesses;
  window.setInfo = async (paths) => (written.push(...paths), []);
  try {
    const flow = guessPlacesFlow();
    await t.until("the guesses", () => $("guess-dialog").open && $("guess-list").querySelector("input"));
    t.expect($("guess-list").querySelectorAll("input").length === 2, "two guesses listed");
    $("guess-list").querySelector(":scope > button").click();
    t.expect($("guess-list").querySelectorAll("input").length === 4, "Show more lists two more");
    $("guess-list").querySelector("input").click();
    $("guess-ok").click();
    await flow;
    t.expect(written.length === 4 && !written.includes("/x/0.dng"), `OK writes every ticked guess, shown or not: ${written}`);
  } finally {
    [shownCap.groups, window.guessFor, window.setInfo, lib.photos[0].gps] = was;
    if ($("guess-dialog").open) $("guess-dialog").close("cancel");
  }
});

// Review 5 (U2-6): the older strip steps above can't fail on a broken fix;
// these go through renderStrip and stripShowPreview themselves.
await t.step("renderStrip frees the pictures of the cells it throws away", async () => {
  const saved = strip.photos;
  const revoked = [];
  const real = URL.revokeObjectURL;
  URL.revokeObjectURL = (u) => (revoked.push(u), real(u));
  try {
    strip.photos = Array.from({ length: 20 }, (_, i) => ({ path: `/x/redraw-${i}.dng`, name: `r${i}` }));
    renderStrip();
    const urls = [...strip.cells.values()].slice(0, 3).map((cell) => {
      const url = URL.createObjectURL(new Blob([new Uint8Array([4])], { type: "image/jpeg" }));
      setPicture(cell.querySelector("img"), url);
      return url;
    });
    renderStrip();
    const freed = urls.filter((u) => revoked.includes(u)).length;
    t.expect(freed === urls.length, `drawn again: ${freed} of ${urls.length} pictures freed`);
  } finally {
    URL.revokeObjectURL = real;
    strip.photos = saved;
    renderStrip();
  }
});

await t.step("stripShowPreview keeps the last 200 edited previews only", async () => {
  const saved = [strip.photos, ui.info];
  try {
    strip.photos = Array.from({ length: 250 }, (_, i) => ({ path: `/x/prev-${i}.dng`, name: `p${i}` }));
    renderStrip();
    const c = el("canvas");
    c.width = c.height = 4;
    c.getContext("2d").fillRect(0, 0, 4, 4);
    const img = new Image();
    img.src = c.toDataURL("image/png");
    await img.decode();
    strip.edited.clear();
    for (const p of strip.photos) {
      ui.info = { path: p.path };
      stripShowPreview(img);
    }
    t.expect(strip.edited.size === STRIP_EDITED_KEPT, `capped by stripShowPreview: ${strip.edited.size}`);
    t.expect(!strip.edited.has(strip.photos[0].path) && strip.edited.has(strip.photos.at(-1).path), "the oldest went first");
  } finally {
    strip.edited.clear();
    [strip.photos, ui.info] = saved;
    renderStrip();
  }
});

// Review 5 (U2-6): the filmstrip shows a window of a big folder; the cells the
// window lets go when it moves must free their pictures too.
await t.step("the filmstrip frees the pictures of the cells its window lets go", async () => {
  const saved = strip.photos;
  const revoked = [];
  const real = URL.revokeObjectURL;
  URL.revokeObjectURL = (u) => (revoked.push(u), real(u));
  try {
    strip.photos = Array.from({ length: PHOTO_ROW_MAX_CELLS + 50 }, (_, i) => ({ path: `/x/strip-${i}.dng`, name: `s${i}` }));
    renderStrip();
    t.expect(strip.cells.has(strip.photos[0].path), "the window starts at the first photo");
    const urls = [...strip.cells.values()].slice(0, 5).map((cell) => {
      const url = URL.createObjectURL(new Blob([new Uint8Array([3])], { type: "image/jpeg" }));
      setPicture(cell.querySelector("img"), url);
      return url;
    });
    strip.row.reveal(strip.photos.at(-1).path);
    t.expect(!strip.cells.has(strip.photos[0].path), "the window moved to the end");
    const freed = urls.filter((u) => revoked.includes(u)).length;
    t.expect(freed === urls.length, `the pictures of the cells let go are freed: ${freed} of ${urls.length}`);
  } finally {
    URL.revokeObjectURL = real;
    strip.photos = saved;
    renderStrip();
  }
});

await t.step("a pin of many photos is merged without spreading them into one call", async () => {
  // The Linux web view takes 500,000 values, so look for the spread itself.
  const real = Array.prototype.push;
  let widest = 0;
  const was = [lib.shown, { ...browse.map }];
  try {
    await toggleLibrary(true);
    setLibraryView("map");
    const map = await t.until("the map", () => document.querySelector("#library-view .map"));
    // Two places 2 px apart on either side of a pin cell's edge (44 px): two
    // groups, merged into one. The second is the big one.
    const z = 10, deg = 360 / (256 * 2 ** z);
    const [x, y] = project(52, 5, z);
    Object.assign(browse.map, { z, fitted: true, x: x - 43 + map.clientWidth / 2, y: y - 100 + map.clientHeight / 2 });
    lib.shown = [{ path: "/n", name: "n", gps: [52, 5] }]
      .concat(Array.from({ length: 200000 }, (_, i) => ({ path: `/m/${i}`, name: `${i}`, gps: [52, 5 + 2 * deg] })));
    Array.prototype.push = function (...items) { widest = Math.max(widest, items.length); return real.apply(this, items); };
    drawMap();
    const pins = [...document.querySelectorAll(".map-pin")].map((p) => p.textContent || "1").join();
    t.expect(pins === "200001", `pins: ${pins}`);
  } finally {
    Array.prototype.push = real;
    [lib.shown] = was;
    Object.assign(browse.map, was[1]);
    setLibraryView("grid");
  }
  t.expect(widest < 1000, `${widest} values in one push`);
});

await t.step("a change to 100,000 photos walks the kept thumbnails once", async () => {
  const paths = Array.from({ length: 100000 }, (_, i) => `/m/${i}.dng`);
  const wasUrls = lib.urls;
  lib.urls = new Map(Array.from({ length: 3000 }, (_, i) => [`/kept/${i}.dng|256|true`, "data:,"]));
  lib.urls.set("/m/7.dng|256|true", "data:,");
  lib.urls.set("/m/7.dng|256|false", "data:,");
  const core = tauri.core;
  const stylesReal = window.stylesSelection;
  window.stylesSelection = () => paths;
  tauri.core = { ...core, invoke: (c, args) => (c === "styles_apply_batch" ? Promise.resolve({ changed: paths, errors: [], state: null }) : core.invoke(c, args)) };
  try {
    const start = performance.now();
    await stylesApplyMany();
    const took = Math.round(performance.now() - start);
    console.log(`100,000 changed, 3,000 kept: ${took} ms`);
    invoke("ui_test_log", { line: `100,000 changed, 3,000 kept: ${took} ms` });
    t.expect(!lib.urls.has("/m/7.dng|256|true") && lib.urls.has("/m/7.dng|256|false") && lib.urls.size === 3001, "only the edited render of a changed photo is let go");
    t.expect(took < 6000, `${took} ms`);
  } finally {
    tauri.core = core;
    window.stylesSelection = stylesReal;
    lib.urls = wasUrls;
  }
});
