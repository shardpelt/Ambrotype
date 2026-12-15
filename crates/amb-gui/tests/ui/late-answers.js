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
