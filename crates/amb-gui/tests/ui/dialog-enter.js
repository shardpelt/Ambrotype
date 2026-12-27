// SPDX-License-Identifier: GPL-3.0-or-later
// Enter in a dialog's number field or tick box is its main button, not Cancel
// (Z1-273). A made-up key press never triggers the page's own rule, so each step
// checks that the key was stopped and which button was pressed.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/dialog-enter.js photo.dng

await t.until("the photo", () => ui.info, 60000);

// Enter in `input` of an open dialog: whether the page's rule was stopped, and
// the buttons pressed. The presses are caught, so nothing runs.
function enterPresses(dialog, input) {
  const pressed = [];
  const catcher = (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    pressed.push(b.textContent.trim());
  };
  window.addEventListener("click", catcher, true);
  const key = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
  $(dialog).querySelector(input).dispatchEvent(key);
  window.removeEventListener("click", catcher, true);
  return { stopped: key.defaultPrevented, pressed: pressed.join() };
}

await t.step("Enter in a number field or a tick box presses the main button", async () => {
  for (const [dialog, input] of [["export-dialog", 'input[name="exact_w"]'], ["convert-dialog", 'input[type="number"]'],
    ["contact-dialog", 'input[type="number"]'], ["surprise-dialog", 'input[type="number"]'], ["import-dialog", 'input[type="number"]'],
    ["slideshow-dialog", 'input[type="checkbox"]'], ["roll-dialog", 'input[type="checkbox"]']]) {
    const main = $(dialog).querySelector("button.primary");
    $(dialog).showModal();
    let changed = 0;
    const field = $(dialog).querySelector(input);
    const count = () => changed++;
    field.addEventListener("change", count);
    const was = main.disabled;
    main.disabled = false;
    const got = enterPresses(dialog, input);
    main.disabled = was;
    field.removeEventListener("change", count);
    $(dialog).close();
    t.expect(got.stopped && got.pressed === main.textContent.trim(), `${dialog}: stopped ${got.stopped}, pressed "${got.pressed}"`);
    t.expect(changed === (field.type === "number" ? 1 : 0), `${dialog}: ${changed} change events`);
  }
});

await t.step("Enter in Guess places only makes new guesses", async () => {
  $("guess-dialog").showModal();
  let changed = 0;
  const count = () => changed++;
  for (const id of ["guess-within", "guess-clock"]) {
    $(id).addEventListener("change", count);
    const got = enterPresses("guess-dialog", `#${id}`);
    $(id).removeEventListener("change", count);
    t.expect(got.stopped && got.pressed === "", `${id}: stopped ${got.stopped}, pressed "${got.pressed}"`);
  }
  $("guess-dialog").close();
  t.expect(changed === 2, `${changed} change events`);
});

await t.step("a number typed and Enter in Import keeps the unticked photos out", async () => {
  const core = tauri.core;
  let ran = null;
  const plan = [{ source: "/card/a.dng", dest: "/to/a.dng" }, { source: "/card/b.dng", dest: "/to/b.dng" }];
  const planned = new Promise(() => {}); // the new plan is still on its way
  let plans = 0;
  tauri.core = { ...core, invoke: (c, args) => {
    if (c === "import_plan") return plans++ ? planned : Promise.resolve(plan);
    if (c === "import_run") { ran = args; return Promise.resolve({ imported: 1, skipped: 0, cleared: 0, errors: [], kept: [], folders: [] }); }
    return core.invoke(c, args);
  } };
  try {
    const flow = importFlow();
    await t.until("the import dialog", () => $("import-dialog").open);
    const f = importForm();
    f.source.value = "/card";
    f.dest.value = "/to";
    f.eject.checked = false;
    planImport();
    await t.until("the plan", () => imp.plan.length === 2);
    imp.off.add("/card/b.dng");
    importSummary();
    f.first_number.value = "7";
    f.first_number.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await t.until("the import", () => ran);
    t.expect(ran.options.only.join() === "/card/a.dng", `only: ${JSON.stringify(ran.options.only)}`);
    await flow;
  } finally { tauri.core = core; }
});
