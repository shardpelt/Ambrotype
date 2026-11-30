// SPDX-License-Identifier: GPL-3.0-or-later
// The flat master: Export's "Master for other editors" sets a 16-bit TIFF
// and greys what doesn't apply; the key action finds it; the file is written.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/master.js photo.dng

await t.step("the photo opens", async () => {
  await t.until("the photo", () => ui.info, 60000);
});

await t.step("search finds the master", () => {
  const hit = (q) => KEY_ACTIONS.some((a) => a.id === "export-master" && `${a.label} ${a.hint ?? ""}`.toLowerCase().includes(q));
  t.expect(hit("master") && hit("16-bit"), "the key action is found by master and 16-bit");
});

await t.step("choosing a master sets a 16-bit TIFF and greys the rest", async () => {
  KEY_ACTIONS.find((a) => a.id === "export-master").run();
  await t.until("the Export dialog", () => $("export-dialog").open);
  const f = $("export-form");
  t.expect(f.master.value === "log", `the key action starts with ${f.master.value}`);
  t.expect(f.format.value === "tiff" && f.bits.value === "16", `${f.format.value} ${f.bits.value}`);
  for (const n of ["format", "bits", "color_space", "sharpen", "resize_mode", "small_copy"]) {
    t.expect(f[n].disabled, `${n} is greyed`);
  }
  f.master.value = "";
  f.master.dispatchEvent(new Event("change"));
  t.expect(!f.format.disabled && !f.sharpen.disabled, "no master: the choices are back");
  f.master.value = "linear";
  f.master.dispatchEvent(new Event("change"));
  t.expect(f.sharpen.disabled && f.bits.value === "16", "linear is a master too");
});

await t.step("exporting writes the master", async () => {
  $("toast").hidden = true;
  t.click("#export-go");
  await t.until("the export", () => t.status().startsWith("Exported "), 120000);
  t.expect(t.status().endsWith(".tiff") || t.status().endsWith(".tif"), t.status());
  const f = $("export-form");
  f.master.value = "";
  f.master.dispatchEvent(new Event("change"));
});
