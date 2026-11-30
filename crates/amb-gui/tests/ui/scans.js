// SPDX-License-Identifier: GPL-3.0-or-later
// Film scans: the Flat-field row (a menu of saved profiles, None and Make
// from a shot…) and its key action. A profile file that is missing is
// reported, not rendered.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/scans.js photo.dng

await t.step("the photo opens and a preview shows", async () => {
  await t.until("the photo", () => ui.info, 60000);
  await t.until("the preview", () => t.visible("#preview") && $("preview").naturalWidth > 0, 60000);
});

await t.step("Flat-field: a row in the Film Negative panel with None and Make from a shot…", async () => {
  revealSetting("amb:FlatField");
  t.expect(t.visible(t.row("amb:FlatField")), "the row is shown");
  const select = ui.controls.get("amb:FlatField").select;
  t.expect(select, "a menu");
  await t.until("the options", () => select.options.length >= 2);
  const texts = [...select.options].map((o) => o.textContent);
  t.expect(texts[0] === "None" && texts.at(-1) === "Make from a shot…", `options ${texts}`);
  t.expect(KEY_ACTIONS.some((a) => a.id === "flat-field"), "a key action");
  revealSetting("Exposure2012");
});

await t.step("Flat-field: a profile that isn't there is reported; None takes it off", async () => {
  const steps = t.historyLength();
  await flatCommit("/nowhere/profile.json");
  await t.until("the setting", () => t.setting("amb:FlatField") === "/nowhere/profile.json");
  await t.until("the report", () => (ui.state?.not_rendered ?? []).some((n) => n.startsWith("amb:FlatField")), 30000);
  t.expect(t.historyLength() === steps + 1, "one history step");
  await flatCommit("");
  await t.until("off", () => t.setting("amb:FlatField") == null);
  await t.until("no report", () => !(ui.state?.not_rendered ?? []).some((n) => n.startsWith("amb:FlatField")), 30000);
});

await t.step("Channel bleed: six sliders from the registry in the Film Negative panel", async () => {
  for (const n of ["RG", "RB", "GR", "GB", "BR", "BG"]) {
    revealSetting(`amb:Bleed${n}`);
    const def = ui.controls.get(`amb:Bleed${n}`)?.def;
    t.expect(def && def.min === -50 && def.max === 50, `amb:Bleed${n} ranges from the registry`);
    t.expect(t.visible(t.row(`amb:Bleed${n}`).querySelector('input[type="range"]')), `amb:Bleed${n} is a slider`);
  }
  const steps = t.historyLength();
  t.setSlider("amb:BleedRG", 10);
  await t.until("the bleed", () => t.setting("amb:BleedRG") === 10);
  t.expect(t.historyLength() === steps + 1, "one history step");
  t.key("Ctrl+Z");
  await t.until("undone", () => t.setting("amb:BleedRG") == null);
  revealSetting("Exposure2012");
});
