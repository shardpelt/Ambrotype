// SPDX-License-Identifier: GPL-3.0-or-later
// Rating, colour label, flag and keywords for the open photo. They're
// written to the photo's XMP sidecar as soon as they change (xmp:Rating,
// xmp:Label and dc:subject, where Lightroom keeps them, and our amblib:Flag;
// src/session/sidecar.rs `set_info`), and embedded in exports. Keys 1–5 rate, 0
// clears, 6–9 label, P/X/U flag (keys.js); the keyword field takes Enter or
// commas.
"use strict";

const infoState = { info: { rating: null, keywords: [], label: null, flag: null }, recent: [], busy: Promise.resolve(), path: null, writes: {} };

const FLAG_DONE = { pick: tKey("Flagged as a pick"), reject: tKey("Flagged as rejected"), "": tKey("Flag removed") };

// A flag mark: a white flag for a pick, a crossed one for a reject.
function showFlag(el, flag) {
  el.textContent = flag === "pick" ? "⚑" : flag === "reject" ? "✕" : "";
  el.className = `${el.className.split(" ")[0]}${flag ? ` ${flag}` : ""}`;
  el.title = flag === "pick" ? t("Pick (P)") : flag === "reject" ? t("Rejected (X)") : "";
}

function renderInfo() {
  const block = $("block-info");
  const on = Boolean(ui.info);
  block.classList.toggle("disabled", !on);
  const rating = infoState.info.rating ?? 0;
  // The panel's stars, and the filmstrip's (the editing layouts leave the
  // panel out, so the photo's rating is always at hand there).
  for (const b of document.querySelectorAll("#rating button[data-stars], #strip-rating button[data-stars]")) {
    const n = Number(b.dataset.stars);
    b.classList.toggle("on", n <= rating);
    b.setAttribute("aria-checked", String(n === rating));
    b.disabled = !on;
  }
  $("rating-clear").disabled = !on || !rating;
  for (const b of $("label-swatches").querySelectorAll("button")) {
    b.classList.toggle("on", b.dataset.label === infoState.info.label);
    b.disabled = !on;
  }
  for (const b of $("flag-buttons").querySelectorAll("button")) {
    b.classList.toggle("on", b.dataset.flag === (infoState.info.flag ?? ""));
    b.disabled = !on;
  }
  const chips = $("tag-chips");
  chips.replaceChildren(...infoState.info.keywords.map((k) => {
    const chip = el("span", { class: "tag-chip", translate: "no" }, k);
    const x = el("button", { type: "button", title: t("Remove \"{name}\"", { name: k }) }, "×");
    x.addEventListener("click", () => setKeywords(infoState.info.keywords.filter((y) => y !== k)));
    chip.append(x);
    return chip;
  }));
  $("tag-input").disabled = !on;
  for (const f of $("info-meta").querySelectorAll("[data-meta]")) {
    f.disabled = !on;
    if (document.activeElement !== f) f.value = infoState.info[f.dataset.meta] ?? "";
  }
  const have = new Set(infoState.info.keywords.map((k) => k.toLowerCase()));
  $("tag-suggest").replaceChildren(...infoState.recent.filter((k) => !have.has(k.toLowerCase())).slice(0, 50)
    .map((k) => el("option", { value: k })));
}

async function loadInfo() {
  try {
    const at = ui.info?.path;
    const r = await invoke("photo_info");
    infoState.path = at ?? null;
    infoState.info = r.info;
    infoState.recent = r.recent;
  } catch (e) {
    showError(e);
  }
  renderInfo();
  presetsPhotoChanged();
}

// Changes are written one after another, so a fast 3-then-4 ends as 4.
function saveInfo(info) {
  const was = infoState.info;
  infoState.info = info;
  renderInfo();
  const path = infoState.path;
  infoState.busy = infoState.busy.then(async () => {
    try {
      const r = await invoke("set_photo_info", { info, was, path });
      infoState.recent = r.recent;
      if (infoState.info === info) infoState.info = r.info;
    } catch (e) {
      toast(t("Couldn't save the rating and keywords: {why}", { why: e }), true);
    }
    renderInfo();
  });
  return infoState.busy;
}

// A rating, label or flag is one field of the photo open now, sent as the
// filmstrip sends it: it needs no old info, so a key pressed before the new
// photo's info is here still lands (Z1-274). `value` null clears.
function setOpenInfo(field, value) {
  const path = ui.info.path;
  const mine = (infoState.writes[field] ?? 0) + 1;
  infoState.writes[field] = mine;
  const show = () => {
    if (infoState.path !== path || infoState.writes[field] !== mine) return;
    infoState.info = { ...infoState.info, [field]: value };
    renderInfo();
  };
  show();
  photoChanged(path, { [field]: value });
  const failed = (e) => toast(t("Couldn't save the rating and keywords: {why}", { why: e }), true);
  setInfo([path], { [field]: value ?? (field === "rating" ? 0 : "") }).then(show, failed);
}

