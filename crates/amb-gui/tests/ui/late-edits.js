// SPDX-License-Identifier: GPL-3.0-or-later
// A flow that waits (for Rust, a file dialog or the person) and then edits
// never edits the photo opened meanwhile (Z1-271), and a job over many photos
// doesn't put its state on another photo.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/late-edits.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

const a = await t.until("the photo", () => ui.info?.path, 60000);
const b = a.replace(/[^/]+$/, "more/other.dng");

async function open(path) {
  await openPath(path);
  await t.until("opened", () => ui.info?.path === path, 60000);
}

// The one thing a flow is waiting for: `hang` gives it, `held.release` answers it.
const held = { release: null };
const hang = (answer) => new Promise((r) => (held.release = () => r(answer)));

// Start `flow` on A, wait until it hangs, open B, then answer. `stubs` answer
// Rust's commands. Gives the edits that reached Rust, and the state setState got.
async function switchDuring(flow, stubs = {}) {
  await open(a);
  const core = tauri.core;
  const sent = [];
  held.release = null;
  tauri.core = { ...core, invoke: (c, args) => {
    if (Object.hasOwn(stubs, c)) return stubs[c](args);
    if (c === "execute") { sent.push(args.commands.map((x) => x.cmd).join()); return Promise.resolve({ state: ui.state, notes: [] }); }
    return core.invoke(c, args);
  } };
  try {
    const done = flow();
    await t.until("the flow waits", () => held.release, 30000);
    await open(b);
    held.release();
    await done;
    await t.sleep(200);
    return sent.join(" ");
  } finally { tauri.core = core; }
}

await t.step("Place in zone, a flat field and a picked LUT stay with their photo", async () => {
  let sent = await switchDuring(() => aidsPlace([0.5, 0.5], 7),
    { darkroom_place: () => hang({ changes: { Exposure2012: 4.5 }, reached: true, zone_before: 3 }) });
  t.expect(sent === "", `zone: ${sent} reached B`);
  sent = await switchDuring(() => flatMakeFlow(),
    { pick_flat_shot: () => hang("/nowhere/shot.dng"), make_flat_field: () => Promise.resolve({ name: "x", path: "/nowhere/x" }) });
  t.expect(sent === "", `flat field: ${sent} reached B`);
  sent = await switchDuring(() => commitLut(LUT_PICK), { pick_lut: () => hang("/nowhere/x.cube") });
  t.expect(sent === "", `LUT: ${sent} reached B`);
});

await t.step("a spot and a brushed spot stay with their photo", async () => {
  for (const [name, flow] of [["spot", () => addSpotAt([0.5, 0.5])], ["brushed spot", () => addBrushedSpot([[0.4, 0.4], [0.5, 0.5]])]]) {
    const sent = await switchDuring(flow, { spot_source: () => hang([0.2, 0.2]) });
    t.expect(sent === "", `${name}: ${sent} reached B`);
  }
});

await t.step("a snapshot saved, renamed or deleted, and a preset's groups, stay with their photo", async () => {
  await open(a);
  await run([{ cmd: "save_snapshot", name: "one" }]);
  const snapAct = (i) => $("snapshot-list").querySelectorAll(".snap-act")[i].click();
  const askReal = window.askYes;
  const nameReal = window.askName;
  try {
    window.askName = () => hang("two");
    window.askYes = () => hang(true);
    for (const [name, flow] of [["new", () => addSnapshot()], ["rename", () => snapAct(1)], ["delete", () => snapAct(2)]]) {
      // The new one also asks to replace when the name is taken; "two" is free.
      const sent = await switchDuring(flow);
      t.expect(sent === "", `${name} snapshot: ${sent} reached B`);
    }
  } finally { window.askYes = askReal; window.askName = nameReal; }
  const sent = await switchDuring(async () => {
    const done = applyPresetPartly({ path: "/nowhere/p.xmp", name: "P" });
    await t.until("the groups", () => $("paste-dialog").open);
    held.release = () => $("paste-dialog").close("ok");
    await done;
  });
  t.expect(sent === "", `preset groups: ${sent} reached B`);
});

await t.step("print aids drawn for A don't print on B", async () => {
  await open(a);
  aids.path = pick.path = ui.info.path;
  await open(b);
  const steps = t.historyLength();
  aids.kind = "ring";
  await aidsApply({ changes: { Exposure2012: 1 }, label: "x" });
  pick.moved = { Exposure2012: 1 };
  await pickDone();
  t.expect(t.historyLength() === steps, `B has ${t.historyLength() - steps} new steps`);
});

await t.step("a job over many photos doesn't put its state on the photo opened meanwhile", async () => {
  await open(a);
  await toggleLibrary(true); // once, so the grid's parts exist
  await toggleLibrary(false);
  const answer = () => hang({ changed: [], errors: [], warnings: [], pasted: 0, scenes: 0, odd: 0, message: "",
    state: { ...ui.state, history: ["OF ANOTHER PHOTO"] } });
  const reals = [window.stylesSelection, window.presetsShown, window.presetCommands];
  window.presetsShown = () => [{ path: "/nowhere/p.xmp", name: "P", group: "g" }];
  window.presetCommands = async () => [];
  const libWas = { on: lib.on, shown: lib.shown, selected: lib.selected };
  const select = () => Object.assign(lib, { on: true, shown: [{ path: a, name: "a", keywords: [] }, { path: b, name: "b", keywords: [] }], selected: new Set([a, b]) });
  const closeOk = async (id) => { await t.until(id, () => $(id).open); $(id).close("ok"); };
  window.stylesSelection = () => [a, b];
  lib.copied = "/nowhere/source.dng";
  try {
    for (const [name, stubs, flow] of [
      ["negative sync", { negative_sync: answer }, async () => { const f = syncNegativeRoll(); await closeOk("roll-dialog"); await f; }],
      ["paste settings", { paste_settings: answer }, async () => { const f = libraryPasteSettings(); await closeOk("paste-dialog"); await f; }],
      ["preset", { apply_to_photos: answer }, async () => {
        const f = presetsOnPhotos([a, b]);
        await t.until("the presets", () => $("preset-pick-dialog").open);
        t.click("#preset-pick-list button");
        await f;
      }],
      ["plugin", { run_plugin_many: answer }, () => { pluginUi.batch = [a, b]; return runPluginBatch({ id: "x", manifest: { name: "X" } }); }],
      ["style", { styles_apply_batch: answer }, () => stylesApplyMany()],
    ]) {
      await switchDuring(async () => { select(); const f = flow(); await f; }, stubs);
      t.expect(ui.state.history[0] !== "OF ANOTHER PHOTO", `${name}: B shows another photo's state`);
    }
  } finally { [window.stylesSelection, window.presetsShown, window.presetCommands] = reals; Object.assign(lib, libWas); lib.copied = null; pluginUi.batch = null; }
});

await t.step("the row of zones closes when another photo opens", async () => {
  await open(a);
  aidsZonePop({ clientX: 100, clientY: 100 }, [0.5, 0.5]);
  t.expect(document.querySelector(".zone-pop"), "open on A");
  await open(b);
  t.expect(!document.querySelector(".zone-pop"), "still open on B");
});
