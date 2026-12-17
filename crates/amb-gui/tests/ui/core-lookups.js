// SPDX-License-Identifier: GPL-3.0-or-later
// Words from outside (hub items, error texts) go through the shared lookups
// without breaking: table names like "constructor" are plain words, and an
// error's `##` is shown, not cut.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/core-lookups.js photo.dng

await t.step("a word that names an inherited property is just a word", async () => {
  await t.until("the photo", () => ui.info, 60000);
  for (const word of ["constructor", "toString", "__proto__", "valueOf"]) t.expect(window.t(word) === word, `${word} -> ${String(window.t(word))}`);
  t.expect(typeof layoutPreview({ left: { items: ["constructor", "__proto__"] } }) === "object", "a hub layout with such block names still draws");
});

await t.step("an error text keeps what follows ##", async () => {
  showError("Couldn't read /Photos/##Archive/a.nef: permission denied");
  t.expect($("toast").textContent === "Couldn't read /Photos/##Archive/a.nef: permission denied", `the toast: ${$("toast").textContent}`);
  const line = el("p");
  await withBusy(el("button"), line, async () => { throw "Couldn't read /Photos/##Archive/a.nef"; });
  t.expect(line.textContent.includes("##Archive"), `the dialog's line: ${line.textContent}`);
}, { expectError: /Couldn't read .*##Archive/ });
