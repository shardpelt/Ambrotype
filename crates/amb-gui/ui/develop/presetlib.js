// SPDX-License-Identifier: GPL-3.0-or-later
// Preset library: free develop presets by style, from the hub (or the ones
// built into the app). Hover one to see it on the photo (presetHover in
// presets.js), apply it, or add it to the presets list.
"use strict";

const plib = { items: [], group: "", thumbs: new Map(), token: 0, key: null };

async function openPresetLibrary() {
  const panel = $("preset-library");
  panel.hidden = false;
  $("presetlib-search").focus();
  try {
    plib.items = await invoke("preset_library");
  } catch (e) {
    plib.items = [];
    toast(t("Couldn't load the preset library: {why}", { why: e }), true);
  }
  // Thumbnails show the photo as it is now.
  plib.thumbs.clear();
  plib.key = plibKey();
  renderPresetLibrary();
}

// What the previews were made for: the photo and the Amount.
const plibKey = () => `${ui.info?.path}|${$("preset-amount").value}`;

// Another photo, or another Amount: the open library's previews are made again.
function presetLibraryRefresh() {
  if (plib.key === plibKey()) return;
  plib.key = plibKey();
  plib.thumbs.clear();
  if (!$("preset-library").hidden) renderPresetLibrary();
}

// Small previews of the photo with each shown preset, a few at a time so
// the first ones appear quickly; a newer render cancels an older one.
async function loadPresetThumbs(items) {
  const token = ++plib.token;
  if (!ui.info) return;
  const todo = items.filter((p) => !plib.thumbs.has(p.id));
  for (let i = 0; i < todo.length; i += 4) {
    const batch = todo.slice(i, i + 4);
    let images;
    try {
      images = await invoke("preset_thumbnails", { paths: batch.map((p) => p.path), amount: Number($("preset-amount").value) });
    } catch {
      return;
    }
    // A newer render (another photo or Amount) owns the pictures now.
    if (token !== plib.token) return;
    batch.forEach((p, k) => {
      plib.thumbs.set(p.id, images[k]);
      const img = document.querySelector(`#presetlib-list img[data-id="${CSS.escape(p.id)}"]`);
      if (img && images[k]) img.src = images[k];
    });
    if (token !== plib.token || $("preset-library").hidden) return;
  }
}

function closePresetLibrary() {
  $("preset-library").hidden = true;
  presetHover(null);
}

function renderPresetLibrary() {
  const groups = [...new Set(plib.items.map((p) => p.group))];
  const chips = $("presetlib-groups");
  chips.replaceChildren(...["", ...groups].map((g) => {
    const b = el("button", { type: "button", class: "small", translate: g ? "no" : null }, g || t("All"));
    b.classList.toggle("active", g === plib.group);
    b.addEventListener("click", () => { plib.group = g; renderPresetLibrary(); });
    return b;
  }));
  const q = $("presetlib-search").value.trim().toLowerCase();
  const shown = plib.items.filter((p) => (!plib.group || p.group === plib.group)
    && (!q || `${p.name} ${p.group} ${p.description}`.toLowerCase().includes(q)));
  const list = $("presetlib-list");
  if (!shown.length) {
    list.replaceChildren(el("p", { class: "hint" }, plib.items.length ? t("No match.") : t("No presets found.")));
    return;
  }
  list.replaceChildren(...shown.map((p) => {
    const row = el("div", { class: "presetlib-item" });
    const thumb = el("img", { class: "presetlib-thumb", alt: "" });
    thumb.dataset.id = p.id;
    if (plib.thumbs.get(p.id)) thumb.src = plib.thumbs.get(p.id);
    const text = el("div", { class: "presetlib-text" });
    text.append(el("strong", { translate: "no" }, p.name),
      el("span", { class: "hint", translate: "no" }, p.description || p.group));
    const apply = el("button", { type: "button", class: "small" }, t("Apply"));
    apply.disabled = !ui.info;
    apply.addEventListener("click", () => {
      presetHover(null);
      applyPreset(p);
    });
    const add = el("button", {
      type: "button",
      class: "small",
      title: t("Keep it in your presets list"),
    }, p.installed ? t("Added") : t("Add"));
    add.disabled = p.installed;
    add.addEventListener("click", async () => {
      try {
        ui.presets = await invoke("library_install_preset", { id: p.id, path: p.path });
        p.installed = true;
        renderPresets();
        renderPresetLibrary();
        status(t("Added \"{name}\" to your presets.", { name: p.name }));
      } catch (e) {
        showError(e);
      }
    });
    row.append(thumb, text, apply, add);
    row.addEventListener("mouseenter", () => presetHover(p));
    return row;
  }));
  loadPresetThumbs(shown);
}

function wirePresetLibrary() {
  $("btn-preset-library").addEventListener("click", openPresetLibrary);
  $("btn-fuji-recipe").addEventListener("click", fujiRecipeFlow);
  $("fuji-sensor").addEventListener("change", (e) => { e.target.dataset.touched = "1"; });
  $("presetlib-close").addEventListener("click", closePresetLibrary);
  $("presetlib-search").addEventListener("input", renderPresetLibrary);
  $("presetlib-list").addEventListener("mouseleave", () => presetHover(null));
  $("preset-library").addEventListener("keydown", (e) => {
    if (e.key === "Escape") closePresetLibrary();
  });
}
