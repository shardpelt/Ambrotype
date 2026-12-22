// SPDX-License-Identifier: GPL-3.0-or-later
// Small UI bugs (audit rows U2-15, U2-16, U3-16, U4-14, U4-16, U4-17, U4-18,
// U5-13, U5-16, U5-18): late answers, drags that lose their button, and
// what a failure leaves behind.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/ui-small.js photo.dng
// (with a second photo: amb testimage ramp more/other.dng, next to it)

// Answers some commands through `answers[cmd](args, real)`; the rest go to Rust. Call the result to put the real ones back.
const stubCommands = (answers) => {
  const core = tauri.core;
  tauri.core = { ...core, invoke: (c, args) => (Object.hasOwn(answers, c) ? answers[c](args, () => core.invoke(c, args)) : core.invoke(c, args)) };
  return () => { tauri.core = core; };
};
// A promise and what settles it.
const held = () => {
  let release;
  const wait = new Promise((r) => (release = r));
  return { wait, release };
};

const a = await t.until("the photo", () => ui.info?.path, 60000);
await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);

await t.step("Guided Upright does not open when its saved guides can't be read", async () => {
  const restore = stubCommands({ upright_guides: () => Promise.reject("unreadable") });
  try {
    await enterGuided();
  } finally { restore(); }
  t.expect(!gu.on, "the tool stays closed, so Apply can't write over the guides");
}, { expectError: /unreadable/, cleanup: () => exitGuided() });

await t.step("a refused Apply keeps the Guided Upright guides", async () => {
  await enterGuided();
  gu.guides = [[0.2, 0.1, 0.22, 0.9]];
  const restore = stubCommands({ execute: () => Promise.reject("refused") });
  try {
    await applyGuided();
  } finally { restore(); }
  t.expect(gu.on && gu.guides.length === 1, "the tool and its guide stay");
}, { expectError: /refused/, cleanup: () => exitGuided() });

await t.step("the last photo clicked is the one that opens", async () => {
  const b = a.replace(/[^/]+$/, "more/other.dng");
  await t.until("the filmstrip", () => stripPhoto(a));
  const h = held();
  let calls = 0;
  const restore = stubCommands({ open_photo: (args, real) => (calls++ ? real() : h.wait.then(real)) });
  try {
    const first = openPath(b);
    await t.until("the first open on its way", () => calls === 1);
    const second = stripOpen(stripPhoto(a)); // still the photo shown
    await t.sleep(300);
    h.release();
    await Promise.all([first, second]);
  } finally { restore(); }
  t.expect(ui.info.path === a, `the last click wins: ${ui.info.path}`);
}, { cleanup: async () => { if (ui.info.path !== a) await openPath(a); } });

await t.step("Ctrl+Z pressed while Level works undoes Level, not the step before", async () => {
  await run([{ cmd: "set_param", name: "Exposure2012", value: 1 }]);
  const h = held();
  const restore = stubCommands({ level_angle: () => h.wait.then(() => 3) });
  try {
    const level = levelFlow();
    t.key("Ctrl+Z");
    await t.sleep(300);
    h.release();
    await level;
    await ui.runChain;
  } finally { restore(); }
  t.expect(t.setting("Exposure2012") === 1 && !t.setting("HasCrop"), `Exposure ${t.setting("Exposure2012")}, crop ${t.setting("HasCrop")}`);
}, { cleanup: () => run([{ cmd: "reset_param", name: "Exposure2012" }]) });

await t.step("Ctrl-drag and Touch end when the button is already up", async () => {
  const r = $("preview").getBoundingClientRect();
  const ev = (type, dx, buttons, ctrlKey = false) => new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, buttons, ctrlKey, clientX: r.left + r.width / 2 + dx, clientY: r.top + r.height / 2 - dx });
  speed.last = "Exposure2012";
  $("preview").dispatchEvent(ev("mousedown", 0, 1, true));
  t.expect(speed.drag, "a Ctrl-drag is on");
  window.dispatchEvent(ev("mousemove", 30, 0));
  t.expect(!speed.drag, "the Ctrl-drag ended");
  toggleTouch(true);
  await t.until("Touch", () => touchState.on);
  // Touch reads the colour from the preview, which may be between renders.
  await t.until("a Touch drag", () => {
    $("preview").dispatchEvent(ev("mousedown", 0, 1));
    return touchState.drag;
  });
  window.dispatchEvent(ev("mousemove", 30, 0));
  t.expect(!touchState.drag, "the Touch drag ended");
}, {
  cleanup: async () => {
    window.dispatchEvent(new MouseEvent("mouseup", { button: 0 }));
    if (touchState.on) toggleTouch(false);
    await ui.runChain;
  },
});

await t.step("a zoomed photo's drag takes the pointer and ends when cancelled", async () => {
  const host = el("div", {});
  document.body.append(host);
  try {
    const z = makeZoom({ host, images: () => [], frame: () => host.getBoundingClientRect() });
    z.wire();
    let captured = 0;
    host.setPointerCapture = () => { captured++; };
    const ev = (type, x, buttons = 1) => host.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, buttons, pointerId: 5, clientX: x, clientY: 10 }));
    z.s = 2;
    ev("pointerdown", 10);
    t.expect(captured === 0, "a press alone stays a click");
    ev("pointermove", 40);
    t.expect(captured === 1, "the drag holds the pointer");
    ev("pointercancel", 40, 0);
    t.expect(!z.drag, "the cancel ended it");
    ev("pointerdown", 10);
    ev("pointermove", 40, 0);
    t.expect(!z.drag, "a move with no button ends it");
  } finally { host.remove(); }
});

