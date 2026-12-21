// SPDX-License-Identifier: GPL-3.0-or-later
// Develop: an answer from Rust that comes late must not overwrite a newer one:
// the filmstrip's folder list, Match look after Cancel, the preset library's pictures.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/late-answers.js photo.dng

// Answers some commands through `answers[cmd](args)`; the rest go to Rust. Call the result to put the real ones back.
// (tauri.core is frozen, so the whole object is swapped.)
const stubCommands = (answers) => {
  const core = tauri.core;
  tauri.core = { ...core, invoke: (c, args) => (Object.hasOwn(answers, c) ? answers[c](args) : core.invoke(c, args)) };
  return () => { tauri.core = core; };
};

await t.step("a slow folder list does not replace a newer one in the filmstrip", async () => {
  await t.until("the photo", () => ui.info, 60000);
  const here = ui.info.path;
  let release;
  const held = new Promise((r) => (release = r));
  let calls = 0;
  const restore = stubCommands({ folder_photos: () => (calls++ === 0 ? held : Promise.resolve([{ path: "/fast/b.dng", name: "b.dng" }])) });
  try {
    const slow = loadFolder("/slow/a.dng", true);
    await loadFolder("/fast/b.dng", true);
    release([{ path: "/slow/a.dng", name: "a.dng" }]);
    await slow;
  } finally { restore(); }
  t.expect(strip.photos.length === 1 && strip.photos[0].path === "/fast/b.dng", `the newer list stays: ${JSON.stringify(strip.photos.map((p) => p.path))}`);
  await loadFolder(here, true);
  t.expect(strip.photos.some((p) => p.path === here), "the open photo's folder is back");
});

await t.step("Cancel in Match look: the late result paints nothing", async () => {
  let release;
  const held = new Promise((r) => (release = r));
  const found = { lines: [], commands: [{ cmd: "set_param", name: "Exposure2012", value: 1.5 }], before: 1, after: 1, renders: 1, reasons: [] };
  const restore = stubCommands({ pick_references: () => Promise.resolve(["/x/ref.jpg"]), match_look: () => held.then(() => found) });
  try {
    const flow = matchFlow();
    await t.until("the dialog", () => $("match-dialog").open);
    $("match-dialog").close();
    await flow;
    release();
    await t.sleep(200);
  } finally { restore(); }
  t.expect(!("Exposure2012" in ui.overrides), `nothing painted: ${JSON.stringify(ui.overrides)}`);
});

await t.step("the preset library makes its pictures again for a new Amount, and ids with quotes work", async () => {
  const items = [{ id: 'a"b', name: "Quoted", group: "g", description: "", path: "/x/q.xmp", installed: false }];
  const amounts = [];
  const pic = "data:image/gif;base64,R0lGODlhAQABAAAAACw=";
  const restore = stubCommands({
    preset_library: () => Promise.resolve(items),
    preset_thumbnails: (args) => (amounts.push(args.amount), Promise.resolve(args.paths.map(() => pic))),
  });
  try {
    await openPresetLibrary();
    await t.until("the first pictures", () => amounts.length >= 1);
    $("preset-amount").value = "50";
    $("preset-amount").dispatchEvent(new Event("change"));
    await t.until("pictures for Amount 50", () => amounts.includes(50));
  } finally {
    restore();
    $("preset-amount").value = "100";
    closePresetLibrary();
  }
});

// Closing a window ends what it was waiting for: the answer of a closed run
// must not show in the window opened next (U3-11).
const heldCall = () => {
  let release;
  const held = new Promise((r) => (release = r));
  let calls = 0;
  return { release, next: (fast) => (calls++ === 0 ? held : fast) };
};

await t.step("a late Clean up answer does not fill a window opened again", async () => {
  await toggleLibrary(true);
  await t.until("the grid", () => libPhoto(ui.info.path));
  const h = heldCall();
  const old = { path: ui.info.path, reasons: [{ kind: "rejected" }] };
  const restore = stubCommands({ library_cleanup: () => h.next(new Promise(() => {})) });
  try {
    openCleanup();
    const run = findCleanup();
    $("clean-dialog").close();
    openCleanup();
    h.release([old]);
    await run;
    await t.sleep(100);
    t.expect(clean.found.length === 0 && $("clean-review").hidden, `the new window shows nothing from the old run: ${clean.found.length} found`);
    t.expect($("clean-status").textContent === "", `status stays empty: "${$("clean-status").textContent}"`);
  } finally { restore(); $("clean-dialog").close(); }
});

await t.step("a late duplicates answer does not fill a window opened again", async () => {
  const h = heldCall();
  const restore = stubCommands({ library_find_duplicates: () => h.next(new Promise(() => {})) });
  try {
    openDuplicates();
    const run = findDuplicates();
    $("dupes-dialog").close();
    openDuplicates();
    h.release([{ kind: "same", photos: [ui.info.path, "/x/b.dng"] }]);
    await run;
    await t.sleep(100);
    t.expect(dupes.groups.length === 0 && $("dupes-list").children.length === 0, `no groups from the old run: ${dupes.groups.length}`);
    t.expect($("dupes-status").textContent === "", `status stays empty: "${$("dupes-status").textContent}"`);
  } finally { restore(); $("dupes-dialog").close(); }
});

await t.step("a late duplicates error does not show in a window opened again", async () => {
  const h = heldCall();
  const restore = stubCommands({ library_find_duplicates: () => h.next(new Promise(() => {})) });
  try {
    openDuplicates();
    const run = findDuplicates();
    $("dupes-dialog").close();
    openDuplicates();
    h.release(Promise.reject("old run failed"));
    await run;
    await t.sleep(100);
    t.expect($("dupes-status").textContent === "", `no error line from the old run: "${$("dupes-status").textContent}"`);
  } finally { restore(); $("dupes-dialog").close(); }
});

const guessCase = async (name, again) => {
  const was = [window.guessFor, lib.photos[0].gps];
  const h = heldCall();
  const g = (p) => [{ path: `/x/${p}.dng`, lat: 1, lon: 2, by: "time", why: "same minute" }];
  window.guessFor = () => h.next(Promise.resolve(g("new")));
  lib.photos[0].gps = [1, 2];
  let first, second;
  try {
    first = guessPlacesFlow();
    await t.until("the dialog", () => $("guess-dialog").open);
    second = again(first);
    await t.until("the new guesses", () => $("guess-list").textContent.includes("new.dng"));
    h.release(g("old"));
    await t.sleep(100);
    t.expect(!$("guess-list").textContent.includes("old.dng"), `${name}: the old answer is not listed`);
    t.expect(!$("guess-ok").disabled, `${name}: OK is on for the newer guesses`);
  } finally {
    [window.guessFor, lib.photos[0].gps] = was;
    if ($("guess-dialog").open) $("guess-dialog").close("cancel");
    await first;
    await second;
  }
};

await t.step("a late Guess places answer does not fill a window opened again", async () => {
  await guessCase("reopened", async (first) => {
    $("guess-dialog").close("cancel");
    return guessPlacesFlow();
  });
});

await t.step("two quick option changes in Guess places end on the last answer", async () => {
  await guessCase("changed", async () => {
    $("guess-within").value = "45";
    $("guess-within").dispatchEvent(new Event("change"));
  });
});
