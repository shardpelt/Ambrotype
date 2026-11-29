// SPDX-License-Identifier: GPL-3.0-or-later
// File → Print…: the key action opens the dialog, the layout decides the
// cells in the page preview, and Save PDF writes the file.
// Run: ambrotype --ui-test crates/amb-gui/tests/ui/print.js photo.dng

await t.until("the photo", () => ui.info?.path, 60000);

await t.step("Ctrl+P opens the Print dialog", async () => {
  t.key("Ctrl+P");
  await t.until("the dialog", () => $("print-dialog").open);
  await t.until("the choices", () => $("print-layout").options.length >= 7 && $("print-paper").options.length >= 11);
  t.expect(document.querySelectorAll("#print-page .print-cell").length === 1, "one cell for 1-up");
  t.expect($("print-pages").textContent.length > 0, "the page count is shown");
});

await t.step("the layout changes the cells in the preview", async () => {
  $("print-layout").value = "4-up";
  $("print-layout").dispatchEvent(new Event("change"));
  t.expect(document.querySelectorAll("#print-page .print-cell").length === 4, "four cells for 4-up");
  $("print-layout").value = "12-up";
  $("print-layout").dispatchEvent(new Event("change"));
  t.expect(document.querySelectorAll("#print-page .print-cell").length === 12, "twelve cells for 12-up");
  $("print-landscape").checked = true;
  $("print-landscape").dispatchEvent(new Event("change"));
  t.expect(Number($("print-page").style.getPropertyValue("--page-aspect")) > 1, "a landscape page is wider than tall");
});

await t.step("Save PDF writes the file and offers Open", async () => {
  $("print-layout").value = "2-up";
  $("print-layout").dispatchEvent(new Event("change"));
  t.click("#print-save");
  await t.until("Open to show", () => !$("print-open").hidden, 120000);
  t.expect(prn.saved?.endsWith(".pdf"), "the saved path is a PDF");
  t.expect($("print-status").textContent.includes("print.pdf"), "the status names the file");
});

await t.step("Close shuts the dialog", async () => {
  t.click("#print-close");
  await t.until("closed", () => !$("print-dialog").open);
});
