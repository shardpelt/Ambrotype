// SPDX-License-Identifier: GPL-3.0-or-later
// File → Print…: the photos (the library's selection, else the open photo)
// on pages of a paper size in a layout, saved as a PDF (src/commands/print.rs,
// amb_ops::print). A page preview is drawn from the layout's cells.
"use strict";

const prn = { photos: [], papers: [], layouts: [], page: 0, saved: null };

// The photos to print: the selection when the library shows, else the open photo.
function printPhotos() {
  const sel = libraryOn() ? selectedPhotos() : [];
  if (sel.length) return sel.map((p) => p.path);
  return ui.info ? [ui.info.path] : [];
}

function printLayout() {
  return prn.layouts.find((l) => l.id === $("print-layout").value) ?? prn.layouts[0];
}

function printPaper() {
  return prn.papers.find((p) => p.id === $("print-paper").value) ?? prn.papers[0];
}

function printNumber(id) {
  return Math.max(0, Number($(id).value) || 0);
}

function printChoices() {
  return {
    paper: $("print-paper").value,
    layout: $("print-layout").value,
    margin_mm: printNumber("print-margin"),
    gap_mm: printNumber("print-gap"),
    landscape: $("print-landscape").checked,
    captions: $("print-captions").checked,
    fill: $("print-fill").checked,
  };
}

async function printFlow() {
  const paths = printPhotos();
  if (!paths.length) return toast(t("Open a photo, or select some in the library, to print."), true);
  if (!prn.layouts.length) {
    const c = await invoke("print_options");
    prn.papers = c.papers;
    prn.layouts = c.layouts;
    $("print-paper").replaceChildren(...c.papers.map((p) => el("option", { value: p.id }, p.label)));
    $("print-layout").replaceChildren(...c.layouts.map((l) => el("option", { value: l.id }, t(l.label))));
    const saved = store.get("amb.print", {});
    if (c.papers.some((p) => p.id === saved.paper)) $("print-paper").value = saved.paper;
    if (c.layouts.some((l) => l.id === saved.layout)) $("print-layout").value = saved.layout;
    for (const k of ["landscape", "captions", "fill"]) $(`print-${k}`).checked = Boolean(saved[k]);
  }
  prn.photos = paths;
  prn.page = 0;
  prn.saved = null;
  $("print-what").textContent = t("{photos}, in the order shown.", { photos: plural(paths.length, "photo") });
  $("print-status").textContent = "";
  $("print-open").hidden = true;
  printDraw();
  $("print-dialog").showModal();
}

function printPages() {
  return Math.max(1, Math.ceil(prn.photos.length / printLayout().cells.length));
}

// The page as the layout cuts it: the margin, then each cell with its photo's thumbnail.
function printDraw() {
  const c = printChoices();
  const layout = printLayout();
  const paper = printPaper();
  if (!layout || !paper) return;
  const [pw, ph] = c.landscape ? [paper.height_mm, paper.width_mm] : [paper.width_mm, paper.height_mm];
  prn.page = Math.min(prn.page, printPages() - 1);
  const page = $("print-page");
  page.style.setProperty("--page-aspect", String(pw / ph));
  const pct = (v) => `${(v * 100).toFixed(3)}%`;
  const [aw, ah] = [pw - 2 * c.margin_mm, ph - 2 * c.margin_mm];
  const first = prn.page * layout.cells.length;
  page.replaceChildren(...layout.cells.map(([x, y, w, h], i) => {
    const cell = el("div", { class: "print-cell" });
    cell.style.setProperty("--x", pct((c.margin_mm + x * aw) / pw));
    cell.style.setProperty("--y", pct((c.margin_mm + y * ah) / ph));
    cell.style.setProperty("--w", pct((w * aw) / pw));
    cell.style.setProperty("--h", pct((h * ah) / ph));
    const path = prn.photos[first + i];
    if (!path) return cell;
    const img = el("img", { alt: fileName(path), class: c.fill ? "fill" : "" });
    cell.append(img);
    const p = libPhoto(path) ?? { path, edited: true };
    bigImage(p, 256, p.edited).then((u) => { img.src = u; }).catch(() => {});
    return cell;
  }));
  $("print-pages").textContent = t("Page {n} of {total}", { n: prn.page + 1, total: printPages() });
  $("print-prev").disabled = prn.page === 0;
  $("print-next").disabled = prn.page >= printPages() - 1;
}

function printStep(d) {
  prn.page = Math.max(0, Math.min(printPages() - 1, prn.page + d));
  printDraw();
}

async function printSave() {
  const c = printChoices();
  store.set("amb.print", { paper: c.paper, layout: c.layout, landscape: c.landscape, captions: c.captions, fill: c.fill });
  $("print-status").textContent = t("Making the PDF…");
  let report = null;
  const ok = await withBusy($("print-save"), $("print-status"), async () => {
    report = await invoke("print_pdf", { options: { ...c, paths: prn.photos, rotate: true }, dir: lastExportDir() });
  });
  if (!ok) return;
  if (!report) {
    $("print-status").textContent = "";
    return;
  }
  rememberExportDir(report.out);
  prn.saved = report.out;
  $("print-open").hidden = false;
  $("print-status").textContent = t("Saved {path} ({pages}).", { path: report.out, pages: plural(report.pages, "page") }) + notRendered(report.not_rendered);
}

function wirePrint() {
  for (const id of ["print-paper", "print-layout", "print-margin", "print-gap", "print-landscape", "print-captions", "print-fill"]) {
    $(id).addEventListener("change", () => {
      prn.page = 0;
      printDraw();
    });
  }
  $("print-prev").addEventListener("click", () => printStep(-1));
  $("print-next").addEventListener("click", () => printStep(1));
  $("print-save").addEventListener("click", printSave);
  $("print-open").addEventListener("click", () => invoke("print_open", { path: prn.saved }).catch(showError));
  $("print-close").addEventListener("click", () => $("print-dialog").close());
  tauri.event.listen("print-progress", (e) => {
    const [done, total] = e.payload;
    if ($("print-dialog").open && total) $("print-status").textContent = t("Making the PDF… {done} of {total}", { done, total });
  });
}