await t.step("a cancelled column drag lets go", async () => {
  const layout = ui.looks?.active_layout;
  const was = colWidths[layout];
  const grip = $("workspace").querySelector(".col-resizer");
  t.expect(grip, "a column grip");
  const stray = el("div", {});
  try {
    grip.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
    t.expect(grip.classList.contains("dragging"), "dragging");
    window.dispatchEvent(new PointerEvent("pointercancel"));
    t.expect(!grip.classList.contains("dragging"), "the column let go");
    resizeColumn(new PointerEvent("pointerdown"), "left", stray);
    window.dispatchEvent(new PointerEvent("pointercancel"));
    t.expect(!stray.classList.contains("dragging"), "the editor's column let go");
  } finally {
    window.dispatchEvent(new PointerEvent("pointerup"));
    colWidths[layout] = was;
    saveColWidths();
  }
});

await t.step("Shift+arrow back towards the start shrinks the selection", async () => {
  const was = [lib.shown, lib.selected, lib.anchor, lib.focus, window.renderSelection, window.revealPhoto, window.gridMetrics];
  lib.shown = [1, 2, 3, 4, 5].map((n) => ({ path: `/x/${n}` }));
  window.renderSelection = window.revealPhoto = () => {};
  window.gridMetrics = () => ({ cols: 5 });
  try {
    select("/x/5", "only");
    select("/x/2", "toggle");
    moveFocus("ArrowRight", true);
    moveFocus("ArrowRight", true);
    moveFocus("ArrowLeft", true);
    const got = [...lib.selected].sort().join(" ");
    t.expect(got === "/x/2 /x/3 /x/5", `the range shrank and the Ctrl pick stays: ${got}`);
  } finally {
    [lib.shown, lib.selected, lib.anchor, lib.focus, window.renderSelection, window.revealPhoto, window.gridMetrics] = was;
  }
});

await t.step("Lightroom move: Write is off as soon as a field changes", async () => {
  const plan = { counts: { write: 1 }, collections: [], smart_collections: [], warnings: [], photos: [], photos_total: 0 };
  const restore = stubCommands({ lrcat_plan: () => Promise.resolve(plan) });
  const f = $("lrcat-form").elements;
  try {
    const flow = lrcatFlow();
    f.catalog.value = "/x/a.lrcat";
    await runLrcatPlan();
    t.expect(!$("lrcat-go").disabled, "a plan to write");
    f.from.value = "/old";
    f.from.dispatchEvent(new Event("input"));
    t.expect($("lrcat-go").disabled && !lrc.plan, "off at once");
    clearTimeout(lrc.timer);
    $("lrcat-dialog").close("cancel");
    await flow;
  } finally {
    restore();
    f.catalog.value = f.from.value = "";
  }
});

await t.step("a late place search answer is not shown over a newer one", async () => {
  const h = held();
  let calls = 0;
  const found = (name) => [{ name, lat: 1, lon: 2 }, { name: `${name} 2`, lat: 3, lon: 4 }];
  const restore = stubCommands({ geocode: () => (calls++ ? Promise.resolve(found("new")) : h.wait.then(() => found("old"))) });
  try {
    const pick = pickPlace(null, "test");
    await t.until("the picker", () => $("pick-dialog").open);
    $("pick-search").value = "first";
    const first = searchPlace();
    $("pick-search").value = "second";
    await searchPlace();
    h.release();
    await first;
    const list = $("pick-results").textContent;
    t.expect(list.includes("new") && !list.includes("old"), `the list: ${list}`);
    $("pick-dialog").close("cancel");
    await pick;
  } finally { restore(); }
});

await t.step("the copied command keeps a path with $ in it", async () => {
  const was = connect.amb;
  connect.amb = "/home/a$'b/amb";
  try {
    const got = connectSnippet({ snippet: "run {amb} mcp" });
    t.expect(got === `run ${shellWord(connect.amb)} mcp`, got);
  } finally { connect.amb = was; }
});

// Last: the second window's page, put into this one (the test can't reach into
// that window). Its listeners stay until the editor closes.
await t.step("the second window shows no old photo under an error, and no old error", async () => {
  document.body.append(el("div", { id: "second-test" },
    el("img", { id: "second-img", alt: "", hidden: true }), el("p", { id: "second-hint" }, "Open a photo in the main window"), el("p", { id: "second-info", hidden: true })));
  const script = el("script", { src: "viewer/viewer.js" });
  await new Promise((r) => { script.addEventListener("load", r); document.body.append(script); });
  let fail = false;
  const restore = stubCommands({ thumbnail: () => (fail ? Promise.reject("gone") : Promise.resolve(new ArrayBuffer(4))) });
  try {
    sv.target = { mode: "library", path: "/x/a.dng" };
    await svRender();
    t.expect(!$("second-img").hidden, "a photo shows");
    fail = true;
    await svRender();
    t.expect($("second-img").hidden, "the old photo is gone");
    await t.sleep(50); // the harness reads the error line before the next write
    sv.target = { mode: "library", path: null };
    await svRender();
    t.expect($("second-hint").textContent === "Open a photo in the main window", `the hint: ${$("second-hint").textContent}`);
  } finally { restore(); }
}, { expectError: /gone/, cleanup: () => $("second-test").remove() });