// The open photo's value of `field`: the panel's once it shows this photo,
// else the filmstrip's copy.
function openInfo(field) {
  return (infoState.path === ui.info.path ? infoState.info : stripPhoto(ui.info.path))?.[field] ?? null;
}

function setRating(n) {
  if (!ui.info) return;
  const rating = n >= 1 && n <= 5 ? n : null;
  setOpenInfo("rating", rating);
  status(rating ? t("Rated {stars}", { stars: "★".repeat(rating) }) : t("Rating cleared"));
}

// The same label again removes it.
function setLabel(label) {
  if (!ui.info) return;
  const next = openInfo("label") === label ? null : label;
  setOpenInfo("label", next);
  status(next ? t("{colour} label", { colour: t(next) }) : t("Label removed"));
}

// "pick", "reject", or "" for none.
function setFlag(flag) {
  if (!ui.info) return;
  setOpenInfo("flag", flag || null);
  status(t(FLAG_DONE[flag]));
}

function setKeywords(keywords) {
  if (!ui.info) return;
  const seen = new Set();
  const clean = keywords.map((k) => k.trim()).filter((k) => k && !seen.has(k.toLowerCase()) && seen.add(k.toLowerCase()));
  saveInfo({ ...infoState.info, keywords: clean });
}

// Whatever is typed becomes keywords (commas separate them).
function addTyped() {
  const input = $("tag-input");
  const parts = input.value.split(",").map((k) => k.trim()).filter(Boolean);
  input.value = "";
  if (parts.length) setKeywords([...infoState.info.keywords, ...parts]);
}

function wireInfo() {
  for (const b of document.querySelectorAll("#rating button[data-stars], #strip-rating button[data-stars]")) {
    const n = Number(b.dataset.stars);
    // Clicking the current rating again clears it, like Lightroom.
    b.addEventListener("click", () => setRating(ui.info && openInfo("rating") === n ? 0 : n));
  }
  $("rating-clear").addEventListener("click", () => setRating(0));
  for (const l of LABELS) {
    const b = el("button", { type: "button", title: LABELS.indexOf(l) < 4 ? t("{colour} label ({key})", { colour: t(l), key: 6 + LABELS.indexOf(l) }) : t("{colour} label (no key)", { colour: t(l) }) });
    b.dataset.label = l;
    b.style.setProperty("--swatch", LABEL_COLOURS[l]);
    b.addEventListener("click", () => setLabel(l));
    $("label-swatches").append(b);
  }
  for (const b of $("flag-buttons").querySelectorAll("button")) b.addEventListener("click", () => setFlag(b.dataset.flag));
  // Title, caption, creator and copyright: saved when the field is left.
  for (const f of $("info-meta").querySelectorAll("[data-meta]")) {
    f.addEventListener("change", () => {
      if (!ui.info) return;
      saveInfo({ ...infoState.info, [f.dataset.meta]: f.value.trim() });
      status(t("{field} saved", { field: f.closest("label").firstChild.textContent.trim() }));
    });
    // Typing in them isn't a shortcut.
    f.addEventListener("keydown", (e) => e.stopPropagation());
  }
  const input = $("tag-input");
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === "," || e.key === "Tab") {
      if (!input.value.trim()) return;
      e.preventDefault();
      addTyped();
    } else if (e.key === "Backspace" && !input.value && infoState.info.keywords.length) {
      setKeywords(infoState.info.keywords.slice(0, -1));
    } else if (e.key === "Escape") {
      input.value = "";
      input.blur();
    }
  });
  // Picking a suggestion from the list adds it straight away.
  input.addEventListener("input", (e) => {
    if (e.inputType === "insertReplacementText" || (!e.inputType && infoState.recent.includes(input.value))) addTyped();
  });
  input.addEventListener("blur", addTyped);
  $("tag-field").addEventListener("click", (e) => { if (e.target === $("tag-field")) input.focus(); });
  renderInfo();
}

// Rotate left or right, or flip: the library's selected photos, else the
// open photo. Written where Lightroom keeps it (tiff:Orientation in the
// sidecar); crops, masks and spots stay put on the photo, so they turn too.
async function turnPhotos(change) {
  const paths = libraryOn() ? libraryTargets().map((p) => p.path) : ui.info ? [ui.info.path] : [];
  if (!paths.length) return toast(t("Open a photo, or select some in the library, to turn them."), true);
  try {
    await setInfo(paths, change);
  } catch (e) {
    return showError(e);
  }
  for (const path of paths) {
    turnedThumb(path);
    stripTurned(path);
  }
  if (ui.info && paths.includes(ui.info.path)) requestPreview(false);
  const photos = plural(paths.length, "photo");
  status(change.flip ? t("Flipped: {photos}", { photos }) : change.rotate < 0 ? t("Rotated left: {photos}", { photos }) : t("Rotated right: {photos}", { photos }));
}
